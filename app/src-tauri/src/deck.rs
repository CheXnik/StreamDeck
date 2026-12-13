// ================================================ // СВЯЗЬ С ПЛАТОЙ
// Свой поток: находит плату по USB (VID:PID), открывает порт, здоровается, раз в секунду пингует,
// при обрыве переоткрывает порт раз в секунду. Строки из порта читает ещё один поток (reader) -
// ожидание данных не мешает пингу и командам из окна. Что отвечать плате, решает Session.
use crate::actions::Job;
use crate::config::LedMode;
use crate::protocol::{self, FromDeck, USB_PID, USB_VID};
use crate::session::{Look, Out, Session};
use crate::state::{DeviceInfo, Hub, Level};
use serde::Serialize;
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

pub enum DeckMsg {
    Line(u64, FromDeck),  // строка от платы (номер подключения - чтобы не путать со старым портом)
    Lost(u64, String),    // порт отвалился
    ConfigChanged,        // настройки поменяли в окне
    Page(String),         // перейти на страницу: "next", "prev", "first" или номер с 1
    Led { led: u8, look: Look, mode: LedMode }, // действие «Светодиод»
    HoldLed { key: u8, led: u8, look: Look }, // «Светодиод» в удержании кнопки key: горит, пока её держат
    HoldEnd(u8),          // кнопку отпустили: её светодиоды удержания гаснут
    ClearIndicators,      // действие «Погасить все индикаторы»
    White(bool),          // «Залить ленту белым» из окна
    PressFx,              // показать эффект нажатия (кнопка «Показать» в окне)
}

pub fn channel() -> (Sender<DeckMsg>, Receiver<DeckMsg>) {
    mpsc::channel()
}

/// Как открыть порт по имени. В программе - настоящий порт, в тестах - готовый псевдотерминал
type Opener = Box<dyn FnMut(&str) -> Result<Box<dyn SerialPort>, String> + Send>;

pub fn spawn(hub: Hub, jobs: Sender<Job>, tx: Sender<DeckMsg>, rx: Receiver<DeckMsg>) {
    spawn_with(hub, jobs, tx, rx, Box::new(open));
}

fn spawn_with(hub: Hub, jobs: Sender<Job>, tx: Sender<DeckMsg>, rx: Receiver<DeckMsg>, opener: Opener) {
    let session = Session::new(&hub.config());
    let deck = Deck {
        hub,
        jobs,
        tx,
        opener,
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
            if self.conn.is_none() && Instant::now() >= self.next_try {
                self.connect();
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(m) => self.on_msg(m),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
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
        spawn_reader(reader, self.gen, stop.clone(), self.tx.clone());
        let now = Instant::now();
        self.conn = Some(Conn { port, path: path.clone(), auto, gen: self.gen, stop, opened: now, hello: now, silent_told: false });
        self.problem = None;
        self.hub.update_status(|s| {
            s.port = Some(path.clone());
            s.problem = None;
        });
        self.hub.log(Level::Info, format!("Порт {path} открыт, жду ответа платы"));
        self.send(protocol::hello());
    }

    fn problem(&mut self, text: String) {
        if self.problem.as_deref() != Some(text.as_str()) {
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
            DeckMsg::White(on) => self.session.set_white(on, &cfg),
            DeckMsg::PressFx => return self.send(protocol::fx(2)), // от средней кнопки: волна пойдёт из центра
        };
        self.sync_status(); // окно узнаёт раньше, чем уйдут команды плате
        self.apply(outs);
    }

    // Состояние для окна - из того, что знает Session
    fn sync_status(&self) {
        let cfg = self.hub.config();
        let s = &self.session;
        let info = s.device.as_ref().map(|d| DeviceInfo { name: d.name.clone(), id: d.id.clone(), proto: d.proto, max: d.max });
        let (page, white, strip) = (s.page, s.white, s.strip_colors(&cfg));
        self.hub.update_status(|st| {
            if info.is_some() {
                st.problem = None;
            }
            st.connected = info.is_some();
            st.device = info;
            st.page = page;
            st.white = white;
            st.strip = strip;
        });
    }

    fn alive(&self, g: u64) -> bool {
        self.conn.as_ref().is_some_and(|c| c.gen == g)
    }

    fn on_line(&mut self, msg: FromDeck) {
        if let FromDeck::Key { k, e, p, .. } = &msg {
            self.hub.key(*k, *e, *p); // окно подсветит кнопку
        }
        let cfg = self.hub.config();
        let was = self.session.device.is_some();
        let outs = self.session.on_message(msg, &cfg);
        if let (false, Some(d), Some(c)) = (was, &self.session.device, &self.conn) {
            self.hub.log(Level::Info, format!("Плата «{}» на связи ({})", d.name, c.path));
        }
        self.sync_status(); // окно узнаёт раньше, чем уйдут команды плате
        self.apply(outs);
    }

    fn apply(&mut self, outs: Vec<Out>) {
        for o in outs {
            match o {
                Out::Send(v) => self.send(v),
                Out::Run(job) => {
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
        match c.port.write_all(line.as_bytes()).and_then(|_| c.port.flush()) {
            Ok(()) => self.last_send = Instant::now(), // любая команда держит связь не хуже пинга
            Err(e) => self.lost(format!("не удалось отправить: {e}")),
        }
    }

    fn lost(&mut self, why: String) {
        let Some(c) = self.conn.take() else { return };
        let outs = self.session.reset();
        self.next_try = Instant::now() + RETRY;
        self.hub.log(Level::Warn, format!("Связь с платой потеряна ({}): {why}", c.path));
        self.hub.update_status(|s| s.port = None);
        self.sync_status();
        self.apply(outs); // концы удержаний: зажатые клавиши отпустить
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
#[derive(Serialize, Clone, Debug)]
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

fn find_deck() -> Result<String, String> {
    list_ports().into_iter().find(|p| p.deck).map(|p| p.name).ok_or_else(|| "Плата не найдена: подключи её по USB".into())
}

fn open(path: &str) -> Result<Box<dyn SerialPort>, String> {
    let mut port = serialport::new(path, 115_200)
        .timeout(READ_TIMEOUT)
        .open()
        .map_err(|e| format!("Порт {path} не открывается: {e}. Если он открыт в мониторе порта - закрой монитор"))?;
    // RTS=1 при DTR=0 держит плату в сбросе: сначала RTS, потом DTR (PROTOCOL.md).
    // Ошибки не страшны: у ненастоящих портов (тесты) этих линий нет
    let _ = port.write_request_to_send(false);
    let _ = port.write_data_terminal_ready(false);
    Ok(port)
}

fn spawn_reader(mut port: Box<dyn SerialPort>, gen: u64, stop: Arc<AtomicBool>, tx: Sender<DeckMsg>) {
    let _ = thread::Builder::new().name("deck-read".into()).spawn(move || {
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
                        if let Some(msg) = protocol::parse(&String::from_utf8_lossy(&line)) {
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
    });
}

// Проверка всей цепочки на ненастоящей плате: псевдотерминал вместо USB-порта
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::config::{Action, Binding, Config, KeyMode};
    use serialport::TTYPort;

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
        spawn_with(hub.clone(), jobs_tx, tx.clone(), rx, opener);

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
        assert_eq!(hub.status().strip[1], 0x8000FF);
        tx.send(DeckMsg::Led { led: 2, look: purple, mode: LedMode::Toggle }).unwrap();
        assert_eq!(read_until(&mut fake, "auto")["t"], "auto");

        // «Залить белым» - одной командой на всю ленту, в окне видно
        tx.send(DeckMsg::White(true)).unwrap();
        assert_eq!(read_until(&mut fake, "led")["c"][0], 0xFF_FFFF);
        assert!(hub.status().white);
    }
}
