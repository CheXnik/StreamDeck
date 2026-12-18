// ================================================ // ЗНАЧОК ДЕЙСТВИЯ НА ЦВЕТНОЙ ПЛИТКЕ
// Raycast и Claude Code - их логотипами на тёмной плитке, остальные - значком на плитке своего цвета (ACT_INFO)
import { ACT_INFO } from '../lib/actions';
import { Icon } from '../ui/Icon';
import { AppImg, hasAppImg } from '../ui/Pad';

export function Badge({ type, icon }: { type: string; icon?: string }) {
  if (hasAppImg(type)) return <span class="bdg app"><AppImg type={type} /></span>;
  const c = ACT_INFO[type] || ACT_INFO.delay!;
  return <span class="bdg" style={'--b1:' + c[0] + ';--b2:' + c[1]}><Icon name={icon || type} /></span>;
}
