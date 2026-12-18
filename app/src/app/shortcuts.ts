// ================================================ // СОЧЕТАНИЯ И ПОВЕДЕНИЕ ОКНА
// ⌘1-4 - вкладки, ⌘Z / ⇧⌘Z - отменить и вернуть правку, ⌘C / ⌘V - кнопка, Esc - закрыть, что открыто.
// Окно программы, а не страница: своё меню по правой кнопке, двойной щелчок не выделяет текст
import { toggleLook } from '../deck/Tools';
import { invoke } from '../api/tauri';
import { config } from '../state/app';
import { redo, undo } from '../state/config';
import { keyCopy, keyPaste } from '../state/keyops';
import { closeInstall, installing } from '../state/plugins';
import { pickKey, showTab, typing } from '../state/nav';
import { recording, stopRecording } from '../state/recorder';
import { key, lookOpen, pickOpen, tab } from '../state/ui';

export function windowBehaviour(): void {
  addEventListener('keydown', e => {
    if (recording() || !config.peek()) return;
    const mod = (e.metaKey || e.ctrlKey) && !e.altKey;
    if (mod && !e.shiftKey && /^Digit[1234]$/.test(e.code)) { e.preventDefault(); showTab((['keys', 'dev', 'log', 'plug'] as const)[+e.code.slice(5) - 1]!); return; }
    if (mod && e.code === 'KeyZ' && !typing()) { e.preventDefault(); (e.shiftKey ? redo : undo)(); }
    else if (mod && !e.shiftKey && (e.code === 'KeyC' || e.code === 'KeyV') && tab.peek() === 'keys' && key.peek() && !lookOpen.peek() && !typing()) {
      e.preventDefault();
      (e.code === 'KeyC' ? keyCopy : keyPaste)();
    }
    else if (e.key === 'Escape') {
      if (lookOpen.peek()) toggleLook(false);
      else if (installing.peek()) closeInstall();
      else if (pickOpen.peek()) pickOpen.value = false;
      else if (tab.peek() === 'keys' && key.peek() && !typing()) pickKey(key.peek());
    }
  });
  // окно не в фокусе - кнопки окна macOS серые (демо); вернулись (например, из Системных настроек) - проверить
  // разрешение нажимать клавиши ещё раз; ушли посреди записи сочетания - запись закончить, системные сочетания вернуть
  addEventListener('blur', () => { document.documentElement.classList.add('idle'); stopRecording(); });
  addEventListener('focus', () => { document.documentElement.classList.remove('idle'); if (config.peek()) invoke('check_keyboard'); });
  // правая кнопка: меню браузера («Назад», «Перезагрузить»…) в программе не нужно. В полях ввода оно остаётся - там вставка
  const inField = (el: EventTarget | null) => !!(el as Element | null)?.closest?.('input:not([type=range]):not([type=checkbox]):not([type=color]),textarea,[contenteditable]');
  addEventListener('contextmenu', e => { if (!inField(e.target)) e.preventDefault(); });
  // двойной и тройной щелчок мимо поля не должен ничего выделять (старые WebKit выделяют и при user-select:none у соседей)
  addEventListener('mousedown', e => { if (e.detail > 1 && !inField(e.target)) e.preventDefault(); });
}
