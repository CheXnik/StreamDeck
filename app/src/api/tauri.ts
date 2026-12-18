// ================================================ // СВЯЗЬ С ПРОГРАММОЙ
// Программа (Rust) держит связь с платой и выполняет бинды. Окно только правит настройки: после каждой правки они
// целиком уходят программе (save_config), а программа присылает события: status - связь с платой, key - нажатия
// (подсветить кнопку), log - журнал, plugin_state и plugin_runtime - плагины с кодом, plugins, dev, plugin_log и show_plugin -
// режим разработчика плагинов, catalog - каталог плагинов, opened - открыли файл .deckling. Типы - из Rust (src/gen, ts-rs: cargo test)
// Новая команда окна: функция в main.rs + generate_handler! + строка в Commands здесь
import { invoke as tauriInvoke } from '@tauri-apps/api/core';
import { listen as tauriListen } from '@tauri-apps/api/event';
import type { Action } from '../gen/Action';
import type { CatalogState } from '../gen/CatalogState';
import type { Config } from '../gen/Config';
import type { DevMode } from '../gen/DevMode';
import type { Fill } from '../gen/Fill';
import type { InputSource } from '../gen/InputSource';
import type { KeyNote } from '../gen/KeyNote';
import type { LogLine } from '../gen/LogLine';
import type { Monitor } from '../gen/Monitor';
import type { PluginInfo } from '../gen/PluginInfo';
import type { PluginLogLine } from '../gen/PluginLogLine';
import type { PluginOption } from '../gen/PluginOption';
import type { PluginPreview } from '../gen/PluginPreview';
import type { PluginRuntime } from '../gen/PluginRuntime';
import type { PluginSecrets } from '../gen/PluginSecrets';
import type { PluginStateNote } from '../gen/PluginStateNote';
import type { JsonValue } from '../gen/serde_json/JsonValue';
import type { PortInfo } from '../gen/PortInfo';
import type { Snapshot } from '../gen/Snapshot';
import type { Status } from '../gen/Status';

/** Команды программы (main.rs): [аргументы, ответ]; undefined - без аргументов */
export interface Commands {
  get_state: [undefined, Snapshot];
  save_config: [{ config: Config }, void];
  test_actions: [{ actions: Action[]; what: string; hold?: boolean }, void];
  set_page: [{ page: number }, void];
  set_fill: [{ fill: Fill }, void];
  preview_press_fx: [undefined, void];
  capture_hotkeys: [{ on: boolean }, boolean];
  check_keyboard: [undefined, boolean];
  open_keyboard_settings: [undefined, void];
  list_ports: [undefined, PortInfo[]];
  list_input_sources: [undefined, InputSource[]];
  list_monitors: [undefined, Monitor[]];
  get_autostart: [undefined, boolean];
  set_autostart: [{ on: boolean }, void];
  pick_folder: [{ title?: string } | undefined, string | null];
  pick_sound: [undefined, string | null];
  pick_file: [{ title: string; extensions: string[]; kind?: string }, string | null];
  play_sound: [{ path: string }, void];
  flash_firmware: [undefined, void];
  sleep_board: [undefined, void];
  save_board_log: [undefined, string];
  read_board_log: [undefined, string];
  save_program_log: [{ text: string }, string];
  set_blur: [{ radius: number }, void];
  // Windows: окно там создаётся и уничтожается (window_win.rs, state/window.ts)
  open_transparency_settings: [undefined, void]; // параметры «Цвета»: там «Эффекты прозрачности»
  window_ready: [undefined, void];               // страница нарисована - окно можно показать
  close_window: [{ keep: string }, void];        // окно закрыли, всё дослано; keep вернётся в get_state
  list_plugins: [undefined, PluginInfo[]];
  read_plugin: [{ path: string }, PluginPreview];     // что в файле .deckling и какие разрешения он просит
  install_plugin: [{ path: string }, PluginInfo];
  remove_plugin: [{ id: string }, void];
  /** список для поля select { list }: строит код плагина; settings - значения формы как сейчас */
  plugin_list: [{ plugin: string; list: string; action: string | null; settings: { [key: string]: JsonValue } }, PluginOption[]];
  plugin_secrets: [{ id: string }, PluginSecrets];                            // какие secret заполнены и в какие oauth вошли
  set_plugin_secret: [{ id: string; key: string; value: string | null }, void]; // null - удалить
  plugin_sign_in: [{ id: string; key: string }, void];                        // отвечает, когда человек вошёл в браузере
  plugin_sign_out: [{ id: string; key: string }, void];
  restart_plugin: [{ id: string }, void];
  // режим разработчика: плагины из папок без установки (dev.rs)
  dev_set: [{ on: boolean }, void];
  dev_link: [{ folder: string }, string];       // ответ - id плагина из этой папки
  dev_unlink: [{ folder: string }, void];
  dev_reload: [{ folder: string }, void];       // «Обновить»: прочитать папку заново и перезапустить код
  plugin_log: [{ id: string }, PluginLogLine[]]; // последние строки журнала плагина
  // каталог плагинов (0.17.0, catalog.rs): получить сейчас; скачать плагин (ответ - путь к .deckling для read_plugin)
  catalog_check: [undefined, CatalogState];
  catalog_download: [{ id: string }, string];
  opened_files: [undefined, string[]];          // файлы .deckling, открытые двойным щелчком: забрать (дальше их нет)
}

type Args<K extends keyof Commands> = undefined extends Commands[K][0] ? [args?: Commands[K][0]] : [args: Commands[K][0]];

export function invoke<K extends keyof Commands>(cmd: K, ...args: Args<K>): Promise<Commands[K][1]> {
  return tauriInvoke<Commands[K][1]>(cmd, args[0] as Record<string, unknown> | undefined);
}

/** События от программы (state.rs: UiEvent) */
export interface Events {
  status: Status;
  key: KeyNote;
  log: LogLine;
  plugin_state: PluginStateNote;     // состояние экземпляра на кнопке (подпись, картинка); state null - стёрто
  plugin_runtime: PluginRuntime[];   // процессы плагинов: работают, на паузе - список целиком
  plugins: PluginInfo[];             // список плагинов изменился не по просьбе окна (deckling dev перечитал папку)
  dev: DevMode;                      // режим разработчика: включён ли, какие папки подключены
  plugin_log: PluginLogLine;         // новая строка журнала плагина (только в режиме разработчика)
  show_plugin: string;               // открыть вкладку «Плагины» на этом плагине (deckling dev подключил папку)
  catalog: CatalogState;             // каталог плагинов: получен, проверяется, поставили или удалили плагин
  opened: null;                      // открыли .deckling двойным щелчком: забрать opened_files
  glass: string;                     // Windows: включили или выключили «Эффекты прозрачности» - как glass в get_state
  closing: null;                     // Windows: окно закрыли - дослать несохранённое и ответить close_window
  music: number[];                   // кадр светомузыки: цвета ленты 0xRRGGBB, 40 раз в секунду (пока status.music)
}

export function listen<K extends keyof Events>(ev: K, cb: (payload: Events[K]) => void) {
  return tauriListen<Events[K]>(ev, e => cb(e.payload));
}

/** Окно открыто в программе (или в демо с подменой): иначе связи нет - только подсказка */
export const inApp = (): boolean => '__TAURI_INTERNALS__' in window;
