//! Простое логирование для диагностики обмена с устройством.
//!
//! Библиотеки ядра и драйвера печатают шаги через макросы крейта `log`
//! (`debug!`/`info!`/`warn!`), а исполняемые файлы (`ara-cli`, `ara-bridge`)
//! вызывают [`init`] в самом начале `main`.
//!
//! Два приёмника логов:
//! - **stderr** - фильтр берётся из переменной окружения `RUST_LOG`
//!   (`trace`/`debug`/`info`/`warn`/`error`; по умолчанию `info`);
//! - **файл `ara.log`** в текущем каталоге (путь можно задать переменной
//!   `ARA_LOG_FILE`) - принимает все записи без фильтра. Файл перезаписывается
//!   при каждом запуске, так что в нём всегда один полный прогон.
//!
//! ВАЖНО: значения PIN-синхронизации и пароли записей никогда не логируются -
//! трассировка оперирует только метаданными (номера строк, id, длины полей).

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use log::{Level, LevelFilter, Log, Metadata, Record, set_boxed_logger, set_max_level};

/// Инициализация логирования: файл + stderr. Вызывается один раз в `main`
/// каждого исполняемого файла. Повторный вызов игнорируется (лог-ер глобальный).
pub fn init() {
    let stderr_level = level_from_env();
    let path = std::env::var_os("ARA_LOG_FILE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("ara.log"));
    // Файл пересоздаём: в журнале всегда один свежий прогон, а не копилка лет.
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&path)
        .ok();
    // Запоминаем до перемещения: сам File уедет внутрь логгера.
    let file_opened = file.is_some();
    let logger = DualLogger {
        file: Mutex::new(file),
        stderr_level,
    };
    // Если логгер уже установлен (второй вызов) - тихо продолжаем.
    let _ = set_boxed_logger(Box::new(logger));
    set_max_level(LevelFilter::Trace);
    if file_opened {
        log::info!(
            "логирование включено: журнал {path:?}, stderr до уровня {stderr_level} (RUST_LOG)"
        );
    } else {
        log::info!(
            "логирование включено: только stderr до уровня {stderr_level} (файл {path:?} не открыт)"
        );
    }
}

/// Уровень stderr из `RUST_LOG`: точное совпадение с именем уровня,
/// иначе по умолчанию `info`.
fn level_from_env() -> LevelFilter {
    let raw = std::env::var("RUST_LOG").unwrap_or_default();
    match raw.trim().to_ascii_lowercase().as_str() {
        "trace" => LevelFilter::Trace,
        "debug" => LevelFilter::Debug,
        "info" => LevelFilter::Info,
        "warn" => LevelFilter::Warn,
        "error" => LevelFilter::Error,
        _ => LevelFilter::Info,
    }
}

/// Логгер с двумя приёмниками: файл (всё подряд) и stderr (с фильтром).
struct DualLogger {
    file: Mutex<Option<File>>,
    stderr_level: LevelFilter,
}

impl Log for DualLogger {
    /// Принимать все записи: файл получает всё, stderr отфильтрует сам.
    fn enabled(&self, _metadata: &Metadata) -> bool {
        true
    }

    fn log(&self, record: &Record) {
        let line = format!(
            "[{} {} {}] {}",
            timestamp(),
            record.level(),
            record.target(),
            record.args()
        );
        // Файл: пишем всё; ошибки ввода-вывода игнорируем (журнал не роняет
        // основную работу).
        if let Some(file) = &mut *self.file.lock().unwrap_or_else(|e| e.into_inner()) {
            let _ = writeln!(file, "{line}");
            let _ = file.flush();
        }
        // stderr: только записи не ниже фильтра (Off - ничего).
        if stderr_allows(record.level(), self.stderr_level) {
            eprintln!("{line}");
        }
    }

    fn flush(&self) {
        if let Some(file) = &mut *self.file.lock().unwrap_or_else(|e| e.into_inner()) {
            let _ = file.flush();
        }
    }
}

/// Пропускать ли запись уровня `level` в stderr при фильтре `filter`.
/// Явное сравнение вместо Ord: порядок у `log::Level` неочевиден.
fn stderr_allows(level: Level, filter: LevelFilter) -> bool {
    match filter {
        LevelFilter::Off => false,
        LevelFilter::Error => level == Level::Error,
        LevelFilter::Warn => matches!(level, Level::Warn | Level::Error),
        LevelFilter::Info => matches!(level, Level::Info | Level::Warn | Level::Error),
        LevelFilter::Debug => matches!(level, Level::Debug | Level::Info | Level::Warn | Level::Error),
        LevelFilter::Trace => true,
    }
}

/// Метка времени `[ГГГГ-ММ-ДД ЧЧ:ММ:СС.мс]` по UTC - без внешних крейтов.
fn timestamp() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    let secs = now.as_secs();
    let (year, month, day) = civil_from_days((secs / 86_400) as i64);
    let sec_of_day = secs % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}.{:03}",
        sec_of_day / 3600,
        (sec_of_day % 3600) / 60,
        sec_of_day % 60,
        now.subsec_millis()
    )
}

/// Дата (год, месяц, день) по числу дней с эпохи UNIX (алгоритм Хиннанта,
/// обратный `days_from_civil`; epoch = 1970-01-01).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    (year + i64::from(month <= 2), month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_is_1970_01_01() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
    }

    #[test]
    fn known_dates() {
        // 2026-12-24 (день 20811 от эпохи) и високосный 2000-02-29.
        assert_eq!(civil_from_days(20_811), (2026, 12, 24));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(20_454), (2026, 1, 1));
    }

    #[test]
    fn timestamp_has_expected_shape() {
        let ts = timestamp();
        assert_eq!(ts.len(), 23); // «ГГГГ-ММ-ДД ЧЧ:ММ:СС.мс»
        assert!(ts.contains('-'));
        assert!(ts.contains(':'));
    }
}