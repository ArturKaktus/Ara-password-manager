//! # ara-core
//!
//! Ядро менеджера паролей «Ara». Вся бизнес-логика продукта живёт здесь и
//! **нигде больше**: модели данных, хранилище (vault), криптография файла,
//! генератор паролей и формат обмена записями с аппаратным менеджером паролей
//! «Crypto Kakadu».
//!
//! Библиотека не знает ничего об UI и о транспортном слое - она оперирует
//! типами из `models` и возвращает `Result<_, CoreError>`. Мост `ara-bridge`
//! просто сериализует эти типы в JSON-RPC.
//!
//! ## Модули
//! - [`models`]    - `Group`, `Record`, `TrailingSymbol`;
//! - [`vault`]     - иерархия папок и записи, CRUD с валидацией;
//! - [`crypto`]    - формат `.kkd` (AES-256-ECB + SHA-256-ключ);
//! - [`generator`] - генерация и оценка стойкости паролей (CSPRNG);
//! - [`device_sync`] - сериализация/парсинг записей для протокола Kakadu;
//! - [`error`]     - единый тип ошибки с машинными кодами для RPC;
//! - [`logging`]   - инициализация журнала (stderr + файл `ara.log`) для
//!                   диагностики обмена с устройством.

pub mod crypto;
pub mod device_sync;
pub mod error;
pub mod generator;
pub mod logging;
pub mod models;
pub mod vault;

pub use error::CoreError;
pub use models::{Group, Record, TrailingSymbol};
pub use vault::{RecordPatch, Vault, ROOT_GROUP_ID};
