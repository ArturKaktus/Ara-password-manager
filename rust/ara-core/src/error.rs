//! Единый тип ошибок ядра.
//!
//! Каждый вариант имеет стабильный машинный код (`code()`), который мост
//! `ara-bridge` возвращает в JSON-RPC-ответе. UI по коду может подобрать
//! локализованное сообщение, не парся текст.

use std::fmt;

#[derive(Debug)]
pub enum CoreError {
    /// Запрашиваемый объект (группа/запись) не найден.
    NotFound { id: u32 },
    /// Родительская группа не существует - нельзя создать потомка.
    InvalidParent { pid: u32 },
    /// Корневую папку удалять запрещено.
    CannotRemoveRoot,
    /// Хранилище ещё не открыто/не создано.
    VaultNotOpened,
    /// Неверный пароль хранилища (файл не расшифровался).
    WrongPassword,
    /// Файл повреждён или не является хранилищем.
    DecryptFailed,
    /// Ошибка разбора JSON.
    InvalidJson(String),
    /// Устройство не подключено.
    DeviceNotConnected,
    /// Устройство не ответило в отведённое время.
    DeviceTimeout,
    /// Устройство вернуло ошибку или порт сломался.
    DeviceError(String),
    /// Ни одного подходящего порта не найдено.
    DeviceNotFound,
    /// Ошибка файловой системы.
    Io(std::io::Error),
    /// Ошибка криптографического примитива (KDF, шифр).
    Crypto(String),
    /// Ошибка разбора протокола устройства.
    Parse(String),
    /// Некорректный входной параметр (пустой заголовок, длина и т.п.).
    InvalidInput(String),
}

impl CoreError {
    /// Стабильный машинный код ошибки для RPC-protокола.
    pub fn code(&self) -> &'static str {
        match self {
            CoreError::NotFound { .. } => "not_found",
            CoreError::InvalidParent { .. } => "invalid_parent",
            CoreError::CannotRemoveRoot => "cannot_remove_root",
            CoreError::VaultNotOpened => "vault_not_opened",
            CoreError::WrongPassword => "wrong_password",
            CoreError::DecryptFailed => "decrypt_failed",
            CoreError::InvalidJson(_) => "invalid_json",
            CoreError::DeviceNotConnected => "device_not_connected",
            CoreError::DeviceTimeout => "device_timeout",
            CoreError::DeviceError(_) => "device_error",
            CoreError::DeviceNotFound => "device_not_found",
            CoreError::Io(_) => "io_error",
            CoreError::Crypto(_) => "crypto_error",
            CoreError::Parse(_) => "parse_error",
            CoreError::InvalidInput(_) => "invalid_input",
        }
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::NotFound { id } => write!(f, "object with id {id} not found"),
            CoreError::InvalidParent { pid } => write!(f, "parent group {pid} does not exist"),
            CoreError::CannotRemoveRoot => write!(f, "root group cannot be removed"),
            CoreError::VaultNotOpened => write!(f, "vault is not opened"),
            CoreError::WrongPassword => write!(f, "wrong password"),
            CoreError::DecryptFailed => write!(f, "file is corrupted or not a vault"),
            CoreError::InvalidJson(msg) => write!(f, "invalid JSON: {msg}"),
            CoreError::DeviceNotConnected => write!(f, "device is not connected"),
            CoreError::DeviceTimeout => write!(f, "device did not answer in time"),
            CoreError::DeviceError(msg) => write!(f, "device error: {msg}"),
            CoreError::DeviceNotFound => write!(f, "no device found"),
            CoreError::Io(e) => write!(f, "io error: {e}"),
            CoreError::Crypto(msg) => write!(f, "crypto error: {msg}"),
            CoreError::Parse(msg) => write!(f, "parse error: {msg}"),
            CoreError::InvalidInput(msg) => write!(f, "invalid input: {msg}"),
        }
    }
}

impl std::error::Error for CoreError {}

impl From<std::io::Error> for CoreError {
    fn from(e: std::io::Error) -> Self {
        CoreError::Io(e)
    }
}
