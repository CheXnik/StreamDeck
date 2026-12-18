// ================================================ // СТРАНИЦЫ: ДОБАВИТЬ, КОПИЯ, УДАЛИТЬ, ПЕРЕСТАВИТЬ
// Страниц стало больше или меньше или они переехали: сначала настройки, потом страница на плате
import { invoke } from '../api/tauri';
import type { Page } from '../gen/Page';
import { emptyBinding, isEmpty, PAGE_COLORS } from '../lib/actions';
import { clone, num } from '../lib/format';
import { NUM_KEYS } from '../lib/platform';
import { C, maxPages, status, touch } from '../state/app';
import { saveNow } from '../state/config';
import { openAct, pickOpen, sel } from '../state/ui';
import type { MenuItem } from '../ui/menu';
import { moved } from '../ui/sortable';
import { toast } from '../ui/toast';

export function pagesChanged(): Promise<void> {
  openAct.value = null; pickOpen.value = false;
  if (sel.value >= C().pages.length) sel.value = C().pages.length - 1;
  touch();
  return saveNow().then(() => { if (status.peek().connected) invoke('set_page', { page: sel.peek() }); });
}

/** Поле названия страницы: сразу дать имя - после перерисовки */
export function focusPageName(): void {
  setTimeout(() => {
    const inp = document.querySelector<HTMLInputElement>('#pageCard input[type=text]');
    if (inp) { inp.focus(); inp.select(); }
  }, 0);
}

export function addPage(): void {
  const n = C().pages.length;
  C().pages.push({ name: 'Страница ' + (n + 1), color: PAGE_COLORS[n % PAGE_COLORS.length]!, leds: null, keys: Array.from({ length: NUM_KEYS }, emptyBinding) });
  sel.value = n;
  pagesChanged();
  focusPageName();
}

export function dupPage(): void {
  const c = clone(C().pages[sel.value]!);
  c.name = (c.name || 'Страница') + ' 2';
  C().pages.splice(sel.value + 1, 0, c);
  sel.value++;
  pagesChanged();
}

/** Удаляем без вопроса, но с «Отменить»: вернуть проще, чем подтверждать каждый раз */
export function delPage(): void {
  const at = sel.value, gone = C().pages.splice(at, 1)[0]!;
  sel.value = Math.max(0, at - 1);
  pagesChanged();
  toast('Страница «' + (gone.name || 'без названия') + '» удалена', ['Отменить', () => { C().pages.splice(at, 0, gone); sel.value = at; pagesChanged(); }]);
}

export function movePage(d: number): void {
  moved(C().pages, sel.value, sel.value + d);
  sel.value += d;
  pagesChanged();
}

/** Перетащили страницу мышью: выбранная остаётся выбранной */
export function dragPage(from: number, to: number): void {
  moved(C().pages, from, to);
  const s = sel.value;
  sel.value = s === from ? to : s > from && s <= to ? s - 1 : s < from && s >= to ? s + 1 : s;
  pagesChanged();
}

/** «2 кнопки» - сколько занято, кроме кнопки меню */
export const usedKeys = (p: Page): string => {
  const n = p.keys.filter((b, i) => C().device.menuKey !== i + 1 && !isEmpty(b)).length;
  return n ? num(n, 'кнопка', 'кнопки', 'кнопок') : 'пустая';
};

export const pageMenu = (): MenuItem[] => {
  const n = C().pages.length;
  return [
    ['Переименовать', 'pencil', focusPageName],
    ['Сделать копию', 'dup', dupPage, { disabled: n >= maxPages() }],
    '-',
    ['Переставить выше', 'up', () => movePage(-1), { disabled: sel.value === 0 }],
    ['Переставить ниже', 'dn', () => movePage(1), { disabled: sel.value === n - 1 }],
    '-',
    ['Удалить страницу', 'trash', delPage, { disabled: n <= 1 }],
  ];
};
