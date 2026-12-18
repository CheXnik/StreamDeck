// ================================================ // ДЕЙСТВИЕ «CLAUDE CODE»
// Новое окно терминала с Claude Code в папке. В удержании - сразу голосовой ввод, пока держат кнопку
import { invoke } from '../../api/tauri';
import type { ActionOf } from '../../lib/actions';
import { MAC } from '../../lib/platform';
import { Field, Hint, More, Seg, Toggle } from '../../ui/controls';
import { CodeInput } from '../CodeInput';

export function ClaudeBody({ a, changed, hold }: { a: ActionOf<'claude'>; changed: () => void; hold: boolean }) {
  const voice = hold && a.voice !== false;
  return (
    <>
      <Field label="Папка">
        <div class="row">
          <CodeInput value={a.folder || ''} placeholder={MAC ? '~/Projects/…' : 'C:\\Projects\\…'} label="Папка" onValue={v => { a.folder = v; changed(); }} />
          <button class="btn" onClick={() => invoke('pick_folder', { title: 'Папка для Claude Code' }).then(p => { if (p) { a.folder = p; changed(); } })}>Выбрать…</button>
        </div>
      </Field>
      {MAC && <Field label="Терминал"><Seg opts={[['auto', 'Сам', 'Ghostty, если он установлен, иначе Терминал'], ['ghostty', 'Ghostty'], ['terminal', 'Терминал']]}
        value={a.terminal || 'auto'} onChange={v => { a.terminal = v; changed(); }} /></Field>}
      {hold && <Toggle label="Сразу голосовой ввод" hint="Запись идёт, пока держишь кнопку" value={a.voice !== false} onChange={v => { a.voice = v; changed(); }} />}
      {voice && <Field label="Клавиша диктовки" hint="Как в Claude Code: по умолчанию Space. Если переназначал voice:pushToTalk в ~/.claude/keybindings.json, впиши ту же.">
        <CodeInput value={a.key || ''} placeholder="space" label="Клавиша диктовки" onValue={v => { a.key = v; changed(); }} />
      </Field>}
      <Hint>{voice ? 'Держи кнопку: откроется новый терминал с Claude Code, и через 2–3 секунды начнётся запись. Отпустил — запись остановилась, текст в поле ввода.'
        : 'Открывает новое окно терминала с Claude Code в этой папке.' + (hold ? '' : ' Чтобы сразу включался голосовой ввод, поставь это действие в «Удержание».')}</Hint>
      <More title="Что ещё знать" texts={[
        voice && 'Отпустишь раньше, чем Claude запустился, — он просто откроется. Голосовой ввод должен быть включён в самом Claude Code в режиме hold: команда /voice hold.',
        MAC && 'В первый раз macOS спросит, можно ли StreamDeck управлять Ghostty или Терминалом, — разреши.',
        'В папке, где Claude ещё не запускался, он сначала спросит, доверять ли ей, — ответь в терминале.',
      ]} />
    </>
  );
}
