// ================================================ // ТЕСТЫ ПРОЦЕССОВ ПЛАГИНОВ
// Процесс плагина - поток с каналами (std::io::pipe) вместо процесса, как плата на псевдотерминале:
// настоящий хост QuickJS (host/) с кодом плагина на JS или ненастоящий, который отвечает по сценарию.
use super::*;
use crate::config::{Binding, Media};
use crate::state::UiEvent;
use serde_json::json;
use std::fs;
use std::io::{pipe, BufReader, PipeWriter};
use std::sync::atomic::{AtomicUsize, Ordering};

const WAIT: Duration = Duration::from_secs(5);

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("streamdeck-hosts-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    fs::canonicalize(d).unwrap()
}

/// Плагин в папке: манифест, значок, plugin.js - как установленный
fn plugin(dir: &Path, manifest: Value, code: &str) -> Arc<Installed> {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
    fs::write(dir.join("icon.svg"), "<svg/>").unwrap();
    fs::write(dir.join("plugin.js"), code).unwrap();
    let files = |p: &str| fs::read(dir.join(p)).ok();
    let m = plugins::parse_manifest(&serde_json::to_vec(&manifest).unwrap(), &files).unwrap();
    let info = plugins::info(&m, &files, Os::here());
    Arc::new(Installed { manifest: m, info, dir: dir.to_path_buf() })
}

fn find(p: Arc<Installed>) -> Find {
    Arc::new(move |id| (id == p.manifest.id).then(|| p.clone()))
}

/// Настоящий хост QuickJS в потоке
fn thread_host() -> Spawn {
    Arc::new(|_id, dir| {
        let (in_r, in_w) = pipe().map_err(|e| e.to_string())?;
        let (out_r, out_w) = pipe().map_err(|e| e.to_string())?;
        let dir = dir.to_path_buf();
        thread::spawn(move || {
            let (tx, rx) = mpsc::channel();
            crate::host::read_lines(Box::new(BufReader::new(in_r)), tx.clone());
            crate::host::run(&dir, Box::new(out_w), tx, rx);
        });
        Ok(Link { input: Box::new(in_w), output: Box::new(BufReader::new(out_r)), errors: None, kill: Box::new(|| {}) })
    })
}

/// Ненастоящий хост: script получает сообщение программы и отвечает; false - процесс «упал».
/// kill закрывает его вывод - программа видит конец, как у убитого процесса. starts - сколько раз запускали
type Script = Arc<dyn Fn(&ToHost, &mut dyn FnMut(FromHost)) -> bool + Send + Sync>;
fn fake(script: Script, starts: Arc<AtomicUsize>) -> Spawn {
    Arc::new(move |_id, _dir| {
        starts.fetch_add(1, Ordering::SeqCst);
        let (in_r, in_w) = pipe().map_err(|e| e.to_string())?;
        let (out_r, out_w) = pipe().map_err(|e| e.to_string())?;
        let out: Arc<Mutex<Option<PipeWriter>>> = Arc::new(Mutex::new(Some(out_w)));
        let (o, script) = (out.clone(), script.clone());
        thread::spawn(move || {
            for line in BufReader::new(in_r).lines().map_while(Result::ok) {
                let Ok(m) = serde_json::from_str::<ToHost>(&line) else { continue };
                let mut send = |r: FromHost| {
                    if let Some(w) = o.lock().unwrap().as_mut() {
                        let _ = writeln!(w, "{}", serde_json::to_string(&r).unwrap());
                    }
                };
                if !script(&m, &mut send) {
                    o.lock().unwrap().take();
                    return;
                }
            }
        });
        Ok(Link {
            input: Box::new(in_w),
            output: Box::new(BufReader::new(out_r)),
            errors: None,
            kill: Box::new(move || drop(out.lock().unwrap().take())),
        })
    })
}

/// Программа без окна: состояния экземпляров (plugin_state) - в канал
fn hub(cfg: Config) -> (Hub, Receiver<PluginStateNote>) {
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let ui: crate::state::Ui = Arc::new(move |ev| {
        if let UiEvent::PluginState(n) = ev {
            let _ = tx.lock().unwrap().send(n);
        }
    });
    (Hub::new(cfg, ui), rx)
}

fn at(key: u8, page: u8, trigger: Trigger) -> At {
    At { key, page, trigger }
}

/// Ждать слой плагинов, на котором выполнится check
fn leds(rx: &Receiver<DeckMsg>, check: impl Fn(&[Option<Look>; NUM_LEDS]) -> bool) {
    let until = Instant::now() + WAIT;
    while let Ok(m) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
        if let DeckMsg::PluginLeds(l) = m {
            if check(&l) {
                return;
            }
        }
    }
    panic!("лента плагинов не дождалась");
}

const CODE: &str = r#"
import { definePlugin, sd, SdError } from '@deckling/sdk';
let started = false;
export default definePlugin({
  start() { started = true; },
  actions: {
    tap: { async run(ctx) {
      if (!started) throw new Error('без start');
      if (ctx.trigger !== 'tap' || ctx.key !== 3 || ctx.page !== 2 || ctx.uid !== 't1') throw new Error(`ctx ${ctx.trigger} ${ctx.key} ${ctx.page}`);
      await sd.do({ type: 'media', key: 'next' });
    } },
    hold: { run(ctx) { return () => sd.do([{ type: 'ledsAuto' }]); } },
    fail: { run() { throw new Error('boom'); } },
    forbidden: { async run() {
      try { await sd.do({ type: 'hotkey', keys: 'cmd+q' }); } catch (e) { throw new Error(`${e instanceof SdError} ${e.code}: ${e.message}`); }
    } },
    slow: { async run(ctx) {
      const step = async (name, f) => { try { await f(); } catch (e) { throw new Error(`${name}: ${e.message}`); } };
      await step('timer', () => new Promise(r => setTimeout(r, 30)));
      await step('storage', async () => {
        await sd.storage.set('n', { a: [1, 2] });
        if ((await sd.storage.get('n')).a[1] !== 2) throw new Error('не то');
        if ((await sd.storage.get('none')) !== undefined) throw new Error('none');
      });
      const f = sd.path.join(sd.paths.data, 'x', 'note.md');
      await step('fs', async () => {
        await sd.fs.appendText(f, 'привет');
        await sd.fs.appendText(f, '!');
        if (await sd.fs.readText(f) !== 'привет!') throw new Error('текст');
        if ((await sd.fs.stat(sd.path.join(sd.paths.data, 'none'))) !== null) throw new Error('stat');
      });
      await step('path', () => { if (sd.path.basename(f) !== 'note.md' || sd.path.dirname(f) !== sd.path.join(sd.paths.data, 'x')) throw new Error(f); });
      await step('сеть и диск', () => {
        const { join, dirname } = sd.path;
        const all = sd.os === 'windows' ? [
          [join('\\\\nas\\vault', 'Daily', '..', 'a.md'), '\\\\nas\\vault\\a.md'], [join('\\\\nas\\vault', '..', '..', 'a'), '\\\\nas\\vault\\a'],
          [join('\\\\?\\C:\\x', 'y'), '\\\\?\\C:\\x\\y'], [join('/', 'a', 'b'), '\\a\\b'], [join('C:/x', '../y'), 'C:\\y'], [join('a', '..', '..', 'b'), '..\\b'],
          [dirname('\\\\nas\\vault\\a.md'), '\\\\nas\\vault\\'], [dirname('C:\\a'), 'C:\\'], [dirname('C:\\a\\b'), 'C:\\a'], [dirname('a'), '.'],
        ] : [[join('/a', '../b'), '/b'], [join('//a', 'b'), '/a/b'], [dirname('/a'), '/'], [dirname('/a/b'), '/a'], [dirname('a'), '.']];
        for (const [got, want] of all) if (got !== want) throw new Error(got + ' вместо ' + want);
      });
      await step('utf8', () => {
        const enc = new TextEncoder().encode('ё');
        if (enc.length !== 2 || new TextDecoder().decode(enc) !== 'ё') throw new Error('ё');
      });
      await step('base64', () => { if (atob(btoa('hi')) !== 'hi') throw new Error('hi'); });
      await step('dataurl', () => { if (sd.toDataUrl(new Uint8Array([1, 2, 3]), 'image/png') !== 'data:image/png;base64,AQID') throw new Error('AQID'); });
      await step('uuid', () => { if (crypto.randomUUID().length !== 36) throw new Error('длина'); });
      await step('запреты', async () => {
        for (const p of ['/etc/hosts', sd.path.join(sd.paths.data, '..', 'other')]) {
          try { await sd.fs.readText(p); throw new Error('прочитал ' + p); } catch (e) { if (e.code !== 'permission') throw e; }
        }
        try { await sd.fetch('https://example.com'); throw new Error('сеть'); } catch (e) { if (e.code !== 'permission') throw e; }
      });
      await step('sd', () => {
        if (sd.settings.greeting !== 'привет' || sd.plugin.id !== 'test.code' || !sd.oauth.redirectUri.startsWith('http://127.0.0.1:')) throw new Error(JSON.stringify(sd.settings));
      });
      console.log('slow ok', { a: 1 });
    } },
    loop: { run() { for (;;) {} } },
    now: {
      appear(ctx) {
        return ctx.every(250, async () => {
          await sd.do({ type: 'media', key: 'mute' });
          ctx.setState({ title: 'Song 2', on: true, color: '#00ff00' });
        });
      },
    },
  },
  lists: {
    items: ctx => [{ value: 'a', label: (ctx.settings.prefix || '') + 'A', hint: 'h' }],
    // API 2: группы, свои поля пункта, значок из пакета; файл без разрешения - без значка
    rich: () => [
      { value: 'w', label: 'Left', group: 'Windows', icon: 'icon.svg',
        fields: [{ key: 'arg_w', type: 'text', label: 'W', required: true }, { key: 'win', type: 'toggle', label: 'Win', os: ['windows'] }] },
      { value: 'x', label: 'X', group: '  ', icon: '/etc/hosts' },
    ],
    broken: () => [{ value: 'a', label: 'A', fields: [{ key: 'f', type: 'folder', label: 'F' }] }],
  },
});
"#;

fn manifest() -> Value {
    json!({"id": "test.code", "name": "Тест", "version": "1.0.0", "api": 1, "os": ["mac", "windows"], "icon": "icon.svg",
        "color": "#123456", "main": "plugin.js",
        "settings": [{"key": "greeting", "type": "text", "label": "G", "default": "привет"}],
        "actions": [{"id": "tap", "name": "Tap"}, {"id": "hold", "name": "Hold"}, {"id": "fail", "name": "Fail"},
            {"id": "forbidden", "name": "F"}, {"id": "slow", "name": "Slow"}, {"id": "loop", "name": "Loop"},
            {"id": "now", "name": "Now", "indicator": true},
            {"id": "pick", "name": "Pick", "fields": [{"key": "prefix", "type": "text", "label": "P"},
                {"key": "x", "type": "select", "label": "X", "options": {"list": "items"}}]}]})
}

/// Код плагина в настоящем QuickJS: run и sd.do внутри него, удержание, ошибки и разрешения, файлы и хранилище,
/// список, прерывание бесконечного цикла, видимость: appear, sd.do вне run, состояние и светодиод
#[test]
fn real_host_runs_plugin_code() {
    let dir = tmp("real");
    let p = plugin(&dir.join("pkg"), manifest(), CODE);
    let mut cfg = Config::default();
    let now = Action::Plugin { plugin: "test.code".into(), action: "now".into(), uid: "u1".into(), settings: Map::new(), led: 2 };
    cfg.pages[0].keys[0] = Binding { press: vec![now], ..Default::default() };
    let (hub, states) = hub(cfg);
    let (deck_tx, deck_rx) = mpsc::channel();
    let hosts = Hosts::new(hub, deck_tx, dir.join("data"), thread_host(), find(p));
    let (jobs_tx, jobs_rx) = mpsc::channel::<Job>();
    hosts.set_jobs(jobs_tx);
    let id = "test.code";
    let none = Map::new();

    // sd.do внутри run - тому, кто ждёт run (потоку действий), по порядку
    let mut got = vec![];
    let r = hosts.run(id, "tap", "t1", &none, at(3, 2, Trigger::Tap), &mut |a| {
        got.extend(a);
        Ok(())
    });
    assert_eq!(r, Ok(None));
    assert_eq!(got, vec![Action::Media { key: Media::Next }]);
    // удержание: run вернул функцию, на отпускании end зовёт её
    let run = hosts.run(id, "hold", "t2", &none, at(1, 1, Trigger::Hold), &mut |_| Ok(())).unwrap().expect("функция удержания");
    let mut got = vec![];
    hosts.end(id, run, &mut |a| {
        got.extend(a);
        Ok(())
    })
    .unwrap();
    assert_eq!(got, vec![Action::LedsAuto]);
    // ошибки: брошенная - её текст; sd.do без разрешения - SdError permission
    assert_eq!(hosts.run(id, "fail", "t3", &none, at(1, 1, Trigger::Tap), &mut |_| Ok(())), Err("boom".into()));
    let e = hosts.run(id, "forbidden", "t4", &none, at(1, 1, Trigger::Tap), &mut |_| Ok(())).unwrap_err();
    assert!(e.starts_with("true permission: ") && e.contains("keyboard"), "{e}");
    assert_eq!(hosts.run(id, "nope", "t5", &none, at(1, 1, Trigger::Tap), &mut |_| Ok(())), Err("в коде плагина нет действия «nope»".into()));
    // таймер, хранилище, файлы в своей папке, текст и base64, запреты
    assert_eq!(hosts.run(id, "slow", "t6", &none, at(1, 1, Trigger::Tap), &mut |_| Ok(())), Ok(None));
    // список: значения формы как есть
    let items = hosts.list(id, "items", Some("pick"), json!({"prefix": "> "}).as_object().unwrap()).unwrap();
    assert_eq!((items[0].value.as_str(), items[0].label.as_str(), items[0].hint.as_deref()), ("a", "> A", Some("h")));
    assert_eq!(hosts.list(id, "gone", None, &none).unwrap_err(), "в коде плагина нет списка «gone»");
    let rich = hosts.list(id, "rich", None, &none).unwrap();
    assert_eq!((rich[0].group.as_deref(), rich[1].group.as_deref()), (Some("Windows"), None));
    assert_eq!(rich[0].fields.iter().map(|f| f.key.as_str()).collect::<Vec<_>>(), if cfg!(windows) { vec!["arg_w", "win"] } else { vec!["arg_w"] });
    assert!(rich[0].fields[0].required && rich[0].icon.as_deref().is_some_and(|i| i.starts_with("data:image/svg+xml;base64,")));
    assert_eq!(rich[1].icon, None);
    let e = hosts.list(id, "broken", None, &none).unwrap_err();
    assert!(e.contains("у пункта списка такого поля быть не может"), "{e}");
    // бесконечный цикл прерывается, плагин работает дальше
    let e = hosts.run(id, "loop", "t7", &none, at(1, 1, Trigger::Tap), &mut |_| Ok(())).unwrap_err();
    assert!(e.contains("прерван"), "{e}");
    assert_eq!(hosts.run(id, "tap", "t1", &none, at(3, 2, Trigger::Tap), &mut |_| Ok(())), Ok(None));

    // плата на первой странице: «Сейчас играет» видно - appear, его sd.do - отдельным заданием потока действий
    hosts.board(Some(0));
    let job = jobs_rx.recv_timeout(WAIT).expect("sd.do вне run");
    assert_eq!(job.actions, vec![Action::Media { key: Media::Mute }]);
    job.reply.send(Ok(()));
    let until = Instant::now() + WAIT;
    let note = loop {
        let n = states.recv_timeout(until.saturating_duration_since(Instant::now())).expect("состояние");
        if n.uid == "u1" {
            break n;
        }
    };
    let s = note.state.expect("состояние");
    assert_eq!((s.title.as_deref(), s.on, s.color.as_deref()), (Some("Song 2"), true, Some("#00ff00")));
    assert!(hosts.states().iter().any(|n| n.uid == "u1"));
    // светодиод 2 горит зелёным, пока экземпляр видим
    leds(&deck_rx, |l| l[1].is_some_and(|x| x.c1 == 0x00FF00) && l.iter().filter(|x| x.is_some()).count() == 1);
    let _ = jobs_rx.try_iter().map(|j| j.reply.send(Ok(()))).count();
    hosts.board(None);
    leds(&deck_rx, |l| l.iter().all(Option::is_none));
    let _ = fs::remove_dir_all(&dir);
}

/// Процесс падает: перезапуск при следующем вызове, после CRASHES падений за минуту - пауза; «Перезапустить» снимает её
#[test]
fn crashes_pause_and_restart() {
    let dir = tmp("crash");
    let p = plugin(&dir.join("pkg"), manifest(), "export default {}");
    let (hub, _) = hub(Config::default());
    let (deck_tx, _deck_rx) = mpsc::channel();
    let starts = Arc::new(AtomicUsize::new(0));
    let crash: Script = Arc::new(|m, _| !matches!(m, ToHost::Init { .. }));
    let hosts = Hosts::new(hub, deck_tx, dir.join("data"), fake(crash, starts.clone()), find(p));
    let none = Map::new();
    for _ in 0..CRASHES {
        assert!(hosts.run("test.code", "tap", "x", &none, At::default(), &mut |_| Ok(())).is_err());
    }
    let e = hosts.run("test.code", "tap", "x", &none, At::default(), &mut |_| Ok(())).unwrap_err();
    assert!(e.starts_with("Падал 3 раза за минуту"), "{e}");
    assert_eq!(starts.load(Ordering::SeqCst), CRASHES); // на паузе не запускается
    assert!(hosts.runtime().iter().any(|r| r.id == "test.code" && r.paused.is_some()));
    hosts.restart("test.code");
    assert!(hosts.runtime().iter().all(|r| r.paused.is_none()));
    assert!(hosts.run("test.code", "tap", "x", &none, At::default(), &mut |_| Ok(())).is_err());
    assert_eq!(starts.load(Ordering::SeqCst), CRASHES + 1);
    let _ = fs::remove_dir_all(&dir);
}

/// run без ответа - ошибка через RUN_WAIT; код, который не загрузился, - пауза с его ошибкой сразу
#[test]
fn run_timeout_and_load_error() {
    let dir = tmp("timeout");
    let p = plugin(&dir.join("pkg"), manifest(), "export default {}");
    let (hub, _) = hub(Config::default());
    let (deck_tx, _deck_rx) = mpsc::channel();
    let silent: Script = Arc::new(|m, send| {
        match m {
            ToHost::Init { .. } => send(FromHost::Ready { error: None, appear: vec![] }),
            ToHost::Ping { id } => send(FromHost::Pong { id: *id }),
            _ => {} // run - молчит
        }
        true
    });
    let hosts = Hosts::new(hub.clone(), deck_tx.clone(), dir.join("data"), fake(silent, Arc::default()), find(p.clone()));
    let t = Instant::now();
    let e = hosts.run("test.code", "tap", "x", &Map::new(), At::default(), &mut |_| Ok(())).unwrap_err();
    assert_eq!(e, "плагин не ответил за 5 с");
    assert!(t.elapsed() >= RUN_WAIT);

    let broken = plugin(&dir.join("broken"), manifest(), "export default {{{");
    let hosts = Hosts::new(hub, deck_tx, dir.join("data"), thread_host(), find(broken));
    let e = hosts.run("test.code", "tap", "x", &Map::new(), At::default(), &mut |_| Ok(())).unwrap_err();
    assert!(e.starts_with("Не запустился: plugin.js не загрузился"), "{e}");
    assert!(hosts.runtime()[0].paused.is_some());
    let _ = fs::remove_dir_all(&dir);
}

/// Стек ошибки в журнале плагина - по карте исходников (как кладёт deckling build): строки TypeScript, а не plugin.js
#[test]
fn stack_points_into_typescript() {
    let dir = tmp("srcmap");
    // строка 2 plugin.js - строка 3 src/plugin.ts
    let map = r#"{"version":3,"sources":["src/plugin.ts"],"mappings":"AAAA;AAEA"}"#;
    let code = format!(
        "import {{ definePlugin }} from '@deckling/sdk';\nexport default definePlugin({{ actions: {{ tap: {{ run() {{ console.error(new Error('mapped')); }} }} }} }});\n//# sourceMappingURL=data:application/json;base64,{}\n",
        plugins::base64(map.as_bytes())
    );
    let m = json!({"id": "test.map", "name": "Map", "version": "1.0.0", "api": 1, "os": ["mac", "windows"], "icon": "icon.svg",
        "main": "plugin.js", "actions": [{"id": "tap", "name": "Tap"}]});
    let p = plugin(&dir.join("pkg"), m, &code);
    let (hub, _) = hub(Config::default());
    let (deck_tx, _deck_rx) = mpsc::channel();
    let hosts = Hosts::new(hub, deck_tx, dir.join("data"), thread_host(), find(p));
    assert_eq!(hosts.run("test.map", "tap", "m1", &Map::new(), At::default(), &mut |_| Ok(())), Ok(None));
    let logged: Vec<String> = crate::diag::lines().into_iter().filter(|l| l.target == "plugin:test.map").map(|l| l.text).collect();
    let text = logged.iter().find(|t| t.contains("mapped")).unwrap_or_else(|| panic!("{logged:?}"));
    assert!(text.contains("(src/plugin.ts:3:1)") && !text.contains("plugin.js:2"), "{text}");
    let _ = fs::remove_dir_all(&dir);
}

/// Свои плагины (../../plugins, собранные npm run plugins) в настоящем хосте: Obsidian дописывает в ежедневную заметку
/// по настройкам хранилища (папка, формат имени, шаблон, заголовок), Spotify без входа объясняет, что нужно войти.
/// cargo test official_plugins_run -- --ignored (сначала npm run plugins: в app/ или в корне)
#[test]
#[ignore]
fn official_plugins_run() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let load = |name: &str| {
        let dir = root.join(name);
        assert!(dir.join("plugin.js").exists(), "нет {name}/plugin.js: npm run plugins");
        let bytes = fs::read(dir.join("manifest.json")).unwrap();
        let files = |p: &str| fs::read(dir.join(p)).ok();
        let m = plugins::parse_manifest(&bytes, &files).unwrap();
        let info = plugins::info(&m, &files, Os::here());
        Arc::new(Installed { manifest: m, info, dir: dir.clone() })
    };

    // хранилище: ежедневные заметки в Daily, шаблон с датой и разделами
    let tmpd = tmp("official");
    let vault = tmpd.join("Vault");
    fs::create_dir_all(vault.join(".obsidian")).unwrap();
    fs::create_dir_all(vault.join("Templates")).unwrap();
    fs::write(vault.join(".obsidian/daily-notes.json"), r#"{"folder":"Daily","format":"YYYY-MM-DD","template":"Templates/Daily"}"#).unwrap();
    fs::write(vault.join("Templates/Daily.md"), "# {{date:DD.MM.YYYY}}\n\n## Журнал\n\n## Задачи\n").unwrap();
    let settings = |v: Value| v.as_object().unwrap().clone();
    let daily = settings(json!({"folder": vault.display().to_string(), "text": "- {{time}} кофе", "heading": "Журнал"}));
    let mut cfg = Config::default();
    let act = Action::Plugin { plugin: "deckling.obsidian".into(), action: "daily".into(), uid: "d1".into(), settings: daily.clone(), led: 0 };
    cfg.pages[0].keys[0] = Binding { press: vec![act], ..Default::default() };
    let (hub, _) = hub(cfg);
    let (deck_tx, _deck_rx) = mpsc::channel();
    let hosts = Hosts::new(hub.clone(), deck_tx.clone(), tmpd.join("data"), thread_host(), find(load("obsidian")));
    let run = |s: &Map<String, Value>| hosts.run("deckling.obsidian", "daily", "d1", s, At::default(), &mut |_| Ok(()));
    assert_eq!(run(&daily), Ok(None));
    assert_eq!(run(&settings(json!({"folder": vault.display().to_string(), "text": "- конец"}))), Ok(None));
    let note = fs::read_dir(vault.join("Daily")).unwrap().flatten().next().expect("заметка").path();
    let text = fs::read_to_string(&note).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].starts_with("# ") && lines[0].len() == 12, "{text}"); // # 18.12.2026
    assert_eq!(lines[2], "## Журнал");
    assert!(lines[3].starts_with("- ") && lines[3].ends_with(" кофе") && lines[3].len() == "- 12:34 кофе".len(), "{text}");
    assert_eq!(lines[5], "## Задачи");
    assert_eq!(lines.last(), Some(&"- конец"));
    // папку не выбирали - писать нельзя
    let e = run(&settings(json!({"folder": tmpd.join("Other").display().to_string(), "text": "x"}))).unwrap_err();
    assert!(e.contains("не разрешено"), "{e}");

    // Raycast (0.17.0): команды этого компьютера - встроенные всегда, из магазина - что установлено; у команды
    // с аргументами - свои поля; запуск - встроенный шаг raycast со ссылкой, собранной из полей
    let hosts = Hosts::new(hub.clone(), deck_tx.clone(), tmpd.join("data"), thread_host(), find(load("raycast")));
    let t = Instant::now();
    let items = hosts.list("deckling.raycast", "commands", Some("command"), &Map::new()).unwrap();
    let store = items.iter().filter(|i| !i.value.starts_with("raycast://extensions/raycast/")).count();
    let json = serde_json::to_string(&items).unwrap().len();
    println!("Raycast: {} команд ({store} из магазина), {} КБ JSON, {} мс", items.len(), json >> 10, t.elapsed().as_millis());
    let vol = items.iter().find(|i| i.value == "raycast://extensions/raycast/system-actions/set-volume").expect("Set Volume");
    assert_eq!((vol.label.as_str(), vol.group.as_deref()), ("Set Volume", Some("System Actions")));
    assert_eq!((vol.fields[0].key.as_str(), vol.fields[0].required), ("arg_volume", true));
    assert!(vol.icon.as_deref().is_some_and(|i| i.starts_with("data:image/svg+xml")) && vol.keywords.as_deref().is_some_and(|k| k.contains("громкость")));
    // значки расширений уменьшены: 64 px - это единицы КБ, а не сотни
    assert!(items.iter().filter_map(|i| i.icon.as_ref()).all(|i| i.len() < 48 << 10));
    let mut got = vec![];
    let s = settings(json!({"command": "raycast://extensions/raycast/system-actions/set-volume", "arg_volume": "40", "arg_old": "x"}));
    assert_eq!(hosts.run("deckling.raycast", "command", "r1", &s, At::default(), &mut |a| { got.extend(a); Ok(()) }), Ok(None));
    assert_eq!(got, vec![Action::Raycast {
        link: "raycast://extensions/raycast/system-actions/set-volume?arguments=%7B%22volume%22%3A%2240%22%7D".into(), title: "Set Volume".into() }]);
    // перенесённая кнопка: своя ссылка из магазина - как есть, название - из ссылки
    let mut got = vec![];
    let s = settings(json!({"command": "raycast://extensions/mattisssa/spotify-player/togglePlayPause"}));
    let t = Instant::now();
    assert_eq!(hosts.run("deckling.raycast", "command", "r2", &s, At::default(), &mut |a| { got.extend(a); Ok(()) }), Ok(None));
    println!("Raycast: запуск {} мс", t.elapsed().as_millis());
    assert_eq!(got, vec![Action::Raycast { link: "raycast://extensions/mattisssa/spotify-player/togglePlayPause".into(), title: "Toggle Play Pause".into() }]);
    let e = hosts.run("deckling.raycast", "command", "r3", &settings(json!({"command": "https://x"})), At::default(), &mut |_| Ok(())).unwrap_err();
    assert!(e.contains("не ссылка Raycast"), "{e}");

    // Spotify без входа: список плейлистов - понятная ошибка, без сети
    let hosts = Hosts::new(hub, deck_tx, tmpd.join("data"), thread_host(), find(load("spotify")));
    let e = hosts.list("deckling.spotify", "playlists", Some("play"), &Map::new()).unwrap_err();
    assert!(e.contains("войди в Spotify"), "{e}");
    let _ = fs::remove_dir_all(&tmpd);
}
