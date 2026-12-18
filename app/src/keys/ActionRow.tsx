// ================================================ // СТРОКА ДЕЙСТВИЯ
// Значок, название и коротко что делает; щелчок раскрывает настройки, под ними - заменить и удалить словами.
// Действий несколько - слева ручка: потянуть, чтобы переставить
import type { Action } from '../gen/Action';
import { actIcon } from '../lib/actions';
import { imgKey } from '../lib/plugins';
import { save } from '../state/config';
import { describeA, titleA, troubleA, unfilledA } from '../state/catalogs';
import { openAct, pickOpen, swapAt } from '../state/ui';
import { Icon, IconButton } from '../ui/Icon';
import { toast } from '../ui/toast';
import { ActionBody } from './ActionBody';
import { Badge } from './Badge';

export function ActionRow({ list, i, hold, open }: { list: Action[]; i: number; hold: boolean; open: boolean }) {
  const a = list[i]!;
  const changed = () => { save(); };
  const flip = () => { openAct.value = open ? -1 : i; };
  return (
    <div class={'act' + (open ? ' open' : '') + (list.length < 2 ? ' solo' : '')} data-i={i}>
      <div class="ah">
        {list.length > 1 && <span class="grip" title="Потяни, чтобы переставить"><Icon name="grip" /></span>}
        <button type="button" class="at" aria-expanded={open} title={open ? 'Свернуть' : 'Настроить'} onClick={flip}>
          <Badge type={a.type} icon={actIcon(a)} img={a.type === 'plugin' ? imgKey(a.plugin, a.action) : undefined} />
          <span><b>{titleA(a)}</b><small class={troubleA(a) ? 'bad' : unfilledA(a) ? 'warn' : undefined}>{describeA(a)}</small></span>
        </button>
        <IconButton icon="down" title={open ? 'Свернуть' : 'Настроить'} onClick={flip} class="ib chev" />
      </div>
      {/* раскрыто: настройки действия, под ними - заменить и удалить словами */}
      {open && (
        <div class="ab">
          <ActionBody a={a} changed={changed} hold={hold} />
          <div class="afoot">
            <button type="button" class="tbtn" onClick={() => { pickOpen.value = true; swapAt.value = i; }}><Icon name="swap" />Заменить другим</button>
            <button type="button" class="tbtn danger" onClick={() => {
              const gone = list.splice(i, 1)[0]!;
              openAct.value = null;
              save();
              toast('Действие удалено', ['Отменить', () => { list.splice(i, 0, gone); save(); }]);
            }}><Icon name="trash" />Удалить</button>
          </div>
        </div>
      )}
    </div>
  );
}
