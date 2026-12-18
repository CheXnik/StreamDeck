// ================================================ // «ПЛАГИНЫ», СЛЕВА: УСТАНОВЛЕННЫЕ И ИЗ ПАПОК РАЗРАБОТКИ
// Список, как разделы «Платы»: значок, название, справа - версия (или «выключен», «не работает»).
// Сверху - «Установить из файла…». Снизу - «Режим разработчика»: с ним - группа «Разработка» (плагины из папок,
// без установки) и «Подключить папку…». Рисует содержимое #plugNav (секцию рисует App)
import type { PluginInfo } from '../gen/PluginInfo';
import { isOn } from '../lib/plugins';
import { C } from '../state/app';
import { curPlugin, devMode, folderName, installFromFile, linkFolder, plugins, selectPlugin, setDevMode } from '../state/plugins';
import { Toggle } from '../ui/controls';
import { Icon } from '../ui/Icon';

export function PluginsNav() {
  const list = plugins.value, cur = curPlugin()?.id, dev = devMode.value;
  const installed = list.filter(p => !p.dev), linked = list.filter(p => p.dev);
  const item = (p: PluginInfo) => (
    <button class={p.id === cur ? 'on' : ''} aria-current={p.id === cur ? 'true' : 'false'} data-id={p.id} onClick={() => selectPlugin(p.id)}>
      {p.icon ? <img class="plgico" src={p.icon} alt="" /> : <span class="bdg"><Icon name={p.dev ? 'folder' : 'puzzle'} /></span>}
      <span>{p.dev && p.id.startsWith('dev:') ? folderName(p.dev) : p.name}</span>
      <span class={'val' + (p.problem ? ' bad' : '')}>{p.problem ? 'не работает' : !isOn(C(), p.id) ? 'выключен' : p.version}</span>
    </button>
  );
  return (
    <>
      <div class="plgadd"><button class="btn wide" id="plgInstall" onClick={installFromFile}><Icon name="plus" />Установить из файла…</button></div>
      <div class="scroll nav">
        {installed.length > 0 && <h3>Установленные</h3>}
        {installed.map(item)}
        {dev.on && <h3>Разработка</h3>}
        {dev.on && linked.map(item)}
        {dev.on && <button class="plglink" onClick={linkFolder}><span class="bdg"><Icon name="folder" /></span><span>Подключить папку…</span></button>}
        {!list.length && !dev.on && <p class="none hint">Плагинов пока нет</p>}
      </div>
      <div class="plgdev">
        <Toggle label="Режим разработчика" hint={dev.on ? 'Плагины из папок — без установки' : undefined} value={dev.on} onChange={setDevMode} />
      </div>
    </>
  );
}
