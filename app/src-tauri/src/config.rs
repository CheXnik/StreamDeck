// ================================================ // НАСТРОЙКИ ПРОГРАММЫ
// Страницы, бинды кнопок и настройки платы. Всё в одном файле config.json в папке настроек программы
// (на macOS - ~/Library/Application Support/local.streamdeck.host/). Меняется в окне программы.
// Пишется через временный файл: если программа упадёт посреди записи, старый файл останется целым.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

pub const NUM_KEYS: usize = 6; // как NUM_KEYS в прошивке
pub const NUM_LEDS: usize = 5; // как NUM_LEDS в прошивке
pub const MAX_PAGES: usize = 8; // как MAX_PAGES в прошивке (плата присылает его в state)

#[derive(TS, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub device: Device,
    pub pages: Vec<Page>,
    pub screenshots: Screenshots,
    pub look: Look,
    // плагины Deckling (plugins.rs): включён ли и общие настройки, по id плагина. Нет записи - плагин включён.
    // Секреты и токены здесь не хранятся никогда (они в Связке ключей, этап 4)
    pub plugins: BTreeMap<String, PluginConf>,
    // Windows: запускать ли при входе в систему - память о выборе, чтобы он пережил обновление (autostart_win.rs)
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub autostart: Option<bool>,
}

#[derive(TS, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct PluginConf {
    pub enabled: bool,
    pub settings: Map<String, Value>, // поля settings из манифеста, как их заполнили: JSON как есть
}

impl Default for PluginConf {
    fn default() -> Self {
        PluginConf { enabled: true, settings: Map::new() }
    }
}

// Как StreamDeck выглядит в окне (3D-модель): цвета корпуса и колпачков. Плате это не нужно, только окну
#[derive(TS, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct Look {
    pub case: String,      // "#rrggbb": корпус, бортик и дно
    pub keys: Vec<String>, // колпачки 1..6 по порядку
    pub same_keys: bool,   // все колпачки одним цветом: в окне один выбор цвета на все шесть
}

impl Default for Look {
    fn default() -> Self {
        // как напечатано: всё из чёрного пластика (по фото устройства)
        Look { case: "#1c1f24".into(), keys: vec!["#1c1f24".into(); NUM_KEYS], same_keys: true }
    }
}

// Общее для всех действий «Скриншот»: куда класть файлы, как их называть, каким звуком щёлкать
#[derive(TS, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct Screenshots {
    pub folder: String, // "" - «Изображения/Screenshots» пользователя
    pub name: String,   // шаблон имени файла без .png: %Y %m %d %H %M %S - дата и время, %N - номер монитора
    pub sound: String,  // "" - без звука, иначе путь к WAV или MP3
    pub hdr: ShotHdr,   // что класть в папку, когда у монитора включён HDR
}

impl Default for Screenshots {
    fn default() -> Self {
        Screenshots { folder: String::new(), name: "Скриншот %Y-%m-%d %H-%M-%S".into(), sound: String::new(), hdr: ShotHdr::Both }
    }
}

// Снимок монитора с HDR (shot/hdr.rs). В буфер обмена всегда идёт SDR: программы, куда вставляют, HDR не понимают
#[derive(TS, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum ShotHdr {
    #[default]
    Both, // обычный PNG (HDR переведён в SDR) и рядом «… HDR.png» - как на экране (решение человека 2026-12-21)
    Sdr,  // только обычный PNG
    Hdr,  // только «… HDR.png»
}

// Как светится светомузыка (music.rs) - из действия «Светомузыка», которым её включили
#[derive(Clone, Debug, PartialEq)]
pub struct MusicLook {
    pub style: MusicMode,
    pub rainbow: bool, // каждый светодиод (или удар) своим цветом; false - всё цветом color
    pub color: String,
    pub gain: u8, // чувствительность, 0..100 %: чем больше, тем тише звук ещё светит
}

impl Default for MusicLook {
    fn default() -> Self {
        MusicLook { style: MusicMode::Spectrum, rainbow: true, color: default_music_color(), gain: DEFAULT_MUSIC_GAIN }
    }
}

const DEFAULT_MUSIC_GAIN: u8 = 50;
fn default_music_color() -> String {
    "#a040ff".into()
}
fn default_music_gain() -> u8 {
    DEFAULT_MUSIC_GAIN
}

#[derive(TS, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum MusicMode {
    #[default]
    Spectrum, // эквалайзер: у каждого светодиода своя полоса частот, слева бас
    Level,    // громкость: лента заполняется слева направо
    Pulse,    // вся лента вспыхивает на ударах баса
}

// Куда девать скриншот
#[derive(TS, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum ShotTo {
    #[default]
    File,      // PNG в папку
    Clipboard, // в буфер обмена
    Both,
}

// Настройки платы: при подключении программа отправляет их плате (команда set)
#[derive(TS, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct Device {
    pub port: String,          // "" - найти плату самому по USB
    pub brightness: u8,        // общая яркость ленты
    pub white_balance: [u8; 3],
    pub color_eq: u8,          // выравнивание яркости цветов, 0..100 %: белый не слепит рядом с синим
    pub reversed: bool,        // лента подключена с другого края
    pub menu_key: u8,          // кнопка меню 1..6, 0 - нет: все кнопки биндятся
    pub hold_ms: u16,          // через сколько мс нажатие становится удержанием
    pub page_show_ms: u16,     // сколько показывать номер страницы после переключения
    pub idle: bool,            // волна, пока программа не подключена
    pub idle_color: String,
    pub press_fx: PressFx,     // эффект на ленте при нажатии любой кнопки (рисует плата)
    pub press_color: String,
    pub press_ms: u16,         // длительность эффекта нажатия
    pub sleep_sec: u16,        // столько секунд не слышит программу - и засыпает (прошивка с протоколом 8+)
}

// Эффект нажатия - по порядку как PressFx в прошивке (PF_OFF, PF_FLASH, PF_RUN, PF_WAVE)
#[derive(TS, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum PressFx {
    #[default]
    Off,
    Flash, // вся лента вспыхивает и гаснет
    Run,   // огонёк пробегает ленту
    Wave,  // волна расходится от столбца кнопки
}

impl Default for Device {
    fn default() -> Self {
        Device {
            port: String::new(),
            brightness: 80,
            white_balance: [255, 255, 255],
            color_eq: 80,
            reversed: false,
            menu_key: 6,
            hold_ms: 600,
            page_show_ms: 1500,
            idle: true,
            idle_color: "#0040ff".into(),
            press_fx: PressFx::Off,
            press_color: "#ffffff".into(),
            press_ms: 400,
            sleep_sec: 10,
        }
    }
}

#[derive(TS, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct Page {
    pub name: String,
    pub color: String,          // цвет точки страницы на ленте
    pub leds: Option<Vec<Led>>, // своя подсветка страницы; None - плата показывает номер страницы
    pub keys: Vec<Binding>,     // кнопки 1..6 по порядку
}

impl Default for Page {
    fn default() -> Self {
        Page { name: "Страница".into(), color: "#0060ff".into(), leds: None, keys: vec![Binding::default(); NUM_KEYS] }
    }
}

#[derive(TS, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[ts(export)]
#[serde(default)]
pub struct Led {
    pub color: String,
    pub color2: String, // второй цвет: фон / вторая фаза мигания
    pub pattern: Pattern,
    pub ms: u16,        // период узора
}

impl Default for Led {
    fn default() -> Self {
        Led { color: "#000000".into(), color2: "#000000".into(), pattern: Pattern::Solid, ms: 1000 }
    }
}

// Узоры - по порядку как в прошивке (P_SOLID, P_BLINK, P_BREATHE, P_STROBE, P_RUN)
#[derive(TS, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum Pattern {
    #[default]
    Solid,
    Blink,
    Breathe,
    Strobe,
    Run, // бегущие огни: огонёк с хвостом бежит по ленте и зажигает светодиоды с этим узором
}

// Что делает кнопка. Списки выполняются по порядку
#[derive(TS, Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[ts(export)]
#[serde(default)]
pub struct Binding {
    pub label: String,
    pub press: Vec<Action>,   // сразу при нажатии
    pub tap: Vec<Action>,     // короткое нажатие: отпустили, не дождавшись удержания
    pub hold: Vec<Action>,    // удержание (срабатывает, не дожидаясь отпускания)
    pub release: Vec<Action>, // отпускание после любого нажатия (конец push-to-talk)
    // своё время до удержания, мс - когда общее (device.holdMs) этой кнопке мало: для push-to-talk хватает и 100 мс,
    // а короткое нажатие пальцем длится в среднем 110. Меньше общего не бывает: об удержании сообщает плата
    #[serde(rename = "holdMs", skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hold_ms: Option<u16>,
}

impl Binding {
    pub fn is_empty(&self) -> bool {
        self.press.is_empty() && self.tap.is_empty() && self.hold.is_empty() && self.release.is_empty()
    }
}

#[derive(TS, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[ts(export)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Action {
    // сочетание клавиш "cmd+shift+4"
    Hotkey {
        #[serde(default)]
        keys: String,
        #[serde(default)]
        mode: KeyMode,
        // в удержании: повторять, пока держат, как настоящая клавиатура (Claude Code в терминале узнаёт удержание
        // по повторам). Выключено - в файл не пишется
        #[serde(default, skip_serializing_if = "is_false")]
        #[ts(optional, as = "Option<bool>")] // false в файл не пишется: в окне поля может не быть
        repeat: bool,
    },
    // напечатать текст
    Text {
        #[serde(default)]
        text: String,
    },
    // ссылка, файл, папка или программа по имени
    Open {
        #[serde(default)]
        target: String,
    },
    // команда оболочки
    Run {
        #[serde(default)]
        command: String,
    },
    Media {
        key: Media,
    },
    // "next", "prev", "first" или номер страницы с 1
    Page {
        #[serde(default = "default_page_to")]
        to: String,
    },
    // индикатор на ленте: led 0 - все, 1..5 - один. Горит поверх подсветки страницы, пока его не погасят
    Led {
        #[serde(default)]
        led: u8,
        #[serde(default)]
        mode: LedMode,
        #[serde(default = "default_led_color")]
        color: String,
        #[serde(default = "default_black")]
        color2: String,
        #[serde(default)]
        pattern: Pattern,
        #[serde(default = "default_led_ms")]
        ms: u16,
    },
    // погасить все индикаторы: лента снова показывает подсветку страницы
    LedsAuto,
    // светомузыка (music.rs): лента светится в такт звуку компьютера. mode - вкл/выкл, включить, выключить; остальное -
    // как светиться (включили другой кнопкой, пока горит, - светится так, как сказала она)
    Music {
        #[serde(default)]
        mode: LedMode,
        #[serde(default)]
        style: MusicMode,
        #[serde(default = "default_true")]
        rainbow: bool,
        #[serde(default = "default_music_color")]
        color: String,
        #[serde(default = "default_music_gain")]
        gain: u8,
    },
    // язык ввода macOS: "last" - как ⌃Space (предыдущий, подряд - дальше по недавним), "next" - следующий по кругу,
    // иначе id раскладки ("com.apple.keylayout.Russian")
    Lang {
        #[serde(default = "default_lang_to")]
        to: String,
    },
    Delay {
        #[serde(default)]
        ms: u32,
    },
    // снимок монитора: monitor - id из списка мониторов, "" - тот, где сейчас курсор.
    // area - выделить область мышью и нарисовать пометки (snip.rs): снимаются все мониторы, monitor не смотрим
    Screenshot {
        #[serde(default)]
        monitor: String,
        #[serde(default)]
        to: ShotTo,
        #[serde(default, skip_serializing_if = "is_false")]
        #[ts(optional, as = "Option<bool>")]
        area: bool,
    },
    // Claude Code в папке, в новом окне терминала. В удержании с voice - сразу голосовой ввод, пока держат кнопку
    Claude {
        #[serde(default)]
        folder: String,
        #[serde(default)]
        terminal: TermApp,
        #[serde(default = "default_true")]
        voice: bool,
        // клавиша диктовки Claude Code (voice:pushToTalk в его keybindings.json)
        #[serde(default = "default_voice_key")]
        key: String,
    },
    // команда Raycast: его ссылка raycast://… (как «Copy Deeplink»; аргументы и запуск в фоне - в ней же, см. raycast.rs),
    // title - название команды для окна и журнала
    Raycast {
        #[serde(default)]
        link: String,
        #[serde(default)]
        title: String,
    },
    // действие плагина Deckling (plugins.rs, ../sdk/PLUGINS.md): plugin - id плагина, action - id действия в его манифесте,
    // uid - постоянный номер этого экземпляра (окно даёт его при добавлении, копия получает новый), settings - форма
    // действия как её заполнили: JSON как есть, normalized() их не трогает, и без плагина они не теряются.
    // led - только для действий-индикаторов (код плагина, этап 4): светодиод 1..5, 0 - никакой; 0 в файл не пишется
    Plugin {
        #[serde(default)]
        plugin: String,
        #[serde(default)]
        action: String,
        #[serde(default)]
        uid: String,
        #[serde(default)]
        settings: Map<String, Value>,
        #[serde(default, skip_serializing_if = "is_zero")]
        #[ts(optional, as = "Option<u8>")]
        led: u8,
    },
}

// В каком терминале открывать Claude Code (только macOS; на Windows - своё окно консоли)
#[derive(TS, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum TermApp {
    #[default]
    Auto,     // Ghostty, если установлен, иначе Терминал
    Ghostty,
    Terminal, // Терминал macOS
}

fn is_false(b: &bool) -> bool {
    !*b
}
fn is_zero(n: &u8) -> bool {
    *n == 0
}
fn default_true() -> bool {
    true
}
fn default_voice_key() -> String {
    "space".into()
}
fn default_page_to() -> String {
    "next".into()
}
fn default_lang_to() -> String {
    "next".into()
}
fn default_led_color() -> String {
    "#ff0000".into()
}
fn default_black() -> String {
    "#000000".into()
}
fn default_led_ms() -> u16 {
    1000
}

#[derive(TS, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum KeyMode {
    #[default]
    Tap,  // нажать и отпустить
    Down, // нажать и держать (до действия с режимом up)
    Up,   // отпустить
}

#[derive(TS, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum LedMode {
    #[default]
    Toggle, // нажал - зажёгся, нажал ещё раз - погас
    On,     // зажечь
    Off,    // погасить (цвет и узор не важны)
}

#[derive(TS, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Media {
    PlayPause,
    Next,
    Prev,
    VolumeUp,
    VolumeDown,
    Mute,
}

impl Action {
    /// Коротко для журнала
    pub fn describe(&self) -> String {
        match self {
            Action::Hotkey { keys, mode, repeat } => {
                let s = match mode {
                    KeyMode::Tap => keys.clone(),
                    KeyMode::Down => format!("{keys} (зажать)"),
                    KeyMode::Up => format!("{keys} (отпустить)"),
                };
                if *repeat { format!("{s} с повтором") } else { s }
            }
            Action::Text { text } => format!("текст «{}»", short(text, 24)),
            Action::Open { target } => format!("открыть {}", short(target, 40)),
            Action::Run { command } => format!("команда «{}»", short(command, 40)),
            Action::Media { key } => match key {
                Media::PlayPause => "пауза/воспроизведение",
                Media::Next => "следующий трек",
                Media::Prev => "предыдущий трек",
                Media::VolumeUp => "громче",
                Media::VolumeDown => "тише",
                Media::Mute => "без звука",
            }
            .into(),
            Action::Page { to } => match to.as_str() {
                "next" => "следующая страница".into(),
                "prev" => "предыдущая страница".into(),
                "first" => "первая страница".into(),
                n => format!("страница {n}"),
            },
            Action::Led { led, mode, .. } => {
                let which = if *led == 0 { "все светодиоды".to_string() } else { format!("светодиод {led}") };
                match mode {
                    LedMode::Toggle => format!("{which}: вкл/выкл"),
                    LedMode::On => format!("{which}: зажечь"),
                    LedMode::Off => format!("{which}: погасить"),
                }
            }
            Action::LedsAuto => "погасить все индикаторы".into(),
            Action::Music { mode, .. } => match mode {
                LedMode::Toggle => "светомузыка: вкл/выкл".into(),
                LedMode::On => "включить светомузыку".into(),
                LedMode::Off => "выключить светомузыку".into(),
            },
            Action::Lang { to } => match to.as_str() {
                "next" => "следующий язык".into(),
                "last" => "предыдущий язык".into(),
                id => format!("язык {}", id.rsplit('.').next().unwrap_or(id)), // com.apple.keylayout.Russian -> Russian
            },
            Action::Delay { ms } => format!("пауза {ms} мс"),
            Action::Screenshot { monitor, to, area } => format!(
                "скриншот{} {}",
                if *area { " области" } else if monitor.is_empty() { " монитора под курсором" } else { "" },
                match to {
                    ShotTo::File => "в папку",
                    ShotTo::Clipboard => "в буфер обмена",
                    ShotTo::Both => "в папку и буфер обмена",
                }
            ),
            Action::Claude { folder, .. } if folder.trim().is_empty() => "Claude Code (папка не выбрана)".into(),
            Action::Claude { folder, .. } => format!("Claude Code в {}", short(folder.trim(), 40)),
            Action::Raycast { link, .. } if link.trim().is_empty() => "Raycast (команда не выбрана)".into(),
            Action::Raycast { title, .. } if !title.trim().is_empty() => format!("Raycast: {}", short(title.trim(), 40)),
            Action::Raycast { link, .. } => format!("Raycast: {}", short(link.trim(), 60)),
            // названия - из манифеста установленного плагина; нет его - по id
            Action::Plugin { plugin, action, .. } => crate::plugins::title(plugin, action),
        }
    }
}

fn short(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    s.chars().take(max - 1).chain(std::iter::once('…')).collect()
}

/// "#rrggbb" -> 0xRRGGBB, как цвета в протоколе. Не разобрался - чёрный
pub fn color(s: &str) -> u32 {
    u32::from_str_radix(s.trim().trim_start_matches('#'), 16).map(|v| v & 0xFF_FFFF).unwrap_or(0)
}

/// Ровно "#rrggbb" - такой цвет понимает выбор цвета в окне
pub(crate) fn is_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

impl Config {
    pub fn binding(&self, page: usize, key: usize) -> Option<&Binding> {
        self.pages.get(page)?.keys.get(key)
    }

    /// Все действия «Светодиод» со своими местами. Поменялись - зажжённые ими индикаторы надо погасить:
    /// иначе удалённое или изменённое действие так и оставит ленту в старом состоянии
    pub fn led_actions_signature(&self) -> String {
        let mut leds = vec![];
        for (p, page) in self.pages.iter().enumerate() {
            for (k, b) in page.keys.iter().enumerate() {
                for list in [&b.press, &b.tap, &b.hold, &b.release] {
                    leds.extend(list.iter().filter(|a| matches!(a, Action::Led { .. })).map(|a| (p, k, a)));
                }
            }
        }
        serde_json::to_string(&leds).unwrap_or_default()
    }

    /// Снимок монитора в «Нажатии», а в «Удержании» - область: перед каждым удержанием делался бы лишний снимок, со вторым
    /// щелчком. Такой снимок переносится в «Короткое»; граница между ними, если общая слишком мала, - 300 мс.
    /// Сколько кнопок поправлено. Зовётся при запуске; в окне о том же - TrigEditor
    pub fn split_shots(&mut self) -> usize {
        let common = self.device.hold_ms;
        let mut n = 0;
        for b in self.pages.iter_mut().flat_map(|p| &mut p.keys) {
            let shot = |a: &Action| matches!(a, Action::Screenshot { area: false, .. });
            if !b.hold.iter().any(|a| matches!(a, Action::Screenshot { area: true, .. })) || !b.press.iter().any(shot) {
                continue;
            }
            let (shots, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut b.press).into_iter().partition(shot);
            b.press = rest;
            for s in shots {
                if !b.tap.contains(&s) { // такой же там уже есть - второй не нужен; другой (монитор, куда) терять нельзя
                    b.tap.push(s);
                }
            }
            if b.hold_ms.is_none() && common < 250 {
                b.hold_ms = Some(300);
            }
            n += 1;
        }
        n
    }

    /// Привести к тому, что умеет плата: 1..MAX_PAGES страниц, по NUM_KEYS кнопок и NUM_LEDS светодиодов
    pub fn normalized(mut self) -> Config {
        if self.pages.is_empty() {
            self.pages.push(Page::default());
        }
        self.pages.truncate(MAX_PAGES);
        for p in &mut self.pages {
            p.keys.resize(NUM_KEYS, Binding::default());
            if let Some(leds) = &mut p.leds {
                leds.resize(NUM_LEDS, Led::default());
            }
        }
        let d = &mut self.device;
        d.color_eq = d.color_eq.min(100);
        d.menu_key = d.menu_key.min(NUM_KEYS as u8);
        d.hold_ms = d.hold_ms.clamp(100, 5000);
        for b in self.pages.iter_mut().flat_map(|p| &mut p.keys) {
            b.hold_ms = b.hold_ms.map(|ms| ms.clamp(100, 5000));
        }
        d.page_show_ms = d.page_show_ms.min(10_000);
        d.press_ms = d.press_ms.clamp(100, 3000);
        d.sleep_sec = d.sleep_sec.clamp(5, 300);
        // цвета модели: ровно 6 колпачков, испорченный цвет - стандартный (окно ждёт "#rrggbb")
        let def = Look::default();
        let l = &mut self.look;
        if !is_color(&l.case) {
            l.case = def.case;
        }
        let first = l.keys.first().filter(|c| is_color(c)).cloned().unwrap_or_else(|| def.keys[0].clone());
        l.keys.resize(NUM_KEYS, first.clone());
        for c in &mut l.keys {
            if !is_color(c) {
                *c = first.clone();
            }
        }
        self
    }
}

// ================================================ // ПО УМОЛЧАНИЮ
// Пример, с которого удобно начать: медиа на первой странице, правка текста на второй
impl Default for Config {
    fn default() -> Self {
        let m = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
        let on_press = |label: &str, a: Action| Binding { label: label.into(), press: vec![a], ..Default::default() };
        let media = |key| Action::Media { key };
        let keys = |k: &str| Action::Hotkey { keys: k.into(), mode: KeyMode::Tap, repeat: false };
        let open = |t: &str| Action::Open { target: t.into() };
        Config {
            autostart: None,
            device: Device::default(),
            screenshots: Screenshots::default(),
            look: Look::default(),
            plugins: BTreeMap::new(),
            pages: vec![
                Page {
                    name: "Медиа".into(),
                    color: "#0060ff".into(),
                    leds: None,
                    keys: vec![
                        on_press("Назад", media(Media::Prev)),
                        on_press("Пауза", media(Media::PlayPause)),
                        on_press("Вперёд", media(Media::Next)),
                        on_press("Тише", media(Media::VolumeDown)),
                        on_press("Громче", media(Media::VolumeUp)),
                        Binding::default(),
                    ],
                },
                Page {
                    name: "Правка".into(),
                    color: "#00d060".into(),
                    leds: None,
                    keys: vec![
                        on_press("Копировать", keys(&format!("{m}+c"))),
                        on_press("Вставить", keys(&format!("{m}+v"))),
                        on_press("Отменить", keys(&format!("{m}+z"))),
                        on_press("Вернуть", keys(&format!("{m}+shift+z"))),
                        Binding {
                            label: "Браузер".into(),
                            tap: vec![open("https://www.google.com")],
                            hold: vec![open("https://www.youtube.com")],
                            ..Default::default()
                        },
                        Binding::default(),
                    ],
                },
            ],
        }
    }
}

// ================================================ // ФАЙЛ
/// Прочитать настройки. Второе значение - что сказать человеку (файл испорчен и т.п.)
pub fn load(path: &Path) -> (Config, Option<String>) {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (Config::default(), None), // первый запуск
        Err(e) => {
            return (
                Config::default(),
                Some(format!("Не удалось прочитать {}: {e}. Работаю на стандартных настройках", path.display())),
            )
        }
    };
    match serde_json::from_str::<Config>(&text) {
        Ok(c) => (c.normalized(), None),
        Err(e) => {
            let bad = path.with_extension("json.broken"); // не затираем: вдруг его правили руками
            let _ = fs::rename(path, &bad);
            let note = format!("Файл настроек испорчен ({e}), он переименован в {}. Работаю на стандартных", bad.display());
            (Config::default(), Some(note))
        }
    }
}

pub fn save(path: &Path, cfg: &Config) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(cfg)?)?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_roundtrip() {
        let c = Config::default();
        let text = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&text).unwrap(), c);
        assert_eq!(c.clone().normalized(), c);
    }

    #[test]
    fn partial_file_gets_defaults() {
        let c: Config = serde_json::from_str(
            r#"{"pages":[{"name":"A","keys":[{"press":[{"type":"hotkey","keys":"cmd+c"}]}]}]}"#,
        )
        .unwrap();
        let c = c.normalized();
        assert_eq!(c.device, Device::default());
        assert_eq!(c.pages[0].keys.len(), NUM_KEYS);
        assert_eq!(c.pages[0].keys[0].press, vec![Action::Hotkey { keys: "cmd+c".into(), mode: KeyMode::Tap, repeat: false }]);
    }

    // не выбирали - в файл не пишется: старые настройки не меняются
    #[test]
    fn autostart_is_remembered() {
        let old: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(old.autostart, None);
        assert!(serde_json::to_value(&old).unwrap().get("autostart").is_none());
        let on: Config = serde_json::from_str(r#"{"autostart":true}"#).unwrap();
        assert_eq!(on.normalized().autostart, Some(true));
    }

    #[test]
    fn actions_from_ui_json() {
        let a: Vec<Action> = serde_json::from_str(
            r#"[{"type":"ledsAuto"},{"type":"led","led":2},{"type":"media","key":"playPause"},
                {"type":"page","to":"3"},{"type":"delay","ms":200},{"type":"hotkey","keys":"f13","mode":"down"},
                {"type":"lang"},{"type":"lang","to":"com.apple.keylayout.Russian"},{"type":"lang","to":"last"}]"#,
        )
        .unwrap();
        assert_eq!(a[0], Action::LedsAuto);
        assert_eq!(
            a[1],
            Action::Led { led: 2, mode: LedMode::Toggle, color: "#ff0000".into(), color2: "#000000".into(), pattern: Pattern::Solid, ms: 1000 }
        );
        assert_eq!(a[2], Action::Media { key: Media::PlayPause });
        assert_eq!(a[5], Action::Hotkey { keys: "f13".into(), mode: KeyMode::Down, repeat: false });
        assert_eq!(a[6], Action::Lang { to: "next".into() });
        assert_eq!(a[7].describe(), "язык Russian");
        assert_eq!(a[8].describe(), "предыдущий язык");
        assert_eq!(serde_json::to_value(&a[0]).unwrap(), serde_json::json!({"type":"ledsAuto"}));
    }

    // автоповтор: есть только там, где включили; выключенный в файл не пишется - старые настройки не меняются
    #[test]
    fn hotkey_repeat() {
        let a: Vec<Action> = serde_json::from_str(
            r#"[{"type":"hotkey","keys":"alt+k","repeat":true},{"type":"hotkey","keys":"alt+k","repeat":false},{"type":"hotkey","keys":"f16"}]"#,
        )
        .unwrap();
        assert_eq!(a[0], Action::Hotkey { keys: "alt+k".into(), mode: KeyMode::Tap, repeat: true });
        assert_eq!(a[0].describe(), "alt+k с повтором");
        assert_eq!(a[1], Action::Hotkey { keys: "alt+k".into(), mode: KeyMode::Tap, repeat: false });
        assert_eq!(serde_json::to_value(&a[1]).unwrap(), serde_json::json!({"type":"hotkey","keys":"alt+k","mode":"tap"}));
        assert_eq!(a[2], Action::Hotkey { keys: "f16".into(), mode: KeyMode::Tap, repeat: false });
        assert_eq!(serde_json::to_value(&a[0]).unwrap()["repeat"], serde_json::json!(true));
    }

    // узоры и эффект нажатия - номерами, как в прошивке
    #[test]
    fn run_pattern_and_press_fx() {
        assert_eq!(Pattern::Run as u8, 4);
        assert_eq!(PressFx::Wave as u8, 3);
        let d: Device = serde_json::from_str(r##"{"pressFx":"run","pressColor":"#ff8800","pressMs":9000}"##).unwrap();
        assert_eq!(d.press_fx, PressFx::Run);
        let c = Config { device: d, ..Default::default() }.normalized();
        assert_eq!(c.device.press_ms, 3000);
        assert_eq!(c.device.brightness, 80); // остальное - по умолчанию
        let l: Led = serde_json::from_str(r##"{"color":"#00ff00","pattern":"run","ms":800}"##).unwrap();
        assert_eq!(l.pattern, Pattern::Run);
    }

    // выравнивание цветов: в старом файле его нет - 80 %, больше 100 % не бывает
    #[test]
    fn color_eq_default_and_limit() {
        let d: Device = serde_json::from_str(r#"{"brightness":120}"#).unwrap();
        assert_eq!(d.color_eq, 80);
        let d: Device = serde_json::from_str(r#"{"colorEq":250}"#).unwrap();
        assert_eq!(Config { device: d, ..Default::default() }.normalized().device.color_eq, 100);
    }

    #[test]
    fn screenshot_from_ui_json() {
        let a: Vec<Action> = serde_json::from_str(r#"[{"type":"screenshot"},{"type":"screenshot","monitor":"m2","to":"both"}]"#).unwrap();
        assert_eq!(a[0], Action::Screenshot { monitor: String::new(), to: ShotTo::File, area: false });
        assert_eq!(a[1], Action::Screenshot { monitor: "m2".into(), to: ShotTo::Both, area: false });
        assert_eq!(a[0].describe(), "скриншот монитора под курсором в папку");
        // область: в файле настроек поле есть, только когда включено - старые кнопки пишутся как раньше
        let area: Action = serde_json::from_str(r#"{"type":"screenshot","to":"both","area":true}"#).unwrap();
        assert_eq!(area, Action::Screenshot { monitor: String::new(), to: ShotTo::Both, area: true });
        assert_eq!(area.describe(), "скриншот области в папку и буфер обмена");
        assert_eq!(serde_json::to_value(&a[0]).unwrap(), serde_json::json!({"type":"screenshot","monitor":"","to":"file"}));
        // старый config.json без раздела скриншотов читается, раздел - по умолчанию
        let c: Config = serde_json::from_str(r#"{"pages":[]}"#).unwrap();
        assert_eq!(c.screenshots, Screenshots::default());
        let s: Screenshots = serde_json::from_str(r#"{"folder":"D:\\Shots"}"#).unwrap();
        assert_eq!((s.folder.as_str(), s.name.as_str(), s.hdr), ("D:\\Shots", "Скриншот %Y-%m-%d %H-%M-%S", ShotHdr::Both));
        let s: Screenshots = serde_json::from_str(r#"{"hdr":"sdr"}"#).unwrap();
        assert_eq!(s.hdr, ShotHdr::Sdr);
    }

    #[test]
    fn screenshot_does_not_fire_before_the_hold() {
        let shot = |area| Action::Screenshot { monitor: String::new(), to: ShotTo::File, area };
        let key = Action::Hotkey { keys: "a".into(), mode: KeyMode::Tap, repeat: false };
        let mut c = Config::default();
        c.device.hold_ms = 100;
        c.pages[0].keys[0] = Binding { press: vec![key.clone(), shot(false)], hold: vec![shot(true)], ..Default::default() };
        c.pages[0].keys[1] = Binding { press: vec![shot(false)], hold: vec![key.clone()], ..Default::default() }; // удержание о другом - не трогаем
        let other = c.pages[0].keys[1].clone();
        assert_eq!(c.split_shots(), 1);
        let b = &c.pages[0].keys[0];
        assert_eq!((b.press.clone(), b.tap.clone(), b.hold.clone(), b.hold_ms), (vec![key], vec![shot(false)], vec![shot(true)], Some(300)));
        assert_eq!(c.pages[0].keys[1], other);
        assert_eq!(c.split_shots(), 0); // второй раз переносить нечего
        // снимок в «Коротком» уже есть - второй не нужен; своё время кнопки и просторное общее остаются
        c.device.hold_ms = 600;
        c.pages[0].keys[0] = Binding { press: vec![shot(false)], tap: vec![shot(false)], hold: vec![shot(true)], ..Default::default() };
        assert_eq!(c.split_shots(), 1);
        assert_eq!((c.pages[0].keys[0].tap.len(), c.pages[0].keys[0].hold_ms), (1, None));
        // там снимок другого монитора - остаются оба
        let other = Action::Screenshot { monitor: "2".into(), to: ShotTo::Clipboard, area: false };
        c.pages[0].keys[0] = Binding { press: vec![shot(false)], tap: vec![other.clone()], hold: vec![shot(true)], ..Default::default() };
        assert_eq!(c.split_shots(), 1);
        assert_eq!(c.pages[0].keys[0].tap, [other, shot(false)]);
    }

    #[test]
    fn own_hold_time_of_a_button() {
        let b: Binding = serde_json::from_str(r#"{"label":"","press":[],"tap":[],"hold":[],"release":[],"holdMs":300}"#).unwrap();
        assert_eq!(b.hold_ms, Some(300));
        assert!(serde_json::to_value(Binding::default()).unwrap().get("holdMs").is_none()); // не задано - в файле нет
        let mut c = Config::default();
        c.pages[0].keys[0].hold_ms = Some(5);
        assert_eq!(c.normalized().pages[0].keys[0].hold_ms, Some(100));
    }

    // Claude Code: из окна приходит только папка - остальное по умолчанию (свой терминал, голос, Space)
    #[test]
    fn claude_from_ui_json() {
        let a: Vec<Action> = serde_json::from_str(
            r#"[{"type":"claude","folder":"~/Projects/A"},
                {"type":"claude","folder":"/x","terminal":"ghostty","voice":false,"key":"cmd+k"}]"#,
        )
        .unwrap();
        assert_eq!(a[0], Action::Claude { folder: "~/Projects/A".into(), terminal: TermApp::Auto, voice: true, key: "space".into() });
        assert_eq!(a[1], Action::Claude { folder: "/x".into(), terminal: TermApp::Ghostty, voice: false, key: "cmd+k".into() });
        assert_eq!(a[0].describe(), "Claude Code в ~/Projects/A");
        assert_eq!(Action::Claude { folder: " ".into(), terminal: TermApp::Terminal, voice: true, key: String::new() }.describe(),
            "Claude Code (папка не выбрана)");
        assert_eq!(serde_json::to_value(&a[1]).unwrap()["terminal"], serde_json::json!("ghostty"));
        let t: TermApp = serde_json::from_str(r#""terminal""#).unwrap();
        assert_eq!(t, TermApp::Terminal);
    }

    // Raycast: ссылка и название, как их пишет окно; пустое действие (только что добавили) тоже читается
    #[test]
    fn raycast_from_ui_json() {
        let a: Vec<Action> = serde_json::from_str(
            r#"[{"type":"raycast","link":"raycast://extensions/raycast/window-management/left-half","title":"Left Half"},
                {"type":"raycast","link":"raycast://extensions/thomas/visual-studio-code/open-new-window?launchType=background"},
                {"type":"raycast"}]"#,
        )
        .unwrap();
        assert_eq!(a[0], Action::Raycast { link: "raycast://extensions/raycast/window-management/left-half".into(), title: "Left Half".into() });
        assert_eq!(a[0].describe(), "Raycast: Left Half");
        assert_eq!(a[1].describe(), "Raycast: raycast://extensions/thomas/visual-studio-code/open-new-win…");
        assert_eq!(a[2].describe(), "Raycast (команда не выбрана)");
        assert_eq!(serde_json::to_value(&a[0]).unwrap(), serde_json::json!({"type":"raycast","link":"raycast://extensions/raycast/window-management/left-half","title":"Left Half"}));
    }

    // действие плагина: настройки - JSON как есть (normalized их не трогает), led 0 в файл не пишется;
    // раздел plugins: нет записи или нет enabled - плагин включён
    #[test]
    fn plugin_from_ui_json() {
        let c: Config = serde_json::from_str(
            r#"{"pages":[{"keys":[{"press":[
                {"type":"plugin","plugin":"deckling.spotify","action":"playlist","uid":"k3f9q2m1",
                 "settings":{"uri":"spotify:playlist:37i9","n":4,"on":true,"x":{"deep":[1,null]}}},
                {"type":"plugin","plugin":"deckling.spotify","action":"nowPlaying","uid":"a1","led":3},
                {"type":"plugin"}]}]}],
              "plugins":{"deckling.spotify":{"settings":{"clientId":"abc"}},"deckling.obsidian":{"enabled":false}}}"#,
        )
        .unwrap();
        let c = c.normalized();
        let press = &c.pages[0].keys[0].press;
        let Action::Plugin { plugin, action, uid, settings, led } = &press[0] else { panic!("не плагин: {:?}", press[0]) };
        assert_eq!((plugin.as_str(), action.as_str(), uid.as_str(), *led), ("deckling.spotify", "playlist", "k3f9q2m1", 0));
        assert_eq!(Value::Object(settings.clone()), serde_json::json!({"uri":"spotify:playlist:37i9","n":4,"on":true,"x":{"deep":[1,null]}}));
        assert!(matches!(&press[1], Action::Plugin { led: 3, .. }));
        assert_eq!(press[2], Action::Plugin { plugin: String::new(), action: String::new(), uid: String::new(), settings: Map::new(), led: 0 });
        assert!(c.plugins["deckling.spotify"].enabled);
        assert_eq!(c.plugins["deckling.spotify"].settings["clientId"], serde_json::json!("abc"));
        assert!(!c.plugins["deckling.obsidian"].enabled);
        // в файл - как пришло; led 0 не пишется
        let v = serde_json::to_value(&press[0]).unwrap();
        assert_eq!(v["settings"]["x"], serde_json::json!({"deep":[1,null]}));
        assert!(v.get("led").is_none());
        assert_eq!(serde_json::to_value(&press[1]).unwrap()["led"], serde_json::json!(3));
        // старый config.json без раздела plugins читается
        let old: Config = serde_json::from_str(r#"{"pages":[]}"#).unwrap();
        assert!(old.plugins.is_empty());
    }

    #[test]
    fn normalize_limits() {
        let mut c = Config { pages: vec![], ..Default::default() };
        c.device.menu_key = 9;
        c.device.hold_ms = 5;
        c.device.sleep_sec = 1;
        let c = c.normalized();
        assert_eq!(c.pages.len(), 1);
        assert_eq!(c.device.menu_key, NUM_KEYS as u8);
        assert_eq!(c.device.hold_ms, 100);
        assert_eq!(c.device.sleep_sec, 5);
        // старый config.json без sleepSec - как было в прошивке: 10 с
        let old: Config = serde_json::from_str(r#"{"device":{"holdMs":700}}"#).unwrap();
        assert_eq!((old.device.hold_ms, old.device.sleep_sec), (700, 10));
        let many = Config { pages: vec![Page::default(); 12], ..Default::default() }.normalized();
        assert_eq!(many.pages.len(), MAX_PAGES);
    }

    #[test]
    fn colors() {
        assert_eq!(color("#ff0000"), 0xFF0000);
        assert_eq!(color("0040FF"), 0x0040FF);
        assert_eq!(color("nope"), 0);
        assert!(is_color("#5e43B7"));
        assert!(!is_color("5e43b7") && !is_color("#5e43b") && !is_color("#5e43bz") && !is_color("#5е43b7"));
    }

    #[test]
    fn music_action() {
        // как пишет окно; без полей - вкл/выкл спектром в радуге
        let a: Action = serde_json::from_str(r##"{"type":"music","mode":"on","style":"pulse","rainbow":false,"color":"#ff8000","gain":70}"##).unwrap();
        assert_eq!(a, Action::Music { mode: LedMode::On, style: MusicMode::Pulse, rainbow: false, color: "#ff8000".into(), gain: 70 });
        let a: Action = serde_json::from_str(r#"{"type":"music"}"#).unwrap();
        let d = MusicLook::default();
        assert_eq!(a, Action::Music { mode: LedMode::Toggle, style: d.style, rainbow: d.rainbow, color: d.color, gain: d.gain });
        assert_eq!(a.describe(), "светомузыка: вкл/выкл");
    }

    #[test]
    fn look_of_the_model() {
        // старый файл без "look" - стандартные цвета
        let c: Config = serde_json::from_str(r#"{"pages":[]}"#).unwrap();
        assert_eq!(c.normalized().look, Look::default());
        // колпачков не 6, цвета испорчены - чинится: недостающие и испорченные берут цвет первого
        let c: Config = serde_json::from_str(r##"{"look":{"case":"black","keys":["#112233","bad"],"sameKeys":false}}"##).unwrap();
        let l = c.normalized().look;
        assert_eq!(l.case, Look::default().case);
        assert_eq!(l.keys, vec!["#112233".to_string(); NUM_KEYS]);
        assert!(!l.same_keys);
        // в файл - camelCase, как ждёт окно
        let v = serde_json::to_value(Config::default()).unwrap();
        assert_eq!(v["look"]["sameKeys"], serde_json::json!(true));
        assert_eq!(v["look"]["keys"].as_array().unwrap().len(), NUM_KEYS);
    }

    #[test]
    fn broken_file_is_kept_aside() {
        let dir = std::env::temp_dir().join(format!("streamdeck-test-{}", std::process::id()));
        let path = dir.join("config.json");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, "{не json").unwrap();
        let (c, note) = load(&path);
        assert_eq!(c, Config::default());
        assert!(note.is_some());
        assert!(dir.join("config.json.broken").exists());
        save(&path, &c).unwrap();
        assert_eq!(load(&path), (c, None));
        let _ = fs::remove_dir_all(&dir);
    }
}
