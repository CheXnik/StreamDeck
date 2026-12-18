// ================================================ // ОКНО НА WINDOWS: ПОКАЗАТЬ И ЗАКРЫТЬ
// Там окно создаётся, когда его открывают, и уничтожается вместе со страницей вскоре после закрытия (window_win.rs).
// Поэтому страница говорит программе, когда она нарисована и окно можно показать, а при закрытии досылает всё своё.
// Что живёт только на странице и должно пережить закрытие - в localStorage или в keep
import { invoke } from '../api/tauri';
import { cachedShot, deckView } from '../deck/view';
import { store } from '../lib/platform';
import { packHistory, saveWaiting } from './config';

/** Системной шапки у окна нет - кнопки окна рисует страница (app/WinButtons.tsx). Запомнить: early.ts */
export function winButtons(on: boolean): void {
  document.documentElement.classList.toggle('win', on);
  store.set('win', on ? '1' : '');
}

/** Окно закрыли. Его уже не видно, а потом оно уничтожится: дослать правку, которая ждёт своих 250 мс, снять кадр
 *  для следующего открытия и отдать программе историю отмены */
export async function closing(): Promise<void> {
  try {
    (document.activeElement as HTMLElement | null)?.blur();   // поле, где ещё печатают, сохраняется по уходу из него
    await saveWaiting();
    await deckView.peek()?.snapshot();
  } finally {
    void invoke('close_window', { keep: packHistory() });
  }
}

/** Окно ждёт window_ready, чтобы показаться сразу нарисованным: панели и снимок 3D прошлого раза (cachedShot) */
export async function showDrawn(): Promise<void> {
  const url = cachedShot();
  if (url) await Object.assign(new Image(), { src: url }).decode().catch(() => {});
  await askShow();
  // закрытое окно лежало наготове, и его открывают: страницу разбудили, показать - когда дорисует пропущенное
  document.addEventListener('visibilitychange', () => { if (!document.hidden) void askShow(); });
}

/** Три кадра - чтобы нарисованное дошло до экрана: иначе мелькнёт прошлый кадр */
async function askShow(): Promise<void> {
  for (let i = 0; i < 3; i++) await new Promise(requestAnimationFrame);
  void invoke('window_ready');
}
