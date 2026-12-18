// ================================================ // ПЛАГИНЫ: СОСТОЯНИЕ
// Установленные плагины - от программы (get_state, потом list_plugins после каждой установки и удаления).
// Включён ли плагин и его общие настройки - в настройках (config.plugins: нет записи - включён), их правит окно, как всё
// остальное; программа перезапускает процесс плагина, когда его настройки поменялись.
// Установка из файла: выбрать .deckling → read_plugin (что в нём, какие разрешения) → окно установки → install_plugin.
// Плагины с кодом (0.15.0): состояние экземпляров на колпачках (plugin_state), их процессы (plugin_runtime), секреты
// и вход в аккаунт (в Связке ключей - окно знает только, заполнено ли), списки для полей select { list }.
// Режим разработчика (0.16.0): плагины из папок разработки без установки (их держит программа, dev.rs: окно просит
// подключить, отключить, перечитать), журнал плагина на его карточке.
// Каталог (0.17.0, catalog.rs): список от программы (окно в сеть не ходит), «Установить» и «Обновить» - программа скачивает
// файл и сверяет SHA-256, дальше как из файла; обновление без новых разрешений ставится без окна. Двойной щелчок по
// .deckling - файлы приходят от программы (opened_files), окна установки - по одному
import { signal } from '@preact/signals';
import { invoke } from '../api/tauri';
import type { CatalogState } from '../gen/CatalogState';
import type { DevMode } from '../gen/DevMode';
import type { PluginInfo } from '../gen/PluginInfo';
import type { PluginKeyState } from '../gen/PluginKeyState';
import type { PluginLogLine } from '../gen/PluginLogLine';
import type { PluginOption } from '../gen/PluginOption';
import type { PluginPreview } from '../gen/PluginPreview';
import type { PluginRuntime } from '../gen/PluginRuntime';
import type { PluginSecrets } from '../gen/PluginSecrets';
import type { PluginStateNote } from '../gen/PluginStateNote';
import type { JsonValue } from '../gen/serde_json/JsonValue';
import { imgKey, isOn } from '../lib/plugins';
import { store } from '../lib/platform';
import { toast } from '../ui/toast';
import { C } from './app';
import { save, saveNow } from './config';
import { appImgs } from './logos';
import { showTab } from './nav';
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

/** Открытый плагин: выбранный (или с этим id - плагин каталога, который уже стоит), иначе первый */
export function curPlugin(id = plugSel.value): PluginInfo | undefined {
  return pluginById(id) || plugins.value[0];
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
    nextOpened();
  }
}

/** Закрыть окно установки (Отмена, Esc, щелчок мимо): следующий открытый двойным щелчком файл - следом */
export function closeInstall(): void {
  installing.value = null;
  nextOpened();
}

export async function confirmInstall(): Promise<void> {
  const it = installing.peek();
  if (!it || pluginBusy.peek()) return;
  if (await install(it.path, it.preview)) closeInstall();
}

/** Поставить прочитанный файл. Ответ - вышло ли */
async function install(path: string, preview: PluginPreview): Promise<boolean> {
  pluginBusy.value = true;
  try {
    const p = await invoke('install_plugin', { path });
    await refreshPlugins();
    selectPlugin(p.id);
    toast(preview.installed ? 'Плагин ' + p.name + ' обновлён до ' + p.version
      : 'Плагин ' + p.name + ' установлен: его действия — в списке «Что добавить» у кнопки');
    return true;
  } catch (e) {
    toast(String(e));   // программа уже записала это в журнал
    return false;
  } finally {
    pluginBusy.value = false;
  }
}

// ---------- двойной щелчок по .deckling ----------
const opened: string[] = [];

/** Забрать у программы открытые файлы (при старте окна и по событию opened) и показать первый */
export async function takeOpened(): Promise<void> {
  opened.push(...await invoke('opened_files'));
  if (!installing.peek()) nextOpened();
}

function nextOpened(): void {
  const path = opened.shift();
  if (!path) return;
  showTab('plug');
  void openPackage(path);
}

// ---------- каталог ----------
export const catalog = signal<CatalogState>({ checked: null, checking: false, error: null, plugins: [] });
/** Сколько плагинов можно обновить: число на вкладке «Плагины» */
export const updates = (): number => catalog.value.plugins.filter(p => p.update).length;
/** Плагин каталога в правой части: plugSel с этой приставкой (установленный открывается своей карточкой) */
export const CAT = 'catalog:';
export const catalogEntry = (id: string) => catalog.value.plugins.find(p => p.id === id);
/** Что сейчас скачивается из каталога (id): кнопки ждут */
export const downloading = signal('');

/** «Проверить»: каталог заново (ответ придёт и событием) */
export async function checkCatalog(): Promise<void> {
  try {
    catalog.value = await invoke('catalog_check');
  } catch (e) {
    toast(String(e));
  }
}

/** Скачать плагин из каталога: программа сверяет размер и SHA-256. Ответ - путь к файлу или null */
async function download(id: string): Promise<string | null> {
  if (downloading.peek() || pluginBusy.peek()) return null;
  downloading.value = id;
  try {
    return await invoke('catalog_download', { id });
  } catch (e) {
    toast(String(e));
    return null;
  } finally {
    downloading.value = '';
  }
}

/** «Установить» из каталога: окно установки с разрешениями, как из файла */
export async function installFromCatalog(id: string): Promise<void> {
  const path = await download(id);
  if (path) await openPackage(path);
}

/** «Обновить»: новых разрешений нет - ставится сразу; есть - окно установки, новые в нём отмечены */
export async function updatePlugin(id: string): Promise<void> {
  const path = await download(id);
  if (!path) return;
  let preview: PluginPreview;
  try {
    preview = await invoke('read_plugin', { path });
  } catch (e) {
    toast(String(e));
    return;
  }
  if (preview.added.length) installing.value = { path, preview };
  else await install(path, preview);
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

// ---------- состояние экземпляров: подпись и картинка на колпачке ----------
/** uid экземпляра -> его состояние (setState в коде плагина) */
export const pluginStates = signal<Record<string, PluginKeyState>>({});
/** Картинки состояний (data:), загруженные в <img> - их рисуют колпачки 3D и плитки */
export const stateImgs = signal<Record<string, HTMLImageElement>>({});

export function setPluginStates(list: PluginStateNote[]): void {
  pluginStates.value = Object.fromEntries(list.filter(n => n.state).map(n => [n.uid, n.state!]));
  for (const n of list) if (n.state?.image) loadStateImage(n.state.image);
}

export function onPluginState(n: PluginStateNote): void {
  const m = { ...pluginStates.peek() };
  if (n.state) m[n.uid] = n.state; else delete m[n.uid];
  pluginStates.value = m;
  if (n.state?.image) loadStateImage(n.state.image);
}

function loadStateImage(src: string): void {
  if (stateImgs.peek()[src]) return;
  const im = new Image();
  im.onload = () => {
    // те, что больше никто не показывает (прошлые обложки), - выбросить
    const used = new Set(Object.values(pluginStates.peek()).map(s => s.image));
    const imgs = Object.fromEntries(Object.entries(stateImgs.peek()).filter(([k]) => used.has(k)));
    imgs[src] = im;
    stateImgs.value = imgs;
  };
  im.src = src;
}

// ---------- процессы ----------
export const pluginRuntime = signal<PluginRuntime[]>([]);
export const runtimeOf = (id: string): PluginRuntime | undefined => pluginRuntime.value.find(r => r.id === id);

/** «Перезапустить» на карточке: снять паузу после падений */
export function restartPlugin(id: string): void {
  invoke('restart_plugin', { id }).catch(e => toast(String(e)));
}

// ---------- общие настройки плагина ----------
type Values = { [key: string]: JsonValue };

/** Значения общих настроек плагина (без секретов и входов - они в Связке ключей) */
export const pluginSettings = (id: string): Values => C().plugins[id]?.settings || {};

/** Записать общую настройку плагина; undefined - убрать (поле пункта списка, который больше не выбран) */
export function setPluginSetting(id: string, key: string, v: JsonValue | undefined): void {
  const c = C();
  const e = (c.plugins[id] ||= { enabled: true, settings: {} });
  if (v === undefined) delete e.settings[key]; else e.settings[key] = v;
  save();
}

// ---------- секреты и вход ----------
/** id плагина -> какие secret заполнены и в какие oauth вошли */
export const secrets = signal<Record<string, PluginSecrets>>({});
/** Вход, который идёт: "плагин/поле" */
export const signingIn = signal('');

export async function loadSecrets(id: string): Promise<void> {
  try {
    secrets.value = { ...secrets.peek(), [id]: await invoke('plugin_secrets', { id }) };
  } catch (e) {
    toast(String(e));
  }
}

export async function saveSecret(id: string, key: string, value: string | null): Promise<void> {
  try {
    await invoke('set_plugin_secret', { id, key, value });
    toast(value ? 'Сохранено в Связке ключей' : 'Удалено из Связки ключей');
  } catch (e) {
    toast(String(e));
  }
  await loadSecrets(id);
}

/** «Войти»: настройки (Client ID) - программе сразу, потом браузер; ответ придёт, когда человек войдёт */
export async function signIn(id: string, key: string): Promise<void> {
  if (signingIn.peek()) return;
  await saveNow();
  signingIn.value = id + '/' + key;
  try {
    await invoke('plugin_sign_in', { id, key });
    toast('Вход выполнен');
  } catch (e) {
    toast(String(e));
  } finally {
    signingIn.value = '';
    await loadSecrets(id);
  }
}

export async function signOut(id: string, key: string): Promise<void> {
  try {
    await invoke('plugin_sign_out', { id, key });
  } catch (e) {
    toast(String(e));
  }
  await loadSecrets(id);
}

// ---------- списки для полей ----------
/** Список из кода плагина: пункты, ошибка или «загружается». Ключ - listKey */
export interface ListState { items?: PluginOption[]; error?: string; loading?: boolean }
export const lists = signal<Record<string, ListState>>({});
export const listKey = (plugin: string, list: string, values: Values): string => plugin + '\n' + list + '\n' + JSON.stringify(values);

/** Попросить список у плагина (запустит его процесс). Уже есть или грузится - не просить снова, если не again */
export async function loadList(plugin: string, list: string, action: string | null, values: Values, again = false): Promise<void> {
  const k = listKey(plugin, list, values), cur = lists.peek()[k];
  if (cur && (cur.loading || !again)) return;
  const set = (v: ListState) => { lists.value = { ...lists.peek(), [k]: v }; };
  set({ loading: true, items: cur?.items });
  try {
    const items = await invoke('plugin_list', { plugin, list, action, settings: values });
    set({ items });
    rememberLabels(plugin, list, items);
  } catch (e) {
    set({ error: String(e) });
  }
}

/** Название пункта списка по значению - из любого уже полученного списка этого плагина (сводка действия: имя плейлиста
 *  вместо ссылки spotify:…) */
export function optionLabel(plugin: string, list: string, value: string): string | undefined {
  const head = plugin + '\n' + list + '\n';
  for (const [k, st] of Object.entries(lists.value)) {
    if (!k.startsWith(head)) continue;
    const o = st.items?.find(i => i.value === value);
    if (o) return o.label;
  }
  return knownLabels()[head + value];
}

// Названия пунктов, выбранных на кнопках, - и между запусками окна (localStorage): подпись колпачка с командой Raycast
// («Left Half») видна сразу, а не после того, как откроют форму и плагин построит список
let labels: Record<string, string> | null = null;
function knownLabels(): Record<string, string> {
  if (!labels) {
    try { labels = JSON.parse(store.get('optLabels') || '{}') as Record<string, string>; } catch { labels = {}; }
  }
  return labels;
}

/** Список пришёл: запомнить названия значений, которые стоят на кнопках (только их - список бывает в сотни пунктов) */
function rememberLabels(plugin: string, list: string, items: PluginOption[]): void {
  const used = new Set<string>();
  for (const p of C().pages) for (const b of p.keys) for (const a of [b.press, b.tap, b.hold, b.release].flat()) {
    if (a.type === 'plugin' && a.plugin === plugin) for (const v of Object.values(a.settings)) if (typeof v === 'string') used.add(v);
  }
  const head = plugin + '\n' + list + '\n', all = knownLabels();
  let changed = false;
  for (const o of items) if (used.has(o.value) && all[head + o.value] !== o.label) { all[head + o.value] = o.label; changed = true; }
  if (changed) store.set('optLabels', JSON.stringify(all));
}

// ---------- режим разработчика ----------
/** Плагины из папок разработки - без установки: включён ли режим и какие папки подключены (dev.json программы) */
export const devMode = signal<DevMode>({ on: false, folders: [] });

/** Переключатель «Режим разработчика». Ответ придёт событием dev (и список плагинов - plugins) */
export async function setDevMode(on: boolean): Promise<void> {
  try {
    await invoke('dev_set', { on });
  } catch (e) {
    toast(String(e));
  }
}

/** «Подключить папку…»: системное окно выбора папки, потом карточка плагина из неё */
export async function linkFolder(): Promise<void> {
  const folder = await invoke('pick_folder', { title: 'Папка плагина — та, где manifest.json' });
  if (!folder) return;
  try {
    selectPlugin(await invoke('dev_link', { folder }));
  } catch (e) {
    toast(String(e));
  }
}

/** «Отключить папку»: плагин из неё пропадает, кнопки с его действиями остаются как были */
export async function unlinkFolder(folder: string): Promise<void> {
  try {
    await invoke('dev_unlink', { folder });
    toast('Папка отключена. Кнопки с действиями плагина остались как были');
  } catch (e) {
    toast(String(e));
  }
}

/** «Обновить»: программа читает папку заново и перезапускает код плагина */
export async function reloadFolder(folder: string): Promise<void> {
  try {
    await invoke('dev_reload', { folder });
    toast('Плагин перечитан из папки');
  } catch (e) {
    toast(String(e));
  }
}

/** deckling dev подключил папку: открыть вкладку «Плагины» на её плагине */
export function showPlugin(id: string): void {
  selectPlugin(id);
  showTab('plug');
}

/** Название папки разработки, из которой плагин не прочитался: у неё нет ни имени, ни id */
export const folderName = (path: string): string => path.split(/[\\/]/).filter(Boolean).pop() || path;

// ---------- журнал плагина на карточке (режим разработчика) ----------
const LOG_MAX = 400;
/** id плагина -> его строки. Есть, только если карточку открывали: новые строки дописываются событием plugin_log */
export const pluginLogs = signal<Record<string, PluginLogLine[]>>({});
/** «Очистить»: строки до этого времени не показывать, даже когда журнал придёт из программы заново */
const cleared: Record<string, number> = {};

export async function loadPluginLog(id: string): Promise<void> {
  try {
    const lines = (await invoke('plugin_log', { id })).filter(l => l.at > (cleared[id] ?? 0));
    pluginLogs.value = { ...pluginLogs.peek(), [id]: lines };
  } catch (e) {
    toast(String(e));
  }
}

export function onPluginLog(l: PluginLogLine): void {
  const cur = pluginLogs.peek()[l.plugin];
  if (!cur) return; // карточку не открывали: возьмёт из памяти программы, когда откроют
  pluginLogs.value = { ...pluginLogs.peek(), [l.plugin]: [...cur, l].slice(-LOG_MAX) };
}

export function clearPluginLog(id: string): void {
  cleared[id] = Date.now();
  pluginLogs.value = { ...pluginLogs.peek(), [id]: [] };
}
