// ================================================ // ЧТО ДОБАВИТЬ (ИЛИ НА ЧТО ЗАМЕНИТЬ)
// Действия - по группам, с цветной плиткой и пояснением, что действие делает
import type { Action } from '../gen/Action';
import { ACT_GROUPS, ACT_INFO, ACTIONS, actName, newAction, type ActionType } from '../lib/actions';
import { openAct, pickOpen, swapAt } from '../state/ui';
import { Badge } from './Badge';

export function Picker({ list, changed }: { list: Action[]; changed: () => void }) {
  const at = swapAt.value, swap = at >= 0 && at < list.length && pickOpen.value;
  const pick = (t: ActionType) => {
    if (swap) { list[at] = newAction(t); openAct.value = at; } else { list.push(newAction(t)); openAct.value = list.length - 1; }
    pickOpen.value = false;
    changed();
  };
  const have = new Set(ACTIONS.map(a => a[0]));
  return (
    <div class="pkbox">
      <div class="pkhead"><h3>{swap ? 'Заменить на' : list.length ? 'Что добавить' : 'Выбери, что сделает кнопка'}</h3>
        {list.length ? <button type="button" class="tbtn" onClick={() => { pickOpen.value = false; }}>Отмена</button> : ''}</div>
      {ACT_GROUPS.map(([group, types]) => [<h4>{group}</h4>, types.filter(t => have.has(t)).map(t => (
        <button type="button" class="pk" onClick={() => pick(t)}><Badge type={t} /><span><b>{actName(t)}</b><small>{(ACT_INFO[t] || [])[2] || ''}</small></span></button>
      ))])}
    </div>
  );
}
