// ================================================ // АВТОЗАПУСК НА WINDOWS: ПЕРЕЖИТЬ ОБНОВЛЕНИЕ
// Windows запускает программу при входе по записи в реестре (её ставит tauri-plugin-autostart). Установщик новой версии
// по умолчанию сначала удаляет старую, а вместе с ней и эту запись: после обновления автозапуск пропадал.
// Поэтому выбор человека лежит ещё и в config.json, который удаление не трогает: запись пропала - программа вернёт её.
// Главная всё равно запись в реестре: её показывает окно, и по ней же выбор запоминается.
use crate::state::Level;
use crate::{config, App};
use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::ManagerExt;
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const MARKS: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"; // что отключили в Диспетчере задач

#[derive(Debug, PartialEq)]
enum Step {
    Nothing,
    Remember, // включили в версии, которая выбор ещё не запоминала
    Restore,
}

// saved - что в config.json, entry - есть ли запись в реестре, off - отключена ли она в Диспетчере задач
fn step(saved: Option<bool>, entry: bool, off: bool) -> Step {
    match (saved, entry) {
        (Some(true), true) => Step::Nothing,
        (_, true) => Step::Remember,
        (Some(true), false) if !off => Step::Restore, // пометка «отключена» остаётся, даже когда запись стёрли
        _ => Step::Nothing,
    }
}

/// При запуске программы. Не звать, если config.json не прочитался: запоминая, программа записала бы поверх стандартные настройки
pub fn restore(app: &AppHandle) {
    // Только установленная копия: отладочная или тестовая прописала бы в автозапуск себя
    if !std::env::current_exe().is_ok_and(|p| p.with_file_name("uninstall.exe").exists()) {
        return;
    }
    let name = &app.package_info().name; // под этим именем запись ставит плагин
    let hub = &app.state::<App>().hub;
    match step(hub.config().autostart, has_entry(name), is_off(name)) {
        Step::Nothing => {}
        Step::Remember => remember(app, true),
        Step::Restore => match app.autolaunch().enable() {
            Ok(()) => hub.log(Level::Info, "Вернул запуск при входе в систему: запись о нём пропала (её стирает обновление программы)"),
            Err(e) => hub.log(Level::Warn, format!("Не удалось вернуть запуск при входе в систему: {e}")),
        },
    }
}

/// Запомнить выбор человека
pub fn remember(app: &AppHandle, on: bool) {
    let app = app.state::<App>();
    let mut config = (*app.hub.config()).clone();
    config.autostart = Some(on);
    match config::save(&app.config_path, &config) {
        Ok(()) => app.hub.set_config(config),
        Err(e) => app.hub.log(Level::Warn, format!("Запуск при входе в систему не запомнился, обновление программы его сбросит: {e}")),
    }
}

fn has_entry(name: &str) -> bool {
    [CURRENT_USER, LOCAL_MACHINE].iter().any(|root| root.open(RUN).and_then(|k| k.get_string(name)).is_ok())
}

// Пометка Диспетчера задач: 4 байта состояния и 8 - когда отключили (включена - нули)
fn is_off(name: &str) -> bool {
    CURRENT_USER.open(MARKS).and_then(|k| k.get_value(name)).is_ok_and(|v| v.iter().skip(4).any(|&b| b != 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_back_after_update() {
        assert_eq!(step(Some(true), false, false), Step::Restore);
        assert_eq!(step(Some(true), true, false), Step::Nothing); // всё на месте
        assert_eq!(step(None, true, false), Step::Remember);
        assert_eq!(step(Some(false), true, false), Step::Remember); // запись важнее
    }

    #[test]
    fn stays_off_when_turned_off() {
        assert_eq!(step(None, false, false), Step::Nothing); // никогда не включали
        assert_eq!(step(Some(false), false, false), Step::Nothing); // выключили в окне
        assert_eq!(step(Some(true), true, true), Step::Nothing); // отключили в Диспетчере задач
        assert_eq!(step(Some(true), false, true), Step::Nothing); // и потом обновили программу
    }
}
