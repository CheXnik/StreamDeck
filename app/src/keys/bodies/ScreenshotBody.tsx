// ================================================ // ДЕЙСТВИЕ «СКРИНШОТ»
// Весь монитор (выбранный или тот, где курсор) или область, выделенная мышью, с пометками (пока только Windows: snip.rs).
// PNG без потерь. Папка, имя файла и звук - общие («Настройки» → «Скриншоты»)
import type { ActionOf } from '../../lib/actions';
import { SHOT_TO } from '../../lib/actions';
import { MAC } from '../../lib/platform';
import { monitors, monitorsErr } from '../../state/catalogs';
import { openSection } from '../../state/nav';
import { Field, Hint, Seg, Select } from '../../ui/controls';
import { Icon } from '../../ui/Icon';

export function ScreenshotBody({ a, changed }: { a: ActionOf<'screenshot'>; changed: () => void }) {
  const list = monitors(), err = monitorsErr.value;
  const opts: [string, string][] = [['', 'Тот, где курсор'], ...list.map((m): [string, string] => [m.id,
    m.n + '. ' + (m.name || 'Монитор') + ', ' + m.width + '×' + m.height + (m.primary ? ', основной' : '') + (m.hdr ? ', HDR' : '')])];
  if (a.monitor && !list.some(m => m.id === a.monitor)) opts.push([a.monitor, 'Монитор не подключён']);
  const area = !!a.area && !MAC;
  return (
    <>
      {!MAC && <Field label="Что снять"><Seg opts={[['all', 'Весь монитор'], ['area', 'Область', 'выделить мышью и нарисовать пометки']]} value={area ? 'area' : 'all'}
        onChange={v => { if (v === 'area') a.area = true; else delete a.area; changed(); }} /></Field>}
      {!area && <Field label="Монитор"><Select opts={opts} value={a.monitor || ''} onChange={v => { a.monitor = v; changed(); }} /></Field>}
      <Field label="Куда"><Seg opts={SHOT_TO} value={a.to || 'file'} onChange={v => { a.to = v; changed(); }} /></Field>
      {err && !area && <Hint>{'Мониторы не получить: ' + err}</Hint>}
      <Hint>{area
        ? 'Экран замрёт: выдели область мышью и, если нужно, нарисуй поверх — перо, маркер, стрелка, рамка, текст, мозаика. Enter — готово, Esc — закрыть.'
          + (a.to === 'clipboard' || a.to === 'both' ? ' В буфер картинка попадает сразу, как только отпустил мышь.' : '')
        : 'Весь монитор, PNG без потерь. Мониторы пронумерованы слева направо.'}</Hint>
      <button class="btn" onClick={() => openSection('shots')}><Icon name="folder" />Папка, имя файла и звук</button>
    </>
  );
}
