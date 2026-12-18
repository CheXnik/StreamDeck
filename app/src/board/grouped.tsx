// ================================================ // РАЗДЕЛ ГРУППАМИ СТРОК
// Как списки в «Системных настройках»: строки в скруглённой рамке с волосяными линиями. Группы в разделе разделены
// <hr>; <h2> - заголовок группы (подсказка сразу за ним - под заголовком); подсказки, «Что ещё знать» и кнопки
// в конце группы - под рамкой. Разбирает vnode по тегу и классу: подсказка - <p class="hint">, «Что ещё знать» - More
import { isValidElement, type ComponentChildren, type VNode } from 'preact';
import { More } from '../ui/controls';

export type SectionBody = [intro: string | null, ...body: ComponentChildren[]];

const classOf = (v: VNode): string[] => String((v.props as { class?: unknown }).class || '').split(/\s+/);
const isHint = (v: VNode): boolean => v.type === 'p' && classOf(v).includes('hint');
/** Под рамкой в конце группы: подсказка, «Что ещё знать», кнопки */
const isFoot = (v: VNode): boolean => isHint(v) || v.type === More || (v.type === 'details' && classOf(v).includes('more')) || classOf(v).includes('btns');

/** Только элементы, вложенные списки раскрыты (как flat(4)); пустое, строки и числа пропускаются */
function elements(items: ComponentChildren[], depth = 4): VNode[] {
  const out: VNode[] = [];
  for (const it of items) {
    if (Array.isArray(it)) { if (depth > 0) out.push(...elements(it, depth - 1)); }
    else if (isValidElement(it)) out.push(it);
  }
  return out;
}

export function grouped(body: ComponentChildren[]): VNode[] {
  const out: VNode[] = [];
  let rows: VNode[] = [], head: VNode | null = null, lead: VNode[] = [];
  const flush = () => {
    const foot: VNode[] = [];
    while (rows.length && isFoot(rows[rows.length - 1]!)) foot.unshift(rows.pop()!);
    if (head || lead.length || rows.length || foot.length) out.push(<section class="grp">{head}{lead}{rows.length ? <div class="box">{rows}</div> : null}{foot}</section>);
    rows = []; head = null; lead = [];
  };
  for (const el of elements(body)) {
    if (el.type === 'hr') { flush(); continue; }
    if (el.type === 'h2') { flush(); head = el; continue; }
    if (head && !rows.length && isHint(el)) { lead.push(el); continue; }
    rows.push(el);
  }
  flush();
  return out;
}
