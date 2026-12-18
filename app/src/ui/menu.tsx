// ================================================ // МЕНЮ, КАК В macOS
// У кнопки «⋯» и по правой кнопке мыши. popMenu(at, items): at - кнопка (меню под ней) или точка {x, y};
// пункт - [надпись, значок, что сделать, {disabled, keys}] или '-' (черта). Меню лежит прямо в body (портал)
import { signal } from '@preact/signals';
import { createPortal } from 'preact';   // не из preact/compat: тот ставит глобальный options.vnode на всё окно
import { useEffect, useLayoutEffect, useRef } from 'preact/hooks';
import { Icon } from './Icon';
import './menu.css';

export type MenuItem = [string, string, () => void, { disabled?: boolean; keys?: string }?] | '-';
type At = HTMLElement | { x: number; y: number };

const menu = signal<{ at: At; items: MenuItem[] } | null>(null);
let shut: At | null = null;           // по какой «⋯» щёлкнули, чтобы закрыть: второй щелчок по ней только закрывает

const isEl = (at: At | null | undefined): at is HTMLElement => !!at && 'getBoundingClientRect' in at;

export function closeMenu(): void {
  const m = menu.peek();
  if (!m) return;
  if (isEl(m.at)) m.at.classList.remove('open');
  menu.value = null;
}

export function popMenu(at: At, items: MenuItem[]): void {
  if (shut && shut === at) { shut = null; return; }
  closeMenu();
  if (isEl(at)) at.classList.add('open');
  menu.value = { at, items };
}

export const menuOpen = (): boolean => !!menu.peek();

export function MenuHost() {
  const ref = useRef<HTMLDivElement>(null);
  const m = menu.value;
  // под кнопкой или у точки; не влезает снизу - над ней
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || !m) return;
    const r = isEl(m.at) ? m.at.getBoundingClientRect() : null;
    const w = el.offsetWidth, hh = el.offsetHeight;
    const p = isEl(m.at) ? null : m.at;
    let x = r ? r.left : p!.x, y = r ? r.bottom + 4 : p!.y + 2;
    if (y + hh > innerHeight - 8) y = Math.max(8, (r ? r.top - 4 : p!.y) - hh);
    el.style.left = Math.max(8, Math.min(x, innerWidth - w - 8)) + 'px';
    el.style.top = y + 'px';
  }, [m]);
  useEffect(() => {
    const down = (e: MouseEvent) => {
      const cur = menu.peek();
      if (!cur || ref.current?.contains(e.target as Node)) return;
      shut = isEl(cur.at) && cur.at.contains(e.target as Node) ? cur.at : null;
      closeMenu();
    };
    const key = (e: KeyboardEvent) => {
      const el = ref.current;
      if (!menu.peek() || !el) return;
      if (e.key === 'Escape') { e.preventDefault(); e.stopImmediatePropagation(); closeMenu(); return; }
      if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
      e.preventDefault(); e.stopImmediatePropagation();
      const all = [...el.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')], i = all.indexOf(document.activeElement as HTMLButtonElement);
      const n = i < 0 ? (e.key === 'ArrowDown' ? 0 : all.length - 1) : (i + (e.key === 'ArrowDown' ? 1 : all.length - 1)) % all.length;
      all[n]?.focus();
    };
    const wheel = (e: WheelEvent) => { if (menu.peek() && !ref.current?.contains(e.target as Node)) closeMenu(); };
    addEventListener('mousedown', down, true);
    addEventListener('keydown', key, true);
    addEventListener('resize', closeMenu);
    addEventListener('blur', closeMenu);
    addEventListener('wheel', wheel, { passive: true });
    return () => {
      removeEventListener('mousedown', down, true);
      removeEventListener('keydown', key, true);
      removeEventListener('resize', closeMenu);
      removeEventListener('blur', closeMenu);
      removeEventListener('wheel', wheel);
    };
  }, []);
  if (!m) return null;
  return createPortal(
    <div class="menu" role="menu" ref={ref}>
      {m.items.map(it => it === '-' ? <hr /> : (
        <button type="button" role="menuitem" disabled={!!it[3]?.disabled} aria-label={it[0]} onClick={() => { closeMenu(); it[2](); }}>
          <Icon name={it[1]} /><span>{it[0]}</span><span class="sc">{it[3]?.keys || ''}</span>
        </button>
      ))}
    </div>,
    document.body,
  );
}
