// ================================================ // ЧТО ОТКРЫТО В ОКНЕ
// Вкладки, выбранная страница и кнопка, раскрытое действие, списки - только в окне, в настройки не попадают.
// Что переживает перезапуск окна - в localStorage (store)
import { signal } from '@preact/signals';
import type { Binding } from '../gen/Binding';
import type { Trig } from '../lib/actions';
import { store } from '../lib/platform';

export type Tab = 'keys' | 'dev' | 'log' | 'plug';
const savedTab = store.get('tab');
export const tab = signal<Tab>(savedTab === 'dev' || savedTab === 'log' || savedTab === 'plug' ? savedTab : 'keys');
/** Раздел «Платы» */
export const section = signal(store.get('section') || 'link');

// ---------- «Кнопки» ----------
/** Страница в окне - она же на плате */
export const sel = signal(0);
/** Выбранная кнопка 1..6, 0 - никакая (тогда справа все шесть списком) */
export const key = signal(0);
/** Открытая вкладка события; '' - выбрать самой (первую с действиями) */
export const trig = signal<Trig | ''>('');
/** Раскрытое действие; null - решить самой: если оно одно, раскрыть; -1 - ни одно */
export const openAct = signal<number | null>(null);
/** Открыт список «что добавить» */
export const pickOpen = signal(false);
/** Какое действие заменяем; -1 - добавляем новое */
export const swapAt = signal(-1);
/** Скопированная кнопка */
export const copied = signal<Binding | null>(null);
/** Светодиод, который правят в «своей подсветке» страницы */
export const ledSel = signal(0);

// ---------- 3D-вид и цвет пластика ----------
export const viewMode = signal<'3d' | 'top'>(store.get('view') === 'top' ? 'top' : '3d');
/** Открыта панель «Цвет пластика» (вместо редактора кнопки) */
export const lookOpen = signal(false);
/** Что красим: корпус, все кнопки или кнопку с номером (с 0) */
export const lookAt = signal<'case' | 'keys' | number>('case');

// ---------- «Плагины» ----------
/** Открытый плагин (id); '' - первый в списке */
export const plugSel = signal(store.get('plugin') || '');

// ---------- «Настройки» и «Журнал» ----------
/** Поиск разделов «Платы» */
export const navQ = signal('');
export type LogTab = 'app' | 'board';
export const logTab = signal<LogTab>(store.get('logTab') === 'board' ? 'board' : 'app');
export const logFilter = signal<'all' | 'keys' | 'bad'>('all');
/** Что ищут в журнале - строчными */
export const logFind = signal('');
