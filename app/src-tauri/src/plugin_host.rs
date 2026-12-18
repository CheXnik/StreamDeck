// ================================================ // ПРОЦЕССЫ ПЛАГИНОВ: СТОРОНА ПРОГРАММЫ
// Код плагина (plugin.js) работает в своём процессе: программа запускает сама себя как StreamDeck --plugin-host <папка>
// (host/ - что там внутри). Говорят они как программа с платой: одна строка JSON на сообщение, через stdin и stdout
// процесса (протокол - ниже и в ../../sdk/PLUGINS.md, «Inside the app»; он внутренний, обе стороны в одном файле
// программы). Здесь - всё, что делает программа:
//   - запускает процесс плагина, когда он впервые понадобился (видимый экземпляр, run, список), и останавливает
//     через IDLE без дела, при выключении, обновлении и смене настроек плагина;
//   - run, end (конец удержания), list - с пределами из «Limits»; sd.do внутри run выполняет поток действий,
//     который ждёт этот run (иначе он ждал бы сам себя), sd.do вне run - отдельным заданием потока действий;
//   - пингует; не отвечает или упал - перезапуск, после CRASHES падений за CRASH_WINDOW - пауза с ошибкой на карточке
//     и кнопкой «Перезапустить»;
//   - видимость: экземпляр виден, пока его страница текущая и плата на связи или окно открыто (appear/disappear);
//   - состояние (setState): подпись и картинка на колпачке в окне (событие plugin_state) и светодиод на ленте -
//     слой «плагины» в Session::looks, пока экземпляр видим.
// Процесс плагина в тестах - поток с каналами вместо процесса (Spawn): как плата на псевдотерминале.
use crate::actions::{At, Job, Reply, Trigger};
use crate::config::{color, Action, Config, Pattern, NUM_LEDS};
use crate::deck::DeckMsg;
use crate::diag;
use crate::plugins::{self, Installed, Os};
use crate::session::Look;
use crate::state::{Hub, Level};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};
use ts_rs::TS;

// ================================================ // ПРОТОКОЛ «ПРОГРАММА ↔ ПРОЦЕСС ПЛАГИНА»
/// Папка или файл, выбранные человеком в поле с access: сам выбор - разрешение. write - можно и менять
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Grant {
    pub path: String,
    pub write: bool,
}

/// sd.paths
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Paths {
    pub home: String,
    pub app_data: String,
    pub documents: String,
    pub data: String,
    pub plugin: String,
}

/// Ошибка вызова: код SdErrorCode и текст для человека
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct HostError {
    pub code: String,
    pub message: String,
}

/// Состояние экземпляра на кнопке (setState): подпись и картинка - колпачку в окне, on/color/pattern - светодиоду
#[derive(TS, Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[ts(export, rename = "PluginKeyState")]
pub struct KeyState {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub image: Option<String>, // data: URL
    #[serde(default)]
    pub on: bool,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub pattern: Option<Pattern>,
}

/// Пункт списка для поля select { list }. group и fields - с API 2 (0.17.0): заголовок группы в списке и свои поля пункта,
/// которые окно рисует под списком, пока выбран этот пункт (поля - уже проверенные и на языке окна, plugins::item_field)
#[derive(TS, Serialize, Deserialize, Debug, Clone, PartialEq)]
#[ts(export, rename = "PluginOption")]
pub struct ListItem {
    pub value: String,
    pub label: String,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub icon: Option<String>, // data: URL; PNG - не больше thumb::ICON_PX
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub keywords: Option<String>, // слова для поиска, их не показывают
    #[serde(default)]
    pub fields: Vec<crate::plugins::PluginField>,
}

/// Программа -> процесс плагина
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "t", rename_all = "camelCase")]
pub enum ToHost {
    Init { manifest: Value, settings: Map<String, Value>, grants: Vec<Grant>, lang: String, os: Os, app: String, paths: Paths },
    Grants { grants: Vec<Grant> },
    Appear { uid: String, action: String, settings: Map<String, Value>, page: u8, key: u8 },
    Disappear { uid: String },
    Run { id: u64, uid: String, action: String, settings: Map<String, Value>, page: u8, key: u8, trigger: Trigger },
    End { id: u64, run: u64 },
    List { id: u64, list: String, action: Option<String>, settings: Map<String, Value> },
    Reply { id: u64, error: Option<String> },
    Ping { id: u64 },
    Stop,
}

/// Процесс плагина -> программа
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "t", rename_all = "camelCase")]
pub enum FromHost {
    /// код загружен и start() закончился; appear - действия, у которых есть appear (остальным процесс для показа не нужен)
    Ready {
        #[serde(default)]
        error: Option<HostError>,
        #[serde(default)]
        appear: Vec<String>,
    },
    /// run или end закончился; hold - run в удержании вернул функцию: на отпускание нужен end
    Done {
        id: u64,
        #[serde(default)]
        error: Option<HostError>,
        #[serde(default)]
        hold: bool,
    },
    Items {
        id: u64,
        #[serde(default)]
        items: Option<Vec<ListItem>>,
        #[serde(default)]
        error: Option<HostError>,
    },
    /// sd.do: выполнить встроенные действия (разрешения хост уже проверил); с run - как часть списка этого run
    Do {
        id: u64,
        #[serde(default)]
        run: Option<u64>,
        actions: Vec<Action>,
    },
    State { uid: String, state: Option<KeyState> },
    Log { level: String, msg: String },
    Pong { id: u64 },
}

// ================================================ // ЧТО ВИДИТ ОКНО
/// Состояние экземпляра изменилось (событие plugin_state); state None - стёрто
#[derive(TS, Serialize, Clone, Debug, PartialEq)]
#[ts(export)]
pub struct PluginStateNote {
    pub uid: String,
    pub plugin: String,
    pub state: Option<KeyState>,
}

/// Процесс плагина: работает ли и не на паузе ли (событие plugin_runtime - список целиком)
#[derive(TS, Serialize, Clone, Debug, PartialEq)]
#[ts(export)]
pub struct PluginRuntime {
    pub id: String,
    pub running: bool,
    pub paused: Option<String>, // падал CRASHES раз за минуту или код не загрузился: почему; карточка даёт «Перезапустить»
}

// ================================================ // ПРЕДЕЛЫ (PLUGINS.md, «Limits» и «Lifecycle»)
const START_WAIT: Duration = Duration::from_secs(5); // start() плагина
const SPAWN_SLACK: Duration = Duration::from_secs(2); // сам запуск процесса и загрузка кода
const RUN_WAIT: Duration = Duration::from_secs(5);
const END_WAIT: Duration = Duration::from_secs(2);
const LIST_WAIT: Duration = Duration::from_secs(10);
const PING_EVERY: Duration = Duration::from_secs(10);
const PONG_WAIT: Duration = Duration::from_secs(5);
const IDLE: Duration = Duration::from_secs(300);
const STOP_WAIT: Duration = Duration::from_secs(1);
const CRASHES: usize = 3;
const CRASH_WINDOW: Duration = Duration::from_secs(60);
const DO_WAIT: Duration = Duration::from_secs(60); // sd.do вне run: задание стоит в очереди потока действий
const ERROR_REPEAT: Duration = Duration::from_secs(300); // одинаковую ошибку плагина в окно - не чаще

// ================================================ // ПРОЦЕСС: КАК ЗАПУСТИТЬ
/// Связь с процессом плагина: его stdin, stdout, stderr и как его убить
pub struct Link {
    pub input: Box<dyn Write + Send>,
    pub output: Box<dyn BufRead + Send>,
    pub errors: Option<Box<dyn BufRead + Send>>,
    pub kill: Box<dyn FnMut() + Send>,
}

/// Запустить процесс плагина id из папки dir. В программе - spawn_process, в тестах - поток
pub type Spawn = Arc<dyn Fn(&str, &Path) -> Result<Link, String> + Send + Sync>;
/// Установленный плагин по id. В программе - plugins::get, в тестах - свой
pub type Find = Arc<dyn Fn(&str) -> Option<Arc<Installed>> + Send + Sync>;

/// Настоящий процесс: этот же файл программы с --plugin-host. Флаг читается в начале main(), до Tauri
pub fn spawn_process(_id: &str, dir: &Path) -> Result<Link, String> {
    use std::process::{Command, Stdio};
    let exe = std::env::current_exe().map_err(|e| format!("не найти файл программы: {e}"))?;
    let mut c = Command::new(exe);
    c.arg("--plugin-host").arg(dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = c.spawn().map_err(|e| format!("процесс плагина не запустился: {e}"))?;
    let input = child.stdin.take().ok_or("нет stdin процесса плагина")?;
    let output = child.stdout.take().ok_or("нет stdout процесса плагина")?;
    let errors = child.stderr.take().map(|e| Box::new(BufReader::new(e)) as Box<dyn BufRead + Send>);
    let child = Arc::new(Mutex::new(child));
    Ok(Link {
        input: Box::new(input),
        output: Box::new(BufReader::new(output)),
        errors,
        kill: Box::new(move || {
            let mut c = child.lock().unwrap_or_else(|e| e.into_inner());
            let _ = c.kill();
            let _ = c.wait(); // и забрать завершившийся, чтобы не висел
        }),
    })
}

// ================================================ // СОСТОЯНИЕ
/// Видимый экземпляр действия плагина: что ему сказали в appear
#[derive(Debug, Clone, PartialEq)]
struct Inst {
    plugin: String,
    action: String,
    settings: Map<String, Value>,
    page: u8, // с 1
    key: u8,  // 1..6
    led: u8,  // светодиод индикатора, 0 - никакой
    indicator: bool,
}

struct Proc {
    gen: u64,
    ready: bool,
    started: Instant,
    writer: Box<dyn Write + Send>,
    kill: Box<dyn FnMut() + Send>,
    pending: HashMap<u64, Sender<FromHost>>, // run, end, list: ответы по id
    waiting: HashSet<u64>,                   // run и end, которые ждёт поток действий: их sd.do - сразу ему
    appeared: BTreeMap<String, Inst>,        // кому послан appear
    used: Instant,
    ping: Option<(u64, Instant)>,
    pinged: Instant,
    settings: Map<String, Value>, // общие настройки плагина при запуске: поменялись - перезапуск
    grants: Vec<Grant>,
    version: String,
    why: Option<String>, // почему его убили (не отвечал) - для журнала
}

/// Что видно: страница платы (None - платы нет), окно открыто, страница в окне
#[derive(Debug, Clone, Default, PartialEq)]
struct View {
    board: Option<u8>,
    window: bool,
    window_page: Option<u8>,
}

#[derive(Default)]
struct Inner {
    procs: BTreeMap<String, Proc>,
    gen: u64,
    next_id: u64,
    view: View,
    shown: BTreeMap<String, Inst>,                // видимые экземпляры (uid), которым нужен appear
    states: BTreeMap<String, (String, KeyState)>, // uid -> (плагин, состояние)
    leds: [Option<Look>; NUM_LEDS],
    appear: BTreeMap<String, BTreeSet<String>>,   // "id@версия" -> действия с appear (узнаём из ready)
    crashes: BTreeMap<String, Vec<Instant>>,
    paused: BTreeMap<String, String>,
    stderr: BTreeMap<String, String>,             // последняя строка stderr процесса: в ошибку падения
    told: HashMap<String, Instant>,               // ошибки плагинов, уже сказанные окну
    runtime: Vec<PluginRuntime>,
}

struct Shared {
    m: Mutex<Inner>,
    cv: Condvar,
    hub: Hub,
    deck: Sender<DeckMsg>,
    jobs: Mutex<Option<Sender<Job>>>,
    spawn: Spawn,
    find: Find,
    data: PathBuf, // <папка настроек>/plugin-data
}

/// Процессы плагинов. Клон - та же самая общая часть
#[derive(Clone)]
pub struct Hosts(Arc<Shared>);

fn key_of(p: &Installed) -> String {
    format!("{}@{}", p.manifest.id, p.manifest.version)
}

fn send_line(w: &mut dyn Write, m: &ToHost) -> Result<(), String> {
    let line = serde_json::to_string(m).map_err(|e| e.to_string())?;
    w.write_all(line.as_bytes()).and_then(|_| w.write_all(b"\n")).and_then(|_| w.flush()).map_err(|e| format!("процесс плагина не слушает: {e}"))
}

impl Hosts {
    /// data - папка данных плагинов (plugin-data рядом с config.json). Сразу запускает поток пингов и простоя
    pub fn new(hub: Hub, deck: Sender<DeckMsg>, data: PathBuf, spawn: Spawn, find: Find) -> Hosts {
        let h = Hosts(Arc::new(Shared {
            m: Mutex::new(Inner::default()),
            cv: Condvar::new(),
            hub,
            deck,
            jobs: Mutex::new(None),
            spawn,
            find,
            data,
        }));
        let weak = Arc::downgrade(&h.0);
        thread::Builder::new()
            .name("plugins".into())
            .spawn(move || loop {
                thread::sleep(Duration::from_millis(500));
                match weak.upgrade() {
                    Some(s) => Hosts(s).tick(),
                    None => return,
                }
            })
            .expect("поток плагинов");
        h
    }

    /// Поток действий: ему уходит sd.do вне run (создаётся после Hosts - он сам их держит)
    pub fn set_jobs(&self, jobs: Sender<Job>) {
        *self.0.jobs.lock().unwrap_or_else(|e| e.into_inner()) = Some(jobs);
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.m.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn installed(&self, cfg: &Config, id: &str) -> Result<Arc<Installed>, String> {
        let p = (self.0.find)(id).ok_or("плагин не установлен: поставь его на вкладке «Плагины»")?;
        plugins::check_usable(cfg, &p)?;
        Ok(p)
    }

    // ---------- запуск и остановка ----------
    fn start(&self, g: &mut Inner, id: &str, cfg: &Config) -> Result<(), String> {
        let p = self.installed(cfg, id)?;
        let manifest: Value = std::fs::read(p.dir.join("manifest.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or("manifest.json плагина не прочитался")?;
        let saved = cfg.plugins.get(id).map(|c| c.settings.clone()).unwrap_or_default();
        let settings = plugins::plugin_settings(&p.manifest, &saved, Os::here());
        let grants = plugins::grants(cfg, &p.manifest);
        let data = self.0.data.join(id);
        let Link { mut input, output, errors, mut kill } = (self.0.spawn)(id, &p.dir)?;
        let init = ToHost::Init {
            manifest,
            settings: settings.clone(),
            grants: grants.clone(),
            lang: "ru".into(),
            os: Os::here(),
            app: env!("CARGO_PKG_VERSION").into(),
            paths: crate::host::paths(&data, &p.dir),
        };
        if let Err(e) = send_line(&mut input, &init) {
            kill(); // умер сразу после запуска: забрать его, чтобы не висел
            return Err(e);
        }
        g.gen += 1;
        let gen = g.gen;
        let now = Instant::now();
        g.procs.insert(id.to_string(), Proc {
            gen,
            ready: false,
            started: now,
            writer: input,
            kill,
            pending: HashMap::new(),
            waiting: HashSet::new(),
            appeared: BTreeMap::new(),
            used: now,
            ping: None,
            pinged: now,
            settings,
            grants,
            version: p.manifest.version.clone(),
            why: None,
        });
        diag::info("plugin", format!("{id} {}: process started", p.manifest.version));
        let (me, pid) = (self.clone(), id.to_string());
        thread::Builder::new()
            .name(format!("plugin-{id}"))
            .spawn(move || {
                for line in output.lines() {
                    let Ok(line) = line else { break };
                    match serde_json::from_str::<FromHost>(&line) {
                        Ok(m) => me.on_msg(&pid, gen, m),
                        Err(e) => diag::warn("plugin", format!("{pid}: bad line from the plugin process ({e}): {line}")),
                    }
                }
                me.on_exit(&pid, gen);
            })
            .map_err(|e| e.to_string())?;
        if let Some(errors) = errors {
            let (me, pid) = (self.clone(), id.to_string());
            let _ = thread::Builder::new().name(format!("plugin-{id}-err")).spawn(move || {
                for line in errors.lines().map_while(Result::ok) {
                    diag::warn(format!("plugin:{pid}"), format!("stderr: {line}"));
                    me.lock().stderr.insert(pid.clone(), line);
                }
            });
        }
        self.runtime_changed(g);
        Ok(())
    }

    /// Остановить: stop, через STOP_WAIT - убить. Из списка уходит сразу: новый запуск не ждёт старый
    fn stop(&self, g: &mut Inner, id: &str, why: &str) {
        let Some(mut p) = g.procs.remove(id) else { return };
        diag::info("plugin", format!("{id}: stopping ({why})"));
        let _ = send_line(&mut p.writer, &ToHost::Stop);
        let mut kill = p.kill;
        thread::spawn(move || {
            thread::sleep(STOP_WAIT);
            kill();
        });
        self.clear_states(g, id);
        self.runtime_changed(g);
        self.0.cv.notify_all();
    }

    /// Дождаться, пока процесс плагина готов (запустить, если его нет)
    fn ready(&self, id: &str) -> Result<(), String> {
        let cfg = self.0.hub.config();
        let p = self.installed(&cfg, id)?;
        let mut g = self.lock();
        if let Some(e) = g.paused.get(id) {
            return Err(e.clone());
        }
        if !g.procs.contains_key(id) {
            self.start(&mut g, id, &cfg)?;
        }
        let until = Instant::now() + START_WAIT + SPAWN_SLACK;
        loop {
            match g.procs.get(id) {
                Some(p) if p.ready => return Ok(()),
                Some(_) => {}
                None => {
                    return Err(g.paused.get(id).cloned().unwrap_or_else(|| format!("{} не запустился", p.info.name)));
                }
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(format!("{} не запустился за {} с", p.info.name, START_WAIT.as_secs()));
            }
            g = self.0.cv.wait_timeout(g, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    fn write(&self, g: &mut Inner, id: &str, m: &ToHost) -> Result<(), String> {
        let p = g.procs.get_mut(id).ok_or("процесс плагина остановился")?;
        send_line(&mut p.writer, m)
    }

    // ---------- сообщения процесса ----------
    fn on_msg(&self, id: &str, gen: u64, msg: FromHost) {
        let mut g = self.lock();
        let Some(p) = g.procs.get_mut(id).filter(|p| p.gen == gen) else { return };
        match msg {
            FromHost::Ready { error: None, appear } => {
                p.ready = true;
                let version = p.version.clone();
                g.appear.insert(format!("{id}@{version}"), appear.into_iter().collect());
                diag::info("plugin", format!("{id}: ready"));
                let cfg = self.0.hub.config();
                self.refresh(&mut g, &cfg);
                self.0.cv.notify_all();
            }
            FromHost::Ready { error: Some(e), .. } => {
                // код не загрузился или start() упал: перезапуск не поможет - пауза с этой ошибкой
                let name = (self.0.find)(id).map_or(id.to_string(), |p| p.info.name.clone());
                diag::error("plugin", format!("{id}: did not start: {}", e.message));
                self.0.hub.log(Level::Error, format!("Плагин {name} не запустился: {}", e.message));
                g.paused.insert(id.to_string(), format!("Не запустился: {}", e.message));
                self.stop(&mut g, id, "start failed");
            }
            FromHost::Done { id: rid, .. } | FromHost::Items { id: rid, .. } => {
                if let Some(tx) = p.pending.get(&rid) {
                    let _ = tx.send(msg);
                }
            }
            FromHost::Pong { id: rid } => {
                if p.ping.is_some_and(|(x, _)| x == rid) {
                    p.ping = None;
                }
            }
            FromHost::Do { id: did, run, actions } => {
                // run, который ждёт поток действий: выполнит он сам, прямо сейчас (иначе ждал бы сам себя)
                if let Some(tx) = run.filter(|r| p.waiting.contains(r)).and_then(|r| p.pending.get(&r)) {
                    let _ = tx.send(FromHost::Do { id: did, run, actions });
                    return;
                }
                drop(g);
                self.do_alone(id, gen, did, actions);
            }
            FromHost::State { uid, state } => {
                let note = PluginStateNote { uid: uid.clone(), plugin: id.to_string(), state: state.clone() };
                match state {
                    Some(s) => g.states.insert(uid, (id.to_string(), s)),
                    None => g.states.remove(&uid),
                };
                self.leds(&mut g);
                drop(g);
                self.0.hub.plugin_state(note);
            }
            FromHost::Log { level, msg } => {
                let lvl = match level.as_str() {
                    "debug" => diag::Lvl::Debug,
                    "warn" => diag::Lvl::Warn,
                    "error" => diag::Lvl::Error,
                    _ => diag::Lvl::Info,
                };
                diag::log(lvl, format!("plugin:{id}"), msg.clone());
                // ошибки - и в окно (PLUGINS.md: «Errors also appear in the window»), одинаковые - не чаще ERROR_REPEAT
                if lvl == diag::Lvl::Error {
                    let first = msg.lines().next().unwrap_or("").to_string();
                    let k = format!("{id}\n{first}");
                    if g.told.get(&k).is_none_or(|t| t.elapsed() > ERROR_REPEAT) {
                        g.told.insert(k, Instant::now());
                        let name = (self.0.find)(id).map_or(id.to_string(), |p| p.info.name.clone());
                        drop(g);
                        self.0.hub.log(Level::Error, format!("{name}: {first}"));
                    }
                }
            }
        }
    }

    /// sd.do вне run: своим заданием потока действий, ответ - когда выполнится
    fn do_alone(&self, id: &str, gen: u64, did: u64, actions: Vec<Action>) {
        let jobs = self.0.jobs.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let name = (self.0.find)(id).map_or(id.to_string(), |p| p.info.name.clone());
        let (tx, rx) = mpsc::channel();
        let sent = jobs.is_some_and(|j| {
            j.send(Job { actions, what: format!("Плагин {name}"), hold: crate::actions::Hold::No, at: At::default(), reply: Reply::to(tx) }).is_ok()
        });
        let (me, pid) = (self.clone(), id.to_string());
        thread::spawn(move || {
            let r = if sent { rx.recv_timeout(DO_WAIT).unwrap_or(Err("действия не выполнились вовремя".into())) } else { Err("поток действий не работает".into()) };
            let mut g = me.lock();
            if g.procs.get(&pid).is_some_and(|p| p.gen == gen) {
                let _ = me.write(&mut g, &pid, &ToHost::Reply { id: did, error: r.err() });
            }
        });
    }

    /// Процесс закончился. Не просили (его нет среди остановленных) - упал: перезапуск или пауза
    fn on_exit(&self, id: &str, gen: u64) {
        let mut g = self.lock();
        if !g.procs.get(id).is_some_and(|p| p.gen == gen) {
            return; // остановили сами
        }
        let mut p = g.procs.remove(id).expect("только что был");
        (p.kill)();
        let name = (self.0.find)(id).map_or(id.to_string(), |p| p.info.name.clone());
        let why = p.why.take().or_else(|| g.stderr.get(id).cloned()).unwrap_or_else(|| "процесс завершился".into());
        diag::error("plugin", format!("{id}: process crashed: {why}"));
        let now = Instant::now();
        let list = g.crashes.entry(id.to_string()).or_default();
        list.retain(|t| now.duration_since(*t) < CRASH_WINDOW);
        list.push(now);
        let many = list.len() >= CRASHES;
        self.clear_states(&mut g, id);
        if many {
            let text = format!("Падал {CRASHES} раза за минуту: {why}");
            self.0.hub.log(Level::Error, format!("Плагин {name} остановлен: {text}. Перезапустить — на вкладке «Плагины»"));
            g.paused.insert(id.to_string(), text);
        } else {
            self.0.hub.log(Level::Warn, format!("Плагин {name} упал ({why}) — перезапускаю"));
        }
        self.runtime_changed(&mut g);
        self.0.cv.notify_all();
        // его действия видны - запустить снова сразу (appear уйдёт, когда он будет готов)
        if !many && g.shown.values().any(|i| i.plugin == id) {
            let cfg = self.0.hub.config();
            if let Err(e) = self.start(&mut g, id, &cfg) {
                diag::warn("plugin", format!("{id}: restart failed: {e}"));
            }
        }
    }

    // ---------- пинги, простой, запуск не закончился ----------
    fn tick(&self) {
        let mut g = self.lock();
        let now = Instant::now();
        let busy: BTreeSet<String> = g.shown.values().map(|i| i.plugin.clone()).collect();
        let mut idle = vec![];
        let mut next = g.next_id;
        for (id, p) in g.procs.iter_mut() {
            if !p.ready {
                if now.duration_since(p.started) > START_WAIT + SPAWN_SLACK {
                    p.why = Some(format!("не запустился за {} с", START_WAIT.as_secs()));
                    (p.kill)();
                }
                continue;
            }
            match p.ping {
                Some((_, t)) if now.duration_since(t) > PONG_WAIT => {
                    p.why = Some(format!("не отвечал {} с", PONG_WAIT.as_secs()));
                    (p.kill)(); // reader увидит конец - on_exit перезапустит
                    continue;
                }
                None if now.duration_since(p.pinged) > PING_EVERY => {
                    next += 1;
                    if send_line(&mut p.writer, &ToHost::Ping { id: next }).is_ok() {
                        p.ping = Some((next, now));
                        p.pinged = now;
                    }
                }
                _ => {}
            }
            if !busy.contains(id) && p.pending.is_empty() && now.duration_since(p.used) > IDLE {
                idle.push(id.clone());
            }
        }
        g.next_id = next;
        for id in idle {
            self.stop(&mut g, &id, "idle");
        }
    }

    // ---------- запросы ----------
    fn request(&self, plugin: &str, make: impl FnOnce(u64) -> ToHost, waiting: bool) -> Result<(u64, Receiver<FromHost>), String> {
        self.ready(plugin)?;
        let mut g = self.lock();
        g.next_id += 1;
        let id = g.next_id;
        let (tx, rx) = mpsc::channel();
        let p = g.procs.get_mut(plugin).ok_or("процесс плагина остановился")?;
        p.pending.insert(id, tx);
        if waiting {
            p.waiting.insert(id);
        }
        p.used = Instant::now();
        let m = make(id);
        self.write(&mut g, plugin, &m)?;
        Ok((id, rx))
    }

    fn forget(&self, plugin: &str, id: u64) {
        if let Some(p) = self.lock().procs.get_mut(plugin) {
            p.pending.remove(&id);
            p.waiting.remove(&id);
            p.used = Instant::now();
        }
    }

    /// Ждать done: тем временем выполнять sd.do этого run (exec - поток действий). Время самих действий
    /// программы не считается: их задержки (пауза в макросе) - не вина плагина
    fn wait_done(&self, plugin: &str, rx: &Receiver<FromHost>, wait: Duration, exec: &mut dyn FnMut(Vec<Action>) -> Result<(), String>) -> Result<bool, String> {
        let mut until = Instant::now() + wait;
        loop {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(FromHost::Done { error, hold, .. }) => return error.map_or(Ok(hold), |e| Err(e.message)),
                Ok(FromHost::Do { id, actions, .. }) => {
                    let t = Instant::now();
                    let r = exec(actions);
                    until += t.elapsed();
                    let mut g = self.lock();
                    let _ = self.write(&mut g, plugin, &ToHost::Reply { id, error: r.err() });
                }
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => return Err(format!("плагин не ответил за {} с", wait.as_secs())),
                Err(RecvTimeoutError::Disconnected) => return Err("процесс плагина упал".into()),
            }
        }
    }

    /// Выполнить действие плагина кодом (run). exec - выполнить встроенные действия из sd.do этого run.
    /// Ответ - номер run, если он в удержании вернул функцию: на отпускание кнопки нужен end с ним
    pub fn run(&self, plugin: &str, action: &str, uid: &str, settings: &Map<String, Value>, at: At, exec: &mut dyn FnMut(Vec<Action>) -> Result<(), String>) -> Result<Option<u64>, String> {
        let cfg = self.0.hub.config();
        let p = self.installed(&cfg, plugin)?;
        let settings = plugins::action_settings(&p.manifest, action, settings, Os::here());
        let make = |id| ToHost::Run { id, uid: uid.into(), action: action.into(), settings, page: at.page, key: at.key, trigger: at.trigger };
        let (id, rx) = self.request(plugin, make, true)?;
        let r = self.wait_done(plugin, &rx, RUN_WAIT, exec);
        self.forget(plugin, id);
        r.map(|hold| hold.then_some(id))
    }

    /// Кнопку отпустили: позвать функцию, которую вернул run в удержании
    pub fn end(&self, plugin: &str, run: u64, exec: &mut dyn FnMut(Vec<Action>) -> Result<(), String>) -> Result<(), String> {
        if !self.lock().procs.get(plugin).is_some_and(|p| p.ready) {
            return Ok(()); // процесс перезапускался - его функций больше нет
        }
        let (id, rx) = self.request(plugin, |id| ToHost::End { id, run }, true)?;
        let r = self.wait_done(plugin, &rx, END_WAIT, exec);
        self.forget(plugin, id);
        r.map(drop)
    }

    /// Список для поля select { list }: settings - значения формы, как они сейчас
    pub fn list(&self, plugin: &str, list: &str, action: Option<&str>, settings: &Map<String, Value>) -> Result<Vec<ListItem>, String> {
        let make = |id| ToHost::List { id, list: list.into(), action: action.map(str::to_string), settings: settings.clone() };
        let (id, rx) = self.request(plugin, make, false)?;
        let r = rx.recv_timeout(LIST_WAIT);
        self.forget(plugin, id);
        match r {
            Ok(FromHost::Items { items: Some(items), error: None, .. }) => Ok(items),
            Ok(FromHost::Items { error: Some(e), .. }) => Err(e.message),
            Ok(_) => Ok(vec![]),
            Err(RecvTimeoutError::Timeout) => Err(format!("плагин не собрал список за {} с", LIST_WAIT.as_secs())),
            Err(RecvTimeoutError::Disconnected) => Err("процесс плагина упал".into()),
        }
    }

    // ---------- видимость ----------
    /// Текущая страница для плагинов (с 0): на плате, без платы - выбранная в окне
    pub fn page(&self) -> u8 {
        let g = self.lock();
        g.view.board.or(g.view.window_page).unwrap_or(0)
    }

    /// Плата: страница (с 0) или None - платы нет
    pub fn board(&self, page: Option<u8>) {
        let mut g = self.lock();
        if g.view.board != page {
            g.view.board = page;
            let cfg = self.0.hub.config();
            self.refresh(&mut g, &cfg);
        }
    }

    /// Окно открыли или спрятали
    pub fn window(&self, open: bool) {
        let mut g = self.lock();
        if g.view.window != open {
            g.view.window = open;
            let cfg = self.0.hub.config();
            self.refresh(&mut g, &cfg);
        }
    }

    /// В окне выбрали страницу (с 0): без платы текущая - она
    pub fn window_page(&self, page: u8) {
        let mut g = self.lock();
        if g.view.window_page != Some(page) {
            g.view.window_page = Some(page);
            let cfg = self.0.hub.config();
            self.refresh(&mut g, &cfg);
        }
    }

    /// Настройки поменялись: экземпляры, их настройки, включён ли плагин, его общие настройки и выбранные папки
    pub fn config_changed(&self) {
        let cfg = self.0.hub.config();
        let mut g = self.lock();
        let ids: Vec<String> = g.procs.keys().cloned().collect();
        for id in ids {
            let Ok(p) = self.installed(&cfg, &id) else {
                self.stop(&mut g, &id, "turned off");
                continue;
            };
            let saved = cfg.plugins.get(&id).map(|c| c.settings.clone()).unwrap_or_default();
            let settings = plugins::plugin_settings(&p.manifest, &saved, Os::here());
            let grants = plugins::grants(&cfg, &p.manifest);
            let proc = g.procs.get_mut(&id).expect("только что был");
            if proc.settings != settings || proc.version != p.manifest.version {
                self.stop(&mut g, &id, "settings changed");
            } else if proc.grants != grants {
                proc.grants = grants.clone();
                let _ = send_line(&mut proc.writer, &ToHost::Grants { grants });
            }
        }
        self.refresh(&mut g, &cfg);
    }

    /// Плагин поставили, обновили, удалили или перечитали из папки разработки: старый процесс - остановить.
    /// Какие действия показывают состояние - узнать заново: у папки разработки код меняется без новой версии
    pub fn plugin_changed(&self, id: &str) {
        let mut g = self.lock();
        self.stop(&mut g, id, "installed, removed or reloaded");
        g.paused.remove(id);
        g.crashes.remove(id);
        let prefix = format!("{id}@");
        g.appear.retain(|k, _| !k.starts_with(&prefix));
        let cfg = self.0.hub.config();
        self.refresh(&mut g, &cfg);
        self.runtime_changed(&mut g);
    }

    /// «Перезапустить» на карточке: снять паузу, остановить и запустить снова (если его действия видны)
    pub fn restart(&self, id: &str) {
        self.plugin_changed(id);
    }

    /// Пересчитать видимые экземпляры: appear новым и изменившимся, disappear пропавшим; запустить нужные процессы
    fn refresh(&self, g: &mut Inner, cfg: &Config) {
        let want = self.visible(g, cfg);
        // пропавшие и изменившиеся
        let ids: Vec<String> = g.procs.keys().cloned().collect();
        for id in &ids {
            let p = g.procs.get_mut(id).expect("есть");
            if !p.ready {
                continue;
            }
            let gone: Vec<String> = p.appeared.iter().filter(|(uid, i)| want.get(*uid) != Some(*i)).map(|(u, _)| u.clone()).collect();
            for uid in gone {
                p.appeared.remove(&uid);
                let _ = send_line(&mut p.writer, &ToHost::Disappear { uid });
            }
        }
        // новые
        let mut start = BTreeSet::new();
        for (uid, i) in &want {
            if g.paused.contains_key(&i.plugin) {
                continue;
            }
            match g.procs.get_mut(&i.plugin) {
                Some(p) if p.ready => {
                    if !p.appeared.contains_key(uid) {
                        let m = ToHost::Appear { uid: uid.clone(), action: i.action.clone(), settings: i.settings.clone(), page: i.page, key: i.key };
                        if send_line(&mut p.writer, &m).is_ok() {
                            p.appeared.insert(uid.clone(), i.clone());
                        }
                    }
                    p.used = Instant::now();
                }
                Some(_) => {} // запускается: appear уйдёт по ready
                None => {
                    start.insert(i.plugin.clone());
                }
            }
        }
        g.shown = want;
        for id in start {
            if let Err(e) = self.start(g, &id, cfg) {
                diag::warn("plugin", format!("{id}: not started for its visible actions: {e}"));
            }
        }
        self.leds(g);
    }

    /// Видимые экземпляры действий с кодом показа (appear): страница текущая, и плату или окно видно
    fn visible(&self, g: &Inner, cfg: &Config) -> BTreeMap<String, Inst> {
        let mut out = BTreeMap::new();
        let v = &g.view;
        if v.board.is_none() && !v.window {
            return out;
        }
        let page = v.board.or(v.window_page).unwrap_or(0);
        let Some(pg) = cfg.pages.get(page as usize) else { return out };
        let os = Os::here();
        for (k, b) in pg.keys.iter().enumerate() {
            for a in [&b.press, &b.tap, &b.hold, &b.release].into_iter().flatten() {
                let Action::Plugin { plugin, action, uid, settings, led } = a else { continue };
                if uid.is_empty() || out.contains_key(uid) {
                    continue;
                }
                let Ok(p) = self.installed(cfg, plugin) else { continue };
                let Some(pa) = p.manifest.action(action).filter(|pa| p.manifest.action_os(pa).contains(&os)) else { continue };
                // какие действия показывают состояние - знаем после первого запуска этой версии; не знаем - запустить и узнать
                if g.appear.get(&key_of(&p)).is_some_and(|set| !set.contains(action)) {
                    continue;
                }
                out.insert(uid.clone(), Inst {
                    plugin: plugin.clone(),
                    action: action.clone(),
                    settings: plugins::action_settings(&p.manifest, action, settings, os),
                    page: page + 1,
                    key: k as u8 + 1,
                    led: *led,
                    indicator: pa.indicator,
                });
            }
        }
        out
    }

    // ---------- состояние ----------
    fn clear_states(&self, g: &mut Inner, id: &str) {
        let gone: Vec<String> = g.states.iter().filter(|(_, (p, _))| p == id).map(|(u, _)| u.clone()).collect();
        for uid in gone {
            g.states.remove(&uid);
            self.0.hub.plugin_state(PluginStateNote { uid, plugin: id.to_string(), state: None });
        }
        self.leds(g);
    }

    /// Слой ленты «плагины»: индикаторы видимых экземпляров (выбранный в форме светодиод), пока state.on
    fn leds(&self, g: &mut Inner) {
        let mut leds = [None; NUM_LEDS];
        let mut shown: Vec<(&String, &Inst)> = g.shown.iter().collect();
        shown.sort_by_key(|(_, i)| i.key);
        for (uid, i) in shown {
            let n = i.led as usize;
            if !i.indicator || !(1..=NUM_LEDS).contains(&n) {
                continue;
            }
            let Some((_, s)) = g.states.get(uid).filter(|(_, s)| s.on) else { continue };
            let plugin_color = (self.0.find)(&i.plugin).and_then(|p| p.manifest.color.clone());
            let c = s.color.clone().or(plugin_color).unwrap_or_else(|| "#ffffff".into());
            leds[n - 1] = Some(Look { c1: color(&c), c2: 0, pat: s.pattern.unwrap_or(Pattern::Solid) as u8, ms: 1000 });
        }
        if leds != g.leds {
            g.leds = leds;
            let _ = self.0.deck.send(DeckMsg::PluginLeds(leds));
        }
    }

    /// Состояния всех экземпляров - окну при открытии (get_state)
    pub fn states(&self) -> Vec<PluginStateNote> {
        let g = self.lock();
        g.states.iter().map(|(uid, (p, s))| PluginStateNote { uid: uid.clone(), plugin: p.clone(), state: Some(s.clone()) }).collect()
    }

    pub fn runtime(&self) -> Vec<PluginRuntime> {
        self.lock().runtime.clone()
    }

    fn runtime_changed(&self, g: &mut Inner) {
        let ids: BTreeSet<&String> = g.procs.keys().chain(g.paused.keys()).collect();
        let list: Vec<PluginRuntime> =
            ids.into_iter().map(|id| PluginRuntime { id: id.clone(), running: g.procs.contains_key(id), paused: g.paused.get(id).cloned() }).collect();
        if list != g.runtime {
            g.runtime = list.clone();
            self.0.hub.plugin_runtime(list);
        }
    }
}

#[cfg(test)]
mod tests;
