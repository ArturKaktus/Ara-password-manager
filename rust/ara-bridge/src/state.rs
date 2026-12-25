//! Разделяемое состояние моста: хранилище и путь к его файлу.
//!
//! Состояние целиком за мьютексом: запросы к хранилищу обрабатываются в
//! основном потоке, а поток устройств берёт из него короткие снимки
//! (для `syncWrite`) и точечные мутации (для `syncRead`) - долгих блокировок
//! нет, потому что последовательный I/O выполняется вне мьютекса.

use std::sync::{Arc, Mutex};

use ara_core::vault::Vault;

#[derive(Default)]
pub struct BridgeState {
    pub vault: Option<Vault>,
    pub file_path: Option<String>,
}

pub type SharedState = Arc<Mutex<BridgeState>>;

pub fn new_shared() -> SharedState {
    Arc::new(Mutex::new(BridgeState::default()))
}
