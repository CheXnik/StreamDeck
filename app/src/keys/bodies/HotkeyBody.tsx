// ================================================ // ДЕЙСТВИЕ «СОЧЕТАНИЕ КЛАВИШ»
// Сочетание - и текстом в поле, и записью с клавиатуры; клавиши сверху показывают, что получилось
import { useRef } from 'preact/hooks';
import type { ActionOf } from '../../lib/actions';
import { prettyKeys, SYS_KEYS } from '../../lib/hotkeys';
import { MAC } from '../../lib/platform';
import { status } from '../../state/app';
import { Hint, More, Select, Seg, Toggle } from '../../ui/controls';
import { CodeInput } from '../CodeInput';
import { Combo, RecordButton, useRecorder } from '../Recorder';

export function HotkeyBody({ a, changed, hold }: { a: ActionOf<'hotkey'>; changed: () => void; hold: boolean }) {
  const inp = useRef<HTMLInputElement>(null);
  const r = useRecorder(keys => { a.keys = keys; changed(); });
  return (
    <>
      <Combo keys={a.keys} shown={r.shown} input={inp} />
      <div class="row">
        <CodeInput value={a.keys || ''} placeholder={MAC ? 'cmd+shift+4' : 'ctrl+shift+s'} label="Сочетание текстом" onValue={v => { a.keys = v; changed(); }} inputRef={inp} />
        <RecordButton shown={r.shown} toggle={r.toggle} />
      </div>
      {/* выбрали готовое - список снова «Готовые сочетания…» (key: новое сочетание - новый список) */}
      <Select key={a.keys} opts={[['', 'Готовые сочетания…'], ...SYS_KEYS.map(([k, t]): [string, string] => [k, t + ', ' + prettyKeys(k)])]} value=""
        onChange={v => { if (v) { a.keys = v; changed(); } }} aria-label="Готовые сочетания" />
      {!hold && <Seg opts={[['tap', 'Нажать', 'нажать и отпустить'], ['down', 'Зажать', 'нажать и держать'], ['up', 'Отпустить', 'отпустить зажатые']]} value={a.mode || 'tap'}
        onChange={v => { a.mode = v; changed(); }} />}
      {!hold && a.mode === 'down' && <Hint>Клавиши останутся зажатыми, пока их не отпустит действие «Отпустить» с тем же сочетанием, например на отпускании кнопки (push-to-talk).</Hint>}
      {hold && <Hint>Клавиши зажаты, пока держишь кнопку, и отпускаются вместе с ней.</Hint>}
      {/* автоповтор - только в удержании: у остальных нет «пока держат» */}
      {hold && <Toggle label="Повторять, пока держат"
        hint="Как настоящая клавиатура, около 30 раз в секунду. Нужно, например, для голосового ввода Claude Code в терминале: он узнаёт удержание по повторам. Discord, играм и OBS не нужно."
        value={!!a.repeat} onChange={v => { a.repeat = v; changed(); }} />}
      <More title="Как записать и что можно вписать" texts={[
        'Нажми «Записать» и само сочетание. Системные (' + (MAC ? '⌘⇧5, ⌘Space' : 'Win+Shift+S') + ') на время записи не срабатывают. ' +
          'Только модификаторы (' + (MAC ? '⌘⌃' : 'Win+Ctrl') + ', например для push-to-talk) — зажми их и отпусти.',
        'Или впиши текстом в поле: модификаторы cmd, ctrl, alt (option), shift; клавиши — буквы, цифры, f1–f20, enter, tab, space, esc, up, down, left, right, ' +
          'через «+», например ' + (MAC ? 'cmd+shift+4' : 'ctrl+shift+s') + '. Раскладка не важна.' +
          (MAC ? ' ⌘Q, ⌘W, ⌘H занимает само окно — их только вписать.' : ''),
        status.value.bt ? 'Плата подключена как Bluetooth-клавиатура: сочетание нажмёт она, его увидят все программы' + (hold ? ' (с повтором — нажмёт программа: повторы под её контролем).' : '.')
          : 'Если программа не замечает нажатие (Discord), подключи плату как Bluetooth-клавиатуру: вкладка «Настройки», раздел «Bluetooth».',
      ]} />
    </>
  );
}
