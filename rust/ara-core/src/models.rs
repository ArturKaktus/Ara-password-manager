//! Доменные модели: папки (группы), записи и символ-разделитель.
//!
//! Модели - чистые данные с `serde`: одна и та же структура используется
//! для сериализации в файл хранилища и для передачи по RPC-мосту.

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Символ, который аппаратный менеджер паролей «Crypto Kakadu» вставляет
/// после скопированного поля (логина, пароля, URL).
///
/// На проводе устройства символ кодируется числом (см. [`TrailingSymbol::to_wire`]).
/// При записи в JSON используется `"None" | "Tab" | "Enter"`; при чтении
/// парсинг мягкий (ручная реализация [`Deserialize`]): в старых файлах
/// хранилища символы записаны `"NONE" | "TAB" | "ENTER"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub enum TrailingSymbol {
    #[default]
    None,
    Tab,
    Enter,
}

impl TrailingSymbol {
    /// Числовые коды на проводе Kakadu - байты табуляции/возврата
    /// каретки, а не порядковые номера.
    pub const NONE_WIRE: u8 = 0x00;
    pub const TAB_WIRE: u8 = 0x09;
    pub const ENTER_WIRE: u8 = 0x0A;
    /// На устройстве при чтении ENTER иногда приходит как 0x0E.
    pub const ENTER_ALT_WIRE: u8 = 0x0E;

    /// Разбор числового кода из протокола устройства (0x0E считается ENTER).
    pub fn from_wire(value: u8) -> Result<Self, CoreError> {
        match value {
            Self::NONE_WIRE => Ok(Self::None),
            Self::TAB_WIRE => Ok(Self::Tab),
            Self::ENTER_WIRE | Self::ENTER_ALT_WIRE => Ok(Self::Enter),
            other => Err(CoreError::Parse(format!(
                "unknown trailing symbol code {other:#04x}"
            ))),
        }
    }

    /// Код для отправки на устройство.
    pub fn to_wire(self) -> u8 {
        match self {
            Self::None => Self::NONE_WIRE,
            Self::Tab => Self::TAB_WIRE,
            Self::Enter => Self::ENTER_WIRE,
        }
    }

    /// Строковое представление (для UI и JSON).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Tab => "Tab",
            Self::Enter => "Enter",
        }
    }

    /// Имя символа в JSON-файле - заглавными
    /// (`"NONE"/"TAB"/"ENTER"`): строки сравниваются строго, регистр важен.
    pub fn native_str(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::Tab => "TAB",
            Self::Enter => "ENTER",
        }
    }

    /// Мягкий парсинг строки из UI: принимает `"None"/"none"/"NONE"` и т.п.
    pub fn parse(name: &str) -> Result<Self, CoreError> {
        match name.trim().to_ascii_lowercase().as_str() {
            "none" => Ok(Self::None),
            "tab" => Ok(Self::Tab),
            "enter" => Ok(Self::Enter),
            other => Err(CoreError::InvalidInput(format!(
                "unknown trailing symbol '{other}'"
            ))),
        }
    }
}

/// Чтение символа из JSON мягкое: регистр не важен, пустая строка означает
/// «ничего». Это нужно для совместимости со старыми файлами хранилища,
/// где символы записаны заглавными буквами (`"NONE"/"TAB"/"ENTER"`).
impl<'de> Deserialize<'de> for TrailingSymbol {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let text = String::deserialize(deserializer)?;
        if text.trim().is_empty() {
            return Ok(Self::None);
        }
        Self::parse(&text).map_err(|e| serde::de::Error::custom(e.to_string()))
    }
}

/// Папка (группа) дерева хранилища.
///
/// `pid` - идентификатор родителя; `0` означает «корень дерева».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub id: u32,
    pub pid: u32,
    /// В файле .kkd поле называется `name` - алиас только для чтения;
    /// при записи всегда используется `title`.
    #[serde(alias = "name")]
    pub title: String,
}

/// Запись пароля.
///
/// `after_*` - символы-разделители, которые устройство вставляет после
/// соответствующих полей при копировании (наследие Kakadu).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub id: u32,
    pub pid: u32,
    /// В файле .kkd поле называется `name` (алиас только для чтения;
    /// при записи всегда `title`).
    #[serde(alias = "name")]
    pub title: String,
    pub login: String,
    pub password: String,
    pub url: String,
    // В файле .kkd символы записаны как `loginSymbol/
    // passwordSymbol/urlSymbol` заглавными буквами («NONE»/«TAB»/«ENTER»);
    // мягкий парсер `TrailingSymbol` принимает любой регистр.
    #[serde(default, alias = "loginSymbol")]
    pub after_login: TrailingSymbol,
    #[serde(default, alias = "passwordSymbol")]
    pub after_password: TrailingSymbol,
    #[serde(default, alias = "urlSymbol")]
    pub after_url: TrailingSymbol,
}

/// Собирает JSON хранилища в схеме файла .kkd (см. [`crate::crypto::export_to_file`]).
///
/// Особенности схемы файла:
/// - поля называется `name` (у нас внутри - `title`);
/// - символы - ключи `loginSymbol/passwordSymbol/urlSymbol` со строками
///   `"NONE"/"TAB"/"ENTER"` заглавными (у нас - `after_*` и `"None"` и т.п.).
///
/// Чтение этого формата поддержано алиасами в [`Group`]/[`Record`].
pub fn native_backup_json(groups: &[Group], records: &[Record]) -> Result<Vec<u8>, CoreError> {
    use serde_json::json;

    let groups_arr: Vec<_> = groups
        .iter()
        .map(|g| json!({ "id": g.id, "pid": g.pid, "name": g.title }))
        .collect();
    let records_arr: Vec<_> = records
        .iter()
        .map(|r| json!({
            "id": r.id,
            "pid": r.pid,
            "name": r.title,
            "login": r.login,
            "password": r.password,
            "url": r.url,
            "loginSymbol": r.after_login.native_str(),
            "passwordSymbol": r.after_password.native_str(),
            "urlSymbol": r.after_url.native_str(),
        }))
        .collect();

    let doc = json!({ "groups": groups_arr, "records": records_arr });
    serde_json::to_vec(&doc).map_err(|e| CoreError::InvalidJson(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbol_wire_roundtrip() {
        for sym in [TrailingSymbol::None, TrailingSymbol::Tab, TrailingSymbol::Enter] {
            assert_eq!(TrailingSymbol::from_wire(sym.to_wire()).unwrap(), sym);
        }
        assert!(TrailingSymbol::from_wire(7).is_err());
    }

    #[test]
    fn symbol_parse_is_lenient() {
        assert_eq!(TrailingSymbol::parse("TAB").unwrap(), TrailingSymbol::Tab);
        assert_eq!(TrailingSymbol::parse("enter").unwrap(), TrailingSymbol::Enter);
        assert!(TrailingSymbol::parse("whatever").is_err());
    }

    #[test]
    fn record_json_uses_expected_names() {
        let record = Record {
            id: 5,
            pid: 1,
            title: "GitHub".into(),
            login: "user".into(),
            password: "secret".into(),
            url: "https://github.com".into(),
            after_login: TrailingSymbol::Tab,
            after_password: TrailingSymbol::Enter,
            after_url: TrailingSymbol::None,
        };
        let json = serde_json::to_string(&record).unwrap();
        assert!(json.contains("\"after_login\":\"Tab\""));
        assert!(json.contains("\"after_password\":\"Enter\""));
    }

    #[test]
    fn native_program_schema_is_readable() {
        // Фрагменты файлов старого формата:
        // имя поля - `name`, символы заглавными («NONE»/«TAB»/«ENTER»).
        let group: Group = serde_json::from_str(r#"{"id":1,"pid":0,"name":"Root"}"#).unwrap();
        assert_eq!(group.title, "Root");

        let record: Record = serde_json::from_str(
            r#"{"id":2,"pid":1,"name":"GitHub","login":"user","password":"secret","url":"https://github.com","loginSymbol":"NONE","passwordSymbol":"TAB","urlSymbol":"ENTER"}"#,
        )
        .unwrap();
        assert_eq!(record.title, "GitHub");
        assert_eq!(record.after_login, TrailingSymbol::None);
        assert_eq!(record.after_password, TrailingSymbol::Tab);
        assert_eq!(record.after_url, TrailingSymbol::Enter);

        // Пустая строка тоже означает «ничего».
        let empty: TrailingSymbol = serde_json::from_str(r#""""#).unwrap();
        assert_eq!(empty, TrailingSymbol::None);
        // Формат сериализации не изменился: алиасы влияют только на чтение.
        let json = serde_json::to_string(&record).unwrap();
        assert!(json.contains("\"title\":\"GitHub\""));
        assert!(json.contains("\"after_login\":\"None\""));
        assert!(!json.contains("\"name\":"));
    }

    #[test]
    fn native_backup_json_matches_native_schema() {
        // Схема файла .kkd: `name` + заглавные `NONE/TAB/ENTER`.
        let group = Group { id: 2, pid: 1, title: "Работа".into() };
        let record = Record {
            id: 3,
            pid: 2,
            title: "GitHub".into(),
            login: "user".into(),
            password: "secret".into(),
            url: "https://github.com".into(),
            after_login: TrailingSymbol::Tab,
            after_password: TrailingSymbol::Enter,
            after_url: TrailingSymbol::None,
        };
        let bytes = native_backup_json(&[group], &[record]).unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();

        assert!(text.contains(r#""name":"Работа""#));
        assert!(text.contains(r#""loginSymbol":"TAB""#));
        assert!(text.contains(r#""passwordSymbol":"ENTER""#));
        assert!(text.contains(r#""urlSymbol":"NONE""#));
        // Внутренних имён полей в экспорте быть не должно.
        assert!(!text.contains("\"title\""));
        assert!(!text.contains("\"after_login\""));

        // И наш же читатель разбирает этот экспорт обратно (roundtrip).
        #[derive(serde::Deserialize)]
        struct File {
            groups: Vec<Group>,
            records: Vec<Record>,
        }
        let file: File = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(file.groups[0].title, "Работа");
        assert_eq!(file.records[0].after_login, TrailingSymbol::Tab);
        assert_eq!(file.records[0].after_password, TrailingSymbol::Enter);
        assert_eq!(file.records[0].after_url, TrailingSymbol::None);
    }
}
