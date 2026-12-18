// ================================================ // СПИСОК КОМАНД RAYCAST С ПОИСКОМ
// Расширения из магазина (по названию), потом встроенные; заголовок группы липкий. Открыли - курсор в поиск,
// выбранная команда видна в середине списка. Esc - закрыть, Enter - первая найденная
import type { ComponentChildren } from 'preact';
import { useEffect, useRef } from 'preact/hooks';
import type { Action } from '../../gen/Action';
import { rcParse, type RaycastItem } from '../../lib/raycast';
import { rcCatalog, raycastItems } from '../../state/catalogs';
import { Icon, IconButton } from '../../ui/Icon';
import { rcClose, rcQuery } from '../raycastState';

export function RaycastPicker({ a, link, pick }: { a: Action; link: string; pick: (it: RaycastItem) => void }) {
  const items = raycastItems(), base = rcParse(link).base.toLowerCase();
  const words = rcQuery.value.toLowerCase().split(/\s+/).filter(Boolean);
  const found = (it: RaycastItem) => { const f = [it.title, it.group, it.sub, it.words, it.link].join(' ').toLowerCase(); return words.every(w => f.includes(w)); };
  const q = useRef<HTMLInputElement>(null), list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    q.current?.focus();
    const on = list.current?.querySelector<HTMLElement>('button.on');
    if (on && list.current) list.current.scrollTop = on.offsetTop - list.current.clientHeight / 2;
  }, []);
  // группы по порядку: заголовок, потом её команды
  const rows: ComponentChildren[] = [];
  let group: string | null = null, shown = 0, groupShown = false, head: { g: string; img?: string | null; icon: string; i: number } | null = null;
  const heads: { g: string; img?: string | null; icon: string; i: number; shown: boolean }[] = [];
  for (const it of items) {
    if (group === null || group !== it.group) {
      if (head) heads.push({ ...head, shown: groupShown });
      group = it.group; groupShown = false;
      head = { g: it.group, img: it.img, icon: it.icon, i: rows.length };
      rows.push(null);                                    // место под заголовок
    }
    const ok = found(it);
    if (ok) { shown++; groupShown = true; }
    rows.push(<button type="button" class={it.link.toLowerCase() === base ? 'on' : ''} title={it.link} hidden={!ok} onClick={() => pick(it)}>
      <b>{it.title}</b>{it.sub && <small>{it.sub}</small>}</button>);
  }
  if (head) heads.push({ ...head, shown: groupShown });
  for (const h of heads) rows[h.i] = <h4 data-g={h.g} hidden={!h.shown}>{h.img ? <img src={h.img} alt="" /> : <Icon name={h.icon} />}{h.g}</h4>;
  return (
    <div class="rcpick">
      <div class="row">
        <input type="search" value={rcQuery.value} placeholder="Найти команду…" autocomplete="off" aria-label="Найти команду Raycast" ref={q}
          onInput={e => { rcQuery.value = e.currentTarget.value; }}
          onKeyDown={e => {
            if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); rcClose(a); }
            else if (e.key === 'Enter') { const first = items.find(found); if (first) pick(first); }
          }} />
        <IconButton icon="refresh" title="Обновить список: поставил расширение в Raycast — нажми" onClick={() => rcCatalog(true)} />
      </div>
      <div class="rclist" ref={list}>{rows}</div>
      <p class="hint" hidden={shown > 0}>Ничего не нашлось. Любую команду можно взять ссылкой: выдели её в Raycast и нажми ⇧⌘C.</p>
    </div>
  );
}
