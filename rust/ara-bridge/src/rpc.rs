//! JSON-RPC 2.0 поверх stdio: разбор запросов и диспетчеризация методов.
//!
//! Кратко о протоколе:
//! - одна строка = один JSON-объект (stdin от UI, stdout до UI);
//! - ответы склеиваются по `id`, ошибки - в поле `error`;
//! - асинхронные события (устройство) приходят нотификациями `device.event`.
//!
//! Методы, связанные с устройством, не обрабатываются здесь: они
//! пересылаются в поток менеджера устройств (там же, где владелец порта),
//! а ответ уходит через общий исходящий канал.
//!
//! Дизайн ошибок: обработчики возвращают `Result<Value, (code, message)>`,
//! где `code` - код JSON-RPC, а `message` содержит машинный slug ошибки
//! ядра (`wrong_password`, `not_found`, ...). Так UI может ветвиться по
//! типу ошибки, не разбирая текст.

use std::path::Path;
use std::sync::mpsc::Sender;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use ara_core::crypto;
use ara_core::device_sync::validate_pin;
use ara_core::error::CoreError;
use ara_core::generator::{self, GeneratorOptions};
use ara_core::models::{Group, Record};
use ara_core::vault::RecordPatch;
use ara_core::Vault;

use crate::device_manager::DeviceCommand;
use crate::state::{BridgeState, SharedState};

/// Коды ошибок JSON-RPC.
pub const PARSE_ERROR: i64 = -32700;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
/// Код для доменных ошибок ядра (отличим от параметров/методов).
pub const CORE_ERROR: i64 = -32000;

/// Входящий запрос. `id` отсутствует у нотификаций - тогда ответа нет.
#[derive(Deserialize)]
pub struct Request {
    pub method: String,
    // alias покрывает клиентов, шлющих стандартное JSON-RPC-имя "parameters".
    #[serde(default, alias = "parameters")]
    pub params: Value,
    #[serde(default)]
    pub id: Option<Value>,
}

/// Диспетчеризация одного запроса.
///
/// Возвращает `Some(строку-ответ)` для синхронных методов и `None` для
/// методов, ушедших в менеджер устройств (он ответит сам, когда закончит).
pub fn dispatch(
    req: &Request,
    state: &SharedState,
    device_tx: &Sender<DeviceCommand>,
) -> Option<String> {
    let id = req.id.clone().unwrap_or(Value::Null);

    // ----- устройство: уход в поток
    match req.method.as_str() {
        "device.status" => {
            let _ = device_tx.send(DeviceCommand::Status { id: id.clone() });
            return None;
        }
        "device.startSearch" => {
            let _ = device_tx.send(DeviceCommand::StartSearch { id: id.clone() });
            return None;
        }
        "device.command" => {
            match parse_params::<DeviceCommandParams>(&req.params) {
                Ok(params) => {
                    let _ = device_tx.send(DeviceCommand::Command { id: id.clone(), text: params.text });
                }
                Err((code, msg)) => return Some(error_response(id, code, &msg)),
            }
            return None;
        }
        "device.syncWrite" => {
            // PIN-синхронизации проверяется здесь - менеджер устройства
            // его уже не валидирует «заново» и никогда не логирует.
            match parse_sync_params(&req.params) {
                Ok(pin) => {
                    let _ = device_tx.send(DeviceCommand::SyncWrite { id: id.clone(), pin });
                }
                Err((code, msg)) => return Some(error_response(id, code, &msg)),
            }
            return None;
        }
        "device.syncRead" => {
            match parse_sync_params(&req.params) {
                Ok(pin) => {
                    let _ = device_tx.send(DeviceCommand::SyncRead { id: id.clone(), pin });
                }
                Err((code, msg)) => return Some(error_response(id, code, &msg)),
            }
            return None;
        }
        _ => {}
    }

    // ----- синхронные методы ядра
    match handle_method(req, state) {
        Ok(value) => Some(ok_response(id, value)),
        Err((code, message)) => Some(error_response(id, code, &message)),
    }
}

/// Все методы, не связанные с устройством.
fn handle_method(req: &Request, state: &SharedState) -> Result<Value, (i64, String)> {
    match req.method.as_str() {
        "core.ping" => Ok(json!("pong")),
        "core.shutdown" => Ok(json!({ "ok": true })),
        "vault.new" => {
            let mut guard = lock_state(state);
            let mut vault = Vault::new();
            // replace_with сам гарантирует наличие корня - на пустом входе тоже.
            vault.replace_with(Vec::new(), Vec::new());
            guard.vault = Some(vault);
            guard.file_path = None;
            Ok(snapshot_of(&guard))
        }
        "vault.open" => {
            let params = parse_params::<OpenParams>(&req.params)?;
            let plaintext = crypto::decrypt_file(Path::new(&params.path), &params.password)
                .map_err(domain_error)?;
            let file: VaultFile = serde_json::from_slice(&plaintext)
                .map_err(|e| (INVALID_PARAMS, format!("vault file is corrupted: {e}")))?;
            let mut guard = lock_state(state);
            let mut vault = Vault::new();
            vault.replace_with(file.groups, file.records);
            guard.vault = Some(vault);
            guard.file_path = Some(params.path);
            Ok(snapshot_of(&guard))
        }
        "vault.save" => {
            let params = parse_params::<SaveParams>(&req.params)?;
            // Копируем данные и отпускаем мьютекс до записи на диск -
            // файловый I/O не должен держать состояние.
            let (groups, records) = {
                let guard = lock_state(state);
                let vault = guard.vault.as_ref().ok_or(domain_error(CoreError::VaultNotOpened))?;
                (vault.groups().cloned().collect::<Vec<Group>>(), vault.records().cloned().collect::<Vec<Record>>())
            };
            // Файл пишется в формате нативного менеджера (AES-256-ECB + JSON
            // с полями `name` и символами NONE/TAB/ENTER) - такой .kkd
            // открывает и оригинальная программа «Crypto Kakadu».
            let bytes = ara_core::models::native_backup_json(&groups, &records)
                .map_err(|e| (INVALID_PARAMS, format!("serialize failed: {e}")))?;
            crypto::export_to_file(Path::new(&params.path), &bytes, &params.password)
                .map_err(domain_error)?;
            let mut guard = lock_state(state);
            guard.file_path = Some(params.path);
            Ok(snapshot_of(&guard))
        }
        "vault.state" => {
            let guard = lock_state(state);
            Ok(snapshot_of(&guard))
        }
        "group.add" => {
            let params = parse_params::<PidTitle>(&req.params)?;
            let mut guard = lock_state(state);
            let vault = guard.vault.as_mut().ok_or(domain_error(CoreError::VaultNotOpened))?;
            let group = vault.add_group(params.pid, &params.title).map_err(domain_error)?;
            Ok(json!(group))
        }
        "group.rename" => {
            let params = parse_params::<IdTitle>(&req.params)?;
            let mut guard = lock_state(state);
            let vault = guard.vault.as_mut().ok_or(domain_error(CoreError::VaultNotOpened))?;
            vault.rename_group(params.id, &params.title).map_err(domain_error)?;
            // Возвращаем саму группу с новым именем для обновления UI.
            let group = vault.group(params.id).map_err(domain_error)?.clone();
            Ok(json!(group))
        }
        "group.remove" => {
            let params = parse_params::<IdOnly>(&req.params)?;
            let mut guard = lock_state(state);
            let vault = guard.vault.as_mut().ok_or(domain_error(CoreError::VaultNotOpened))?;
            let removed_records = vault.remove_group(params.id).map_err(domain_error)?;
            Ok(json!({ "removed_records": removed_records }))
        }
        "record.add" => {
            let params = parse_params::<PidTitle>(&req.params)?;
            let mut guard = lock_state(state);
            let vault = guard.vault.as_mut().ok_or(domain_error(CoreError::VaultNotOpened))?;
            let record = vault.add_record(params.pid, &params.title).map_err(domain_error)?;
            Ok(json!(record))
        }
        "record.update" => {
            let params = parse_params::<RecordUpdate>(&req.params)?;
            let mut guard = lock_state(state);
            let vault = guard.vault.as_mut().ok_or(domain_error(CoreError::VaultNotOpened))?;
            let id = params.id; // id забираем до into_patch(self), который двигает DTO
            let patch = params.into_patch()?;
            let record = vault.update_record(id, patch).map_err(domain_error)?;
            Ok(json!(record))
        }
        "record.remove" => {
            let params = parse_params::<IdOnly>(&req.params)?;
            let mut guard = lock_state(state);
            let vault = guard.vault.as_mut().ok_or(domain_error(CoreError::VaultNotOpened))?;
            vault.remove_record(params.id).map_err(domain_error)?;
            Ok(json!({ "ok": true }))
        }
        "record.list" => {
            let params = parse_params::<PidOnly>(&req.params)?;
            let guard = lock_state(state);
            let vault = guard.vault.as_ref().ok_or(domain_error(CoreError::VaultNotOpened))?;
            let records: Vec<&Record> = vault.records_in(params.pid);
            Ok(json!({ "records": records }))
        }
        "password.generate" => {
            let params = parse_params::<GeneratorParams>(&req.params)?;
            let options = GeneratorOptions {
                length: params.length,
                lower: params.lower,
                upper: params.upper,
                digits: params.digits,
                symbols: params.symbols,
                exclude_ambiguous: params.exclude_ambiguous,
            };
            let value = generator::generate(&options).map_err(domain_error)?;
            Ok(json!({ "value": value }))
        }
        "password.strength" => {
            let params = parse_params::<ValueParams>(&req.params)?;
            let report = generator::strength(&params.value);
            Ok(json!({
                "length": report.length,
                "entropy_bits": report.entropy_bits,
                "has_lower": report.has_lower,
                "has_upper": report.has_upper,
                "has_digit": report.has_digit,
                "has_symbol": report.has_symbol,
                "verdict": report.verdict.as_str()
            }))
        }
        other => Err((METHOD_NOT_FOUND, format!("method not found: {other}"))),
    }
}

/// Ошибка ядра → (код RPC, сообщение с машинным slug'ом).
/// Принимает ошибку по значению - удобно для `.map_err(domain_error)`.
fn domain_error(err: CoreError) -> (i64, String) {
    (CORE_ERROR, format!("{}: {}", err.code(), err))
}

/// Десериализация params; ошибка → готовый код INVALID_PARAMS.
fn parse_params<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T, (i64, String)> {
    serde_json::from_value(value.clone())
        .map_err(|e| (INVALID_PARAMS, format!("invalid params: {e}")))
}

/// Снимок хранилища для RPC.
fn snapshot_of(guard: &BridgeState) -> Value {
    match &guard.vault {
        Some(vault) => json!({
            "file_path": guard.file_path,
            "groups": vault.groups().collect::<Vec<_>>(),
            "records": vault.records().collect::<Vec<_>>()
        }),
        None => json!({
            "file_path": null,
            "groups": [],
            "records": []
        }),
    }
}

fn lock_state(state: &SharedState) -> std::sync::MutexGuard<'_, BridgeState> {
    state.lock().expect("bridge state lock poisoned")
}

/// Ответ-успех.
pub fn ok_response(id: Value, result: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
}

/// Ответ-ошибка.
pub fn error_response(id: Value, code: i64, message: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
    .to_string()
}

/// Ответ на не разобранный JSON (строка не парсится как запрос).
pub fn parse_error_response(message: &str) -> String {
    error_response(Value::Null, PARSE_ERROR, message)
}

// ----- DTO параметров

#[derive(Deserialize)]
pub struct OpenParams { pub path: String, pub password: String }

#[derive(Deserialize)]
pub struct SaveParams { pub path: String, pub password: String }

#[derive(Deserialize)]
pub struct PidTitle { pub pid: u32, pub title: String }

#[derive(Deserialize)]
pub struct IdTitle { pub id: u32, pub title: String }

#[derive(Deserialize)]
pub struct IdOnly { pub id: u32 }

#[derive(Deserialize)]
pub struct PidOnly { pub pid: u32 }

#[derive(Deserialize)]
pub struct ValueParams { pub value: String }

#[derive(Deserialize)]
pub struct DeviceCommandParams { pub text: String }

/// Параметры `device.syncWrite`/`device.syncRead`: 4-значный PIN
/// синхронизации устройства (не пароль хранилища и не .kkd).
#[derive(Deserialize)]
pub struct SyncParams { pub pin: String }

/// Разбор и проверка PIN-синхронизации для RPC-параметров.
fn parse_sync_params(params: &Value) -> Result<String, (i64, String)> {
    let parsed = parse_params::<SyncParams>(params)?;
    validate_pin(&parsed.pin).map_err(|e| (INVALID_PARAMS, e.to_string()))?;
    Ok(parsed.pin)
}

#[derive(Deserialize)]
pub struct GeneratorParams {
    #[serde(default = "default_length")]
    pub length: usize,
    #[serde(default = "default_true")]
    pub lower: bool,
    #[serde(default = "default_true")]
    pub upper: bool,
    #[serde(default = "default_true")]
    pub digits: bool,
    #[serde(default = "default_true")]
    pub symbols: bool,
    #[serde(default)]
    pub exclude_ambiguous: bool,
}

fn default_length() -> usize { 16 }
fn default_true() -> bool { true }

/// Параметры `record.update`: поля необязательны, `None` = «не менять».
#[derive(Deserialize)]
pub struct RecordUpdate {
    pub id: u32,
    #[serde(default)] pub title: Option<String>,
    #[serde(default)] pub login: Option<String>,
    #[serde(default)] pub password: Option<String>,
    #[serde(default)] pub url: Option<String>,
    #[serde(default)] pub after_login: Option<String>,
    #[serde(default)] pub after_password: Option<String>,
    #[serde(default)] pub after_url: Option<String>,
}

impl RecordUpdate {
    /// Превращает DTO в доменный патч; символьные поля проходят мягкий
    /// парсинг ("none"/"tab"/"enter" в любом регистре). Нераспознанное
    /// значение - ошибка INVALID_PARAMS, а не тихий пропуск.
    fn into_patch(self) -> Result<RecordPatch, (i64, String)> {
        use ara_core::models::TrailingSymbol;
        let symbol = |raw: Option<String>| -> Result<Option<TrailingSymbol>, (i64, String)> {
            match raw {
                Some(s) => TrailingSymbol::parse(&s).map(Some).map_err(domain_error),
                None => Ok(None),
            }
        };
        Ok(RecordPatch {
            title: self.title,
            login: self.login,
            password: self.password,
            url: self.url,
            after_login: symbol(self.after_login)?,
            after_password: symbol(self.after_password)?,
            after_url: symbol(self.after_url)?,
        })
    }
}

/// Файл хранилища (plaintext-часть зашифрованного контейнера).
#[derive(Serialize, Deserialize)]
pub struct VaultFile {
    pub groups: Vec<Group>,
    pub records: Vec<Record>,
}
