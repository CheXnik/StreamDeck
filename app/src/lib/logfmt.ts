// ================================================ // СТРОКИ ЖУРНАЛОВ
// Журнал программы - события окна (LogLine): что нажали, что выполнилось. Журнал платы программа отдаёт текстом
// (read_board_log, boardlog::window_lines): «[время] УРОВЕНЬ текст», строка - запись
import type { LogLine } from '../gen/LogLine';
import { fullStamp } from './format';

export const isPress = (l: LogLine): boolean => /^Кнопка \d/.test(l.text);
export const isBad = (l: LogLine): boolean => l.level === 'warn' || l.level === 'error';

/** «Кнопка 2 · Медиа: нажатие → пауза» -> номер кнопки, страница, когда и что; не нажатие - null */
export function pressLine(text: string): { key: number; page: string; when: string; what: string[] } | null {
  const m = /^Кнопка (\d) · (.*?): ([\s\S]*)$/.exec(text);
  if (!m) return null;
  const [when, ...what] = m[3]!.split(' → ');
  return { key: +m[1]!, page: m[2]!, when: when!, what };
}

/** Строка журнала платы: время отдельно (если есть), уровень - класс строки (в тексте его не видно) */
export function boardLine(l: string): { time: string; text: string; cls: string } {
  const m = /^\s*(?:\[\s*([^\]]+?)\s*\]|((?:\d{4}-\d\d-\d\d[ T])?\d{1,2}:\d\d(?::\d\d)?(?:[.,]\d+)?))\s+(.*)$/.exec(l);
  let text = m ? m[3]! : l, lvl = '';
  const v = /^(ERROR|WARN|INFO|DEBUG)\s+([\s\S]*)$/.exec(text);
  if (v) { lvl = v[1]!; text = v[2]!; }
  const bad = lvl === 'ERROR' || /(ошибк|error|panic|brownout|watchdog|fail)/i.test(text);
  const cls = (/^(запуск|boot|reset)/i.test(text) ? ' boot' : '') + (bad ? ' bad' : lvl === 'WARN' ? ' warn' : '');
  return { time: m ? m[1] || m[2] || '' : '', text, cls };
}

/** Журнал текстом - для буфера обмена и файла: старое сверху */
export const logText = (list: (LogLine | string)[]): string =>
  list.map(l => typeof l === 'string' ? l : fullStamp(l.at) + '  ' + (({ warn: 'ВНИМАНИЕ: ', error: 'ОШИБКА: ' } as Record<string, string>)[l.level] || '') + l.text).join('\n') + '\n';
