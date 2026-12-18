// ================================================ // «ПЛАТА» → «BLUETOOTH»
// Плата - ещё и Bluetooth-клавиатура: подключённая, она нажимает сочетания сама, их видят все программы (Discord)
import { MAC } from '../../lib/platform';
import { status } from '../../state/app';
import { More } from '../../ui/controls';
import type { SectionBody } from '../grouped';

function BtBig() {
  const S = status.value, old = !!S.device && S.device.proto < 3, on = S.connected && S.bt;
  return (
    <div id="btBig" class="big">
      <span class={'led ' + (on ? 'ok' : '')} />
      <span>{old ? 'Прошивка не умеет Bluetooth: обнови её' : on ? 'Подключена, сочетания нажимает плата' : 'Не подключена, сочетания нажимает программа'}</span>
    </div>
  );
}

const STEPS = MAC
  ? ['Открой Системные настройки → Bluetooth.', 'Найди «StreamDeck» и нажми «Подключить».', 'Если macOS попросит определить клавиатуру, закрой это окно.']
  : ['Открой Параметры → Bluetooth и устройства.', 'Нажми «Добавить устройство» → Bluetooth.', 'Выбери «StreamDeck».'];

export function secBt(): SectionBody {
  const name = status.value.device?.name || 'StreamDeck';
  return ['Плата — ещё и Bluetooth-клавиатура «' + name + '». Пока она подключена к компьютеру, сочетания нажимает она сама, как настоящая клавиатура, и их видят все программы.',
    <BtBig />,
    <hr />,
    <h2>Подключить один раз</h2>,
    <ol class="steps">{STEPS.map(t => <li><span>{t}</span></li>)}</ol>,
    <p class="hint">Дальше плата подключается сама.</p>,
    <More title="Зачем это нужно" texts={['Discord, например, нажатий от программ не видит вовсе — только от клавиатур. Если плата не подключена по Bluetooth, сочетания нажимает программа.']} />];
}
