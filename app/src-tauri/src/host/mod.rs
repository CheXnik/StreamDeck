// ================================================ // ПРОЦЕСС ПЛАГИНА: StreamDeck --plugin-host <папка плагина>
// Программа запускает сама себя в этом режиме, по процессу на плагин с кодом (plugin_host.rs - её сторона).
// Здесь - движок QuickJS (крейт rquickjs) с кодом плагина (plugin.js, один ES-модуль) и модулем '@deckling/sdk'
// (sdk.js), и разговор с программой: одна строка JSON на сообщение, через stdin и stdout (../../../sdk/PLUGINS.md,
// «Inside the app»). Console плагина уходит программе сообщениями log, в stdout ничего другого не пишется.
//
// Работа с системой (файлы, сеть, AppleScript, команды, хранилище, секреты) - здесь же, с проверкой разрешений
// (sys.rs): у хоста есть манифест и то, что выбрал человек (grants). Программе уходит только её дело: выполнить
// встроенные действия (do), состояние на кнопке (state), журнал (log).
//
// Движок однопоточный: всё, что касается JS, - в главном цикле (run). Медленные вызовы sd идут в своих потоках
// и возвращаются в цикл событием Ev::Op. JS без паузы дольше BURST прерывается; память движка - не больше MEMORY.
// Места в стеке ошибок (plugin.js:12:5) переводятся по карте исходников в строки TypeScript (sourcemap.rs).
mod sourcemap;
pub(crate) mod sys;

use crate::plugin_host::{FromHost, HostError, KeyState, ListItem, Paths, ToHost};
use crate::plugins::{self, Manifest, Roots};
use rquickjs::loader::{BuiltinLoader, BuiltinResolver};
use rquickjs::{Context, Ctx, Exception, Function, Module, Object, Persistent, Runtime, TypedArray, Value as JsValue};
use serde_json::{json, Map, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sys::{Access, OpOut, SdErr, Storage};

const SDK: &str = include_str!("sdk.js");
/// JS без паузы (без await) дольше - прерывается с ошибкой (PLUGINS.md, «Limits»)
const BURST: Duration = Duration::from_secs(1);
const MEMORY: usize = 64 << 20;
const STACK: usize = 1 << 20;
/// stop() плагина: дольше не ждём
const STOP_WAIT: Duration = Duration::from_secs(1);
const MAX_MAIN: u64 = 20 << 20;

/// Событие главного цикла: строка от программы, конец stdin, ответ вызова sd из другого потока
pub enum Ev {
    Line(String),
    Eof,
    Op(u64, Result<OpOut, SdErr>),
}

/// Точка входа процесса: main() зовёт её до Tauri. Ответ - код выхода
pub fn main(dir: &Path) -> i32 {
    let (tx, rx) = mpsc::channel();
    read_lines(Box::new(BufReader::new(io::stdin())), tx.clone());
    run(dir, Box::new(io::stdout()), tx, rx)
}

/// Строки из input - в цикл (в тестах input - канал от ненастоящей программы)
pub fn read_lines(input: Box<dyn BufRead + Send>, tx: Sender<Ev>) {
    let reader = move || {
        for line in input.lines() {
            let Ok(l) = line else { break };
            if tx.send(Ev::Line(l)).is_err() {
                return;
            }
        }
        let _ = tx.send(Ev::Eof);
    };
    thread::Builder::new().name("host-stdin".into()).spawn(reader).expect("поток чтения stdin");
}

fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
}

// ================================================ // СОСТОЯНИЕ ХОСТА
struct Host {
    out: RefCell<Box<dyn Write + Send>>,
    tx: Sender<Ev>,
    next: Cell<u64>,
    wake: Cell<Option<f64>>, // когда разбудить таймеры JS, мс с 1970
    exit: Cell<bool>,
    listener: RefCell<Option<Persistent<Function<'static>>>>,
    access: RefCell<Arc<Access>>,
    storage: RefCell<Storage>,
    pending_do: RefCell<HashSet<u64>>,
    info: String, // для sd: api, os, lang, plugin, settings, paths, redirectUri
    id: String,
    settings: Map<String, Value>,
    dir: PathBuf,
    deadline: Rc<Cell<Option<Instant>>>,
    map: RefCell<Option<(String, sourcemap::SourceMap)>>, // файл кода (plugin.js) и его карта исходников
}

impl Host {
    fn send(&self, m: &FromHost) {
        let Ok(line) = serde_json::to_string(m) else { return };
        let mut o = self.out.borrow_mut();
        let _ = writeln!(o, "{line}");
        let _ = o.flush();
    }

    fn log(&self, level: &str, msg: impl Into<String>) {
        self.send(&FromHost::Log { level: level.into(), msg: self.mapped(msg.into()) });
    }

    /// Текст ошибки с местами в исходниках плагина вместо мест в plugin.js
    fn mapped(&self, text: String) -> String {
        match &*self.map.borrow() {
            Some((file, m)) if text.contains(file.as_str()) => m.rewrite(&text, file),
            _ => text,
        }
    }

    fn next_id(&self) -> u64 {
        let id = self.next.get() + 1;
        self.next.set(id);
        id
    }
}

/// Текст исключения JS: сообщение и стек
fn js_error(ctx: &Ctx, e: rquickjs::Error) -> String {
    if !matches!(e, rquickjs::Error::Exception) {
        return e.to_string();
    }
    let v = ctx.catch();
    if let Some(ex) = v.as_exception() {
        let msg = ex.message().unwrap_or_default();
        return match ex.stack().filter(|s| !s.trim().is_empty()) {
            Some(st) => format!("{msg}\n{}", st.trim_end()),
            None => msg,
        };
    }
    ctx.json_stringify(v).ok().flatten().and_then(|s| s.to_string().ok()).unwrap_or_else(|| "ошибка JS".into())
}

fn sd_error(json: &str) -> HostError {
    serde_json::from_str(json).unwrap_or(HostError { code: "failed".into(), message: json.to_string() })
}

// ================================================ // ГЛАВНЫЙ ЦИКЛ
pub fn run(dir: &Path, out: Box<dyn Write + Send>, tx: Sender<Ev>, rx: Receiver<Ev>) -> i32 {
    // первым приходит init: манифест, настройки, выбранное человеком, пути
    let init = loop {
        match rx.recv() {
            Ok(Ev::Line(l)) => {
                if let Ok(m @ ToHost::Init { .. }) = serde_json::from_str::<ToHost>(&l) {
                    break m;
                }
            }
            Ok(Ev::Op(..)) => {}
            Ok(Ev::Eof) | Err(_) => return 0,
        }
    };
    let ToHost::Init { manifest, settings, grants, lang, os, app, paths } = init else { unreachable!() };
    let mut out = out;
    let m: Manifest = match serde_json::from_value(manifest) {
        Ok(m) => m,
        Err(e) => {
            let err = HostError { code: "failed".into(), message: format!("манифест не разобрался: {e}") };
            let _ = writeln!(out, "{}", serde_json::to_string(&FromHost::Ready { error: Some(err), appear: vec![] }).unwrap_or_default());
            return 1;
        }
    };
    let data = PathBuf::from(&paths.data);
    let _ = std::fs::create_dir_all(&data);
    let access = Access {
        manifest: m.clone(),
        grants,
        roots: Roots { home: paths.home.clone().into(), app_data: paths.app_data.clone().into(), documents: paths.documents.clone().into() },
        data: data.clone(),
        plugin: dir.to_path_buf(),
        os,
    };
    let info = json!({
        "api": plugins::API, "appVersion": app, "os": os, "lang": lang,
        "plugin": {"id": m.id, "version": m.version}, "settings": settings, "paths": paths,
        "redirectUri": crate::oauth::REDIRECT,
    });
    let host = Rc::new(Host {
        out: RefCell::new(out),
        tx,
        next: Cell::new(0),
        wake: Cell::new(None),
        exit: Cell::new(false),
        listener: RefCell::new(None),
        access: RefCell::new(Arc::new(access)),
        storage: RefCell::new(Storage::new(&data)),
        pending_do: RefCell::new(HashSet::new()),
        info: info.to_string(),
        id: m.id.clone(),
        settings,
        dir: dir.to_path_buf(),
        deadline: Rc::new(Cell::new(None)),
        map: RefCell::new(None),
    });

    let rt = match Runtime::new() {
        Ok(rt) => rt,
        Err(e) => return fatal(&host, format!("QuickJS не запустился: {e}")),
    };
    rt.set_memory_limit(MEMORY);
    rt.set_max_stack_size(STACK);
    let deadline = host.deadline.clone();
    rt.set_interrupt_handler(Some(Box::new(move || deadline.get().is_some_and(|d| Instant::now() > d))));
    let h2 = host.clone();
    rt.set_host_promise_rejection_tracker(Some(Box::new(move |ctx, _promise, reason, handled| {
        if !handled {
            let text = ctx.json_stringify(reason.clone()).ok().flatten().and_then(|s| s.to_string().ok());
            let text = reason.as_exception().and_then(|e| e.message()).or(text).unwrap_or_else(|| "?".into());
            h2.log("warn", format!("ошибка в обещании, которую никто не обработал: {text}"));
        }
    })));
    rt.set_loader(BuiltinResolver::default().with_module("@deckling/sdk"), BuiltinLoader::default().with_module("@deckling/sdk", SDK));
    let ctx = match Context::full(&rt) {
        Ok(c) => c,
        Err(e) => return fatal(&host, format!("QuickJS не запустился: {e}")),
    };

    // модуль SDK, потом код плагина; не загрузился - ready с ошибкой (программа покажет её на карточке плагина)
    let loaded = burst(&host, || ctx.with(|ctx| load(&ctx, &host, &m)));
    if let Err(e) = loaded {
        host.send(&FromHost::Ready { error: Some(HostError { code: "failed".into(), message: host.mapped(e) }), appear: vec![] });
    }

    let code = serve(&ctx, &host, &rx);
    // движок освобождается последним: сохранённый слушатель и замыкания с host - раньше него (иначе QuickJS падает
    // на проверке, что живых объектов не осталось)
    host.listener.borrow_mut().take();
    rt.set_host_promise_rejection_tracker(None);
    drop(ctx);
    drop(rt);
    code
}

/// Цикл событий: сообщения программы, ответы вызовов sd, таймеры. Ответ - код выхода
fn serve(ctx: &Context, host: &Rc<Host>, rx: &Receiver<Ev>) -> i32 {
    let mut stopping: Option<Instant> = None;
    loop {
        if host.exit.get() || stopping.is_some_and(|t| Instant::now() > t) {
            return 0;
        }
        let timers = host.wake.get().map(|at| Duration::from_millis((at - now_ms()).max(0.0) as u64));
        let stop = stopping.map(|t| t.saturating_duration_since(Instant::now()));
        let wait = [timers, stop].into_iter().flatten().min().unwrap_or(Duration::from_secs(3600));
        let ev = match rx.recv_timeout(wait) {
            Ok(ev) => Some(ev),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return 0,
        };
        match ev {
            None => {
                if host.wake.get().is_some_and(|at| at <= now_ms()) {
                    host.wake.set(None);
                    emit(ctx, host, json!({"t": "tick"}), None);
                }
            }
            Some(Ev::Op(id, r)) => emit(ctx, host, json!({"t": "op", "id": id, "error": r.as_ref().err().map(err_json)}), r.ok()),
            Some(Ev::Eof) => {
                // программа закрылась (или убила канал): закончить по-хорошему и выйти
                if stopping.is_none() {
                    stopping = Some(Instant::now() + STOP_WAIT);
                    emit(ctx, host, json!({"t": "stop"}), None);
                }
            }
            Some(Ev::Line(l)) => {
                let msg = match serde_json::from_str::<ToHost>(&l) {
                    Ok(m) => m,
                    Err(e) => {
                        host.log("warn", format!("непонятное сообщение программы ({e}): {l}"));
                        continue;
                    }
                };
                match msg {
                    ToHost::Ping { id } => host.send(&FromHost::Pong { id }),
                    ToHost::Grants { grants } => {
                        let mut a = (**host.access.borrow()).clone();
                        a.grants = grants;
                        *host.access.borrow_mut() = Arc::new(a);
                    }
                    ToHost::Reply { id, error } => {
                        if host.pending_do.borrow_mut().remove(&id) {
                            let r = match error {
                                Some(e) => json!({"t": "op", "id": id, "error": {"code": "failed", "message": e}}),
                                None => json!({"t": "op", "id": id}),
                            };
                            emit(ctx, host, r, None);
                        }
                    }
                    ToHost::Stop => {
                        if stopping.is_none() {
                            stopping = Some(Instant::now() + STOP_WAIT);
                            emit(ctx, host, json!({"t": "stop"}), None);
                        }
                    }
                    ToHost::Init { .. } => {}
                    _ => {
                        let v: Value = serde_json::from_str(&l).unwrap_or(Value::Null);
                        emit(ctx, host, v, None);
                    }
                }
            }
        }
    }
}

/// Не запустился сам движок: сказать программе и выйти
fn fatal(host: &Host, e: String) -> i32 {
    host.send(&FromHost::Ready { error: Some(HostError { code: "failed".into(), message: e }), appear: vec![] });
    1
}

fn err_json(e: &SdErr) -> Value {
    json!({"code": e.code, "message": e.message})
}

/// Отрезок работы JS: не дольше BURST, потом прерывание
fn burst<T>(host: &Host, f: impl FnOnce() -> T) -> T {
    host.deadline.set(Some(Instant::now() + BURST));
    let r = f();
    host.deadline.set(None);
    r
}

/// Позвать слушателя из sdk.js с событием (и значением - ответ вызова sd), потом доделать обещания
fn emit(ctx: &Context, host: &Rc<Host>, msg: Value, value: Option<OpOut>) {
    let mut forget = None;
    burst(host, || {
        ctx.with(|ctx| {
            let Some(listener) = host.listener.borrow().clone() else { return };
            let called = (|| -> rquickjs::Result<()> {
                let f = listener.restore(&ctx)?;
                let m = ctx.json_parse(msg.to_string())?;
                let v = match value {
                    Some(v) => op_value(&ctx, v)?,
                    None => JsValue::new_undefined(ctx.clone()),
                };
                f.call::<_, ()>((m, v))
            })();
            if let Err(e) = called {
                let text = match host.deadline.get().is_some_and(|d| Instant::now() > d) {
                    true => format!("код плагина работал без паузы дольше {} с и прерван", BURST.as_secs()),
                    false => host.mapped(js_error(&ctx, e)),
                };
                host.log("error", text.clone());
                // run, end, list не ответят сами: ответить ошибкой сразу, а не ждать предела программы
                let id = msg["id"].as_u64().unwrap_or(0);
                let err = Some(HostError { code: "failed".into(), message: text });
                match msg["t"].as_str() {
                    Some("run" | "end") => host.send(&FromHost::Done { id, error: err, hold: false }),
                    Some("list") => host.send(&FromHost::Items { id, items: None, error: err }),
                    _ => {}
                }
                forget = matches!(msg["t"].as_str(), Some("run" | "end")).then_some(id);
            }
            drain(&ctx, host);
        })
    });
    // прерванный run не дошёл до своего finally: диспетчер всё ещё считал бы его идущим (и sd.do - его частью)
    if let Some(id) = forget {
        emit(ctx, host, json!({"t": "forget", "id": id}), None);
    }
}

/// Выполнить отложенные задания движка (продолжения async). Ошибка одного - в журнал, остальные идут дальше
fn drain(ctx: &Ctx, host: &Host) {
    loop {
        match ctx.drain_jobs() {
            Ok(()) => return,
            Err(e) => {
                let text = e.into_value(ctx).ok().and_then(|v| v.as_exception().and_then(|x| x.message())).unwrap_or_else(|| "ошибка JS".into());
                host.log("error", text.clone());
                if host.deadline.get().is_some_and(|d| Instant::now() > d) {
                    host.log("error", format!("код плагина работал без паузы дольше {} с и прерван", BURST.as_secs()));
                    return;
                }
            }
        }
    }
}

fn op_value<'js>(ctx: &Ctx<'js>, v: OpOut) -> rquickjs::Result<JsValue<'js>> {
    Ok(match v {
        OpOut::Json(v) => ctx.json_parse(v.to_string())?,
        OpOut::Bytes(b) => TypedArray::<u8>::new(ctx.clone(), b)?.into_value(),
        OpOut::Fetch(r) => {
            let o = Object::new(ctx.clone())?;
            o.set("url", r.url)?;
            o.set("status", r.status)?;
            o.set("headers", ctx.json_parse(Value::Object(r.headers).to_string())?)?;
            o.set("body", TypedArray::<u8>::new(ctx.clone(), r.body)?)?;
            o.into_value()
        }
    })
}

// ================================================ // ЗАГРУЗКА КОДА
fn load(ctx: &Ctx, host: &Rc<Host>, m: &Manifest) -> Result<(), String> {
    natives(ctx, host).map_err(|e| js_error(ctx, e))?;
    let sdk = Module::import(ctx, "@deckling/sdk").map_err(|e| js_error(ctx, e))?;
    sdk.finish::<JsValue>().map_err(|e| format!("@deckling/sdk не загрузился: {}", js_error(ctx, e)))?;
    let main = m.main.as_deref().unwrap_or("plugin.js");
    if !plugins::archive_path_ok(main) {
        return Err(format!("неверный путь кода: {main}"));
    }
    let path = host.dir.join(main);
    let size = std::fs::metadata(&path).map_err(|e| format!("нет кода {main}: {e}"))?.len();
    if size > MAX_MAIN {
        return Err(format!("{main} больше {} МБ", MAX_MAIN >> 20));
    }
    let src = std::fs::read(&path).map_err(|e| format!("{main} не прочитался: {e}"))?;
    // карта исходников - до выполнения: ошибка уже при загрузке покажет строку TypeScript
    *host.map.borrow_mut() = std::str::from_utf8(&src).ok().and_then(sourcemap::SourceMap::from_code).map(|m| (main.to_string(), m));
    let (module, done) = Module::declare(ctx.clone(), main, src)
        .and_then(|m| m.eval())
        .map_err(|e| format!("{main} не загрузился: {}", js_error(ctx, e)))?;
    match done.finish::<JsValue>() {
        Ok(_) => {}
        Err(rquickjs::Error::WouldBlock) => {
            return Err(format!("{main} ждёт (await) на верхнем уровне модуля — перенеси это в start()"));
        }
        Err(e) => return Err(format!("{main} не загрузился: {}", js_error(ctx, e))),
    }
    let plugin: JsValue = module.get("default").map_err(|e| js_error(ctx, e))?;
    let listener = host.listener.borrow().clone().ok_or("@deckling/sdk не загрузился")?;
    let f = listener.restore(ctx).map_err(|e| js_error(ctx, e))?;
    let start = ctx.json_parse(r#"{"t":"start"}"#).map_err(|e| js_error(ctx, e))?;
    f.call::<_, ()>((start, plugin)).map_err(|e| js_error(ctx, e))?;
    drain(ctx, host);
    Ok(())
}

// ================================================ // __host: ЧТО ДАЁТ RUST МОДУЛЮ SDK
fn natives<'js>(ctx: &Ctx<'js>, host: &Rc<Host>) -> rquickjs::Result<()> {
    let o = Object::new(ctx.clone())?;
    let h = host.clone();
    o.set("info", Function::new(ctx.clone(), move || h.info.clone())?)?;
    let h = host.clone();
    o.set("listen", Function::new(ctx.clone(), move |ctx: Ctx<'js>, f: Function<'js>| {
        *h.listener.borrow_mut() = Some(Persistent::save(&ctx, f));
    })?)?;
    let h = host.clone();
    o.set("op", Function::new(ctx.clone(), move |name: String, args: String, bytes: Option<TypedArray<'js, u8>>| {
        let args: Value = serde_json::from_str(&args).unwrap_or(Value::Null);
        // байты - сразу в Vec: срез живёт, только пока не работает JS
        let bytes = bytes.and_then(|b| unsafe { b.as_bytes().map(<[u8]>::to_vec) });
        start_op(&h, &name, args, bytes) as f64
    })?)?;
    let h = host.clone();
    o.set("done", Function::new(ctx.clone(), move |id: f64, err: Option<String>, hold: bool| {
        h.send(&FromHost::Done { id: id as u64, error: err.as_deref().map(sd_error), hold });
    })?)?;
    let h = host.clone();
    o.set("items", Function::new(ctx.clone(), move |id: f64, items: Option<String>, err: Option<String>| {
        let (items, error) = match (items, err) {
            (_, Some(e)) => (None, Some(sd_error(&e))),
            (Some(s), None) => match list_items(&s, &h.dir, &h.access.borrow()) {
                Ok(l) => (Some(l), None),
                Err(e) => (None, Some(HostError { code: "failed".into(), message: e })),
            },
            (None, None) => (Some(vec![]), None),
        };
        h.send(&FromHost::Items { id: id as u64, items, error });
    })?)?;
    let h = host.clone();
    o.set("state", Function::new(ctx.clone(), move |ctx: Ctx<'js>, uid: String, json: String| -> rquickjs::Result<()> {
        match key_state(&json, &h.dir) {
            Ok(state) => {
                h.send(&FromHost::State { uid, state });
                Ok(())
            }
            Err(e) => Err(Exception::throw_type(&ctx, &format!("setState: {e}"))),
        }
    })?)?;
    let h = host.clone();
    o.set("log", Function::new(ctx.clone(), move |level: String, msg: String| h.log(&level, msg))?)?;
    let h = host.clone();
    o.set("ready", Function::new(ctx.clone(), move |err: Option<String>, appear: String| {
        let appear = serde_json::from_str(&appear).unwrap_or_default();
        h.send(&FromHost::Ready { error: err.as_deref().map(sd_error), appear });
    })?)?;
    let h = host.clone();
    o.set("wake", Function::new(ctx.clone(), move |at: f64| h.wake.set((at >= 0.0).then_some(at)))?)?;
    let h = host.clone();
    o.set("exit", Function::new(ctx.clone(), move || h.exit.set(true))?)?;
    o.set("utf8encode", Function::new(ctx.clone(), |ctx: Ctx<'js>, s: String| TypedArray::<u8>::new(ctx, s.into_bytes()))?)?;
    o.set("utf8decode", Function::new(ctx.clone(), |b: TypedArray<'js, u8>| {
        unsafe { b.as_bytes().map(|x| String::from_utf8_lossy(x).into_owned()) }.unwrap_or_default()
    })?)?;
    o.set("b64encode", Function::new(ctx.clone(), |b: TypedArray<'js, u8>| unsafe { b.as_bytes().map(plugins::base64) }.unwrap_or_default())?)?;
    o.set("b64decode", Function::new(ctx.clone(), |ctx: Ctx<'js>, s: String| -> rquickjs::Result<TypedArray<'js, u8>> {
        match unbase64(&s) {
            Some(b) => TypedArray::new(ctx, b),
            None => Err(Exception::throw_message(&ctx, "atob: это не base64")),
        }
    })?)?;
    o.set("random", Function::new(ctx.clone(), |ctx: Ctx<'js>, n: f64| {
        let mut b = vec![0u8; (n.max(0.0) as usize).min(65536)];
        let _ = getrandom::fill(&mut b);
        TypedArray::<u8>::new(ctx, b)
    })?)?;
    ctx.globals().set("__host", o)?;
    Ok(())
}

/// base64 (atob): пробелы пропускаются, = в конце можно не писать
fn unbase64(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    };
    let clean: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    let body = clean.strip_suffix(b"==").or_else(|| clean.strip_suffix(b"=")).unwrap_or(&clean);
    if body.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    for chunk in body.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= (val(c)? as u32) << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

/// Состояние из setState: картинка - data: URL до 256 КБ (путь в пакете становится им), цвет - #rrggbb
fn key_state(json: &str, dir: &Path) -> Result<Option<KeyState>, String> {
    if json == "null" {
        return Ok(None);
    }
    let mut s: KeyState = serde_json::from_str(json).map_err(|e| format!("не то состояние: {e}"))?;
    if let Some(img) = &s.image {
        s.image = Some(sys::state_image(dir, img)?);
    }
    if let Some(c) = &s.color {
        let ok = c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit());
        if !ok {
            return Err(format!("цвет {c} — нужен #rrggbb"));
        }
    }
    if let Some(t) = &s.title {
        s.title = Some(t.chars().take(200).collect()); // окно показывает 40 знаков; больше незачем гонять
    }
    Ok(Some(s))
}

/// Сколько пунктов в списке: больше окну не показать по-человечески
const MAX_ITEMS: usize = 5000;
/// Значок пункта списка файлом (API 2): самый большой файл, который читаем, - его всё равно уменьшат до thumb::ICON_PX
const MAX_ICON_FILE: u64 = 4 << 20;

/// Пункты списка для поля: value и label - строки, group - заголовок группы, fields - свои поля пункта (API 2).
/// Значок - как картинка состояния (data: или путь в пакете) или файлом, который плагину можно читать (API 2);
/// PNG уменьшается до thumb::ICON_PX. Одинаковые значки (у команд одного расширения) читаются один раз
fn list_items(json: &str, dir: &Path, access: &Access) -> Result<Vec<ListItem>, String> {
    let raw: Vec<Value> = serde_json::from_str(json).map_err(|e| format!("список: {e}"))?;
    if raw.len() > MAX_ITEMS {
        return Err(format!("в списке {} пунктов, можно не больше {MAX_ITEMS}", raw.len()));
    }
    let mut icons: std::collections::HashMap<String, Option<String>> = std::collections::HashMap::new();
    let mut out = vec![];
    for (i, v) in raw.into_iter().enumerate() {
        let at = format!("список, пункт {i}");
        let o = v.as_object().ok_or_else(|| format!("{at}: нужен объект {{ value, label }}"))?;
        let s = |k: &str| o.get(k).and_then(Value::as_str).map(str::to_string);
        let (Some(value), Some(label)) = (s("value"), s("label")) else {
            return Err(format!("{at}: нужны value и label (строки)"));
        };
        let mut fields = vec![];
        match o.get("fields") {
            None | Some(Value::Null) => {}
            Some(Value::Array(list)) => {
                if list.len() > plugins::MAX_ITEM_FIELDS {
                    return Err(format!("{at}: полей больше {}", plugins::MAX_ITEM_FIELDS));
                }
                for (j, f) in list.iter().enumerate() {
                    if let Some(f) = plugins::item_field(f, &format!("{at}.fields[{j}]"), access.os)? {
                        if fields.iter().any(|x: &plugins::PluginField| x.key == f.key) {
                            return Err(format!("{at}.fields[{j}]: поле «{}» уже есть", f.key));
                        }
                        fields.push(f);
                    }
                }
            }
            Some(_) => return Err(format!("{at}.fields: нужен список полей")),
        }
        let icon = s("icon").and_then(|ic| icons.entry(ic.clone()).or_insert_with(|| list_icon(&ic, dir, access)).clone());
        let group = s("group").map(|g| g.trim().to_string()).filter(|g| !g.is_empty());
        let keywords = s("keywords").filter(|k| !k.trim().is_empty());
        out.push(ListItem { value, label, hint: s("hint"), icon, group, keywords, fields });
    }
    Ok(out)
}

/// Значок пункта списка: data:, путь в пакете или файл, который плагину можно читать. Не вышло - без значка
fn list_icon(icon: &str, dir: &Path, access: &Access) -> Option<String> {
    let url = if Path::new(icon).is_absolute() {
        let path = access.path(icon, false).ok()?;
        let kind = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "svg" => "image/svg+xml",
            _ => return None,
        };
        if std::fs::metadata(&path).ok()?.len() > MAX_ICON_FILE {
            return None;
        }
        format!("data:{kind};base64,{}", plugins::base64(&std::fs::read(&path).ok()?))
    } else {
        sys::state_image(dir, icon).ok()?
    };
    Some(crate::thumb::small(url))
}

// ================================================ // ВЫЗОВЫ sd
/// Начать вызов: ответ придёт событием Ev::Op(id, …). Ответ функции - id
fn start_op(h: &Rc<Host>, name: &str, args: Value, bytes: Option<Vec<u8>>) -> u64 {
    let id = h.next_id();
    let reply = |r: Result<OpOut, SdErr>| drop(h.tx.send(Ev::Op(id, r)));
    match name {
        "do" => match do_actions(&h.access.borrow(), &args) {
            Ok(actions) => {
                h.pending_do.borrow_mut().insert(id);
                h.send(&FromHost::Do { id, run: args["run"].as_u64(), actions });
            }
            Err(e) => reply(Err(e)),
        },
        "storage" => reply(h.storage.borrow_mut().op(&args).map(OpOut::Json)),
        "fs" | "fetch" | "applescript" | "shell" | "secrets" | "oauth" => {
            let (access, tx, plugin, settings) = (h.access.borrow().clone(), h.tx.clone(), h.id.clone(), h.settings.clone());
            let name = name.to_string();
            let work = move || {
                let r = slow_op(&name, &access, &plugin, &settings, &args, bytes);
                let _ = tx.send(Ev::Op(id, r));
            };
            if thread::Builder::new().name("host-op".into()).spawn(work).is_err() {
                reply(Err(SdErr::failed("не хватило потоков")));
            }
        }
        _ => reply(Err(SdErr::failed(format!("нет такого вызова sd: {name}")))),
    }
    id
}

/// sd.do: разобрать действия и проверить разрешение каждого (как шаги шаблона)
fn do_actions(a: &Access, args: &Value) -> Result<Vec<crate::config::Action>, SdErr> {
    let list: Vec<crate::config::Action> =
        serde_json::from_value(args["actions"].clone()).map_err(|e| SdErr::failed(format!("sd.do: непонятное действие ({e})")))?;
    for act in &list {
        if matches!(act, crate::config::Action::Plugin { .. }) {
            return Err(SdErr::permission("sd.do: действие плагина внутри плагина"));
        }
        a.action(act)?;
    }
    Ok(list)
}

/// Вызовы, которые ждут систему: в своём потоке
fn slow_op(name: &str, a: &Access, plugin: &str, settings: &Map<String, Value>, args: &Value, bytes: Option<Vec<u8>>) -> Result<OpOut, SdErr> {
    let text = |k: &str| args[k].as_str().unwrap_or("").to_string();
    match name {
        "fs" => sys::fs_op(a, args),
        "fetch" => sys::fetch(a, args, bytes),
        "shell" => {
            a.shell()?;
            sys::shell(&text("command"), args["timeout"].as_u64())
        }
        "applescript" => {
            let (app, script) = (text("app"), text("script"));
            let program = a.applescript(&app, &script)?;
            plugins::run_applescript_coded(&app, &script, args["launch"].as_bool().unwrap_or(false), &program)
                .map(|s| OpOut::Json(Value::String(s)))
                .map_err(|(code, msg)| SdErr::new(code, msg))
        }
        "secrets" => {
            let key = text("key");
            if key.is_empty() || key.starts_with("oauth:") {
                return Err(SdErr::permission("sd.secrets: такого ключа быть не может"));
            }
            let r = match args["fn"].as_str().unwrap_or("") {
                "get" => crate::secrets::get(plugin, &key).map(|v| v.map_or(Value::Null, Value::String)),
                "set" => crate::secrets::set(plugin, &key, &text("value")).map(|_| Value::Null),
                "delete" => crate::secrets::delete(plugin, &key).map(|_| Value::Null),
                f => Err(format!("нет такого sd.secrets.{f}")),
            };
            r.map(OpOut::Json).map_err(SdErr::failed)
        }
        "oauth" => crate::oauth::token(plugin, &a.manifest, &text("key"), settings)
            .map(|t| OpOut::Json(t.map_or(Value::Null, Value::String)))
            .map_err(SdErr::failed),
        _ => Err(SdErr::failed(format!("нет такого вызова sd: {name}"))),
    }
}

/// Пути процесса плагина (sd.paths) для этой ОС
pub fn paths(data: &Path, plugin: &Path) -> Paths {
    let r = Roots::here();
    Paths {
        home: r.home.display().to_string(),
        app_data: r.app_data.display().to_string(),
        documents: r.documents.display().to_string(),
        data: data.display().to_string(),
        plugin: plugin.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip() {
        for s in ["", "a", "ab", "abc", "abcd", "привет, мир"] {
            assert_eq!(unbase64(&plugins::base64(s.as_bytes())).unwrap(), s.as_bytes());
        }
        assert_eq!(unbase64("aGk").unwrap(), b"hi");
        assert!(unbase64("a").is_none());
        assert!(unbase64("**").is_none());
    }
}

