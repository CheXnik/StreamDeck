// ================================================ // ЭЛЕМЕНТЫ ФОРМЫ
// Общие для всех панелей: поле с подписью, ползунок, переключатель, сегменты, цвет, список, «Что ещё знать», плитки.
// Разметка и классы - как их ждёт CSS (controls.css); их же сверяет сценарий снимков окна
import type { ComponentChildren } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import { LED_COLORS } from '../lib/actions';
import { Icon } from './Icon';
import './controls.css';

/** Подпись сверху, под полем - подсказка */
export function Field({ label, hint, children }: { label?: ComponentChildren; hint?: ComponentChildren; children?: ComponentChildren }) {
  return (
    <div class="f">
      {label && <div class="lab"><span>{label}</span></div>}
      {children}
      {hint && <p class="hint">{hint}</p>}
    </div>
  );
}

export const Hint = ({ children, style }: { children?: ComponentChildren; style?: string }) => <p class="hint" style={style}>{children}</p>;

/** Значение - своё, пока двигают; пришло другое снаружи (⌘Z) - берём его */
function useLocal<T>(value: T): [T, (v: T) => void] {
  const [cur, set] = useState(value);
  useEffect(() => { set(value); }, [value]);
  return [cur, set];
}

interface SliderProps { label: string; min: number; max: number; step?: number; value: number; fmt?: (v: number) => ComponentChildren; onInput: (v: number) => void; color?: string; disabled?: boolean }

export function Slider({ label, min, max, step = 1, value, fmt = v => v, onInput, color, disabled }: SliderProps) {
  const [v, setV] = useLocal(value);
  const style: Record<string, string> = {};
  if (color) style['--tc'] = color;
  style['--p'] = ((v - min) / (max - min) * 100) + '%';
  return (
    <label class="f">
      <div class="lab"><span>{label}</span><span class="val">{fmt(v)}</span></div>
      <input type="range" min={min} max={max} step={step} value={v} aria-label={label} style={style} disabled={disabled}
        onInput={e => { const n = +e.currentTarget.value; setV(n); onInput(n); }} />
    </label>
  );
}

export function Toggle({ label, hint, value, onChange, id }: { label?: string; hint?: string; value: boolean; onChange: (v: boolean) => void; id?: string }) {
  return (
    <label class="sw">
      {label && <span>{label}{hint && <small>{hint}</small>}</span>}
      <input type="checkbox" checked={!!value} id={id} onChange={e => onChange(e.currentTarget.checked)} />
      <i />
    </label>
  );
}

/** Сегменты: [значение, надпись, подсказка] */
export function Seg<T extends string | number>({ opts, value, onChange }: { opts: [T, string, string?][]; value: T; onChange: (v: T) => void }) {
  const [cur, setCur] = useLocal(value);
  return (
    <div class="seg">
      {opts.map(([v, t, title]) => (
        <button type="button" class={v === cur ? 'on' : ''} title={title} aria-pressed={v === cur} onClick={() => { setCur(v); onChange(v); }}>{t}</button>
      ))}
    </div>
  );
}

/** Цвет: образец (своё окно выбора), код и готовые цвета */
export function ColorField({ label, value, onInput, presets = LED_COLORS }: { label: string; value: string; onInput: (v: string) => void; presets?: string[] }) {
  const [c, setC] = useLocal(value || '#000000');
  const put = (v: string) => { setC(v); onInput(v); };
  return (
    <div class="clr">
      <input type="color" value={c} aria-label={label} onInput={e => put(e.currentTarget.value)} />
      <div class="t">{label}<small>{c.toUpperCase()}</small></div>
      {presets.length ? (
        <div class="dots">
          {presets.map(p => <button type="button" style={'--c:' + p} data-c={p} title={p.toUpperCase()} aria-label={'Цвет ' + p} class={p === c ? 'on' : undefined} onClick={() => put(p)} />)}
        </div>
      ) : null}
    </div>
  );
}

/** Выпадающий список: [значение, надпись]. Выбран тот, чьё значение совпало; ни один - первый, как у браузера */
export function Select({ opts, value, onChange, ...props }: { opts: [string | number, string][]; value: string | number; onChange: (v: string) => void; id?: string; 'aria-label'?: string }) {
  return (
    <select {...props} onChange={e => onChange(e.currentTarget.value)}>
      {opts.map(([v, t]) => <option value={String(v)} selected={String(v) === String(value)}>{t}</option>)}
    </select>
  );
}

/** «Что ещё знать»: свёрнутые подсказки; пустые строки пропускаются */
export function More({ title, texts }: { title: string; texts: (string | false | null | undefined)[] }) {
  return (
    <details class="more">
      <summary><Icon name="right" />{title}</summary>
      {texts.map(t => t && <p class="hint">{t}</p>)}
    </details>
  );
}

/** Плитки: [значение, надпись, картинка - значок или яркость пяти светодиодов] */
export function Tiles<T extends string>({ list, value, onChange, cls }: { list: [T, string, (number[] | string)?][]; value: T; onChange: (v: T) => void; cls?: string }) {
  return (
    <div class={'tiles ' + (cls || '')}>
      {list.map(([v, t, art]) => (
        <button type="button" class={v === value ? 'on' : ''} aria-pressed={v === value} onClick={() => onChange(v)}>
          {Array.isArray(art) ? <span class="leds5">{art.map(o => <i style={'opacity:' + o} />)}</span> : <Icon name={art || v} />}
          {t}
        </button>
      ))}
    </div>
  );
}
