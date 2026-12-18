// ================================================ // КОГДА СРАБОТАЕТ: ГРАФИК НАЖАТИЯ
// Вниз - нажали, вверх - отпустили; оранжевым - момент, когда срабатывает выбранное событие
import type { Trig } from '../lib/actions';

const X = { down: 52, hold: 190, up: 300, tap: 114 }, hi = 22, lo = 46;

export function Wave({ t, holdMs }: { t: Trig; holdMs: number }) {
  const end = t === 'tap' ? X.tap : X.up;
  const hot = { press: `M${X.down} ${lo}V${hi}`, tap: `M${X.tap} ${hi}V${lo}`, hold: `M${X.hold} ${hi}H${X.up}`, release: `M${X.up} ${hi}V${lo}` }[t];
  return (
    <svg class="wave" viewBox="0 0 372 66" aria-hidden="true">
      <line x1={X.hold} y1="10" x2={X.hold} y2={lo + 4} />
      {t === 'hold' && <path class="fill" d={`M${X.hold} ${hi}H${X.up}V${lo}H${X.hold}z`} />}
      <path d={`M14 ${lo}H${X.down}V${hi}H${end}V${lo}H358`} />
      <path class="hot" d={hot} />
      <text x={X.down} y="62" text-anchor="middle">нажал</text>
      <text x={X.hold} y="62" text-anchor="middle">{`${+holdMs} мс`}</text>
      <text x={end} y="62" text-anchor="middle">отпустил</text>
    </svg>
  );
}
