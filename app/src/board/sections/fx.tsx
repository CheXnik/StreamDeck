// ================================================ // «ПЛАТА» → «ЭФФЕКТ НАЖАТИЯ»
// Короткий эффект на ленте при нажатии любой кнопки - рисует сама плата, модель в окне повторяет
import { invoke } from '../../api/tauri';
import { deckView } from '../../deck/view';
import { PRESS_FX, PRESS_HINT } from '../../lib/actions';
import { C } from '../../state/app';
import { saveNow } from '../../state/config';
import { Icon } from '../../ui/Icon';
import { ColorField, Slider, Tiles } from '../../ui/controls';
import { devSet } from '../devSet';
import type { SectionBody } from '../grouped';

export function secFx(): SectionBody {
  const d = C().device;
  return ['При нажатии любой кнопки — короткий эффект на ленте поверх всего. Рисует его сама плата: срабатывает сразу и даже без программы.',
    <Tiles list={PRESS_FX} value={d.pressFx} onChange={v => devSet({ pressFx: v })} cls="four" />,
    ...(d.pressFx === 'off' ? [] : [
      <p class="hint">{PRESS_HINT[d.pressFx]}</p>,
      <ColorField label="Цвет" value={d.pressColor} onInput={v => devSet({ pressColor: v })} />,
      <Slider label="Длительность" min={100} max={2000} step={50} value={d.pressMs} fmt={v => v + ' мс'} onInput={v => devSet({ pressMs: v })} />,
      // сначала настройки на плату, потом показ - иначе плата покажет старый эффект
      <div class="btns"><button class="btn acc" onClick={() => saveNow().then(() => {
        invoke('preview_press_fx');
        deckView.peek()?.press(2);   // плата показывает его от средней кнопки (DeckMsg::PressFx)
      })}><Icon name="play" />Показать на ленте</button></div>])];
}
