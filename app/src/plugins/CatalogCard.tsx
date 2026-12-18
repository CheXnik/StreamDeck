// ================================================ // «ПЛАГИНЫ», СПРАВА: ПЛАГИН ИЗ КАТАЛОГА
// Ещё не установленный плагин каталога (0.17.0): что это, что ему будет можно (словами, по каталогу), версия, размер,
// и «Установить» - программа скачает файл, сверит размер и SHA-256 с каталогом и покажет окно установки, как для файла
// (там разрешения - уже из самого пакета). Не подходит этой программе или системе - почему, без кнопки
import { grouped } from '../board/grouped';
import type { CatalogPlugin } from '../gen/CatalogPlugin';
import { osNames } from '../lib/plugins';
import { downloading, installFromCatalog, pluginBusy } from '../state/plugins';
import { Icon } from '../ui/Icon';

const size = (n: number): string => (n < 1024 ? n + ' Б' : n < 1 << 20 ? (n / 1024).toFixed(1).replace('.', ',') + ' КБ' : (n / 1048576).toFixed(1).replace('.', ',') + ' МБ');

export function CatalogCard({ c }: { c: CatalogPlugin }) {
  const busy = downloading.value === c.id;
  const about: [string, string | null][] = [['Версия', c.version], ['Автор', c.author], ['Сайт', c.homepage], ['Работает с', c.app && (c.appMissing ? c.app + ' — не найден' : c.app)],
    ['Системы', osNames(c.os)], ['Размер', size(c.size)], ['Обозначение', c.id]];
  return (
    <div class="scroll" key={'catalog:' + c.id}>
      <div class="sec plgcard">
        <header class="plghead">
          {c.icon ? <img class="plgbig" src={c.icon} alt="" /> : <span class="bdg plgbig"><Icon name="puzzle" /></span>}
          <div><h1>{c.name}<span class="plgtag">каталог</span></h1>{c.description && <p class="hint">{c.description}</p>}</div>
        </header>
        {grouped([
          c.problem
            ? <div class="note bad"><span>{c.problem}: этот плагин сюда не поставить.</span></div>
            : (
              <div class="note plgget">
                <span>Программа скачает его с GitHub, сверит контрольную сумму SHA-256 с каталогом и перед установкой покажет, что плагину будет можно.</span>
                <button class="btn acc" disabled={!!downloading.value || pluginBusy.value} onClick={() => installFromCatalog(c.id)}>
                  {busy ? 'Скачиваю…' : 'Установить'}
                </button>
              </div>
            ),
          !c.problem && c.appMissing && (
            <div class="note warn"><span><b>{c.app} не найден на этом компьютере.</b> Плагин можно поставить, но то, для чего ему нужен {c.app}, не сработает, пока его не поставят.</span></div>
          ),
          <h2>Разрешения</h2>,
          c.permissions.length ? c.permissions.map(x => (
            <div class="perm"><span>{x.text}</span>{x.warn && <small class="warn"><Icon name="alert" />{x.warn}</small>}</div>
          )) : <p class="hint">Особых разрешений не просит: его действия безвредны — медиаклавиши, страницы, светодиоды и такое.</p>,
          <hr />,
          <dl class="kv">{about.filter(([, v]) => v).map(([k, v]) => [<dt>{k}</dt>, <dd>{v}</dd>])}</dl>,
        ])}
      </div>
    </div>
  );
}
