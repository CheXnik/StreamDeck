// ================================================ // КАК ГОРИТ СВЕТОДИОД
// Узор, цвета, период. Один редактор и для действия «Светодиод», и для своей подсветки страницы
import type { Led } from '../gen/Led';
import { LED_COLORS, PAT } from '../lib/actions';
import { ColorField, Slider, Tiles } from '../ui/controls';

type LedLike = Pick<Led, 'color' | 'color2' | 'pattern' | 'ms'>;

export function LedLook({ o, changed }: { o: LedLike; changed: () => void }) {
  const blinks = o.pattern !== 'solid';
  return (
    <>
      <Tiles list={PAT} value={o.pattern} onChange={v => { o.pattern = v; changed(); }} cls="five" />
      <ColorField label="Цвет" value={o.color} onInput={v => { o.color = v; changed(); }} />
      {blinks && <ColorField label="Второй цвет" value={o.color2} onInput={v => { o.color2 = v; changed(); }} presets={['#000000', ...LED_COLORS.slice(0, 8)]} />}
      {blinks && <Slider label="Период" min={100} max={3000} step={50} value={o.ms} fmt={v => (v / 1000).toFixed(2).replace('.', ',') + ' с'} onInput={v => { o.ms = v; changed(); }} />}
    </>
  );
}
