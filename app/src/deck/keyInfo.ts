// ================================================ // ЧТО ПОКАЗАТЬ НА КНОПКЕ
// И в 3D, и в списках, и в плоской сетке (если 3D не загрузился)
import type { Binding } from '../gen/Binding';
import { faceOf, isEmpty } from '../lib/actions';
import { ICON } from '../lib/icons';
import { C, down, held } from '../state/app';
import { summaryB } from '../state/catalogs';
import { appImgs } from '../state/logos';
import { key, lookAt, lookOpen, sel, tab } from '../state/ui';
import type { KeyFace } from './types';

export function keyInfo(b: Binding, k: number): KeyFace {
  const c = C(), menu = c.device.menuKey === k, f = menu ? { icon: 'page', glyph: undefined, app: undefined } : faceOf(b);
  return {
    n: k, menu, empty: !menu && isEmpty(b) && !b.label, icon: f.icon ? ICON[f.icon] : undefined, iconName: f.icon, glyph: f.glyph,
    img: (!menu && f.app && appImgs.value[f.app]) || null,
    title: menu ? 'Меню' : b.label || (f.glyph ? '' : summaryB(b)),
    selected: tab.value === 'keys' && (lookOpen.value ? !c.look.sameKeys && lookAt.value === k - 1 : k === key.value),
    down: down.value.has(k), held: held.value.has(k),
  };
}

/** Все шесть кнопок открытой страницы */
export const pageFaces = (): KeyFace[] => C().pages[sel.value]!.keys.map((b, i) => keyInfo(b, i + 1));
