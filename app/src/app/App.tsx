// ================================================ // ОКНО
// Шапка, под всем окном - стол с 3D-моделью, панели - по бокам, посередине - плашки и кнопки вида.
// Вкладки: «Кнопки» (страницы слева, редактор кнопки справа), «Настройки» (разделы слева, раздел справа), «Журнал»,
// «Плагины» (установленные слева, открытый справа; поверх всего - окно установки).
// Все панели нарисованы всегда, невидимые - hidden: так переключение вкладок мгновенное
import { BoardNav } from '../board/BoardNav';
import { BoardSection } from '../board/BoardSection';
import { Flat, Stage } from '../deck/Stage';
import { Tools } from '../deck/Tools';
import { EditorPanel } from '../keys/EditorPanel';
import { PageCard } from '../keys/PageCard';
import { PagesPanel } from '../keys/PagesPanel';
import { LogPanel } from '../log/LogPanel';
import { InstallSheet } from '../plugins/InstallSheet';
import { PluginCard } from '../plugins/PluginCard';
import { PluginsNav } from '../plugins/PluginsNav';
import { config } from '../state/app';
import { key, section, tab } from '../state/ui';
import { MenuHost } from '../ui/menu';
import { Toast } from '../ui/toast';
import { Header } from './Header';
import { Problems } from './Problems';
import './App.css';

export function App() {
  const t = tab.value, ready = !!config.value;
  return (
    <div class="app" id="app" data-tab={t}>
      <div class="lights" aria-hidden="true"><i /><i /><i /></div>
      <Header />
      <Stage />
      <aside class="dock left" id="left">
        <section data-for="keys" hidden={t !== 'keys'}>
          <div class="scroll"><div id="pagesBox">{ready && <PagesPanel />}</div><div id="pageCard">{ready && <PageCard />}</div></div>
        </section>
        <section data-for="dev" id="devNav" hidden={t !== 'dev'}>{ready && <BoardNav />}</section>
        <section data-for="plug" id="plugNav" hidden={t !== 'plug'}>{ready && <PluginsNav />}</section>
        <div class="sidetop" data-tauri-drag-region="deep" />
      </aside>
      <div class="mid" id="mid">
        <Problems />
        <Flat />
        <Tools />
      </div>
      <aside class="dock right" id="right">
        <section data-for="keys" id="editor" hidden={t !== 'keys'} data-k={ready ? key.value : undefined}>{ready && <EditorPanel />}</section>
        <section data-for="dev" id="dev" hidden={t !== 'dev'} data-s={ready ? section.value : undefined}>{ready && <BoardSection />}</section>
        <section data-for="log" id="log" hidden={t !== 'log'}>{ready && <LogPanel />}</section>
        <section data-for="plug" id="plugin" hidden={t !== 'plug'}>{ready && <PluginCard />}</section>
      </aside>
      <Toast />
      <MenuHost />
      {ready && <InstallSheet />}
    </div>
  );
}
