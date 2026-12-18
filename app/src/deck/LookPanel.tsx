// ================================================ // ЦВЕТ ПЛАСТИКА
// Цвета модели: корпус - один, кнопки - все одним цветом или каждая своим. Готовые цвета - как у пластика для печати.
// Справа вместо редактора кнопки; щелчок по колпачку на модели выбирает, какую кнопку красить
import { isDark } from '../lib/format';
import { C } from '../state/app';
import { save } from '../state/config';
import { lookAt } from '../state/ui';
import { IconButton } from '../ui/Icon';
import { ColorField, Seg, Toggle } from '../ui/controls';
import { toggleLook } from './Tools';
import './LookPanel.css';

const SPOOLS: [string, string][] = [['Чёрный', '#1c1f24'], ['Графит', '#4b5055'], ['Серый', '#9a9fa3'], ['Белый', '#ecebe6'], ['Бежевый', '#cbb592'], ['Коричневый', '#6a4733'],
  ['Красный', '#c7342c'], ['Оранжевый', '#f0691f'], ['Жёлтый', '#f2c02e'], ['Зелёный', '#2f8f5b'], ['Голубой', '#3aa3c8'], ['Синий', '#2a50b4']];
const PRINTED = '#1c1f24';

export function LookPanel() {
  const L = C().look, at = lookAt.value;
  // -1 - корпус, -2 - все кнопки разом, 0..5 - одна кнопка
  const n = typeof at === 'number' && !L.sameKeys ? at : at === 'case' ? -1 : L.sameKeys ? -2 : 0;
  const cur = n === -1 ? L.case : n === -2 ? L.keys[0]! : L.keys[n]!;
  const put = (v: string) => {
    if (n === -1) L.case = v; else if (n === -2) L.keys = L.keys.map(() => v); else L.keys[n] = v;
    save();
  };
  return (
    <div class="look" role="dialog" aria-label="Цвет пластика">
      <div class="head"><div><h1>Цвет пластика</h1><p class="hint" style="margin-top:4px">Чтобы модель была как твоё устройство</p></div>
        <IconButton icon="x" title="Закрыть" onClick={() => toggleLook(false)} /></div>
      <Seg opts={[['case', 'Корпус'], ['keys', 'Кнопки']]} value={n === -1 ? 'case' : 'keys'} onChange={v => { lookAt.value = v === 'keys' && !L.sameKeys ? 0 : v; }} />
      {n !== -1 && <Toggle label="Все кнопки одним цветом" value={L.sameKeys} onChange={v => { L.sameKeys = v; lookAt.value = v ? 'keys' : 0; save(); }} />}
      {n >= 0 && (
        <div class="pad">
          {L.keys.map((c, i) => <button type="button" class={i === n ? 'on' : ''} style={'--c:' + c + ';--k:' + (isDark(c) ? '#fff' : '#17181a')} title={'Кнопка ' + (i + 1)} onClick={() => { lookAt.value = i; }}>{i + 1}</button>)}
        </div>
      )}
      <div class="spools">
        {SPOOLS.map(([t, c]) => <button type="button" class={c === cur ? 'on' : ''} style={'--c:' + c} title={t} aria-label={t} onClick={() => put(c)} />)}
      </div>
      <ColorField label="Свой цвет" value={cur} onInput={put} presets={[]} />
      <button class="btn" title="Всё чёрное, как напечатано" onClick={() => {
        Object.assign(L, { case: PRINTED, keys: L.keys.map(() => PRINTED), sameKeys: true });
        lookAt.value = 'case';
        save();
      }}>Как напечатано</button>
    </div>
  );
}
