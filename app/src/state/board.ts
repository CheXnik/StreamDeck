// ================================================ // ПЛАТА: СОН И ПРОШИВКА
// Общее для шапки (луна), плашек над моделью и разделов «Платы»
import { invoke } from '../api/tauri';
import type { Firmware } from '../gen/Firmware';
import { toast } from '../ui/toast';
import { C, config, info, ports, status } from './app';

// ---------- сон ----------
/** Сон по команде sleep: прошивка с протоколом 6 и новее (SLEEP_PROTO в deck.rs) */
export const SLEEP_PROTO = 6;
/** Сколько плата ждёт программу, прежде чем уснуть сама (device.sleepSec, с; нет поля - 10, как в прошивке раньше) */
export const SLEEP_DEF = 10;
export const sleepAfter = (): number => C().device.sleepSec ?? SLEEP_DEF;

export function sleepBoard(): void {
  invoke('sleep_board').then(() => toast('Плата засыпает. Разбудит любая её кнопка')).catch(e => toast('Плата не уснула: ' + e));
}

/** Можно ли усыпить плату сейчас, а если нет - почему (подсказка под кнопкой и у луны в шапке) */
export function sleepState(): { can: boolean; note: string } {
  const S = status.value;
  const old = S.connected && S.device && S.device.proto < SLEEP_PROTO;
  const note = S.asleep ? (S.connected ? 'Засыпает…' : 'Плата спит. Разбудит любая её кнопка.')
    : old ? 'Прошивка платы засыпать по команде не умеет: прошей её («Настройки» → «Прошивка»).'
    : S.flash ? 'Идёт прошивка платы.' : !S.connected ? 'Плата не на связи.' : '';
  return { can: !!S.connected && !S.flash && !old && !S.asleep, note };
}

// ---------- прошивка ----------
/** Что на плате по сравнению с прошивкой программы: same, other, old (прошивка не сообщает сборку); '' - сравнивать не с чем */
export function boardFw(): '' | 'same' | 'other' | 'old' {
  const FW = info.value.firmware, S = status.value;
  if (!FW || !S.connected || !S.device) return '';
  if (!S.device.fw) return 'old';
  return S.device.fw === FW.fw ? 'same' : 'other';
}

export const fwName = (f: Firmware): string => 'сборка ' + f.fw.slice(0, 8) + (f.built ? ' от ' + new Date(f.built).toLocaleString('ru-RU',
  { day: 'numeric', month: 'long', hour: '2-digit', minute: '2-digit' }) : '');

/** Ход и ошибки приходят в статусе и журнале (ошибка - ещё и всплывающим сообщением) */
export function flashBoard(): void {
  invoke('flash_firmware').catch(() => {});
}

// ---------- порты ----------
/** Список портов: при каждом открытии «Платы» и по ↻ */
export function refreshPorts(): void {
  if (!config.peek()) return;
  invoke('list_ports').then(l => { ports.value = l; }).catch(() => {});
}
