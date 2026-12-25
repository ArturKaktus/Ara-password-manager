//! Протокол обмена командами с устройством Kakadu.
//!
//! Отправка: пишем байты команды → ждём «накопление» ответа → читаем.
//! При таймауте команда повторяется (`max_retries` раз): устройство на
//! последовательной линии может терять первый байт после сбоя.
//!
//! Синхронизация: `cNUM` (сколько строк), `cGET` (чтение: `PIN` → PIN →
//! поток данных), `cSET` (запись: `PIN` → PIN → `OK` → счётчик с эхом →
//! строки с подтверждением). PIN-синхронизации нигде не логируется.

use std::time::Duration;

use serialport::SerialPort;

use ara_core::device_sync::{
    validate_pin, GET_COMMAND, MAX_SYNC_ATTEMPTS, NUM_COMMAND, SET_COMMAND, DEVICE_ROW_SIZE, PING_COMMAND,
};
use ara_core::error::CoreError;

use crate::serial;

/// Hex-представление байтов через пробел - для журнала: какие именно
/// байты уходят на устройство (команды короткие и не секретные).
fn bytes_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Маркер в ответе на пинг - подтверждение, что это именно Kakadu.
pub const DEVICE_MARKER: &str = "PhiPass";

/// Настройки таймингов протокола.
#[derive(Debug, Clone, Copy)]
pub struct ProtocolSettings {
    /// Пауза перед чтением ответа.
    pub settle_delay: Duration,
    /// Таймаут ожидания ответа.
    pub read_timeout: Duration,
    /// Сколько раз повторять команду при таймауте.
    pub max_retries: u32,
}

impl Default for ProtocolSettings {
    fn default() -> Self {
        Self {
            settle_delay: Duration::from_millis(500),
            read_timeout: Duration::from_secs(3),
            max_retries: 3,
        }
    }
}

/// Информация об устройстве из ответа `cWAY`.
#[derive(Debug, Clone)]
pub struct DeviceInfo {
    /// Ёмкость устройства в записях (поле `Rows=<n>` в ответе), если есть.
    pub rows: Option<u32>,
    /// Сырой ответ - для отладки и логов.
    pub raw: String,
}

/// Отправляет команду и читает ответ (без повторов).
pub fn send_and_receive(
    port: &mut dyn SerialPort,
    command: &str,
    settings: &ProtocolSettings,
) -> Result<String, CoreError> {
    if command.is_empty() {
        return Err(CoreError::InvalidInput("empty command".into()));
    }
    log::debug!("отправка: команда {command} (hex: {})", bytes_hex(command.as_bytes()));
    port.write_all(command.as_bytes())
        .map_err(|e| CoreError::DeviceError(format!("write failed: {e}")))?;

    let answer = serial::read_available(port, settings.read_timeout)?;
    if answer.is_empty() {
        log::debug!("получение: ответа на команду {command} нет");
        return Err(CoreError::DeviceTimeout);
    }
    // Ответ устройства - ASCII; lossy-чтение защищает от мусорных байтов.
    let text = String::from_utf8_lossy(&answer).trim().to_string();
    log::debug!(
        "получение: ответ на команду {command}: «{}»",
        text.chars().take(80).collect::<String>()
    );
    Ok(text)
}

/// Отправка с повторами при таймауте.
pub fn send_with_retry(
    port: &mut dyn SerialPort,
    command: &str,
    settings: &ProtocolSettings,
) -> Result<String, CoreError> {
    let mut attempt = 0;
    loop {
        match send_and_receive(port, command, settings) {
            Ok(answer) => return Ok(answer),
            Err(CoreError::DeviceTimeout) if attempt < settings.max_retries => {
                log::debug!(
                    "команда {command} не получила ответ, повтор {}/{}",
                    attempt + 1,
                    settings.max_retries
                );
                attempt += 1;
                std::thread::sleep(settings.settle_delay);
                serial::clear_buffers(port);
            }
            Err(e) => return Err(e),
        }
    }
}

/// Пинг `cWAY`: возвращает `None`, если ответ без маркера `PhiPass`
/// (на порту сидит что-то другое), и `Some(info)` - если это Kakadu.
pub fn send_way(port: &mut dyn SerialPort, settings: &ProtocolSettings) -> Result<Option<DeviceInfo>, CoreError> {
    let answer = send_with_retry(port, PING_COMMAND, settings)?;
    if !answer.contains(DEVICE_MARKER) {
        log::debug!("пинг: ответ без маркера PhiPass - порт не Kakadu");
        return Ok(None);
    }
    Ok(Some(parse_device_info(&answer)))
}

/// Читает накопившийся ответ как текст (для проверок `PIN`/`OK`).
fn read_text(port: &mut dyn SerialPort, settings: &ProtocolSettings) -> Result<String, CoreError> {
    let answer = serial::read_available(port, settings.read_timeout)?;
    if answer.is_empty() {
        return Err(CoreError::DeviceTimeout);
    }
    Ok(String::from_utf8_lossy(&answer).trim().to_string())
}

/// Скачивает все строки с устройства: `cNUM` → `cGET` → PIN → поток данных.
///
/// Количество строк приходит 2 байтами big-endian; поток - ровно
/// `count * DEVICE_ROW_SIZE` байт. PIN проверяется по длине/символам,
/// но ни при каких условиях не попадает в сообщения об ошибках.
pub fn download_rows(
    port: &mut dyn SerialPort,
    settings: &ProtocolSettings,
    pin: &str,
) -> Result<Vec<Vec<u8>>, CoreError> {
    validate_pin(pin)?;
    log::info!("чтение строк с устройства: cNUM → cGET → PIN → поток данных");

    // 1. Сколько строк на устройстве.
    log::debug!("отправка: команда {NUM_COMMAND} (hex: {})", bytes_hex(NUM_COMMAND.as_bytes()));
    port.write_all(NUM_COMMAND.as_bytes())
        .map_err(|e| CoreError::DeviceError(format!("write failed: {e}")))?;
    let count_bytes = serial::read_exact(port, 2, settings.read_timeout)?;
    let count = u16::from_be_bytes([count_bytes[0], count_bytes[1]]) as usize;
    log::debug!(
        "получение: строк на устройстве: {count} (байты счётчика: {:x?})",
        &count_bytes[..]
    );

    // 2. Режим чтения: устройство просит PIN.
    log::debug!("отправка: команда {GET_COMMAND} (hex: {})", bytes_hex(GET_COMMAND.as_bytes()));
    port.write_all(GET_COMMAND.as_bytes())
        .map_err(|e| CoreError::DeviceError(format!("write failed: {e}")))?;
    let prompt = read_text(port, settings)?;
    let prompt_preview = prompt.chars().take(20).collect::<String>();
    log::debug!("получение: устройство запросило PIN (ответ: «{prompt_preview}»)");
    if !prompt.contains("PIN") {
        log::warn!("получение: устройство не запросило PIN (ответ: «{prompt_preview}»)");
        return Err(CoreError::DeviceError(format!(
            "device did not ask for PIN (answered: {prompt_preview})"
        )));
    }

    // 3. Отправляем PIN (значение НЕ логируется!).
    log::debug!("отправка: PIN синхронизации (значение не логируется)");
    port.write_all(pin.as_bytes())
        .map_err(|e| CoreError::DeviceError(format!("write failed: {e}")))?;

    // 4. Поток данных: count строк по DEVICE_ROW_SIZE байт.
    let total = count.checked_mul(DEVICE_ROW_SIZE)
        .ok_or_else(|| CoreError::DeviceError("device row count overflow".into()))?;
    log::debug!(
        "чтение: поток данных {total} байт ({} строк × {DEVICE_ROW_SIZE} байт)",
        count
    );
    let data = serial::read_exact(port, total, settings.read_timeout)?;

    let mut rows = Vec::with_capacity(count);
    for chunk in data.chunks_exact(DEVICE_ROW_SIZE) {
        rows.push(chunk.to_vec());
    }
    log::info!("получение: с устройства принято {} строк", rows.len());
    Ok(rows)
}

/// xxd-подобный дамп строки устройства для журнала: смещение, 16 байт
/// hex и ascii-превью на каждую строку дампа. Поле пароля (байты
/// 100..148) не логируется: в hex-колонке скрыто как «??», в ascii -
/// точки. Остальные байты (id, pid, название, логин, url) видны целиком.
fn row_dump(row: &[u8]) -> String {
    const PASSWORD: std::ops::Range<usize> = 100..148;
    let mut out = String::with_capacity(row.len() * 5 + 32);
    for (chunk_idx, chunk) in row.chunks(16).enumerate() {
        let base = chunk_idx * 16;
        let mut hex = String::new();
        let mut ascii = String::new();
        for (j, &b) in chunk.iter().enumerate() {
            let pos = base + j;
            if PASSWORD.contains(&pos) {
                hex.push_str("?? ");
                ascii.push('.');
            } else {
                hex.push_str(&format!("{b:02x} "));
                ascii.push(if (0x20..=0x7e).contains(&b) { b as char } else { '.' });
            }
        }
        out.push_str(&format!("{base:04x}  {hex}|{ascii}|\n"));
    }
    out
}

/// Выгружает строки на устройство: `cSET` → `PIN` → PIN → `OK` →
/// счётчик (каждый байт эхо-отвечается) → строки (подтверждение после каждой).
///
/// При неверном PIN устройство отвечает числом - остаток попыток
/// считается как `MAX_SYNC_ATTEMPTS − ответ`.
pub fn upload_rows(
    port: &mut dyn SerialPort,
    settings: &ProtocolSettings,
    pin: &str,
    rows: &[Vec<u8>],
) -> Result<(), CoreError> {
    validate_pin(pin)?;
    if rows.len() > u16::MAX as usize {
        return Err(CoreError::InvalidInput(format!(
            "too many device rows: {} (max {})",
            rows.len(),
            u16::MAX
        )));
    }
    for row in rows {
        if row.len() != DEVICE_ROW_SIZE {
            return Err(CoreError::InvalidInput(format!(
                "device row has {} bytes, expected {DEVICE_ROW_SIZE}",
                row.len()
            )));
        }
    }

    log::info!(
        "запись {} строк на устройство: cSET → PIN → OK → счётчик → строки",
        rows.len()
    );

    // 1. Режим записи: устройство просит PIN.
    log::debug!("отправка: команда {SET_COMMAND} (hex: {})", bytes_hex(SET_COMMAND.as_bytes()));
    port.write_all(SET_COMMAND.as_bytes())
        .map_err(|e| CoreError::DeviceError(format!("write failed: {e}")))?;
    let prompt = read_text(port, settings)?;
    let prompt_preview = prompt.chars().take(20).collect::<String>();
    log::debug!("получение: устройство запросило PIN (ответ: «{prompt_preview}»)");
    if !prompt.contains("PIN") {
        log::warn!("получение: устройство не запросило PIN (ответ: «{prompt_preview}»)");
        return Err(CoreError::DeviceError(format!(
            "device did not ask for PIN (answered: {prompt_preview})"
        )));
    }

    // 2. PIN → ждём «OK» (значение PIN НЕ логируется!).
    log::debug!("отправка: PIN синхронизации (значение не логируется)");
    port.write_all(pin.as_bytes())
        .map_err(|e| CoreError::DeviceError(format!("write failed: {e}")))?;
    let answer = read_text(port, settings)?;
    let answer_preview = answer.chars().take(20).collect::<String>();
    log::debug!("получение: ответ на PIN: «{answer_preview}»");
    if !answer.contains("OK") {
        // Числовой ответ - счётчик ошибок: остаток попыток = 15 − ответ.
        let detail = match answer.parse::<i64>() {
            Ok(n) => format!(
                "attempts left: {}",
                (MAX_SYNC_ATTEMPTS - n).max(0)
            ),
            Err(_) => answer_preview,
        };
        log::warn!("устройство отклонило PIN синхронизации: {detail}");
        return Err(CoreError::DeviceError(format!(
            "device rejected sync PIN ({detail})"
        )));
    }

    // 3. Количество строк: два байта big-endian, устройство эхо-отвечает
    //    каждый байт отдельно.
    let count = rows.len() as u16;
    log::debug!("отправка: количество строк {count} (2 байта, каждый эхо-отвечается)");
    for byte in count.to_be_bytes() {
        log::debug!("отправка: байт счётчика {byte:#04x}, ждём эхо");
        port.write_all(&[byte])
            .map_err(|e| CoreError::DeviceError(format!("write failed: {e}")))?;
        let echo = serial::read_available(port, settings.read_timeout)?;
        if echo.is_empty() {
            log::warn!("получение: нет эхо на байт счётчика {byte:#04x}");
            return Err(CoreError::DeviceError(format!(
                "device did not echo count byte {byte:#04x}"
            )));
        }
        if echo[0] != byte {
            log::warn!(
                "получение: эхо байта счётчика не совпало: отправлен {byte:#04x}, получен {:02x}",
                echo[0]
            );
            return Err(CoreError::DeviceError(format!(
                "device did not echo count byte {byte:#04x}"
            )));
        }
        log::debug!("получение: байт счётчика {byte:#04x} эхо-отвечен");
    }

    // 4. Каждая строка + подтверждение (проверяем только факт ответа -
    //    значение байта не проверяется).
    //    Ждём подтверждение до 20 секунд на строку (2000 × 10 мс) -
    //    устройство может отвечать медленно, особенно на первую строку.
    //    Номер строки в тексте ошибки нужен для диагностики на реальном
    //    устройстве.
    const ROW_ACK_TIMEOUT: Duration = Duration::from_secs(20);
    // Строку устройство стабильно подтверждает, когда байты приходят
    // порциями с паузами (оригинальный менеджер пишет по одному байту).
    // Пакетная запись всей 196-байтной строки подтверждением не
    // завершается - передача встаёт после первой строки (проверено на
    // реальном устройстве). Пауза 1 мс между байтами: строка «прозраёт»
    // за ~0.2 с, что в разы медленнее темпа оригинального менеджера.
    const ROW_BYTE_GAP: Duration = Duration::from_millis(1);
    for (i, row) in rows.iter().enumerate() {
        // id/pid строки - первые 4 байта; только для диагностики журнала.
        let row_id = u16::from_be_bytes([row[0], row[1]]);
        let row_pid = u16::from_be_bytes([row[2], row[3]]);
        log::debug!(
            "отправка: строка {}/{}: {} байт, id устройства={row_id}, pid={row_pid}",
            i + 1,
            rows.len(),
            row.len()
        );
        // Полный дамп байтов, которые уходят устройству (пароль скрыт).
        log::debug!(
            "дамп строки {}/{} - байты, которые уходят устройству (поле пароля, байты 100..147, скрыто как «??»):\n{}",
            i + 1,
            rows.len(),
            row_dump(row)
        );
        // Побайтовая передача строки с паузой между байтами (темп
        // оригинального менеджера) - иначе устройство строку не подтверждает.
        for &byte in row.iter() {
            port.write_all(&[byte])
                .map_err(|e| CoreError::DeviceError(format!("write failed: {e}")))?;
            std::thread::sleep(ROW_BYTE_GAP);
        }
        log::debug!(
            "ожидание подтверждения строки {}/{} (до {} с)",
            i + 1,
            rows.len(),
            ROW_ACK_TIMEOUT.as_secs()
        );
        let ack = serial::read_available(port, ROW_ACK_TIMEOUT)?;
        if ack.is_empty() {
            log::warn!(
                "строка {}/{} не подтверждена: нет ответа за {} с",
                i + 1,
                rows.len(),
                ROW_ACK_TIMEOUT.as_secs()
            );
            return Err(CoreError::DeviceError(format!(
                "устройство не подтвердило строку {} из {} (нет ответа за 20 с)",
                i + 1,
                rows.len()
            )));
        }
        log::debug!(
            "получение: строка {}/{} подтверждена (принято {} байт)",
            i + 1,
            rows.len(),
            ack.len()
        );
    }
    log::info!("запись завершена: все {} строк записаны и подтверждены", rows.len());
    Ok(())
}

/// Разбор ответа `cWAY`: ищем поле `Rows=<число>`.
pub fn parse_device_info(raw: &str) -> DeviceInfo {
    let rows = raw
        .split('\n')
        .find_map(|line| {
            let pos = line.find("Rows=")?;
            let value: String = line[pos + 5..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            value.parse::<u32>().ok()
        });
    DeviceInfo {
        rows,
        raw: raw.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_device_answer() {
        // Реальный ответ устройства на cWAY: «PhiPass|v<версия>».
        let info = parse_device_info("PhiPass|v1.2.3");
        assert_eq!(info.rows, None); // поле Rows=<n> устройство не шлёт
        assert_eq!(info.raw, "PhiPass|v1.2.3");
    }

    #[test]
    fn rows_are_optional() {
        let info = parse_device_info("PhiPass");
        assert_eq!(info.rows, None);
    }

    #[test]
    fn row_dump_masks_password_and_shows_rest() {
        // Синтетическая строка 196 байт: id=1, pid=0, название «Root»,
        // поле пароля (100..148) заполнено маркером 0xAB.
        let mut row = vec![0u8; DEVICE_ROW_SIZE];
        row[0..2].copy_from_slice(&1u16.to_be_bytes());
        row[2..4].copy_from_slice(&0u16.to_be_bytes());
        row[4..8].copy_from_slice(b"Root");
        row[100..148].fill(0xAB);
        let dump = row_dump(&row);
        // Пароль не просачивается в журнал: hex-байты 0xAB отсутствуют.
        assert!(!dump.contains("ab "));
        // Остальные поля видны целиком: id/pid и название «Root».
        assert!(dump.contains("00 01 00 00"));
        assert!(dump.contains("52 6f 6f 74"));
        assert!(dump.contains("Root"));
        // Скрытая зона помечена «??».
        assert!(dump.contains("?? "));
        // 196 байт = 12 полных строк по 16 + неполная из 4 байт.
        assert_eq!(dump.lines().count(), 13);
        // Смещения дампированы: последняя строка начинается с 00c0 (192).
        assert!(dump.contains("00c0"));
    }
}
