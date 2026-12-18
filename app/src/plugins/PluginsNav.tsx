// ================================================ // «ПЛАГИНЫ», СЛЕВА: УСТАНОВЛЕННЫЕ, КАТАЛОГ И ПАПКИ РАЗРАБОТКИ
// Список, как разделы «Платы»: значок, название, справа - версия (или «выключен», «не работает», «обновить до …»).
// Сверху - «Установить из файла…». Ниже установленных - «Каталог» (0.17.0): плагины, которых ещё нет, с «Проверить»
// и временем проверки. Снизу - «Режим разработчика»: с ним - группа «Разработка» (плагины из папок, без установки)
// и «Подключить папку…». Рисует содержимое #plugNav (секцию рисует App)
import type { CatalogPlugin } from '../gen/CatalogPlugin';
import type { PluginInfo } from '../gen/PluginInfo';
import { catalogNote, isOn } from '../lib/plugins';
import { C } from '../state/app';
import {
  CAT, catalog, catalogEntry, checkCatalog, curPlugin, devMode, folderName, installFromFile, linkFolder, plugins, selectPlugin, setDevMode,
} from '../state/plugins';
import { plugSel } from '../state/ui';
import { Toggle } from '../ui/controls';
import { Icon, IconButton } from '../ui/Icon';

export function PluginsNav() {
  const list = plugins.value, cat = catalog.value, sel = plugSel.value;
  const cur = sel.startsWith(CAT) ? sel : curPlugin()?.id, dev = devMode.value;
  const installed = list.filter(p => !p.dev), linked = list.filter(p => p.dev);
  const have = new Set(installed.map(p => p.id));
  const offered = cat.plugins.filter(c => !have.has(c.id));
  const item = (p: PluginInfo) => {
    const up = !p.dev && catalogEntry(p.id)?.update ? catalogEntry(p.id)!.version : null;
    return (
      <button class={p.id === cur ? 'on' : ''} aria-current={p.id === cur ? 'true' : 'false'} data-id={p.id} onClick={() => selectPlugin(p.id)}>
        {p.icon ? <img class="plgico" src={p.icon} alt="" /> : <span class="bdg"><Icon name={p.dev ? 'folder' : 'puzzle'} /></span>}
        <span>{p.dev && p.id.startsWith('dev:') ? folderName(p.dev) : p.name}</span>
        <span class={'val' + (p.problem ? ' bad' : up ? ' up' : '')}>{p.problem ? 'не работает' : up ? 'обновить до ' + up : !isOn(C(), p.id) ? 'выключен' : p.version}</span>
      </button>
    );
  };
  const offer = (c: CatalogPlugin) => (
    <button class={CAT + c.id === cur ? 'on' : ''} aria-current={CAT + c.id === cur ? 'true' : 'false'} data-id={CAT + c.id} onClick={() => selectPlugin(CAT + c.id)}>
      {c.icon ? <img class="plgico" src={c.icon} alt="" /> : <span class="bdg"><Icon name="puzzle" /></span>}
      <span>{c.name}</span>
      <span class={'val' + (c.problem ? ' dim' : '')}>{c.problem ? 'не подходит' : c.version}</span>
    </button>
  );
  return (
    <>
      <div class="plgadd"><button class="btn wide" id="plgInstall" onClick={installFromFile}><Icon name="plus" />Установить из файла…</button></div>
      <div class="scroll nav">
        {installed.length > 0 && <h3>Установленные</h3>}
        {installed.map(item)}
        <h3 class="plgcathead">
          <span>Каталог</span>
          <IconButton icon="refresh" title={cat.checking ? 'Проверяю каталог…' : 'Проверить каталог: новые плагины и обновления'}
            class={'ib' + (cat.checking ? ' spin' : '')} onClick={() => { if (!cat.checking) void checkCatalog(); }} />
        </h3>
        {offered.map(offer)}
        <p class={'plgcatnote hint' + (cat.error ? ' warn' : '')}>{catalogNote(cat.checked, cat.checking, cat.error, cat.plugins.length, offered.length)}</p>
        {dev.on && <h3>Разработка</h3>}
        {dev.on && linked.map(item)}
        {dev.on && <button class="plglink" onClick={linkFolder}><span class="bdg"><Icon name="folder" /></span><span>Подключить папку…</span></button>}
      </div>
      <div class="plgdev">
        <Toggle label="Режим разработчика" hint={dev.on ? 'Плагины из папок — без установки' : undefined} value={dev.on} onChange={setDevMode} />
      </div>
    </>
  );
}
