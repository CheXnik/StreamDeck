// ================================================ // ПЕРЕСТАНОВКА МЫШЬЮ
// Потянуть строку за handle (или за всю строку, если handle не задан): соседи расступаются, отпустил - onMove(откуда, куда).
// Строки - дети box с атрибутом data-i. Это был не щелчок - щелчок после перетаскивания гасится
import type { RefObject } from 'preact';
import { useEffect, useRef } from 'preact/hooks';

export function useSortable(box: RefObject<HTMLElement | null>, handle: string | null, onMove: (from: number, to: number) => void): void {
  const move = useRef(onMove);
  move.current = onMove;
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const down = (e: PointerEvent) => {
      const item = (e.target as Element).closest<HTMLElement>('[data-i]');
      if (e.button || !item || item.parentNode !== el || (handle && !(e.target as Element).closest(handle))) return;
      const items = [...el.children].filter((c): c is HTMLElement => (c as HTMLElement).dataset.i != null), from = items.indexOf(item);
      if (items.length < 2) return;
      const rects = items.map(c => c.getBoundingClientRect()), step = rects[from]!.height + (rects[1]!.top - rects[0]!.bottom);
      let to = from, on = false;
      const drag = (ev: PointerEvent) => {
        const dy = ev.clientY - e.clientY;
        if (!on && Math.abs(dy) < 6) return;
        on = true;
        item.classList.add('drag');
        item.style.transform = 'translateY(' + dy + 'px)';
        const mid = ev.clientY;                        // раскрытая строка высокая, поэтому считаем по мыши, а не по её середине
        to = from;
        while (to < items.length - 1 && mid > rects[to + 1]!.top + rects[to + 1]!.height / 2) to++;
        while (to > 0 && mid < rects[to - 1]!.top + rects[to - 1]!.height / 2) to--;
        items.forEach((c, i) => { if (i !== from) c.style.transform = i > from && i <= to ? 'translateY(' + -step + 'px)' : i < from && i >= to ? 'translateY(' + step + 'px)' : ''; });
      };
      const end = (ev: PointerEvent) => {
        window.removeEventListener('pointermove', drag);
        window.removeEventListener('pointerup', end);
        window.removeEventListener('pointercancel', end);
        if (!on) return;
        window.addEventListener('click', c => { c.stopPropagation(); c.preventDefault(); }, { capture: true, once: true });   // это был не щелчок
        setTimeout(() => {
          item.classList.remove('drag');
          items.forEach(c => { c.style.transform = ''; });
          if (ev.type === 'pointerup' && to !== from) move.current(from, to);
        }, 0);
      };
      window.addEventListener('pointermove', drag);
      window.addEventListener('pointerup', end);
      window.addEventListener('pointercancel', end);
    };
    el.addEventListener('pointerdown', down);
    return () => el.removeEventListener('pointerdown', down);
  }, [box.current, handle]);
}

/** Переставить элемент списка на месте */
export const moved = <T>(list: T[], from: number, to: number): void => { list.splice(to, 0, list.splice(from, 1)[0]!); };
