// ================================================ // ДЕЙСТВИЕ ПЛАГИНА
// Форма из fields манифеста: текст, число, переключатель, список, папка, файл, цвет, сочетание, светодиод.
// Значения - в settings действия как есть (JSON); не тронутое поле показывает default, и программа берёт его же.
// Список из кода плагина (select { list }) окно просит у программы (plugin_list): та запускает процесс плагина.
// Действие-индикатор (indicator) получает от окна своё поле «Светодиод» - какой светодиод зажигает его код (led).
// Плагина нет, он выключен или действие не для этой системы - вместо формы объяснение и путь на вкладку «Плагины».
// PluginInput - поле формы; его же рисует карточка плагина для общих настроек
import type { ComponentChildren } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { invoke } from '../../api/tauri';
import type { PluginField } from '../../gen/PluginField';
import type { JsonValue } from '../../gen/serde_json/JsonValue';
import { MAC } from '../../lib/platform';
import { fieldValue, missing, type PluginStep } from '../../lib/plugins';
import { troubleA } from '../../state/catalogs';
import { showTab } from '../../state/nav';
import { listKey, lists, loadList, pluginById, selectPlugin } from '../../state/plugins';
import { ColorField, Field, Hint, Select, Seg, Slider, Toggle } from '../../ui/controls';
import { Icon } from '../../ui/Icon';
import { CodeInput } from '../CodeInput';
import { Combo, RecordButton, useRecorder } from '../Recorder';

type Values = PluginStep['settings'];

export function PluginBody({ a, changed }: { a: PluginStep; changed: () => void }) {
  const bad = troubleA(a), p = pluginById(a.plugin);
  if (bad) {
    return (
      <div class="note">
        <span>{bad}. Настройки этого действия сохранены{p ? '' : ': поставь плагин, и оно заработает'}.</span>
        <button class="btn" onClick={() => { if (p) selectPlugin(p.id); showTab('plug'); }}>Открыть «Плагины»</button>
      </div>
    );
  }
  const act = p!.actions.find(x => x.id === a.action)!;
  const set = (k: string, v: JsonValue) => { a.settings[k] = v; changed(); };
  const empty = new Set(missing(act.fields, a.settings).map(f => f.key));
  const list = { plugin: a.plugin, action: a.action, values: a.settings };
  return (
    <>
      {act.description && <Hint>{act.description}</Hint>}
      {act.fields.map(f => <PluginInput key={a.uid + f.key} f={f} value={fieldValue(f, a.settings)} set={v => set(f.key, v)} empty={empty.has(f.key)} list={list} />)}
      {act.indicator && (
        <Field label="Светодиод" hint="Горит, пока плагин говорит «вкл» и кнопку видно: её страница открыта на плате или в окне">
          <Seg opts={[[0, 'Нет'], [1, '1'], [2, '2'], [3, '3'], [4, '4'], [5, '5']]} value={a.led ?? 0} onChange={v => { a.led = v; changed(); }} />
        </Field>
      )}
      {!act.fields.length && !act.indicator && <Hint>Настраивать нечего: действие просто выполняется.</Hint>}
    </>
  );
}

/** Подпись поля: обязательное - с пометкой (незаполненное - цветом: без него действие не выполнится) */
function Label({ f }: { f: PluginField }) {
  return <>{f.label}{f.required && <span class="req">обязательно</span>}</>;
}

/** Откуда спрашивать список (select { list }): плагин, действие (null - общие настройки) и значения формы как сейчас */
export interface ListFrom { plugin: string; action: string | null; values: Values }

export function PluginInput({ f, value, set, empty, list }: { f: PluginField; value: JsonValue | undefined; set: (v: JsonValue) => void; empty: boolean; list?: ListFrom }) {
  const hint = f.hint || undefined;
  const text = value === undefined || value === null ? '' : String(value);
  // как Field (ui/controls), но с пометкой незаполненного
  const wrap = (body: ComponentChildren, under?: ComponentChildren) => (
    <div class={'f' + (empty ? ' miss' : '')}>
      <div class="lab"><span><Label f={f} /></span></div>
      {body}
      {under}
      {hint && <p class="hint">{hint}</p>}
    </div>
  );
  switch (f.type) {
    case 'text':
      return wrap(f.multiline
        ? <textarea rows={3} placeholder={f.placeholder || ''} aria-label={f.label} value={text} onInput={e => set(e.currentTarget.value)} />
        : <CodeInput value={text} placeholder={f.placeholder || ''} label={f.label} onValue={set} />);
    case 'number': {
      const n = typeof value === 'number' ? value : Number(f.default ?? f.min ?? 0);
      if (f.min !== null && f.max !== null) {
        return <Slider label={f.label} min={f.min} max={f.max} step={f.step ?? 1} value={n} fmt={v => v + (f.unit ? ' ' + f.unit : '')} onInput={set} />;
      }
      return wrap(<div class="row"><input type="number" value={typeof value === 'number' ? value : ''} step={f.step ?? 'any'} min={f.min ?? undefined} max={f.max ?? undefined}
        aria-label={f.label} onInput={e => { const v = e.currentTarget.valueAsNumber; if (!Number.isNaN(v)) set(v); }} />{f.unit && <span class="unit">{f.unit}</span>}</div>);
    }
    case 'toggle':
      return <Toggle label={f.label} hint={f.hint || undefined} value={value === true} onChange={set} />;
    case 'select': {
      if (f.list && list) return <ListInput f={f} text={text} set={set} from={list} wrap={wrap} />;
      if (f.custom || !f.options.length) {
        const id = 'opts-' + f.key;
        return wrap(<>
          <input type="text" list={id} value={text} placeholder={f.placeholder || ''} aria-label={f.label} autocomplete="off" onInput={e => set(e.currentTarget.value)} />
          <datalist id={id}>{f.options.map(o => <option value={o.value}>{o.label}</option>)}</datalist>
        </>);
      }
      const opts: [string, string][] = f.options.map(o => [o.value, o.label]);
      if (!f.options.some(o => o.value === text)) opts.unshift([text, text ? text + ' (нет в списке)' : 'Выбери…']);
      return wrap(<Select opts={opts} value={text} onChange={set} aria-label={f.label} />);
    }
    case 'folder':
    case 'file': {
      const pick = () => (f.type === 'folder'
        ? invoke('pick_folder', { title: f.label })
        : invoke('pick_file', { title: f.label, extensions: f.extensions })).then(p => { if (p) set(p); });
      return wrap(
        <div class="row">
          <CodeInput value={text} placeholder={f.placeholder || (MAC ? '~/…' : 'C:\\…')} label={f.label} onValue={set} />
          <button class="btn" onClick={pick}>Выбрать…</button>
        </div>,
      );
    }
    case 'color':
      return <ColorField label={f.label} value={text || '#ffffff'} onInput={set} />;
    case 'hotkey':
      return wrap(<HotkeyInput f={f} value={text} set={set} />);
    case 'led':
      return wrap(<Seg opts={[[0, 'Все'], [1, '1'], [2, '2'], [3, '3'], [4, '4'], [5, '5']]} value={typeof value === 'number' ? value : 0} onChange={set} />);
  }
  // поле, которого это окно не знает (плагин новее): текстом
  return wrap(<CodeInput value={text} placeholder="" label={f.label} onValue={set} />);
}

const OWN = '\u0000own';   // пункт «Своё значение…» в списке

/** Список из кода плагина: выбрать из него; с custom - или вписать своё (ссылку, путь). Пока грузится или не вышло -
 *  поле для своего значения и что случилось */
function ListInput({ f, text, set, from, wrap }: {
  f: PluginField; text: string; set: (v: JsonValue) => void; from: ListFrom; wrap: (body: ComponentChildren, under?: ComponentChildren) => ComponentChildren;
}) {
  // список может зависеть от других полей формы - но не от своего значения
  const values = Object.fromEntries(Object.entries(from.values).filter(([k]) => k !== f.key));
  const k = listKey(from.plugin, f.list!, values), st = lists.value[k];
  const deps = JSON.stringify(values);
  useEffect(() => {
    const t = setTimeout(() => loadList(from.plugin, f.list!, from.action, values), 300);   // пока печатают в другом поле - не дёргать
    return () => clearTimeout(t);
  }, [from.plugin, f.list, deps]);
  const items = st?.items || [];
  const loading = !st || !!st.loading;   // ещё не спрашивали (ждём 300 мс) - тоже «загружается»
  const known = items.some(o => o.value === text);
  const [own, setOwn] = useState(false);
  const showOwn = f.custom && (own || (!!text && !known && !loading) || (!items.length && !loading));
  const reload = <button class="ib" title="Обновить список" aria-label="Обновить список" onClick={() => loadList(from.plugin, f.list!, from.action, values, true)}><Icon name="refresh" /></button>;
  const opts: [string, string][] = items.map(o => [o.value, o.hint ? `${o.label} — ${o.hint}` : o.label]);
  if (!text && !showOwn) opts.unshift(['', loading ? 'Загружаю…' : 'Выбери…']);
  if (text && !known && !f.custom) opts.unshift([text, text + ' (нет в списке)']);
  if (f.custom && items.length) opts.push([OWN, 'Своё значение…']);
  const note = loading ? <p class="hint">Спрашиваю у плагина…</p> : st?.error ? <p class="hint warn">{st.error}</p> : null;
  return wrap(
    <>
      {(items.length > 0 || (loading && !text)) && (
        <div class="row">
          <Select opts={opts} value={showOwn ? OWN : text} aria-label={f.label} onChange={v => { if (v === OWN) setOwn(true); else { setOwn(false); set(v); } }} />
          {reload}
        </div>
      )}
      {(showOwn || (!items.length && !(loading && !text))) && (
        <div class="row">
          <CodeInput value={text} placeholder={f.placeholder || ''} label={f.label} onValue={set} />
          {!items.length && reload}
        </div>
      )}
    </>,
    note,
  );
}

function HotkeyInput({ f, value, set }: { f: PluginField; value: string; set: (v: string) => void }) {
  const inp = useRef<HTMLInputElement>(null);
  const r = useRecorder(set);
  return (
    <>
      <Combo keys={value} shown={r.shown} input={inp} />
      <div class="row">
        <CodeInput value={value} placeholder={MAC ? 'cmd+shift+k' : 'ctrl+shift+k'} label={f.label} onValue={set} inputRef={inp} />
        <RecordButton shown={r.shown} toggle={r.toggle} />
      </div>
    </>
  );
}
