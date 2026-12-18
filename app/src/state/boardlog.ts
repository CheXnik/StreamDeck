// ================================================ // ЖУРНАЛ ПЛАТЫ
// Что записала сама плата: кнопки, связь, Bluetooth, перезагрузки и их причины. Хранится в плате и переживает её
// перезагрузку. Программа отдаёт его текстом (read_board_log), строка - запись
import { signal } from '@preact/signals';
import { invoke } from '../api/tauri';
import { status } from './app';

export interface BoardLog { lines: string[]; at: number; busy: boolean; err: string }
export const boardLog = signal<BoardLog>({ lines: [], at: 0, busy: false, err: '' });

export function readBoard(): void {
  const b = boardLog.peek();
  if (b.busy || !status.peek().connected) return;
  boardLog.value = { ...b, busy: true, err: '' };
  invoke('read_board_log')
    .then(t => { boardLog.value = { ...boardLog.value, lines: String(t || '').split(/\r?\n/).filter(l => l.trim()), at: Date.now() }; })
    .catch(e => { boardLog.value = { ...boardLog.value, err: String(e) }; })
    .finally(() => { boardLog.value = { ...boardLog.value, busy: false }; });
}
