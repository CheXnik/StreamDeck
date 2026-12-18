// ================================================ // ЗНАЧЕНИЯ В СПИСКЕ РАЗДЕЛОВ
// Справа от названия раздела - коротко, что в нём сейчас: «на связи», «200 мс», «70 %»
import { fmtSec } from '../lib/format';
import { PRESS_FX } from '../lib/actions';
import { C, info, status } from '../state/app';
import { boardFw, sleepAfter } from '../state/board';
import { glassMode, see } from '../state/glass';

export function sectionValue(id: string): string {
  const S = status.value, d = C().device;
  switch (id) {
    case 'link': return S.connected ? 'на связи' : S.asleep ? 'спит' : S.flash ? 'прошивка' : 'нет';
    case 'bt': return S.bt && S.connected ? 'подключён' : 'нет';
    case 'fw': return S.flash ? (S.flash.pct || 0) + ' %' : ({ same: 'свежая', old: 'старая', other: 'другая' } as Record<string, string>)[boardFw()] || '';
    case 'sleep': return fmtSec(sleepAfter());
    case 'keys': return d.holdMs + ' мс';
    case 'strip': return Math.round(d.brightness / 2.55) + ' %';
    case 'fx': return (PRESS_FX.find(f => f[0] === d.pressFx)?.[1] || '').toLowerCase();
    case 'color': return d.colorEq ? d.colorEq + ' %' : 'выкл';
    case 'ui': return !glassMode.value ? 'сплошное' : see.value ? see.value + ' %' : 'сплошное';
    case 'app': return info.value.version;
  }
  return '';
}
