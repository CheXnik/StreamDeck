// ================================================ // ЖУРНАЛ
// Журналов два. Программы - события окна: что нажали, что выполнилось. Платы - что записала она сама: кнопки, связь,
// Bluetooth, перезагрузки и их причины (хранится в плате, переживает её перезагрузку, программа отдаёт текстом).
// Поиск и фильтр - только для глаз; «Сохранить» пишет весь журнал. Рисует содержимое section#log (секцию рисует App)
import { signal } from '@preact/signals';
import type { ComponentChildren } from 'preact';
import { useState } from 'preact/hooks';
import { invoke } from '../api/tauri';
import type { LogLine } from '../gen/LogLine';
import { fmtTime, num } from '../lib/format';
import { isBad, isPress, logText } from '../lib/logfmt';
import { store } from '../lib/platform';
import { info, programLog, status } from '../state/app';
import { boardLog, readBoard } from '../state/boardlog';
import { logFilter, logFind, logTab, type LogTab } from '../state/ui';
import { Icon, IconButton } from '../ui/Icon';
import { toast } from '../ui/toast';
import { AppLine, BoardLine } from './lines';

/** Куда сохранили последний раз */
const saved = signal<Record<LogTab, string>>({ app: '', board: '' });
const saving = signal(false);

const appFits = (l: LogLine): boolean => {
  const f = logFilter.value, q = logFind.value;
  return (f === 'all' || (f === 'keys' ? isPress(l) : isBad(l))) && (!q || l.text.toLowerCase().includes(q));
};
const boardFits = (l: string): boolean => !logFind.value || l.toLowerCase().includes(logFind.value);
/** Что сейчас в списке - по порядку, старое сверху: так его удобно читать в файле и в письме */
const shownLog = (): (LogLine | string)[] => logTab.value === 'board' ? boardLog.value.lines.filter(boardFits) : programLog.value.filter(appFits);

async function copyText(t: string): Promise<void> {
  try { await navigator.clipboard.writeText(t); } catch {          // буфер закрыт (старый WebView) - через выделение
    const el = document.createElement('textarea');
    el.value = t;
    el.style.cssText = 'position:fixed;opacity:0';
    document.body.append(el);
    el.select();
    const ok = document.execCommand('copy');
    el.remove();
    if (!ok) throw new Error('буфер обмена недоступен');
  }
}

function copyLog(): void {
  const list = shownLog(), all = (logTab.value === 'board' ? boardLog.value.lines : programLog.value).length;
  copyText(logText(list))
    .then(() => toast('Скопировано: ' + num(list.length, 'строка', 'строки', 'строк') + (list.length < all ? ' из ' + all + ', только те, что в списке' : '')))
    .catch(e => toast('Не скопировано: ' + ((e as Error).message || e)));
}

/** Сохраняется весь журнал, без поиска и фильтра. Журнал платы программа забирает заново - в файле будет самый свежий */
function saveLog(): void {
  const t = logTab.value;
  saving.value = true;
  (t === 'board' ? invoke('save_board_log') : invoke('save_program_log', { text: logText(programLog.value) }))
    .then(p => { saved.value = { ...saved.value, [t]: p }; toast(t === 'board' ? 'Журнал платы сохранён' : 'Журнал программы сохранён'); })
    .catch(e => toast('Журнал не сохранён: ' + e))
    .finally(() => { saving.value = false; });
}

const openPath = (target: string, what: string) => invoke('test_actions', { actions: [{ type: 'open', target }], what });

function clearLog(): void {
  const old = programLog.value;
  programLog.value = [];
  toast('Журнал в окне очищен', ['Отменить', () => { programLog.value = old.concat(programLog.value); }]);
}

/** Справа от вкладок: папка журналов, очистить, скопировать, сохранить */
function LogTools() {
  const board = logTab.value === 'board', n = shownLog().length, dir = info.value.logDir, B = boardLog.value, LOG = programLog.value;
  return (
    <div id="logTools">
      {dir && <IconButton icon="folder" title="Папка журналов: технический журнал streamdeck.log и всё, что сохранено" onClick={() => openPath(dir, 'Папка журналов')} />}
      {!board && <IconButton icon="trash" title="Очистить журнал в окне" onClick={clearLog} disabled={!LOG.length} />}
      <button class="btn" disabled={!n} title="Скопировать строки, которые сейчас в списке" onClick={copyLog}><Icon name="copy" />Скопировать</button>
      <button class="btn" disabled={saving.value || (board ? !status.value.connected || B.busy : !LOG.length)} title="Сохранить весь журнал в файл, в папку журналов" onClick={saveLog}>
        <Icon name="save" />{saving.value ? 'Сохраняю…' : 'Сохранить'}
      </button>
    </div>
  );
}

/** Под поиском: когда забрали журнал платы и куда сохранили */
function LogNote() {
  const board = logTab.value === 'board', B = boardLog.value, path = saved.value[logTab.value];
  return (
    <div id="logNote">
      {board && (B.busy || B.at) ? <p class="hint">{B.busy ? 'Забираю журнал с платы…'
        : B.err ? (B.lines.length ? 'Обновить не вышло: ' + B.err + '. Здесь журнал, который забрали в ' + fmtTime(B.at) + '.' : '')
        : 'Забрали в ' + fmtTime(B.at) + ', ' + num(B.lines.length, 'запись', 'записи', 'записей') + '. Плата помнит их после перезагрузки, но не после отключения питания.'}</p> : null}
      {path && (
        <div class="row">
          <p class="hint" style="overflow-wrap:anywhere" title={path}>{'Сохранён: ' + path.split(/[\\/]/).pop()}</p>
          <button class="btn" onClick={() => openPath(path, logTab.value === 'board' ? 'Журнал платы' : 'Журнал программы')}>Открыть</button>
        </div>
      )}
    </div>
  );
}

const FILTERS: ['all' | 'keys' | 'bad', string][] = [['all', 'Всё'], ['keys', 'Нажатия'], ['bad', 'Ошибки']];

/** Фильтр журнала программы; у «Ошибок» - сколько их */
function Filter() {
  const cur = logFilter.value, bad = programLog.value.filter(isBad).length;
  return (
    <div class="seg">
      {FILTERS.map(([v, t]) => (
        <button type="button" class={v === cur ? 'on' : ''} aria-pressed={v === cur} id={v === 'bad' ? 'badCount' : undefined} onClick={() => { logFilter.value = v; }}>
          {v === 'bad' ? (bad ? 'Ошибки ' + bad : 'Ошибки') : t}
        </button>
      ))}
    </div>
  );
}

/** Поиск: в поле - как напечатали, искать - строчными без пробелов по краям */
function Find({ board }: { board: boolean }) {
  const [raw, setRaw] = useState(logFind.value);
  return (
    <input type="search" value={raw} placeholder={board ? 'Найти в журнале платы' : 'Найти в журнале программы'} aria-label="Найти в журнале"
      onInput={e => { setRaw(e.currentTarget.value); logFind.value = e.currentTarget.value.trim().toLowerCase(); }} />
  );
}

/** Список, новое сверху; пусто - почему */
function LogList() {
  const board = logTab.value === 'board', list = shownLog().reverse(), B = boardLog.value, S = status.value, LOG = programLog.value;
  const none = (...t: ComponentChildren[]) => <div class="none">{t}</div>;
  let body;
  if (list.length) body = list.map(l => typeof l === 'string' ? <BoardLine l={l} /> : <AppLine l={l} />);
  else if (!board) body = none(!LOG.length ? 'Журнал пуст. Нажми любую кнопку на плате.'
    : logFind.value ? 'Ничего не нашлось. Попробуй другое слово.' : logFilter.value === 'bad' ? 'Ошибок нет.' : 'Нажатий пока не было.');
  else body = B.lines.length ? none('Ничего не нашлось. Попробуй другое слово.')
    : B.busy ? null : S.asleep ? none('Плата спит. Разбуди её любой кнопкой, и журнал появится здесь.')
    : !S.connected ? none('Плата не на связи. Журнал хранится в ней самой: подключи плату, и он появится здесь.')
    : B.err ? none('Журнал с платы не получен: ' + B.err, <br />, <button class="btn" onClick={readBoard}><Icon name="refresh" />Повторить</button>)
    : B.at ? none('Плата пока ничего не записала.') : null;
  return <div class="scroll" id="logbox" role="tabpanel">{body}</div>;
}

const TABS: [LogTab, string][] = [['app', 'Журнал программы'], ['board', 'Журнал платы']];

function pick(t: LogTab): void {
  if (t === logTab.value) return;
  logTab.value = t;
  store.set('logTab', t);
  if (t === 'board') readBoard();
  setTimeout(() => document.querySelector<HTMLElement>('#log .ltabs .on')?.focus({ preventScroll: true }), 0);
}

export function LogPanel() {
  const board = logTab.value === 'board', B = boardLog.value;
  return (
    <>
      <div class="lhead">
        <div class="ltop">
          <div class="ltabs" role="tablist" aria-label="Какой журнал" onKeyDown={e => { if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') pick(board ? 'app' : 'board'); }}>
            {TABS.map(([t, name]) => (
              <button type="button" role="tab" class={t === logTab.value ? 'on' : ''} aria-selected={t === logTab.value} aria-controls="logbox"
                tabIndex={t === logTab.value ? 0 : -1} onClick={() => pick(t)}>{name}</button>
            ))}
          </div>
          <LogTools />
        </div>
        <div class="row">
          <div class="find"><Icon name="search" /><Find board={board} key={logTab.value} /></div>
          {board
            ? <button class="btn" id="boardAgain" title="Забрать с платы свежие записи" disabled={B.busy || !status.value.connected} onClick={readBoard}><Icon name="refresh" />Обновить</button>
            : <Filter />}
        </div>
        <LogNote />
      </div>
      <LogList />
    </>
  );
}
