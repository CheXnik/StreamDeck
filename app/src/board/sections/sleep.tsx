// ================================================ // «ПЛАТА» → «СОН»
// Усыпить сейчас (то же, что луна в шапке) и через сколько тишины плата засыпает сама (device.sleepSec)
import { fmtSec } from '../../lib/format';
import { sleepAfter, sleepBoard, sleepState } from '../../state/board';
import { Icon } from '../../ui/Icon';
import { Slider } from '../../ui/controls';
import { devSet } from '../devSet';
import type { SectionBody } from '../grouped';

const sleepText = (v: number) => 'Программа закрыта или компьютер спит — через ' + fmtSec(v) + ' тишины плата засыпает. Усыпить сразу можно и луной в шапке окна.';

function SleepBox() {
  const { can, note } = sleepState();
  return (
    <div id="sleepBox">
      <div class="btns"><button class="btn acc" disabled={!can} onClick={sleepBoard}><Icon name="moon" />Усыпить плату</button></div>
      {note && <p class="hint" style="margin-top:10px">{note}</p>}
    </div>
  );
}

export function secSleep(): SectionBody {
  return ['Лента гаснет, Bluetooth и USB выключаются, процессор спит. Плата не греется, а для компьютера она как выдернутая.',
    <SleepBox />,
    <hr />,
    <h2>Как разбудить</h2>,
    <p class="hint">Нажми любую её кнопку. Плата перезагрузится, и программа подключится к ней сама. Нажатие, которым будят, только будит: действие кнопки не срабатывает.</p>,
    <h2>Когда засыпает сама</h2>,
    <Slider label="Уснуть, если не слышит программу" min={5} max={300} step={5} value={sleepAfter()} fmt={fmtSec} onInput={v => devSet({ sleepSec: v })} />,
    <p class="hint" id="sleepHint">{sleepText(sleepAfter())}</p>];
}
