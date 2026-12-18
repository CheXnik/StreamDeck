// ================================================ // ОКНО НА WINDOWS: ЕСТЬ, ТОЛЬКО КОГДА НУЖНО
// Окно с WebView2 - это 6 отдельных процессов, ~150 МБ памяти и ~300 МБ видеопамяти, а создать его заново - около
// полсекунды. Поэтому программа в трее живёт без окна, но старается, чтобы ждать его не приходилось:
//   - закрыли - окно ещё PARK_MAX лежит наготове и усыплено, потом уничтожается;
//   - навели мышь на значок в трее - окно готовится заранее, а лежащее наготове не уничтожается (warm); не открыли
//     за WARM_MAX - уничтожается.
// «Усыплено» - WebView2 сказано, что его не видно. Сам он этого не узнаёт: просто спрятанное окно рисовало 3D дальше,
// 165 кадров/с. Замеры - claude-docs/perf.md.
//
// Вместе с окном пропадает страница, поэтому при закрытии она сразу досылает несохранённое: событие closing → команда
// close_window (finish). А показывается окно, когда страница нарисована: команда window_ready (ready).
use crate::{diag, glass_win, main_window};
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, Webview, WebviewWindow, WebviewWindowBuilder};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, SetWindowPlacement, SW_HIDE, SW_SHOWMAXIMIZED, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
};

const PARK_MAX: Duration = Duration::from_secs(5); // закрытое окно лежит наготове: вдруг закрыли случайно
const WARM_MAX: Duration = Duration::from_secs(30); // приготовленное впрок, но не открытое
const PAGE_MAX: Duration = Duration::from_secs(2); // страница зависла и не отвечает - показать или закрыть окно без неё
const WAKE_MAX: Duration = Duration::from_millis(500); // то же для усыплённой: ей рисовать почти нечего
const BLUR_START: u32 = 30; // как BLUR_DEF в src/state/glass.ts

#[derive(Clone, Copy, PartialEq)]
enum Want {
    Hidden,
    Asked(Instant), // открывают: с какого момента ждут
    Shown,
}

struct State {
    want: Want,     // чего хочет человек
    creating: bool, // окно создаётся, страница ещё не нарисована
    parked: bool,   // страница усыплена
    dying: bool,    // окно уничтожается
    until: Option<Instant>, // до какого момента усыплённое окно лежит наготове
    step: u64, // номер последнего шага: таймер прошлого шага ничего не тронет
}

static STATE: Mutex<State> = Mutex::new(State { want: Want::Hidden, creating: false, parked: false, dying: false, until: None, step: 0 });
static PLACE: Mutex<Option<Place>> = Mutex::new(None); // где стояло окно
static KEEP: Mutex<String> = Mutex::new(String::new()); // что страница просила сохранить до следующего открытия (история отмены)

struct Place {
    at: WINDOWPLACEMENT,
    maximized: bool,
}

// Под замком - только решить, что делать. Окно трогать, уже отпустив: его вызовы ждут главный поток, а он может ждать замок
fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap()
}

impl State {
    fn next(&mut self) -> u64 {
        self.step += 1;
        self.step
    }
}

/// Через delay сделать f, если с шага step ничего не произошло
fn after(app: &AppHandle, delay: Duration, step: u64, f: fn(&AppHandle)) {
    let app = app.clone();
    thread::spawn(move || {
        thread::sleep(delay);
        if state().step == step {
            f(&app);
        }
    });
}

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

// Не путать с окном: прячет и показывает страницу, то есть усыпляет и будит её
fn page(w: &WebviewWindow) -> &Webview {
    w.as_ref()
}

/// Страница загружена и слышит события: окно есть и не создаётся заново
pub fn loaded(app: &AppHandle) -> bool {
    let some = window(app).is_some();
    let s = state();
    some && !s.creating && !s.dying
}

/// Открыть окно: показать, разбудить или создать
pub fn open(app: &AppHandle) {
    let w = window(app);
    let mut s = state();
    if s.want == Want::Hidden {
        s.want = Want::Asked(Instant::now());
    }
    match w {
        _ if s.creating || s.dying => {} // готовится - покажет ready(); уничтожается - создаст заново destroyed()
        None => {
            s.creating = true;
            drop(s);
            create(app);
        }
        Some(w) if s.parked => {
            s.parked = false;
            let step = s.next();
            drop(s);
            let _ = page(&w).show(); // страница дорисует, что пропустила, и позовёт ready()
            after(app, WAKE_MAX, step, ready);
        }
        Some(w) => {
            drop(s);
            show(&w);
        }
    }
}

/// Мышь на значке в трее - скорее всего, сейчас откроют: приготовить окно заранее, не показывая. Уже лежит наготове -
/// не дать уничтожить его, пока человек идёт к «Открыть». Зовётся на каждое движение мыши: продлевать изредка
pub fn warm(app: &AppHandle) {
    let none = window(app).is_none();
    let now = Instant::now();
    let mut s = state();
    if s.creating || s.dying {
        return;
    }
    if none {
        s.creating = true;
        drop(s);
        create(app);
    } else if s.parked && s.until.is_some_and(|t| t < now + WARM_MAX / 2) {
        s.until = Some(now + WARM_MAX);
        let step = s.next();
        drop(s);
        after(app, WARM_MAX, step, destroy);
    }
}

// Из своего потока: в обработчике события (трей, второй запуск) создание окна с WebView2 зависает
fn create(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        let step = state().next();
        if let Err(e) = build(&app) {
            diag::error("app", format!("window was not created: {e}"));
            let mut s = state();
            (s.creating, s.want) = (false, Want::Hidden);
            return;
        }
        after(&app, PAGE_MAX, step, |app| {
            diag::warn("app", "the page was not drawn in time: window shown as is");
            KEEP.lock().unwrap().clear(); // вдруг она сломалась на этом - в следующий раз откроется с чистого листа
            ready(app);
        });
    });
}

fn build(app: &AppHandle) -> tauri::Result<()> {
    let Some(config) = main_window(app) else { return Ok(()) };
    // прошлое окно уже уничтожено, но Tauri мог ещё не забыть его имя
    for _ in 0..100 {
        if window(app).is_none() {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    // без рамки: над стеклом системная шапка лежала бы глухой полосой. Здесь, а не в tauri.conf.json - он один на все
    // системы. Тень, скруглённые углы и растягивание за края остаются (tao, undecorated shadow)
    let w = WebviewWindowBuilder::from_config(app, config)?.decorations(false).build()?;
    let handle = app.clone();
    app.run_on_main_thread(move || {
        glass(&handle);
        restore_place(&w);
    })
}

/// Страница нарисована: окно ждут - показать, готовили впрок - усыпить
pub fn ready(app: &AppHandle) {
    let Some(w) = window(app) else { return };
    let mut s = state();
    let created = std::mem::replace(&mut s.creating, false);
    match s.want {
        Want::Asked(_) => {
            drop(s);
            show(&w);
        }
        // усыпить не сразу: дать 3D догрузиться, спящей странице оно собиралось бы намного дольше
        Want::Hidden if created => {
            let step = s.next();
            drop(s);
            diag::info("app", "window prepared in advance");
            after(app, PAGE_MAX, step, |app| park(app, WARM_MAX));
        }
        _ => {}
    }
}

fn show(w: &WebviewWindow) {
    let mut s = state();
    if let Want::Asked(since) = s.want {
        diag::info("app", format!("window opened in {} ms", since.elapsed().as_millis()));
    }
    s.want = Want::Shown;
    s.next(); // таймеры закрытия и показа больше не нужны
    drop(s);
    let _ = w.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
}

/// Окно закрывают: спрятать сразу и дать странице дослать своё
pub fn closing(window: &tauri::Window) {
    if let Ok(hwnd) = window.hwnd() {
        remember_place(HWND(hwnd.0));
    }
    let _ = window.hide();
    let mut s = state();
    s.want = Want::Hidden;
    let step = s.next();
    drop(s);
    let _ = window.emit("closing", ());
    after(window.app_handle(), PAGE_MAX, step, |app| {
        diag::warn("app", "the page did not answer in time: window closed without it");
        destroy(app);
    });
}

/// Страница всё дослала. keep - что отдать ей, когда окно создастся заново
pub fn finish(app: &AppHandle, keep: String) {
    *KEEP.lock().unwrap() = keep;
    park(app, PARK_MAX);
}

// Усыпить спрятанное окно, а через max - уничтожить. Открыли раньше - open() разбудит
fn park(app: &AppHandle, max: Duration) {
    let Some(w) = window(app) else { return };
    let mut s = state();
    if s.want != Want::Hidden || s.dying {
        return;
    }
    s.parked = true;
    s.until = Some(Instant::now() + max);
    let step = s.next();
    drop(s);
    let _ = page(&w).hide();
    diag::info("app", format!("window kept ready for {} s", max.as_secs()));
    after(app, max, step, destroy);
}

fn destroy(app: &AppHandle) {
    let Some(w) = window(app) else { return };
    let mut s = state();
    if s.want != Want::Hidden || s.dying {
        return;
    }
    (s.dying, s.parked) = (true, false);
    s.next();
    drop(s);
    let _ = w.destroy();
}

/// Окна больше нет
pub fn destroyed(app: &AppHandle) {
    glass_win::stop();
    diag::info("app", "window destroyed");
    let mut s = state();
    let again = s.dying && s.want != Want::Hidden; // открыли в тот самый миг, когда оно уничтожалось
    (s.dying, s.parked, s.creating) = (false, false, again);
    s.next();
    if again {
        drop(s);
        create(app);
    } else {
        s.want = Want::Hidden;
    }
}

pub fn kept() -> String {
    KEEP.lock().unwrap().clone()
}

/// Слой стекла для окна (нет - создать) и что сказать странице: см. glass_win::state. Только с главного потока.
/// Страница может спросить раньше, чем create() дойдёт до слоя, - тогда он создаётся здесь
pub fn glass(app: &AppHandle) -> &'static str {
    if !main_window(app).is_some_and(|w| w.transparent) {
        return "";
    }
    let Some(hwnd) = app.get_webview_window("main").and_then(|w| w.hwnd().ok()) else { return "" };
    let handle = app.clone();
    let on_change = move |state| {
        diag::info("app", format!("windows transparency effects changed: glass is {state}"));
        let _ = handle.emit("glass", state);
    };
    if let Err(e) = glass_win::start(HWND(hwnd.0), BLUR_START, on_change) {
        diag::warn("app", format!("window glass is not available: {e}"));
    }
    glass_win::state()
}

// ---------- место окна: новое открывается там же и того же размера ----------
fn remember_place(hwnd: HWND) {
    let mut at = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    if unsafe { GetWindowPlacement(hwnd, &mut at) }.is_ok() {
        // закрыли свёрнутое, а до того оно было во весь экран, - это видно только по флагу
        let maximized = at.showCmd == SW_SHOWMAXIMIZED.0 as u32 || at.flags.contains(WPF_RESTORETOMAXIMIZED);
        *PLACE.lock().unwrap() = Some(Place { at, maximized });
    }
}

fn restore_place(w: &WebviewWindow) {
    let (Ok(hwnd), Some(place)) = (w.hwnd(), &*PLACE.lock().unwrap()) else { return };
    let at = WINDOWPLACEMENT { showCmd: SW_HIDE.0 as u32, ..place.at }; // покажет show()
    let _ = unsafe { SetWindowPlacement(HWND(hwnd.0), &at) };
    if place.maximized {
        let _ = w.maximize();
    }
}
