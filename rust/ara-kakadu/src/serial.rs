//! Тонкая обёртка над последовательным портом устройства Kakadu.
//!
//! Параметры соединения соответствуют аппаратной части устройства:
//! 115200 бод, 8 бит данных, 1 стоп-бит, без чётности.

use std::io::ErrorKind;
use std::time::Duration;

use serialport::{available_ports, new, DataBits, Parity, SerialPortType, StopBits, SerialPort};

use ara_core::error::CoreError;

/// Скорость порта (бит/с).
pub const DEFAULT_BAUD_RATE: u32 = 115_200;
/// Таймаут операций чтения/записи по умолчанию.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(3);
/// Пауза перед чтением: устройству нужно время накопить ответ.
pub const SETTLE_DELAY: Duration = Duration::from_millis(100);
/// Пауза тишины на линии: после неё ответ считается дочитанным
/// (устройство может слать ответ несколькими USB-пакетами).
const QUIET_GAP: Duration = Duration::from_millis(150);

/// Список доступных последовательных портов (имена COM-портов).
///
/// Bluetooth-порты отсеиваются: Kakadu подключается по USB, а пинг
/// Bluetooth-портам обходится в секунды таймаутов на каждый - при
/// двух-трёх наушниках рядом сканирование растягивается на десятки
/// секунд.
pub fn list_ports() -> Result<Vec<String>, CoreError> {
    let mut ports: Vec<String> = available_ports()
        .map(|ports| ports
            .into_iter()
            .filter(|info| !matches!(info.port_type, SerialPortType::BluetoothPort))
            .map(|info| info.port_name)
            .collect())
        .map_err(|e| CoreError::DeviceError(format!("failed to list ports: {e}")))?;

    // На macOS IOKit отдаёт каждому устройству два имени: `/dev/cu.*`
    // (для связи) и `/dev/tty.*` (dial-in). Открытие `tty.*` может
    // зависнуть в ожидании линии, поэтому оставляем только `cu.*`.
    #[cfg(target_os = "macos")]
    ports.retain(|p| p.starts_with("/dev/cu."));

    Ok(ports)
}

/// Открывает порт с параметрами Kakadu.
///
/// Важно: при открытии поднимаем DTR. Прошивка устройства игнорирует
/// команды, если линия DTR не управлялась при открытии порта (проверено
/// на реальном устройстве: без DTR ответ на `cWAY` не приходит вовсе).
pub fn open(port_name: &str) -> Result<Box<dyn SerialPort>, CoreError> {
    let port = new(port_name, DEFAULT_BAUD_RATE)
        .timeout(DEFAULT_TIMEOUT)
        .data_bits(DataBits::Eight)
        .stop_bits(StopBits::One)
        .parity(Parity::None)
        .dtr_on_open(true)
        .open()
        .map_err(|e| {
            CoreError::DeviceError(format!("cannot open port {port_name}: {e}"))
        })?;
    log::debug!("порт {port_name} открыт: 115200 8N1, DTR поднят");
    Ok(port)
}

/// Читает ответ устройства до тишины на линии.
///
/// Ответ может приходить частями (несколько USB-пакетов с задержкой),
/// поэтому не обрываем чтение на первом коротком read: ждём тишину дольше
/// [`QUIET_GAP`] после последнего байта - значит ответ дочитан. Пустой
/// вектор означает «устройство не ответило» - штатная ситуация протокола
/// (проверяется вызывающим кодом), общее ожидание ограничено `timeout`.
pub fn read_available(port: &mut dyn SerialPort, timeout: Duration) -> Result<Vec<u8>, CoreError> {
    // Короткий таймаут на один read: по нему детектируем тишину.
    port.set_timeout(QUIET_GAP)
        .map_err(|e| CoreError::DeviceError(format!("set_timeout failed: {e}")))?;

    // Даём устройству время накопить ответ.
    std::thread::sleep(SETTLE_DELAY);

    let mut buffer = Vec::new();
    let mut chunk = [0u8; 256];
    let t0 = std::time::Instant::now();
    loop {
        match port.read(&mut chunk) {
            Ok(0) => break, // порт закрыт/пуст - конец ответа
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == ErrorKind::TimedOut => {
                if buffer.is_empty() {
                    // Ответа нет вовсе: ждём до общего таймаута.
                    if t0.elapsed() >= timeout {
                        break;
                    }
                } else {
                    // Тишина после данных - ответ дочитан.
                    break;
                }
            }
            Err(e) => return Err(CoreError::DeviceError(format!("read failed: {e}"))),
        }
    }
    if buffer.is_empty() {
        log::debug!("чтение: ответа от устройства нет (ждали {:?})", timeout);
    } else {
        log::debug!(
            "чтение: получено {} байт: {}",
            buffer.len(),
            hex_preview(&buffer)
        );
    }
    Ok(buffer)
}

/// Сливает служебный баннер, который устройство шлёт после открытия
/// порта (сброс по линии DTR): `PhiPass|v<версия>\r\n`.
///
/// Читает короткими порциями, пока не наступит тишина или не пройдёт
/// `max_wait`. Данные не интерпретируются - их просто вычитывают из
/// буфера, чтобы ответ на следующую команду не смешался с баннером.
pub fn drain_banner(port: &mut dyn SerialPort, max_wait: Duration) -> Vec<u8> {
    const QUIET: Duration = Duration::from_millis(200);
    let _ = port.set_timeout(Duration::from_millis(50));

    let mut buffer = Vec::new();
    let mut chunk = [0u8; 256];
    let t0 = std::time::Instant::now();
    let mut last_data = t0;
    while t0.elapsed() < max_wait {
        match port.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buffer.extend_from_slice(&chunk[..n]);
                last_data = std::time::Instant::now();
            }
            Err(e) if e.kind() == ErrorKind::TimedOut => {
                // Тишина дольше QUIET после последнего байта - баннер дочитан.
                if last_data.elapsed() > QUIET {
                    break;
                }
            }
            Err(e) => {
                // Ошибку транспорта не считаем - слив не критичен.
                let _ = e;
                break;
            }
        }
    }
    let text = String::from_utf8_lossy(&buffer).trim().to_string();
    log::debug!(
        "баннер слит: {} байт, содержимое «{}»",
        buffer.len(),
        text
    );
    buffer
}

/// Читает ровно `n` байт - для бинарных ответов протокола (количество
/// строк, поток данных при `cGET`).
///
/// В отличие от [`read_available`] не останавливается на коротком чтении:
/// ждёт все `n` байт; не хватает по таймауту - [`CoreError::DeviceTimeout`].
pub fn read_exact(
    port: &mut dyn SerialPort,
    n: usize,
    timeout: Duration,
) -> Result<Vec<u8>, CoreError> {
    port.set_timeout(timeout)
        .map_err(|e| CoreError::DeviceError(format!("set_timeout failed: {e}")))?;

    let mut buffer = Vec::with_capacity(n);
    let mut chunk = [0u8; 256];
    while buffer.len() < n {
        let want = (n - buffer.len()).min(chunk.len());
        match port.read(&mut chunk[..want]) {
            Ok(0) => {
                // Устройство замолчало: получено меньше, чем запросили.
                log::warn!(
                    "read_exact: устройство замолчало, получено {} из {} байт",
                    buffer.len(),
                    n
                );
                return Err(CoreError::DeviceTimeout);
            }
            Ok(k) => buffer.extend_from_slice(&chunk[..k]),
            Err(e) if e.kind() == ErrorKind::TimedOut => {
                log::warn!(
                    "read_exact: таймаут, получено {} из {} байт",
                    buffer.len(),
                    n
                );
                return Err(CoreError::DeviceTimeout);
            }
            Err(e) => return Err(CoreError::DeviceError(format!("read failed: {e}"))),
        }
    }
    log::debug!(
        "read_exact: получено {} байт: {}",
        buffer.len(),
        hex_preview(&buffer)
    );
    Ok(buffer)
}

/// Стирает буферы порта (вход и выход) - сброс после сбоя.
pub fn clear_buffers(port: &mut dyn SerialPort) {
    log::debug!("буферы порта очищены");
    let _ = port.clear(serialport::ClearBuffer::All);
}

/// Короткая hex-подсветка байтов для журнала: первые [`MAX_PREVIEW`] байт,
/// остальные заменяются на «…». В журнал попадает только метаданные -
/// строки с паролями целиком никогда не вываливаются.
pub(crate) fn hex_preview(bytes: &[u8]) -> String {
    const MAX_PREVIEW: usize = 32;
    let mut out = bytes
        .iter()
        .take(MAX_PREVIEW)
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ");
    if bytes.len() > MAX_PREVIEW {
        out.push_str(" …");
    }
    out
}
