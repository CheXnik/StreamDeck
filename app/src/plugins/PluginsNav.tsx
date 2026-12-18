// ================================================ // «ПЛАГИНЫ», СЛЕВА: УСТАНОВЛЕННЫЕ
// Список, как разделы «Платы»: значок, название, справа - версия (или «выключен», «не работает»).
// Сверху - «Установить из файла…». Рисует содержимое #plugNav (секцию рисует App)
import { isOn } from '../lib/plugins';
import { C } from '../state/app';
import { curPlugin, installFromFile, plugins, selectPlugin } from '../state/plugins';
import { Icon } from '../ui/Icon';

export function PluginsNav() {
  const list = plugins.value, cur = curPlugin()?.id;
  return (
    <>
      <div class="plgadd"><button class="btn wide" id="plgInstall" onClick={installFromFile}><Icon name="plus" />Установить из файла…</button></div>
      <div class="scroll nav">
        {list.length > 0 && <h3>Установленные</h3>}
        {list.map(p => (
          <button class={p.id === cur ? 'on' : ''} aria-current={p.id === cur ? 'true' : 'false'} data-id={p.id} onClick={() => selectPlugin(p.id)}>
            {p.icon ? <img class="plgico" src={p.icon} alt="" /> : <span class="bdg"><Icon name="puzzle" /></span>}
            <span>{p.name}</span>
            <span class={'val' + (p.problem ? ' bad' : '')}>{p.problem ? 'не работает' : !isOn(C(), p.id) ? 'выключен' : p.version}</span>
          </button>
        ))}
        {!list.length && <p class="none hint">Плагинов пока нет</p>}
      </div>
    </>
  );
}
