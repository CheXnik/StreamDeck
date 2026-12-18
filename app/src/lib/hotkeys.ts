// ================================================ // СОЧЕТАНИЯ КЛАВИШ
// Текстом - как их понимает hotkey.rs программы: модификаторы cmd ctrl alt shift, клавиша - буква, цифра, f1-f20, имя
import { MAC } from './platform';

/** "cmd+shift+4" -> ['⌘', '⇧', '4'] (на Windows - Win, Ctrl, Shift) */
export function keyCaps(s: string | undefined, mac = MAC): string[] {
  if (!s) return [];
  const sym: Record<string, string> = mac ? { cmd: '⌘', command: '⌘', meta: '⌘', ctrl: '⌃', control: '⌃', alt: '⌥', option: '⌥', opt: '⌥', shift: '⇧' }
    : { cmd: 'Win', win: 'Win', meta: 'Win', ctrl: 'Ctrl', control: 'Ctrl', alt: 'Alt', shift: 'Shift' };
  const named: Record<string, string> = { enter: '↩', return: '↩', space: 'Space', tab: mac ? '⇥' : 'Tab', esc: 'Esc', escape: 'Esc', backspace: '⌫', delete: mac ? '⌦' : 'Del', up: '↑', down: '↓', left: '←', right: '→' };
  return s.split('+').map(p => p.trim().toLowerCase()).filter(Boolean).map(p => sym[p] || named[p] || p.toUpperCase());
}

/** "cmd+shift+4" -> ⌘⇧4 (на Windows - Win+Shift+4) */
export const prettyKeys = (s: string | undefined, mac = MAC): string => keyCaps(s, mac).join(mac ? '' : '+');

/** Модификаторы: пока зажаты только они, запись ждёт основную клавишу или отпускания */
export const MODS = new Set(['MetaLeft', 'MetaRight', 'ControlLeft', 'ControlRight', 'AltLeft', 'AltRight', 'ShiftLeft', 'ShiftRight', 'CapsLock', 'Fn', 'OSLeft', 'OSRight']);

/** Физическая клавиша (KeyboardEvent.code) -> имя для hotkey.rs; не знаем - undefined */
export function codeName(code: string): string | undefined {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3).toLowerCase();
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-9]|20)$/.test(code)) return code.toLowerCase();
  return ({
    Enter: 'enter', NumpadEnter: 'enter', Tab: 'tab', Space: 'space', Escape: 'esc', Backspace: 'backspace', Delete: 'delete',
    ArrowUp: 'up', ArrowDown: 'down', ArrowLeft: 'left', ArrowRight: 'right', Home: 'home', End: 'end', PageUp: 'pageup', PageDown: 'pagedown',
    Minus: '-', Equal: '=', BracketLeft: '[', BracketRight: ']', Backslash: '\\', Semicolon: ';', Quote: "'", Comma: ',', Period: '.', Slash: '/', Backquote: '`',
  } as Record<string, string>)[code];
}

/** Системные сочетания - чтобы взять их, не нажимая (и на случай, если выключить их на время записи не выйдет) */
export const SYS_KEYS: [string, string][] = MAC ? [
  ['cmd+shift+4', 'Снимок области'], ['cmd+shift+3', 'Снимок всего экрана'], ['cmd+shift+5', 'Снимки и запись экрана'],
  ['cmd+ctrl+shift+4', 'Снимок области в буфер обмена'], ['cmd+space', 'Spotlight'], ['ctrl+up', 'Mission Control'],
  ['ctrl+space', 'Сменить раскладку'], ['cmd+ctrl+q', 'Заблокировать экран'], ['cmd+tab', 'Предыдущая программа'],
] : [['win+shift+s', 'Снимок области'], ['win+d', 'Рабочий стол'], ['win+l', 'Заблокировать'], ['alt+tab', 'Предыдущая программа']];

export interface ModKeys { metaKey: boolean; ctrlKey: boolean; altKey: boolean; shiftKey: boolean }

/** Модификаторы, зажатые в событии клавиатуры, - в том же порядке, в каком их пишет окно и понимает hotkey.rs */
export function modsOf(e: ModKeys, mac = MAC): string[] {
  const mods: string[] = [];
  if (e.metaKey) mods.push(mac ? 'cmd' : 'win');
  if (e.ctrlKey) mods.push('ctrl');
  if (e.altKey) mods.push('alt');
  if (e.shiftKey) mods.push('shift');
  return mods;
}
