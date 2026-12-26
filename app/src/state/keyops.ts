// ================================================ // КНОПКА ЦЕЛИКОМ И «ПРОВЕРИТЬ»
// Скопировать, вставить, очистить - из меню «⋯» у заголовка, по правой кнопке в списке и с клавиатуры (⌘C, ⌘V)
import { invoke } from '../api/tauri';
import type { Action } from '../gen/Action';
import type { Binding } from '../gen/Binding';
import { emptyBinding, isEmpty, needsDelay, putBinding } from '../lib/actions';
import { clone } from '../lib/format';
import { renewUids } from '../lib/plugins';
import { MOD } from '../lib/platform';
import type { MenuItem } from '../ui/menu';
import { toast } from '../ui/toast';
import { C } from './app';
import { save } from './config';
import { pluginById } from './plugins';
import { copied, key, openAct, pickOpen, sel, trig } from './ui';

export const curKey = (): Binding => C().pages[sel.value]!.keys[key.value - 1]!;
export const canCopy = (): boolean => !!key.value && C().device.menuKey !== key.value && !(isEmpty(curKey()) && !curKey().label);

export function keyCopy(): void {
  if (!canCopy()) return;
  copied.value = clone(curKey());
  toast('Кнопка ' + key.value + ' скопирована: выбери другую и вставь (' + MOD + 'V)');
}

function keyPut(val: Binding, text: string): void {
  const b = curKey(), old = clone(b);
  putBinding(b, clone(val));
  openAct.value = null; pickOpen.value = false; trig.value = '';
  save();
  toast(text, ['Отменить', () => { putBinding(b, old); save(); }]);
}

// у вставленной копии - свои экземпляры действий плагинов (uid)
export const keyPaste = (): void => {
  const c = copied.value;
  if (!c || !key.value || C().device.menuKey === key.value) return;
  const b = clone(c);
  renewUids(b);
  keyPut(b, 'Вставлено в кнопку ' + key.value);
};
export const keyClear = (): void => { if (canCopy()) keyPut(emptyBinding(), 'Кнопка ' + key.value + ' очищена'); };

export const keyMenu = (): MenuItem[] => [
  ['Скопировать кнопку', 'copy', keyCopy, { disabled: !canCopy(), keys: MOD + 'C' }],
  ['Вставить скопированную', 'paste', keyPaste, { disabled: !copied.value, keys: MOD + 'V' }],
  '-',
  ['Очистить кнопку', 'erase', keyClear, { disabled: !canCopy() }],
];

/** Выполнить из окна («Проверить»). Клавиши и текст уйдут в окно, где фокус, поэтому - через 2 с, чтобы успеть
 *  переключиться. hold - удержание: программа «подержит кнопку» полторы секунды (с голосом Claude Code - встроенным
 *  или плагином - шесть) и отпустит */
export function testActions(list: Action[], what: string, hold?: boolean): void {
  let actions = clone(list);
  if (needsDelay(actions, a => !!pluginById(a.plugin)?.actions.find(x => x.id === a.action)?.keyboard)) {
    actions = [{ type: 'delay', ms: 2000 }, ...actions];
    toast('Выполню через 2 секунды — переключись в нужное окно');
  } else if (hold && actions.some(a => (a.type === 'claude' && a.voice !== false)
    || (a.type === 'plugin' && a.settings.voice !== false && !!pluginById(a.plugin)?.actions.find(x => x.id === a.action)?.voice))) {
    toast('Подержу кнопку 6 секунд: когда Claude Code запустится, скажи что-нибудь');
  }
  invoke('test_actions', { actions, what: 'Проверка: ' + what, hold: !!hold });
}
