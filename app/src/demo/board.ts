// ================================================ // НЕНАСТОЯЩАЯ ПЛАТА
// Окно без программы: в браузере (npm run demo), в артефакте с дизайном, в сценарии снимков и на стенде замеров.
// Подменяет связь с программой (@tauri-apps/api/mocks) и ведёт себя, как программа с платой на связи: команды окна,
// события status / key / log, лента с узорами и индикаторами, журнал платы. Клавиши 1-6 нажимают кнопки платы.
// Плагины с кодом: списки (хранилища Obsidian, плейлисты Spotify - после «Войти»), вход, «Сейчас играет» Spotify -
// трек меняется каждые 8 с, его обложка и название - на колпачке, светодиод горит, пока «играет» (нажатие - пауза).
// Режим разработчика включён: «Счётчик» из папки, его журнал пополняется каждые 6 с; «Подключить папку…» - «Привет, мир».
// Каталог (0.17.0): настоящий plugins/catalog.json, у Spotify - «обновление» до 1.2.0; «Установить» и «Обновить» работают.
// Светомузыка (0.18.0): включили кнопкой (действие «Светомузыка») или «Проверить» - «играет» всегда, кадры (событие music) -
// из придуманного звука с бочкой дважды в секунду.
// window.__CFG - свои настройки (стенд берёт настоящий config.json), window.__DEMO_OPTS.glass - '' без стекла
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import type { Commands } from '../api/tauri';
import type { Action } from '../gen/Action';
import type { CatalogState } from '../gen/CatalogState';
import type { Config } from '../gen/Config';
import type { LedLook } from '../gen/LedLook';
import type { DevMode } from '../gen/DevMode';
import type { LogLine } from '../gen/LogLine';
import type { Status } from '../gen/Status';
import type { PluginInfo } from '../gen/PluginInfo';
import type { PluginKeyState } from '../gen/PluginKeyState';
import type { PluginLogLine } from '../gen/PluginLogLine';
import type { PluginOption } from '../gen/PluginOption';
import { holdMsOf } from '../lib/actions';
import { DEMO_CONFIG } from './config';
import { DEMO_DEV, DEMO_FILE, DEMO_MEETINGS, DEMO_PLUGINS, DEMO_RAYCAST, demoCatalog, demoFromCatalog } from './plugins';

declare global {
  interface Window {
    __CFG?: Config;
    __DEMO_OPTS?: { glass?: string };
    /** нажать и отпустить кнопку платы (стенд, сценарий снимков) */
    __deck?: { keyDown(k: number): void; keyUp(k: number): void; push(): void; say(text: string, level?: LogLine['level']): void };
  }
}

const clone = <T>(o: T): T => JSON.parse(JSON.stringify(o));
const wait = (ms: number) => new Promise(r => setTimeout(r, ms));
const FWID = '3f9a1c72e4b0d815';
const PORT = '/dev/cu.usbmodem1101';
const PAT = ['solid', 'blink', 'breathe', 'strobe', 'run'];
const PALETTE = [0xFF0000, 0xFF6000, 0x00FF00, 0x0000FF, 0xFFFFFF];
const num = (c: string) => parseInt(String(c || '#000000').slice(1), 16) || 0;
const look = (l: { color: string; color2: string; pattern: string; ms: number }): LedLook => ({ c1: num(l.color), c2: num(l.color2), pat: Math.max(0, PAT.indexOf(l.pattern)), ms: l.ms || 1000 });
const solid = (c: number): LedLook => ({ c1: c, c2: 0, pat: 0, ms: 1000 });
// точки страниц тусклые, как у платы (DOT_DIM = 40)
const dim = (c: number) => [16, 8, 0].reduce((s, sh) => { const v = c >> sh & 255; return s | ((v ? ((v * 40) >> 8) + 1 : 0) << sh); }, 0);

const START = Date.now();

export function installDemo(): void {
  let config = clone(window.__CFG || DEMO_CONFIG);
  config.plugins ||= {};   // настройки стенда - из старой версии, без раздела плагинов
  let installed: PluginInfo[] = clone(DEMO_PLUGINS);
  const status: Status = {
    connected: true, port: PORT, device: { name: 'StreamDeck', id: 'C3-5A1F', proto: 6, max: 8, fw: FWID },
    page: 0, problem: null, fill: 'off', leds: [], dots: [], keyboard: true, bt: true, flash: null, asleep: false,
    music: false, musicProblem: null,
  };
  let indicators: Record<number, LedLook> = {};
  let holdLeds: (LedLook | null)[] | null = null;

  // ---------- плагины с кодом: что отвечал бы их код ----------
  const SPOTIFY = 'deckling.spotify', OBSIDIAN = 'deckling.obsidian';
  const accounts: Record<string, string[]> = {};      // в какие входы вошли
  const secretKeys: Record<string, string[]> = {};    // какие секреты заполнены
  const TRACKS: [string, string, string][] = [
    ['Song 2', '#f2a33a', '#8c2a12'], ['Heat Waves', '#5ec8e6', '#3a2a8c'], ['Midnight City', '#ff5fa2', '#22114a'], ['Teardrop', '#9be37a', '#123d2a'],
  ];
  let track = 0, playing = true;
  /** Обложка: градиент и пластинка - картинкой data:, как прислал бы плагин */
  const cover = ([title, a, b]: [string, string, string]): string => 'data:image/svg+xml;base64,' + btoa(String.fromCharCode(...new TextEncoder().encode(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient></defs>` +
    `<rect width="120" height="120" fill="url(#g)"/><circle cx="60" cy="60" r="34" fill="#111" opacity=".85"/><circle cx="60" cy="60" r="10" fill="${a}"/>` +
    `<text x="10" y="112" font-family="sans-serif" font-size="11" fill="#fff" opacity=".8">${title.slice(0, 16)}</text></svg>`)));
  const nowState = (): PluginKeyState => ({ title: TRACKS[track]![0], image: cover(TRACKS[track]!), on: playing, color: '#1db954', pattern: null });
  /** Экземпляры «Сейчас играет» (uid и светодиод) на странице */
  const nowOn = (page: number): { uid: string; led: number }[] => (config.pages[page]?.keys || []).flatMap(b => [b.press, b.tap, b.hold, b.release].flat())
    .flatMap(a => (a.type === 'plugin' && a.plugin === SPOTIFY && a.action === 'nowPlaying' ? [{ uid: a.uid, led: a.led ?? 0 }] : []));
  const nowAll = (): string[] => config.pages.flatMap((_, i) => nowOn(i).map(x => x.uid));
  function sendNow(): void {
    for (const uid of nowAll()) emit('plugin_state', { uid, plugin: SPOTIFY, state: nowState() });
    push();
  }
  setInterval(() => { track = (track + 1) % TRACKS.length; sendNow(); }, 8000);

  // ---------- светомузыка: кадры, как прислала бы программа (music.rs), только из придуманного звука ----------
  let music: Extract<Action, { type: 'music' }> | null = null;   // включили кнопкой: как светиться
  setInterval(() => {
    const on = !!music && status.connected && status.fill === 'off';
    if (on !== status.music) { status.music = on; push(); }
    if (on && live) emit('music', musicFrame(music!, (Date.now() - START) / 1000));
  }, 25);

  // ---------- режим разработчика: папки разработки и журнал плагина ----------
  const COUNTER = 'com.example.counter', COUNTER_DIR = '~/Projects/deckling/counter', HELLO_DIR = '~/Projects/deckling/hello';
  const dev: DevMode = { on: true, folders: [COUNTER_DIR] };
  /** Список для окна: установленные и (в режиме разработчика) из папок - как plugins::list */
  const plugins = (): PluginInfo[] => [...installed, ...(dev.on ? dev.folders.flatMap(f => (DEMO_DEV[f] ? [DEMO_DEV[f]!] : [])) : [])];
  const devChanged = () => { emit('dev', clone(dev)); emit('plugins', clone(plugins())); };
  const plog: PluginLogLine[] = [];
  let live = false; // события - только после подмены связи (mockIPC ниже)
  const pl = (plugin: string, text: string, level = 'info', app = false, at = Date.now()): PluginLogLine => {
    const l = { at, level, plugin, app, text };
    plog.push(l);
    if (dev.on && live) emit('plugin_log', l);
    return l;
  };
  pl(COUNTER, COUNTER + ' 0.1.0: process started', 'info', true, t0() - 95e3);
  pl(COUNTER, COUNTER + ': ready', 'info', true, t0() - 94e3);
  let count = 6;
  for (let i = 1; i <= count; i++) {
    if (i === count) pl(COUNTER, 'TypeError: cannot read property \'goal\' of undefined\n    at show (src/plugin.ts:21:30)\n    at run (src/plugin.ts:39:9)', 'error', false, t0() - 20e3);
    pl(COUNTER, 'key 4: ' + i, 'debug', false, t0() - (90 - i * 12) * 1e3);
  }
  setInterval(() => { if (dev.on && dev.folders.includes(COUNTER_DIR)) pl(COUNTER, 'key 4: ' + ++count, 'debug'); }, 6000);
  const reloaded = (id: string) => {
    pl(id, id + ': stopping (installed, removed or reloaded)', 'info', true);
    pl(id, id + ' 0.1.0: process started', 'info', true);
    pl(id, id + ': ready', 'info', true);
  };
  const PLAYLISTS: PluginOption[] = [
    ['spotify:playlist:37i9dQZF1DXcBWIGoYBM5M', 'Today’s Top Hits', '50 треков'], ['spotify:playlist:37i9dQZF1DX0XUsuxWHRQd', 'RapCaviar', '50 треков'],
    ['spotify:playlist:4kZ2n2gqX1JmQaFQxHnP1r', 'Для работы', '128 треков'], ['spotify:playlist:2y3ZuE8mT6wVgN1bPqK0sA', 'В дорогу', '74 трека'],
  ].map(([value, label, hint]) => ({ value: value!, label: label!, hint: hint!, icon: null, group: null, keywords: null, fields: [] }));
  const VAULTS: PluginOption[] = [
    { value: 'Заметки', label: 'Заметки', hint: '~/Documents/Заметки', icon: null, group: null, keywords: null, fields: [] },
    { value: 'Работа', label: 'Работа', hint: '~/Work/Работа', icon: null, group: null, keywords: null, fields: [] },
  ];

  // ---------- каталог: проверен три часа назад; скачанное - путь, как его вернула бы программа ----------
  let checked = Date.now() - 3 * 3600e3;
  const downloads: Record<string, { id: string; version: string }> = {};
  const catalogState = (): CatalogState => ({ checked, checking: false, error: null, plugins: demoCatalog(installed) });
  const catalogChanged = () => { if (live) emit('catalog', catalogState()); };

  function pageDots(): number[] {
    const n = config.pages.length, out = [0, 0, 0, 0, 0];
    if (n < 2) return out;
    for (let i = 0; i < Math.min(n, 5); i++) out[i] = dim(num(config.pages[i]!.color));
    const p = config.pages[status.page];
    if (p) out[status.page % 5] = num(p.color);
    return out;
  }
  function strip(): LedLook[] {
    if (!status.connected) return [];
    if (status.fill === 'white') return Array(5).fill(solid(0xFFFFFF));
    if (status.fill === 'palette') return PALETTE.map(solid);
    const p = config.pages[status.page];
    const base = p && p.leds ? p.leds.map(look) : pageDots().map(solid);
    // слой плагинов: светодиод «Сейчас играет» на открытой странице, пока играет (под индикаторами)
    if (playing) for (const n of nowOn(status.page)) if (n.led >= 1 && n.led <= 5) base[n.led - 1] = solid(0x1DB954);
    const out = base.map((l, i) => indicators[i + 1] || l);
    return holdLeds ? out.map((l, i) => holdLeds![i] || l) : out;
  }
  function push(): void {
    status.leds = strip();
    status.dots = status.connected ? pageDots() : [];
    emit('status', clone(status));
  }

  /** Кадр светомузыки в момент t, с: полосы качаются каждая в своём темпе, бочка дважды в секунду - в басе и пульсе */
  function musicFrame(m: Extract<Action, { type: 'music' }>, t: number): number[] {
    const kick = Math.exp(-(t % 0.5) / 0.12), one = num(m.color);
    const band = (i: number) => Math.min(1, i ? 0.35 + 0.35 * Math.sin(t * (2.1 + i * 1.3) + i * 2) + 0.3 * Math.sin(t * 7.7 * i) : kick);
    const paint = (c: number, b: number) => { const g = Math.max(0, Math.min(1, b)) ** 2; return g < 0.01 ? 0 : [16, 8, 0].reduce((s, sh) => s | (Math.round((c >> sh & 255) * g) << sh), 0); };
    const hue = (h: number) => { const f = (n: number) => { const k = (n + h / 60) % 6; return Math.round(255 * (1 - Math.max(0, Math.min(k, 4 - k, 1)))); }; return f(5) << 16 | f(3) << 8 | f(1); };
    const pick = (h: number) => (m.rainbow ? hue(h) : one);
    if (m.style === 'level') { const x = (0.55 + 0.25 * Math.sin(t * 1.7) + 0.2 * kick) * 5; return [120, 95, 60, 30, 0].map((h, i) => paint(pick(h), x - i)); }
    if (m.style === 'pulse') return Array(5).fill(paint(pick(Math.floor(t / 0.5) * 67), Math.max(kick, 0.2)));
    return [0, 35, 120, 200, 275].map((h, i) => paint(pick(h), band(i)));
  }

  function t0(): number { return START; }
  const LOG: LogLine[] = [];
  function log(text: string, level: LogLine['level'] = 'info', at = Date.now()): LogLine {
    const l = { at, level, text };
    LOG.push(l);
    if (LOG.length > 300) LOG.shift();
    return l;
  }
  const say = (text: string, level?: LogLine['level']) => { emit('log', log(text, level)); };
  for (let i = 0; i < 120; i++) log('Кнопка ' + (1 + i % 4) + ' · main: нажатие → действие номер ' + i, i % 17 ? 'info' : 'warn', START - (120 - i) * 3000);
  const BLOG: string[] = [];
  for (let i = 0; i < 200; i++) BLOG.push('[00:0' + (i % 10) + ':00.000] INFO Кнопка ' + (1 + i % 6) + ' нажата');

  function run(list: Action[], what: string): void {
    if (!list.length) return;
    say(what + ' → ' + list.map(a => a.type).join(', '));
    for (const a of list) {
      if (a.type === 'led') {
        for (const i of a.led ? [a.led] : [1, 2, 3, 4, 5]) {
          const on = a.mode === 'on' || (a.mode !== 'off' && !indicators[i]);
          if (on) indicators[i] = look(a); else delete indicators[i];
        }
      } else if (a.type === 'ledsAuto') indicators = {};
      else if (a.type === 'music') music = a.mode === 'on' || (a.mode !== 'off' && !music) ? clone(a) : null;
      else if (a.type === 'plugin' && a.plugin === SPOTIFY && a.action === 'nowPlaying') { playing = !playing; sendNow(); }
    }
    push();
  }
  const pressed: Record<number, { page: number; held: boolean; timer?: ReturnType<typeof setTimeout> }> = {};
  function keyDown(k: number): void {
    if (pressed[k]) return;
    const page = status.page, bnd = config.pages[page]!.keys[k - 1]!;
    const place = 'Кнопка ' + k + ' · ' + config.pages[page]!.name;
    emit('key', { k, e: 'down', p: page });
    const st: { page: number; held: boolean; timer?: ReturnType<typeof setTimeout> } = { page, held: false };
    pressed[k] = st;
    st.timer = setTimeout(() => {
      st.held = true;
      emit('key', { k, e: 'hold', p: page });
      // светодиод в удержании горит, пока держат (как в программе)
      const leds = bnd.hold.filter((a): a is Extract<Action, { type: 'led' }> => a.type === 'led');
      if (leds.length) {
        holdLeds = [null, null, null, null, null];
        for (const a of leds) for (const i of a.led ? [a.led] : [1, 2, 3, 4, 5]) holdLeds[i - 1] = look(a);
        push();
      }
      say(place + ': удержание');
    }, holdMsOf(bnd, config.device.holdMs));
    run(bnd.press, place + ': нажатие');
  }
  function keyUp(k: number): void {
    const st = pressed[k];
    if (!st) return;
    delete pressed[k];
    clearTimeout(st.timer);
    const pg = config.pages[st.page]!, bnd = pg.keys[k - 1]!, place = 'Кнопка ' + k + ' · ' + pg.name;
    emit('key', { k, e: 'up', p: st.page });
    if (holdLeds) { holdLeds = null; push(); }
    if (!st.held || !bnd.hold.length) run(bnd.tap, place + ': короткое нажатие');
    run(bnd.release, place + ': отпускание');
  }
  window.__deck = { keyDown, keyUp, push, say };
  // клавиши 1-6 - кнопки платы (кроме полей ввода)
  const field = () => /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement?.tagName || '');
  addEventListener('keydown', e => { if (/^Digit[1-6]$/.test(e.code) && !e.metaKey && !e.ctrlKey && !field()) keyDown(+e.code.slice(5)); });
  addEventListener('keyup', e => { if (/^Digit[1-6]$/.test(e.code)) keyUp(+e.code.slice(5)); });

  type Handlers = { [K in keyof Commands]?: (a: NonNullable<Commands[K][0]>) => Commands[K][1] | Promise<Commands[K][1]> };
  const cmds: Handlers = {
    get_state: () => {
      push();
      return {
        config: clone(config), status: clone(status), log: LOG.slice(),
        configPath: '~/Library/Application Support/local.streamdeck.host/config.json',
        shotFolder: '~/Pictures/Screenshots', logDir: '~/Library/Logs/local.streamdeck.host', version: '0.9.3',
        firmware: { fw: FWID, built: Date.now() - 2 * 3600e3, size: 1218560 },
        glass: window.__DEMO_OPTS?.glass ?? 'demo', titlebar: '', keep: '', plugins: clone(plugins()),
        pluginStates: nowAll().map(uid => ({ uid, plugin: SPOTIFY, state: nowState() })),
        pluginRuntime: [{ id: SPOTIFY, running: true, paused: null }, { id: COUNTER, running: true, paused: null }],
        dev: clone(dev),
        catalog: catalogState(),
      };
    },
    save_config: a => { config = clone(a.config); push(); },
    set_page: a => { status.page = a.page; push(); },
    set_fill: a => { status.fill = a.fill; push(); },
    test_actions: a => { run(a.actions, a.what); },
    capture_hotkeys: () => true,
    check_keyboard: () => true,
    list_ports: () => [{ name: PORT, deck: true, label: 'USB JTAG/serial debug unit' }],
    list_input_sources: () => [{ id: 'com.apple.keylayout.ABC', name: 'ABC' }, { id: 'com.apple.keylayout.RussianWin', name: 'Русская — ПК' }],
    list_monitors: () => [{ id: 'mon-a', n: 1, name: 'Studio Display', x: 0, y: 0, width: 2560, height: 1440, primary: true, hdr: false }],
    get_autostart: () => true,
    set_autostart: () => undefined,
    read_board_log: async () => { await wait(100); return BLOG.join('\n'); },
    set_blur: () => undefined,
    pick_file: a => (a.extensions.includes('deckling') ? DEMO_FILE : '~/Documents/note.md'),
    pick_folder: a => (a?.title?.includes('плагина') ? HELLO_DIR : '~/Pictures/Screenshots'),
    list_plugins: () => clone(plugins()),
    catalog_check: async () => {
      emit('catalog', { ...catalogState(), checking: true });
      await wait(700);
      checked = Date.now();
      return catalogState();
    },
    catalog_download: async a => {
      const e = demoCatalog(installed).find(x => x.id === a.id);
      if (!e) return Promise.reject('В каталоге нет плагина ' + a.id);
      await wait(600);
      const path = '~/Library/Caches/streamdeck-catalog/' + a.id.split('.').pop() + '-' + e.version + '.deckling';
      downloads[path] = { id: e.id, version: e.version };
      return path;
    },
    opened_files: () => [],
    read_plugin: a => {
      const d = downloads[a.path];
      if (d) {
        const plugin = demoFromCatalog(d.id, d.version)!, old = installed.find(p => p.id === d.id);
        return { plugin, installed: old?.version ?? null, added: plugin.permissions.filter(x => !old?.permissions.some(o => o.id === x.id)).map(x => x.id) };
      }
      const have = installed.find(p => p.id === DEMO_MEETINGS.plugin.id);
      if (have) throw new Error('Плагин ' + have.name + ' ' + have.version + ' уже установлен');
      return clone(DEMO_MEETINGS);
    },
    install_plugin: async a => {
      await wait(300);
      const d = downloads[a.path];
      if (d) {
        const p = demoFromCatalog(d.id, d.version)!, old = installed.find(x => x.id === d.id);
        installed = [...installed.filter(x => x.id !== d.id), p].sort((x, y) => x.id.localeCompare(y.id));
        say('Плагин ' + p.name + (old ? ' обновлён с ' + old.version + ' до ' + p.version : ' ' + p.version + ' установлен'));
        catalogChanged();
        return clone(p);
      }
      installed = [...installed.filter(p => p.id !== DEMO_MEETINGS.plugin.id), clone(DEMO_MEETINGS.plugin)].sort((a, b) => a.id.localeCompare(b.id));
      say('Плагин ' + DEMO_MEETINGS.plugin.name + ' ' + DEMO_MEETINGS.plugin.version + ' установлен');
      return clone(DEMO_MEETINGS.plugin);
    },
    plugin_list: async a => {
      await wait(450);
      if (a.list === 'vaults' && a.plugin === OBSIDIAN) return clone(VAULTS);
      if (a.list === 'commands' && a.plugin === 'deckling.raycast') return clone(DEMO_RAYCAST);
      if (a.list === 'playlists' && a.plugin === SPOTIFY) {
        if (!accounts[SPOTIFY]?.includes('account')) return Promise.reject('Чтобы выбрать из списка, войди в Spotify на вкладке «Плагины» — или вставь ссылку сам');
        return clone(PLAYLISTS);
      }
      return Promise.reject('в коде плагина нет списка «' + a.list + '»');
    },
    plugin_secrets: a => ({ secrets: secretKeys[a.id] || [], accounts: accounts[a.id] || [] }),
    set_plugin_secret: a => {
      const l = (secretKeys[a.id] || []).filter(k => k !== a.key);
      secretKeys[a.id] = a.value ? [...l, a.key] : l;
    },
    plugin_sign_in: async a => {
      await wait(1800);   // человек входит в браузере
      accounts[a.id] = [...(accounts[a.id] || []).filter(k => k !== a.key), a.key];
      say('Плагин Spotify: вход выполнен');
    },
    plugin_sign_out: a => {
      accounts[a.id] = (accounts[a.id] || []).filter(k => k !== a.key);
      say('Плагин Spotify: выход из аккаунта');
    },
    restart_plugin: a => reloaded(a.id),
    dev_set: a => { dev.on = a.on; devChanged(); },
    dev_link: a => {
      if (!dev.folders.includes(a.folder)) dev.folders.push(a.folder);
      devChanged();
      const p = DEMO_DEV[a.folder];
      if (p) { pl(p.id, 'plugin ' + p.id + ' ' + p.version + ' loaded from ' + a.folder + ' (developer mode)', 'info', true); reloaded(p.id); }
      return p?.id || 'dev:' + a.folder;
    },
    dev_unlink: a => { dev.folders = dev.folders.filter(f => f !== a.folder); devChanged(); },
    dev_reload: a => { const p = DEMO_DEV[a.folder]; if (p) reloaded(p.id); emit('plugins', clone(plugins())); },
    plugin_log: a => clone(plog.filter(l => l.plugin === a.id).slice(-300)),
    remove_plugin: a => {
      const p = installed.find(x => x.id === a.id);
      installed = installed.filter(x => x.id !== a.id);
      catalogChanged();
      say('Плагин ' + (p?.name || a.id) + ' удалён. Кнопки с его действиями остались: они заработают, если поставить его снова');
    },
  };
  mockIPC((cmd, args) => {
    const f = (cmds as Record<string, (a: unknown) => unknown>)[cmd];
    return f ? f(args || {}) : null;
  }, { shouldMockEvents: true });
  live = true;
}
