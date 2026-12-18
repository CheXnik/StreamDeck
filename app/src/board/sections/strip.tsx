// ================================================ // «ПЛАТА» → «ЯРКОСТЬ»
// Яркость ленты, номер страницы после переключения, волна без программы, разворот ленты
import { C } from '../../state/app';
import { ColorField, Slider, Toggle } from '../../ui/controls';
import { devSet } from '../devSet';
import type { SectionBody } from '../grouped';

export function secStrip(): SectionBody {
  const d = C().device;
  return [null,
    <Slider label="Яркость" min={1} max={255} value={d.brightness} fmt={v => Math.round(v / 2.55) + ' %'} onInput={v => devSet({ brightness: v })} />,
    <Slider label="Номер страницы после переключения" min={0} max={5000} step={100} value={d.pageShowMs}
      fmt={v => v ? (v / 1000).toFixed(1).replace('.', ',') + ' с' : 'не показывать'} onInput={v => devSet({ pageShowMs: v })} />,
    <hr />,
    <Toggle label="Волна, пока программа не запущена" hint="Иначе без программы лента тёмная" value={d.idle} onChange={v => devSet({ idle: v })} />,
    d.idle && <ColorField label="Цвет волны" value={d.idleColor} onInput={v => devSet({ idleColor: v })} />,
    <hr />,
    <Toggle label="Перевернуть ленту" hint="Если светодиоды идут справа налево: порядок переворачивает прошивка, перепаивать не нужно"
      value={d.reversed} onChange={v => devSet({ reversed: v })} />];
}
