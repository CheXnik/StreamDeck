// ================================================ // РЕЖИМ РАЗРАБОТЧИКА ПЛАГИНОВ
// Плагины из папок, где их пишут, - без упаковки и установки (../../sdk/PLUGINS.md, «Developer mode»). Включён ли
// режим и какие папки подключены - dev.json рядом с config.json. Пишет его только программа: окно (переключатель,
// «Подключить папку…», «Отключить папку») и deckling dev просят её, а не правят файл сами. Не в config.json: настройки
// целиком присылает окно, и папка, подключённая из терминала, на следующем сохранении затёрлась бы.
//
// Программа диск сама не опрашивает (решение человека, 0.16.0): папку перечитывает «Обновить» на карточке плагина или
// deckling dev после каждой сборки. Он запускает программу ещё раз с --dev-link <папка> или --dev-reload <папка>;
// single-instance отдаёт эти аргументы уже запущенной копии (args), а сама вторая копия тут же выходит.
// Не запущена - программа стартует с ними же (macOS: deckling открывает её через open, args при запуске - в main.rs).
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use ts_rs::TS;

/// Режим разработчика: включён ли и какие папки подключены (dev.json и окну)
#[derive(TS, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[ts(export)]
#[serde(default)]
pub struct DevMode {
    pub on: bool,
    pub folders: Vec<String>, // как пришли (абсолютные пути), по порядку подключения
}

pub struct Dev {
    path: PathBuf, // dev.json
    state: Mutex<DevMode>,
    on: AtomicBool, // то же, что state.on: его читает журнал на каждую строку плагина (без замка)
}

/// Что просит второй запуск программы (deckling dev)
#[derive(Debug, Clone, PartialEq)]
pub enum DevArg {
    Link(PathBuf),   // подключить папку (и показать её в окне)
    Reload(PathBuf), // прочитать папку заново: её собрали
}

/// --dev-link <папка> / --dev-reload <папка> среди аргументов запуска; путь - абсолютный
pub fn parse_args(args: &[String]) -> Option<DevArg> {
    let i = args.iter().position(|a| a == "--dev-link" || a == "--dev-reload")?;
    let folder = PathBuf::from(args.get(i + 1)?);
    if !folder.is_absolute() {
        return None;
    }
    Some(if args[i] == "--dev-link" { DevArg::Link(folder) } else { DevArg::Reload(folder) })
}

impl Dev {
    /// Прочитать dev.json; нет или испорчен - режим выключен, папок нет
    pub fn load(path: PathBuf) -> Dev {
        let state: DevMode = fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Dev { path, on: AtomicBool::new(state.on), state: Mutex::new(state) }
    }

    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    pub fn get(&self) -> DevMode {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Подключённые папки, если режим включён (иначе - никаких): их читает plugins::set_dev
    pub fn active(&self) -> Vec<PathBuf> {
        let s = self.get();
        if s.on { s.folders.iter().map(PathBuf::from).collect() } else { vec![] }
    }

    fn change(&self, f: impl FnOnce(&mut DevMode)) -> Result<DevMode, String> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = s.clone();
        f(&mut next);
        if next != *s {
            let json = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
            let tmp = self.path.with_extension("json.tmp");
            if let Some(dir) = self.path.parent() {
                let _ = fs::create_dir_all(dir);
            }
            fs::write(&tmp, json).and_then(|_| fs::rename(&tmp, &self.path)).map_err(|e| format!("Не записать {}: {e}", self.path.display()))?;
            *s = next.clone();
            self.on.store(next.on, Ordering::Relaxed);
        }
        Ok(next)
    }

    pub fn set_on(&self, on: bool) -> Result<DevMode, String> {
        self.change(|s| s.on = on)
    }

    /// Подключить папку (уже подключена - ничего). Папка должна быть
    pub fn link(&self, folder: &Path) -> Result<DevMode, String> {
        if !folder.is_dir() {
            return Err(format!("Нет такой папки: {}", folder.display()));
        }
        let f = folder.display().to_string();
        self.change(|s| {
            if !s.folders.contains(&f) {
                s.folders.push(f);
            }
        })
    }

    pub fn unlink(&self, folder: &str) -> Result<DevMode, String> {
        self.change(|s| s.folders.retain(|f| f != folder))
    }

    pub fn linked(&self, folder: &Path) -> bool {
        self.get().folders.iter().any(|f| Path::new(f) == folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn second_start_arguments() {
        let folder = if cfg!(windows) { "C:\\p\\hello" } else { "/p/hello" }; // путь целиком в каждой системе свой
        assert_eq!(parse_args(&args(&["/Applications/StreamDeck.app/Contents/MacOS/streamdeck", "--dev-link", folder])), Some(DevArg::Link(folder.into())));
        assert_eq!(parse_args(&args(&["streamdeck", "--dev-reload", folder])), Some(DevArg::Reload(folder.into())));
        assert_eq!(parse_args(&args(&["streamdeck", "--dev-reload"])), None);
        assert_eq!(parse_args(&args(&["streamdeck", "--dev-link", "relative/path"])), None);
        assert_eq!(parse_args(&args(&["streamdeck", "--hidden"])), None);
    }

    #[test]
    fn dev_json_keeps_folders_and_mode() {
        let dir = std::env::temp_dir().join(format!("streamdeck-dev-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("plugin")).unwrap();
        let file = dir.join("dev.json");
        let d = Dev::load(file.clone());
        assert_eq!(d.get(), DevMode::default());
        assert!(d.link(&dir.join("nothing")).is_err());
        d.link(&dir.join("plugin")).unwrap();
        d.link(&dir.join("plugin")).unwrap(); // второй раз - та же одна папка
        assert!(d.active().is_empty(), "режим выключен - папки не читаются");
        d.set_on(true).unwrap();
        assert_eq!(d.active(), vec![dir.join("plugin")]);
        let again = Dev::load(file.clone());
        assert_eq!(again.get(), DevMode { on: true, folders: vec![dir.join("plugin").display().to_string()] });
        assert!(again.linked(&dir.join("plugin")));
        again.unlink(&dir.join("plugin").display().to_string()).unwrap();
        assert!(Dev::load(file).get().folders.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
