// ================================================ // РАСКЛАДКА КНОПОК 3×2
// Выбрать кнопку и увидеть, какие свободны: в редакторе кнопки, в «Настройки» → «Кнопки» (кнопка меню).
// face - на кнопках значки их действий, а не номера
import type { Binding } from '../gen/Binding';
import { faceOf, isEmpty } from '../lib/actions';
import { C, down } from '../state/app';
import { summaryB } from '../state/catalogs';
import { appImgs } from '../state/logos';
import { sel } from '../state/ui';
import { Icon } from './Icon';

/** Логотип программы (Raycast, Claude Code), если он загрузился; иначе null */
export function AppImg({ type }: { type?: string }) {
  const im = type ? appImgs.value[type] : undefined;
  return im ? <img class="appimg" src={im.src} alt="" /> : null;
}
export const hasAppImg = (type?: string): boolean => !!type && !!appImgs.value[type];

/** Значок кнопки: меню - страницы, иначе логотип программы или значок первого действия */
export function FaceIcon({ b, menu }: { b: Binding; menu: boolean }) {
  if (menu) return <Icon name="page" />;
  const f = faceOf(b);
  return hasAppImg(f.app) ? <AppImg type={f.app} /> : <Icon name={f.icon || ''} />;
}

export function Pad({ on, pick, face }: { on: number; pick: (k: number) => void; face?: boolean }) {
  const c = C(), d = down.value;
  return (
    <div class="pad" role="group" aria-label="Кнопки устройства">
      {c.pages[sel.value]!.keys.map((b, i) => {
        const k = i + 1, menu = c.device.menuKey === k;
        return (
          <button type="button" data-k={k} class={(on === k ? 'on ' : '') + (face && isEmpty(b) && !menu ? 'empty ' : '') + (d.has(k) ? 'down' : '')} aria-pressed={on === k}
            title={'Кнопка ' + k + (face ? ': ' + (menu ? 'меню' : b.label || summaryB(b) || 'пусто') : '')} onClick={() => pick(k)}>
            {face && (menu || !isEmpty(b)) ? <FaceIcon b={b} menu={menu} /> : k}
          </button>
        );
      })}
    </div>
  );
}
