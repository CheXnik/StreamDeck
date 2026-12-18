// ================================================ // ПЛАШКИ О ПРОБЛЕМАХ
// Над моделью: прошивка идёт, плата спит, нет связи, прошивка не та, нет разрешения нажимать клавиши.
// В самом разделе «Платы» то же видно и без плашки - там её нет
import type { ComponentChildren } from 'preact';
import { invoke } from '../api/tauri';
import { config, info, status } from '../state/app';
import { boardFw, flashBoard, fwName } from '../state/board';
import { openSection } from '../state/nav';
import { section, tab } from '../state/ui';
import { Icon } from '../ui/Icon';
import './Problems.css';

/** Ход прошивки полоской */
export function FlashBar() {
  const f = status.value.flash;
  return f && f.pct != null ? <div class="prog"><i style={'width:' + f.pct + '%'} /></div> : null;
}

const Banner = ({ text, btn }: { text: ComponentChildren; btn?: ComponentChildren }) => <div class="banner"><Icon name="alert" /><div>{text}</div>{btn}</div>;

export function Problems() {
  if (!config.value) return <div id="problem" role="status" />;
  const S = status.value, b = boardFw(), at = (id: string) => tab.value === 'dev' && section.value === id, FW = info.value.firmware;
  const main = S.flash ? at('fw') ? null : <div class="banner"><div>{S.flash.text + '. Не отключай плату, программу закрывать не нужно.'}<FlashBar /></div></div>
    : S.asleep ? at('sleep') ? null : <div class="banner"><Icon name="moon" /><div>Плата спит. Разбудит любая её кнопка.</div></div>
    : !S.connected ? <Banner text={S.problem || (S.port ? 'Порт ' + S.port + ' открыт, жду ответа платы…' : 'Ищу плату…')}
      btn={at('link') ? null : <button class="btn" onClick={() => openSection('link')}>Подключение</button>} />
    : (b === 'old' || b === 'other') && !at('fw') ? <Banner text={b === 'old' ? 'На плате старая прошивка. В программу вложена новая: обнови плату, программу закрывать не нужно.'
      : 'На плате другая прошивка, не та, что вложена в программу (' + fwName(FW!) + ').'} btn={<button class="btn acc" onClick={flashBoard}>Прошить</button>} />
    : null;
  return (
    <div id="problem" role="status">
      {main}
      {S.keyboard === false && <Banner text={'Нет разрешения нажимать клавиши: сочетания, текст и медиа не сработают. Включи StreamDeck в «Универсальном доступе». ' +
        'Если он там уже включён — удали его кнопкой «−», добавь заново и перезапусти программу.'}
        btn={<button class="btn" onClick={() => invoke('open_keyboard_settings')}>Открыть</button>} />}
    </div>
  );
}
