// ================================================ // @deckling/sdk В ПРОЦЕССЕ ПЛАГИНА
// Модуль, который хост (mod.rs) даёт коду плагина под именем '@deckling/sdk': sd, SdError, definePlugin, action
// (../../../sdk/src/api.ts), и глобальные console, таймеры, TextEncoder/TextDecoder, atob/btoa, crypto (globals.d.ts).
// Он же - диспетчер: Rust зовёт слушателя (host.listen) с событиями программы (start, appear, run, end, list, stop),
// ответами на вызовы sd (op) и тиками таймеров (tick); ответы уходят через host.done, host.items, host.state…
//
// Всё, что трогает систему (файлы, сеть, AppleScript, команды, Связка ключей, действия программы), делает Rust и сам
// проверяет разрешения. Код плагина работает в этом же движке и может испортить этот файл, но не обойти проверки.
const host = globalThis.__host;
delete globalThis.__host;
const info = JSON.parse(host.info());
const WIN = info.os === 'windows';

// ---------- ошибки ----------
export class SdError extends Error {
  constructor(message, code = 'failed') {
    super(message);
    this.name = 'SdError';
    this.code = code;
  }
}

/** Ошибка -> { code, message } для программы: её текст покажет окно */
const fail = e => (e instanceof SdError ? { code: e.code, message: e.message }
  : { code: 'failed', message: e instanceof Error ? e.message : String(e) });
const failJson = e => JSON.stringify(fail(e));

// ---------- журнал ----------
const show = a => {
  if (typeof a === 'string') return a;
  if (a instanceof Error) return a.stack ? `${a.name}: ${a.message}\n${a.stack}`.trimEnd() : String(a);
  try { return JSON.stringify(a) ?? String(a); } catch { return String(a); }
};
const fmt = args => args.map(show).join(' ');
const logger = level => (...a) => host.log(level, fmt(a));
const log = Object.freeze({ debug: logger('debug'), info: logger('info'), warn: logger('warn'), error: logger('error') });
globalThis.console = Object.freeze({ debug: log.debug, log: log.info, info: log.info, warn: log.warn, error: log.error });

// ---------- вызовы sd: ответ придёт событием op ----------
const ops = new Map();
function call(name, args, bytes) {
  return new Promise((resolve, reject) => {
    const id = host.op(name, JSON.stringify(args ?? null), bytes ?? null);
    ops.set(id, { resolve, reject });
  });
}
function onOp(m, value) {
  const p = ops.get(m.id);
  if (!p) return;
  ops.delete(m.id);
  if (m.error) p.reject(new SdError(m.error.message, m.error.code));
  else p.resolve(value);
}

// ---------- таймеры: Rust будит в самый ранний срок (host.wake) ----------
const timers = new Map();
let timerId = 0;
const delay = ms => Math.min(Math.max(0, Number(ms) || 0), 2147483647);
function wake() {
  let at = Infinity;
  for (const t of timers.values()) if (t.at < at) at = t.at;
  host.wake(at === Infinity ? -1 : at);
}
globalThis.setTimeout = (fn, ms) => {
  const id = ++timerId;
  timers.set(id, { fn, at: Date.now() + delay(ms) });
  wake();
  return id;
};
globalThis.setInterval = (fn, ms) => {
  const id = ++timerId, every = Math.max(1, delay(ms));
  timers.set(id, { fn, at: Date.now() + every, every });
  wake();
  return id;
};
globalThis.clearTimeout = globalThis.clearInterval = id => { if (timers.delete(id)) wake(); };
if (typeof globalThis.queueMicrotask !== 'function') globalThis.queueMicrotask = fn => { Promise.resolve().then(fn); };
function tick() {
  const now = Date.now();
  for (const [id, t] of [...timers]) {
    if (t.at > now || !timers.has(id)) continue;
    if (t.every) t.at = now + t.every; else timers.delete(id);
    try { if (typeof t.fn === 'function') t.fn(); } catch (e) { log.error('таймер:', e); }
  }
  wake();
}

// ---------- байты и текст ----------
const view = b => (b instanceof Uint8Array ? b : ArrayBuffer.isView(b) ? new Uint8Array(b.buffer, b.byteOffset, b.byteLength) : new Uint8Array(b));
globalThis.TextEncoder = class TextEncoder {
  get encoding() { return 'utf-8'; }
  encode(s = '') { return host.utf8encode(String(s)); }
};
globalThis.TextDecoder = class TextDecoder {
  constructor(label = 'utf-8') { if (!/^utf-?8$/i.test(String(label))) throw new RangeError('TextDecoder: только utf-8'); }
  get encoding() { return 'utf-8'; }
  decode(b) { return b === undefined ? '' : host.utf8decode(view(b)); }
};
globalThis.btoa = s => {
  const str = String(s), bytes = new Uint8Array(str.length);
  for (let i = 0; i < str.length; i++) {
    const c = str.charCodeAt(i);
    if (c > 255) throw new Error('btoa: в строке есть знак не из одного байта');
    bytes[i] = c;
  }
  return host.b64encode(bytes);
};
globalThis.atob = s => {
  const b = host.b64decode(String(s));
  let out = '';
  for (let i = 0; i < b.length; i += 8192) out += String.fromCharCode(...b.subarray(i, i + 8192));
  return out;
};
globalThis.crypto = Object.freeze({
  getRandomValues(a) {
    if (!ArrayBuffer.isView(a) || a.byteLength > 65536) throw new TypeError('crypto.getRandomValues: целочисленный массив до 65536 байт');
    view(a).set(host.random(a.byteLength));
    return a;
  },
  randomUUID() {
    const b = host.random(16);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    const h = [...b].map(x => x.toString(16).padStart(2, '0')).join('');
    return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
  },
});

// ---------- пути: разделители этой ОС ----------
const SEP = WIN ? '\\' : '/';
const PARTS = WIN ? /[\\/]+/ : /\/+/;
// Сетевая папка (\\сервер\папка) и длинный путь (\\?\C:): две косые в начале - часть корня, схлопнуть их - уже другой путь
const NET = /^[\\/]{2}([^\\/]+)[\\/]+([^\\/]+)[\\/]*/;
/** Начало пути, выше которого «..» не поднимается: [корень, сколько знаков он занял] */
function rootOf(p, net = true) {
  if (!WIN) return p.startsWith('/') ? ['/', 1] : ['', 0];
  const n = net && NET.exec(p);
  if (n) return ['\\\\' + n[1] + '\\' + n[2] + '\\', n[0].length];
  const m = /^([a-zA-Z]:)?([\\/])?/.exec(p);
  return [(m[1] || '') + (m[2] ? '\\' : ''), m[0].length];
}
function normalize(p, net) {
  p = String(p);
  const [root, taken] = rootOf(p, net);
  const out = [];
  for (const s of p.slice(taken).split(PARTS)) {
    if (!s || s === '.') continue;
    if (s === '..') {
      if (out.length && out[out.length - 1] !== '..') out.pop();
      else if (!root) out.push('..');
      continue;
    }
    out.push(s);
  }
  return root + out.join(SEP) || root || '.';
}
const path = Object.freeze({
  join(...parts) {
    const list = parts.map(String).filter(x => x !== '');
    // сетевой путь - только если так начинается первая часть: join('/', 'a', 'b') - это \a\b, а не сервер «a»
    return normalize(list.join(SEP), /^[\\/]{2}[^\\/]/.test(list[0] || ''));
  },
  dirname(p) {
    const n = normalize(p), [root] = rootOf(n), i = n.lastIndexOf(SEP);
    if (i < root.length) return root || '.';
    return n.slice(0, i);
  },
  basename(p) {
    const parts = String(p).split(PARTS).filter(Boolean);
    return parts.length ? parts[parts.length - 1] : '';
  },
});

// ---------- что выполняется: sd.do из run - часть его списка ----------
const runs = new Set();      // run и end, которых программа сейчас ждёт
const holds = new Map();     // run в удержании -> функция на отпускание

// ---------- sd ----------
async function fetch(url, init = {}) {
  const body = init.body;
  const bytes = ArrayBuffer.isView(body) ? view(body) : undefined;
  const r = await call('fetch', { url: String(url), method: init.method, headers: init.headers,
    body: typeof body === 'string' ? body : undefined, timeout: init.timeout }, bytes);
  const data = r.body;
  return Object.freeze({
    url: r.url, status: r.status, ok: r.status >= 200 && r.status < 300, headers: Object.freeze(r.headers),
    text: async () => host.utf8decode(data),
    json: async () => JSON.parse(host.utf8decode(data)),
    bytes: async () => data.slice(),
  });
}

const fsCall = (fn, extra = {}) => p => call('fs', { fn, path: String(p), ...extra });
export const sd = Object.freeze({
  api: info.api,
  appVersion: info.appVersion,
  os: info.os,
  lang: info.lang,
  plugin: Object.freeze(info.plugin),
  settings: Object.freeze(info.settings),
  paths: Object.freeze(info.paths),
  path,
  do(actions) {
    const list = Array.isArray(actions) ? actions : [actions];
    return call('do', { actions: list, run: runs.size === 1 ? [...runs][0] : null });
  },
  fetch,
  applescript: (app, script, options = {}) => call('applescript', { app: String(app), script: String(script), launch: !!options.launch }),
  shell: (command, options = {}) => call('shell', { command: String(command), timeout: options.timeout }),
  fs: Object.freeze({
    readText: fsCall('readText'),
    readBytes: fsCall('readBytes'),
    writeText: (p, text) => call('fs', { fn: 'writeText', path: String(p), text: String(text) }),
    appendText: (p, text) => call('fs', { fn: 'appendText', path: String(p), text: String(text) }),
    list: fsCall('list'),
    stat: fsCall('stat'),
    mkdir: fsCall('mkdir'),
  }),
  storage: Object.freeze({
    get: async key => (await call('storage', { fn: 'get', key: String(key) })) ?? undefined,
    set: (key, value) => call('storage', { fn: 'set', key: String(key), value: value === undefined ? null : value }),
    delete: key => call('storage', { fn: 'delete', key: String(key) }),
    keys: () => call('storage', { fn: 'keys' }),
  }),
  secrets: Object.freeze({
    get: async key => (await call('secrets', { fn: 'get', key: String(key) })) ?? undefined,
    set: (key, value) => call('secrets', { fn: 'set', key: String(key), value: String(value) }),
    delete: key => call('secrets', { fn: 'delete', key: String(key) }),
  }),
  oauth: Object.freeze({
    redirectUri: info.redirectUri,
    token: async key => (await call('oauth', { key: String(key) })) ?? undefined,
  }),
  log,
  toDataUrl(bytes, type) {
    if (!['image/png', 'image/jpeg', 'image/svg+xml'].includes(type)) throw new TypeError('sd.toDataUrl: image/png, image/jpeg или image/svg+xml');
    return `data:${type};base64,${host.b64encode(view(bytes))}`;
  },
});

export const definePlugin = plugin => plugin;
export const action = handlers => handlers;

// ================================================ // ДИСПЕТЧЕР
let def = {};
const insts = new Map();    // uid видимого экземпляра -> { visible, stops, cleanup }
const states = new Map();   // uid -> последнее состояние

const handlers = id => def.actions?.[id];
const noCode = id => new SdError(`в коде плагина нет действия «${id}»`);

/** setState: слить с прошлым (null стирает поле, setState(null) - всё) и отдать программе */
function setState(uid, s) {
  if (s === null) {
    if (states.delete(uid)) host.state(uid, 'null');
    return;
  }
  if (typeof s !== 'object' || Array.isArray(s)) throw new TypeError('setState: нужен объект или null');
  const next = { ...(states.get(uid) || {}) };
  for (const [k, v] of Object.entries(s)) {
    if (v === null) delete next[k];
    else if (v !== undefined) next[k] = v;
  }
  host.state(uid, JSON.stringify(next));  // Rust проверит картинку и цвет; не так - бросит ошибку
  states.set(uid, next);
}

function context(m, trigger) {
  const uid = m.uid, inst = insts.get(uid);
  const ctx = {
    uid, action: m.action, settings: Object.freeze({ ...m.settings }), page: m.page, key: m.key,
    get visible() { return !!inst && inst.visible; },
    setState: s => setState(uid, s),
    every(ms, fn) {
      ms = Math.max(250, Number(ms) || 0);
      let on = true, timer = 0;
      const stop = () => { on = false; clearTimeout(timer); inst?.stops.delete(stop); };
      inst?.stops.add(stop);
      const step = async () => {
        if (!on) return;
        try { await fn(); } catch (e) { log.error(e); }
        if (on && ctx.visible) timer = setTimeout(step, ms); else stop();
      };
      step();
      return stop;
    },
  };
  if (trigger) ctx.trigger = trigger;
  return Object.freeze(ctx);
}

async function onStart(plugin) {
  def = plugin && typeof plugin === 'object' ? plugin : {};
  if (!plugin) log.warn('plugin.js ничего не экспортирует по умолчанию: export default definePlugin({ … })');
  const appear = Object.keys(def.actions || {}).filter(k => typeof def.actions[k]?.appear === 'function');
  try {
    if (typeof def.start === 'function') await def.start();
    host.ready(null, JSON.stringify(appear));
  } catch (e) {
    host.ready(failJson(e), '[]');
  }
}

async function onAppear(m) {
  onDisappear(m.uid);   // уже был виден (настройки поменялись) - сначала закончить старое
  const h = handlers(m.action);
  if (typeof h?.appear !== 'function') return;
  const inst = { visible: true, stops: new Set(), cleanup: null };
  insts.set(m.uid, inst);
  try {
    const c = await h.appear(context(m));
    if (typeof c === 'function') {
      if (inst.visible) inst.cleanup = c;
      else await c();
    }
  } catch (e) {
    log.error(e);
  }
}

function onDisappear(uid) {
  const inst = insts.get(uid);
  if (!inst) return;
  insts.delete(uid);
  inst.visible = false;
  for (const stop of [...inst.stops]) stop();
  const c = inst.cleanup;
  inst.cleanup = null;
  if (c) Promise.resolve().then(c).catch(e => log.error(e));
}

async function onRun(m) {
  const h = handlers(m.action);
  if (typeof h?.run !== 'function') return host.done(m.id, failJson(noCode(m.action)), false);
  runs.add(m.id);
  try {
    const r = await h.run(context(m, m.trigger));
    const hold = m.trigger === 'hold' && typeof r === 'function';
    if (hold) holds.set(m.id, r);
    host.done(m.id, null, hold);
  } catch (e) {
    host.done(m.id, failJson(e), false);
  } finally {
    runs.delete(m.id);
  }
}

async function onEnd(m) {
  const f = holds.get(m.run);
  holds.delete(m.run);
  runs.add(m.id);
  try {
    if (f) await f();
    host.done(m.id, null, false);
  } catch (e) {
    host.done(m.id, failJson(e), false);
  } finally {
    runs.delete(m.id);
  }
}

async function onList(m) {
  const f = def.lists?.[m.list];
  if (typeof f !== 'function') return host.items(m.id, null, failJson(new SdError(`в коде плагина нет списка «${m.list}»`)));
  try {
    const items = await f(Object.freeze({ list: m.list, action: m.action ?? undefined, settings: Object.freeze({ ...m.settings }) }));
    host.items(m.id, JSON.stringify(Array.isArray(items) ? items : []), null);
  } catch (e) {
    host.items(m.id, null, failJson(e));
  }
}

async function onStop() {
  for (const uid of [...insts.keys()]) onDisappear(uid);
  try {
    if (typeof def.stop === 'function') await def.stop();
  } catch (e) {
    log.error(e);
  }
  host.exit();
}

host.listen((m, value) => {
  switch (m.t) {
    case 'op': return onOp(m, value);
    case 'tick': return tick();
    case 'start': return onStart(value);
    case 'appear': return onAppear(m);
    case 'disappear': return onDisappear(m.uid);
    case 'run': return onRun(m);
    case 'end': return onEnd(m);
    case 'list': return onList(m);
    case 'stop': return onStop();
    case 'forget': runs.delete(m.id); holds.delete(m.id); return;   // run прерван (JS без паузы дольше 1 с)
  }
});
