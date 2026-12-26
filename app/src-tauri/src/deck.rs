// ================================================ // СВЯЗЬ С ПЛАТОЙ
// Свой поток: находит плату по USB (VID:PID), открывает порт, здоровается, раз в секунду пингует,
// при обрыве переоткрывает порт раз в секунду. Строки из порта читает ещё один поток (reader) -
// ожидание данных не мешает пингу и командам из окна. Что отвечать плате, решает Session.
// Прошить плату (flash.rs): порт отпускается, прошивка идёт в своём потоке, потом связь - заново, как после обрыва.
// Журнал платы (boardlog.rs): забирается командой log кусками - следующий кусок просится, когда пришёл прошлый.
// «Усыпить плату»: команда sleep - плата засыпает и уходит из USB, программа ждёт её, как после обрыва.
// Так же плата засыпает сама, если не слышит программу дольше device.sleepSec (по умолчанию 10 с).
use crate::actions::Job;
use crate::boardlog::{BoardLog, Dump};
use crate::diag;
use crate::config::LedMode;
use crate::protocol::{self, FromDeck, USB_PID, USB_VID};
use crate::session::{Fill, Look, Out, Session};
use crate::state::{DeviceInfo, FlashState, Hub, Level, UiEvent};
use serde::Serialize;
use ts_rs::TS;
use serde_json::Value;
use serialport::{SerialPort, SerialPortType};
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const RETRY: Duration = Duration::from_secs(1); // переоткрывать порт
const PING: Duration = Duration::from_secs(1); // плата ждёт хоть что-то чаще, чем раз в 3 с
const HELLO_AGAIN: Duration = Duration::from_secs(2); // плата могла ещё загружаться и не услышать hello
const SILENT: Duration = Duration::from_secs(6); // порт открыт, а плата молчит - сказать человеку
const READ_TIMEOUT: Duration = Duration::from_millis(200);
const AFTER_FLASH: Duration = Duration::from_secs(1); // плата перезагружается в новую прошивку
const LOG_WAIT: Duration = Duration::from_secs(2); // плата не прислала кусок журнала за это время - не дождёмся
const LOG_PROTO: u32 = 5; // журнал платы - с этой версии протокола
const SLEEP_PROTO: u32 = 6; // команда sleep - с этой версии протокола
const SLEEP_WAIT: Duration = Duration::from_secs(5); // плата на связи так долго после sleep - не уснула
const ASLEEP: &str = "Плата спит. Разбудит любая её кнопка";

pub enum DeckMsg {
    Line(u64, FromDeck),  // строка от платы (номер подключения - чтобы не путать со старым портом)
    Lost(u64, String),    // порт отвалился
    ConfigChanged,        // настройки поменяли в окне
    Page(String),         // перейти на страницу: "next", "prev", "first" или номер с 1
    Led { led: u8, look: Look, mode: LedMode }, // действие «Светодиод»
    HoldLed { key: u8, led: u8, look: Look }, // «Светодиод» в удержании кнопки key: горит, пока её держат
    HoldEnd(u8),          // кнопку отпустили: её светодиоды удержания гаснут
    ClearIndicators,      // действие «Погасить все индикаторы»
    Fill(Fill),           // «Залить ленту белым» / «Показать палитру» из окна
    PressFx,              // показать эффект нажатия (кнопка «Показать» в окне)
    Keyboard { mods: u8, keys: Vec<u8> }, // плата-клавиатура: зажато ровно это (биты модификаторов и коды HID)
    Flash(Sender<Result<(), String>>), // прошить плату прошивкой из программы; ответ - когда закончится
    Flashed(Result<(), String>),       // поток прошивки закончил
    BoardLog(Sender<Result<BoardLog, String>>), // забрать журнал платы; ответ - когда заберётся весь
    Sleep(Sender<Result<(), String>>), // усыпить плату (до нажатия любой кнопки); ответ - команда ушла или отказ
    PluginLeds([Option<Look>; crate::config::NUM_LEDS]), // слой ленты «плагины» целиком (plugin_host.rs)
    Music(Option<[u32; crate::config::NUM_LEDS]>), // кадр светомузыки (music.rs); None - тишина или её выключили
}

/// Журнал платы забирается: что уже пришло, кому ответить, когда ждали последний кусок
struct Dumping {
    dump: Dump,
    reply: Sender<Result<BoardLog, String>>,
    asked: Instant,
}

pub fn channel() -> (Sender<DeckMsg>, Receiver<DeckMsg>) {
    mpsc::channel()
}

/// Как открыть порт по имени. В программе - настоящий порт, в тестах - готовый псевдотерминал
type Opener = Box<dyn FnMut(&str) -> Result<Box<dyn SerialPort>, String> + Send>;
/// Как прошить плату на порту. В программе - flash::flash, в тестах - ненастоящая прошивка
type FlashFn = Arc<dyn Fn(&str, &mut dyn FnMut(FlashState)) -> Result<(), String> + Send + Sync>;
/// Кому сказать, какая страница на плате (None - платы нет): видимость действий плагинов (plugin_host.rs)
pub type BoardView = Box<dyn FnMut(Option<u8>) + Send>;

pub fn spawn(hub: Hub, jobs: Sender<Job>, tx: Sender<DeckMsg>, rx: Receiver<DeckMsg>, view: BoardView) {
    spawn_with(hub, jobs, tx, rx, Box::new(open), Arc::new(crate::flash::flash), view);
}

fn spawn_with(hub: Hub, jobs: Sender<Job>, tx: Sender<DeckMsg>, rx: Receiver<DeckMsg>, opener: Opener, flasher: FlashFn, view: BoardView) {
    let session = Session::new(&hub.config());
    let deck = Deck {
        hub,
        jobs,
        tx,
        opener,
        flasher,
        view,
        flashing: None,
        dumping: None,
        sleeping: None,
        conn: None,
        gen: 0,
        session,
        next_try: Instant::now(),
        last_send: Instant::now(),
        problem: None,
    };
    thread::Builder::new().name("deck".into()).spawn(move || deck.run(rx)).expect("не удалось запустить поток платы");
}

struct Conn {
    port: Box<dyn SerialPort>,
    path: String,
    auto: bool, // найден сам (а не задан в настройках)
    gen: u64,
    stop: Arc<AtomicBool>, // остановить reader: пока он держит порт, второй раз порт не открыть
    reader: Option<thread::JoinHandle<()>>,
    opened: Instant,
    hello: Instant,
    silent_told: bool,
}

impl Drop for Conn {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Deck {
    hub: Hub,
    jobs: Sender<Job>,
    tx: Sender<DeckMsg>,
    opener: Opener,
    flasher: FlashFn,
    view: BoardView,
    flashing: Option<Sender<Result<(), String>>>, // плата прошивается: кому ответить, когда закончится
    dumping: Option<Dumping>,                      // журнал платы забирается
    sleeping: Option<(Instant, u64)>,              // плату усыпили: когда и на каком подключении. Нет её - значит, спит
    conn: Option<Conn>,
    gen: u64,
    session: Session,
    next_try: Instant,
    last_send: Instant,
    problem: Option<String>, // уже сказанная проблема - чтобы не повторять её в журнале каждую секунду
}

impl Deck {
    fn run(mut self, rx: Receiver<DeckMsg>) {
        loop {
            if self.conn.is_none() && self.flashing.is_none() && Instant::now() >= self.next_try {
                self.connect();
            }
            // удержание со своим временем кнопки начинается вовремя, а не на следующем круге
            let wait = Duration::from_millis(100);
            let wait = self.session.next_hold().map_or(wait, |t| t.saturating_duration_since(Instant::now()).min(wait));
            match rx.recv_timeout(wait) {
                Ok(m) => self.on_msg(m),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if self.session.next_hold().is_some_and(|t| t <= Instant::now()) {
                let outs = self.session.late_holds(Instant::now(), &self.hub.config());
                self.apply(outs);
            }
            self.tick();
        }
    }

    fn connect(&mut self) {
        self.next_try = Instant::now() + RETRY;
        let wanted = self.hub.config().device.port.trim().to_string();
        let auto = wanted.is_empty();
        let path = match if auto { find_deck() } else { Ok(wanted) } {
            Ok(p) => p,
            Err(e) => return self.problem(e),
        };
        let port = match (self.opener)(&path) {
            Ok(p) => p,
            Err(e) => return self.problem(e),
        };
        let reader = match port.try_clone() {
            Ok(r) => r,
            Err(e) => return self.problem(format!("Порт {path}: {e}")),
        };
        self.gen += 1;
        let stop = Arc::new(AtomicBool::new(false));
        let reader = spawn_reader(reader, self.gen, stop.clone(), self.tx.clone());
        let now = Instant::now();
        self.conn = Some(Conn { port, path: path.clone(), auto, gen: self.gen, stop, reader, opened: now, hello: now, silent_told: false });
        self.problem = None;
        self.hub.update_status(|s| {
            s.port = Some(path.clone());
            s.problem = None;
        });
        self.hub.log(Level::Info, format!("Порт {path} открыт, жду ответа платы"));
        diag::info("deck", format!("port {path} opened ({}), sending hello", if auto { "found by USB id" } else { "from settings" }));
        self.send(protocol::hello());
    }

    fn problem(&mut self, text: String) {
        // спящей платы нет в USB: это не поломка, а сон - и сказать, чем её будить
        let text = if self.sleeping.is_some() { ASLEEP.to_string() } else { text };
        if self.problem.as_deref() != Some(text.as_str()) {
            diag::warn("deck", format!("cannot connect to the board: {text}"));
            self.hub.log(Level::Warn, text.clone());
            self.problem = Some(text.clone());
        }
        self.hub.update_status(|s| {
            s.connected = false;
            s.device = None;
            s.port = None;
            s.problem = Some(text);
        });
    }

    fn on_msg(&mut self, m: DeckMsg) {
        let cfg = self.hub.config();
        let outs = match m {
            DeckMsg::Line(g, msg) if self.alive(g) => return self.on_line(msg),
            DeckMsg::Lost(g, why) if self.alive(g) => return self.lost(why),
            DeckMsg::Line(..) | DeckMsg::Lost(..) => return, // от старого подключения
            DeckMsg::ConfigChanged => return self.config_changed(),
            DeckMsg::Page(to) => {
                if self.session.device.is_some() {
                    match self.session.page_target(&to, &cfg) {
                        Ok(p) => self.send(protocol::page(p)), // плата ответит событием page
                        Err(e) => self.hub.log(Level::Warn, e),
                    }
                }
                return;
            }
            DeckMsg::Led { led, look, mode } => match self.session.led_action(led, look, mode, &cfg) {
                Ok(outs) => outs,
                Err(e) => return self.hub.log(Level::Error, e),
            },
            DeckMsg::HoldLed { key, led, look } => match self.session.hold_led(key, led, look, &cfg) {
                Ok(outs) => outs,
                Err(e) => return self.hub.log(Level::Error, e),
            },
            DeckMsg::HoldEnd(key) => self.session.hold_end(key, &cfg),
            DeckMsg::ClearIndicators => self.session.clear_indicators(&cfg),
            DeckMsg::Fill(fill) => self.session.set_fill(fill, &cfg),
            DeckMsg::PressFx => return self.send(protocol::fx(2)), // от средней кнопки: волна пойдёт из центра
            // клавиатуру как раз отключили - компьютер сам отпустил всё, что было зажато
            DeckMsg::Keyboard { mods, keys } => return if self.session.bt { self.send(protocol::kb(mods, &keys)) },
            DeckMsg::Flash(reply) => return self.start_flash(reply),
            DeckMsg::Flashed(result) => return self.flashed(result),
            DeckMsg::BoardLog(reply) => return self.start_dump(reply),
            DeckMsg::Sleep(reply) => return self.start_sleep(reply),
            DeckMsg::PluginLeds(leds) => self.session.set_plugin_leds(leds, &cfg),
            DeckMsg::Music(frame) => return self.music(frame),
        };
        self.sync_status(); // окно узнаёт раньше, чем уйдут команды плате
        self.apply(outs);
    }

    // Кадр светомузыки: 40 раз в секунду, поэтому состояние окну - только когда музыка на ленте началась или кончилась,
    // а сами кадры - отдельным лёгким событием (3D-вид показывает ленту вместе с ними)
    fn music(&mut self, frame: Option<[u32; crate::config::NUM_LEDS]>) {
        let cfg = self.hub.config();
        let was = self.session.music_on();
        let outs = self.session.set_music(frame, &cfg);
        let on = self.session.music_on();
        if on != was {
            diag::info("music", if on { "the strip follows the sound" } else { "the strip is back to its usual look" });
            self.sync_status();
        }
        if let Some(c) = self.session.music_strip(&cfg) {
            self.hub.send(UiEvent::Music(c));
        }
        self.apply(outs);
    }

    // Состояние для окна - из того, что знает Session; плагинам - страница платы (их действия видны на ней)
    fn sync_status(&mut self) {
        (self.view)(self.session.device.as_ref().map(|_| self.session.page));
        let cfg = self.hub.config();
        let s = &self.session;
        let info = s.device.as_ref().map(|d| DeviceInfo { name: d.name.clone(), id: d.id.clone(), proto: d.proto, max: d.max, fw: d.fw.clone() });
        let (page, fill, bt, music) = (s.page, s.fill, s.bt, s.music_on());
        let (leds, dots) = (s.strip_looks(&cfg), s.page_dots_now(&cfg));
        self.hub.update_status(|st| {
            if info.is_some() {
                st.problem = None;
            }
            st.connected = info.is_some();
            st.device = info;
            st.page = page;
            st.fill = fill;
            st.bt = bt;
            st.leds = leds;
            st.dots = dots;
            st.music = music;
        });
    }

    fn alive(&self, g: u64) -> bool {
        self.conn.as_ref().is_some_and(|c| c.gen == g)
    }

    fn on_line(&mut self, msg: FromDeck) {
        if let FromDeck::Log(chunk) = &msg {
            return self.log_chunk(chunk);
        }
        if matches!(msg, FromDeck::Sleep) {
            diag::info("deck", "board says it is going to sleep");
            if self.sleeping.is_none() {
                // не просили: плата sleepSec не слышала программу (та подвисла или порт молчал) и засыпает сама.
                // Пропавший следом порт - тоже сон, а не обрыв
                diag::warn("deck", "the board is going to sleep on its own: it did not hear the app for too long (sleepSec)");
                self.sleeping = Some((Instant::now(), self.conn.as_ref().map(|c| c.gen).unwrap_or_default()));
                self.hub.update_status(|s| s.asleep = true);
            }
        }
        if let FromDeck::Key { k, e, p, .. } = &msg {
            diag::info("key", format!("key {k} {e:?} on page {}", p + 1));
            self.hub.key(*k, *e, *p); // окно подсветит кнопку
        }
        let cfg = self.hub.config();
        let (was, bt) = (self.session.device.is_some(), self.session.bt);
        let outs = self.session.on_message(msg, &cfg);
        if let (false, Some(d), Some(c)) = (was, &self.session.device, &self.conn) {
            self.hub.log(Level::Info, format!("Плата «{}» на связи ({})", d.name, c.path));
            let fw = d.fw.as_deref().unwrap_or("?");
            diag::info("deck", format!("board online: \"{}\" {}, firmware {fw}, protocol {}, port {}", d.name, d.id, d.proto, c.path));
            if self.sleeping.take().is_some() {
                diag::info("deck", "the board woke up");
                self.hub.update_status(|s| s.asleep = false);
            }
        }
        if self.session.bt != bt {
            diag::info("deck", format!("board as bluetooth keyboard: {}", if self.session.bt { "connected" } else { "disconnected" }));
        }
        self.sync_status(); // окно узнаёт раньше, чем уйдут команды плате
        self.apply(outs);
    }

    fn apply(&mut self, outs: Vec<Out>) {
        for o in outs {
            match o {
                Out::Send(v) => self.send(v),
                Out::Run(job) => {
                    diag::info("job", format!("{:?}: {:?} ({})", job.hold, job.actions, job.what));
                    if !job.actions.is_empty() {
                        let list: Vec<String> = job.actions.iter().map(|a| a.describe()).collect();
                        self.hub.log(Level::Info, format!("{} → {}", job.what, list.join(", ")));
                    }
                    let _ = self.jobs.send(job);
                }
                Out::Log(level, text) => self.hub.log(level, text),
            }
        }
    }

    fn send(&mut self, v: Value) {
        let Some(c) = self.conn.as_mut() else { return };
        let line = protocol::line(&v);
        crate::diag::wire(true, &line);
        match c.port.write_all(line.as_bytes()).and_then(|_| c.port.flush()) {
            Ok(()) => self.last_send = Instant::now(), // любая команда держит связь не хуже пинга
            Err(e) => self.lost(format!("не удалось отправить: {e}")),
        }
    }

    fn lost(&mut self, why: String) {
        self.end_dump(Err("связь с платой потеряна".into()));
        let Some(c) = self.conn.take() else { return };
        let outs = self.session.reset();
        self.next_try = Instant::now() + RETRY;
        if self.sleeping.is_some() {
            // её и просили уснуть: порт пропал, потому что плата ушла из USB
            diag::info("deck", format!("board left USB to sleep ({}): {why}", c.path));
            self.hub.log(Level::Info, ASLEEP);
            self.problem = Some(ASLEEP.into()); // поиск платы не повторит это в журнале
            self.hub.update_status(|s| s.problem = Some(ASLEEP.into()));
        } else {
            diag::warn("deck", format!("board lost ({}): {why}", c.path));
            self.hub.log(Level::Warn, format!("Связь с платой потеряна ({}): {why}", c.path));
        }
        self.hub.update_status(|s| s.port = None);
        self.sync_status();
        self.apply(outs); // концы удержаний: зажатые клавиши отпустить
    }

    // ---------------------------------------------- журнал платы
    fn start_dump(&mut self, reply: Sender<Result<BoardLog, String>>) {
        let proto = self.session.device.as_ref().map(|d| d.proto);
        let refuse = match proto {
            _ if self.dumping.is_some() => Some("журнал уже забирается".to_string()),
            _ if self.flashing.is_some() => Some("плата прошивается".to_string()),
            None => Some("плата не на связи".to_string()),
            Some(p) if p < LOG_PROTO => {
                Some("прошивка платы старая и журнала не ведёт: прошей её (вкладка «Настройки» → «Прошивка платы»)".to_string())
            }
            Some(_) => None,
        };
        if let Some(e) = refuse {
            let _ = reply.send(Err(e));
            return;
        }
        diag::info("deck", "reading the board log");
        self.dumping = Some(Dumping { dump: Dump::default(), reply, asked: Instant::now() });
        self.send(protocol::log(0)); // плата отдаст с самой старой записи
    }

    fn log_chunk(&mut self, chunk: &protocol::LogChunk) {
        let Some(d) = self.dumping.as_mut() else { return }; // не просили (или уже не ждём)
        match d.dump.add(chunk) {
            Some(next) => {
                d.asked = Instant::now();
                self.send(protocol::log(next));
            }
            None => {
                let d = self.dumping.take().expect("только что был");
                let _ = d.reply.send(Ok(d.dump.finish()));
            }
        }
    }

    fn end_dump(&mut self, result: Result<BoardLog, String>) {
        if let Some(d) = self.dumping.take() {
            if let Err(e) = &result {
                diag::warn("deck", format!("board log not read: {e}"));
            }
            let _ = d.reply.send(result);
        }
    }

    // ---------------------------------------------- сон
    fn start_sleep(&mut self, reply: Sender<Result<(), String>>) {
        let proto = self.session.device.as_ref().map(|d| d.proto);
        let gen = self.conn.as_ref().map(|c| c.gen);
        let refuse = match (proto, gen) {
            _ if self.flashing.is_some() => Some("плата прошивается".to_string()),
            (None, _) | (_, None) => Some("плата не на связи".to_string()),
            (Some(p), _) if p < SLEEP_PROTO => {
                Some("прошивка платы старая и не умеет засыпать по команде: прошей её (вкладка «Настройки» → «Прошивка платы»)".to_string())
            }
            (Some(_), Some(_)) => None,
        };
        if let Some(e) = refuse {
            diag::warn("deck", format!("sleep refused: {e}"));
            let _ = reply.send(Err(e));
            return;
        }
        self.end_dump(Err("плату усыпили".into()));
        diag::info("deck", "sending the board to sleep");
        self.hub.log(Level::Info, "Усыпляю плату: она погасит ленту, отключит Bluetooth и уйдёт из USB");
        self.sleeping = Some((Instant::now(), gen.unwrap_or_default()));
        self.hub.update_status(|s| s.asleep = true);
        self.send(protocol::sleep());
        let _ = reply.send(Ok(()));
    }

    // ---------------------------------------------- прошивка
    fn start_flash(&mut self, reply: Sender<Result<(), String>>) {
        self.end_dump(Err("плата прошивается".into()));
        if self.flashing.is_some() {
            let _ = reply.send(Err("Плата уже прошивается".into()));
            return;
        }
        let path = match self.flash_port() {
            Ok(p) => p,
            Err(e) => {
                self.hub.log(Level::Error, format!("Не удалось прошить плату: {e}"));
                let _ = reply.send(Err(e));
                return;
            }
        };
        self.release_port();
        let outs = self.session.reset();
        self.flashing = Some(reply);
        self.problem = None;
        self.hub.log(Level::Info, format!("Прошиваю плату ({path}) прошивкой из программы"));
        self.hub.update_status(|s| {
            s.port = None;
            s.problem = None;
            s.flash = Some(FlashState::step("Готовлюсь…"));
        });
        self.sync_status();
        self.apply(outs); // концы удержаний: зажатые клавиши отпустить
        let (hub, tx, flasher) = (self.hub.clone(), self.tx.clone(), self.flasher.clone());
        let started = thread::Builder::new().name("flash".into()).spawn(move || {
            let result = flasher(&path, &mut |st| hub.update_status(|s| s.flash = Some(st)));
            let _ = tx.send(DeckMsg::Flashed(result));
        });
        if let Err(e) = started {
            self.flashed(Err(format!("не удалось запустить поток прошивки: {e}")));
        }
    }

    fn flashed(&mut self, result: Result<(), String>) {
        let Some(reply) = self.flashing.take() else { return };
        match &result {
            Ok(()) => {
                diag::info("deck", "firmware flashed, the board restarts");
                self.hub.log(Level::Info, "Плата прошита и перезагружается")
            }
            Err(e) => {
                diag::error("deck", format!("flashing failed: {e}"));
                self.hub.log(Level::Error, format!("Не удалось прошить плату: {e}"))
            }
        }
        self.hub.update_status(|s| s.flash = None);
        self.next_try = Instant::now() + AFTER_FLASH;
        let _ = reply.send(result);
    }

    // Плата на связи - её порт; нет - тот, что в настройках, или найденный по VID:PID (плата без прошивки
    // или с испорченной не отвечает, но порт у неё есть: прошить её так и можно)
    fn flash_port(&self) -> Result<String, String> {
        if let Some(c) = &self.conn {
            return Ok(c.path.clone());
        }
        let wanted = self.hub.config().device.port.trim().to_string();
        if wanted.is_empty() {
            find_deck()
        } else {
            Ok(wanted)
        }
    }

    // Закрыть порт совсем: пока reader держит свою копию порта, прошивка его не откроет
    fn release_port(&mut self) {
        let Some(mut c) = self.conn.take() else { return };
        let reader = c.reader.take();
        drop(c); // Drop останавливает reader
        if let Some(r) = reader {
            let _ = r.join(); // не дольше READ_TIMEOUT
        }
    }

    fn config_changed(&mut self) {
        let cfg = self.hub.config();
        let wanted = cfg.device.port.trim();
        if let Some(c) = &self.conn {
            // в настройках выбрали другой порт - переподключиться к нему
            if wanted.is_empty() != c.auto || (!wanted.is_empty() && wanted != c.path) {
                self.conn = None;
                let outs = self.session.reset();
                self.next_try = Instant::now() + READ_TIMEOUT * 2; // reader успеет отпустить порт
                self.hub.update_status(|s| s.port = None);
                self.sync_status();
                return self.apply(outs);
            }
        } else {
            self.next_try = Instant::now(); // вдруг теперь найдётся
        }
        let outs = self.session.on_config_changed(&cfg);
        self.sync_status(); // поменялись цвета страниц - превью в окне тоже
        self.apply(outs);
    }

    fn tick(&mut self) {
        let now = Instant::now();
        // плата на том же подключении, а времени прошло достаточно - она не уснула (команда потерялась или прошивка не та)
        if let Some((at, gen)) = self.sleeping {
            if now - at >= SLEEP_WAIT && self.conn.as_ref().is_some_and(|c| c.gen == gen) {
                self.sleeping = None;
                diag::warn("deck", "the board did not go to sleep");
                self.hub.log(Level::Warn, "Плата не уснула: она по-прежнему на связи");
                self.hub.update_status(|s| s.asleep = false);
            }
        }
        if self.dumping.as_ref().is_some_and(|d| now - d.asked >= LOG_WAIT) {
            self.end_dump(Err("плата не прислала журнал".into()));
        }
        let Some(c) = self.conn.as_mut() else { return };
        let mut hello = false;
        if self.session.device.is_none() {
            if now - c.hello >= HELLO_AGAIN {
                c.hello = now;
                hello = true;
            }
            if now - c.opened >= SILENT && !c.silent_told {
                c.silent_told = true;
                let text = format!("Порт {} открыт, но плата не отвечает. Это точно StreamDeck с прошивкой?", c.path);
                self.hub.log(Level::Warn, text.clone());
                self.hub.update_status(|s| s.problem = Some(text));
            }
        }
        if hello {
            self.send(protocol::hello());
        } else if now - self.last_send >= PING {
            self.send(protocol::ping());
        }
    }
}


// ================================================ // ПОРТ
#[derive(TS, Serialize, Clone, Debug)]
#[ts(export)]
pub struct PortInfo {
    pub name: String,
    pub deck: bool,    // похож на плату (VID:PID USB Serial/JTAG ESP32-C3)
    pub label: String, // что это за устройство
}

pub fn list_ports() -> Vec<PortInfo> {
    let ports = serialport::available_ports().unwrap_or_default();
    ports
        .into_iter()
        .filter(|p| !p.port_name.starts_with("/dev/tty.")) // на macOS у порта два имени, нужен /dev/cu.*
        .map(|p| {
            let (deck, label) = match &p.port_type {
                SerialPortType::UsbPort(u) => (
                    u.vid == USB_VID && u.pid == USB_PID,
                    u.product.clone().unwrap_or_else(|| format!("USB {:04X}:{:04X}", u.vid, u.pid)),
                ),
                SerialPortType::BluetoothPort => (false, "Bluetooth".into()),
                SerialPortType::PciPort => (false, "PCI".into()),
                SerialPortType::Unknown => (false, String::new()),
            };
            PortInfo { name: p.port_name, deck, label }
        })
        .collect()
}

// Спящая плата уходит из USB (sleepSec без программы или по команде) - для компьютера она выглядит выдернутой
fn find_deck() -> Result<String, String> {
    list_ports()
        .into_iter()
        .find(|p| p.deck)
        .map(|p| p.name)
        .ok_or_else(|| "Плата не найдена: подключи её по USB. Если подключена, она спит - нажми любую её кнопку".into())
}

// На Windows порт свой (port_win.rs): у обычного порта serialport пинг ждёт, пока закончится чтение
#[cfg(windows)]
use crate::port_win::open as open_port;
#[cfg(not(windows))]
fn open_port(path: &str, timeout: Duration) -> serialport::Result<Box<dyn SerialPort>> {
    serialport::new(path, 115_200).timeout(timeout).open()
}

fn open(path: &str) -> Result<Box<dyn SerialPort>, String> {
    let mut port = open_port(path, READ_TIMEOUT)
        .map_err(|e| format!("Порт {path} не открывается: {e}. Если он открыт в мониторе порта - закрой монитор"))?;
    // RTS=1 при DTR=0 держит плату в сбросе: сначала RTS, потом DTR (PROTOCOL.md).
    // Ошибки не страшны: у ненастоящих портов (тесты) этих линий нет
    let _ = port.write_request_to_send(false);
    let _ = port.write_data_terminal_ready(false);
    Ok(port)
}

fn spawn_reader(mut port: Box<dyn SerialPort>, gen: u64, stop: Arc<AtomicBool>, tx: Sender<DeckMsg>) -> Option<thread::JoinHandle<()>> {
    thread::Builder::new().name("deck-read".into()).spawn(move || {
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 512];
        let mut empty = 0;
        while !stop.load(Ordering::Relaxed) {
            match port.read(&mut chunk) {
                Ok(0) => {
                    empty += 1;
                    if empty > 50 {
                        let _ = tx.send(DeckMsg::Lost(gen, "порт закрылся".into()));
                        return;
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                Ok(n) => {
                    empty = 0;
                    buf.extend_from_slice(&chunk[..n]);
                    while let Some(i) = buf.iter().position(|&b| b == b'\n') {
                        let line: Vec<u8> = buf.drain(..=i).collect();
                        let line = String::from_utf8_lossy(&line);
                        crate::diag::wire(false, &line); // и не JSON: текст загрузчика чипа - значит, плата перезагрузилась
                        if let Some(msg) = protocol::parse(&line) {
                            if tx.send(DeckMsg::Line(gen, msg)).is_err() {
                                return;
                            }
                        }
                    }
                    if buf.len() > 8192 {
                        buf.clear(); // мусор без переводов строки
                    }
                }
                Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => {}
                Err(e) => {
                    let _ = tx.send(DeckMsg::Lost(gen, e.to_string()));
                    return;
                }
            }
        }
    })
    .ok()
}

// Проверка всей цепочки на ненастоящей плате: псевдотерминал вместо USB-порта
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::config::{Action, Binding, Config, KeyMode};
    use serialport::TTYPort;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Mutex;

    fn read_line(port: &mut TTYPort) -> Value {
        let mut line = Vec::new();
        let mut b = [0u8; 1];
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            match port.read(&mut b) {
                Ok(1) if b[0] == b'\n' => return serde_json::from_slice(&line).expect("плате пришёл не JSON"),
                Ok(1) => line.push(b[0]),
                _ => {}
            }
        }
        panic!("плата ничего не получила");
    }

    fn read_until(port: &mut TTYPort, t: &str) -> Value {
        loop {
            let v = read_line(port);
            if v["t"] == t {
                return v;
            }
        }
    }

    #[test]
    fn talks_to_fake_deck() {
        let (mut fake, mut slave) = TTYPort::pair().expect("псевдотерминал");
        fake.set_timeout(Duration::from_millis(100)).unwrap();
        slave.set_timeout(READ_TIMEOUT).unwrap();
        // псевдотерминал по имени serialport на macOS не открывает (нет ioctl скорости) - отдаём готовый
        let mut slave = Some(slave);
        let opener: Opener = Box::new(move |_| slave.take().map(|s| Box::new(s) as Box<dyn SerialPort>).ok_or_else(|| "порт уже отдан".into()));

        let mut cfg = Config::default();
        cfg.device.port = "fake".into();
        cfg.pages[0].keys[0] = Binding { press: vec![Action::Hotkey { keys: "cmd+c".into(), mode: KeyMode::Tap, repeat: false }], ..Default::default() };
        let hub = Hub::new(cfg, Arc::new(|_| {}));
        let (jobs_tx, jobs_rx) = mpsc::channel();
        let (tx, rx) = channel();
        spawn_with(hub.clone(), jobs_tx, tx.clone(), rx, opener, Arc::new(|_, _| Err("не нужна".into())), Box::new(|_| {}));

        assert_eq!(read_line(&mut fake)["t"], "hello");
        // плата с другими настройками (яркость 10) -> программа шлёт свои
        let state = r#"{"t":"state","name":"StreamDeck","id":"X","proto":2,"keys":6,"leds":5,"max":8,"p":0,"set":{"bright":10}}"#;
        fake.write_all(format!("ESP-ROM:esp32c3 boot text\n{state}\n").as_bytes()).unwrap();
        let set = read_until(&mut fake, "set");
        assert_eq!(set["v"]["bright"], 80);
        assert_eq!(set["v"]["pages"], 2);
        assert_eq!(read_until(&mut fake, "auto")["t"], "auto");
        assert!(hub.status().connected);

        fake.write_all(b"{\"t\":\"key\",\"k\":1,\"e\":\"down\",\"p\":0}\n").unwrap();
        let job = jobs_rx.recv_timeout(Duration::from_secs(3)).expect("действие не запустилось");
        assert_eq!(job.what, "Кнопка 1 · Медиа: нажатие");

        assert_eq!(read_until(&mut fake, "ping")["t"], "ping"); // связь держится сама

        tx.send(DeckMsg::Page("next".into())).unwrap();
        assert_eq!(read_until(&mut fake, "page")["p"], 1);

        // индикатор: светодиод 2 дышит фиолетовым, остальные - точки страниц; нажали ещё раз - погас
        let purple = Look { c1: 0x8000FF, c2: 0, pat: 2, ms: 1500 };
        tx.send(DeckMsg::Led { led: 2, look: purple, mode: LedMode::Toggle }).unwrap();
        let leds: Vec<Value> = (0..5).map(|_| read_until(&mut fake, "led")).collect();
        assert_eq!(leds[1], serde_json::json!({"t":"led","i":1,"c":[0x8000FF,0],"pat":2,"ms":1500}));
        assert_eq!(leds[0]["c"][0], 0x0060FF); // точка первой страницы горит ярко
        assert_eq!(hub.status().leds[1].c1, 0x8000FF);
        // окну - с узором, в том виде, что читает 3D-вид
        let st = serde_json::to_value(hub.status()).unwrap();
        assert_eq!(st["leds"][1], serde_json::json!({"c1":0x8000FF,"c2":0,"pat":2,"ms":1500}));
        assert_eq!(st["dots"][0], 0x0060FF);
        tx.send(DeckMsg::Led { led: 2, look: purple, mode: LedMode::Toggle }).unwrap();
        assert_eq!(read_until(&mut fake, "auto")["t"], "auto");

        // «Залить белым» - одной командой на всю ленту, в окне видно
        tx.send(DeckMsg::Fill(Fill::White)).unwrap();
        assert_eq!(read_until(&mut fake, "led")["c"][0], 0xFF_FFFF);
        assert_eq!(hub.status().fill, Fill::White);

        // плата-клавиатура: пока компьютер не подключён к ней по Bluetooth, нажимать через неё нечего
        tx.send(DeckMsg::Keyboard { mods: 0x09, keys: vec![] }).unwrap();
        tx.send(DeckMsg::Page("first".into())).unwrap();
        loop {
            let v = read_line(&mut fake);
            assert_ne!(v["t"], "kb", "плата без Bluetooth получила нажатие");
            if v["t"] == "page" {
                break;
            }
        }
        fake.write_all(b"{\"t\":\"bt\",\"on\":true}\n").unwrap();
        let until = Instant::now() + Duration::from_secs(3);
        while !hub.status().bt && Instant::now() < until {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(hub.status().bt, "окно и поток действий знают, что плата - клавиатура");
        tx.send(DeckMsg::Keyboard { mods: 0x09, keys: vec![] }).unwrap();
        assert_eq!(read_until(&mut fake, "kb"), serde_json::json!({"t":"kb","m":9,"k":[]}));
    }

    // светомузыка: кадры - плате одной командой leds, окну - событием music; состояние меняется только на начале и конце
    #[test]
    fn music_frames_to_board_and_window() {
        let (mut fake, mut slave) = TTYPort::pair().expect("псевдотерминал");
        fake.set_timeout(Duration::from_millis(100)).unwrap();
        slave.set_timeout(READ_TIMEOUT).unwrap();
        let mut slave = Some(slave);
        let opener: Opener = Box::new(move |_| slave.take().map(|s| Box::new(s) as Box<dyn SerialPort>).ok_or_else(|| "порт уже отдан".into()));
        let mut cfg = Config::default();
        cfg.device.port = "fake".into();
        let events = Arc::new(std::sync::Mutex::new(vec![]));
        let seen = events.clone();
        let hub = Hub::new(cfg, Arc::new(move |e| match e {
            crate::state::UiEvent::Music(c) => seen.lock().unwrap().push(format!("music {c:x?}")),
            crate::state::UiEvent::Status(s) => seen.lock().unwrap().push(format!("status music={}", s.music)),
            _ => {}
        }));
        let (jobs_tx, _jobs) = mpsc::channel();
        let (tx, rx) = channel();
        spawn_with(hub.clone(), jobs_tx, tx.clone(), rx, opener, Arc::new(|_, _| Err("не нужна".into())), Box::new(|_| {}));
        assert_eq!(read_line(&mut fake)["t"], "hello");
        let state = r#"{"t":"state","name":"StreamDeck","id":"X","proto":8,"keys":6,"leds":5,"max":8,"p":0,"set":{}}"#;
        fake.write_all(format!("{state}\n").as_bytes()).unwrap();
        assert_eq!(read_until(&mut fake, "auto")["t"], "auto");
        events.lock().unwrap().clear();

        tx.send(DeckMsg::Music(Some([1, 2, 3, 4, 5]))).unwrap();
        tx.send(DeckMsg::Music(Some([6, 7, 8, 9, 10]))).unwrap();
        assert_eq!(read_until(&mut fake, "leds"), serde_json::json!({"t":"leds","c":[1,2,3,4,5]}));
        assert_eq!(read_until(&mut fake, "leds")["c"], serde_json::json!([6, 7, 8, 9, 10]));
        tx.send(DeckMsg::Music(None)).unwrap();
        assert_eq!(read_until(&mut fake, "auto")["t"], "auto");
        wait("музыка кончилась", || !hub.status().music);
        let got = events.lock().unwrap().clone();
        assert_eq!(got, ["status music=true", "music [1, 2, 3, 4, 5]", "music [6, 7, 8, 9, a]", "status music=false"]);
    }

    // журнал платы: программа просит кусками, пока не заберёт до end; плата молчит - отказ, а не вечное ожидание
    #[test]
    fn dumps_board_log() {
        let (mut fake, mut slave) = TTYPort::pair().expect("псевдотерминал");
        fake.set_timeout(Duration::from_millis(100)).unwrap();
        slave.set_timeout(READ_TIMEOUT).unwrap();
        let mut slave = Some(slave);
        let opener: Opener = Box::new(move |_| slave.take().map(|s| Box::new(s) as Box<dyn SerialPort>).ok_or_else(|| "порт уже отдан".into()));
        let mut cfg = Config::default();
        cfg.device.port = "fake".into();
        let hub = Hub::new(cfg, Arc::new(|_| {}));
        let (jobs_tx, _jobs) = mpsc::channel();
        let (tx, rx) = channel();
        spawn_with(hub.clone(), jobs_tx, tx.clone(), rx, opener, Arc::new(|_, _| Err("не нужна".into())), Box::new(|_| {}));

        assert_eq!(read_line(&mut fake)["t"], "hello");
        let state = r#"{"t":"state","name":"StreamDeck","id":"X","proto":5,"keys":6,"leds":5,"max":8,"p":0,"set":{}}"#;
        fake.write_all(format!("{state}\n").as_bytes()).unwrap();
        wait("плата на связи", || hub.status().connected);

        let (rtx, answer) = mpsc::channel();
        tx.send(DeckMsg::BoardLog(rtx)).unwrap();
        assert_eq!(read_until(&mut fake, "log")["from"], 0);
        fake.write_all(b"{\"t\":\"log\",\"from\":0,\"end\":3,\"first\":0,\"now\":5000,\"boot\":2,\"e\":[[10,1,1,2],[20,2,3,1]]}\n").unwrap();
        assert_eq!(read_until(&mut fake, "log")["from"], 2);
        fake.write_all(b"{\"t\":\"log\",\"from\":2,\"end\":3,\"first\":0,\"now\":5001,\"boot\":2,\"e\":[[30,2,3,3]]}\n").unwrap();
        let log = answer.recv_timeout(Duration::from_secs(3)).expect("ответа нет").expect("журнал");
        assert_eq!(log.entries.iter().map(|e| e.ms).collect::<Vec<_>>(), vec![10, 20, 30]);
        assert_eq!((log.now, log.boot), (5001, 2));

        let (rtx, answer) = mpsc::channel();
        tx.send(DeckMsg::BoardLog(rtx)).unwrap();
        assert_eq!(read_until(&mut fake, "log")["from"], 0);
        // плата читает (иначе запись в псевдотерминал встанет на tcdrain), но журнал не шлёт
        let until = Instant::now() + Duration::from_secs(4);
        let silent = loop {
            if let Ok(r) = answer.try_recv() {
                break r;
            }
            assert!(Instant::now() < until, "ответа нет");
            let _ = fake.read(&mut [0u8; 256]);
        };
        assert_eq!(silent, Err("плата не прислала журнал".into()));
    }

    // «Усыпить плату»: старой прошивке - понятный отказ; новой - команда sleep, а пропавший следом порт - не обрыв, а сон
    #[test]
    fn sends_board_to_sleep() {
        let (mut board, mut slave) = TTYPort::pair().expect("псевдотерминал");
        board.set_timeout(Duration::from_millis(100)).unwrap();
        slave.set_timeout(READ_TIMEOUT).unwrap();
        let mut slave = Some(slave);
        let opener: Opener = Box::new(move |_| slave.take().map(|s| Box::new(s) as Box<dyn SerialPort>).ok_or_else(|| "Порт fake не открывается".into()));
        let mut cfg = Config::default();
        cfg.device.port = "fake".into();
        let hub = Hub::new(cfg, Arc::new(|_| {}));
        let (jobs_tx, _jobs) = mpsc::channel();
        let (tx, rx) = channel();
        spawn_with(hub.clone(), jobs_tx, tx.clone(), rx, opener, Arc::new(|_, _| Err("не нужна".into())), Box::new(|_| {}));

        // «плата» всё время читает порт (иначе отправка встанет на tcdrain) и отдаёт тесту, что ей прислали.
        // Получив sleep, перестаёт: дальше она спит
        let (got_tx, got) = mpsc::channel::<Value>();
        let mut port = board.try_clone_native().unwrap();
        let reader = thread::spawn(move || {
            let (mut line, mut buf) = (Vec::new(), [0u8; 256]);
            loop {
                match port.read(&mut buf) {
                    Ok(0) => thread::sleep(Duration::from_millis(10)),
                    Ok(n) => {
                        for &c in &buf[..n] {
                            if c != b'\n' {
                                line.push(c);
                                continue;
                            }
                            let v: Value = serde_json::from_slice(&line).expect("плате пришёл не JSON");
                            line.clear();
                            let sleep = v["t"] == "sleep";
                            if got_tx.send(v).is_err() || sleep {
                                return;
                            }
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::TimedOut => {}
                    Err(_) => return,
                }
            }
        });
        let next = |t: &str| loop {
            let v = got.recv_timeout(Duration::from_secs(5)).expect("плата ничего не получила");
            if v["t"] == t {
                return v;
            }
        };
        let ask = || {
            let (reply, answer) = mpsc::channel();
            tx.send(DeckMsg::Sleep(reply)).unwrap();
            answer.recv_timeout(Duration::from_secs(3)).expect("ответа нет")
        };

        next("hello");
        let old = r#"{"t":"state","name":"StreamDeck","id":"X","proto":5,"keys":6,"leds":5,"max":8,"p":0,"set":{}}"#;
        board.write_all(format!("{old}\n").as_bytes()).unwrap();
        wait("плата на связи", || hub.status().connected);
        let refused = ask().expect_err("старая прошивка команды sleep не знает");
        assert!(refused.contains("прошивка платы старая"), "{refused}");
        assert!(!hub.status().asleep);

        let new = old.replace("\"proto\":5", "\"proto\":6");
        board.write_all(format!("{new}\n").as_bytes()).unwrap();
        wait("плата с протоколом 6", || hub.status().device.is_some_and(|d| d.proto == 6));
        assert_eq!(ask(), Ok(()));
        assert!(hub.status().asleep, "окно знает, что плату усыпили");
        next("sleep");
        reader.join().unwrap();
        // плата ответила sleep и ушла из USB: порта больше нет
        board.write_all(b"{\"t\":\"sleep\"}\n").unwrap();
        drop(board);
        wait("программа поняла, что плата спит", || hub.status().problem.as_deref() == Some(ASLEEP));
        let st = hub.status();
        assert!(!st.connected && st.asleep);
        let lines = hub.log_lines();
        assert!(lines.iter().any(|l| l.level == Level::Info && l.text == ASLEEP), "в журнале - чем её будить");
        assert!(!lines.iter().any(|l| l.text.starts_with("Связь с платой потеряна")), "сон - не обрыв связи");
    }

    // Плата уснула сама (sleepSec не слышала программу), не дожидаясь команды: пропавший следом порт - тоже сон, а не обрыв
    #[test]
    fn board_sleeps_on_its_own() {
        let (mut board, mut slave) = TTYPort::pair().expect("псевдотерминал");
        board.set_timeout(Duration::from_millis(100)).unwrap();
        slave.set_timeout(READ_TIMEOUT).unwrap();
        let mut slave = Some(slave);
        let opener: Opener = Box::new(move |_| slave.take().map(|s| Box::new(s) as Box<dyn SerialPort>).ok_or_else(|| "Порт fake не открывается".into()));
        let mut cfg = Config::default();
        cfg.device.port = "fake".into();
        let hub = Hub::new(cfg, Arc::new(|_| {}));
        let (jobs_tx, _jobs) = mpsc::channel();
        let (tx, rx) = channel();
        spawn_with(hub.clone(), jobs_tx, tx, rx, opener, Arc::new(|_, _| Err("не нужна".into())), Box::new(|_| {}));

        // «плата» читает порт, пока его не закроют: иначе отправка встанет на tcdrain
        let mut port = board.try_clone_native().unwrap();
        let (stop_tx, stop) = mpsc::channel::<()>();
        let reader = thread::spawn(move || {
            let mut buf = [0u8; 256];
            while stop.try_recv().is_err() {
                match port.read(&mut buf) {
                    Ok(0) => thread::sleep(Duration::from_millis(10)),
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::TimedOut => {}
                    Err(_) => return,
                }
            }
        });

        let state = r#"{"t":"state","name":"StreamDeck","id":"X","proto":7,"keys":6,"leds":5,"max":8,"p":0,"set":{}}"#;
        board.write_all(format!("{state}\n").as_bytes()).unwrap();
        wait("плата на связи", || hub.status().connected);
        assert!(!hub.status().asleep);
        board.write_all(b"{\"t\":\"sleep\"}\n").unwrap();
        wait("окно знает, что плата засыпает", || hub.status().asleep);
        stop_tx.send(()).unwrap();
        reader.join().unwrap();
        drop(board);
        wait("программа поняла, что плата спит", || hub.status().problem.as_deref() == Some(ASLEEP));
        assert!(!hub.status().connected);
        assert!(!hub.log_lines().iter().any(|l| l.text.starts_with("Связь с платой потеряна")), "сон - не обрыв связи");
    }

    fn wait(what: &str, ok: impl Fn() -> bool) {
        let until = Instant::now() + Duration::from_secs(3);
        while !ok() {
            assert!(Instant::now() < until, "не дождались: {what}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    // «Прошить плату»: порт отпускается, пока идёт прошивка - не переподключаться, окно видит ход, потом связь заново
    #[test]
    fn flashes_and_reconnects() {
        let (mut fake, slave) = TTYPort::pair().expect("псевдотерминал");
        fake.set_timeout(Duration::from_millis(100)).unwrap();
        let mut slave = Some(slave);
        let opens = Arc::new(AtomicUsize::new(0));
        let counted = opens.clone();
        let opener: Opener = Box::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            let mut s = slave.take().ok_or("плата перезагружается")?;
            s.set_timeout(READ_TIMEOUT).unwrap();
            Ok(Box::new(s) as Box<dyn SerialPort>)
        });
        let seen = Arc::new(Mutex::new(None));
        let (seen_in, opens_in) = (seen.clone(), opens.clone());
        let flasher: FlashFn = Arc::new(move |path, report| {
            report(FlashState { text: "Пишу прошивку: 50 %".into(), pct: Some(50) });
            thread::sleep(Duration::from_millis(300)); // в это время порт не открывать
            *seen_in.lock().unwrap() = Some((path.to_string(), opens_in.load(Ordering::SeqCst)));
            Ok(())
        });
        let shown = Arc::new(Mutex::new(vec![]));
        let shown_in = shown.clone();
        let ui: crate::state::Ui = Arc::new(move |e| {
            if let crate::state::UiEvent::Status(s) = e {
                shown_in.lock().unwrap().push(s.flash);
            }
        });
        let mut cfg = Config::default();
        cfg.device.port = "fake".into();
        let hub = Hub::new(cfg, ui);
        let (jobs_tx, _jobs_rx) = mpsc::channel();
        let (tx, rx) = channel();
        spawn_with(hub.clone(), jobs_tx, tx.clone(), rx, opener, flasher, Box::new(|_| {}));

        assert_eq!(read_line(&mut fake)["t"], "hello");
        let state = r#"{"t":"state","name":"StreamDeck","id":"X","proto":4,"fw":"0011223344556677","keys":6,"leds":5,"max":8,"p":0,"set":{}}"#;
        fake.write_all(format!("{state}\n").as_bytes()).unwrap();
        // дальше «плата» только читает: иначе отправка (flush ждёт, пока прочтут) остановит поток платы
        let mut drain = fake.try_clone_native().unwrap();
        thread::spawn(move || {
            let mut buf = [0u8; 512];
            loop {
                match drain.read(&mut buf) {
                    Ok(0) => thread::sleep(Duration::from_millis(10)),
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::TimedOut => {}
                    Err(_) => return,
                }
            }
        });
        wait("плата на связи", || hub.status().connected);
        assert_eq!(hub.status().device.and_then(|d| d.fw).as_deref(), Some("0011223344556677"));

        let (reply, done) = mpsc::channel();
        tx.send(DeckMsg::Flash(reply)).unwrap();
        assert_eq!(done.recv_timeout(Duration::from_secs(5)).expect("прошивка не ответила"), Ok(()));
        assert_eq!(*seen.lock().unwrap(), Some(("fake".to_string(), 1)), "прошивка - на порту платы, и пока она шла, порт не открывали");
        assert!(shown.lock().unwrap().iter().any(|f| f.as_ref().is_some_and(|f| f.pct == Some(50))), "окно видит ход прошивки");
        assert_eq!(hub.status().flash, None);
        assert!(!hub.status().connected);
        wait("после прошивки программа снова ищет плату", || opens.load(Ordering::SeqCst) >= 2);

        // вторая прошивка, пока идёт первая, не начинается
        let (reply, done) = mpsc::channel();
        tx.send(DeckMsg::Flash(reply)).unwrap();
        let (reply2, done2) = mpsc::channel();
        tx.send(DeckMsg::Flash(reply2)).unwrap();
        assert_eq!(done2.recv_timeout(Duration::from_secs(5)).unwrap(), Err("Плата уже прошивается".into()));
        assert_eq!(done.recv_timeout(Duration::from_secs(5)).unwrap(), Ok(()));
    }
}
