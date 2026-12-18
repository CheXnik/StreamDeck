// ================================================ // «ПЛАТА» → «ПОДКЛЮЧЕНИЕ»
// На связи ли плата, что о ней известно, какой порт. Порт - из списка или найти плату самой (по VID:PID)
import { C, ports, status } from '../../state/app';
import { refreshPorts } from '../../state/board';
import { save } from '../../state/config';
import { IconButton } from '../../ui/Icon';
import { Field, Select } from '../../ui/controls';
import type { SectionBody } from '../grouped';

function ConnBig() {
  const S = status.value;
  return (
    <div id="connBig" class="big">
      <span class={'led ' + (S.connected ? 'ok' : S.asleep || S.flash ? '' : 'bad')} />
      <span>{S.connected ? 'Плата на связи' : S.asleep ? 'Плата спит' : S.flash ? 'Плата прошивается' : S.port ? 'Порт открыт, жду ответа' : 'Плата не найдена'}</span>
    </div>
  );
}

function Conn() {
  const S = status.value, d = S.device;
  const rows: [string, string][] = [['Порт', S.port || 'нет']];
  if (d) rows.push(['Название', d.name], ['Номер', d.id], ['Протокол', 'версия ' + d.proto]);
  if (!S.connected && S.problem) rows.push(['Что не так', S.problem]);
  return <dl class="kv" id="conn">{rows.map(([k, v]) => [<dt>{k}</dt>, <dd>{v}</dd>])}</dl>;
}

function PortSelect() {
  const cur = C().device.port || '', list = ports.value;
  const opts: [string, string][] = [['', 'Найти плату автоматически'], ...list.map(p => [p.name, p.name.replace('/dev/', '') + (p.deck ? ' (StreamDeck)' : p.label ? ' (' + p.label + ')' : '')] as [string, string])];
  if (cur && !list.some(p => p.name === cur)) opts.push([cur, cur + ' (не подключён)']);
  return <Select opts={opts} value={cur} onChange={v => { C().device.port = v; save(true); }} id="portSel" aria-label="Порт" />;
}

export function secLink(): SectionBody {
  return [null,
    <ConnBig />,
    <Conn />,
    <hr />,
    <Field label="Порт" hint="Порт может быть открыт только в одной программе: если открыт монитор порта (PlatformIO), закрой его.">
      <div class="row" id="portRow"><PortSelect /><IconButton icon="refresh" title="Обновить список портов" onClick={refreshPorts} /></div>
    </Field>];
}
