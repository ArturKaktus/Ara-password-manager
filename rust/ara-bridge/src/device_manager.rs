//! Поток-менеджер устройств.
//!
//! Единственный владелец `KakaduDevice` и единственное место, которое
//! трогает последовательный порт. Работает по циклу опроса (`try_recv` +
//! короткий sleep): команды обрабатываются с задержкой до 50 мс, а поиск
//! и пинги идут по расписанию. Никаких блокирующих ожиданий двух каналов
//! сразу - так проще рассуждать о гонках, чем с `select`.
//!
//! Состояния рассылает UI через JSON-RPC-нотификации `device.event`.

use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use ara_core::device_sync::{build_device_rows, parse_device_rows};
use ara_core::models::{Group, Record};
use ara_core::vault::Vault;

use ara_kakadu::device::KakaduDevice;
use ara_kakadu::scanner;

use crate::state::SharedState;

/// Интервалы фонового цикла.
const SCAN_INTERVAL: Duration = Duration::from_secs(3);
const PING_INTERVAL: Duration = Duration::from_secs(2);
const POLL_TICK: Duration = Duration::from_millis(50);

/// Команды менеджеру устройств.
///
/// `id` - идентификатор исходного JSON-RPC-запроса: менеджер отвечает
/// через общий канал наружу, поэтому должен нести id для склейки.
pub enum DeviceCommand {
    StartSearch { id: Value },
    Status { id: Value },
    Command { id: Value, text: String },
    /// Запись строк на устройство; `pin` - 4-значный PIN синхронизации
    SyncWrite { id: Value, pin: String },
    /// Чтение строк с устройства (тот же PIN-синхронизации).
    SyncRead { id: Value, pin: String },
    Shutdown,
}

/// Снимок состояния устройства для RPC-ответа.
#[derive(serde::Serialize, Clone)]
pub struct DeviceSnapshot {
    pub state: String,
    pub port: Option<String>,
    pub device_name: Option<String>,
}

/// Результат `device.syncWrite`.
#[derive(serde::Serialize)]
pub struct SyncWriteOutcome {
    /// `success` | `no_records` | `no_device` | `error`
    pub result: &'static str,
}

/// Результат `device.syncRead`.
#[derive(serde::Serialize)]
pub struct SyncReadOutcome {
    /// `success` | `no_device` | `error`
    pub result: &'static str,
    pub records: Vec<Record>,
}

/// Главная петля менеджера. Завершается командой `Shutdown` или когда
/// канал команд закрыт.
pub fn run(state: SharedState, out_tx: Sender<String>, cmd_rx: Receiver<DeviceCommand>) {
    let mut device: Option<KakaduDevice> = None;
    let mut current_state = "Disconnected".to_string();
    let mut last_scan = Instant::now() - SCAN_INTERVAL; // стартуем с немедленного поиска
    let mut last_ping = Instant::now();

    loop {
        // ----- 1. Drain команд
        let mut shutdown = false;
        loop {
            match cmd_rx.try_recv() {
                Ok(DeviceCommand::StartSearch { id }) => {
                    if let Some(mut dev) = device.take() {
                        dev.disconnect();
                    }
                    set_state(&mut current_state, &out_tx, "Searching", None);
                    last_scan = Instant::now() - SCAN_INTERVAL; // следующий тик = старт поиска
                    respond_ok(&out_tx, id, json!({ "started": true }));
                }
                Ok(DeviceCommand::Status { id }) => {
                    let snapshot = snapshot_of(&device, &current_state);
                    respond_ok(&out_tx, id, json!(snapshot));
                }
                Ok(DeviceCommand::Command { id, text }) => {
                    match device.as_mut() {
                        Some(dev) => match dev.send_command(&text) {
                            Ok(answer) => respond_ok(&out_tx, id, json!({ "response": answer })),
                            Err(e) => {
                                set_state(&mut current_state, &out_tx, "Disconnected", None);
                                device = None;
                                last_scan = Instant::now() - SCAN_INTERVAL;
                                respond_err(&out_tx, id, e.code(), &e.to_string());
                            }
                        },
                        None => respond_err(&out_tx, id, "device_not_connected", "device is not connected"),
                    }
                }
                Ok(DeviceCommand::SyncWrite { id, pin }) => {
                    log::info!("syncWrite: запрос на запись хранилища на устройство");
                    // Снимок папок и записей - короткая блокировка состояния.
                    let snapshot: Option<(Vec<Group>, Vec<Record>)> = state
                        .lock()
                        .ok()
                        .and_then(|g| {
                            g.vault.as_ref().map(|v| {
                                (v.groups().cloned().collect(), v.records().cloned().collect())
                            })
                        });
                    match snapshot {
                        // Корень всегда есть в строках, поэтому выгрузка
                        // идёт даже без записей; блок - только когда
                        // нечего писать вовсе (нет ни папок, ни записей).
                        Some((groups, records)) => match device.as_mut() {
                            Some(dev) => match build_device_rows(&groups, &records) {
                                Ok(rows) if rows.is_empty() => {
                                    log::info!("syncWrite: писать нечего - хранилище пустое");
                                    respond_ok(&out_tx, id, json!(SyncWriteOutcome { result: "no_records" }));
                                }
                                Ok(rows) => {
                                    log::info!("syncWrite: отправляем на устройство {} строк", rows.len());
                                    match dev.upload_rows(&pin, &rows) {
                                        Ok(()) => {
                                            log::info!("syncWrite: успешно");
                                            respond_ok(&out_tx, id, json!(SyncWriteOutcome { result: "success" }));
                                        }
                                        Err(e) => {
                                            // Ошибка транспорта - устройство отвалилось.
                                            log::warn!("syncWrite: ошибка устройства: {e}");
                                            set_state(&mut current_state, &out_tx, "Disconnected", None);
                                            device = None;
                                            last_scan = Instant::now() - SCAN_INTERVAL;
                                            respond_err(&out_tx, id, e.code(), &e.to_string());
                                        }
                                    }
                                }
                                // Ошибка построения строк (переполнение id) -
                                // состояние хранилища не трогаем, устройство живо.
                                Err(e) => {
                                    log::warn!("syncWrite: ошибка сборки строк: {e}");
                                    respond_err(&out_tx, id, e.code(), &e.to_string());
                                }
                            },
                            None => {
                                log::info!("syncWrite: устройство не подключено");
                                respond_ok(&out_tx, id, json!(SyncWriteOutcome { result: "no_device" }));
                            }
                        },
                        // Хранилище закрыто - выгружать нечего.
                        None => {
                            log::info!("syncWrite: хранилище не открыто - писать нечего");
                            respond_ok(&out_tx, id, json!(SyncWriteOutcome { result: "no_records" }));
                        }
                    }
                }
                Ok(DeviceCommand::SyncRead { id, pin }) => {
                    log::info!("syncRead: запрос на чтение устройства");
                    match device.as_mut() {
                        Some(dev) => match dev.download_rows(&pin) {
                            Ok(rows) => match parse_device_rows(&rows) {
                                Ok((groups, records)) => {
                                    log::info!(
                                        "syncRead: разобрано {} папок, {} записей - замещаем хранилище",
                                        groups.len(),
                                        records.len()
                                    );
                                    // Прочитанное с устройства замещает и папки,
                                    // и записи хранилища - устройство передаёт
                                    // обе сущности.
                                    if let Ok(mut guard) = state.lock() {
                                        let mut vault = guard.vault.take().unwrap_or_else(Vault::new);
                                        vault.replace_with(groups, records.clone());
                                        guard.vault = Some(vault);
                                    }
                                    respond_ok(&out_tx, id, json!(SyncReadOutcome { result: "success", records }));
                                }
                                Err(e) => {
                                    log::warn!("syncRead: ошибка разбора строк: {e}");
                                    respond_err(&out_tx, id, e.code(), &e.to_string());
                                }
                            },
                            Err(e) => {
                                log::warn!("syncRead: ошибка устройства: {e}");
                                set_state(&mut current_state, &out_tx, "Disconnected", None);
                                device = None;
                                last_scan = Instant::now() - SCAN_INTERVAL;
                                respond_err(&out_tx, id, e.code(), &e.to_string());
                            }
                        },
                        None => {
                            log::info!("syncRead: устройство не подключено");
                            respond_err(&out_tx, id, "device_not_connected", "device is not connected");
                        }
                    }
                }
                Ok(DeviceCommand::Shutdown) => {
                    shutdown = true;
                    break;
                }
                Err(TryRecvError::Empty) => break, // команд нет - идём к сканированию
                Err(TryRecvError::Disconnected) => {
                    // Канал закрыт - процесс завершается.
                    shutdown = true;
                    break;
                }
            }
        }

        if shutdown {
            if let Some(mut dev) = device.take() {
                dev.disconnect();
            }
            return;
        }

        // ----- 2. Поиск устройства
        if device.is_none() && last_scan.elapsed() >= SCAN_INTERVAL {
            last_scan = Instant::now();
            match scanner::scan_once() {
                Ok(Some(dev)) => {
                    device = Some(dev);
                    set_state(&mut current_state, &out_tx, "Connected", None);
                    last_ping = Instant::now();
                }
                Ok(None) => {
                    // Молча остаёмся в поиске; событие шлём только при смене фазы.
                    set_state(&mut current_state, &out_tx, "Searching", None);
                }
                Err(e) => {
                    set_state(&mut current_state, &out_tx, "Error", Some(&format!("{}: {}", e.code(), e)));
                }
            }
        }

        // ----- 3. Живость соединения
        if let Some(dev) = device.as_mut() {
            if last_ping.elapsed() >= PING_INTERVAL {
                last_ping = Instant::now();
                if dev.is_alive() {
                    // Устройство на месте - состояние не меняем.
                } else {
                    dev.disconnect();
                    device = None;
                    set_state(&mut current_state, &out_tx, "Disconnected", None);
                    last_scan = Instant::now() - SCAN_INTERVAL; // сразу вернуться к поиску
                }
            }
        }

        std::thread::sleep(POLL_TICK);
    }
}

// ----- helpers

/// Снимок текущего состояния устройства.
fn snapshot_of(device: &Option<KakaduDevice>, state: &str) -> DeviceSnapshot {
    let connected = state == "Connected";
    DeviceSnapshot {
        state: state.to_string(),
        port: device.as_ref().and_then(|d| d.port_name().map(String::from)),
        device_name: connected.then(|| "Crypto Kakadu".to_string()),
    }
}

/// Переход в новое состояние + нотификация UI (только при смене фазы).
fn set_state(current: &mut String, out_tx: &Sender<String>, new_state: &str, message: Option<&str>) {
    if current == new_state && message.is_none() {
        return; // без изменений - молчим, чтобы не заспамливать UI
    }
    let suffix = message.map(|m| format!(" ({m})")).unwrap_or_default();
    log::info!("состояние устройства: {new_state}{suffix}");
    *current = new_state.to_string();
    // Внутри Rust-выражения макрос json! не понимает литерал null,
    // поэтому значение готовим заранее.
    let device_name = if new_state == "Connected" { json!("Crypto Kakadu") } else { Value::Null };
    let notification = json!({
        "jsonrpc": "2.0",
        "method": "device.event",
        "params": {
            "state": new_state,
            "port": null,
            "device_name": device_name,
            "message": message
        }
    });
    let _ = out_tx.send(notification.to_string());
}

fn respond_ok(out_tx: &Sender<String>, id: Value, result: Value) {
    let response = json!({ "jsonrpc": "2.0", "id": id, "result": result });
    let _ = out_tx.send(response.to_string());
}

fn respond_err(out_tx: &Sender<String>, id: Value, code: &str, message: &str) {
    let response = json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": -32000, "machine_code": code, "message": message }
    });
    let _ = out_tx.send(response.to_string());
}
