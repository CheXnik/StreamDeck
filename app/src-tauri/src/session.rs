// ================================================ // РАЗГОВОР С ПЛАТОЙ
// Что ответить плате и что выполнить на каждое её сообщение. Без порта и потоков - проверяется тестами.
//
// Бинды: страница -> кнопка -> что делать на нажатие / короткое нажатие / удержание / отпускание.
// Страницу хранит плата и присылает в каждом событии кнопки. Для отпускания и удержания берётся страница
// из нажатия: пока кнопку держат, страницу могли переключить (PROTOCOL.md).
// Удержание действует, пока кнопку держат (actions.rs): отпустили - Session шлёт конец удержания.
//
// Лента - шесть слоёв, верхний закрывает нижние:
//   1. заливка из окна, пока настраивают цвета: белым (баланс белого) или палитрой (выравнивание цветов).
//      Снимается в окне или сменой страницы;
//   2. светодиоды удержания - горят, пока держат кнопку;
//   3. индикаторы - светодиоды, зажжённые действиями «Светодиод». Горят на всех страницах, пока их не погасят:
//      повторным нажатием (режим вкл/выкл), действием «погасить» или «погасить все индикаторы».
//      Изменил или удалил такое действие в настройках - его индикаторы гаснут сами;
//   4. плагины - светодиоды действий-индикаторов плагинов (setState { on }), пока их экземпляр видим
//      (plugin_host.rs считает слой целиком и присылает его);
//   5. светомузыка (music.rs) - кадры 40 раз в секунду, пока играет звук; в тишине слоя нет;
//   6. подсветка страницы - своя у страницы или точки с номером страницы.
// Если нет ни заливки, ни удержания, ни индикаторов, ни плагинов, ни музыки, ни своей подсветки - ленту рисует плата сама
// (команда auto): так она меняет точки страниц мгновенно, не дожидаясь программы. Иначе программа шлёт все 5 светодиодов,
// а точки страниц рисует так же, как плата. Пока играет музыка - одним кадром leds: узоры слоёв выше на это время
// горят ровно своим первым цветом (кадр не умеет узоров, а слать по команде led на светодиод 40 раз в секунду - лавина).
use crate::actions::{At, Hold, Job, Reply, Trigger};
use crate::config::{color, Action, Config, Led, LedMode, MAX_PAGES, NUM_KEYS, NUM_LEDS};
use crate::protocol::{self, DeckState, FromDeck, KeyEvent, PROTOCOL_VERSION};
use crate::state::Level;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const DOT_DIM: u32 = 40; // яркость точек остальных страниц - как DOT_DIM в прошивке (Effects.cpp)
const SLEEP_SET_PROTO: u32 = 8; // время сна в set (sleep) - с этой версии протокола; старой плате его не слать

/// Чем залить ленту из окна, пока настраивают цвета
#[derive(TS, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum Fill {
    #[default]
    Off,
    White,   // вся лента белым: настройка баланса белого
    Palette, // разные цвета рядом (PALETTE): настройка выравнивания яркости цветов
}

/// Цвета палитры: один, два и три горящих канала рядом - видно, светят ли они одинаково
const PALETTE: [u32; NUM_LEDS] = [0xFF0000, 0xFF6000, 0x00FF00, 0x0000FF, 0xFFFFFF]; // красный, оранжевый, зелёный, синий, белый

#[derive(Debug, PartialEq)]
pub enum Out {
    Send(Value),        // команда плате
    Run(Job),           // выполнить действия
    Log(Level, String), // сказать человеку
}

/// Как светится один светодиод: цвета 0xRRGGBB, узор (номер как в прошивке), период.
/// Окну уходит как есть ({c1, c2, pat, ms}): 3D-вид крутит узоры сам, как плата
#[derive(TS, Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[ts(export, rename = "LedLook")]
pub struct Look {
    pub c1: u32,
    pub c2: u32,
    pub pat: u8,
    pub ms: u16,
}

impl Look {
    pub fn from_led(l: &Led) -> Look {
        Look { c1: color(&l.color), c2: color(&l.color2), pat: l.pattern as u8, ms: l.ms.clamp(50, 10_000) }
    }
    pub fn solid(c: u32) -> Look {
        Look { c1: c, c2: 0, pat: 0, ms: 1000 }
    }
}

pub struct Session {
    pub device: Option<DeckState>, // последний state (None - плата ещё не ответила)
    pub page: u8,
    pub fill: Fill,                      // лента залита из окна (настройка цветов)
    pub bt: bool,                        // плата подключена к компьютеру как Bluetooth-клавиатура
    overlay: [Option<Look>; NUM_LEDS],   // индикаторы
    plugins: [Option<Look>; NUM_LEDS],   // светодиоды плагинов (видимые индикаторы)
    music: Option<[u32; NUM_LEDS]>,      // кадр светомузыки; None - она выключена или тишина
    held_leds: Vec<(u8, [Option<Look>; NUM_LEDS])>, // светодиоды удержания: кнопка и её светодиоды, последняя - сверху
    awaiting_set: bool,                  // отправили set, ждём state в ответ
    press_page: [Option<u8>; NUM_KEYS], // на какой странице нажали кнопку
    late: [Option<Instant>; NUM_KEYS],   // плата уже сообщила об удержании, а своё время кнопки (Binding::hold_ms) ещё не вышло
    holding: [bool; NUM_KEYS],           // у кнопки началось удержание - на отпускание нужен его конец
    sent: Vec<Value>,                    // что сейчас на ленте платы: последние отправленные команды
    led_sig: String,                     // действия «Светодиод» в настройках (Config::led_actions_signature)
}

impl Session {
    pub fn new(cfg: &Config) -> Self {
        Session {
            device: None,
            page: 0,
            fill: Fill::Off,
            bt: false,
            overlay: [None; NUM_LEDS],
            plugins: [None; NUM_LEDS],
            music: None,
            held_leds: vec![],
            awaiting_set: false,
            press_page: [None; NUM_KEYS],
            late: [None; NUM_KEYS],
            holding: [false; NUM_KEYS],
            sent: vec![],
            led_sig: cfg.led_actions_signature(),
        }
    }

    /// Связь пропала: забыть всё про плату. Индикаторы и белый остаются - после переподключения вернутся на ленту.
    /// Отпускания кнопок уже не придёт: удержания закончить сейчас, иначе клавиши так и останутся зажатыми
    pub fn reset(&mut self) -> Vec<Out> {
        self.device = None;
        self.bt = false; // без связи по USB плате не скажешь, что нажать
        self.awaiting_set = false;
        self.press_page = [None; NUM_KEYS];
        self.late = [None; NUM_KEYS];
        self.sent.clear();
        (0..NUM_KEYS).filter_map(|i| self.end_hold(i)).collect()
    }

    fn end_hold(&mut self, i: usize) -> Option<Out> {
        std::mem::take(&mut self.holding[i])
            .then(|| {
                let what = format!("Кнопка {}: удержание закончилось", i + 1);
                Out::Run(Job { actions: vec![], what, hold: Hold::End(i as u8 + 1), at: At::default(), reply: Reply::default() })
            })
    }

    pub fn on_message(&mut self, msg: FromDeck, cfg: &Config) -> Vec<Out> {
        match msg {
            FromDeck::State(s) => self.on_state(s, cfg),
            FromDeck::Key { k, e, p, held, .. } => self.on_key(k, e, p, held, cfg),
            FromDeck::Page { p, .. } => {
                self.set_page(p);
                self.refresh(cfg, false)
            }
            FromDeck::Bt { on } => self.set_bt(on).into_iter().collect(),
            // Каждый pong сверяет Bluetooth: событие bt могло не дойти, и тогда программа нажимала бы сочетания
            // сама, мимо платы, а их не видит Discord. Так однажды было после пробуждения платы
            FromDeck::Pong { bt: Some(on) } if on != self.bt => {
                let mut out = vec![Out::Log(Level::Warn, "Сообщение платы о Bluetooth не дошло — узнал из ответа на пинг".into())];
                out.extend(self.set_bt(on));
                out
            }
            FromDeck::Pong { .. } => vec![],
            FromDeck::Log(_) => vec![], // журнал платы забирает поток платы сам (deck.rs, boardlog.rs)
            FromDeck::Sleep => vec![],  // что плата уснула, говорит поток платы (deck.rs): он же знает, просили ли её
            FromDeck::Err { e, cmd } => {
                let cmd = cmd.map(|c| format!(" «{c}»")).unwrap_or_default();
                vec![Out::Log(Level::Warn, format!("Плата не поняла команду{cmd}: {e}"))]
            }
        }
    }

    /// Bluetooth-клавиатуру подключили или отключили - сказать человеку, кто теперь нажимает сочетания
    fn set_bt(&mut self, on: bool) -> Option<Out> {
        if on == self.bt {
            return None;
        }
        self.bt = on;
        Some(Out::Log(
            Level::Info,
            if on {
                "Плата подключена к компьютеру как Bluetooth-клавиатура: сочетания клавиш нажимает она — их видят все программы"
            } else {
                "Плата отключилась как Bluetooth-клавиатура: сочетания клавиш нажимает программа"
            }
            .into(),
        ))
    }

    fn set_page(&mut self, p: u8) {
        if p != self.page {
            self.fill = Fill::Off; // ушли со страницы - настройка цветов закончилась
        }
        self.page = p;
    }

    // state приходит на hello, в ответ на set и сам, если плата перезагрузилась
    fn on_state(&mut self, s: DeckState, cfg: &Config) -> Vec<Out> {
        let mut out = vec![];
        if s.proto != PROTOCOL_VERSION {
            out.push(Out::Log(
                Level::Warn,
                format!("У платы протокол версии {}, у программы {PROTOCOL_VERSION}: обнови прошивку или программу", s.proto),
            ));
        }
        let want = desired_settings(cfg, s.max, s.proto);
        let differ = differs(&want, &s.set);
        let reply = self.awaiting_set;
        if reply {
            self.awaiting_set = false; // это ответ на наш set - второй раз не шлём, даже если плата что-то поправила
            if differ {
                out.push(Out::Log(Level::Warn, "Плата поправила часть настроек под свои пределы".into()));
            }
        } else if differ {
            out.push(Out::Send(protocol::set(want)));
            self.awaiting_set = true;
        }
        out.extend(self.set_bt(s.bt));
        self.set_page(s.p);
        self.device = Some(s);
        // hello или плата перезагрузилась - она забыла картинку программы: прислать заново.
        // В ответ на наш set картинка на плате не менялась - только если что-то правда поменялось
        out.extend(self.refresh(cfg, !reply));
        out
    }

    /// Настройки поменяли в окне: плате - только то, что её касается и правда изменилось
    pub fn on_config_changed(&mut self, cfg: &Config) -> Vec<Out> {
        let mut out = vec![];
        let sig = cfg.led_actions_signature();
        if sig != self.led_sig {
            self.led_sig = sig;
            if self.overlay.iter().any(Option::is_some) {
                self.overlay = [None; NUM_LEDS];
                out.push(Out::Log(Level::Info, "Действия «Светодиод» изменились в настройках — их индикаторы погашены".into()));
            }
        }
        if let Some(dev) = &self.device {
            let want = desired_settings(cfg, dev.max, dev.proto);
            if differs(&want, &dev.set) {
                out.push(Out::Send(protocol::set(want)));
                self.awaiting_set = true;
            }
        }
        out.extend(self.refresh(cfg, false));
        out
    }

    /// Действие «Светодиод». led: 0 - все, 1..5 - один
    pub fn led_action(&mut self, led: u8, look: Look, mode: LedMode, cfg: &Config) -> Result<Vec<Out>, String> {
        let range = led_range(led)?;
        let lit = self.overlay[range.clone()].iter().all(|o| *o == Some(look));
        let on = match mode {
            LedMode::On => true,
            LedMode::Off => false,
            LedMode::Toggle => !lit,
        };
        for o in &mut self.overlay[range] {
            *o = on.then_some(look);
        }
        Ok(self.refresh(cfg, false))
    }

    /// Светодиод удержания кнопки key: горит, пока её держат. led: 0 - все, 1..5 - один
    pub fn hold_led(&mut self, key: u8, led: u8, look: Look, cfg: &Config) -> Result<Vec<Out>, String> {
        let range = led_range(led)?;
        let at = match self.held_leds.iter().position(|(k, _)| *k == key) {
            Some(at) => at,
            None => {
                self.held_leds.push((key, [None; NUM_LEDS]));
                self.held_leds.len() - 1
            }
        };
        for o in &mut self.held_leds[at].1[range] {
            *o = Some(look);
        }
        Ok(self.refresh(cfg, false))
    }

    /// Кнопку key отпустили: её светодиоды удержания гаснут
    pub fn hold_end(&mut self, key: u8, cfg: &Config) -> Vec<Out> {
        self.held_leds.retain(|(k, _)| *k != key);
        self.refresh(cfg, false)
    }

    /// Действие «Погасить все индикаторы»
    pub fn clear_indicators(&mut self, cfg: &Config) -> Vec<Out> {
        self.overlay = [None; NUM_LEDS];
        self.refresh(cfg, false)
    }

    /// Слой плагинов целиком (plugin_host.rs): светодиоды видимых индикаторов
    pub fn set_plugin_leds(&mut self, leds: [Option<Look>; NUM_LEDS], cfg: &Config) -> Vec<Out> {
        self.plugins = leds;
        self.refresh(cfg, false)
    }

    /// Кадр светомузыки (music.rs); None - тишина или её выключили: лента снова как без неё
    pub fn set_music(&mut self, frame: Option<[u32; NUM_LEDS]>, cfg: &Config) -> Vec<Out> {
        self.music = frame;
        self.refresh(cfg, false)
    }

    /// Лента сейчас показывает музыку (а не заливку из окна и не то, что без неё)
    pub fn music_on(&self) -> bool {
        self.music.is_some() && self.fill == Fill::Off && self.device.is_some()
    }

    /// Что на ленте вместе с музыкой - цвета светодиодов для 3D-вида в окне. None - музыки на ленте нет
    pub fn music_strip(&self, cfg: &Config) -> Option<Vec<u32>> {
        self.music_on().then(|| self.looks_with(cfg, self.music.as_ref()).map(|l| l.map(|l| l.c1).to_vec()).unwrap_or_default())
    }

    /// «Залить ленту белым» / «Показать палитру» из окна
    pub fn set_fill(&mut self, fill: Fill, cfg: &Config) -> Vec<Out> {
        self.fill = fill;
        self.refresh(cfg, false)
    }

    // Прислать плате ленту, если она изменилась (force - даже если нет: плата её забыла)
    fn refresh(&mut self, cfg: &Config, force: bool) -> Vec<Out> {
        if self.device.is_none() {
            return vec![]; // пришлём, когда плата ответит на hello
        }
        let strip = self.strip(cfg);
        if !force && strip == self.sent {
            return vec![];
        }
        self.sent = strip.clone();
        strip.into_iter().map(Out::Send).collect()
    }

    fn max_pages(&self) -> u8 {
        self.device.as_ref().map(|d| d.max).unwrap_or(MAX_PAGES as u8).max(1)
    }

    /// Как должен светиться каждый светодиод. None - ленту рисует плата сама (точки страниц)
    fn looks(&self, cfg: &Config) -> Option<[Look; NUM_LEDS]> {
        self.looks_with(cfg, self.music.as_ref())
    }

    /// То же с этим кадром музыки (None - как без неё)
    fn looks_with(&self, cfg: &Config, music: Option<&[u32; NUM_LEDS]>) -> Option<[Look; NUM_LEDS]> {
        match self.fill {
            Fill::White => return Some([Look::solid(0xFF_FFFF); NUM_LEDS]),
            Fill::Palette => return Some(PALETTE.map(Look::solid)),
            Fill::Off => {}
        }
        let custom = cfg.pages.get(self.page as usize).and_then(|p| p.leds.as_ref());
        let nothing = |l: &[Option<Look>; NUM_LEDS]| l.iter().all(Option::is_none);
        if custom.is_none() && nothing(&self.overlay) && nothing(&self.plugins) && self.held_leds.is_empty() && music.is_none() {
            return None;
        }
        let dots = page_dots(cfg, self.page, self.max_pages());
        Some(std::array::from_fn(|i| {
            self.held_leds
                .iter()
                .rev()
                .find_map(|(_, l)| l[i])
                .or(self.overlay[i])
                .or(self.plugins[i])
                .or_else(|| music.map(|m| Look::solid(m[i])))
                .or_else(|| custom.and_then(|l| l.get(i)).map(Look::from_led))
                .unwrap_or(Look::solid(dots[i]))
        }))
    }

    fn strip(&self, cfg: &Config) -> Vec<Value> {
        match self.looks(cfg) {
            None => vec![protocol::auto()],
            Some(_) if self.fill == Fill::White => vec![protocol::led(None, 0xFF_FFFF, 0, 0, 1000)], // одной командой
            Some(looks) if self.music_on() => vec![protocol::leds(&looks.map(|l| l.c1))], // кадр музыки - одной командой
            Some(looks) => looks.iter().enumerate().map(|(i, l)| protocol::led(Some(i as u8), l.c1, l.c2, l.pat, l.ms)).collect(),
        }
    }

    /// Что сейчас рисует лента (без эффекта нажатия и показа страницы - их плата добавляет сама): картинка программы
    /// с узорами или точки страниц. Для 3D-вида в окне, он крутит узоры так же, как плата. Пусто - платы нет.
    /// Без музыки: её кадры окно получает отдельно (music_strip), иначе состояние менялось бы 40 раз в секунду
    pub fn strip_looks(&self, cfg: &Config) -> Vec<Look> {
        if self.device.is_none() {
            return vec![];
        }
        match self.looks_with(cfg, None) {
            Some(looks) => looks.to_vec(),
            None => page_dots(cfg, self.page, self.max_pages()).map(Look::solid).to_vec(),
        }
    }

    /// Основные цвета ленты (без мигания) - тестам удобно сверять. Пусто - платы нет
    #[cfg(test)]
    pub fn strip_colors(&self, cfg: &Config) -> Vec<u32> {
        self.strip_looks(cfg).iter().map(|l| l.c1).collect()
    }

    /// Точки страниц: их плата показывает cfg.pageShowMs после смены страницы поверх картинки программы. Пусто - платы нет
    pub fn page_dots_now(&self, cfg: &Config) -> Vec<u32> {
        if self.device.is_none() {
            return vec![];
        }
        page_dots(cfg, self.page, self.max_pages()).to_vec()
    }

    fn on_key(&mut self, k: u8, e: KeyEvent, p: u8, held: bool, cfg: &Config) -> Vec<Out> {
        let Some(i) = (k as usize).checked_sub(1).filter(|&i| i < NUM_KEYS) else { return vec![] };
        // конец удержания - первым: отпускание пришло или пропало (новое нажатие без отпускания)
        let mut out: Vec<Out> = match e {
            KeyEvent::Up | KeyEvent::Down => self.end_hold(i).into_iter().collect(),
            KeyEvent::Hold => vec![],
        };
        let page = match e {
            KeyEvent::Down => {
                self.press_page[i] = Some(p);
                p
            }
            _ => self.press_page[i].unwrap_or(p),
        };
        if e == KeyEvent::Up {
            self.press_page[i] = None;
        }
        let late = self.late[i].take(); // нажали или отпустили - ждать больше нечего
        let Some(b) = cfg.binding(page as usize, i) else { return out };
        let place = place(k, page, cfg);
        let at = |trigger| At { key: k, page: page + 1, trigger };

        match e {
            KeyEvent::Down => {
                if b.is_empty() {
                    out.push(Out::Log(Level::Info, format!("{place}: ничего не назначено")));
                }
                out.extend(job(&b.press, &place, "нажатие", at(Trigger::Press)));
            }
            // плата сообщает об общем времени; у кнопки своё больше - ждать остаток
            KeyEvent::Hold => match b.hold_ms.unwrap_or(0).saturating_sub(cfg.device.hold_ms) {
                0 => out.extend(self.start_hold(i, page, cfg)),
                more => self.late[i] = Some(Instant::now() + Duration::from_millis(more as u64)),
            },
            KeyEvent::Up => {
                let held = held && late.is_none(); // отпустили раньше своего времени кнопки - это короткое нажатие
                // удержания на кнопке нет - долгое нажатие тоже считается коротким, иначе оно просто потеряется
                if !held || b.hold.is_empty() {
                    out.extend(job(&b.tap, &place, "короткое нажатие", at(Trigger::Tap)));
                }
                out.extend(job(&b.release, &place, "отпускание", at(Trigger::Release)));
            }
        }
        out
    }

    fn start_hold(&mut self, i: usize, page: u8, cfg: &Config) -> Option<Out> {
        let k = i as u8 + 1;
        let b = cfg.binding(page as usize, i)?;
        let place = place(k, page, cfg);
        let Out::Run(mut j) = job(&b.hold, &place, "удержание", At { key: k, page: page + 1, trigger: Trigger::Hold })? else { return None };
        j.hold = Hold::Start(k);
        self.holding[i] = true;
        Some(Out::Run(j))
    }

    /// Когда начнётся ближайшее удержание со своим временем кнопки: к этому моменту позвать late_holds
    pub fn next_hold(&self) -> Option<Instant> {
        self.late.iter().flatten().min().copied()
    }

    /// Удержания, у которых своё время кнопки вышло
    pub fn late_holds(&mut self, now: Instant, cfg: &Config) -> Vec<Out> {
        (0..NUM_KEYS)
            .filter_map(|i| {
                self.late[i].take_if(|t| *t <= now)?;
                self.start_hold(i, self.press_page[i]?, cfg)
            })
            .collect()
    }

    /// Действие «страница»: "next", "prev", "first" или номер с 1 -> номер страницы на плате с 0
    pub fn page_target(&self, to: &str, cfg: &Config) -> Result<u8, String> {
        let n = cfg.pages.len().clamp(1, self.max_pages() as usize) as u8;
        Ok(match to.trim() {
            "next" => (self.page + 1) % n,
            "prev" => (self.page + n - 1) % n,
            "first" => 0,
            s => match s.parse::<u8>() {
                Ok(x) if (1..=n).contains(&x) => x - 1,
                _ => return Err(format!("Нет страницы «{s}»: всего страниц {n}")),
            },
        })
    }
}

/// Начало строк журнала о кнопке. По нему окно узнаёт нажатия (src/lib/logfmt.ts, pressLine)
fn place(k: u8, page: u8, cfg: &Config) -> String {
    format!("Кнопка {k} · {}", cfg.pages[page as usize].name)
}

fn job(list: &[Action], place: &str, trigger: &str, at: At) -> Option<Out> {
    (!list.is_empty()).then(|| Out::Run(Job { actions: list.to_vec(), what: format!("{place}: {trigger}"), hold: Hold::No, at, reply: Reply::default() }))
}

/// led: 0 - все светодиоды, 1..5 - один
fn led_range(led: u8) -> Result<std::ops::Range<usize>, String> {
    match led as usize {
        0 => Ok(0..NUM_LEDS),
        n if n <= NUM_LEDS => Ok(n - 1..n),
        n => Err(format!("нет светодиода {n}: их {NUM_LEDS}")),
    }
}

/// Настройки платы из настроек программы - поля как в команде set (PROTOCOL.md). proto - версия протокола платы:
/// поля, которых старая плата не знает, ей не слать - она их не вернёт в state, и set уходил бы при каждом подключении
pub fn desired_settings(cfg: &Config, max: u8, proto: u32) -> Value {
    let d = &cfg.device;
    let n = cfg.pages.len().clamp(1, (max as usize).max(1));
    let mut set = json!({
        "bright": d.brightness,
        "wb": d.white_balance,
        "eq": d.color_eq,
        "rev": d.reversed,
        "pages": n,
        "menu": d.menu_key,
        "hold": d.hold_ms,
        "pms": d.page_show_ms,
        "idle": d.idle,
        "ic": color(&d.idle_color),
        "pc": cfg.pages.iter().take(n).map(|p| color(&p.color)).collect::<Vec<_>>(),
        "fx": d.press_fx as u8,
        "fxc": color(&d.press_color),
        "fxms": d.press_ms,
    });
    if proto >= SLEEP_SET_PROTO {
        set["sleep"] = json!(d.sleep_sec);
    }
    set
}

/// Есть ли в want что-то, чего нет в настройках платы. Цветов страниц у платы MAX_PAGES - сравниваем начало
pub fn differs(want: &Value, have: &Value) -> bool {
    let (Some(w), Some(h)) = (want.as_object(), have.as_object()) else { return true };
    w.iter().any(|(k, v)| match (v, h.get(k)) {
        (Value::Array(a), Some(Value::Array(b))) if k == "pc" => b.len() < a.len() || a.iter().zip(b).any(|(x, y)| x != y),
        (v, Some(hv)) => v != hv,
        (_, None) => true,
    })
}

/// Точки с номером страницы - как drawPage() в прошивке: тусклые - сколько страниц, яркая - текущая.
/// Страница одна - точек нет: листать нечего, лента тёмная
pub fn page_dots(cfg: &Config, page: u8, max: u8) -> [u32; NUM_LEDS] {
    let n = cfg.pages.len().clamp(1, (max as usize).max(1));
    let mut out = [0; NUM_LEDS];
    if n < 2 {
        return out;
    }
    for (i, dot) in out.iter_mut().enumerate().take(n) {
        *dot = dim(color(&cfg.pages[i].color));
    }
    if let Some(p) = cfg.pages.get(page as usize) {
        out[page as usize % NUM_LEDS] = color(&p.color);
    }
    out
}

// nscale8_video(DOT_DIM) из FastLED, как в прошивке: ненулевой канал не гаснет до нуля
fn dim(c: u32) -> u32 {
    let ch = |v: u32| if v == 0 { 0 } else { ((v * DOT_DIM) >> 8) + 1 };
    (ch(c >> 16 & 0xFF) << 16) | (ch(c >> 8 & 0xFF) << 8) | ch(c & 0xFF)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Binding, KeyMode, Pattern};

    fn state(cfg: &Config, p: u8) -> FromDeck {
        state_proto(cfg, p, 1)
    }

    fn state_proto(cfg: &Config, p: u8, proto: u32) -> FromDeck {
        let mut set = desired_settings(cfg, 8, proto);
        set["pc"] = json!([1, 2, 3, 4, 5, 6, 7, 8]); // у платы всегда 8 цветов
        for (i, pg) in cfg.pages.iter().enumerate() {
            set["pc"][i] = json!(color(&pg.color));
        }
        FromDeck::State(DeckState { name: "StreamDeck".into(), id: "X".into(), proto, fw: None, keys: 6, leds: 5, max: 8, p, bt: false, set })
    }

    fn key(k: u8, e: KeyEvent, p: u8, held: bool) -> FromDeck {
        FromDeck::Key { k, e, p, ms: 0, held }
    }

    fn hk(k: &str) -> Action {
        Action::Hotkey { keys: k.into(), mode: KeyMode::Tap, repeat: false }
    }

    fn runs(out: &[Out]) -> Vec<(Vec<Action>, String)> {
        out.iter().filter_map(|o| if let Out::Run(j) = o { Some((j.actions.clone(), j.what.clone())) } else { None }).collect()
    }

    fn sends(out: &[Out]) -> Vec<Value> {
        out.iter().filter_map(|o| if let Out::Send(v) = o { Some(v.clone()) } else { None }).collect()
    }

    fn config() -> Config {
        let mut c = Config::default();
        c.pages[0].keys[0] = Binding { press: vec![hk("a")], ..Default::default() };
        c.pages[0].keys[1] = Binding { tap: vec![hk("b")], hold: vec![hk("c")], ..Default::default() };
        c.pages[0].keys[2] = Binding { tap: vec![hk("d")], release: vec![hk("e")], ..Default::default() };
        c.pages[1].keys[0] = Binding { press: vec![hk("x")], ..Default::default() };
        c
    }

    // плата на связи, на ленте её точки страниц
    fn connected(cfg: &Config) -> Session {
        let mut s = Session::new(cfg);
        assert_eq!(sends(&s.on_message(state(cfg, 0), cfg)), vec![protocol::auto()]);
        s
    }

    const PURPLE: Look = Look { c1: 0x8000FF, c2: 0, pat: 2, ms: 1500 }; // дышит фиолетовым

    fn led_cmd(i: u8, l: Look) -> Value {
        protocol::led(Some(i), l.c1, l.c2, l.pat, l.ms)
    }

    #[test]
    fn same_settings_no_set() {
        let cfg = config();
        let s = connected(&cfg);
        assert!(s.device.is_some());
    }

    #[test]
    fn different_settings_set_once() {
        let mut cfg = config();
        let st = state(&cfg, 0);
        cfg.device.brightness = 200;
        let mut s = Session::new(&cfg);
        let out = s.on_message(st.clone(), &cfg);
        let sent = sends(&out);
        assert_eq!(sent[0]["t"], "set");
        assert_eq!(sent[0]["v"]["bright"], 200);
        assert_eq!(sent[0]["v"]["pages"], 2);
        // плата ответила, но значение не приняла - второй раз не шлём, а говорим человеку
        let out = s.on_message(st, &cfg);
        assert!(sends(&out).iter().all(|v| v["t"] != "set"));
        assert!(out.iter().any(|o| matches!(o, Out::Log(Level::Warn, _))));
    }

    #[test]
    fn press_runs_on_down() {
        let cfg = config();
        let mut s = Session::new(&cfg);
        let out = s.on_message(key(1, KeyEvent::Down, 0, false), &cfg);
        assert_eq!(runs(&out), vec![(vec![hk("a")], "Кнопка 1 · Медиа: нажатие".to_string())]);
        assert!(runs(&s.on_message(key(1, KeyEvent::Up, 0, false), &cfg)).is_empty());
    }

    fn holds(out: &[Out]) -> Vec<Hold> {
        out.iter().filter_map(|o| if let Out::Run(j) = o { Some(j.hold) } else { None }).collect()
    }

    #[test]
    fn tap_or_hold() {
        let cfg = config();
        let mut s = Session::new(&cfg);
        s.on_message(key(2, KeyEvent::Down, 0, false), &cfg);
        assert_eq!(runs(&s.on_message(key(2, KeyEvent::Up, 0, false), &cfg))[0].0, vec![hk("b")]);
        s.on_message(key(2, KeyEvent::Down, 0, false), &cfg);
        let out = s.on_message(key(2, KeyEvent::Hold, 0, false), &cfg);
        assert_eq!(runs(&out)[0].0, vec![hk("c")]);
        assert_eq!(holds(&out), vec![Hold::Start(2)]);
        // отпустили - только конец удержания, короткого нажатия нет
        assert_eq!(holds(&s.on_message(key(2, KeyEvent::Up, 0, true), &cfg)), vec![Hold::End(2)]);
    }

    // Своё время кнопки: плата сообщает об удержании по общему, а действие ждёт своего. Отпустили раньше - короткое
    #[test]
    fn button_with_its_own_hold_time() {
        let mut cfg = config();
        cfg.device.hold_ms = 100;
        cfg.pages[0].keys[1].hold_ms = Some(300);
        let mut s = Session::new(&cfg);
        let soon = |ms| Instant::now() + Duration::from_millis(ms);
        s.on_message(key(2, KeyEvent::Down, 0, false), &cfg);
        assert!(runs(&s.on_message(key(2, KeyEvent::Hold, 0, false), &cfg)).is_empty());
        assert!(s.next_hold().unwrap() > Instant::now());
        assert!(s.late_holds(Instant::now(), &cfg).is_empty());
        let out = s.on_message(key(2, KeyEvent::Up, 0, true), &cfg); // плата считает это удержанием, кнопка - ещё нет
        assert_eq!(runs(&out)[0].0, vec![hk("b")]);
        assert_eq!(holds(&out), vec![Hold::No]);
        assert!(s.next_hold().is_none() && s.late_holds(soon(900), &cfg).is_empty(), "удержание не догоняет после отпускания");
        // додержали - удержание, один раз; страницу при этом могли переключить
        s.on_message(key(2, KeyEvent::Down, 0, false), &cfg);
        s.on_message(key(2, KeyEvent::Hold, 0, false), &cfg);
        s.set_page(1);
        let out = s.late_holds(soon(250), &cfg);
        assert_eq!((runs(&out)[0].0.clone(), holds(&out)), (vec![hk("c")], vec![Hold::Start(2)]));
        assert!(s.late_holds(soon(900), &cfg).is_empty());
        assert_eq!(holds(&s.on_message(key(2, KeyEvent::Up, 0, true), &cfg)), vec![Hold::End(2)]);
        // своё не больше общего - сразу, как у всех; связь пропала - ждать нечего
        cfg.pages[0].keys[1].hold_ms = Some(100);
        s.on_message(key(2, KeyEvent::Down, 0, false), &cfg);
        assert_eq!(holds(&s.on_message(key(2, KeyEvent::Hold, 0, false), &cfg)), vec![Hold::Start(2)]);
        cfg.pages[0].keys[1].hold_ms = Some(300);
        s.on_message(key(2, KeyEvent::Down, 0, false), &cfg);
        s.on_message(key(2, KeyEvent::Hold, 0, false), &cfg);
        s.reset();
        assert!(s.next_hold().is_none());
    }

    // Удержание действует, пока держат: на отпускание - конец удержания, и только один раз
    #[test]
    fn hold_ends_on_release_once() {
        let mut cfg = config();
        cfg.pages[0].keys[1].release = vec![hk("r")];
        let mut s = Session::new(&cfg);
        s.on_message(key(2, KeyEvent::Down, 0, false), &cfg);
        s.on_message(key(2, KeyEvent::Hold, 0, false), &cfg);
        let out = s.on_message(key(2, KeyEvent::Up, 0, true), &cfg);
        assert_eq!(holds(&out), vec![Hold::End(2), Hold::No]); // сначала конец удержания, потом «отпускание»
        assert_eq!(runs(&out)[1].0, vec![hk("r")]);
        s.on_message(key(2, KeyEvent::Down, 0, false), &cfg);
        assert!(!holds(&s.on_message(key(2, KeyEvent::Up, 0, false), &cfg)).contains(&Hold::End(2)));
        // на кнопке без удержания конца удержания нет
        s.on_message(key(1, KeyEvent::Down, 0, false), &cfg);
        s.on_message(key(1, KeyEvent::Hold, 0, false), &cfg);
        assert!(holds(&s.on_message(key(1, KeyEvent::Up, 0, true), &cfg)).is_empty());
    }

    // Отпускание не пришло (выдернули USB, плата перезагрузилась) - удержание всё равно заканчивается
    #[test]
    fn hold_ends_without_release() {
        let cfg = config();
        let mut s = connected(&cfg);
        s.on_message(key(2, KeyEvent::Down, 0, false), &cfg);
        s.on_message(key(2, KeyEvent::Hold, 0, false), &cfg);
        assert_eq!(holds(&s.reset()), vec![Hold::End(2)]);
        assert!(s.reset().is_empty());
        // новое нажатие без отпускания: сначала конец прошлого удержания
        s.on_message(key(2, KeyEvent::Down, 0, false), &cfg);
        s.on_message(key(2, KeyEvent::Hold, 0, false), &cfg);
        assert_eq!(holds(&s.on_message(key(2, KeyEvent::Down, 0, false), &cfg)), vec![Hold::End(2)]);
    }

    // Светодиод удержания горит поверх индикаторов, пока держат; отпустили - лента как была
    #[test]
    fn hold_led_lasts_while_held() {
        let cfg = config();
        let mut s = connected(&cfg);
        let sent = sends(&s.hold_led(1, 0, PURPLE, &cfg).unwrap());
        assert_eq!(sent, (0..5).map(|i| led_cmd(i, PURPLE)).collect::<Vec<_>>());
        assert_eq!(sends(&s.hold_end(1, &cfg)), vec![protocol::auto()]);
        // поверх индикатора: отпустили - индикатор снова виден
        let red = Look::solid(0xFF0000);
        s.led_action(3, red, LedMode::On, &cfg).unwrap();
        s.hold_led(1, 3, PURPLE, &cfg).unwrap();
        assert_eq!(s.strip_colors(&cfg)[2], PURPLE.c1);
        s.hold_end(1, &cfg);
        assert_eq!(s.strip_colors(&cfg)[2], 0xFF0000);
        assert!(s.hold_led(1, 6, PURPLE, &cfg).is_err());
    }

    #[test]
    fn long_press_without_hold_is_tap() {
        let cfg = config();
        let mut s = Session::new(&cfg);
        s.on_message(key(3, KeyEvent::Down, 0, false), &cfg);
        assert!(runs(&s.on_message(key(3, KeyEvent::Hold, 0, false), &cfg)).is_empty());
        let r = runs(&s.on_message(key(3, KeyEvent::Up, 0, true), &cfg));
        assert_eq!(r.iter().map(|x| x.0.clone()).collect::<Vec<_>>(), vec![vec![hk("d")], vec![hk("e")]]);
    }

    #[test]
    fn release_uses_page_of_press() {
        let mut cfg = config();
        cfg.pages[0].keys[0] = Binding { release: vec![hk("p0")], ..Default::default() };
        cfg.pages[1].keys[0] = Binding { release: vec![hk("p1")], ..Default::default() };
        let mut s = Session::new(&cfg);
        s.on_message(key(1, KeyEvent::Down, 0, false), &cfg);
        s.on_message(FromDeck::Page { p: 1, n: 2 }, &cfg);
        assert_eq!(runs(&s.on_message(key(1, KeyEvent::Up, 1, false), &cfg))[0].0, vec![hk("p0")]);
    }

    #[test]
    fn empty_key_is_reported() {
        let cfg = config();
        let mut s = Session::new(&cfg);
        let out = s.on_message(key(6, KeyEvent::Down, 1, false), &cfg); // на 2-й странице 6-я пустая
        assert!(matches!(&out[0], Out::Log(Level::Info, t) if t.contains("ничего не назначено")));
        assert!(s.on_message(key(9, KeyEvent::Down, 0, false), &cfg).is_empty());
    }

    #[test]
    fn page_leds_sent_on_page_change() {
        let mut cfg = config();
        cfg.pages[1].leds = Some(vec![Led { color: "#ff0000".into(), pattern: Pattern::Blink, ms: 500, ..Default::default() }; 5]);
        let mut s = connected(&cfg);
        let sent = sends(&s.on_message(FromDeck::Page { p: 1, n: 2 }, &cfg));
        assert_eq!(sent.len(), 5);
        assert_eq!(sent[4], json!({"t":"led","i":4,"c":[0xFF0000,0],"pat":1,"ms":500}));
        assert_eq!(sends(&s.on_message(FromDeck::Page { p: 0, n: 2 }, &cfg)), vec![protocol::auto()]);
        // точки страниц плата меняет сама - программе слать нечего
        let mut s = connected(&config());
        assert!(sends(&s.on_message(FromDeck::Page { p: 1, n: 2 }, &config())).is_empty());
    }

    #[test]
    fn config_change_sends_only_differences() {
        let mut cfg = config();
        let mut s = Session::new(&cfg);
        assert!(s.on_config_changed(&cfg).is_empty()); // платы нет - слать некому
        s.on_message(state(&cfg, 0), &cfg);
        cfg.pages[0].keys[4].label = "Новое имя".into();
        assert!(s.on_config_changed(&cfg).is_empty()); // имя кнопки плате не нужно
        cfg.pages[0].color = "#123456".into();
        assert_eq!(sends(&s.on_config_changed(&cfg))[0]["v"]["pc"][0], 0x123456);
    }

    // Время сна - только плате, которая его знает (протокол 8+): старая не вернула бы его в state, и set уходил бы снова
    #[test]
    fn sleep_time_only_for_new_board() {
        let mut cfg = config();
        cfg.device.sleep_sec = 60;
        let mut s = Session::new(&cfg);
        s.on_message(state(&cfg, 0), &cfg); // старая плата (протокол 1), её state - без sleep
        cfg.device.sleep_sec = 90;
        assert!(sends(&s.on_config_changed(&cfg)).is_empty());

        let mut s = Session::new(&cfg);
        let mut board = cfg.clone();
        board.device.sleep_sec = 10; // плата спит через 10 с - программа просит 90
        let set = sends(&s.on_message(state_proto(&board, 0, SLEEP_SET_PROTO), &cfg));
        assert_eq!(set[0]["v"]["sleep"], 90);
        cfg.device.sleep_sec = 120;
        assert_eq!(sends(&s.on_config_changed(&cfg))[0]["v"]["sleep"], 120);
    }

    // «Залить ленту белым» + двигаем баланс белого: ответ платы на set не должен гасить ленту
    #[test]
    fn set_reply_keeps_leds() {
        let mut cfg = config();
        let mut s = connected(&cfg);
        assert_eq!(sends(&s.set_fill(Fill::White, &cfg)), vec![protocol::led(None, 0xFF_FFFF, 0, 0, 1000)]);
        cfg.device.white_balance = [200, 255, 255];
        let out = sends(&s.on_config_changed(&cfg));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["v"]["wb"], json!([200, 255, 255])); // только настройки, ленту не трогаем
        assert!(sends(&s.on_message(state(&cfg, 0), &cfg)).is_empty()); // ответ на set - тоже не трогаем
        // а если state пришёл сам (плата перезагрузилась) - картинку вернуть
        assert_eq!(sends(&s.on_message(state(&cfg, 0), &cfg)), vec![protocol::led(None, 0xFF_FFFF, 0, 0, 1000)]);
        // сменили страницу - белый снимается
        assert_eq!(sends(&s.on_message(FromDeck::Page { p: 1, n: 2 }, &cfg)), vec![protocol::auto()]);
        assert_eq!(s.fill, Fill::Off);
    }

    // «Показать палитру» + двигаем выравнивание цветов: на ленте разные цвета рядом, плате уходит eq
    #[test]
    fn palette_for_color_eq() {
        let mut cfg = config();
        let mut s = connected(&cfg);
        let sent = sends(&s.set_fill(Fill::Palette, &cfg));
        assert_eq!(sent, PALETTE.iter().enumerate().map(|(i, &c)| led_cmd(i as u8, Look::solid(c))).collect::<Vec<_>>());
        assert_eq!(s.strip_colors(&cfg), PALETTE.to_vec());
        cfg.device.color_eq = 100;
        let out = sends(&s.on_config_changed(&cfg));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["v"]["eq"], 100); // только настройки, ленту не трогаем
        // палитра и белый - одно на двоих: включили белый - палитра ушла
        assert_eq!(sends(&s.set_fill(Fill::White, &cfg)), vec![protocol::led(None, 0xFF_FFFF, 0, 0, 1000)]);
        assert_eq!(sends(&s.set_fill(Fill::Off, &cfg)), vec![protocol::auto()]);
    }

    // Индикатор поверх точек страниц: остальные светодиоды показывают точки, как рисует плата
    #[test]
    fn indicator_toggle_keeps_page_dots() {
        let cfg = config(); // 2 страницы: синяя #0060ff и зелёная #00d060, открыта первая
        let mut s = connected(&cfg);
        let sent = sends(&s.led_action(2, PURPLE, LedMode::Toggle, &cfg).unwrap());
        let blue = Look::solid(0x0060FF);
        let green_dim = Look::solid(dim(0x00D060));
        assert_eq!(sent, vec![led_cmd(0, blue), led_cmd(1, PURPLE), led_cmd(2, Look::solid(0)), led_cmd(3, Look::solid(0)), led_cmd(4, Look::solid(0))]);
        assert_eq!(s.strip_colors(&cfg), vec![0x0060FF, 0x8000FF, 0, 0, 0]);
        // окну - светодиоды целиком, с узором: 3D-вид крутит его сам
        assert_eq!(s.strip_looks(&cfg), vec![blue, PURPLE, Look::solid(0), Look::solid(0), Look::solid(0)]);
        assert_eq!(s.page_dots_now(&cfg), vec![0x0060FF, green_dim.c1, 0, 0, 0]);
        // нажали ещё раз - погас, ленту снова рисует плата
        assert_eq!(sends(&s.led_action(2, PURPLE, LedMode::Toggle, &cfg).unwrap()), vec![protocol::auto()]);
        assert_eq!(s.strip_colors(&cfg), vec![0x0060FF, green_dim.c1, 0, 0, 0]);
        assert_eq!(s.strip_looks(&cfg)[1], green_dim);
    }

    #[test]
    fn indicator_on_off_and_clear_all() {
        let cfg = config();
        let mut s = connected(&cfg);
        assert_eq!(sends(&s.led_action(0, PURPLE, LedMode::On, &cfg).unwrap()).len(), 5);
        assert!(sends(&s.led_action(0, PURPLE, LedMode::On, &cfg).unwrap()).is_empty()); // уже горит
        s.led_action(5, PURPLE, LedMode::Off, &cfg).unwrap();
        assert_eq!(s.strip_colors(&cfg)[4], 0);
        assert_eq!(sends(&s.clear_indicators(&cfg)), vec![protocol::auto()]);
        assert!(s.led_action(6, PURPLE, LedMode::On, &cfg).is_err());
    }

    #[test]
    fn indicators_survive_page_change_and_reconnect() {
        let cfg = config();
        let mut s = connected(&cfg);
        s.led_action(1, PURPLE, LedMode::On, &cfg).unwrap();
        let sent = sends(&s.on_message(FromDeck::Page { p: 1, n: 2 }, &cfg));
        assert_eq!(sent[0], led_cmd(0, PURPLE)); // индикатор остался
        assert_eq!(sent[1], led_cmd(1, Look::solid(0x00D060))); // а точка текущей страницы переехала
        s.reset(); // USB выдернули
        let sent = sends(&s.on_message(state(&cfg, 1), &cfg)); // и вставили
        assert_eq!(sent[0], led_cmd(0, PURPLE));
    }

    // Слой плагинов: выше точек страниц, ниже индикаторов; погас - ленту снова рисует плата
    #[test]
    fn plugin_leds_between_indicators_and_dots() {
        let cfg = config();
        let mut s = connected(&cfg);
        let green = Look::solid(0x1DB954);
        let mut layer = [None; NUM_LEDS];
        layer[1] = Some(green);
        let sent = sends(&s.set_plugin_leds(layer, &cfg));
        assert_eq!(sent.len(), 5);
        assert_eq!(sent[1], led_cmd(1, green));
        assert_eq!(s.strip_colors(&cfg), vec![0x0060FF, 0x1DB954, 0, 0, 0]);
        // индикатор «Светодиод» закрывает светодиод плагина, погас - плагин снова виден
        s.led_action(2, PURPLE, LedMode::On, &cfg).unwrap();
        assert_eq!(s.strip_colors(&cfg)[1], 0x8000FF);
        s.led_action(2, PURPLE, LedMode::Off, &cfg).unwrap();
        assert_eq!(s.strip_colors(&cfg)[1], 0x1DB954);
        assert_eq!(sends(&s.set_plugin_leds([None; NUM_LEDS], &cfg)), vec![protocol::auto()]);
    }

    // Светомузыка: кадр одной командой leds поверх точек страниц, под индикаторами; тишина - снова точки (auto)
    #[test]
    fn music_between_plugins_and_dots() {
        let cfg = config();
        let mut s = connected(&cfg);
        let frame = [0x110000, 0x220000, 0x330000, 0x440000, 0x550000];
        assert_eq!(sends(&s.set_music(Some(frame), &cfg)), vec![protocol::leds(&frame)]);
        assert!(s.music_on());
        assert_eq!(s.music_strip(&cfg), Some(frame.to_vec()));
        // тот же кадр второй раз не уходит: связь держит пинг
        assert!(sends(&s.set_music(Some(frame), &cfg)).is_empty());
        // состояние для окна - без музыки (её кадры окно получает отдельно): точки страниц
        assert_eq!(s.strip_colors(&cfg), vec![0x0060FF, dim(0x00D060), 0, 0, 0]);
        // индикатор с узором закрывает свой светодиод ровным первым цветом - кадр leds узоров не умеет
        let sent = sends(&s.led_action(2, PURPLE, LedMode::On, &cfg).unwrap());
        assert_eq!(sent, vec![protocol::leds(&[0x110000, 0x8000FF, 0x330000, 0x440000, 0x550000])]);
        // индикатор погас - снова только музыка; тишина - лента как без неё
        s.clear_indicators(&cfg);
        assert_eq!(sends(&s.set_music(None, &cfg)), vec![protocol::auto()]);
        assert!(!s.music_on() && s.music_strip(&cfg).is_none());
        // заливка из окна закрывает и музыку
        s.set_music(Some(frame), &cfg);
        assert_eq!(sends(&s.set_fill(Fill::White, &cfg)), vec![protocol::led(None, 0xFF_FFFF, 0, 0, 1000)]);
        assert!(!s.music_on());
        // индикатор с узором без музыки - снова узором
        s.set_fill(Fill::Off, &cfg);
        s.set_music(None, &cfg);
        assert_eq!(sends(&s.led_action(2, PURPLE, LedMode::On, &cfg).unwrap())[1], led_cmd(1, PURPLE));
    }

    // Удалил или поменял действие «Светодиод» - его индикатор не должен остаться гореть
    #[test]
    fn changed_led_actions_clear_indicators() {
        let mut cfg = config();
        let led = Action::Led { led: 0, mode: LedMode::Toggle, color: "#8000ff".into(), color2: "#000000".into(), pattern: Pattern::Breathe, ms: 1500 };
        cfg.pages[0].keys[0] = Binding { press: vec![led], ..Default::default() };
        let mut s = connected(&cfg);
        s.led_action(0, PURPLE, LedMode::Toggle, &cfg).unwrap();
        cfg.pages[0].keys[0].label = "подпись".into(); // само действие не тронули - индикатор горит
        assert!(sends(&s.on_config_changed(&cfg)).is_empty());
        cfg.pages[0].keys[0].press = vec![Action::Run { command: "say привет".into() }]; // заменили на команду
        let out = s.on_config_changed(&cfg);
        assert_eq!(sends(&out), vec![protocol::auto()]);
        assert!(out.iter().any(|o| matches!(o, Out::Log(Level::Info, _))));
    }

    // эффект нажатия - настройка платы: включили в окне - ушёл set с fx/fxc/fxms
    #[test]
    fn press_fx_goes_to_board() {
        use crate::config::PressFx;
        let mut cfg = config();
        let mut s = connected(&cfg);
        cfg.device.press_fx = PressFx::Run;
        cfg.device.press_color = "#ff8800".into();
        let v = &sends(&s.on_config_changed(&cfg))[0]["v"];
        assert_eq!((v["fx"].clone(), v["fxc"].clone(), v["fxms"].clone()), (json!(2), json!(0xFF8800), json!(400)));
        // бегущие огни у индикатора - узор 4
        let run = Look::from_led(&Led { color: "#00ff00".into(), pattern: Pattern::Run, ms: 800, ..Default::default() });
        assert_eq!(sends(&s.led_action(1, run, LedMode::On, &cfg).unwrap())[0]["pat"], 4);
    }

    // плата-клавиатура: из state и события bt; связь по USB пропала - нажимать через плату нельзя
    #[test]
    fn bluetooth_keyboard_state() {
        let cfg = config();
        let mut s = Session::new(&cfg);
        s.on_message(state(&cfg, 0), &cfg);
        assert!(!s.bt);
        let out = s.on_message(FromDeck::Bt { on: true }, &cfg);
        assert!(s.bt);
        assert!(matches!(&out[..], [Out::Log(Level::Info, _)]), "человеку сказано, кто теперь нажимает");
        assert!(s.on_message(FromDeck::Bt { on: true }, &cfg).is_empty()); // не поменялось - молчим
        s.reset();
        assert!(!s.bt);
        let FromDeck::State(mut st) = state(&cfg, 0) else { unreachable!() };
        st.bt = true; // плата перезагрузилась, а компьютер уже подключён к ней по Bluetooth
        s.on_message(FromDeck::State(st), &cfg);
        assert!(s.bt);
    }

    // pong сверяет Bluetooth: событие bt потерялось - программа узнаёт правду на следующем пинге
    #[test]
    fn pong_fixes_lost_bt_event() {
        let cfg = config();
        let mut s = Session::new(&cfg);
        s.on_message(state(&cfg, 0), &cfg);
        assert!(s.on_message(FromDeck::Pong { bt: Some(false) }, &cfg).is_empty()); // и так знали - молчим
        assert!(s.on_message(FromDeck::Pong { bt: None }, &cfg).is_empty()); // старая прошивка - ничего не меняет
        assert!(!s.bt);
        let out = s.on_message(FromDeck::Pong { bt: Some(true) }, &cfg);
        assert!(s.bt);
        assert!(matches!(&out[..], [Out::Log(Level::Warn, _), Out::Log(Level::Info, _)]), "в журнале видно, что событие потерялось");
        let out = s.on_message(FromDeck::Pong { bt: Some(false) }, &cfg);
        assert!(!s.bt);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn dots_like_firmware() {
        assert_eq!(dim(0x0060FF), 0x001028); // 0x60 * 40 / 256 + 1 = 0x10, 0xFF -> 0x28
        assert_eq!(dim(0), 0);
        let cfg = config();
        assert_eq!(page_dots(&cfg, 1, 8), [dim(0x0060FF), 0x00D060, 0, 0, 0]);
        let mut one = config();
        one.pages.truncate(1);
        assert_eq!(page_dots(&one, 0, 8), [0; NUM_LEDS], "одна страница - точек нет");
    }

    #[test]
    fn page_targets() {
        let cfg = config(); // 2 страницы
        let mut s = Session::new(&cfg);
        assert_eq!(s.page_target("next", &cfg), Ok(1));
        assert_eq!(s.page_target("prev", &cfg), Ok(1));
        s.page = 1;
        assert_eq!(s.page_target("next", &cfg), Ok(0));
        assert_eq!(s.page_target("first", &cfg), Ok(0));
        assert_eq!(s.page_target("2", &cfg), Ok(1));
        assert!(s.page_target("3", &cfg).is_err());
        assert!(s.page_target("0", &cfg).is_err());
    }
}
