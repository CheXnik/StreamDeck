// ================================================ // ЧТО ДОБАВИТЬ (ИЛИ НА ЧТО ЗАМЕНИТЬ)
// Действия - по группам, с цветной плиткой и пояснением, что действие делает. После встроенных - группа на каждый
// включённый плагин: его действия для этой системы, со значками плагина
import type { Action } from '../gen/Action';
import { ACT_GROUPS, ACT_INFO, ACTIONS, actName, newAction, type ActionType } from '../lib/actions';
import { imgKey, newPluginAction } from '../lib/plugins';
import { showTab } from '../state/nav';
import { pluginOn, plugins } from '../state/plugins';
import { openAct, pickOpen, swapAt } from '../state/ui';
import { Badge } from './Badge';

export function Picker({ list, changed }: { list: Action[]; changed: () => void }) {
  const at = swapAt.value, swap = at >= 0 && at < list.length && pickOpen.value;
  const put = (a: Action) => {
    if (swap) { list[at] = a; openAct.value = at; } else { list.push(a); openAct.value = list.length - 1; }
    pickOpen.value = false;
    changed();
  };
  const have = new Set(ACTIONS.map(a => a[0]));
  const usable = plugins.value.filter(p => !p.problem && pluginOn(p.id) && p.actions.some(a => a.here));
  return (
    <div class="pkbox">
      <div class="pkhead"><h3>{swap ? 'Заменить на' : list.length ? 'Что добавить' : 'Выбери, что сделает кнопка'}</h3>
        {list.length ? <button type="button" class="tbtn" onClick={() => { pickOpen.value = false; }}>Отмена</button> : ''}</div>
      {ACT_GROUPS.map(([group, types]) => [<h4>{group}</h4>, types.filter(t => have.has(t)).map(t => (
        <button type="button" class="pk" onClick={() => put(newAction(t as ActionType))}><Badge type={t} /><span><b>{actName(t)}</b><small>{(ACT_INFO[t] || [])[2] || ''}</small></span></button>
      ))])}
      {usable.map(p => [<h4 data-plugin={p.id}>{p.name}</h4>, p.actions.filter(a => a.here).map(a => (
        <button type="button" class="pk" onClick={() => put(newPluginAction(p.id, a.id))}>
          <Badge type="plugin" icon="puzzle" img={imgKey(p.id, a.id)} /><span><b>{a.name}</b><small>{a.description || p.description || ''}</small></span>
        </button>
      ))])}
      <button type="button" class="pkmore" onClick={() => { pickOpen.value = false; showTab('plug'); }}>
        {plugins.value.length ? 'Все плагины' : 'Больше действий — в плагинах'}
      </button>
    </div>
  );
}
