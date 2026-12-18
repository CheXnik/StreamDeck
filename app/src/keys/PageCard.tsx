// ================================================ // «КНОПКИ», СЛЕВА: НАСТРОЙКИ СТРАНИЦЫ
// Название, цвет страницы на ленте, своя подсветка ленты (пять светодиодов), переставить, копия, удалить.
// Рисует детей #pageCard
import { PAGE_COLORS } from '../lib/actions';
import { clone } from '../lib/format';
import { NUM_LEDS } from '../lib/platform';
import { C, maxPages } from '../state/app';
import { save } from '../state/config';
import { ledSel, sel } from '../state/ui';
import { ColorField, Field, Toggle } from '../ui/controls';
import { Icon, IconButton } from '../ui/Icon';
import { LedLook } from './LedLook';
import { delPage, dupPage, movePage } from './pageOps';

export function PageCard() {
  const c = C(), s = sel.value, p = c.pages[s]!, n = c.pages.length, max = maxPages(), li = ledSel.value;
  const changed = () => { save(); };
  return (
    <>
      <h2>{'Настройки страницы ' + (s + 1)}</h2>
      <div class="box">
        <Field label="Название">
          <input type="text" value={p.name} placeholder="Без названия" onInput={e => { p.name = e.currentTarget.value; save(); }} />
        </Field>
        <div>
          <ColorField label="Цвет страницы" value={p.color} onInput={v => { p.color = v; save(); }} presets={PAGE_COLORS} />
          <p class="hint" style="margin-top:8px">Этим цветом страница горит на ленте платы, когда её открывают.</p>
        </div>
        <Toggle label="Своя подсветка ленты" hint="Пока страница открыта, пять светодиодов горят так, как задашь ниже" value={!!p.leds}
          onChange={v => {
            p.leds = v ? Array.from({ length: NUM_LEDS }, () => ({ color: p.color, color2: '#000000', pattern: 'solid' as const, ms: 1000 })) : null;
            changed();
          }} />
        {p.leds && (
          <div style="display:flex;flex-direction:column;gap:13px">
            <p class="hint">Выбери светодиод и задай, как он горит:</p>
            <div class="strip" role="group" aria-label="Светодиоды ленты">
              {p.leds.map((l, i) => <button type="button" class={i === li ? 'on' : ''} style={'--c:' + l.color} title={'Светодиод ' + (i + 1)} aria-label={'Светодиод ' + (i + 1)}
                onClick={() => { ledSel.value = i; }} />)}
            </div>
            <LedLook o={p.leds[li]!} changed={changed} />
            <button class="btn" onClick={() => { const leds = p.leds!; p.leds = leds.map(() => clone(leds[li]!)); changed(); }}>Так же на всех пяти</button>
          </div>
        )}
      </div>
      <div class="pfoot">
        <IconButton icon="up" title="Переставить выше" onClick={() => movePage(-1)} disabled={s === 0} />
        <IconButton icon="dn" title="Переставить ниже" onClick={() => movePage(1)} disabled={s === n - 1} />
        <span class="sp" />
        <button type="button" class="tbtn" disabled={n >= max} title="Сделать копию страницы" aria-label="Сделать копию страницы" onClick={dupPage}><Icon name="dup" /><span>Копия</span></button>
        <button type="button" class="tbtn danger" disabled={n <= 1} title={n <= 1 ? 'Единственную страницу удалить нельзя' : 'Удалить страницу'} aria-label="Удалить страницу" onClick={delPage}>
          <Icon name="trash" /><span>Удалить</span>
        </button>
      </div>
    </>
  );
}
