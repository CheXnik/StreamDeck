// ================================================ // «ПЛАТА» → «ТОЧНОСТЬ ЦВЕТОВ»
// Выравнивание яркости цветов (белый не слепит рядом с синим) и баланс белого. Палитру и белую заливку рисует
// программа поверх всего (set_fill); снимает их и смена страницы - галочки показывают правду (status.fill)
import { invoke } from '../../api/tauri';
import { C, status } from '../../state/app';
import { save } from '../../state/config';
import { More, Slider, Toggle } from '../../ui/controls';
import { devSet } from '../devSet';
import type { SectionBody } from '../grouped';

const CHANNELS: [string, string][] = [['Красный', '#ff5a5c'], ['Зелёный', '#2fd27a'], ['Синий', '#4a93ff']];

export function secColor(): SectionBody {
  const d = C().device, fill = status.value.fill;
  return [null,
    <h2>Одинаковая яркость цветов</h2>,
    <p class="hint">Рядом с синим белый слепит. Двигай ползунок, пока цвета палитры не станут одинаково яркими.</p>,
    <Toggle label="Показать палитру на ленте" hint="Красный, оранжевый, зелёный, синий и белый" value={fill === 'palette'} id="palSw"
      onChange={v => invoke('set_fill', { fill: v ? 'palette' : 'off' })} />,
    <Slider label="Выравнивание" min={0} max={100} value={d.colorEq} fmt={v => v ? v + ' %' : 'выключено'} onInput={v => devSet({ colorEq: v })} />,
    <More title="Почему так" texts={['В белом горят все три кристалла светодиода, в оранжевом — два, в синем — один. Выравнивание приглушает цвет тем сильнее, чем больше в нём горит кристаллов: на 100 % белый светит как синий. ' +
      'Общая яркость после этого почти не упирается в лимит тока — её можно поднять.']} />,
    <hr />,
    <h2>Баланс белого</h2>,
    <p class="hint">Залей ленту белым и убавь канал, который перебивает: белый в красноту — убавь красный, в голубизну — синий, в зелень — зелёный.</p>,
    <Toggle label="Залить ленту белым" value={fill === 'white'} id="wtSw" onChange={v => invoke('set_fill', { fill: v ? 'white' : 'off' })} />,
    CHANNELS.map(([t, color], k) => <Slider label={t} min={0} max={255} value={d.whiteBalance[k]!} color={color} onInput={v => { d.whiteBalance[k] = v; save(); }} />),
    <div class="btns"><button class="btn" onClick={() => devSet({ whiteBalance: [255, 255, 255] })}>Сбросить баланс</button></div>];
}
