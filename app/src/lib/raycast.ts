// ================================================ // RAYCAST: КОМАНДЫ И ССЫЛКИ
// Команда Raycast - его ссылкой, как «Copy Deeplink» (⇧⌘C): raycast://extensions/<автор>/<расширение>/<команда>,
// аргументы - ?arguments={json}, «в фоне» - &launchType=background (только командам без своего окна: no-view, menu-bar).
// Расширения из магазина присылает программа (list_raycast: их package.json и значки). Встроенные - здесь, для macOS:
// сняты с кода Raycast 2.18 скриптом claude-docs/raycast-builtins.py (расширение в ссылке - его заголовок через дефис,
// команда - deeplinkName или заголовок через дефис); команды только для Windows, служебные, импорт и настройки убраны.
// Вышел новый Raycast - прогнать скрипт и заменить RAYCAST
import type { RaycastCatalog } from '../gen/RaycastCatalog';
import type { RaycastArg } from '../gen/RaycastArg';

/** [команда в ссылке, название, [[аргумент, подсказка, 1 - обязательный]]] */
export type RaycastBuiltin = [string, string, [string, string, number?][]?];
/** [расширение в ссылке, название, значок, слова для поиска, команды] */
export type RaycastGroup = [string, string, string, string, RaycastBuiltin[]];

export const RAYCAST: RaycastGroup[] = [
  ['window-management', 'Window Management', 'window', 'окна окно размер половина экран', [
    ['maximize', 'Maximize'], ['restore', 'Restore'], ['minimize', 'Minimize'], ['minimize-on-this-display', 'Minimize on This Display'],
    ['maximize-height', 'Maximize Height'], ['maximize-width', 'Maximize Width'], ['almost-maximize', 'Almost Maximize'],
    ['reasonable-size', 'Reasonable Size'], ['resize-window', 'Resize Window', [['width', 'Width', 1], ['height', 'Height', 1]]],
    ['center', 'Center'], ['center-half', 'Center Half'], ['left-half', 'Left Half'], ['right-half', 'Right Half'], ['top-half', 'Top Half'],
    ['bottom-half', 'Bottom Half'], ['first-third', 'First Third'], ['center-third', 'Center Third'], ['last-third', 'Last Third'],
    ['first-two-thirds', 'First Two Thirds'], ['center-two-thirds', 'Center Two Thirds'], ['last-two-thirds', 'Last Two Thirds'],
    ['first-three-fourths', 'First Three Fourths'], ['center-three-fourths', 'Center Three Fourths'], ['last-three-fourths', 'Last Three Fourths'],
    ['top-third', 'Top Third'], ['middle-third', 'Middle Third'], ['bottom-third', 'Bottom Third'], ['top-two-thirds', 'Top Two Thirds'],
    ['bottom-two-thirds', 'Bottom Two Thirds'], ['top-first-fourth', 'Top First Fourth'], ['top-second-fourth', 'Top Second Fourth'],
    ['top-third-fourth', 'Top Third Fourth'], ['top-last-fourth', 'Top Last Fourth'], ['top-three-fourths', 'Top Three Fourths'],
    ['bottom-three-fourths', 'Bottom Three Fourths'], ['top-center-two-thirds', 'Top Center Two Thirds'],
    ['bottom-center-two-thirds', 'Bottom Center Two Thirds'], ['first-fourth', 'First Fourth'], ['second-fourth', 'Second Fourth'],
    ['third-fourth', 'Third Fourth'], ['last-fourth', 'Last Fourth'], ['top-left-sixth', 'Top Left Sixth'], ['top-center-sixth', 'Top Center Sixth'],
    ['top-right-sixth', 'Top Right Sixth'], ['bottom-left-sixth', 'Bottom Left Sixth'], ['bottom-center-sixth', 'Bottom Center Sixth'],
    ['bottom-right-sixth', 'Bottom Right Sixth'], ['move-left', 'Move Left'], ['move-right', 'Move Right'], ['move-top', 'Move Top'],
    ['move-bottom', 'Move Bottom'], ['move-window', 'Move Window', [['position', '100,100', 1]]],
    ['move-to-previous-space', 'Move to Previous Space'], ['move-to-next-space', 'Move to Next Space'],
    ['switch-to-previous-space', 'Switch to Previous Space'], ['switch-to-next-space', 'Switch to Next Space'],
    ['move-to-previous-display', 'Move to Previous Display'], ['move-to-next-display', 'Move to Next Display'],
    ['top-left-quarter', 'Top Left Quarter'], ['top-right-quarter', 'Top Right Quarter'], ['bottom-left-quarter', 'Bottom Left Quarter'],
    ['bottom-right-quarter', 'Bottom Right Quarter'], ['make-smaller', 'Make Smaller'], ['make-larger', 'Make Larger'],
    ['toggle-fullscreen', 'Toggle Fullscreen'],
  ]],
  ['system-actions', 'System Actions', 'power', 'система звук громкость сон блокировка выключить', [
    ['dismiss-notifications', 'Dismiss Notifications'], ['eject-all-disks', 'Eject All Disks'], ['open-trash', 'Open Trash'],
    ['empty-trash', 'Empty Trash'], ['hide-all-apps-except-frontmost', 'Hide All Apps Except Frontmost'], ['lock-screen', 'Lock Screen'],
    ['log-out', 'Log Out'], ['quit-all-apps', 'Quit All Apps'], ['quit-all-apps-except-frontmost', 'Quit All Apps Except Frontmost'],
    ['restart-frontmost-app', 'Restart Frontmost App'], ['restart', 'Restart'], ['set-volume', 'Set Volume', [['volume', 'Volume (0-100)', 1]]],
    ['set-volume-to-0', 'Set Volume to 0%'], ['set-volume-to-25', 'Set Volume to 25%'], ['set-volume-to-50', 'Set Volume to 50%'],
    ['set-volume-to-75', 'Set Volume to 75%'], ['set-volume-to-100', 'Set Volume to 100%'], ['play-pause', 'Play / Pause'],
    ['next-track', 'Next Track'], ['previous-track', 'Previous Track'], ['show-desktop', 'Show Desktop'], ['show-screen-saver', 'Show Screen Saver'],
    ['shut-down', 'Shut Down'], ['sleep', 'Sleep'], ['sleep-displays', 'Sleep Displays'], ['toggle-bluetooth', 'Toggle Bluetooth'],
    ['toggle-hidden-files', 'Toggle Hidden Files'], ['toggle-mute', 'Toggle Mute'], ['toggle-stage-manager', 'Toggle Stage Manager'],
    ['toggle-system-appearance', 'Toggle System Appearance'], ['turn-volume-down', 'Turn Volume Down'], ['turn-volume-up', 'Turn Volume Up'],
    ['unhide-all-hidden-apps', 'Unhide All Hidden Apps'],
  ]],
  ['ai', 'AI', 'sparkles', 'ии нейросеть чат', [
    ['ai-chat', 'AI Chat'], ['quick-ai', 'Quick AI'], ['search-ai-commands', 'Search AI Commands'], ['quick-fix', 'Quick Fix'],
  ]],
  ['screen-awareness', 'Screen Awareness', 'eye', 'ии экран скриншот', [
    ['send-selected-text-to-ai', 'Send Selected Text to AI'], ['send-screen-to-ai', 'Send Screen to AI'],
    ['send-screen-area-to-ai', 'Send Screen Area to AI'], ['send-window-to-ai', 'Send Window to AI'], ['send-element-to-ai', 'Send Element to AI'],
    ['send-focused-window-to-ai', 'Send Focused Window to AI'],
  ]],
  ['dictation', 'Dictation', 'mic', 'диктовка голос речь', [
    ['dictate', 'Dictate'], ['dictate-to-ai', 'Dictate to AI'], ['dictate-to-note', 'Dictate to Note'],
    ['get-last-transcription', 'Get Last Transcription'], ['add-word-to-vocabulary', 'Add Word to Vocabulary', [['word', 'Word']]],
    ['finish-dictation', 'Finish Dictation'], ['cancel-dictation', 'Cancel Dictation'],
  ]],
  ['clipboard-history', 'Clipboard History', 'paste', 'буфер обмена вставить', [
    ['clipboard-history', 'Clipboard History'], ['paste-sequentially', 'Paste Sequentially'], ['reset-paste-sequence', 'Reset Paste Sequence'],
  ]],
  ['emoji-symbols', 'Emoji & Symbols', 'smile', 'эмодзи смайлы символы', [
    ['search-emoji-symbols', 'Search Emoji & Symbols'],
  ]],
  ['raycast-focus', 'Raycast Focus', 'target', 'фокус концентрация', [
    ['start-focus-session', 'Start Focus Session'], ['toggle-focus-session', 'Toggle Focus Session'], ['pause-focus-session', 'Pause Focus Session'],
    ['resume-focus-session', 'Resume Focus Session'], ['complete-focus-session', 'Complete Focus Session'],
  ]],
  ['raycast-notes', 'Raycast Notes', 'note', 'заметки', [
    ['raycast-notes', 'Raycast Notes'], ['search-notes', 'Search Notes'], ['create-note', 'Create Note'], ['create-daily-note', 'Create Daily Note'],
  ]],
  ['screenshots', 'Screenshots', 'screenshot', 'скриншоты снимки', [
    ['search-screenshots', 'Search Screenshots'], ['paste-latest-screenshot', 'Paste Latest Screenshot'],
  ]],
  ['navigation', 'Navigation', 'search', 'окна меню навигация', [
    ['switch-windows', 'Switch Windows'], ['search-menu-bar-items', 'Search Menu Bar Items'],
  ]],
  ['file-search', 'File Search', 'folder', 'файлы поиск', [
    ['search-files', 'Search Files'], ['open-in-finder', 'Open in Finder'],
  ]],
  ['snippets', 'Snippets', 'text', 'сниппеты шаблоны текст', [
    ['search-snippets', 'Search Snippets'],
  ]],
  ['quicklinks', 'Quicklinks', 'open', 'ссылки', [
    ['search-quicklinks', 'Search Quicklinks'],
  ]],
  ['calendar', 'Calendar', 'calendar', 'календарь встречи', [
    ['my-schedule', 'My Schedule'], ['create-event', 'Create Event'],
  ]],
  ['calculator', 'Calculator', 'raycast', 'калькулятор погода', [
    ['calculator', 'Calculator'], ['weather', 'Weather'],
  ]],
  ['translator', 'Translator', 'raycast', 'перевод переводчик', [
    ['translate', 'Translate'],
  ]],
  ['dictionary', 'Dictionary', 'raycast', 'словарь', [
    ['define-word', 'Define Word', [['word', 'Word']]],
  ]],
  ['raycast', 'Raycast', 'raycast', 'raycast', [
    ['quit-raycast', 'Quit Raycast'], ['settings', 'Settings'], ['confetti', 'Confetti'], ['switch-theme', 'Switch Theme'], ['store', 'Store'],
    ['open-camera', 'Open Camera'],
  ]],
];

/** Строка списка команд: расширение из магазина или встроенная */
export interface RaycastItem {
  link: string;          // ссылка без параметров
  title: string;
  group: string;         // заголовок расширения
  img?: string | null;   // значок расширения (data:), у встроенных - нет
  icon: string;          // свой значок (ICON), если нет картинки
  sub?: string;
  words?: string;        // слова для поиска (по-русски)
  args: RaycastArg[];
  mode?: string;         // view, no-view, menu-bar
  store?: boolean;       // из магазина
}

/** Все команды для списка: расширения (по названию), потом встроенные (только macOS) */
export function rcItems(cat: RaycastCatalog, mac: boolean): RaycastItem[] {
  const items: RaycastItem[] = [];
  for (const e of cat.extensions) for (const c of e.commands) {
    items.push({ link: 'raycast://extensions/' + e.owner + '/' + e.name + '/' + c.name, title: c.title, group: e.title, img: e.icon, icon: 'raycast',
      sub: c.subtitle !== e.title ? c.subtitle : '', args: c.args, mode: c.mode, store: true });   // подзаголовок часто = название расширения
  }
  if (mac) for (const [ext, group, icon, words, list] of RAYCAST) for (const [name, title, args] of list) {
    items.push({ link: 'raycast://extensions/raycast/' + ext + '/' + name, title, group, icon, words,
      args: (args || []).map(([n, placeholder, req]) => ({ name: n, placeholder, required: !!req, type: 'text', options: [] })) });
  }
  return items;
}

export interface RcLink { base: string; params: URLSearchParams; args: Record<string, unknown>; background: boolean }

/** Ссылка -> основа без параметров, параметры, аргументы ({имя: значение}) и «в фоне» */
export function rcParse(link: string | undefined): RcLink {
  const s = (link || '').trim(), q = s.indexOf('?');
  const params = new URLSearchParams(q < 0 ? '' : s.slice(q + 1));
  let args: unknown = {};
  try { args = JSON.parse(params.get('arguments') || '{}'); } catch { /* не JSON - как без аргументов */ }
  return { base: q < 0 ? s : s.slice(0, q), params, args: args && typeof args === 'object' && !Array.isArray(args) ? args as Record<string, unknown> : {},
    background: params.get('launchType') === 'background' };
}

export const rcFind = (link: string, items: RaycastItem[]): RaycastItem | null => {
  const b = rcParse(link).base.toLowerCase();
  return b ? items.find(i => i.link.toLowerCase() === b) || null : null;
};

/** Собрать ссылку заново: аргументы (пустые не пишем) и «в фоне»; остальные параметры ссылки - как были */
export function rcLink(link: string, args: Record<string, unknown>, background: boolean): string {
  const { base, params } = rcParse(link);
  const vals = Object.fromEntries(Object.entries(args).filter(([, v]) => v !== '' && v != null));
  params.delete('arguments');
  params.delete('launchType');
  if (Object.keys(vals).length) params.set('arguments', JSON.stringify(vals));
  if (background) params.set('launchType', 'background');
  const q = params.toString();
  return base + (q ? '?' + q : '');
}

/** Название по ссылке: из списка, иначе из последней части пути (left-half -> Left Half) */
export function rcTitle(link: string, items: RaycastItem[]): string {
  const it = rcFind(link, items);
  if (it) return it.title;
  let last = rcParse(link).base.replace(/^[a-z.-]+:\/\//i, '').split('/').filter(Boolean).pop() || '';
  try { last = decodeURIComponent(last); } catch { /* битая %-последовательность - как есть */ }
  return last.split(/[-_]+/).filter(Boolean).map(w => w[0]!.toUpperCase() + w.slice(1)).join(' ');
}

/** Встроенная команда: группа (её расширение в ссылке) - для значка на кнопке и для «Проверить» */
export function rcGroup(link: string | undefined): RaycastGroup | null {
  const m = /^raycast:\/\/extensions\/raycast\/([^/?#]+)\//i.exec((link || '').trim());
  return (m && RAYCAST.find(g => g[0] === m[1]!.toLowerCase())) || null;
}
