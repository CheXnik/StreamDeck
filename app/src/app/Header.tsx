// ================================================ // ШАПКА
// Значок и название, отменить/вернуть правку, вкладки, связь с платой (щелчок - раздел «Подключение»), луна сна;
// на Windows в правом углу - кнопки окна (WinButtons)
import { C, config, status } from '../state/app';
import { sleepBoard, sleepState } from '../state/board';
import { history, redo, undo } from '../state/config';
import { openSection, showTab } from '../state/nav';
import { updates } from '../state/plugins';
import { tab, type Tab } from '../state/ui';
import { MAC } from '../lib/platform';
import { Icon } from '../ui/Icon';
import { WinButtons } from './WinButtons';
import './Header.css';

const TABS: [Tab, string, number][] = [['keys', 'Кнопки', 1], ['dev', 'Настройки', 2], ['log', 'Журнал', 3], ['plug', 'Плагины', 4]];

export function Header() {
  const ready = !!config.value;
  return (
    <header class="bar" data-tauri-drag-region="deep">
      <div class="brand"><span class="glyph" aria-hidden="true"><i /><i /><i /><i /><i /><i /></span><span>StreamDeck</span>
        <History ready={ready} />
      </div>
      <nav class="tabs" aria-label="Разделы">
        {TABS.map(([t, name, n]) => {
          // у «Плагинов» - сколько из них можно обновить из каталога
          const up = t === 'plug' && ready ? updates() : 0;
          return (
            <button data-tab={t} data-key={n} class={tab.value === t ? 'on' : ''} aria-current={tab.value === t ? 'page' : 'false'}
              title={(MAC ? '⌘' : 'Ctrl+') + n + (up ? ' · обновлений: ' + up : '')} onClick={() => showTab(t)}>
              {name}{up > 0 && <span class="tabbadge" aria-label={'обновлений: ' + up}>{up}</span>}
            </button>
          );
        })}
      </nav>
      <div class="state">
        {ready ? <Conn /> : <button class="conn" id="connChip"><span class="led" id="dot" /><span id="connText">Нет платы</span></button>}
        <Moon ready={ready} />
      </div>
      <WinButtons />
    </header>
  );
}

/** Отменить и вернуть правку: ⌘Z / ⇧⌘Z */
function History({ ready }: { ready: boolean }) {
  const h = history.value, mod = MAC ? '⌘' : 'Ctrl+';
  return (
    <div class="hist">
      <button class="ib" id="undoBtn" aria-label="Отменить правку" disabled={!h.undo} title={ready ? 'Отменить правку (' + mod + 'Z)' : undefined} onClick={undo}>{ready && <Icon name="undo" />}</button>
      <button class="ib" id="redoBtn" aria-label="Вернуть правку" disabled={!h.redo} title={ready ? 'Вернуть правку (' + (MAC ? '⇧⌘' : 'Ctrl+Shift+') + 'Z)' : undefined} onClick={redo}>{ready && <Icon name="redo" />}</button>
    </div>
  );
}

/** Связь с платой */
function Conn() {
  const S = status.value, name = S.device?.name || 'Плата';
  const [cls, text] = S.flash ? ['', 'Прошивается' + (S.flash.pct != null ? ' ' + S.flash.pct + ' %' : '…')]
    : S.connected ? ['ok', name + ' на связи'] : S.asleep ? ['', 'Плата спит'] : ['bad', S.port ? 'Жду ответа…' : 'Нет платы'];
  return (
    <button class="conn" id="connChip" title={[text, S.connected ? S.port : S.problem, 'Щёлкни, чтобы открыть подключение'].filter(Boolean).join('. ')}
      onClick={() => openSection(S.flash ? 'fw' : 'link')}>
      <span class={'led ' + cls} id="dot" /><span id="connText">{text}</span>
    </button>
  );
}

/** Луна: не disabled, а класс off - иначе WebKit не покажет подсказку, почему нельзя */
function Moon({ ready }: { ready: boolean }) {
  if (!ready) return <button class="ib off" id="sleepBtn" aria-label="Усыпить плату"><Icon name="moon" /></button>;
  void C();
  const { can, note } = sleepState();
  return (
    <button class={'ib' + (can ? '' : ' off')} id="sleepBtn" aria-label="Усыпить плату" aria-disabled={!can}
      title={can ? 'Усыпить плату: Bluetooth и USB выключатся, разбудит любая её кнопка' : note} onClick={() => { if (sleepState().can) sleepBoard(); }}>
      <Icon name="moon" />
    </button>
  );
}
