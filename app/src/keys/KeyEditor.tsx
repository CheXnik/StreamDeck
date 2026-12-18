// ================================================ // РЕДАКТОР КНОПКИ
// Заголовок с меню «⋯» (скопировать, вставить, очистить) и раскладка кнопок; подпись, когда и что сделать.
// Внизу - «Проверить» (действия открытого события сейчас) и «Сделать кнопкой меню»
import { isEmpty, trigName } from '../lib/actions';
import { C } from '../state/app';
import { save } from '../state/config';
import { summaryB } from '../state/catalogs';
import { keyMenu, testActions } from '../state/keyops';
import { pickKey, setMenuKey } from '../state/nav';
import { key, sel } from '../state/ui';
import { Field } from '../ui/controls';
import { Icon } from '../ui/Icon';
import { popMenu } from '../ui/menu';
import { Pad } from '../ui/Pad';
import { curTrig, TrigEditor } from './TrigEditor';

export function KeyEditor() {
  const c = C(), k = key.value, p = c.pages[sel.value]!, b = p.keys[k - 1]!, menu = c.device.menuKey === k;
  const t = curTrig(b);
  return (
    <>
      <div class="scroll" key={k}>
        <div class="ehead">
          <div>
            <div class="ttl"><h1>{'Кнопка ' + k}</h1>
              {!menu && <button type="button" class="pull" aria-haspopup="menu" title="Скопировать, вставить или очистить кнопку" aria-label="Что сделать с кнопкой"
                onClick={e => popMenu(e.currentTarget, keyMenu())}><Icon name="more" /><Icon name="down" /></button>}
            </div>
            <p class="hint">{/^страница/i.test(p.name) ? p.name : 'Страница «' + (p.name || 'без названия') + '»'}</p>
          </div>
          <Pad on={k} pick={pickKey} face />
        </div>
        <div class="ebody">
          {menu ? (
            <div class="note"><h2>Это кнопка меню</h2>
              {'Она листает страницы прямо на плате: нажать — следующая, удержать — первая. Так на всех страницах.' + (isEmpty(b) ? '' : ' Действия, назначенные ей раньше, сохранены, но не работают.')}
              <button class="btn" onClick={() => setMenuKey(0)}>Сделать обычной кнопкой</button></div>
          ) : (
            <>
              <Field label="Подпись">
                <input type="text" class="name" value={b.label} placeholder={summaryB(b) || 'Например, «Копировать»'} maxLength={40} onInput={e => { b.label = e.currentTarget.value; save(); }} />
              </Field>
              <TrigEditor b={b} />
            </>
          )}
        </div>
      </div>
      {menu ? '' : (
        <div class="foot">
          <button class="btn" disabled={!b[t].length} title="Выполнить действия этой вкладки сейчас" onClick={() => testActions(b[t], trigName(t).toLowerCase(), t === 'hold')}><Icon name="play" />Проверить</button>
          {/* обратно в кнопку меню - здесь же, а не только на вкладке «Настройки»: кнопка меню одна на все страницы */}
          <button class="btn ghost" onClick={() => setMenuKey(k)}
            title={'Будет листать страницы прямо на плате (удержание — на первую) на всех страницах. ' + (c.device.menuKey ? 'Сейчас это делает кнопка ' + c.device.menuKey : 'Её действия перестанут работать')}>
            <Icon name="page" />Сделать кнопкой меню</button>
        </div>
      )}
    </>
  );
}
