// ================================================ // ПЛАГИНЫ: ЧИСТАЯ ЛОГИКА
// Действие плагина на кнопке - { type: 'plugin', plugin, action, uid, settings } (config.rs). Что умеет плагин, окно
// знает от программы (PluginInfo: тексты уже по-русски, значки - картинками data:). Здесь - без состояния и DOM
import type { Action } from '../gen/Action';
import type { Binding } from '../gen/Binding';
import type { Config } from '../gen/Config';
import type { PluginActionInfo } from '../gen/PluginActionInfo';
import type { PluginField } from '../gen/PluginField';
import type { PluginInfo } from '../gen/PluginInfo';
import type { PluginKeyState } from '../gen/PluginKeyState';
import type { JsonValue } from '../gen/serde_json/JsonValue';
import { short } from './format';

export type PluginStep = Extract<Action, { type: 'plugin' }>;
export type Settings = PluginStep['settings'];

/** Постоянный номер экземпляра действия: 8 знаков a-z0-9. Даётся при добавлении, копия получает новый */
export function newUid(rand: () => number = Math.random): string {
  let s = '';
  for (let i = 0; i < 8; i++) s += '0123456789abcdefghijklmnopqrstuvwxyz'[Math.floor(rand() * 36)];
  return s;
}

/** Новое действие плагина: форма пустая - программа сама берёт default полей, окно их показывает */
export function newPluginAction(plugin: string, action: string, rand?: () => number): PluginStep {
  return { type: 'plugin', plugin, action, uid: newUid(rand), settings: {} };
}

/** Все действия кнопки */
const lists = (b: Binding): Action[][] => [b.press, b.tap, b.hold, b.release];

/** У каждого действия плагина - свой непустой uid, без повторов (вставили скопированную кнопку, правили файл руками).
 *  Меняет на месте; ответ - сколько поправлено */
export function fixUids(c: Config, rand?: () => number): number {
  const seen = new Set<string>();
  let fixed = 0;
  for (const p of c.pages) for (const b of p.keys) for (const l of lists(b)) for (const a of l) {
    if (a.type !== 'plugin') continue;
    if (!a.uid || seen.has(a.uid)) {
      let u = newUid(rand);
      while (seen.has(u)) u = newUid(rand);
      a.uid = u;
      fixed++;
    }
    seen.add(a.uid);
  }
  return fixed;
}

/** Кнопке после копирования - новые uid (у копии свои экземпляры) */
export function renewUids(b: Binding, rand?: () => number): void {
  for (const l of lists(b)) for (const a of l) if (a.type === 'plugin') a.uid = newUid(rand);
}

/** Значение поля: заполненное, иначе default поля */
export function fieldValue(f: PluginField, s: Settings): JsonValue | undefined {
  const v = s[f.key];
  return v === undefined || v === null ? (f.default ?? undefined) : v;
}

const blank = (v: JsonValue | undefined): boolean => v === undefined || v === null || (typeof v === 'string' && !v.trim());

/** Обязательные поля, которые не заполнены */
export function missing(fields: PluginField[], s: Settings): PluginField[] {
  return fields.filter(f => f.required && blank(fieldValue(f, s)));
}

/** Что сказать о действии плагина вместо описания: не установлен, выключен, не для этой ОС; '' - всё хорошо */
export function trouble(a: PluginStep, p: PluginInfo | undefined, on: boolean): string {
  if (!a.plugin) return 'плагин не выбран';
  if (!p) return 'Плагин ' + a.plugin + ' не установлен';
  if (p.problem) return p.problem;
  if (!on) return 'Плагин ' + p.name + ' выключен';
  const act = p.actions.find(x => x.id === a.action);
  if (!act) return 'В плагине ' + p.name + ' нет такого действия (' + a.action + ')';
  if (!act.here) return 'Это действие ' + p.name + ' работает только на другой системе';
  return '';
}

/** Коротко, что делает: первое заполненное текстовое поле или выбор, иначе название плагина */
export function pluginSummary(a: PluginStep, act: PluginActionInfo | undefined, p: PluginInfo,
  optionLabel?: (plugin: string, list: string, value: string) => string | undefined): string {
  for (const f of act?.fields || []) {
    const v = fieldValue(f, a.settings);
    if (blank(v) || f.type === 'toggle' || f.type === 'color' || f.type === 'led') continue;
    const label = f.type !== 'select' ? undefined : f.list ? optionLabel?.(p.id, f.list, String(v)) : f.options.find(o => o.value === v)?.label;
    const text = label || (f.type === 'folder' || f.type === 'file' ? String(v).replace(/[\\/]+$/, '').split(/[\\/]/).pop() : String(v));
    return p.name + ' · ' + short(text || '', 24);
  }
  return p.name;
}

/** Где стоят действия плагина: страница (с 0), кнопка (с 1) и «Медиа · кнопка 2», по порядку */
export function usages(c: Config, id: string): { page: number; key: number; text: string }[] {
  const out: { page: number; key: number; text: string }[] = [];
  c.pages.forEach((p, pi) => p.keys.forEach((b, k) => {
    if (lists(b).some(l => l.some(a => a.type === 'plugin' && a.plugin === id))) out.push({ page: pi, key: k + 1, text: (p.name || 'Страница ' + (pi + 1)) + ' · кнопка ' + (k + 1) });
  }));
  return out;
}

/** Ключ картинки в appImgs: значок действия (если его нет - значок плагина) или самого плагина */
export const imgKey = (plugin: string, action?: string): string => 'plugin:' + plugin + (action ? '/' + action : '');

/** Включён ли плагин: нет записи в настройках - включён */
export const isOn = (c: Config, id: string): boolean => c.plugins[id]?.enabled !== false;

/** Системы словами: «macOS и Windows» */
export const osNames = (os: string[]): string => os.map(o => (o === 'mac' ? 'macOS' : o === 'windows' ? 'Windows' : o)).join(' и ');

/** Состояние на колпачке: первого действия плагина на кнопке (нажатие, короткое, удержание, отпускание), у которого
 *  код показал подпись или картинку (setState) */
export function stateOf(b: Binding, states: Record<string, PluginKeyState>): PluginKeyState | undefined {
  for (const l of lists(b)) for (const a of l) {
    const s = a.type === 'plugin' && a.uid ? states[a.uid] : undefined;
    if (s && (s.title || s.image)) return s;
  }
  return undefined;
}

// ---------- каталог (0.17.0) ----------
/** Под каталогом: когда проверен, что не вышло, всё ли уже стоит */
export function catalogNote(checked: number | null, checking: boolean, error: string | null, total: number, offered: number): string {
  if (checking) return 'Проверяю…';
  if (error) return error + (checked ? '. Показан каталог от ' + when(checked) : '');
  if (!checked) return 'Каталог ещё не загружен: программа проверит его через минуту после запуска, или нажми ↻';
  const all = total && !offered ? 'Всё из каталога уже установлено. ' : '';
  return all + 'Проверен ' + when(checked) + ', дальше — раз в сутки';
}

/** «сегодня в 14:02», «вчера в 09:15», «18.12 в 23:40» */
export function when(ms: number, now = new Date()): string {
  const d = new Date(ms), t = d.toLocaleTimeString('ru-RU', { hour: '2-digit', minute: '2-digit', hour12: false });
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(now) - day(d)) / 864e5);
  return (diff === 0 ? 'сегодня' : diff === 1 ? 'вчера' : String(d.getDate()).padStart(2, '0') + '.' + String(d.getMonth() + 1).padStart(2, '0')) + ' в ' + t;
}
