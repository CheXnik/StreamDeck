// ================================================ // «ПЛАТА» → «ПРОШИВКА»
// Прошивка вложена в программу при её сборке: сравнить с той, что на плате, и прошить прямо отсюда
import { FlashBar } from '../../app/Problems';
import { info, status } from '../../state/app';
import { boardFw, flashBoard, fwName } from '../../state/board';
import { More } from '../../ui/controls';
import type { SectionBody } from '../grouped';

function FwBig() {
  const S = status.value, FW = info.value.firmware, b = boardFw();
  const [cls, text] = S.flash ? ['', S.flash.text] : !FW ? ['bad', 'В программе нет прошивки'] : b === 'same' ? ['ok', 'Свежая, обновлять не нужно'] : b ? ['bad', 'Есть новая прошивка'] : ['', 'Плата не на связи'];
  return <div id="fwBig" class="big"><span class={'led ' + cls} /><span>{text}</span></div>;
}

function FwInfo() {
  const S = status.value, FW = info.value.firmware, b = boardFw();
  const board = S.flash ? 'прошивается' : !S.connected ? 'плата не на связи' : b === 'same' ? 'та же сборка' : b === 'old' ? 'старая: не сообщает свою сборку'
    : S.device?.fw ? 'сборка ' + S.device.fw.slice(0, 8) : 'неизвестно';
  const rows: [string, string][] = [['В программе', FW ? fwName(FW) : 'нет: программа собрана без прошивки (npm run build вкладывает её сама)'], ['На плате', board]];
  return <dl class="kv" id="fwInfo">{rows.map(([k, v]) => [<dt>{k}</dt>, <dd>{v}</dd>])}</dl>;
}

function FwButton() {
  const S = status.value, b = boardFw();
  return (
    <button class={'btn' + (b === 'old' || b === 'other' ? ' acc' : '')} disabled={!info.value.firmware || !!S.flash} onClick={flashBoard}>
      {S.flash ? 'Прошиваю…' : b === 'same' ? 'Прошить заново' : 'Прошить плату'}
    </button>
  );
}

export function secFw(): SectionBody {
  return ['Прошивка вложена в программу при её сборке. Прошить плату можно прямо отсюда, не закрывая программу.',
    <FwBig />, <div id="fwBar" hidden={!status.value.flash}><FlashBar /></div>,
    <FwInfo />,
    <div class="btns" id="fwBtns"><FwButton /></div>,
    <More title="Что произойдёт" texts={['Прошивка займёт секунд 15, плата перезагрузится, настройки и подключение по Bluetooth сохранятся.',
      'Плата не отвечает (например, прошивка испорчена)? Прошить её всё равно можно, если она видна по USB.']} />];
}
