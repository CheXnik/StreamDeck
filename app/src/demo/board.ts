// ================================================ // НЕНАСТОЯЩАЯ ПЛАТА
// Окно без программы: в браузере (npm run demo), в артефакте с дизайном, в сценарии снимков и на стенде замеров.
// Подменяет связь с программой (@tauri-apps/api/mocks) и ведёт себя, как программа с платой на связи: команды окна,
// события status / key / log, лента с узорами и индикаторами, журнал платы. Клавиши 1-6 нажимают кнопки платы.
// window.__CFG - свои настройки (стенд берёт настоящий config.json), window.__DEMO_OPTS.glass - '' без стекла
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import type { Commands } from '../api/tauri';
import type { Action } from '../gen/Action';
import type { Config } from '../gen/Config';
import type { LedLook } from '../gen/LedLook';
import type { LogLine } from '../gen/LogLine';
import type { Status } from '../gen/Status';
import type { PluginInfo } from '../gen/PluginInfo';
import { DEMO_CONFIG } from './config';
import { DEMO_FILE, DEMO_MEETINGS, DEMO_PLUGINS } from './plugins';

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

export function installDemo(): void {
  let config = clone(window.__CFG || DEMO_CONFIG);
  config.plugins ||= {};   // настройки стенда - из старой версии, без раздела плагинов
  let plugins: PluginInfo[] = clone(DEMO_PLUGINS);
  const status: Status = {
    connected: true, port: PORT, device: { name: 'StreamDeck', id: 'C3-5A1F', proto: 6, max: 8, fw: FWID },
    page: 0, problem: null, fill: 'off', leds: [], dots: [], keyboard: true, bt: true, flash: null, asleep: false,
  };
  let indicators: Record<number, LedLook> = {};
  let holdLeds: (LedLook | null)[] | null = null;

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
    const out = base.map((l, i) => indicators[i + 1] || l);
    return holdLeds ? out.map((l, i) => holdLeds![i] || l) : out;
  }
  function push(): void {
    status.leds = strip();
    status.dots = status.connected ? pageDots() : [];
    emit('status', clone(status));
  }

  const LOG: LogLine[] = [];
  function log(text: string, level: LogLine['level'] = 'info', at = Date.now()): LogLine {
    const l = { at, level, text };
    LOG.push(l);
    if (LOG.length > 300) LOG.shift();
    return l;
  }
  const say = (text: string, level?: LogLine['level']) => { emit('log', log(text, level)); };
  const t0 = Date.now();
  for (let i = 0; i < 120; i++) log('Кнопка ' + (1 + i % 4) + ' · main: нажатие → действие номер ' + i, i % 17 ? 'info' : 'warn', t0 - (120 - i) * 3000);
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
    }, config.device.holdMs);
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
        glass: window.__DEMO_OPTS?.glass ?? 'demo', titlebar: '', plugins: clone(plugins),
      };
    },
    save_config: a => { config = clone(a.config); push(); },
    set_page: a => { status.page = a.page; push(); },
    set_fill: a => { status.fill = a.fill; push(); },
    test_actions: () => undefined,
    capture_hotkeys: () => true,
    check_keyboard: () => true,
    list_ports: () => [{ name: PORT, deck: true, label: 'USB JTAG/serial debug unit' }],
    list_input_sources: () => [{ id: 'com.apple.keylayout.ABC', name: 'ABC' }, { id: 'com.apple.keylayout.RussianWin', name: 'Русская — ПК' }],
    list_monitors: () => [{ id: 'mon-a', n: 1, name: 'Studio Display', x: 0, y: 0, width: 2560, height: 1440, primary: true, hdr: false }],
    list_raycast: () => null,
    get_autostart: () => true,
    set_autostart: () => undefined,
    read_board_log: async () => { await wait(100); return BLOG.join('\n'); },
    set_blur: () => undefined,
    pick_file: a => (a.extensions.includes('deckling') ? DEMO_FILE : '~/Documents/note.md'),
    list_plugins: () => clone(plugins),
    read_plugin: () => {
      const have = plugins.find(p => p.id === DEMO_MEETINGS.plugin.id);
      if (have) throw new Error('Плагин ' + have.name + ' ' + have.version + ' уже установлен');
      return clone(DEMO_MEETINGS);
    },
    install_plugin: async () => {
      await wait(300);
      plugins = [...plugins.filter(p => p.id !== DEMO_MEETINGS.plugin.id), clone(DEMO_MEETINGS.plugin)].sort((a, b) => a.id.localeCompare(b.id));
      say('Плагин ' + DEMO_MEETINGS.plugin.name + ' ' + DEMO_MEETINGS.plugin.version + ' установлен');
      return clone(DEMO_MEETINGS.plugin);
    },
    remove_plugin: a => {
      const p = plugins.find(x => x.id === a.id);
      plugins = plugins.filter(x => x.id !== a.id);
      say('Плагин ' + (p?.name || a.id) + ' удалён. Кнопки с его действиями остались: они заработают, если поставить его снова');
    },
  };
  mockIPC((cmd, args) => {
    const f = (cmds as Record<string, (a: unknown) => unknown>)[cmd];
    return f ? f(args || {}) : null;
  }, { shouldMockEvents: true });
}
