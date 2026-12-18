// ================================================ // КНОПКИ ОКНА НА WINDOWS
// Системной шапки у окна нет (window_win.rs) - «Свернуть», «Развернуть» и «Закрыть» рисует страница, как в Windows 11.
// Нарисованы всегда, видны с классом win (WinButtons.css): его ставит early.ts ещё до настроек от программы, поэтому
// окно можно закрыть, даже если его загрузка сломалась
import { getCurrentWindow } from '@tauri-apps/api/window';
import { signal } from '@preact/signals';
import { useEffect } from 'preact/hooks';
import { inApp } from '../api/tauri';

const maximized = signal(false);

export function WinButtons() {
  useEffect(() => {
    if (!inApp() || __DEMO__) return;
    const look = () => {
      if (document.documentElement.classList.contains('win')) void getCurrentWindow().isMaximized().then(v => { maximized.value = v; });
    };
    look();
    addEventListener('resize', look);
    return () => removeEventListener('resize', look);
  }, []);
  const max = maximized.value;
  return (
    <div class="wbtns">
      <button id="winMin" title="Свернуть" tabIndex={-1} onClick={() => void getCurrentWindow().minimize()}>{'\uE921'}</button>
      <button id="winMax" title={max ? 'Свернуть в окно' : 'Развернуть'} tabIndex={-1} onClick={() => void getCurrentWindow().toggleMaximize()}>{max ? '\uE923' : '\uE922'}</button>
      <button id="winClose" title="Закрыть" tabIndex={-1} onClick={() => void getCurrentWindow().close()}>{'\uE8BB'}</button>
    </div>
  );
}
