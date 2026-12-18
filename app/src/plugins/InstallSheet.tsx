// ================================================ // ОКНО УСТАНОВКИ ПЛАГИНА
// Перед установкой - что это за плагин и что ему будет можно, словами (PLUGINS.md, «Permissions»). keyboard и shell -
// с предупреждением: это по сути полный доступ. Обновление отмечает новые разрешения; без новых - так и пишет.
// Закрывается «Отменой», Esc (app/shortcuts.ts) и щелчком мимо окна
import { useEffect, useRef } from 'preact/hooks';
import { MAC } from '../lib/platform';
import { osNames } from '../lib/plugins';
import { confirmInstall, installing, pluginBusy } from '../state/plugins';
import { Icon } from '../ui/Icon';

export function InstallSheet() {
  const it = installing.value;
  const ok = useRef<HTMLButtonElement>(null);
  useEffect(() => { ok.current?.focus(); }, [it?.path]);
  if (!it) return null;
  const { plugin: p, installed, added } = it.preview, update = !!installed;
  const fresh = new Set(added), shown = p.actions.filter(a => a.here);
  const close = () => { installing.value = null; };
  return (
    <div class="sheetbg" onClick={close}>
      <div class="sheet" role="dialog" aria-modal="true" aria-labelledby="sheetTitle" onClick={e => e.stopPropagation()}>
        <header>
          {p.icon ? <img class="plgbig" src={p.icon} alt="" /> : <span class="bdg plgbig"><Icon name="puzzle" /></span>}
          <div>
            <h2 id="sheetTitle">{update ? 'Обновить ' + p.name + '?' : 'Установить ' + p.name + '?'}</h2>
            <p class="hint">{update ? 'Версия ' + installed + ' → ' + p.version : 'Версия ' + p.version}{p.author ? ' · ' + p.author : ''}</p>
          </div>
        </header>
        {p.description && <p>{p.description}</p>}
        {p.appMissing && <p class="hint warn">{p.app} не найден на этом компьютере: плагин поставится, но то, для чего ему нужен {p.app}, не сработает, пока его не поставят.</p>}
        <section>
          <h3>{p.permissions.length ? 'Плагину будет можно' : 'Разрешения'}</h3>
          {p.permissions.length ? (
            <ul class="perms">
              {p.permissions.map(x => (
                <li class={x.warn ? 'warn' : ''}>
                  <span>{x.text}{update && fresh.has(x.id) && <em>новое</em>}</span>
                  {x.warn && <small><Icon name="alert" />{x.warn}</small>}
                </li>
              ))}
            </ul>
          ) : <p class="hint">Особых разрешений не просит: его действия безвредны — медиаклавиши, страницы, светодиоды и такое.</p>}
          {update && p.permissions.length > 0 && !added.length && <p class="hint">Новых разрешений обновление не просит.</p>}
        </section>
        {shown.length > 0 && (
          <section>
            <h3>Действия</h3>
            <p class="hint">{shown.map(a => a.name).join(', ')}</p>
            {shown.length < p.actions.length && <p class="hint">Ещё {p.actions.length - shown.length} — только на {osNames(p.os.filter(o => o !== (MAC ? 'mac' : 'windows')))}, здесь их не будет.</p>}
          </section>
        )}
        <div class="sheetbtns">
          <button class="btn" onClick={close}>Отмена</button>
          <button class="btn acc" ref={ok} disabled={pluginBusy.value} onClick={confirmInstall}>{pluginBusy.value ? 'Ставлю…' : update ? 'Обновить' : 'Установить'}</button>
        </div>
      </div>
    </div>
  );
}
