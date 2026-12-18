// ================================================ // ДЕЙСТВИЕ ПЛАГИНА
// Форма из fields манифеста: текст, число, переключатель, список, папка, файл, цвет, сочетание, светодиод.
// Значения - в settings действия как есть (JSON); не тронутое поле показывает default, и программа берёт его же.
// Список из кода плагина (select { list }) окно просит у программы (plugin_list): та запускает процесс плагина.
// С API 2 (0.17.0) пункты бывают с группами и значками - длинный список выбирается с поиском (ListPicker, как список
// команд Raycast до 0.17.0), - и со своими полями: они под списком, пока выбран пункт (аргументы команды Raycast).
// Действие-индикатор (indicator) получает от окна своё поле «Светодиод» - какой светодиод зажигает его код (led).
// Плагина нет, он выключен или действие не для этой системы - вместо формы объяснение и путь на вкладку «Плагины».
// PluginInput - поле формы; его же рисует карточка плагина для общих настроек
import type { ComponentChildren } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { invoke } from '../../api/tauri';
import type { PluginField } from '../../gen/PluginField';
import type { PluginOption } from '../../gen/PluginOption';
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
  const list: ListFrom = {
    plugin: a.plugin, action: a.action, values: a.settings, deps: act.fields.map(f => f.key),
    setKey: (k, v) => { if (v === undefined) delete a.settings[k]; else a.settings[k] = v; changed(); },
  };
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

/** Откуда спрашивать список (select { list }): плагин, действие (null - общие настройки) и значения формы как сейчас.
 *  deps - поля формы из манифеста: список может зависеть от них (не от полей пунктов - иначе он грузился бы заново
 *  на каждую букву аргумента). setKey - записать поле пункта списка (API 2); undefined - убрать */
export interface ListFrom { plugin: string; action: string | null; values: Values; deps: string[]; setKey?: (k: string, v: JsonValue | undefined) => void }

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
/** Больше пунктов - выбор с поиском, а не выпадающий список */
const LONG = 12;

/** Список из кода плагина: выбрать из него; с custom - или вписать своё (ссылку, путь). Пока грузится или не вышло -
 *  поле для своего значения и что случилось. Под списком - поля выбранного пункта (API 2) */
function ListInput({ f, text, set, from, wrap }: {
  f: PluginField; text: string; set: (v: JsonValue) => void; from: ListFrom; wrap: (body: ComponentChildren, under?: ComponentChildren) => ComponentChildren;
}) {
  // список может зависеть от других полей формы из манифеста - но не от своего значения и не от полей пунктов
  const values = Object.fromEntries(Object.entries(from.values).filter(([k]) => k !== f.key && from.deps.includes(k)));
  const k = listKey(from.plugin, f.list!, values), st = lists.value[k];
  const deps = JSON.stringify(values);
  useEffect(() => {
    const t = setTimeout(() => loadList(from.plugin, f.list!, from.action, values), 300);   // пока печатают в другом поле - не дёргать
    return () => clearTimeout(t);
  }, [from.plugin, f.list, deps]);
  const items = st?.items || [];
  const loading = !st || !!st.loading;   // ещё не спрашивали (ждём 300 мс) - тоже «загружается»
  const cur = items.find(o => o.value === text);
  const [own, setOwn] = useState(false);
  const [open, setOpen] = useState(!text);   // пустое действие - список открыт сам
  const showOwn = f.custom && (own || (!!text && !cur && !loading) || (!items.length && !loading));
  const again = () => loadList(from.plugin, f.list!, from.action, values, true);
  const reload = <button class="ib" title="Обновить список" aria-label="Обновить список" onClick={again}><Icon name="refresh" /></button>;
  // выбрали другой пункт: поля прошлого, которых нет у нового, - убрать (их значения новому ни к чему)
  const pick = (v: string) => {
    const next = items.find(o => o.value === v);
    set(v);
    for (const x of cur?.fields || []) if (!next?.fields.some(y => y.key === x.key)) from.setKey?.(x.key, undefined);
    setOwn(false);
    setOpen(false);
  };
  const note = loading ? <p class="hint">Спрашиваю у плагина…</p> : st?.error ? <p class="hint warn">{st.error}</p> : null;
  const rich = items.length > LONG || items.some(o => o.group);
  let chooser: ComponentChildren = null;
  if (rich) {
    chooser = (
      <>
        <button type="button" class={'lpcur' + (open ? ' on' : '')} aria-expanded={open} onClick={() => setOpen(!open)}>
          <span class="lpi">{cur?.icon ? <img src={cur.icon} alt="" /> : <Icon name="puzzle" />}</span>
          <span><b>{cur ? cur.label : showOwn && text ? text : 'Выбрать…'}</b>
            <small>{cur ? [cur.group, cur.hint].filter(Boolean).join(' · ') : showOwn && text ? 'своё значение' : 'из списка' + (f.custom ? ' или своё значение' : '')}</small></span>
          <Icon name="down" />
        </button>
        {open && <ListPicker items={items} value={text} pick={pick} reload={again} close={() => setOpen(false)}
          own={f.custom ? () => { setOwn(true); setOpen(false); } : undefined} />}
      </>
    );
  } else if (items.length > 0 || (loading && !text)) {
    const opts: [string, string][] = items.map(o => [o.value, o.hint ? `${o.label} — ${o.hint}` : o.label]);
    if (!text && !showOwn) opts.unshift(['', loading ? 'Загружаю…' : 'Выбери…']);
    if (text && !cur && !f.custom) opts.unshift([text, text + ' (нет в списке)']);
    if (f.custom && items.length) opts.push([OWN, 'Своё значение…']);
    chooser = (
      <div class="row">
        <Select opts={opts} value={showOwn ? OWN : text} aria-label={f.label} onChange={v => { if (v === OWN) setOwn(true); else pick(v); }} />
        {reload}
      </div>
    );
  }
  return (
    <>
      {wrap(
        <>
          {chooser}
          {(showOwn || (!items.length && !(loading && !text))) && (
            <div class="row">
              <CodeInput value={text} placeholder={f.placeholder || ''} label={f.label} onValue={set} />
              {!items.length && reload}
            </div>
          )}
        </>,
        note,
      )}
      {cur?.fields.map(x => (
        <PluginInput key={from.plugin + x.key} f={x} value={fieldValue(x, from.values)} set={v => from.setKey?.(x.key, v)}
          empty={x.required && blankValue(fieldValue(x, from.values))} />
      ))}
    </>
  );
}

const blankValue = (v: JsonValue | undefined): boolean => v === undefined || v === null || (typeof v === 'string' && !v.trim());

/** Выбор из длинного списка: поиск (по названию, группе, подсказке, словам пункта), группы с липким заголовком и значком
 *  первого пункта. Открыли - курсор в поиск, выбранный пункт - посередине. Esc - закрыть, Enter - первый найденный */
function ListPicker({ items, value, pick, reload, close, own }: {
  items: PluginOption[]; value: string; pick: (v: string) => void; reload: () => void; close: () => void; own?: () => void;
}) {
  const [query, setQuery] = useState('');
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const found = (o: PluginOption) => { const t = [o.label, o.group, o.hint, o.keywords, o.value].join(' ').toLowerCase(); return words.every(w => t.includes(w)); };
  const q = useRef<HTMLInputElement>(null), list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    q.current?.focus();
    const on = list.current?.querySelector<HTMLElement>('button.on');
    if (on && list.current) list.current.scrollTop = on.offsetTop - list.current.clientHeight / 2;
  }, []);
  // группы по порядку: заголовок (если у пунктов есть группа), потом её пункты
  const rows: ComponentChildren[] = [];
  let group: string | null = null, shown = 0, groupShown = false, head: { g: string; icon?: string | null; i: number } | null = null;
  const heads: { g: string; icon?: string | null; i: number; shown: boolean }[] = [];
  for (const o of items) {
    const g = o.group || '';
    if (group === null || group !== g) {
      if (head) heads.push({ ...head, shown: groupShown });
      group = g; groupShown = false;
      head = g ? { g, icon: o.icon, i: rows.length } : null;
      if (g) rows.push(null);                             // место под заголовок
    }
    const ok = found(o);
    if (ok) { shown++; groupShown = true; }
    rows.push(<button type="button" class={(o.value === value ? 'on' : '') + (g ? '' : ' flat')} title={o.value} hidden={!ok} onClick={() => pick(o.value)}>
      <b>{o.label}</b>{o.hint && <small>{o.hint}</small>}</button>);
  }
  if (head) heads.push({ ...head, shown: groupShown });
  for (const h of heads) rows[h.i] = <h4 hidden={!h.shown}>{h.icon ? <img src={h.icon} alt="" /> : <Icon name="puzzle" />}{h.g}</h4>;
  return (
    <div class="lpick">
      <div class="row">
        <input type="search" value={query} placeholder="Найти…" autocomplete="off" aria-label="Найти в списке" ref={q}
          onInput={e => setQuery(e.currentTarget.value)}
          onKeyDown={e => {
            if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close(); }
            else if (e.key === 'Enter') { const first = items.find(found); if (first) pick(first.value); }
          }} />
        <button class="ib" title="Обновить список" aria-label="Обновить список" onClick={reload}><Icon name="refresh" /></button>
      </div>
      <div class="lplist" ref={list}>
        {rows}
        {own && <button type="button" class="lpown" onClick={own}><b>Своё значение…</b></button>}
      </div>
      <p class="hint" hidden={shown > 0}>Ничего не нашлось.{own ? ' Можно вписать своё значение — внизу списка.' : ''}</p>
    </div>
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
