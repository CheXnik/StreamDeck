// ================================================ // ОКНО ПРОГРАММЫ STREAMDECK
// Порядок важен: стекло - до первой отрисовки, 3D-вид начинает грузиться сразу, вместе со страницей, а не после
// настроек от программы; настройки (start) приходят последними. В демо (--mode demo) первой встаёт ненастоящая плата
// CSS - в порядке старого окна: при равной силе правил побеждает то, что ниже (первый импорт файла ставит его место)
import './styles/fonts.css';
import './styles/tokens.css';
import './styles/base.css';
import './app/App.css';
import './app/Header.css';
import './app/WinButtons.css';
import './ui/controls.css';
import './keys/pages.css';
import './keys/editor.css';
import './board/board.css';
import './log/log.css';
import './plugins/plugins.css';
import './deck/Stage.css';
import './app/Problems.css';
import './deck/Tools.css';
import './deck/LookPanel.css';
import './ui/toast.css';
import './ui/menu.css';
import { render } from 'preact';
import { App } from './app/App';
import { windowBehaviour } from './app/shortcuts';
import { deckEffects, startView } from './deck/view';
import { applyBlur, applyGlass } from './state/glass';
import { loadLogos } from './state/logos';
import { start } from './state/status';
import { toast } from './ui/toast';
import './styles/responsive.css';

async function main(): Promise<void> {
  if (__DEMO__) {
    (await import('./demo/board')).installDemo();
    (await import('./demo/bench')).exposeForBench();
  }
  applyGlass();
  applyBlur(false);
  loadLogos();
  windowBehaviour();
  render(<App />, document.getElementById('root')!);
  startView();
  deckEffects();
  await start();
}

main().catch(e => toast('Ошибка: ' + e));
