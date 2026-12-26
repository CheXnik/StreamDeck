// ================================================ // ДЕЙСТВИЯ КНОПОК
// Список действий, новое действие, коротко - что делает действие и вся кнопка. Типы - из Rust (gen/, config.rs):
// новое действие в программе - сюда newAction, describe, ACTION_INFO и редактор в keys/bodies
import type { Action } from '../gen/Action';
import type { Binding } from '../gen/Binding';
import type { PluginInfo } from '../gen/PluginInfo';
import type { Media } from '../gen/Media';
import type { Pattern } from '../gen/Pattern';
import type { PressFx } from '../gen/PressFx';
import type { ShotTo } from '../gen/ShotTo';
import { short } from './format';
import { prettyKeys } from './hotkeys';
import { MAC } from './platform';
import { imgKey, missing, pluginSummary, trouble, type PluginStep } from './plugins';

export type ActionType = Action['type'];
export type ActionOf<T extends ActionType> = Extract<Action, { type: T }>;
export type Trig = 'press' | 'tap' | 'hold' | 'release';

/** Действия в порядке меню; «Язык ввода» - только macOS. Claude Code и Raycast с 0.17.0 - плагины (их группы в «Что
 *  добавить» - от плагинов); встроенные остались для старых кнопок, которые программа ещё не перенесла, - только название */
export const ACTIONS: [ActionType, string][] = [
  ['hotkey', 'Сочетание клавиш'], ['text', 'Напечатать текст'], ['media', 'Музыка и звук'], ['open', 'Открыть'], ['run', 'Команда'], ['screenshot', 'Скриншот'],
  ...(MAC ? [['lang', 'Язык ввода'] as [ActionType, string]] : []), ['page', 'Страница'], ['led', 'Светодиод'],
  ['ledsAuto', 'Погасить индикаторы'], ['music', 'Светомузыка'], ['delay', 'Пауза'],
];
const LEGACY: Record<string, string> = { lang: 'Язык ввода', claude: 'Claude Code', raycast: 'Raycast' };
export const actName = (t: string): string => (ACTIONS.find(a => a[0] === t) || [0, LEGACY[t] || t])[1];

/** Группы в списке «что добавить» */
export const ACT_GROUPS: [string, ActionType[]][] = [['Клавиатура', ['hotkey', 'text']], ['Компьютер', ['media', 'open', 'run', 'screenshot', 'lang']],
  ['Плата', ['page', 'led', 'ledsAuto', 'music', 'delay']]];

/** Цвет плитки [сверху, снизу] и пояснение, что действие делает */
export const ACT_INFO: Record<string, [string, string, string]> = {
  hotkey: ['#9a9fa5', '#666b71', MAC ? '⌘C, ⌘V и любое другое' : 'Ctrl+C, Ctrl+V и любое другое'], text: ['#4c9dff', '#1566f2', 'Вписать готовую фразу'],
  media: ['#ff7a98', '#ee3868', 'Пауза, треки, громкость'], open: ['#3fb0ff', '#0a72ea', 'Сайт, файл, папку или программу'],
  run: ['#6e737a', '#3f4349', 'Выполнить команду в фоне'], screenshot: ['#45d8c8', '#13a796', 'Снимок монитора или области с пометками'],
  lang: ['#8592ff', '#515de9', 'Переключить раскладку'], claude: ['#ff9357', '#ee5d1c', 'Терминал с Claude в папке проекта'],
  raycast: ['#ff6b63', '#e0352b', 'Любая команда Raycast'], page: ['#cb85ff', '#9242ea', 'Перейти на другую страницу кнопок'],
  led: ['#ffc947', '#f59c0c', 'Зажечь или погасить индикатор'], ledsAuto: ['#9a9fa5', '#666b71', 'Вернуть ленте подсветку страницы'],
  music: ['#d580ff', '#a83df0', 'Лента светится в такт звуку компьютера'],
  delay: ['#9a9fa5', '#666b71', 'Подождать перед следующим действием'],
  plugin: ['#9d8cff', '#6b55e0', 'Действие плагина'],
};

export function newAction(type: ActionType): Action {
  const made: { [T in ActionType]: ActionOf<T> } = {
    hotkey: { type: 'hotkey', keys: '', mode: 'tap' }, text: { type: 'text', text: '' }, open: { type: 'open', target: '' }, run: { type: 'run', command: '' },
    media: { type: 'media', key: 'playPause' }, lang: { type: 'lang', to: 'last' }, page: { type: 'page', to: 'next' },
    led: { type: 'led', led: 0, mode: 'toggle', color: '#ff0000', color2: '#000000', pattern: 'solid', ms: 1000 },
    ledsAuto: { type: 'ledsAuto' }, music: { type: 'music', mode: 'toggle', style: 'spectrum', rainbow: true, color: '#a040ff', gain: 50 }, delay: { type: 'delay', ms: 200 }, screenshot: { type: 'screenshot', monitor: '', to: 'file' },
    claude: { type: 'claude', folder: '', terminal: 'auto', voice: true, key: 'space' },
    raycast: { type: 'raycast', link: '', title: '' },
    plugin: { type: 'plugin', plugin: '', action: '', uid: '', settings: {} },   // настоящее - newPluginAction (lib/plugins.ts)
  };
  return made[type];
}

export const emptyBinding = (): Binding => ({ label: '', press: [], tap: [], hold: [], release: [] });

export const TRIGS: [Trig, string][] = [['press', 'Нажатие'], ['tap', 'Короткое'], ['hold', 'Удержание'], ['release', 'Отпускание']];
/** Через сколько мс нажатие этой кнопки становится удержанием: своё время не меньше общего - о нём сообщает плата */
export const holdMsOf = (b: Binding, common: number): number => Math.max(b.holdMs ?? 0, common);
const wholeShot = (a: Action): a is ActionOf<'screenshot'> => a.type === 'screenshot' && !a.area;
/** Положить на место кнопки другую. Своего времени удержания у неё может не быть - старое не должно остаться */
export function putBinding(b: Binding, val: Binding): void {
  delete b.holdMs;
  Object.assign(b, val);
}
/** Снимок монитора в «Нажатии», а в «Удержании» - область: перед удержанием выйдет лишний снимок со своим щелчком */
export const doubleShot = (b: Binding): boolean => b.press.some(wholeShot) && b.hold.some(a => a.type === 'screenshot' && !!a.area);
/** Перенести его в «Короткое» - как программа при запуске (config.rs, split_shots) */
export function splitShots(b: Binding, common: number): void {
  const shots = b.press.filter(wholeShot);
  b.press = b.press.filter(a => !wholeShot(a));
  for (const s of shots) if (!b.tap.some(a => wholeShot(a) && a.monitor === s.monitor && a.to === s.to)) b.tap.push(s);   // такой же уже есть - второй не нужен
  if (!b.holdMs && common < 250) b.holdMs = 300;
}
export const trigName = (t: Trig): string => TRIGS.find(x => x[0] === t)![1];
export const trigHint = (t: Trig, holdMs: number): string => ({
  press: 'Срабатывает сразу, как только кнопку нажали.',
  tap: 'Срабатывает, когда кнопку отпустили раньше ' + holdMs + ' мс, не дождавшись удержания.',
  hold: 'Срабатывает, если держать дольше ' + holdMs + ' мс, и действует, пока держат: клавиши зажаты, светодиоды горят. Отпустил — всё вернулось.',
  release: 'Срабатывает, когда кнопку отпустили после любого нажатия. Удобно для конца push-to-talk.',
})[t];

export const MEDIA: [Media, string][] = [['prev', 'Назад'], ['playPause', 'Пауза'], ['next', 'Вперёд'], ['volumeDown', 'Тише'], ['mute', 'Без звука'], ['volumeUp', 'Громче']];
/** Узоры светодиода: [значение, название, картинка - яркость пяти точек] */
export const PAT: [Pattern, string, number[]][] = [['solid', 'Горит', [1, 1, 1, 1, 1]], ['blink', 'Мигает', [1, .18, 1, .18, 1]], ['breathe', 'Дыхание', [.18, .5, 1, .5, .18]],
  ['strobe', 'Вспышка', [.18, .18, 1, .18, .18]], ['run', 'Бегут', [.1, .18, .4, .7, 1]]];
export const PRESS_FX: [PressFx, string, number[]][] = [['off', 'Выкл', [.18, .18, .18, .18, .18]], ['flash', 'Вспышка', [1, 1, 1, 1, 1]], ['run', 'Бегущие огни', [.1, .18, .4, .7, 1]],
  ['wave', 'Волна', [.18, 1, .18, 1, .18]]];
export const PRESS_HINT: Record<string, string> = {
  flash: 'Вся лента вспыхивает цветом и плавно гаснет.',
  run: 'Огонёк с хвостом пробегает ленту слева направо.',
  wave: 'Волна расходится от нажатой кнопки: от левого края, середины или правого края — по столбцу кнопки на корпусе.',
};
export const SHOT_TO: [ShotTo, string][] = [['file', 'В папку'], ['clipboard', 'В буфер'], ['both', 'Туда и туда']];
export const PAGE_COLORS = ['#0060ff', '#00d060', '#ff8a00', '#a040ff', '#00d0d0', '#ff3060', '#ffd000', '#ff40c0'];
export const LED_COLORS = ['#ff2020', '#ff8a00', '#ffd000', '#00d060', '#00d0d0', '#0060ff', '#a040ff', '#ff40c0', '#ffffff'];

/** Что describe берёт снаружи: названия языков, страниц и мониторов знает только окно */
export interface DescribeCtx {
  langName: (id: string) => string;
  pageName: (n: number) => string | undefined;   // страница с 1; нет такой - undefined
  monLabel: (id: string) => string;
  /** установленный плагин по id; нет - не установлен */
  plugin?: (id: string) => PluginInfo | undefined;
  /** включён ли плагин (настройки) */
  pluginOn?: (id: string) => boolean;
  /** название пункта из списка, который построил код плагина (если окно его уже получало) */
  optionLabel?: (plugin: string, list: string, value: string) => string | undefined;
}

/** Действие плагина: что о нём сказать, если с ним что-то не так ('' - всё хорошо) */
export const pluginTrouble = (a: PluginStep, ctx: DescribeCtx): string => trouble(a, ctx.plugin?.(a.plugin), ctx.pluginOn?.(a.plugin) ?? true);

/** Название действия: у плагина - из его манифеста */
export function actTitle(a: Action, ctx: DescribeCtx): string {
  if (a.type !== 'plugin') return actName(a.type);
  return ctx.plugin?.(a.plugin)?.actions.find(x => x.id === a.action)?.name || 'Действие плагина';
}

/** Коротко, что делает действие: подпись строки действия и колпачка */
export function describe(a: Action, ctx: DescribeCtx, mac = MAC): string {
  switch (a.type) {
    case 'hotkey': return (prettyKeys(a.keys, mac) || 'клавиши не заданы') + (a.mode === 'down' ? ' зажать' : a.mode === 'up' ? ' отпустить' : '') + (a.repeat ? ' с повтором' : '');
    case 'text': return a.text ? '«' + short(a.text, 24) + '»' : 'текст не задан';
    case 'open': return a.target ? short(a.target.replace(/^https?:\/\/(www\.)?/, ''), 28) : 'что открыть — не задано';
    case 'run': return a.command ? short(a.command, 28) : 'команда не задана';
    case 'media': return (MEDIA.find(m => m[0] === a.key) || [0, '?'])[1];
    case 'lang': return a.to === 'next' ? 'следующий' : a.to === 'last' ? 'предыдущий' : ctx.langName(a.to);
    case 'page': {
      const named = ({ next: 'следующая', prev: 'предыдущая', first: 'первая' } as Record<string, string>)[a.to];
      if (named) return named;
      const name = ctx.pageName(+a.to);
      return 'страница ' + a.to + (name !== undefined ? ', ' + (name || 'без названия') : '');
    }
    case 'led': return (a.led ? 'светодиод ' + a.led : 'все') + { toggle: ', вкл/выкл', on: ', зажечь', off: ', погасить' }[a.mode || 'toggle'];
    case 'ledsAuto': return 'лента снова как у страницы';
    case 'music': return { toggle: 'вкл/выкл', on: 'включить', off: 'выключить' }[a.mode || 'toggle'] + (a.mode === 'off' ? '' : ', ' + { spectrum: 'спектр', level: 'уровень', pulse: 'пульс' }[a.style]);
    case 'delay': return a.ms + ' мс';
    case 'screenshot': return (a.area ? 'область с пометками' : a.monitor ? ctx.monLabel(a.monitor) : 'монитор под курсором') + { file: ', в папку', clipboard: ', в буфер', both: ', в папку и буфер' }[a.to || 'file'];
    case 'claude': {
      const name = (a.folder || '').trim().replace(/[\\/]+$/, '').split(/[\\/]/).pop();
      return name ? 'папка ' + short(name, 18) : 'папка не задана';
    }
    case 'raycast': return a.title || (a.link ? short(a.link.replace(/^raycast:\/\/(extensions\/)?/i, ''), 28) : 'команда не выбрана');
    case 'plugin': {
      const p = ctx.plugin?.(a.plugin), bad = pluginTrouble(a, ctx);
      if (bad) return bad;
      const act = p!.actions.find(x => x.id === a.action)!, empty = missing(act.fields, a.settings);
      return empty.length ? 'заполни: ' + empty.map(f => f.label).join(', ') : pluginSummary(a, act, p!, ctx.optionLabel);
    }
  }
  return '?';
}

export const allActs = (b: Binding): Action[] => [b.press, b.tap, b.hold, b.release].flat();
export const isEmpty = (b: Binding): boolean => !allActs(b).length;
/** На каких событиях есть действия: «короткое, удержание» */
export const trigUsed = (b: Binding): string => TRIGS.filter(([t]) => b[t].length).map(([, n]) => n.toLowerCase()).join(', ');

/** Коротко, что делает кнопка: если подписи нет, это и есть подпись */
export function summary(b: Binding, ctx: DescribeCtx): string {
  const all = allActs(b);
  if (!all.length) return '';
  const a = all[0]!;
  const head = a.type === 'hotkey' || a.type === 'media' || a.type === 'text' || (a.type === 'raycast' && a.title) ? describe(a, ctx)
    : (a.type === 'plugin' && pickedLabel(a, ctx)) || actTitle(a, ctx);
  return head + (all.length > 1 ? ' +' + (all.length - 1) : '');
}

/** Действие плагина: название выбранного пункта списка из кода (команда Raycast, плейлист), если окно его знает */
export function pickedLabel(a: PluginStep, ctx: DescribeCtx): string | undefined {
  if (pluginTrouble(a, ctx)) return undefined;
  const act = ctx.plugin?.(a.plugin)?.actions.find(x => x.id === a.action);
  for (const f of act?.fields || []) {
    const v = a.settings[f.key];
    if (f.type === 'select' && f.list && typeof v === 'string' && v) return ctx.optionLabel?.(a.plugin, f.list, v);
  }
  return undefined;
}

/** Значок действия: медиа - своей клавишей */
export function actIcon(a: Action): string {
  if (a.type === 'media') return a.key;
  if (a.type === 'plugin') return 'puzzle';
  return a.type;
}

/** Чем нарисовать кнопку: сочетание клавиш - буквами, остальное - значком первого действия (app - логотип программы
 *  или значок плагина: ключ картинки в appImgs) */
export function faceOf(b: Binding, mac = MAC): { glyph?: string; icon?: string; app?: string } {
  const a = allActs(b)[0];
  if (!a) return {};
  if (a.type === 'plugin') return { icon: 'puzzle', app: imgKey(a.plugin, a.action) };
  if (a.type === 'hotkey') { const g = prettyKeys(a.keys, mac); return g && g.length <= 14 ? { glyph: g, icon: 'hotkey' } : { icon: 'hotkey' }; }
  return { icon: actIcon(a), app: a.type };
}

/** Перед «Проверить»: клавиши и текст уйдут в окно, где фокус, - ждать 2 с, чтобы успеть переключиться.
 *  keys - жмёт ли клавиши действие плагина (его шаблон знает программа) */
export function needsDelay(list: Action[], keys: (a: PluginStep) => boolean = () => false): boolean {
  return list.some(a => a.type === 'hotkey' || a.type === 'text' || a.type === 'raycast' || (a.type === 'plugin' && keys(a)));
}
