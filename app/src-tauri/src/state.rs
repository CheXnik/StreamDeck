// ================================================ // ОБЩЕЕ СОСТОЯНИЕ
// Настройки, состояние связи с платой и журнал. Их читают и меняют поток платы, поток действий и окно.
// Всё, что меняется, сразу уходит в окно событиями: status, key, log; от плагинов - plugin_state, plugin_runtime;
// режим разработчика плагинов - plugins, dev, plugin_log, show_plugin; кадры светомузыки - music.
use crate::config::{Config, MusicLook};
use crate::protocol::KeyEvent;
use crate::session::{Fill, Look};
use serde::Serialize;
use ts_rs::TS;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

const LOG_LINES: usize = 300; // столько строк журнала окно получает при открытии

#[derive(TS, Serialize, Clone, Debug, Default, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub connected: bool,            // плата ответила и на связи
    pub port: Option<String>,       // открытый порт
    pub device: Option<DeviceInfo>, // кто ответил
    pub page: u8,                   // текущая страница на плате, с 0
    pub problem: Option<String>,    // почему не на связи - понятным языком
    pub fill: Fill,                 // лента залита из окна: белым (баланс белого) или палитрой (выравнивание цветов)
    pub leds: Vec<Look>,            // лента для 3D-вида в окне, с узорами (их окно крутит само, как плата); пусто - платы нет
    pub dots: Vec<u32>,             // точки страниц: плата показывает их pageShowMs после смены страницы
    pub keyboard: bool,             // есть разрешение нажимать клавиши (macOS: Универсальный доступ)
    pub bt: bool,                   // плата подключена к компьютеру как Bluetooth-клавиатура: сочетания нажимает она
    pub flash: Option<FlashState>,  // плата прошивается из программы (flash.rs): что сейчас происходит
    pub asleep: bool,               // плата уснула на глазах у программы (усыпили из окна или сама): её нет, пока не нажмут кнопку
    pub music: bool,                // лента сейчас светится в такт звуку (music.rs); её кадры - событием music
    pub music_problem: Option<String>, // светомузыка включена, но звук не получить: почему - понятным языком
}

#[derive(TS, Serialize, Clone, Debug, PartialEq)]
#[ts(export)]
pub struct FlashState {
    pub text: String,
    pub pct: Option<u8>, // сколько записано; None - запись ещё не началась
}

impl FlashState {
    pub fn step(text: &str) -> Self {
        FlashState { text: text.into(), pct: None }
    }
}

#[derive(TS, Serialize, Clone, Debug, PartialEq)]
#[ts(export)]
pub struct DeviceInfo {
    pub name: String,
    pub id: String,
    pub proto: u32,
    pub max: u8,
    pub fw: Option<String>, // сборка прошивки (у прошивок до поля fw - None)
}

#[derive(TS, Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Info,
    Warn,
    Error,
}

#[derive(TS, Serialize, Clone, Debug)]
#[ts(export)]
pub struct LogLine {
    #[ts(type = "number")] // в JSON - обычное число, не bigint
    pub at: u64, // мс с 1970 - время окно покажет по-местному
    pub level: Level,
    pub text: String,
}

#[derive(TS, Serialize, Clone, Debug)]
#[ts(export)]
pub struct KeyNote {
    pub k: u8,
    pub e: KeyEvent,
    pub p: u8,
}

pub enum UiEvent {
    Status(Status),
    Key(KeyNote),
    Log(LogLine),
    PluginState(crate::plugin_host::PluginStateNote),      // состояние экземпляра на кнопке (подпись, картинка)
    PluginRuntime(Vec<crate::plugin_host::PluginRuntime>), // процессы плагинов: работают, на паузе
    Plugins(Vec<crate::plugins::PluginInfo>),              // список плагинов изменился не по просьбе окна (deckling dev)
    Dev(crate::dev::DevMode),                              // режим разработчика: включён ли, какие папки
    PluginLog(crate::diag::PluginLogLine),                 // новая строка журнала плагина (только в режиме разработчика)
    ShowPlugin(String),                                    // открыть вкладку «Плагины» на этом плагине (deckling dev подключил папку)
    Catalog(crate::catalog::CatalogState),                 // каталог плагинов: получен, проверяется, поставили или удалили плагин
    Music(Vec<u32>),                                       // кадр светомузыки - цвета ленты для 3D-вида (40 раз в секунду)
}

/// Куда отдавать события для окна (в программе - в Tauri, в тестах - никуда)
pub type Ui = Arc<dyn Fn(UiEvent) + Send + Sync>;

struct Inner {
    config: Arc<Config>,
    music: Option<MusicLook>, // светомузыку включили кнопкой (действие «Светомузыка»); None - выключена
    status: Status,
    log: VecDeque<LogLine>,
}

fn epoch_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[derive(Clone)]
pub struct Hub {
    inner: Arc<Mutex<Inner>>,
    ui: Ui,
}

impl Hub {
    pub fn new(config: Config, ui: Ui) -> Self {
        let inner = Inner { config: Arc::new(config), music: None, status: Status::default(), log: VecDeque::new() };
        Hub { inner: Arc::new(Mutex::new(inner)), ui }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()) // упавший поток не должен заблокировать остальных
    }

    pub fn config(&self) -> Arc<Config> {
        self.lock().config.clone()
    }

    pub fn set_config(&self, c: Config) {
        self.lock().config = Arc::new(c);
    }

    /// Светомузыка: как светится, если включена (её включают и выключают кнопкой; после запуска - выключена)
    pub fn music(&self) -> Option<MusicLook> {
        self.lock().music.clone()
    }

    pub fn set_music(&self, look: Option<MusicLook>) {
        self.lock().music = look;
    }

    pub fn status(&self) -> Status {
        self.lock().status.clone()
    }

    /// Поменять состояние; окно узнает, только если что-то правда поменялось
    pub fn update_status(&self, f: impl FnOnce(&mut Status)) {
        let changed = {
            let mut g = self.lock();
            let before = g.status.clone();
            f(&mut g.status);
            (g.status != before).then(|| g.status.clone())
        };
        if let Some(s) = changed {
            (self.ui)(UiEvent::Status(s));
        }
    }

    pub fn log(&self, level: Level, text: impl Into<String>) {
        let line = LogLine { at: epoch_ms(), level, text: text.into() };
        eprintln!("[{:?}] {}", line.level, line.text); // видно и в терминале при запуске из него
        crate::diag::log(level.into(), "ui", line.text.clone()); // и в техническом журнале - рядом с подробностями
        {
            let mut g = self.lock();
            if g.log.len() >= LOG_LINES {
                g.log.pop_front();
            }
            g.log.push_back(line.clone());
        }
        (self.ui)(UiEvent::Log(line));
    }

    pub fn log_lines(&self) -> Vec<LogLine> {
        self.lock().log.iter().cloned().collect()
    }


    pub fn key(&self, k: u8, e: KeyEvent, p: u8) {
        (self.ui)(UiEvent::Key(KeyNote { k, e, p }));
    }

    pub fn plugin_state(&self, n: crate::plugin_host::PluginStateNote) {
        (self.ui)(UiEvent::PluginState(n));
    }

    pub fn plugin_runtime(&self, list: Vec<crate::plugin_host::PluginRuntime>) {
        (self.ui)(UiEvent::PluginRuntime(list));
    }

    /// Любое другое событие окну
    pub fn send(&self, ev: UiEvent) {
        (self.ui)(ev);
    }
}
