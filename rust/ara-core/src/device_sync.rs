//! Формат обмена записями с аппаратным менеджером паролей «Crypto Kakadu».
//!
//! Команды обмена: cWAY/cNUM/cGET/cSET (Manager 2.3.1). Схема id строк -
//! как в оригинальном менеджере (0-базовые id на устройстве, корень не
//! отправляется): см. блок «Схема id» ниже.
//!
//! - `cWAY`  - пинг; ответ содержит маркер `PhiPass` и версию;
//! - `cNUM`  - сколько строк по 196 байт лежит на устройстве
//!             (ответ - 2 байта, big-endian);
//! - `cGET`  - режим чтения: устройство отвечает `PIN`, мы шлём 4-значный
//!             PIN-синхронизации, оно выдаёт `count * 196` байт;
//! - `cSET`  - режим записи: `PIN` → PIN → `OK`, затем количество строк
//!             (2 байта, каждый эхо-отвечается устройством) и сами строки
//!             (после каждой - подтверждение).
//!
//! Каждая строка - ровно [`DEVICE_ROW_SIZE`] байт. Текстовые поля кодируются
//! в Windows-1251, числовые - 2 байта big-endian, неиспользованные байты -
//! нули. Строка является «группой» (папкой), если её байт `[52] == 0`.
//!
//! ```text
//! Строка группы (196 байт):
//!   [0..2]    id папки на устройстве (0-базовый: json_id − 1)
//!   [2..4]    pid на устройстве (0-базовый: id родителя − 1; дети корня - 0)
//!   [4..52]   название, CP1251, zero-padding
//!   [52..196] нули
//!
//! Строка записи (196 байт):
//!   [0..2]    id записи на устройстве
//!   [2..4]    pid (0-базовый: id папки-владельца − 1)
//!   [4..52]   название (name)
//!   [52..100] логин + байт-символ в конце
//!   [100..148] пароль + байт-символ в конце
//!   [148..196] URL + байт-символ в конце
//! ```
//!
//! Схема id (0-базовая на устройстве, как в оригинальном менеджере):
//! корневая папка НА УСТРОЙСТВО НЕ ОТПРАВЛЯЕТСЯ - устройство хранит её
//! неявно (в хранилище это `(id 1, pid 0)`). Остальные папки пишутся со
//! сдвигом на −1: «Работа» с json-id 2 уходит как `(id 1, pid 0)`.
//! Id записей на устройстве = `last_group_id + json_record_id − 1`,
//! где `last_group_id` - максимальный id папки в хранилище (включая корень);
//! pid записи - id папки-владельца со сдвигом на −1 (запись в корне ⇒ pid 0).
//! Отправленное количество строк = число строк без корня (в оригинальном
//! менеджере это `getRowCount() − 1`). Обратное преобразование - при чтении:
//! id/pid увеличиваются на 1, корень дорисовывается синтетически.
//!
//! Байты-символы полей: `0x00` - ничего, `0x09` - TAB, `0x0A` - ENTER
//! (при чтении ENTER иногда приходит как `0x0E`). См. [`TrailingSymbol`].

use encoding_rs::WINDOWS_1251;

use crate::error::CoreError;
use crate::models::{Group, Record, TrailingSymbol};
use crate::vault::ROOT_GROUP_ID;

pub const PING_COMMAND: &str = "cWAY";
pub const SET_COMMAND: &str = "cSET";
pub const NUM_COMMAND: &str = "cNUM";
pub const GET_COMMAND: &str = "cGET";
pub const DEVICE_MARKER: &str = "PhiPass";

/// Размер строки обмена с устройством, байт.
pub const DEVICE_ROW_SIZE: usize = 196;
/// Размер одного текстового поля строки, байт.
pub const FIELD_SIZE: usize = 48;
/// Длина PIN-синхронизации (ровно 4 цифры, как требует оригинальный менеджер).
pub const PIN_LEN: usize = 4;
/// Сколько попыток ввода PIN даёт устройство (максимальный счётчик - 15).
pub const MAX_SYNC_ATTEMPTS: i64 = 15;

/// Проверяет PIN-синхронизации: ровно [`PIN_LEN`] ASCII-цифр.
pub fn validate_pin(pin: &str) -> Result<(), CoreError> {
    let bytes = pin.as_bytes();
    if bytes.len() != PIN_LEN || !bytes.iter().all(u8::is_ascii_digit) {
        return Err(CoreError::InvalidInput(format!(
            "sync PIN must be exactly {PIN_LEN} ASCII digits"
        )));
    }
    Ok(())
}

/// Строит строки устройства из папок и записей хранилища.
///
/// Корневая папка НЕ отправляется: устройство хранит её неявно (так устроен
/// оригинальный менеджер - see `getPrepareGroupArray`, который исключает
/// папку с id 1 и сдвигает все id/pid на −1). Остальные папки пишутся
/// 0-базовыми id: «Работа» с json-id 2 уходит как `(id 1, pid 0)`.
/// Хранилище всегда содержит корень, поэтому выгружать на устройство есть
/// что даже без записей (пустое хранилище ⇒ 0 строк).
/// Ошибки: слишком много строк или id за пределы 16 бит (устройство
/// физически не может их принять).
pub fn build_device_rows(groups: &[Group], records: &[Record]) -> Result<Vec<Vec<u8>>, CoreError> {
    log::debug!(
        "сборка строк устройства: в хранилище {} папок, {} записей",
        groups.len(),
        records.len()
    );
    // Папки: корень пропускается, у остальных id/pid сдвинуты на −1
    // (устройство хранит 0-базовые id; дети корня получают pid 0).
    let mut rows: Vec<Vec<u8>> = Vec::with_capacity(groups.len() + records.len());
    for group in groups {
        if group.id == ROOT_GROUP_ID {
            continue; // корень на устройстве неявный
        }
        let device_id = checked_device_id(group.id.saturating_sub(1), "group id")?;
        let device_pid = checked_device_id(group.pid.saturating_sub(1), "group pid")?;
        let mut row = vec![0u8; DEVICE_ROW_SIZE];
        row[0..2].copy_from_slice(&device_id.to_be_bytes());
        row[2..4].copy_from_slice(&device_pid.to_be_bytes());
        // Название папки: символ не нужен - весь отведённый объём.
        write_cp1251(&mut row[4..4 + FIELD_SIZE], &group.title);
        log::debug!(
            "строка {}: папка «{}» (устр. id={device_id}, pid={device_pid})",
            rows.len() + 1,
            group.title
        );
        rows.push(row);
    }

    // Записи: device_id = last_group_id + json_id − 1 (после всех папок),
    // device_pid = id папки-владельца − 1 (запись в корне ⇒ device pid 0).
    let last_group_id = groups.iter().map(|g| g.id).max().unwrap_or(ROOT_GROUP_ID);
    let id_base = last_group_id.saturating_sub(1);
    for record in records {
        let device_id = checked_device_id(
            id_base
                .checked_add(record.id)
                .ok_or_else(|| CoreError::InvalidInput("record id exceeds device range".into()))?,
            "record id",
        )?;
        let device_pid = checked_device_id(record.pid.saturating_sub(1), "record pid")?;
        let mut row = vec![0u8; DEVICE_ROW_SIZE];
        row[0..2].copy_from_slice(&device_id.to_be_bytes());
        row[2..4].copy_from_slice(&device_pid.to_be_bytes());
        // Название (name) - без символа.
        write_cp1251(&mut row[4..4 + FIELD_SIZE], &record.title);
        // Логин/пароль/URL - с байтом-символом в конце.
        write_symbol_field(&mut row[52..52 + FIELD_SIZE], &record.login, record.after_login.to_wire());
        write_symbol_field(&mut row[100..100 + FIELD_SIZE], &record.password, record.after_password.to_wire());
        write_symbol_field(&mut row[148..148 + FIELD_SIZE], &record.url, record.after_url.to_wire());
        // Содержимое полей (логин/пароль/URL) в журнал НЕ пишем - только
        // длины; id и название нужны для сверки с устройством.
        log::debug!(
            "строка {}: запись «{}» (устр. id={device_id}, pid={device_pid}, \
             владелец id={}; логин {} симв., пароль {} симв., url {} симв.)",
            rows.len() + 1,
            record.title,
            record.pid,
            record.login.len(),
            record.password.len(),
            record.url.len()
        );
        rows.push(row);
    }

    // Количество строк умещается в 2 байта big-endian.
    if rows.len() > u16::MAX as usize {
        return Err(CoreError::InvalidInput(format!(
            "too many device rows: {} (max {})",
            rows.len(),
            u16::MAX
        )));
    }
    log::debug!("всего строк для устройства: {}", rows.len());
    Ok(rows)
}

/// Приводит id к 16 битам или возвращает ошибку (тихой порчи данных не будет).
fn checked_device_id(value: u32, what: &str) -> Result<u16, CoreError> {
    u16::try_from(value).map_err(|_| CoreError::InvalidInput(format!("{what} {value} exceeds device range")))
}

/// Кодирует `text` в Windows-1251 и пишет в поле (неиспользованное - нули).
fn write_cp1251(field: &mut [u8], text: &str) {
    let mut buf = Vec::with_capacity(field.len());
    encode_cp1251(text, &mut buf);
    buf.truncate(field.len());
    field[..buf.len()].copy_from_slice(&buf);
}

/// Пишет текстовое поле с байтом-символом в конце. Если текст целиком
/// заполняет поле, символ опускается (так устроено устройство).
fn write_symbol_field(field: &mut [u8], text: &str, symbol: u8) {
    let mut buf = Vec::with_capacity(field.len());
    encode_cp1251(text, &mut buf);
    if buf.len() < field.len() {
        // Символ влезает: текст + байт-символ.
        field[..buf.len()].copy_from_slice(&buf);
        field[buf.len()] = symbol;
    } else {
        // Поле забито текстом - символ опускаем.
        buf.truncate(field.len());
        field[..buf.len()].copy_from_slice(&buf);
    }
}

/// Кодирует строку в CP1251; символы, которых нет в кодировке, - «?»
/// (fallback для Windows-1251 - 0x3F, как и у оригинального менеджера).
fn encode_cp1251(text: &str, out: &mut Vec<u8>) {
    let (cow, _, _) = WINDOWS_1251.encode(text); // неподходящие символы заменяются «?»
    out.extend_from_slice(&cow);
}

/// Декодирует поле CP1251 до первого нуля (окончание текста).
fn decode_field(field: &[u8]) -> String {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    let (cow, _, _) = WINDOWS_1251.decode(&field[..end]);
    cow.into_owned()
}

/// Разбирает текстовое поле с байтом-символом в конце: текст заканчивается
/// на первом служебном байте (0x00/0x09/0x0A/0x0E), за ним идёт символ.
/// Если поле забито текстом - символ не задан.
fn split_symbol_field(field: &[u8]) -> (String, TrailingSymbol) {
    let end = field
        .iter()
        .position(|&b| matches!(b, 0x00 | 0x09 | 0x0A | 0x0E))
        .unwrap_or(field.len());
    let (cow, _, _) = WINDOWS_1251.decode(&field[..end]);
    let symbol = if end < field.len() { decode_symbol(field[end]) } else { TrailingSymbol::None };
    (cow.into_owned(), symbol)
}

/// Разбирает байт-символ: `0x00`/`0x09`/`0x0A`/`0x0E`; прочее - «ничего»
/// (устройство могло записать неизвестный код - не роняем чтение).
fn decode_symbol(byte: u8) -> TrailingSymbol {
    match byte {
        0x00 => TrailingSymbol::None,
        0x09 => TrailingSymbol::Tab,
        0x0A | 0x0E => TrailingSymbol::Enter,
        _ => TrailingSymbol::None,
    }
}

/// Парсит строки устройства в папки и записи хранилища.
///
/// Строки групп (байт `[52] == 0`) дают папки; строки записей - записи.
/// Устройство хранит 0-базовые id и НЕ хранит корень: id/pid строк
/// увеличиваются на 1, корень дорисовывается синтетически `(id 1, pid 0)`.
/// Id записи = device_id − максимальный device-id папки (обратная формула
/// сборки); pid записи = device_pid + 1.
///
/// ВНИМАНИЕ: строки, записанные СТАРОЙ версией ядра (1-базовая схема с
/// явной строкой корня), разбираются некорректно - перепишите данные
/// на устройство новой версией.
pub fn parse_device_rows(rows: &[Vec<u8>]) -> Result<(Vec<Group>, Vec<Record>), CoreError> {
    // Сначала собираем «сырые» записи - их id пересчитываются только после
    // разбора групп (нужен максимальный id папки).
    struct RawRecord {
        device_id: u16,
        device_pid: u16,
        title: String,
        login: String,
        password: String,
        url: String,
        after_login: TrailingSymbol,
        after_password: TrailingSymbol,
        after_url: TrailingSymbol,
    }

    log::debug!("разбор строк устройства: получено {} строк", rows.len());

    let mut groups: Vec<Group> = Vec::new();
    let mut raw_records: Vec<RawRecord> = Vec::new();
    let mut max_device_group_id: u16 = 0;

    for (index, row) in rows.iter().enumerate() {
        if row.len() != DEVICE_ROW_SIZE {
            return Err(CoreError::Parse(format!(
                "device row has {} bytes, expected {DEVICE_ROW_SIZE}",
                row.len()
            )));
        }
        let device_id = u16::from_be_bytes([row[0], row[1]]);
        let device_pid = u16::from_be_bytes([row[2], row[3]]);
        if row[52] == 0 {
            // Строка группы: название в [4..52], дальше нули.
            let title = decode_field(&row[4..4 + FIELD_SIZE]);
            if title.is_empty() {
                return Err(CoreError::Parse("device group row has empty title".into()));
            }
            // Устройство хранит 0-базовые id: json id/pid = device + 1.
            // Дети корня (device pid 0) получают pid 1 = id корня.
            let id = u32::from(device_id) + 1;
            let pid = u32::from(device_pid) + 1;
            log::debug!(
                "строка {}: папка «{}» (устр. id={device_id}, pid={device_pid}) \
                 → хранилище id={id}, pid={pid}",
                index + 1,
                title
            );
            groups.push(Group { id, pid, title });
            max_device_group_id = max_device_group_id.max(device_id);
        } else {
            // Строка записи: name, login+sym, password+sym, url+sym.
            let title = decode_field(&row[4..4 + FIELD_SIZE]);
            let (login, after_login) = split_symbol_field(&row[52..52 + FIELD_SIZE]);
            let (password, after_password) = split_symbol_field(&row[100..100 + FIELD_SIZE]);
            let (url, after_url) = split_symbol_field(&row[148..148 + FIELD_SIZE]);
            log::debug!(
                "строка {}: запись «{}» (устр. id={device_id}, pid={device_pid})",
                index + 1,
                title
            );
            raw_records.push(RawRecord {
                device_id,
                device_pid,
                title,
                login,
                password,
                url,
                after_login,
                after_password,
                after_url,
            });
        }
    }

    // Корень на устройство не отправляется, поэтому device его не присылает
    // и папка дорисовывается синтетически (как в оригинальном менеджере).
    if !groups.iter().any(|g| g.id == ROOT_GROUP_ID) {
        log::debug!("устройство не прислало корень - дорисовываем синтетический");
        groups.push(Group {
            id: ROOT_GROUP_ID,
            pid: 0,
            title: "Root".to_string(),
        });
    }

    // Обратное преобразование id записей (прямая формула сборки:
    // device_id = last_group_id + json_id − 1, где last_group_id =
    // max_device_group_id + 1) ⇒ json_id = device_id − max_device_group_id.
    let mut records: Vec<Record> = Vec::with_capacity(raw_records.len());
    for raw in raw_records {
        let json_id = u32::from(raw.device_id).saturating_sub(u32::from(max_device_group_id));
        // pid на устройстве 0-базовый: json pid = device pid + 1
        // (device pid 0 ⇒ pid 1 = корень).
        let json_pid = u32::from(raw.device_pid) + 1;
        records.push(Record {
            id: json_id.max(1),
            pid: json_pid,
            title: raw.title,
            login: raw.login,
            password: raw.password,
            url: raw.url,
            after_login: raw.after_login,
            after_password: raw.after_password,
            after_url: raw.after_url,
        });
    }

    log::debug!(
        "разбор завершён: {} папок, {} записей",
        groups.len(),
        records.len()
    );
    Ok((groups, records))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn sample_vault() -> (Vec<Group>, Vec<Record>) {
        let groups = vec![
            Group { id: ROOT_GROUP_ID, pid: 0, title: "Root".into() },
            Group { id: 2, pid: 1, title: "Работа".into() },
            Group { id: 3, pid: 2, title: "Bank".into() },
        ];
        let records = vec![
            Record {
                id: 1,
                pid: 2,
                title: "GitHub".into(),
                login: "user@example.com".into(),
                password: "secret".into(),
                url: "https://github.com".into(),
                after_login: TrailingSymbol::Tab,
                after_password: TrailingSymbol::Enter,
                after_url: TrailingSymbol::None,
            },
            Record {
                id: 2,
                pid: 0, // запись прямо в корне
                title: "Test".into(),
                login: "a".into(),
                password: "b".into(),
                url: "".into(),
                after_login: TrailingSymbol::None,
                after_password: TrailingSymbol::None,
                after_url: TrailingSymbol::None,
            },
        ];
        (groups, records)
    }

    #[test]
    fn build_rows_have_fixed_size_and_group_marker() {
        let (groups, records) = sample_vault();
        let rows = build_device_rows(&groups, &records).unwrap();
        // Корень НЕ отправляется: 2 папки + 2 записи.
        assert_eq!(rows.len(), 4);
        assert!(rows.iter().all(|r| r.len() == DEVICE_ROW_SIZE));
        // Первая строка - папка «Работа»: (id 1, pid 0) - 0-базовые id
        // устройства (json id 2 − 1, pid 1 − 1), это группа.
        assert_eq!(&rows[0][0..2], &[0x00, 0x01]);
        assert_eq!(&rows[0][2..4], &[0x00, 0x00]);
        assert_eq!(rows[0][52], 0);
        // Вторая строка - папка «Bank»: (id 2, pid 1).
        assert_eq!(&rows[1][0..2], &[0x00, 0x02]);
        assert_eq!(&rows[1][2..4], &[0x00, 0x01]);
    }

    #[test]
    fn root_only_vault_sends_no_rows() {
        // Только корень: на устройство не уходит НИ ОДНОЙ строки
        // (корень на устройстве неявный - как в оригинальном менеджере).
        let groups = vec![Group { id: ROOT_GROUP_ID, pid: 0, title: "Root".into() }];
        let rows = build_device_rows(&groups, &[]).unwrap();
        assert!(rows.is_empty());
    }

    #[test]
    fn records_follow_groups_and_carry_symbols() {
        let (groups, records) = sample_vault();
        let rows = build_device_rows(&groups, &records).unwrap();
        // last_group_id = 3 => device_id первой записи = 3 + 1 − 1 = 3,
        // device pid = 2 − 1 = 1. Порядок строк: «Работа», «Bank», записи.
        let record_row = &rows[2];
        assert_eq!(&record_row[0..2], &[0x00, 0x03]);
        assert_eq!(&record_row[2..4], &[0x00, 0x01]);
        // Строка записи НЕ может быть группой: после названия есть логин.
        assert_ne!(record_row[52], 0);
        // После «user@example.com» (16 байт) идёт TAB (0x09).
        assert_eq!(record_row[52 + 16], 0x09);
    }

    #[test]
    fn roundtrip_groups_and_records() {
        let (groups, records) = sample_vault();
        let rows = build_device_rows(&groups, &records).unwrap();
        let (parsed_groups, parsed_records) = parse_device_rows(&rows).unwrap();

        // Папки: id/pid восстановлены со сдвигом +1, корень дорисован
        // синтетически (устройство его не хранит).
        assert_eq!(parsed_groups.len(), groups.len());
        let by_id: HashMap<u32, &Group> = parsed_groups.iter().map(|g| (g.id, g)).collect();
        for g in &groups {
            let p = by_id.get(&g.id).expect("group lost");
            assert_eq!(p.title, g.title);
            assert_eq!(p.pid, g.pid);
        }
        // Записи: два варианта id не путаются, символы на месте.
        assert_eq!(parsed_records.len(), records.len());
        let github = parsed_records.iter().find(|r| r.title == "GitHub").unwrap();
        assert_eq!(github.login, "user@example.com");
        assert_eq!(github.after_login, TrailingSymbol::Tab);
        assert_eq!(github.after_password, TrailingSymbol::Enter);
        // Запись из корня осталась в корне.
        let test = parsed_records.iter().find(|r| r.title == "Test").unwrap();
        assert_eq!(test.pid, ROOT_GROUP_ID);
    }

    #[test]
    fn enter_alt_byte_is_enter() {
        assert_eq!(decode_symbol(0x0E), TrailingSymbol::Enter);
        assert_eq!(decode_symbol(0x09), TrailingSymbol::Tab);
        assert_eq!(decode_symbol(0x00), TrailingSymbol::None);
    }

    #[test]
    fn cyrillic_survives_cp1251() {
        let mut field = [0u8; FIELD_SIZE];
        write_cp1251(&mut field, "Папка");
        assert_eq!(decode_field(&field), "Папка");
    }

    #[test]
    fn long_text_is_truncated_not_panic() {
        let mut field = [0u8; FIELD_SIZE];
        write_symbol_field(&mut field, &"x".repeat(100), 0x09);
        assert_eq!(&field[..FIELD_SIZE], &[b'x'; FIELD_SIZE]);
    }

    #[test]
    fn symbol_fits_at_last_position() {
        let mut field = [0u8; FIELD_SIZE];
        write_symbol_field(&mut field, &"y".repeat(47), 0x09);
        // 47 байт текста < 48 => символ ставится на последний индекс поля.
        assert_eq!(field[47], 0x09);
    }

    #[test]
    fn symbol_is_dropped_when_field_is_full() {
        let mut field = [0u8; FIELD_SIZE];
        write_symbol_field(&mut field, &"y".repeat(48), 0x09);
        assert!(field.iter().all(|&b| b == b'y')); // символ не влез - опущен
    }

    #[test]
    fn pin_validation() {
        assert!(validate_pin("1234").is_ok());
        assert!(validate_pin("123").is_err());
        assert!(validate_pin("12345").is_err());
        assert!(validate_pin("12a4").is_err());
    }

    #[test]
    fn wrong_row_size_is_error() {
        assert!(parse_device_rows(&[vec![0u8; 100]]).is_err());
    }

    #[test]
    fn empty_rows_give_root_only() {
        let (groups, records) = parse_device_rows(&[]).unwrap();
        assert_eq!(groups.len(), 1);
        assert!(records.is_empty());
    }
}