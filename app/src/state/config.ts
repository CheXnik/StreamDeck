// ================================================ // СОХРАНИТЬ НАСТРОЙКИ И ОТМЕНИТЬ ПРАВКУ
// После каждой правки настройки целиком уходят программе (save_config). Частые правки (текст, ползунки) - одной
// отправкой через 250 мс. Перед каждой отправкой - снимок настроек: ⌘Z / ⇧⌘Z ходят по ним (до 80 шагов)
import { signal } from '@preact/signals';
import { invoke } from '../api/tauri';
import type { Config } from '../gen/Config';
import { toast } from '../ui/toast';
import { C, config, status, touch } from './app';
import { openAct, sel } from './ui';

let saveT: ReturnType<typeof setTimeout> | null = null;

export function saveNow(): Promise<void> {
  if (saveT) clearTimeout(saveT);
  saveT = null;
  remember();
  return invoke('save_config', { config: C() }).catch(e => toast(String(e)));
}

/** Настройки поправили на месте: перерисовать и сохранить (now - сразу, иначе через 250 мс) */
export function save(now?: boolean): Promise<void> | undefined {
  touch();
  if (now) return saveNow();
  if (saveT) clearTimeout(saveT);
  saveT = setTimeout(saveNow, 250);
  return undefined;
}

/** Дослать правку, которая ещё ждёт своих 250 мс (окно закрывают) */
export async function saveWaiting(): Promise<void> { if (saveT) await saveNow(); }

// ---------- отмена правок ----------
let snap = '', past: string[] = [], future: string[] = [];
/** Сколько шагов можно отменить и вернуть - для кнопок в шапке */
export const history = signal({ undo: 0, redo: 0 });
const paint = () => { history.value = { undo: past.length, redo: future.length }; };

/** Настройки пришли от программы: с них начинается история правок */
export function startHistory(c: Config): void {
  snap = JSON.stringify(c);
}

/** История правок строкой: на Windows закрытое окно уничтожается, и её хранит программа (state/window.ts) */
export const packHistory = (): string => JSON.stringify({ past, future });
export function unpackHistory(s: string): void {
  if (!s) return;
  ({ past, future } = JSON.parse(s));
  paint();
}

function remember(): void {
  const cur = JSON.stringify(C());
  if (cur === snap) return;
  if (snap) past.push(snap);
  if (past.length > 80) past.shift();
  future = [];
  snap = cur;
  paint();
}

function timeTravel(from: string[], to: string[]): void {
  if (saveT) saveNow();
  if (!from.length) return;
  to.push(snap);
  snap = from.pop()!;
  config.value = JSON.parse(snap);
  const c = C();
  if (sel.value >= c.pages.length) sel.value = c.pages.length - 1;
  openAct.value = null;
  touch();
  paint();
  invoke('save_config', { config: c })
    .then(() => { if (status.value.connected && status.value.page !== sel.value) invoke('set_page', { page: sel.value }); })
    .catch(e => toast(String(e)));
}

export const undo = (): void => timeTravel(past, future);
export const redo = (): void => timeTravel(future, past);
