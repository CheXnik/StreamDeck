// ================================================ // КОГДА СРАБОТАЕТ И ЧТО СДЕЛАТЬ
// График нажатия и четыре события под ним (нажатие, короткое, удержание, отпускание), ниже - действия выбранного
// события по порядку: раскрываются, переставляются, заменяются. У пустого события сразу список «что добавить»
import { useEffect, useRef } from 'preact/hooks';
import type { Binding } from '../gen/Binding';
import { doubleShot, holdMsOf, splitShots, TRIGS, trigHint, type Trig } from '../lib/actions';
import { num } from '../lib/format';
import { C } from '../state/app';
import { save } from '../state/config';
import { openAct, pickOpen, swapAt, trig } from '../state/ui';
import { Hint, Slider } from '../ui/controls';
import { Icon } from '../ui/Icon';
import { moved, useSortable } from '../ui/sortable';
import { ActionRow } from './ActionRow';
import { Picker } from './Picker';
import { Wave } from './Wave';

/** Открытая вкладка события: выбранная или первая, где есть действия */
export const curTrig = (b: Binding): Trig => trig.value || (TRIGS.find(([t]) => b[t].length) || TRIGS[0])[0];

export function TrigEditor({ b }: { b: Binding }) {
  const t = curTrig(b), common = C().device.holdMs, holdMs = holdMsOf(b, common);
  // выбрали вкладку сами - она и остаётся, даже если в ней не останется действий
  useEffect(() => { if (!trig.peek()) trig.value = t; });
  const list = b[t], changed = () => { save(); };
  const opened = openAct.value == null ? (list.length === 1 ? 0 : -1) : openAct.value;
  const acts = useRef<HTMLDivElement>(null);
  useSortable(acts, '.grip', (from, to) => { moved(list, from, to); openAct.value = -1; changed(); });
  return (
    <>
      <div class="f">
        <div class="lab"><span>Когда</span></div>
        <div class="when">
          <Wave t={t} holdMs={holdMs} />
          <div class="wtabs" role="group" aria-label="Когда срабатывает">
            {TRIGS.map(([w, name]) => (
              <button type="button" class={w === t ? 'on' : ''} aria-pressed={w === t} onClick={() => { trig.value = w; openAct.value = null; pickOpen.value = false; }}>
                {name}{b[w].length ? <em title={num(b[w].length, 'действие', 'действия', 'действий')} /> : ''}
              </button>
            ))}
          </div>
        </div>
        <p class="hint">{trigHint(t, holdMs)}</p>
      </div>
      {/* короткое и удержание на одной кнопке: где между ними граница - у каждой кнопки может быть своё */}
      {(t === 'tap' || t === 'hold') && b.hold.length > 0 && <Slider label="Удержание этой кнопки — через" min={common} max={Math.max(1000, common + 500, holdMs)} step={50} value={holdMs}
        fmt={v => v > common ? v + ' мс' : 'как у всех, ' + common + ' мс'} onInput={v => { if (v > common) b.holdMs = v; else delete b.holdMs; changed(); }} />}
      {doubleShot(b) && <div class="f">
        <Hint>Снимок монитора из «Нажатия» сработает и перед удержанием: выйдет два снимка и два щелчка.</Hint>
        <button type="button" class="btn" style="margin-top:8px" onClick={() => { splitShots(b, common); trig.value = 'tap'; openAct.value = null; changed(); }}>Перенести в «Короткое»</button>
      </div>}
      <div class="f">
        <div class="lab"><span>{list.length > 1 ? 'Что сделать, по порядку' : 'Что сделать'}</span>
          {list.length > 0 && !pickOpen.value && <button type="button" class="add" title="Добавить ещё одно действие: выполнится после остальных"
            onClick={() => { pickOpen.value = true; swapAt.value = -1; }}><Icon name="plus" />Добавить</button>}
        </div>
        {list.length > 0 && <div class="acts" ref={acts}>{list.map((_, i) => <ActionRow list={list} i={i} hold={t === 'hold'} open={i === opened} />)}</div>}
        {(!list.length || pickOpen.value) && <div style={list.length ? 'margin-top:10px' : ''}><Picker list={list} changed={changed} /></div>}
      </div>
    </>
  );
}
