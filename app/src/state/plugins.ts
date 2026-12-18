// ================================================ // ПЛАГИНЫ: СОСТОЯНИЕ
// Установленные плагины - от программы (get_state, потом list_plugins после каждой установки и удаления).
// Включён ли плагин - в настройках (config.plugins: нет записи - включён), его правит окно, как всё остальное.
// Установка из файла: выбрать .deckling → read_plugin (что в нём, какие разрешения) → окно установки → install_plugin
import { signal } from '@preact/signals';
import { invoke } from '../api/tauri';
import type { PluginInfo } from '../gen/PluginInfo';
import type { PluginPreview } from '../gen/PluginPreview';
import { imgKey, isOn } from '../lib/plugins';
import { store } from '../lib/platform';
import { toast } from '../ui/toast';
import { C } from './app';
import { save } from './config';
import { appImgs } from './logos';
import { plugSel } from './ui';

export const plugins = signal<PluginInfo[]>([]);
/** Окно установки: что в файле и где он лежит; null - закрыто */
export const installing = signal<{ path: string; preview: PluginPreview } | null>(null);
/** Идёт установка или удаление: кнопки ждут */
export const pluginBusy = signal(false);

export const pluginById = (id: string): PluginInfo | undefined => plugins.value.find(p => p.id === id);
export const pluginOn = (id: string): boolean => isOn(C(), id);

export function setPlugins(list: PluginInfo[]): void {
  plugins.value = list;
  loadIcons(list);
}

export async function refreshPlugins(): Promise<void> {
  setPlugins(await invoke('list_plugins'));
}

// ---------- значки ----------
// Картинками в appImgs, как логотипы Raycast и Claude: их рисуют плитки, раскладка кнопок и колпачки 3D.
// Ключ - imgKey: у плагина и у каждого его действия (своего значка нет - значок плагина)
const loaded = new Map<string, HTMLImageElement>();
let wanted = new Map<string, string>();

function putIcons(): void {
  const imgs = Object.fromEntries(Object.entries(appImgs.peek()).filter(([k]) => !k.startsWith('plugin:')));
  for (const [k, src] of wanted) { const im = loaded.get(src); if (im) imgs[k] = im; }
  appImgs.value = imgs;
}

function loadIcons(list: PluginInfo[]): void {
  wanted = new Map();
  for (const p of list) {
    if (p.icon) wanted.set(imgKey(p.id), p.icon);
    for (const a of p.actions) if (a.icon || p.icon) wanted.set(imgKey(p.id, a.id), a.icon || p.icon);
  }
  for (const src of new Set(wanted.values())) {
    if (loaded.has(src)) continue;
    const im = new Image();
    im.onload = () => { loaded.set(src, im); putIcons(); };
    im.src = src;
  }
  putIcons();
}

// ---------- вкладка «Плагины» ----------
export function selectPlugin(id: string): void {
  plugSel.value = id;
  store.set('plugin', id);
}

/** Открытый плагин: выбранный, иначе первый */
export function curPlugin(): PluginInfo | undefined {
  return pluginById(plugSel.value) || plugins.value[0];
}

export function setEnabled(id: string, on: boolean): void {
  const c = C();
  c.plugins[id] = { settings: c.plugins[id]?.settings || {}, enabled: on };
  save(true);
}

// ---------- установка и удаление ----------
/** «Установить из файла…»: системное окно выбора, потом окно установки с разрешениями */
export async function installFromFile(): Promise<void> {
  const path = await invoke('pick_file', { title: 'Плагин StreamDeck', extensions: ['deckling'], kind: 'Плагин Deckling' });
  if (path) await openPackage(path);
}

/** Прочитать .deckling и показать окно установки. Не годится (испорчен, не для этой системы, уже стоит) - сообщение */
export async function openPackage(path: string): Promise<void> {
  try {
    installing.value = { path, preview: await invoke('read_plugin', { path }) };
  } catch (e) {
    toast(String(e));
  }
}

export async function confirmInstall(): Promise<void> {
  const it = installing.peek();
  if (!it || pluginBusy.peek()) return;
  pluginBusy.value = true;
  try {
    const p = await invoke('install_plugin', { path: it.path });
    installing.value = null;
    await refreshPlugins();
    selectPlugin(p.id);
    toast(it.preview.installed ? 'Плагин ' + p.name + ' обновлён до ' + p.version
      : 'Плагин ' + p.name + ' установлен: его действия — в списке «Что добавить» у кнопки');
  } catch (e) {
    toast(String(e));   // программа уже записала это в журнал
  } finally {
    pluginBusy.value = false;
  }
}

/** Удалить плагин. Кнопки с его действиями остаются как были - заработают, если поставить его снова.
 *  Запись в настройках (включён ли) уходит вместе с ним: поставят заново - будет включён */
export async function removePlugin(id: string): Promise<void> {
  if (pluginBusy.peek()) return;
  pluginBusy.value = true;
  try {
    const name = pluginById(id)?.name || id;
    await invoke('remove_plugin', { id });
    if (C().plugins[id]) { delete C().plugins[id]; save(true); }
    await refreshPlugins();
    toast('Плагин ' + name + ' удалён. Кнопки с его действиями остались: заработают, если поставить его снова');
  } catch (e) {
    toast(String(e));
  } finally {
    pluginBusy.value = false;
  }
}
