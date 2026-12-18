// ================================================ // КНОПКА НЕ ВЫБРАНА: ВСЕ ШЕСТЬ СПИСКОМ
// Номер колпачком, подпись или что делает, значок. Правая кнопка - меню кнопки (скопировать, вставить, очистить)
import { trigUsed } from '../lib/actions';
import { keyInfo } from '../deck/keyInfo';
import { C } from '../state/app';
import { summaryB } from '../state/catalogs';
import { keyMenu } from '../state/keyops';
import { pickKey } from '../state/nav';
import { sel } from '../state/ui';
import { Icon } from '../ui/Icon';
import { popMenu } from '../ui/menu';

export function KeyList() {
  const p = C().pages[sel.value]!;
  return (
    <div class="scroll">
      <div class="head"><div><h1>{p.name || 'Без названия'}</h1><p class="hint" style="margin-top:5px">Выбери кнопку на модели или здесь. Можно просто нажать её на самой плате.</p></div></div>
      <div class="klist">
        {p.keys.map((b, i) => {
          const s = keyInfo(b, i + 1), sum = summaryB(b);
          return (
            <button class={s.empty ? 'empty' : ''} onClick={() => pickKey(s.n)}
              onContextMenu={e => { e.preventDefault(); if (s.menu) return; pickKey(s.n); popMenu({ x: e.clientX, y: e.clientY }, keyMenu()); }}>
              <span>{s.n}</span>
              <span><b>{s.menu ? 'Меню' : b.label || sum || 'Пусто'}</b><small>{s.menu ? 'листает страницы' : s.empty ? 'назначь действие' : b.label ? sum || 'без действий' : trigUsed(b)}</small></span>
              {s.img ? <img class="appimg" src={s.img.src} alt="" /> : s.iconName ? <Icon name={s.iconName} /> : <Icon name="plus" />}
            </button>
          );
        })}
      </div>
    </div>
  );
}
