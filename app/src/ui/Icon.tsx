// ================================================ // ЗНАЧОК
import type { ButtonHTMLAttributes } from 'preact';
import { ICON } from '../lib/icons';

/** Значок lucide по имени из ICON (lib/icons.ts) */
export function Icon({ name }: { name: string }) {
  return <svg viewBox="0 0 24 24" class="i" aria-hidden="true"><path d={ICON[name] || ''} /></svg>;
}

type ButtonProps = Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'icon' | 'title'>;

/** Кнопка-значок: подсказка - она же название для экранного диктора */
export function IconButton({ icon, title, class: cls = 'ib', ...rest }: ButtonProps & { icon: string; title: string; class?: string }) {
  return <button type="button" class={cls} title={title} aria-label={title} {...rest}><Icon name={icon} /></button>;
}
