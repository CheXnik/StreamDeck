// ================================================ // ПЛАГИНЫ ДЕМО
// Установлены настоящие Obsidian, Spotify, Claude Code и Raycast из ../plugins (их манифесты и значки): программы нет,
// поэтому манифест в PluginInfo переводит этот файл - упрощённо, как plugins.rs (тексты по-русски, разрешения словами).
// Команды Raycast для его формы - настоящие встроенные (plugins/raycast/src/builtins.ts) и пара вымышленных из магазина.
// Каталог - настоящий plugins/catalog.json; у Spotify в нём (только в демо) версия 1.2.0 - видно «Обновить».
// Что отвечает их код (списки, «Сейчас играет», вход) - в board.ts.
// «Установить из файла…» в демо предлагает вымышленный плагин «Созвоны» - с разрешением keyboard, чтобы было видно
// предупреждение в окне установки, и программой (Zoom), которой «нет на компьютере».
// Режим разработчика: «Счётчик» из sdk/examples/counter подключён папкой, «Подключить папку…» подключает «Привет, мир»
// (sdk/examples/hello)
import type { CatalogPlugin } from '../gen/CatalogPlugin';
import type { PluginField } from '../gen/PluginField';
import type { PluginInfo } from '../gen/PluginInfo';
import type { PluginOption } from '../gen/PluginOption';
import type { PluginPreview } from '../gen/PluginPreview';
import { MAC } from '../lib/platform';
import catalogJson from '../../../plugins/catalog.json?raw';
import claudeIcon from '../../../plugins/claude-code/icon.svg?raw';
import claude from '../../../plugins/claude-code/manifest.json?raw';
import raycastIcon from '../../../plugins/raycast/icon.svg?raw';
import raycast from '../../../plugins/raycast/manifest.json?raw';
import { RAYCAST } from '../../../plugins/raycast/src/builtins';
import counterIcon from '../../../sdk/examples/counter/icon.svg?raw';
import counter from '../../../sdk/examples/counter/manifest.json?raw';
import helloIcon from '../../../sdk/examples/hello/icon.svg?raw';
import hello from '../../../sdk/examples/hello/manifest.json?raw';
import obsidianIcon from '../../../plugins/obsidian/icon.svg?raw';
import obsidian from '../../../plugins/obsidian/manifest.json?raw';
import spotifyIcon from '../../../plugins/spotify/icon.svg?raw';
import spotify from '../../../plugins/spotify/manifest.json?raw';

type Text = string | Record<string, string>;
type Step = { type: string; voice?: unknown };
interface ManifestField { key: string; type: string; label: Text; hint?: Text; required?: boolean; default?: PluginField['default']; placeholder?: Text; multiline?: boolean;
  min?: number; max?: number; step?: number; unit?: Text; options?: { value: string; label: Text; hint?: Text }[] | { list: string }; custom?: boolean; extensions?: string[]; os?: string[] }
interface Manifest { id: string; name: Text; version: string; os: ('mac' | 'windows')[]; description?: Text; author?: string; homepage?: string; color?: string;
  app?: { name: string; bundleId?: string }; permissions?: string[]; main?: string; settings?: ManifestField[];
  actions: { id: string; name: Text; description?: Text; os?: string[]; fields?: ManifestField[]; indicator?: boolean; run?: Step[] | { mac?: Step[]; windows?: Step[] } }[] }

/** Адрес возврата входа OAuth - как oauth::REDIRECT в программе */
export const DEMO_REDIRECT = 'http://127.0.0.1:47391/callback';

const OS = MAC ? 'mac' : 'windows';
const t = (x: Text | undefined): string | null => (x === undefined ? null : typeof x === 'string' ? x : x.ru || x.en || Object.values(x)[0] || null);
const svg = (s: string) => 'data:image/svg+xml;base64,' + btoa(String.fromCharCode(...new TextEncoder().encode(s)));

function words(m: Manifest, p: string): PluginInfo['permissions'][number] {
  if (p === 'keyboard') return { id: p, text: 'Нажимать клавиши и печатать текст в любой программе', warn: 'Это столько же, сколько может человек за клавиатурой' };
  if (p === 'shell') return { id: p, text: 'Выполнять команды на этом компьютере', warn: 'Это полный доступ к файлам и программам' };
  const [kind, rest = ''] = p.split(/:(.*)/s);
  if (kind === 'open') return { id: p, text: 'Открывать ссылки ' + rest + '://', warn: null };
  if (kind === 'applescript') return { id: p, text: 'Управлять программой ' + (m.app?.bundleId === rest ? m.app.name : rest), warn: null };
  if (kind === 'net') return { id: p, text: 'Обращаться к ' + rest, warn: null };
  if (kind === 'fs.read' || kind === 'fs.write') {
    const path = rest.replace('{appData}', MAC ? 'Application Support' : 'AppData').replace('{home}', '~').replace('{documents}', 'Документы');
    return { id: p, text: (kind === 'fs.read' ? 'Читать ' : 'Читать и менять файлы в ') + path, warn: null };
  }
  return { id: p, text: p, warn: null };
}

const field = (f: ManifestField): PluginField => ({
  key: f.key, type: f.type, label: t(f.label)!, hint: t(f.hint), required: !!f.required, default: f.default ?? null, placeholder: t(f.placeholder),
  multiline: !!f.multiline, min: f.min ?? null, max: f.max ?? null, step: f.step ?? null, unit: t(f.unit),
  options: Array.isArray(f.options) ? f.options.map(o => ({ value: o.value, label: t(o.label)!, hint: t(o.hint) })) : [],
  list: f.options && !Array.isArray(f.options) ? f.options.list : null,
  custom: !!f.custom, extensions: f.extensions || [], redirect: f.type === 'oauth' ? DEMO_REDIRECT : null,
});
const here = (f: ManifestField) => !f.os || f.os.includes(OS);

function info(json: string, icon: string): PluginInfo {
  const m = JSON.parse(json) as Manifest;
  return {
    id: m.id, name: t(m.name)!, version: m.version, description: t(m.description), author: m.author || null, homepage: m.homepage || null,
    color: m.color || null, icon: svg(icon), os: m.os, app: m.app?.name || null, problem: null,
    permissions: (m.permissions || []).map(p => words(m, p)),
    actions: m.actions.map(a => {
      const steps = Array.isArray(a.run) ? a.run : a.run?.[OS];
      return {
        id: a.id, name: t(a.name)!, description: t(a.description), icon: null,
        here: (a.os || m.os).includes(OS) && (!!steps || !!m.main),
        keyboard: steps ? steps.some(s => s.type === 'hotkey' || s.type === 'text' || s.type === 'raycast')
          : !!m.permissions?.some(p => p === 'keyboard' || p === 'open:raycast'),
        voice: !!steps?.some(s => s.type === 'claude' && s.voice !== false),
        indicator: !!a.indicator,
        fields: (a.fields || []).filter(here).map(field),
      };
    }),
    settings: (m.settings || []).filter(here).map(field),
    code: !!m.main,
    dev: null, replaces: null, appMissing: false,
  };
}

export const DEMO_PLUGINS: PluginInfo[] = [info(claude, claudeIcon), info(obsidian, obsidianIcon), info(raycast, raycastIcon), info(spotify, spotifyIcon)];

// ---------- Raycast: команды для формы, как их строит код плагина ----------
const RC_IMAGES = import.meta.glob('../../../plugins/raycast/images/*.svg', { query: '?raw', import: 'default', eager: true }) as Record<string, string>;
const rcImage = (name: string): string => svg(name === 'raycast' ? raycastIcon : RC_IMAGES['../../../plugins/raycast/images/' + name + '.svg'] || raycastIcon);
const opt = (o: Partial<PluginOption> & { value: string; label: string }): PluginOption =>
  ({ hint: null, icon: null, group: null, keywords: null, fields: [], ...o });
const tile = (color: string, letter: string) => svg(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="${color}"/>` +
  `<text x="32" y="43" text-anchor="middle" font-family="sans-serif" font-size="30" font-weight="700" fill="#fff">${letter}</text></svg>`);
const textField = (key: string, label: string, required: boolean): PluginField => ({
  key, type: 'text', label, hint: null, required, default: null, placeholder: label, multiline: false, min: null, max: null, step: null, unit: null,
  options: [], list: null, custom: false, extensions: [], redirect: null,
});
const BACKGROUND: PluginField = { ...textField('background', 'В фоне', false), type: 'toggle', placeholder: null,
  hint: 'Без окна Raycast, как его запуск по расписанию. Некоторые расширения в фоне ничего не показывают.' };

export const DEMO_RAYCAST: PluginOption[] = [
  opt({ value: 'raycast://extensions/mattisssa/spotify-player/togglePlayPause', label: 'Toggle Play/Pause', group: 'Spotify Player', icon: tile('#1db954', 'S'), fields: [BACKGROUND] }),
  opt({ value: 'raycast://extensions/mattisssa/spotify-player/search', label: 'Search', group: 'Spotify Player', icon: tile('#1db954', 'S'),
    fields: [textField('arg_query', 'Query', true)] }),
  opt({ value: 'raycast://extensions/thomas/visual-studio-code/index', label: 'Search Recent Projects', group: 'Visual Studio Code', icon: tile('#2f80ed', 'V') }),
  ...RAYCAST.flatMap(([ext, group, icon, words, list]) => list.map(([name, label, args]) => opt({
    value: `raycast://extensions/raycast/${ext}/${name}`, label, group, keywords: words, icon: rcImage(icon),
    fields: (args || []).map(([n, l, req]) => textField('arg_' + n, l, !!req)),
  }))),
];

// ---------- каталог ----------
interface Entry { id: string; name: Text; description?: Text; author?: string; homepage?: string; color?: string; icon?: string; version: string;
  os: ('mac' | 'windows')[]; size: number; app?: { name: string; bundleId?: string }; permissions?: string[] }

/** Каталог для окна, как catalog.rs: установлено ли, можно ли обновить. Spotify - «новее» (только в демо) */
export function demoCatalog(installed: PluginInfo[]): CatalogPlugin[] {
  const list = (JSON.parse(catalogJson) as { plugins: Entry[] }).plugins;
  return list.map(e => {
    const version = e.id === 'deckling.spotify' ? '1.2.0' : e.version;
    const have = installed.find(p => p.id === e.id)?.version ?? null;
    const m = { id: e.id, name: e.name, version, os: e.os, app: e.app, actions: [] } as Manifest;
    return {
      id: e.id, name: t(e.name)!, description: t(e.description), author: e.author ?? null, homepage: e.homepage ?? null, color: e.color ?? null,
      icon: e.icon ?? null, version, os: e.os, size: e.size, app: e.app?.name ?? null, appMissing: false,
      permissions: (e.permissions || []).map(p => words(m, p)), installed: have, update: !!have && have !== version && version > have,
      problem: e.os.includes(OS) ? null : 'Только для ' + e.os.map(o => (o === 'mac' ? 'macOS' : 'Windows')).join(' и '),
    };
  });
}

/** Плагин из каталога, как его прочитал бы read_plugin после скачивания */
export function demoFromCatalog(id: string, version: string): PluginInfo | undefined {
  const p = DEMO_PLUGINS.find(x => x.id === id);
  return p && { ...p, version };
}

/** Папки разработки: что лежит в какой (как прочитала бы их программа) */
export const DEMO_DEV: Record<string, PluginInfo> = {
  '~/Projects/deckling/counter': { ...info(counter, counterIcon), dev: '~/Projects/deckling/counter' },
  '~/Projects/deckling/hello': { ...info(hello, helloIcon), dev: '~/Projects/deckling/hello' },
};

/** Чужой плагин из файла: только шаблоны с сочетаниями клавиш - поэтому разрешение keyboard и предупреждение */
const MEETINGS_ICON = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128"><defs><linearGradient id="b" x2="0" y2="1"><stop offset="0" stop-color="#5aa9ff"/><stop offset="1" stop-color="#1f6fe0"/></linearGradient></defs>
<rect width="128" height="128" rx="28" fill="url(#b)"/><rect x="26" y="42" width="54" height="44" rx="10" fill="#fff"/><path d="M84 56l20-12v40L84 72z" fill="#fff"/></svg>`;

export const DEMO_FILE = '~/Downloads/meetings-1.0.0.deckling';

export const DEMO_MEETINGS: PluginPreview = {
  installed: null,
  added: ['keyboard'],
  plugin: { ...info(JSON.stringify({
    id: 'com.example.meetings', name: { en: 'Meetings', ru: 'Созвоны' }, version: '1.0.0', os: ['mac', 'windows'], author: 'Иван Петров',
    app: { name: 'Zoom', bundleId: 'us.zoom.xos' },
    description: { ru: 'Микрофон, камера и выход из встречи одной кнопкой' }, permissions: ['keyboard'],
    actions: [
      { id: 'mic', name: { ru: 'Микрофон вкл/выкл' }, run: [{ type: 'hotkey', keys: 'cmd+shift+a' }] },
      { id: 'cam', name: { ru: 'Камера вкл/выкл' }, run: [{ type: 'hotkey', keys: 'cmd+shift+v' }] },
      { id: 'leave', name: { ru: 'Выйти из встречи' }, fields: [{ key: 'keys', type: 'hotkey', label: { ru: 'Сочетание' }, default: 'cmd+w' }], run: [{ type: 'hotkey', keys: '{{keys}}' }] },
    ],
  }), MEETINGS_ICON), appMissing: true },
};
