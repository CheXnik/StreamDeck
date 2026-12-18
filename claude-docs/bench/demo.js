// Подмена window.__TAURI__ для замеров (по мотивам demo.js из артифакта «StreamDeck — окно программы»).
// Настройки - window.__CFG (настоящие настройки пользователя), если есть.
(() => {
  'use strict';
  const clone = o => JSON.parse(JSON.stringify(o));
  const wait = ms => new Promise(r => setTimeout(r, ms));
  const handlers = {};
  const emit = (ev, payload) => (handlers[ev] || []).forEach(f => f({ payload }));
  const ui = name => (typeof window[name] === 'function' ? window[name] : () => {});
  const FWID = '3f9a1c72e4b0d815';
  const PORT = '/dev/cu.usbmodem1101';
  let config = clone(window.__CFG);
  let status = {
    connected: true, port: PORT, device: { name: 'StreamDeck', id: 'C3-5A1F', proto: 6, max: 8, fw: FWID },
    page: 0, problem: null, fill: 'off', leds: [], dots: [], keyboard: true, bt: true, flash: null, asleep: false,
  };
  const PAT = ['solid', 'blink', 'breathe', 'strobe', 'run'];
  const PALETTE = [0xFF0000, 0xFF6000, 0x00FF00, 0x0000FF, 0xFFFFFF];
  const num = c => parseInt(String(c || '#000000').slice(1), 16) || 0;
  const look = l => ({ c1: num(l.color), c2: num(l.color2), pat: Math.max(0, PAT.indexOf(l.pattern)), ms: l.ms || 1000 });
  const solid = c => ({ c1: c, c2: 0, pat: 0, ms: 1000 });
  const dim = c => [16, 8, 0].reduce((s, sh) => { const v = c >> sh & 255; return s | ((v ? ((v * 40) >> 8) + 1 : 0) << sh); }, 0);
  let indicators = {};
  let holdLeds = null;
  function pageDots() {
    const n = config.pages.length, out = [0, 0, 0, 0, 0];
    if (n < 2) return out;
    for (let i = 0; i < Math.min(n, 5); i++) out[i] = dim(num(config.pages[i].color));
    const p = config.pages[status.page];
    if (p) out[status.page % 5] = num(p.color);
    return out;
  }
  function strip() {
    if (!status.connected) return [];
    if (status.fill === 'white') return Array(5).fill(solid(0xFFFFFF));
    if (status.fill === 'palette') return PALETTE.map(solid);
    const p = config.pages[status.page];
    const base = p && p.leds ? p.leds.map(look) : pageDots().map(solid);
    const out = base.map((l, i) => indicators[i + 1] || l);
    return holdLeds ? out.map((l, i) => holdLeds[i] || l) : out;
  }
  function push() {
    status.leds = strip();
    status.dots = status.connected ? pageDots() : [];
    emit('status', clone(status));
  }
  const LOG = [];
  function log(text, level = 'info', at = Date.now()) {
    const l = { at, level, text };
    LOG.push(l);
    if (LOG.length > 300) LOG.shift();
    return l;
  }
  const say = (text, level) => emit('log', log(text, level));
  const t0 = Date.now();
  for (let i = 0; i < 120; i++) log('Кнопка ' + (1 + i % 4) + ' · main: нажатие → действие номер ' + i, i % 17 ? 'info' : 'warn', t0 - (120 - i) * 3000);
  const BLOG = [];
  for (let i = 0; i < 200; i++) BLOG.push('[00:0' + (i % 10) + ':00.000] INFO Кнопка ' + (1 + i % 6) + ' нажата');
  function describe(a) { return a.type; }
  function run(list, what) {
    if (!list.length) return;
    say(what + ' → ' + list.map(describe).join(', '));
    for (const a of list) {
      if (a.type === 'led') {
        const ids = a.led ? [a.led] : [1, 2, 3, 4, 5];
        for (const i of ids) {
          const on = a.mode === 'on' || (a.mode !== 'off' && !indicators[i]);
          if (on) indicators[i] = look(a); else delete indicators[i];
        }
      } else if (a.type === 'ledsAuto') indicators = {};
    }
    push();
  }
  const pressed = {};
  function keyDown(k) {
    const d = config.device;
    const page = status.page, bnd = config.pages[page].keys[k - 1];
    const place = 'Кнопка ' + k + ' · ' + config.pages[page].name;
    emit('key', { k, e: 'down', p: page });
    const st = pressed[k] = { page, held: false, timer: 0 };
    run(bnd.press, place + ': нажатие');
    st.timer = setTimeout(() => {
      st.held = true;
      emit('key', { k, e: 'hold', p: page });
      // светодиод в удержании горит, пока держат (как в программе)
      const leds = bnd.hold.filter(a => a.type === 'led');
      if (leds.length) {
        holdLeds = [null, null, null, null, null];
        for (const a of leds) for (const i of (a.led ? [a.led] : [1, 2, 3, 4, 5])) holdLeds[i - 1] = look(a);
        push();
      }
      say(place + ': удержание');
    }, d.holdMs);
  }
  function keyUp(k) {
    const st = pressed[k];
    if (!st) return;
    delete pressed[k];
    clearTimeout(st.timer);
    const pg = config.pages[st.page], bnd = pg.keys[k - 1], place = 'Кнопка ' + k + ' · ' + pg.name;
    emit('key', { k, e: 'up', p: st.page });
    if (holdLeds) { holdLeds = null; push(); }
    if (!st.held || !bnd.hold.length) run(bnd.tap, place + ': короткое нажатие');
    run(bnd.release, place + ': отпускание');
  }
  window.__deck = { keyDown, keyUp, push, say };
  const cmds = {
    get_state: () => {
      push();
      return {
        config: clone(config), status: clone(status), log: LOG.slice(),
        configPath: '~/Library/Application Support/local.streamdeck.host/config.json',
        shotFolder: '~/Pictures/Screenshots', logDir: '~/Library/Logs/local.streamdeck.host', version: '0.9.3',
        firmware: { fw: FWID, built: Date.now() - 2 * 3600e3, size: 1218560 },
      };
    },
    save_config: a => { config = clone(a.config); push(); },
    set_page: a => { status.page = a.page; push(); },
    set_fill: a => { status.fill = a.fill; push(); },
    test_actions: () => null,
    capture_hotkeys: () => true,
    check_keyboard: () => true,
    list_ports: () => [{ name: PORT, deck: true, label: 'USB JTAG/serial debug unit' }],
    list_input_sources: () => [{ id: 'com.apple.keylayout.ABC', name: 'ABC' }, { id: 'com.apple.keylayout.RussianWin', name: 'Русская — ПК' }],
    list_monitors: () => [{ id: 'mon-a', n: 1, name: 'Studio Display', x: 0, y: 0, width: 2560, height: 1440, primary: true }],
    get_autostart: () => true,
    set_autostart: () => null,
    read_board_log: async () => { await wait(100); return BLOG.join('\n'); },
  };
  window.__TAURI__ = {
    core: { invoke: (cmd, args) => { try { return Promise.resolve(cmds[cmd] ? cmds[cmd](args || {}) : null); } catch (e) { return Promise.reject(e); } } },
    event: { listen: (name, cb) => { (handlers[name] = handlers[name] || []).push(cb); return Promise.resolve(() => {}); } },
  };
})();
