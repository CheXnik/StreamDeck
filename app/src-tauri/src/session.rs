// ================================================ // РАЗГОВОР С ПЛАТОЙ
// Что ответить плате и что выполнить на каждое её сообщение. Без порта и потоков - проверяется тестами.
//
// Бинды: страница -> кнопка -> что делать на нажатие / короткое нажатие / удержание / отпускание.
// Страницу хранит плата и присылает в каждом событии кнопки. Для отпускания и удержания берётся страница
// из нажатия: пока кнопку держат, страницу могли переключить (PROTOCOL.md).
// Удержание действует, пока кнопку держат (actions.rs): отпустили - Session шлёт конец удержания.
//
// Лента - четыре слоя, верхний закрывает нижние:
//   1. «Залить белым» - из окна, для настройки баланса белого. Снимается в окне или сменой страницы;
//   2. светодиоды удержания - горят, пока держат кнопку;
//   3. индикаторы - светодиоды, зажжённые действиями «Светодиод». Горят на всех страницах, пока их не погасят:
//      повторным нажатием (режим вкл/выкл), действием «погасить» или «погасить все индикаторы».
//      Изменил или удалил такое действие в настройках - его индикаторы гаснут сами;
//   4. подсветка страницы - своя у страницы или точки с номером страницы.
// Если нет ни белого, ни удержания, ни индикаторов, ни своей подсветки - ленту рисует плата сама (команда auto): так она
// меняет точки страниц мгновенно, не дожидаясь программы. Иначе программа шлёт все 5 светодиодов, а точки
// страниц рисует так же, как плата.
use crate::actions::{Hold, Job};
use crate::config::{color, Action, Config, Led, LedMode, MAX_PAGES, NUM_KEYS, NUM_LEDS};
use crate::protocol::{self, DeckState, FromDeck, KeyEvent, PROTOCOL_VERSION};
use crate::state::Level;
use serde_json::{json, Value};

const DOT_DIM: u32 = 40; // яркость точек остальных страниц - как DOT_DIM в прошивке (Effects.cpp)

#[derive(Debug, PartialEq)]
pub enum Out {
    Send(Value),        // команда плате
    Run(Job),           // выполнить действия
    Log(Level, String), // сказать человеку
}

/// Как светится один светодиод: цвета 0xRRGGBB, узор (номер как в прошивке), период
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    pub white: bool,                     // лента залита белым
    overlay: [Option<Look>; NUM_LEDS],   // индикаторы
    held_leds: Vec<(u8, [Option<Look>; NUM_LEDS])>, // светодиоды удержания: кнопка и её светодиоды, последняя - сверху
    awaiting_set: bool,                  // отправили set, ждём state в ответ
    press_page: [Option<u8>; NUM_KEYS], // на какой странице нажали кнопку
    holding: [bool; NUM_KEYS],           // у кнопки началось удержание - на отпускание нужен его конец
    sent: Vec<Value>,                    // что сейчас на ленте платы: последние отправленные команды
    led_sig: String,                     // действия «Светодиод» в настройках (Config::led_actions_signature)
}

impl Session {
    pub fn new(cfg: &Config) -> Self {
        Session {
            device: None,
            page: 0,
            white: false,
            overlay: [None; NUM_LEDS],
            held_leds: vec![],
            awaiting_set: false,
            press_page: [None; NUM_KEYS],
            holding: [false; NUM_KEYS],
            sent: vec![],
            led_sig: cfg.led_actions_signature(),
        }
    }

    /// Связь пропала: забыть всё про плату. Индикаторы и белый остаются - после переподключения вернутся на ленту.
    /// Отпускания кнопок уже не придёт: удержания закончить сейчас, иначе клавиши так и останутся зажатыми
    pub fn reset(&mut self) -> Vec<Out> {
        self.device = None;
        self.awaiting_set = false;
        self.press_page = [None; NUM_KEYS];
        self.sent.clear();
        (0..NUM_KEYS).filter_map(|i| self.end_hold(i)).collect()
    }

    fn end_hold(&mut self, i: usize) -> Option<Out> {
        std::mem::take(&mut self.holding[i])
            .then(|| Out::Run(Job { actions: vec![], what: format!("Кнопка {}: удержание закончилось", i + 1), hold: Hold::End(i as u8 + 1) }))
    }

    pub fn on_message(&mut self, msg: FromDeck, cfg: &Config) -> Vec<Out> {
        match msg {
            FromDeck::State(s) => self.on_state(s, cfg),
            FromDeck::Key { k, e, p, held, .. } => self.on_key(k, e, p, held, cfg),
            FromDeck::Page { p, .. } => {
                self.set_page(p);
                self.refresh(cfg, false)
            }
            FromDeck::Pong => vec![],
            FromDeck::Err { e, cmd } => {
                let cmd = cmd.map(|c| format!(" «{c}»")).unwrap_or_default();
                vec![Out::Log(Level::Warn, format!("Плата не поняла команду{cmd}: {e}"))]
            }
        }
    }

    fn set_page(&mut self, p: u8) {
        if p != self.page {
            self.white = false; // ушли со страницы - настройка баланса закончилась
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
        let want = desired_settings(cfg, s.max);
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
            let want = desired_settings(cfg, dev.max);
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

    /// «Залить ленту белым» из окна
    pub fn set_white(&mut self, on: bool, cfg: &Config) -> Vec<Out> {
        self.white = on;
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
        if self.white {
            return Some([Look::solid(0xFF_FFFF); NUM_LEDS]);
        }
        let custom = cfg.pages.get(self.page as usize).and_then(|p| p.leds.as_ref());
        if custom.is_none() && self.overlay.iter().all(Option::is_none) && self.held_leds.is_empty() {
            return None;
        }
        let dots = page_dots(cfg, self.page, self.max_pages());
        Some(std::array::from_fn(|i| {
            self.held_leds
                .iter()
                .rev()
                .find_map(|(_, l)| l[i])
                .or(self.overlay[i])
                .or_else(|| custom.and_then(|l| l.get(i)).map(Look::from_led))
                .unwrap_or(Look::solid(dots[i]))
        }))
    }

    fn strip(&self, cfg: &Config) -> Vec<Value> {
        match self.looks(cfg) {
            None => vec![protocol::auto()],
            Some(_) if self.white => vec![protocol::led(None, 0xFF_FFFF, 0, 0, 1000)], // одной командой
            Some(looks) => looks.iter().enumerate().map(|(i, l)| protocol::led(Some(i as u8), l.c1, l.c2, l.pat, l.ms)).collect(),
        }
    }

    /// Цвета ленты для превью в окне (основной цвет, без мигания). Пусто - платы нет
    pub fn strip_colors(&self, cfg: &Config) -> Vec<u32> {
        if self.device.is_none() {
            return vec![];
        }
        match self.looks(cfg) {
            Some(looks) => looks.iter().map(|l| l.c1).collect(),
            None => page_dots(cfg, self.page, self.max_pages()).to_vec(),
        }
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
        let Some(b) = cfg.binding(page as usize, i) else { return out };
        let page_name = &cfg.pages[page as usize].name;
        let place = format!("Кнопка {k} · {page_name}");

        match e {
            KeyEvent::Down => {
                if b.is_empty() {
                    out.push(Out::Log(Level::Info, format!("{place}: ничего не назначено")));
                }
                out.extend(job(&b.press, &place, "нажатие"));
            }
            KeyEvent::Hold => {
                if let Some(Out::Run(mut j)) = job(&b.hold, &place, "удержание") {
                    j.hold = Hold::Start(k);
                    self.holding[i] = true;
                    out.push(Out::Run(j));
                }
            }
            KeyEvent::Up => {
                // удержания на кнопке нет - долгое нажатие тоже считается коротким, иначе оно просто потеряется
                if !held || b.hold.is_empty() {
                    out.extend(job(&b.tap, &place, "короткое нажатие"));
                }
                out.extend(job(&b.release, &place, "отпускание"));
            }
        }
        out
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

fn job(list: &[Action], place: &str, trigger: &str) -> Option<Out> {
    (!list.is_empty()).then(|| Out::Run(Job { actions: list.to_vec(), what: format!("{place}: {trigger}"), hold: Hold::No }))
}

/// led: 0 - все светодиоды, 1..5 - один
fn led_range(led: u8) -> Result<std::ops::Range<usize>, String> {
    match led as usize {
        0 => Ok(0..NUM_LEDS),
        n if n <= NUM_LEDS => Ok(n - 1..n),
        n => Err(format!("нет светодиода {n}: их {NUM_LEDS}")),
    }
}

/// Настройки платы из настроек программы - поля как в команде set (PROTOCOL.md)
pub fn desired_settings(cfg: &Config, max: u8) -> Value {
    let d = &cfg.device;
    let n = cfg.pages.len().clamp(1, (max as usize).max(1));
    json!({
        "bright": d.brightness,
        "wb": d.white_balance,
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
    })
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

/// Точки с номером страницы - как drawPage() в прошивке: тусклые - сколько страниц, яркая - текущая
pub fn page_dots(cfg: &Config, page: u8, max: u8) -> [u32; NUM_LEDS] {
    let n = cfg.pages.len().clamp(1, (max as usize).max(1));
    let mut out = [0; NUM_LEDS];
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
        let mut set = desired_settings(cfg, 8);
        set["pc"] = json!([1, 2, 3, 4, 5, 6, 7, 8]); // у платы всегда 8 цветов
        for (i, pg) in cfg.pages.iter().enumerate() {
            set["pc"][i] = json!(color(&pg.color));
        }
        FromDeck::State(DeckState { name: "StreamDeck".into(), id: "X".into(), proto: 1, keys: 6, leds: 5, max: 8, p, set })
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

    // «Залить ленту белым» + двигаем баланс белого: ответ платы на set не должен гасить ленту
    #[test]
    fn set_reply_keeps_leds() {
        let mut cfg = config();
        let mut s = connected(&cfg);
        assert_eq!(sends(&s.set_white(true, &cfg)), vec![protocol::led(None, 0xFF_FFFF, 0, 0, 1000)]);
        cfg.device.white_balance = [200, 255, 255];
        let out = sends(&s.on_config_changed(&cfg));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["v"]["wb"], json!([200, 255, 255])); // только настройки, ленту не трогаем
        assert!(sends(&s.on_message(state(&cfg, 0), &cfg)).is_empty()); // ответ на set - тоже не трогаем
        // а если state пришёл сам (плата перезагрузилась) - картинку вернуть
        assert_eq!(sends(&s.on_message(state(&cfg, 0), &cfg)), vec![protocol::led(None, 0xFF_FFFF, 0, 0, 1000)]);
        // сменили страницу - белый снимается
        assert_eq!(sends(&s.on_message(FromDeck::Page { p: 1, n: 2 }, &cfg)), vec![protocol::auto()]);
        assert!(!s.white);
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
        // нажали ещё раз - погас, ленту снова рисует плата
        assert_eq!(sends(&s.led_action(2, PURPLE, LedMode::Toggle, &cfg).unwrap()), vec![protocol::auto()]);
        assert_eq!(s.strip_colors(&cfg), vec![0x0060FF, green_dim.c1, 0, 0, 0]);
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

    #[test]
    fn dots_like_firmware() {
        assert_eq!(dim(0x0060FF), 0x001028); // 0x60 * 40 / 256 + 1 = 0x10, 0xFF -> 0x28
        assert_eq!(dim(0), 0);
        let cfg = config();
        assert_eq!(page_dots(&cfg, 1, 8), [dim(0x0060FF), 0x00D060, 0, 0, 0]);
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
