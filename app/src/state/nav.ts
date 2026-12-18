// ================================================ // ПЕРЕХОДЫ ПО ОКНУ
// Вкладки, разделы «Платы», выбор кнопки и страницы. Что видно - перерисуется само (сигналы); здесь - то, что
// нужно сделать сверх этого: камера, порты, журнал платы, страница на плате
import { invoke } from '../api/tauri';
import { moveCameraSoon } from '../deck/view';
import { store } from '../lib/platform';
import { C, config, status } from './app';
import { refreshPorts } from './board';
import { readBoard } from './boardlog';
import { save } from './config';
import { key, logTab, lookAt, lookOpen, openAct, pickOpen, section, sel, tab, trig, type Tab } from './ui';

export function showTab(t: Tab): void {
  tab.value = t;
  store.set('tab', t);
  lookOpen.value = false;
  if (!config.peek()) return;
  moveCameraSoon(850);
  if (t === 'dev') refreshPorts();
  if (t === 'log' && logTab.peek() === 'board') readBoard();
}

export function openSection(id: string): void {
  section.value = id;
  store.set('section', id);
  if (tab.peek() !== 'dev') showTab('dev'); else moveCameraSoon(850);
}

export function selectKey(k: number): void {
  key.value = k;
  lookOpen.value = false;
  store.set('key', k);
  openAct.value = null;
  pickOpen.value = false;
  trig.value = '';
}

/** Щёлкнули кнопку (на модели, в списке, в раскладке): выбрать или, если она уже выбрана, снять выбор */
export function pickKey(k: number): void {
  // красим кнопки по одной - щелчок по модели выбирает, какую
  if (lookOpen.peek() && !C().look.sameKeys && lookAt.peek() !== 'case') { lookAt.value = k - 1; return; }
  if (lookOpen.peek()) { lookOpen.value = false; key.value = 0; }
  if (tab.peek() !== 'keys') { key.value = 0; showTab('keys'); }
  selectKey(key.peek() === k ? 0 : k);
}

/** Выбрали страницу в окне - она же включается на плате */
export function selectPage(i: number): void {
  sel.value = i;
  openAct.value = null; pickOpen.value = false; trig.value = '';
  if (status.peek().connected) invoke('set_page', { page: i });
}

/** Кнопка меню листает страницы прямо на плате; 0 - её нет. Одна на все страницы */
export function setMenuKey(v: number): void {
  C().device.menuKey = v;
  save(true);
}

/** Сейчас печатают в поле: сочетания окна (⌘Z, ⌘C, Esc) не перехватывать */
export function typing(): boolean {
  const a = document.activeElement as HTMLInputElement | null;
  return !!a && (a.tagName === 'TEXTAREA' || a.tagName === 'SELECT' || (a.tagName === 'INPUT' && /^(text|search)$/.test(a.type)));
}
