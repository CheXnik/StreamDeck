// ================================================ // «ПЛАТА» → «СКРИНШОТЫ»
// Общее для всех действий «Скриншот» на кнопках: папка, имя файла (как его сделает программа), звук щелчка
import { invoke } from '../../api/tauri';
import type { Screenshots } from '../../gen/Screenshots';
import { shotName } from '../../lib/shots';
import { C, info } from '../../state/app';
import { save } from '../../state/config';
import { toast } from '../../ui/toast';
import { IconButton } from '../../ui/Icon';
import { Field, More } from '../../ui/controls';
import type { SectionBody } from '../grouped';

function Path({ k, ph, label }: { k: 'folder' | 'sound'; ph: string; label: string }) {
  const s: Screenshots = C().screenshots;
  return <input type="text" value={s[k] || ''} placeholder={ph} autocomplete="off" aria-label={label}
    onInput={e => { s[k] = e.currentTarget.value; save(); }} />;
}

export function secShots(): SectionBody {
  const s = C().screenshots, folder = info.value.shotFolder;
  return ['Для действия «Скриншот» на кнопках: весь монитор, PNG без потерь, в папку или в буфер обмена.',
    <Field label="Папка" hint={'Пусто — ' + folder}>
      <div class="row">
        <Path k="folder" ph={folder} label="Папка" />
        <button class="btn" onClick={() => invoke('pick_folder').then(p => { if (p) { s.folder = p; save(true); } })}>Выбрать…</button>
        <IconButton icon="folder" title="Открыть папку" onClick={() => invoke('test_actions', { actions: [{ type: 'open', target: s.folder.trim() || folder }], what: 'Папка скриншотов' })} />
      </div>
    </Field>,
    <div>
      <Field label="Имя файла"><input type="text" value={s.name} autocomplete="off" onInput={e => { s.name = e.currentTarget.value; save(); }} /></Field>
      <div style="margin-top:7px"><p class="hint">{shotName(s.name, 1)}</p></div>
    </div>,
    <More title="Что можно вписать в имя" texts={['%Y-%m-%d — дата, %H-%M-%S — время, %N — номер монитора. Два снимка в одну секунду получат « (2)» в конце.']} />,
    <Field label="Звук" hint="WAV или MP3: щелчок в момент снимка.">
      <div class="row">
        <Path k="sound" ph="без звука" label="Звук" />
        <button class="btn" onClick={() => invoke('pick_sound').then(p => { if (p) { s.sound = p; save(true); } })}>Выбрать…</button>
        <IconButton icon="play" title="Послушать" onClick={() => invoke('play_sound', { path: s.sound || '' }).catch(e => toast(String(e)))} />
        <IconButton icon="x" title="Без звука" onClick={() => { s.sound = ''; save(true); }} />
      </div>
    </Field>];
}
