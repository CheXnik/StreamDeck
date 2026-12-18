// ================================================ // «КНОПКИ», СЛЕВА: СТРАНИЦЫ
// Список страниц: раскладка (занятые кнопки), название, сколько занято, цвет на ленте. Перетаскиваются мышью,
// правая кнопка - меню страницы. Рисует детей #pagesBox
import { useRef } from 'preact/hooks';
import type { Page } from '../gen/Page';
import { isEmpty } from '../lib/actions';
import { C, maxPages } from '../state/app';
import { selectPage } from '../state/nav';
import { sel } from '../state/ui';
import { Icon } from '../ui/Icon';
import { popMenu } from '../ui/menu';
import { useSortable } from '../ui/sortable';
import { addPage, dragPage, pageMenu, usedKeys } from './pageOps';
import './pages.css';

/** Раскладка страницы: занятые кнопки светлые, кнопка меню - в полоску */
function PageMap({ p }: { p: Page }) {
  const menuKey = C().device.menuKey;
  return <span class="map" aria-hidden={true}>{p.keys.map((b, i) => <i class={menuKey === i + 1 ? 'm' : isEmpty(b) ? '' : 'f'} />)}</span>;
}

export function PagesPanel() {
  const c = C(), max = maxPages(), s = sel.value;
  const list = useRef<HTMLDivElement>(null);
  useSortable(list, null, dragPage);
  return (
    <>
      <div class="head"><h2>Страницы</h2><span class="val">{c.pages.length + ' из ' + max}</span></div>
      <div class="plist" ref={list}>
        {c.pages.map((p, i) => (
          <button class={'pg' + (i === s ? ' on' : '')} data-i={i} aria-current={i === s} title="Потяни, чтобы переставить. Правая кнопка - ещё"
            onClick={() => selectPage(i)}
            onContextMenu={e => { e.preventDefault(); if (i !== sel.peek()) selectPage(i); popMenu({ x: e.clientX, y: e.clientY }, pageMenu()); }}>
            <PageMap p={p} />
            <span><b>{p.name || 'Без названия'}</b><small>{usedKeys(p)}</small></span>
            <span class="led" style={'--c:' + p.color + ';--g:' + p.color} />
          </button>
        ))}
      </div>
      <button class="addpg" disabled={c.pages.length >= max} title={'Не больше ' + max} onClick={addPage}><Icon name="plus" />Новая страница</button>
    </>
  );
}
