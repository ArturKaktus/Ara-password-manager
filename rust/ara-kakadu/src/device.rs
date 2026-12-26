//! Состояние и операции над подключённым устройством Kakadu.
//!
//! [`KakaduDevice`] - единственный владелец порта. Мост `ara-bridge`
//! создаёт его в потоке обработчика устройств и не даёт другим потокам
//! трогать порт - так исключены гонки на последовательной линии.

use std::time::Duration;

use serialport::SerialPort;

use ara_core::device_sync::validate_pin;
use ara_core::error::CoreError;

use crate::{protocol::{self, DeviceInfo, ProtocolSettings}, serial};

/// Фаза жизни устройства (для отображения в UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceState {
    /// Нет соединения, идёт поиск.
    Searching,
    /// Порт открыт, идёт инициализация.
    Initializing,
    /// Устройство отвечает на пинг.
    Connected,
    /// Выполняется команда (синхронизация записей).
    Busy,
    /// Соединение разорвано.
    Disconnected,
}

/// Подключённое устройство Kakadu.
pub struct KakaduDevice {
    port: Option<Box<dyn SerialPort>>,
    port_name: Option<String>,
    state: DeviceState,
    settings: ProtocolSettings,
}

impl KakaduDevice {
    pub fn new() -> Self {
        Self {
            port: None,
            port_name: None,
            state: DeviceState::Disconnected,
            settings: ProtocolSettings::default(),
        }
    }

    /// Текущая фаза (порт открыт => Connected/Busy).
    pub fn state(&self) -> DeviceState {
        self.state
    }

    /// Имя порта, на котором стоит устройство.
    pub fn port_name(&self) -> Option<&str> {
        self.port_name.as_deref()
    }

    /// Быстрый пинг конкретного порта: открыть, `cWAY`, закрыть.
    ///
    /// Используется сканером для перебора портов. Повторов нет: если
    /// порт чужой, сканер просто пойдёт дальше - а повторные попытки
    /// растянули бы поиск на десятки секунд на каждом порту.
    pub fn ping(port_name: &str) -> bool {
        log::debug!("пинг порта {port_name} (проверка при сканировании)");
        let settings = ProtocolSettings {
            max_retries: 0,
            ..ProtocolSettings::default()
        };
        match serial::open(port_name) {
            Ok(mut port) => {
                // Устройство при открытии шлёт баннер - сначала сливаем его.
                serial::drain_banner(&mut *port, Duration::from_millis(800));
                protocol::send_way(&mut *port, &settings)
                    .map(|info| info.is_some())
                    .unwrap_or(false)
            }
            Err(_) => false,
        }
    }

    /// Полная инициализация: открыть порт и подтвердить, что это Kakadu.
    pub fn initialize(&mut self, port_name: &str) -> Result<DeviceInfo, CoreError> {
        log::info!("инициализация устройства на порту {port_name}");
        self.disconnect();
        self.state = DeviceState::Initializing;

        let mut port = serial::open(port_name)?;
        // Устройство при открытии (сброс по DTR) шлёт баннер - сливаем его,
        // чтобы он не смешался с ответом на первую команду.
        serial::drain_banner(&mut *port, Duration::from_millis(800));
        // Some => маркер PhiPass найден, это именно Kakadu.
        let info = protocol::send_way(&mut *port, &self.settings)?
            .ok_or_else(|| {
                CoreError::DeviceError(format!("port {port_name} is not a Kakadu device"))
            })?;

        self.port = Some(port);
        self.port_name = Some(port_name.to_string());
        self.state = DeviceState::Connected;
        log::info!("Kakadu подключён на порту {port_name}: {}", info.raw);
        Ok(info)
    }

    /// Жив ли устройство: пинг `cWAY` на открытом порту.
    pub fn is_alive(&mut self) -> bool {
        let Some(port) = self.port.as_mut() else {
            return false;
        };
        protocol::send_way(&mut **port, &self.settings)
            .map(|info| info.is_some())
            .unwrap_or(false)
    }

    /// Отправка произвольной текстовой команды (отладка, `cWAY` и др.).
    pub fn send_command(&mut self, command: &str) -> Result<String, CoreError> {
        let Some(port) = self.port.as_mut() else {
            return Err(CoreError::DeviceNotConnected);
        };
        let previous = self.state;
        self.state = DeviceState::Busy;
        let result = protocol::send_with_retry(&mut **port, command, &self.settings);
        // При ошибке соединения считаем устройство отвалившимся.
        if result.is_err() {
            self.disconnect();
        } else {
            self.state = previous;
        }
        result
    }

    /// Скачивает все строки с устройства:
    /// `cNUM` → `cGET` → 4-значный PIN-синхронизации → поток строк.
    ///
    /// Возвращает «сырые» строки по 196 байт; разбор в папки/записи
    /// делает [`ara_core::device_sync::parse_device_rows`]. PIN не логируется.
    pub fn download_rows(&mut self, pin: &str) -> Result<Vec<Vec<u8>>, CoreError> {
        validate_pin(pin)?;
        let Some(port) = self.port.as_mut() else {
            return Err(CoreError::DeviceNotConnected);
        };
        let previous = self.state;
        self.state = DeviceState::Busy;
        let result = protocol::download_rows(&mut **port, &self.settings, pin);
        // При ошибке соединения считаем устройство отвалившимся.
        if result.is_err() {
            self.disconnect();
        } else {
            self.state = previous;
        }
        result
    }

    /// Выгружает строки на устройство (`cSET` → PIN → `OK` → счётчик
    /// с эхом → строки с подтверждением).
    ///
    /// `rows` - «сырые» строки по 196 байт из
    /// [`ara_core::device_sync::build_device_rows`]. PIN не логируется.
    pub fn upload_rows(&mut self, pin: &str, rows: &[Vec<u8>]) -> Result<(), CoreError> {
        validate_pin(pin)?;
        let Some(port) = self.port.as_mut() else {
            return Err(CoreError::DeviceNotConnected);
        };
        let previous = self.state;
        self.state = DeviceState::Busy;
        let result = protocol::upload_rows(&mut **port, &self.settings, pin, rows);
        // При ошибке соединения считаем устройство отвалившимся.
        if result.is_err() {
            self.disconnect();
        } else {
            self.state = previous;
        }
        result
    }

    /// Закрыть порт и сбросить состояние.
    pub fn disconnect(&mut self) {
        self.port = None;
        self.port_name = None;
        self.state = DeviceState::Disconnected;
    }

    /// Параметры соединения (для витрины «Устройство» в настройках).
    pub fn connection_params() -> (u32, u8, &'static str, &'static str) {
        // (бод, биты данных, стоп-биты, чётность)
        (
            serial::DEFAULT_BAUD_RATE,
            8,
            "1",
            "None",
        )
    }
}

impl Default for KakaduDevice {
    fn default() -> Self {
        Self::new()
    }
}
