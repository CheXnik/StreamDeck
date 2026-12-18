// ================================================ // ДЕЙСТВИЕ «СВЕТОДИОД»
// Индикатор на ленте: горит поверх подсветки страницы, пока его не погасят. В удержании - пока держат кнопку
import type { ActionOf } from '../../lib/actions';
import { Field, Hint, Seg } from '../../ui/controls';
import { LedLook } from '../LedLook';

export function LedBody({ a, changed, hold }: { a: ActionOf<'led'>; changed: () => void; hold: boolean }) {
  const off = a.mode === 'off';
  return (
    <>
      <Field label="Светодиод"><Seg opts={[[0, 'Все'], [1, '1'], [2, '2'], [3, '3'], [4, '4'], [5, '5']]} value={a.led} onChange={v => { a.led = v; changed(); }} /></Field>
      {hold
        ? <Seg key="hold" opts={[['on', 'Зажечь'], ['off', 'Погасить']]} value={off ? 'off' : 'on'} onChange={v => { a.mode = v; changed(); }} />
        : <Seg key="tap" opts={[['toggle', 'Вкл/выкл', 'нажал — зажёгся, нажал ещё раз — погас'], ['on', 'Зажечь'], ['off', 'Погасить']]} value={a.mode || 'toggle'} onChange={v => { a.mode = v; changed(); }} />}
      {!off && <LedLook o={a} changed={changed} />}
      <Hint>{hold ? (off ? 'Светодиод не горит' : 'Светодиод горит') + ', пока держишь кнопку. Отпустил — на ленте снова то, что было до удержания.'
        : off ? 'Гасит индикатор на этом светодиоде: там снова подсветка страницы.'
        : 'Горит поверх подсветки на всех страницах, пока его не погасят ' + (a.mode === 'on' ? 'действием «Погасить» на другой кнопке' : 'повторным нажатием') +
          ' или действием «Погасить индикаторы». Удалишь или изменишь это действие — индикатор погаснет сам.'}</Hint>
    </>
  );
}
