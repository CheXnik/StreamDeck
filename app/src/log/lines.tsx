// ================================================ // СТРОКИ ЖУРНАЛОВ
import type { LogLine } from '../gen/LogLine';
import { fmtTime } from '../lib/format';
import { boardLine, isBad, pressLine } from '../lib/logfmt';
import { NUM_KEYS } from '../lib/platform';
import { C } from '../state/app';
import { selectKey, selectPage, showTab } from '../state/nav';
import { sel } from '../state/ui';
import { Icon } from '../ui/Icon';

/** «Кнопка 2 · Медиа: нажатие → пауза» - номером на колпачке и текстом; щелчок открывает эту кнопку */
export function AppLine({ l }: { l: LogLine }) {
  const m = pressLine(l.text), time = <time>{fmtTime(l.at)}</time>;
  if (!m) return <div class={'ll ' + l.level}>{time}<span class="cap sys"><Icon name={isBad(l) ? 'alert' : 'chip'} /></span><span>{l.text}</span></div>;
  const at = C().pages.findIndex(p => p.name === m.page);
  const body = [time, <span class="cap">{m.key}</span>,
    <span>{m.what.length ? m.what.join(' → ') + ' ' : ''}<i>{(m.what.length ? '— ' : '') + m.when + ', страница «' + m.page + '»'}</i></span>];
  if (at < 0 || m.key > NUM_KEYS) return <div class={'ll ' + l.level}>{body}</div>;
  const open = () => { showTab('keys'); if (at !== sel.peek()) selectPage(at); selectKey(m.key); };
  return <button class={'ll ' + l.level} title="Открыть эту кнопку" onClick={open}>{body}</button>;
}

/** Строка журнала платы: время отдельным столбцом, уровень красит строку */
export function BoardLine({ l }: { l: string }) {
  const b = boardLine(l);
  return <div class={'bl' + b.cls}><time>{b.time}</time><span>{b.text}</span></div>;
}
