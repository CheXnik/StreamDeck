// ================================================ // ДЕЙСТВИЯ
// Выполняются по очереди в своём потоке: пауза в макросе или зависшая программа не задерживают
// связь с платой (пинг) и окно. Команды и ссылки запускаются и не ждутся - ждёт их отдельный поток,
// только чтобы сказать в журнал, если команда завершилась с ошибкой.
//
// Удержание действует, пока кнопку держат: сочетания клавиш зажаты, светодиоды горят. Отпустили кнопку -
// клавиши отпускаются, светодиоды гаснут (лента возвращается как была). Остальное (текст, ссылки, команды,
// медиа, язык) выполняется один раз, когда началось удержание.
//
// Автоповтор (галочка «Повторять, пока держат» у сочетания в удержании): пока кнопку держат, последняя клавиша
// сочетания нажимается снова и снова, как у настоящей клавиатуры. Сама система программные нажатия не повторяет,
// а Claude Code в терминале узнаёт удержание (диктовка в режиме hold) только по повторам: без них он через
// пару секунд решает, что клавишу отпустили. По умолчанию выключено - Discord, игры и OBS видят зажатую клавишу и так.
//
// Плата подключена к компьютеру как Bluetooth-клавиатура - сочетания нажимает она (команда kb), иначе программа (enigo).
// Зачем: Discord читает клавиши прямо с клавиатур (IOHIDManager) и программных нажатий не видит вовсе - ни так, ни иначе.
// Нажатия платы для компьютера - настоящая клавиатура: их видят все программы.
// Кроме сочетаний с автоповтором: их всегда нажимает программа со своими повторами. Диктовка Claude Code через плату
// обрывалась через ~2 с, а программой шла, пока держат (Ghostty, macOS). Причина нашлась потом по журналу платы: плата
// сама отпускала клавиши, ошибочно решив, что программа пропала (ошибка millis() | 1, исправлена в firmware/src/Stamp.h).
// Программой оставлено: повторы под нашим контролем, и так проверено.
//
// «Claude Code» в удержании: терминал с Claude открывается сразу, а клавиша диктовки зажимается, когда Claude запустится
// (claude.rs). Ждёт этого главный цикл потока между заданиями, а не само действие: иначе отпускание кнопки стояло бы
// в очереди за ожиданием, и запись включилась бы уже после того, как кнопку отпустили.
//
// Действие плагина: шаблон выполняется здесь же шагами, код - в процессе плагина (plugin_host.rs). Поток ждёт его run
// и тем временем выполняет его sd.do - как часть списка кнопки. В удержании run может вернуть функцию: на отпускание
// кнопки (end_hold) поток зовёт её (end).
use crate::claude::{self, Poll};
use crate::diag;
use crate::config::{color, Action, KeyMode, LedMode, Media, MusicLook, ShotTo};
use crate::deck::DeckMsg;
use crate::hotkey::{self, Combo, KeyName, Mod};
use crate::lang;
use crate::plugin_host::Hosts;
use crate::plugins::{self, Plan, Step};
use crate::raycast;
use crate::session::Look;
use crate::state::{Hub, Level};
use crate::{shot, snip, sound};
use enigo::{Direction, Enigo, Key, Keyboard, NewConError, Settings};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const MAX_DELAY_MS: u32 = 10_000; // пауза в макросе - не дольше

#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub actions: Vec<Action>,
    pub what: String, // откуда (для журнала): "Кнопка 2 · Медиа: нажатие"
    pub hold: Hold,
    pub at: At,       // кнопка, страница и событие - коду плагина (ctx.key, ctx.page, ctx.trigger)
    pub reply: Reply, // кому сказать, что выполнено (sd.do вне run)
}

/// Какой список кнопки выполняется (PLUGINS.md: press, tap, hold, release)
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Trigger {
    #[default]
    Press,
    Tap,
    Hold,
    Release,
}

/// Где нажали: кнопка 1..6 (0 - «Проверить» в окне), страница с 1, список
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct At {
    pub key: u8,
    pub page: u8,
    pub trigger: Trigger,
}

/// Ответ о выполнении задания: Ok или первая ошибка. Задания сравниваются без него (тесты Session)
#[derive(Debug, Clone, Default)]
pub struct Reply(Option<Sender<Result<(), String>>>);

impl Reply {
    pub fn to(tx: Sender<Result<(), String>>) -> Reply {
        Reply(Some(tx))
    }
    pub fn send(&self, r: Result<(), String>) {
        if let Some(tx) = &self.0 {
            let _ = tx.send(r);
        }
    }
}

impl PartialEq for Reply {
    fn eq(&self, _: &Reply) -> bool {
        true
    }
}

/// Удержание кнопки k (1..6; 0 - «Проверить» в окне)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hold {
    #[default]
    No,        // обычные действия: выполнить, и всё
    Start(u8), // удержание началось: сочетания зажать, светодиоды зажечь - до End с той же кнопкой
    End(u8),   // кнопку отпустили: отпустить и погасить то, что включило удержание
}

/// Выполнить на главном потоке программы. Некоторые функции macOS работают только там (язык ввода).
/// false - программа закрывается
pub type MainThread = Arc<dyn Fn(Box<dyn FnOnce() + Send>) -> bool + Send + Sync>;

pub fn spawn(hub: Hub, deck: Sender<DeckMsg>, main: MainThread, shots: shot::Env, hosts: Hosts) -> Sender<Job> {
    let (tx, rx) = mpsc::channel::<Job>();
    thread::Builder::new()
        .name("actions".into())
        .spawn(move || {
            let mut r = Runner {
                keyboard: KeyboardSlot::default(),
                board: BoardKeys::default(),
                hub,
                deck,
                main,
                shots,
                held: vec![],
                repeat: Repeat::default(),
                dictation: vec![],
                hosts,
                at: At::default(),
                held_runs: vec![],
            };
            loop {
                // пока есть что повторять или ждём запуска Claude Code - ждём задание не дольше, чем до следующего дела
                let job = match r.wait(Instant::now()) {
                    None => match rx.recv() {
                        Ok(job) => job,
                        Err(_) => break,
                    },
                    Some(wait) => match rx.recv_timeout(wait) {
                        Ok(job) => job,
                        Err(RecvTimeoutError::Timeout) => {
                            r.tick();
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    },
                };
                let hold = match job.hold {
                    Hold::End(k) => {
                        diag::debug("hold", format!("key {k} released"));
                        r.end_hold(k);
                        job.reply.send(Ok(()));
                        continue;
                    }
                    Hold::Start(k) => Some(k),
                    Hold::No => None,
                };
                r.at = job.at;
                let mut done = Ok(());
                for a in &job.actions {
                    diag::debug("action", format!("run {a:?}"));
                    if let Err(e) = r.run(a, hold) {
                        diag::error("action", format!("{a:?} failed: {e}"));
                        r.hub.log(Level::Error, format!("{} — {}: {e}", job.what, a.describe()));
                        done = Err(format!("{}: {e}", a.describe()));
                        break; // макрос дальше не выполняем: следующие шаги могли зависеть от этого
                    }
                }
                job.reply.send(done);
            }
        })
        .expect("не удалось запустить поток действий");
    tx
}

struct Runner {
    keyboard: KeyboardSlot,
    board: BoardKeys, // что зажато на плате-клавиатуре
    hub: Hub,
    deck: Sender<DeckMsg>,
    main: MainThread,
    shots: shot::Env,
    held: Vec<Held>, // сочетания, зажатые удержанием, по порядку нажатия
    repeat: Repeat,  // когда повторять зажатое с автоповтором
    dictation: Vec<Dictation>, // кнопки с «Claude Code», которые держат, а Claude ещё запускается
    hosts: Hosts,              // процессы плагинов с кодом
    at: At,                    // где нажали: для кода плагинов
    held_runs: Vec<(u8, String, u64)>, // run плагинов в удержании: кнопка, плагин, номер run - на отпускание end
}

/// Звук скриншота, если он выбран
fn click(hub: &Hub) {
    let sound = hub.config().screenshots.sound.trim().to_string();
    if !sound.is_empty() {
        if let Err(e) = sound::play(&expand_home(&sound)) {
            hub.log(Level::Warn, format!("Звук скриншота: {e}"));
        }
    }
}

/// Снимок - в папку и/или в буфер обмена, итог - в журнал. Кодировать PNG долго: зовётся не из потока действий
fn deliver(hub: &Hub, env: &shot::Env, m: &shot::Monitor, snap: shot::Shot, to: ShotTo, at: shot::Stamp) {
    let cfg = hub.config().screenshots.clone();
    let dir = match cfg.folder.trim() {
        "" => env.default_folder.clone(),
        f => PathBuf::from(expand_home(f)),
    };
    match shot::deliver(m, snap, to, &cfg, &dir, env, at) {
        Ok(done) => hub.log(Level::Info, format!("Скриншот: {} → {done}", m.title())),
        Err(e) => hub.log(Level::Error, format!("Скриншот: {} — {e}", m.title())),
    }
}

/// Светомузыка после действия «Светомузыка»: on - включена ли сейчас. None - выключена
fn music_after(mode: LedMode, on: bool, look: MusicLook) -> Option<MusicLook> {
    match mode {
        LedMode::On => Some(look),
        LedMode::Off => None,
        LedMode::Toggle => (!on).then_some(look),
    }
}

/// Сочетание, зажатое удержанием кнопки
#[derive(Debug, Clone, PartialEq)]
struct Held {
    key: u8, // кнопка
    combo: Combo,
    repeat: bool, // повторять, пока держат
    board: bool,  // зажато на плате-клавиатуре: там и отпускать
}

/// Удержание с «Claude Code»: ждём, когда Claude запустится, чтобы зажать его клавишу диктовки
#[derive(Debug)]
struct Dictation {
    key: u8,      // кнопка
    combo: Combo, // клавиша диктовки
    wait: claude::Waiter,
}

impl Runner {
    /// hold: Some(кнопка) - действие из удержания этой кнопки
    fn run(&mut self, a: &Action, hold: Option<u8>) -> Result<(), String> {
        match a {
            Action::Hotkey { keys, mode, repeat } => {
                let combo = hotkey::parse(&straight_quotes(keys))?;
                let board = self.hub.status().bt;
                match (hold, mode) {
                    (Some(k), KeyMode::Tap | KeyMode::Down) => self.hold_keys(k, combo, *repeat),
                    // «Отпустить» - там же, где зажали «Зажать»: плату могли подключить или отключить между ними
                    (_, KeyMode::Up) => {
                        let on_board = hotkey::hid(&combo).is_ok_and(|(m, k)| self.board.holds(m, k));
                        self.keys(&combo, KeyMode::Up, on_board)
                    }
                    _ => self.keys(&combo, *mode, board),
                }
            }
            Action::Text { text } => self.keyboard.get(&self.hub)?.text(text).map_err(|e| format!("не удалось напечатать: {e}")),
            Action::Media { key } => {
                self.keyboard.get(&self.hub)?.key(media_key(*key), Direction::Click).map_err(|e| format!("не удалось нажать: {e}"))
            }
            Action::Open { target } => {
                let target = straight_quotes(target);
                if target.trim().is_empty() {
                    return Err("не задано, что открыть".into());
                }
                open(target.trim(), &self.hub, a.describe())
            }
            Action::Run { command } => {
                let command = straight_quotes(command);
                if command.trim().is_empty() {
                    return Err("команда не задана".into());
                }
                start(shell(&command), &self.hub, a.describe())
            }
            Action::Page { to } => {
                let _ = self.deck.send(DeckMsg::Page(to.clone()));
                Ok(())
            }
            Action::Led { led, mode, color: c1, color2, pattern, ms } => {
                let look = Look { c1: color(c1), c2: color(color2), pat: *pattern as u8, ms: (*ms).clamp(50, 10_000) };
                let msg = match hold {
                    // удержание: горит, пока держат кнопку («Погасить» - тёмный, пока держат)
                    Some(key) => DeckMsg::HoldLed { key, led: *led, look: if *mode == LedMode::Off { Look::solid(0) } else { look } },
                    None => DeckMsg::Led { led: *led, look, mode: *mode },
                };
                let _ = self.deck.send(msg);
                Ok(())
            }
            Action::LedsAuto => {
                let _ = self.deck.send(DeckMsg::ClearIndicators);
                Ok(())
            }
            // светомузыку рисует поток music (music.rs): он видит это состояние на следующем кадре
            Action::Music { mode, style, rainbow, color, gain } => {
                let look = MusicLook { style: *style, rainbow: *rainbow, color: color.clone(), gain: (*gain).min(100) };
                let now = music_after(*mode, self.hub.music().is_some(), look);
                self.hub.log(Level::Info, if now.is_some() { "Светомузыка включена" } else { "Светомузыка выключена" });
                self.hub.set_music(now);
                Ok(())
            }
            Action::Lang { to } => {
                let name = self.on_main({
                    let to = to.trim().to_string();
                    move || lang::select(&to)
                })??;
                self.hub.log(Level::Info, format!("Язык ввода: {name}"));
                Ok(())
            }
            Action::Delay { ms } => {
                self.pause(Duration::from_millis((*ms).min(MAX_DELAY_MS) as u64));
                Ok(())
            }
            Action::Screenshot { to, area: true, .. } => self.area(*to),
            Action::Screenshot { monitor, to, area: false } => self.screenshot(monitor, *to),
            Action::Raycast { link, title } => {
                let link = raycast::link(&straight_quotes(link))?;
                let what = format!("команда Raycast «{}»", if title.trim().is_empty() { &link } else { title.trim() });
                let mark = raycast::Mark::now(); // до запуска: потом в журнале Raycast читаем только новое
                // -g: Raycast не выходит вперёд, фокус остаётся у окна, с которым работает команда; своё окно он покажет сам
                #[cfg(target_os = "macos")]
                {
                    let mut c = Command::new("open");
                    c.arg("-g").arg(&link);
                    start(c, &self.hub, what)?;
                }
                #[cfg(not(target_os = "macos"))]
                open(&link, &self.hub, what)?;
                raycast::watch(mark, link, title.trim().to_string(), &self.hub);
                Ok(())
            }
            Action::Claude { folder, terminal, voice, key } => {
                let folder = straight_quotes(folder);
                if folder.trim().is_empty() {
                    return Err("не выбрана папка".into());
                }
                let dir = PathBuf::from(expand_home(folder.trim()));
                if !dir.is_dir() {
                    return Err(format!("нет такой папки: {}", dir.display()));
                }
                // клавишу диктовки - до запуска: ошибка в ней видна сразу, а не когда Claude уже открылся
                let combo = match (hold, voice) {
                    (Some(_), true) => Some(hotkey::parse(match straight_quotes(key).trim() {
                        "" => "space",
                        k => k,
                    })?),
                    _ => None,
                };
                let since = claude::now_ms();
                diag::info("claude", format!("opening a terminal ({terminal:?}) with claude in {}", dir.display()));
                claude::launch(&dir, *terminal, &self.hub)?;
                if let (Some(k), Some(combo)) = (hold, combo) {
                    self.dictation.retain(|d| d.key != k);
                    self.dictation.push(Dictation { key: k, combo, wait: claude::Waiter::new(&dir, since, Instant::now()) });
                }
                Ok(())
            }
            // плагин: его шаблон для этой ОС - здесь же, шаг за шагом, как часть списка кнопки (в удержании - с удержанием).
            // Значения подставлены и разрешения проверены в plugins::plan; ошибка шага останавливает весь список
            Action::Plugin { plugin, action, uid, settings, .. } => {
                let steps = match plugins::plan(&self.hub.config(), plugin, action, settings)? {
                    Plan::Steps(s) => s,
                    Plan::Code => return self.plugin_code(plugin, action, uid, settings, hold),
                };
                let many = steps.len() > 1;
                for step in &steps {
                    diag::debug("action", format!("plugin {plugin}/{action}: {step:?}"));
                    let done = match step {
                        Step::Builtin(a) => self.run(a, hold),
                        Step::AppleScript { app, script, launch, program } => plugins::run_applescript(app, script, *launch, program).map(drop),
                    };
                    done.map_err(|e| if many { format!("{}: {e}", step.describe()) } else { e })?;
                }
                Ok(())
            }
        }
    }

    /// Действие плагина кодом: run в его процессе, а его sd.do - здесь же, по порядку, как часть списка кнопки
    fn plugin_code(&mut self, plugin: &str, action: &str, uid: &str, settings: &serde_json::Map<String, serde_json::Value>, hold: Option<u8>) -> Result<(), String> {
        let (hosts, at) = (self.hosts.clone(), self.at);
        let held = {
            let mut exec = |list: Vec<Action>| list.iter().try_for_each(|a| self.run(a, hold));
            hosts.run(plugin, action, uid, settings, at, &mut exec)?
        };
        if let (Some(k), Some(run)) = (hold, held) {
            self.held_runs.push((k, plugin.to_string(), run));
        }
        Ok(())
    }

    /// Зажать сочетание удержанием кнопки k: отпустит end_hold. С повтором - первый повтор с задержкой, как у клавиатуры
    fn hold_keys(&mut self, k: u8, combo: Combo, repeat: bool) -> Result<(), String> {
        let board = on_board(self.hub.status().bt, repeat);
        diag::debug("hold", format!("key {k}: holding {combo:?} via {}{}", if board { "board" } else { "program" }, if repeat { ", repeating" } else { "" }));
        self.keys(&combo, KeyMode::Down, board)?;
        if repeat {
            self.repeat.start(Instant::now());
        }
        self.held.push(Held { key: k, combo, repeat, board });
        Ok(())
    }

    /// Сколько можно ждать следующее задание: до повтора зажатого или до проверки, запустился ли Claude Code.
    /// None - сколько угодно
    fn wait(&self, now: Instant) -> Option<Duration> {
        let claude = self.dictation.iter().map(|d| d.wait.wait(now)).min();
        match (self.repeat.wait(now), claude) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Дела между заданиями: повторить зажатое, проверить, не запустился ли Claude Code
    fn tick(&mut self) {
        self.repeat_held();
        self.poll_dictation();
    }

    /// Кнопку с «Claude Code» держат, и Claude запустился - зажать его клавишу диктовки, пока держат.
    /// Повторять её нужно всегда: Claude Code узнаёт удержание по повторам (поэтому и нажимает её программа, не плата)
    fn poll_dictation(&mut self) {
        let now = Instant::now();
        let mut i = 0;
        while i < self.dictation.len() {
            let poll = self.dictation[i].wait.poll(now, claude::started);
            if poll == Poll::Wait {
                i += 1;
                continue;
            }
            let Dictation { key: k, combo, .. } = self.dictation.remove(i);
            if poll == Poll::TimedOut {
                diag::warn("claude", format!("key {k}: Claude Code did not start in {} s, no dictation", claude::WAIT.as_secs()));
                self.hub.log(Level::Warn, format!(
                    "Кнопка {k}: Claude Code не запустился за {} с — голосовой ввод не включён. \
                     Если терминал спрашивает, доверять ли папке, — ответь там",
                    claude::WAIT.as_secs()
                ));
                continue;
            }
            diag::info("claude", format!("key {k}: Claude Code is ready, holding the voice key"));
            match self.hold_keys(k, combo, true) {
                Ok(()) => self.hub.log(Level::Info, format!("Кнопка {k}: Claude Code готов — говори, пока держишь кнопку")),
                Err(e) => self.hub.log(Level::Error, format!("Кнопка {k}: голосовой ввод Claude Code не включился: {e}")),
            }
        }
    }

    /// Снять монитор здесь (это быстро), щёлкнуть звуком, а PNG и буфер обмена - в своём потоке
    fn screenshot(&self, monitor: &str, to: ShotTo) -> Result<(), String> {
        let at = shot::now();
        let (m, snap) = shot::capture(monitor)?;
        let (hub, env) = (self.hub.clone(), self.shots.clone());
        click(&hub);
        thread::spawn(move || deliver(&hub, &env, &m, snap, to, at));
        Ok(())
    }

    /// Выделить область и пометить: окна живут в своём потоке, кнопки тем временем работают
    fn area(&self, to: ShotTo) -> Result<(), String> {
        let (hub, env) = (self.hub.clone(), self.shots.clone());
        let (hub2, hub3, env2) = (hub.clone(), hub.clone(), env.clone());
        snip::open(snip::Ask {
            to,
            copy: Box::new(move |f| {
                let r = (env2.clipboard)(f);
                if let Err(e) = &r {
                    hub2.log(Level::Error, format!("Скриншот: не удалось положить в буфер обмена: {e}"));
                }
                r.is_ok()
            }),
            done: Box::new(move |m, f, to| {
                click(&hub);
                match to {
                    Some(to) => deliver(&hub, &env, &m, shot::Shot::Sdr(f), to, shot::now()),
                    None => hub.log(Level::Info, format!("Скриншот: {} → буфер обмена", m.title())),
                }
            }),
            fail: Box::new(move |e| hub3.log(Level::Error, format!("Скриншот: {e}"))),
        })
    }

    /// Кнопку k отпустили: отпустить её сочетания (в обратном порядке) и погасить её светодиоды
    fn end_hold(&mut self, k: u8) {
        // Claude Code ещё запускается, а кнопку уже отпустили: диктовку не включаем, сам Claude остаётся открытым
        let waiting = self.dictation.len();
        self.dictation.retain(|d| d.key != k);
        if self.dictation.len() < waiting {
            diag::info("claude", format!("key {k} released before Claude Code started, no dictation"));
            self.hub.log(Level::Info, format!("Кнопка {k}: отпущена раньше, чем запустился Claude Code, — голосовой ввод не включён"));
        }
        // функции, которые вернули run плагинов в удержании: их sd.do - здесь же, ещё с удержанием этой кнопки
        let (runs, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.held_runs).into_iter().partition(|(key, ..)| *key == k);
        self.held_runs = rest;
        for (_, plugin, run) in runs {
            let hosts = self.hosts.clone();
            let mut exec = |list: Vec<Action>| list.iter().try_for_each(|a| self.run(a, Some(k)));
            if let Err(e) = hosts.end(&plugin, run, &mut exec) {
                self.hub.log(Level::Error, format!("Кнопка {k}: {} — конец удержания: {e}", plugins::name(&plugin)));
            }
        }
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.held).into_iter().partition(|h| h.key == k);
        self.held = rest;
        // отпустили последнее с повтором - повторять больше нечего
        if repeating(&self.held).is_none() {
            self.repeat.stop();
        }
        if !mine.is_empty() {
            let released = mine.iter().rev().try_for_each(|h| self.keys(&h.combo, KeyMode::Up, h.board));
            if let Err(e) = released {
                self.hub.log(Level::Error, format!("Кнопка {k}: не удалось отпустить клавиши удержания: {e}"));
            }
        }
        let _ = self.deck.send(DeckMsg::HoldEnd(k));
    }

    /// Пора - повторить зажатое с автоповтором (последнее по времени, как клавиатура повторяет последнюю нажатую клавишу)
    fn repeat_held(&mut self) {
        if !self.repeat.due(Instant::now()) {
            return;
        }
        let Some(h) = repeating(&self.held) else {
            self.repeat.stop();
            return;
        };
        let (k, combo) = (h.key, h.combo.clone());
        let pressed = self.keyboard.get(&self.hub).and_then(|e| {
            let key = repeat_key(&combo)?;
            key.map_or(Ok(()), |key| e.key(key, Direction::Press).map_err(|e| format!("не удалось нажать: {e}")))
        });
        if let Err(e) = pressed {
            diag::error("hold", format!("key {k}: auto-repeat stopped: {e}"));
            // не повторяем ошибку в журнал 30 раз в секунду: повторы этой кнопки до её отпускания выключаются
            self.hub.log(Level::Error, format!("Кнопка {k}: автоповтор остановлен: {e}"));
            for h in self.held.iter_mut().filter(|h| h.key == k) {
                h.repeat = false;
            }
            if repeating(&self.held).is_none() {
                self.repeat.stop();
            }
        }
    }

    /// Пауза в макросе. Зажатое с автоповтором всё это время повторяется (иначе Claude Code решил бы, что клавишу
    /// отпустили), и запуск Claude Code тоже отслеживается
    fn pause(&mut self, d: Duration) {
        let end = Instant::now() + d;
        loop {
            let now = Instant::now();
            if now >= end {
                return;
            }
            let left = end - now;
            thread::sleep(self.wait(now).map_or(left, |w| w.min(left)));
            self.tick();
        }
    }

    /// Нажать сочетание: на плате-клавиатуре (board) или программно
    fn keys(&mut self, c: &Combo, mode: KeyMode, board: bool) -> Result<(), String> {
        if !board {
            return press(self.keyboard.get(&self.hub)?, c, mode);
        }
        let (mods, key) = hotkey::hid(c)?;
        let reports = match mode {
            KeyMode::Down => self.board.down(mods, key),
            KeyMode::Up => self.board.up(mods, key),
            KeyMode::Tap => {
                let pressed = self.board.down(mods, key);
                self.send_board(pressed);
                thread::sleep(TAP_HOLD);
                self.board.up(mods, key)
            }
        };
        self.send_board(reports);
        Ok(())
    }

    fn send_board(&self, reports: Vec<Report>) {
        for (mods, keys) in reports {
            let _ = self.deck.send(DeckMsg::Keyboard { mods, keys });
        }
    }

    fn on_main<T: Send + 'static>(&self, f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
        let (tx, rx) = mpsc::channel();
        if !(self.main)(Box::new(move || {
            let _ = tx.send(f());
        })) {
            return Err("программа закрывается".into());
        }
        rx.recv_timeout(Duration::from_secs(3)).map_err(|_| "macOS не ответила".to_string())
    }
}

/// macOS сама меняет "кавычки" на «типографские» при вводе. Оболочке нужны прямые: `say “привет"` - ошибка
pub fn straight_quotes(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '“' | '”' | '„' | '«' | '»' => '"',
            '‘' | '’' | '‚' => '\'',
            c => c,
        })
        .collect()
}


// ================================================ // КЛАВИАТУРА
// Разрешение macOS «Универсальный доступ». Системный запрос показывается не чаще раза за запуск:
// раньше он всплывал на каждое нажатие. Дали разрешение - следующее нажатие уже сработает, без перезапуска
#[derive(Default)]
struct KeyboardSlot {
    enigo: Option<Enigo>,
    asked: bool, // системный запрос уже показывали
}

impl KeyboardSlot {
    fn get(&mut self, hub: &Hub) -> Result<&mut Enigo, String> {
        if self.enigo.is_none() {
            let settings = Settings { open_prompt_to_get_permissions: !self.asked, ..Default::default() };
            self.asked = true;
            match Enigo::new(&settings) {
                Ok(e) => self.enigo = Some(e),
                Err(NewConError::NoPermission) => {
                    hub.update_status(|s| s.keyboard = false);
                    return Err(NO_PERMISSION.into());
                }
                Err(e) => return Err(format!("нет доступа к клавиатуре: {e}")),
            }
            hub.update_status(|s| s.keyboard = true);
        }
        Ok(self.enigo.as_mut().expect("только что создан"))
    }
}

const NO_PERMISSION: &str = "нет разрешения нажимать клавиши. Системные настройки → Конфиденциальность и безопасность → \
    Универсальный доступ: включи StreamDeck (при запуске из терминала - сам терминал)";

/// Есть ли разрешение нажимать клавиши - без системного запроса
#[cfg(target_os = "macos")]
pub fn keyboard_allowed() -> bool {
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> u8; // Boolean
    }
    unsafe { AXIsProcessTrusted() != 0 }
}

#[cfg(not(target_os = "macos"))]
pub fn keyboard_allowed() -> bool {
    true
}

/// Системные сочетания macOS (⌘⇧5, ⌘⇧4, ⌘Space...) WindowServer выполняет сам, и окно их просто не видит.
/// Пока в окне записывают сочетание, они выключены - так делают все программы, которые записывают сочетания.
/// Функция закрытая: ищем её во время работы, а не связываемся жёстко - не найдётся, программа всё равно запустится.
/// Действует только пока программа на переднем плане и пока она жива. Вернёт false, если выключить не вышло
#[cfg(target_os = "macos")]
pub fn system_hotkeys(enabled: bool) -> bool {
    use std::ffi::{c_char, c_void};
    extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
    const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;
    const ENABLE: i32 = 0; // kCGSGlobalHotKeyEnable
    const DISABLE: i32 = 1; // kCGSGlobalHotKeyDisable
    unsafe {
        let conn = dlsym(RTLD_DEFAULT, c"CGSMainConnectionID".as_ptr());
        let set = dlsym(RTLD_DEFAULT, c"CGSSetGlobalHotKeyOperatingMode".as_ptr());
        if conn.is_null() || set.is_null() {
            return false;
        }
        let conn: unsafe extern "C" fn() -> i32 = std::mem::transmute(conn);
        let set: unsafe extern "C" fn(i32, i32) -> i32 = std::mem::transmute(set);
        set(conn(), if enabled { ENABLE } else { DISABLE }) == 0
    }
}

#[cfg(not(target_os = "macos"))]
pub fn system_hotkeys(_enabled: bool) -> bool {
    false
}

/// Открыть в Системных настройках список «Универсальный доступ»
pub fn open_keyboard_settings() {
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility").spawn();
}

/// Сколько держится клавиша в режиме «Нажать». Мгновенное нажатие-отпускание (одной пачкой) замечают не все:
/// Windows Terminal проверяет Alt/Ctrl, когда уже обрабатывает букву, - а их к тому времени отпустили, и Alt+K
/// доходил до Claude Code просто буквой. OBS опрашивает клавиши раз в 25 мс. Человек держит клавишу дольше
const TAP_HOLD: Duration = Duration::from_millis(40);

/// Автоповтор как у клавиатуры с самыми быстрыми настройками Windows: первый повтор через 250 мс, дальше ~30 в секунду.
/// Удержание и так начинается не сразу (после «удержание, мс» на вкладке «Настройки»), поэтому ждать дольше незачем
const REPEAT_DELAY: Duration = Duration::from_millis(250);
const REPEAT_EVERY: Duration = Duration::from_millis(33);

// ================================================ // ПЛАТА-КЛАВИАТУРА
/// Отчёт клавиатуры для платы: модификаторы (биты HID) и зажатые клавиши (коды HID), не больше BOARD_KEYS
type Report = (u8, Vec<u8>);
const BOARD_KEYS: usize = 6; // столько обычных клавиш зажимает клавиатура разом (KB_KEYS в прошивке)

/// Что зажато на плате-клавиатуре. Плата получает всё состояние целиком, а одно и то же могут зажать несколько
/// кнопок (⌘ в двух удержаниях) - клавиша отпускается, когда её отпустят все
#[derive(Debug, Default)]
struct BoardKeys {
    mods: [u16; 8],       // сколько раз зажат каждый модификатор (по биту)
    keys: Vec<(u8, u16)>, // клавиша и сколько раз зажата, по порядку нажатия
    sent: Report,         // последнее отправленное плате: повторять незачем
}

impl BoardKeys {
    fn report(&self) -> Report {
        let mods = (0..8).filter(|&b| self.mods[b] > 0).fold(0u8, |m, b| m | (1 << b));
        (mods, self.keys.iter().map(|&(k, _)| k).take(BOARD_KEYS).collect())
    }

    fn changed(&mut self, out: &mut Vec<Report>) {
        let r = self.report();
        if r != self.sent {
            self.sent = r.clone();
            out.push(r);
        }
    }

    /// Зажать: сначала модификаторы, потом клавишу, двумя отчётами - как человек. Одним отчётом программа
    /// могла бы увидеть клавишу раньше модификатора (C вместо ⌘C)
    fn down(&mut self, mods: u8, key: Option<u8>) -> Vec<Report> {
        let mut out = vec![];
        for b in 0..8 {
            if mods & (1 << b) != 0 {
                self.mods[b] += 1;
            }
        }
        self.changed(&mut out);
        if let Some(k) = key {
            match self.keys.iter_mut().find(|(c, _)| *c == k) {
                Some(e) => e.1 += 1,
                None => self.keys.push((k, 1)),
            }
            self.changed(&mut out);
        }
        out
    }

    /// Отпустить: сначала клавишу, потом модификаторы. Что не зажимали - не трогает
    fn up(&mut self, mods: u8, key: Option<u8>) -> Vec<Report> {
        let mut out = vec![];
        if let Some(i) = key.and_then(|k| self.keys.iter().position(|(c, _)| *c == k)) {
            self.keys[i].1 -= 1;
            if self.keys[i].1 == 0 {
                self.keys.remove(i);
            }
            self.changed(&mut out);
        }
        for b in 0..8 {
            if mods & (1 << b) != 0 && self.mods[b] > 0 {
                self.mods[b] -= 1;
            }
        }
        self.changed(&mut out);
        out
    }

    /// Сочетание сейчас зажато на плате (его «Отпустить» - туда же)
    fn holds(&self, mods: u8, key: Option<u8>) -> bool {
        (mods != 0 || key.is_some())
            && (0..8).all(|b| mods & (1 << b) == 0 || self.mods[b] > 0)
            && key.is_none_or(|k| self.keys.iter().any(|(c, _)| *c == k))
    }
}

/// Расписание автоповтора - отдельно от клавиатуры, чтобы проверять тестами
#[derive(Debug, Default)]
struct Repeat {
    next: Option<Instant>, // когда следующий повтор; None - повторять нечего
}

impl Repeat {
    /// Зажали новое сочетание с повтором: первый повтор - с задержкой
    fn start(&mut self, now: Instant) {
        self.next = Some(now + REPEAT_DELAY);
    }

    fn stop(&mut self) {
        self.next = None;
    }

    /// Сколько ждать до повтора (0 - уже пора); None - повторять нечего
    fn wait(&self, now: Instant) -> Option<Duration> {
        self.next.map(|t| t.saturating_duration_since(now))
    }

    /// Пора повторить? Тогда следующий - через REPEAT_EVERY от сейчас: если поток был занят (скриншот),
    /// пропущенные повторы не догоняются пачкой
    fn due(&mut self, now: Instant) -> bool {
        match self.next {
            Some(t) if now >= t => {
                self.next = Some(now + REPEAT_EVERY);
                true
            }
            _ => false,
        }
    }
}

/// Зажать на плате-клавиатуре (bt - подключена) или программой. С автоповтором - всегда программой: свои повторы
/// под нашим контролем (через плату диктовка Claude Code обрывалась - см. начало файла)
fn on_board(bt: bool, repeat: bool) -> bool {
    bt && !repeat
}

/// Что повторять: последнее зажатое сочетание с автоповтором
fn repeating(held: &[Held]) -> Option<&Held> {
    held.iter().rev().find(|h| h.repeat)
}

/// Какую клавишу повторять: как клавиатура - последнюю нажатую. В сочетании это сама клавиша
/// (у alt+k - K, Alt просто остаётся зажатым), а если клавиши нет (push-to-talk на одном ctrl) - последний модификатор
fn repeat_key(c: &Combo) -> Result<Option<Key>, String> {
    match c.key {
        Some(k) => key_of(k).map(Some),
        None => Ok(c.mods.last().map(|m| mod_key(*m))),
    }
}

fn press(e: &mut Enigo, c: &Combo, mode: KeyMode) -> Result<(), String> {
    let mods: Vec<Key> = c.mods.iter().map(|m| mod_key(*m)).collect();
    let key = c.key.map(key_of).transpose()?;
    let err = |e: enigo::InputError| format!("не удалось нажать: {e}");
    match mode {
        KeyMode::Tap => {
            for m in &mods {
                e.key(*m, Direction::Press).map_err(err)?;
            }
            if let Some(k) = key {
                e.key(k, Direction::Press).map_err(err)?;
            }
            thread::sleep(TAP_HOLD);
            if let Some(k) = key {
                e.key(k, Direction::Release).map_err(err)?;
            }
            for m in mods.iter().rev() {
                e.key(*m, Direction::Release).map_err(err)?;
            }
        }
        KeyMode::Down => {
            for m in &mods {
                e.key(*m, Direction::Press).map_err(err)?;
            }
            if let Some(k) = key {
                e.key(k, Direction::Press).map_err(err)?;
            }
        }
        KeyMode::Up => {
            if let Some(k) = key {
                e.key(k, Direction::Release).map_err(err)?;
            }
            for m in mods.iter().rev() {
                e.key(*m, Direction::Release).map_err(err)?;
            }
        }
    }
    Ok(())
}

// Windows: левые модификаторы, как у настоящей клавиатуры. Windows Terminal смотрит именно левый или правый
// Alt/Ctrl, а «общий» VK_MENU/VK_CONTROL от SendInput может не увидеть
#[cfg(windows)]
fn mod_key(m: Mod) -> Key {
    match m {
        Mod::Cmd => Key::LWin,
        Mod::Ctrl => Key::LControl,
        Mod::Alt => Key::LMenu,
        Mod::Shift => Key::LShift,
    }
}

#[cfg(not(windows))]
fn mod_key(m: Mod) -> Key {
    match m {
        Mod::Cmd => Key::Meta,
        Mod::Ctrl => Key::Control,
        Mod::Alt => Key::Alt,
        Mod::Shift => Key::Shift,
    }
}

// macOS: всё по физическому коду клавиши - не зависит от раскладки (см. hotkey.rs)
#[cfg(target_os = "macos")]
fn key_of(k: KeyName) -> Result<Key, String> {
    hotkey::mac_keycode(k).map(|c| Key::Other(c as u32)).ok_or_else(|| format!("нет кода для клавиши {k:?}"))
}

#[cfg(not(target_os = "macos"))]
fn key_of(k: KeyName) -> Result<Key, String> {
    use KeyName::*;
    Ok(match k {
        // Windows: по виртуальному коду клавиши (см. hotkey.rs). По символу enigo ищет 'c' в текущей раскладке,
        // в русской его нет - и вместо Ctrl+C он печатал «c» текстом
        #[cfg(target_os = "windows")]
        Char(c) => Key::Other(hotkey::win_vk(c).ok_or_else(|| format!("нет кода для клавиши «{c}»"))?.into()),
        #[cfg(not(target_os = "windows"))]
        Char(c) => Key::Unicode(c),
        F(n) => [
            Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8, Key::F9, Key::F10,
            Key::F11, Key::F12, Key::F13, Key::F14, Key::F15, Key::F16, Key::F17, Key::F18, Key::F19, Key::F20,
        ]
        .get((n as usize).wrapping_sub(1))
        .copied()
        .ok_or_else(|| format!("нет клавиши F{n}"))?,
        Enter => Key::Return,
        Tab => Key::Tab,
        Space => Key::Space,
        Escape => Key::Escape,
        Backspace => Key::Backspace,
        Delete => Key::Delete,
        Up => Key::UpArrow,
        Down => Key::DownArrow,
        Left => Key::LeftArrow,
        Right => Key::RightArrow,
        Home => Key::Home,
        End => Key::End,
        PageUp => Key::PageUp,
        PageDown => Key::PageDown,
    })
}

fn media_key(m: Media) -> Key {
    match m {
        Media::PlayPause => Key::MediaPlayPause,
        Media::Next => Key::MediaNextTrack,
        Media::Prev => Key::MediaPrevTrack,
        Media::VolumeUp => Key::VolumeUp,
        Media::VolumeDown => Key::VolumeDown,
        Media::Mute => Key::VolumeMute,
    }
}


// ================================================ // ПРОГРАММЫ, ССЫЛКИ, КОМАНДЫ
// Ссылка (https://...), путь (/... или ~/...) - открыть; иначе на macOS - программа по имени ("Safari")
#[cfg(not(windows))]
fn open(target: &str, hub: &Hub, what: String) -> Result<(), String> {
    let path = expand_home(target);
    #[cfg(target_os = "macos")]
    let c = {
        let mut c = Command::new("open");
        if target.contains("://") || target.starts_with('/') || target.starts_with('~') {
            c.arg(path);
        } else {
            c.arg("-a").arg(target);
        }
        c
    };
    #[cfg(not(target_os = "macos"))]
    let c = {
        let mut c = Command::new("xdg-open");
        c.arg(path);
        c
    };
    start(c, hub, what)
}

/// Windows: как двойной щелчок в Проводнике (ShellExecuteEx) - ссылка, файл, папка или программа по имени (notepad, chrome).
/// Не через `cmd /C start`: cmd режет ссылку по & (…watch?v=x&t=10 открывалась без &t=10) и мелькает окном консоли
#[cfg(windows)]
fn open(target: &str, _hub: &Hub, _what: String) -> Result<(), String> {
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};

    #[repr(C)]
    struct ShellExecuteInfoW {
        cb_size: u32,
        f_mask: u32,
        hwnd: *mut c_void,
        verb: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show: i32,
        inst_app: *mut c_void,
        id_list: *mut c_void,
        class: *const u16,
        hkey_class: *mut c_void,
        hot_key: u32,
        icon_or_monitor: *mut c_void,
        process: *mut c_void,
    }
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteExW(info: *mut ShellExecuteInfoW) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *const c_void, coinit: u32) -> i32;
    }
    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
    const SEE_MASK_NOASYNC: u32 = 0x100;
    const SEE_MASK_FLAG_NO_UI: u32 = 0x400; // без окон с ошибками: ошибка уйдёт в журнал, как у остальных действий
    const SW_SHOWNORMAL: i32 = 1;

    // ShellExecuteEx может отдать работу расширениям Проводника, им нужен COM в этом потоке (так советует Microsoft).
    // Поток действий живёт до выхода из программы: включаем COM один раз и не выключаем
    thread_local!(static COM: () = unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    });
    COM.with(|_| ());

    let wide = |s: &str| OsStr::new(s).encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let (verb, file) = (wide("open"), wide(&expand_home(target)));
    let mut info = ShellExecuteInfoW {
        cb_size: std::mem::size_of::<ShellExecuteInfoW>() as u32,
        f_mask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        hwnd: null_mut(),
        verb: verb.as_ptr(),
        file: file.as_ptr(),
        parameters: null(),
        directory: null(),
        show: SW_SHOWNORMAL,
        inst_app: null_mut(),
        id_list: null_mut(),
        class: null(),
        hkey_class: null_mut(),
        hot_key: 0,
        icon_or_monitor: null_mut(),
        process: null_mut(),
    };
    if unsafe { ShellExecuteExW(&mut info) } != 0 {
        return Ok(());
    }
    let e = std::io::Error::last_os_error();
    Err(match e.raw_os_error() {
        Some(2 | 3) => "не найдено: нет такого файла, папки или программы".into(),
        Some(5) => "нет доступа".into(),
        Some(1155) => "нет программы, которая открывает такие файлы".into(), // ERROR_NO_ASSOCIATION
        Some(1223) => "отменено".into(),                                   // отказались в окне UAC
        _ => format!("Windows не открыла: {e}"),
    })
}

/// "~/Documents" -> папка пользователя/Documents. На Windows переменной HOME обычно нет, там USERPROFILE
pub(crate) fn expand_home(s: &str) -> String {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    home_path(s, std::env::var(var).ok().as_deref())
}

fn home_path(s: &str, home: Option<&str>) -> String {
    let Some(home) = home.filter(|h| !h.is_empty()) else { return s.to_string() };
    let home = home.trim_end_matches(['/', '\\']);
    if s == "~" {
        return home.to_string();
    }
    let rest = s.strip_prefix("~/").or_else(|| if cfg!(windows) { s.strip_prefix("~\\") } else { None });
    match rest {
        // на Windows путь целиком с обратными косыми: не все программы понимают смешанные
        Some(rest) if cfg!(windows) => format!("{home}\\{}", rest.replace('/', "\\")),
        Some(rest) => format!("{home}/{rest}"),
        None => s.to_string(),
    }
}

// macOS и Linux: через оболочку входа (-l), иначе запущенная не из терминала программа не видит PATH из ~/.zprofile (brew и т.п.)
pub(crate) fn shell(command: &str) -> Command {
    #[cfg(unix)]
    {
        // запущенной из Finder программе SHELL могут не передать; на macOS оболочка по умолчанию - zsh
        let fallback = if cfg!(target_os = "macos") { "/bin/zsh" } else { "/bin/sh" };
        let sh = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| fallback.into());
        let mut c = Command::new(sh);
        c.arg("-lc").arg(command);
        c
    }
    // Windows: команда уходит в cmd как есть. Обычное экранирование Rust (\") cmd не понимает - ломались кавычки:
    // `"C:\Program Files\…"` не запускался. С /S cmd снимает только первую и последнюю кавычку вокруг команды.
    // Без окна консоли - иначе на каждую команду мелькает чёрное окно (своё окно - через `start`)
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut c = Command::new("cmd");
        c.raw_arg(format!("/S /C \"{command}\"")).creation_flags(CREATE_NO_WINDOW);
        c
    }
}

pub(crate) fn start(mut c: Command, hub: &Hub, what: String) -> Result<(), String> {
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let child = c.spawn().map_err(|e| format!("не запустилось: {e}"))?;
    let hub = hub.clone();
    thread::spawn(move || {
        if let Ok(out) = child.wait_with_output() {
            if !out.status.success() {
                // уровень Error - окно покажет это всплывающим сообщением, а не только в журнале
                let err = String::from_utf8_lossy(&out.stderr);
                let err = err.trim().lines().last().unwrap_or("").to_string();
                let code = out.status.code().map(|c| format!("код {c}")).unwrap_or_else(|| "прервано".into());
                hub.log(Level::Error, format!("{what} не выполнилась ({code}): {err}"));
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // ⌘⌃ - push-to-talk в Discord: зажать и отпустить на плате
    #[test]
    fn board_presses_modifiers_then_key() {
        let mut b = BoardKeys::default();
        assert_eq!(b.down(0x09, None), vec![(0x09, vec![])]);
        assert!(b.holds(0x09, None));
        assert_eq!(b.up(0x09, None), vec![(0, vec![])]);
        assert!(!b.holds(0x09, None));
        // ⌘⇧4: модификаторы и клавиша - разными отчётами, в порядке, как нажимает человек
        assert_eq!(b.down(0x0A, Some(0x21)), vec![(0x0A, vec![]), (0x0A, vec![0x21])]);
        assert_eq!(b.up(0x0A, Some(0x21)), vec![(0x0A, vec![]), (0, vec![])]);
    }

    // одну клавишу держат две кнопки: отпустили одну - клавиша ещё зажата
    #[test]
    fn board_keeps_keys_held_by_others() {
        let mut b = BoardKeys::default();
        b.down(0x08, None); // кнопка 1 держит ⌘
        assert_eq!(b.down(0x08, Some(0x06)), vec![(0x08, vec![0x06])]); // кнопка 2: ⌘C - ⌘ уже зажат
        assert_eq!(b.up(0x08, Some(0x06)), vec![(0x08, vec![])]); // C отпущена, ⌘ держит кнопка 1
        assert_eq!(b.up(0x08, None), vec![(0, vec![])]);
        assert!(b.up(0x08, None).is_empty()); // отпустить незажатое - ничего не уходит
        assert!(!b.holds(0, None));
    }

    #[test]
    fn board_sends_at_most_six_keys() {
        let mut b = BoardKeys::default();
        for k in 4..12 {
            b.down(0, Some(k));
        }
        assert_eq!(b.report(), (0, vec![4, 5, 6, 7, 8, 9]));
        b.up(0, Some(4));
        assert_eq!(b.report(), (0, vec![5, 6, 7, 8, 9, 10])); // освободилось место - седьмая тоже зажата
    }

    #[test]
    fn quotes_become_straight() {
        assert_eq!(straight_quotes("say “привет\""), "say \"привет\"");
        assert_eq!(straight_quotes("say «привет» и ‘да’"), "say \"привет\" и 'да'");
        assert_eq!(straight_quotes("open -a Safari"), "open -a Safari");
    }

    // системные сочетания выключаются на время записи и включаются обратно
    #[cfg(target_os = "macos")]
    #[test]
    fn system_hotkeys_off_and_on() {
        use std::ffi::{c_char, c_void};
        extern "C" {
            fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        }
        let mode = || unsafe {
            let conn: unsafe extern "C" fn() -> i32 = std::mem::transmute(dlsym(-2isize as *mut c_void, c"CGSMainConnectionID".as_ptr()));
            let get: unsafe extern "C" fn(i32, *mut i32) -> i32 =
                std::mem::transmute(dlsym(-2isize as *mut c_void, c"CGSGetGlobalHotKeyOperatingMode".as_ptr()));
            let mut m = -1;
            get(conn(), &mut m);
            m
        };
        assert!(system_hotkeys(false));
        assert_eq!(mode(), 1);
        assert!(system_hotkeys(true));
        assert_eq!(mode(), 0);
    }

    // автоповтор: первый - с задержкой, дальше часто; занятый поток не вызывает пачку повторов; остановили - тишина
    #[test]
    fn repeat_schedule() {
        let t0 = Instant::now();
        let mut r = Repeat::default();
        assert_eq!(r.wait(t0), None);
        assert!(!r.due(t0));
        r.start(t0);
        assert_eq!(r.wait(t0), Some(REPEAT_DELAY));
        assert!(!r.due(t0 + REPEAT_DELAY / 2));
        assert!(r.due(t0 + REPEAT_DELAY));
        assert_eq!(r.wait(t0 + REPEAT_DELAY), Some(REPEAT_EVERY));
        assert!(!r.due(t0 + REPEAT_DELAY)); // в тот же миг второй раз - нет
        // поток был занят секунду: один повтор, следующий - снова через REPEAT_EVERY
        let late = t0 + Duration::from_secs(1);
        assert!(r.due(late));
        assert!(!r.due(late + REPEAT_EVERY / 2));
        assert_eq!(r.wait(late + REPEAT_EVERY * 2), Some(Duration::ZERO)); // опоздали - ждать нечего
        r.stop();
        assert_eq!(r.wait(late), None);
        assert!(!r.due(late + Duration::from_secs(5)));
    }

    // с повтором (диктовка Claude Code) - программой, даже если плата подключена; без повтора - платой (Discord)
    #[test]
    fn repeat_is_pressed_by_program() {
        assert!(on_board(true, false));
        assert!(!on_board(true, true));
        assert!(!on_board(false, false));
        assert!(!on_board(false, true));
    }

    // повторяется последнее зажатое с повтором и его последняя клавиша, как на клавиатуре
    #[test]
    fn what_repeats() {
        let held = |key, keys: &str, repeat| Held { key, combo: hotkey::parse(keys).unwrap(), repeat, board: false };
        assert_eq!(repeating(&[]), None);
        assert_eq!(repeating(&[held(1, "f16", false)]), None);
        let list = [held(5, "alt+k", true), held(2, "f16", false)];
        assert_eq!(repeating(&list).map(|h| h.key), Some(5));
        let list = [held(5, "alt+k", true), held(3, "ctrl+shift", true)];
        assert_eq!(repeating(&list).map(|h| h.key), Some(3));

        let k = |s: &str| repeat_key(&hotkey::parse(s).unwrap()).unwrap();
        assert_eq!(k("alt+k"), Some(key_of(KeyName::Char('k')).unwrap()));
        assert_eq!(k("f13"), Some(key_of(KeyName::F(13)).unwrap()));
        assert_eq!(k("ctrl"), Some(mod_key(Mod::Ctrl)));
        assert_eq!(k("ctrl+shift"), Some(mod_key(Mod::Shift)));
    }

    // «Вкл/выкл» - по тому, горит ли сейчас; «Включить» другим видом - сразу этим видом
    #[test]
    fn music_switch() {
        let pulse = MusicLook { style: crate::config::MusicMode::Pulse, ..MusicLook::default() };
        assert_eq!(music_after(LedMode::Toggle, false, pulse.clone()), Some(pulse.clone()));
        assert_eq!(music_after(LedMode::Toggle, true, pulse.clone()), None);
        assert_eq!(music_after(LedMode::On, true, pulse.clone()), Some(pulse.clone()));
        assert_eq!(music_after(LedMode::Off, false, pulse), None);
    }

    #[test]
    fn home_in_paths() {
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(home_path("~/Docs/a", Some("H")), format!("H{sep}Docs{sep}a"));
        assert_eq!(home_path("~", Some("H/")), "H");
        assert_eq!(home_path("~/a", None), "~/a"); // папка пользователя неизвестна - как есть
        assert_eq!(home_path("~user/a", Some("H")), "~user/a");
        assert_eq!(home_path("https://x.com/~/a", Some("H")), "https://x.com/~/a");
    }

    // ShellExecuteEx отвечает понятной ошибкой и не показывает окон (заодно проверка описания структуры для Windows)
    #[cfg(windows)]
    #[test]
    fn open_missing_file_is_error_on_windows() {
        let hub = Hub::new(crate::config::Config::default(), Arc::new(|_| {}));
        let err = open(r"C:\нет-такой-папки-streamdeck\файл.txt", &hub, String::new()).unwrap_err();
        assert!(err.starts_with("не найдено"), "{err}");
    }

    // кавычки внутри команды доходят до cmd как есть: обычное экранирование Rust (\") cmd не понимает
    #[cfg(windows)]
    #[test]
    fn quoted_command_runs_on_windows() {
        let out = shell(r#"if "a b"=="a b" echo ok"#).output().expect("cmd");
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "ok");
        let out = shell(&straight_quotes("echo “x y”")).output().expect("cmd");
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "\"x y\"");
    }

    // команда с кавычками, которые подставила macOS, теперь выполняется
    #[cfg(unix)]
    #[test]
    fn smart_quoted_command_runs() {
        let out = shell(&straight_quotes("echo “привет\"")).output().expect("оболочка");
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "привет");
    }
}
