// ================================================ // «ПЛАГИНЫ», СПРАВА: ОТКРЫТЫЙ ПЛАГИН
// Как раздел «Платы»: заголовок со значком, группы строк (grouped) - включён ли, действия, разрешения, где стоит,
// о плагине и «Удалить». Плагинов нет - что это и как поставить. Рисует содержимое #plugin (секцию рисует App)
import { useEffect, useState } from 'preact/hooks';
import { grouped } from '../board/grouped';
import type { PluginInfo } from '../gen/PluginInfo';
import { MAC } from '../lib/platform';
import { isOn, osNames, usages } from '../lib/plugins';
import { C } from '../state/app';
import { selectKey, selectPage, showTab } from '../state/nav';
import { curPlugin, installFromFile, pluginBusy, removePlugin, setEnabled } from '../state/plugins';
import { More, Toggle } from '../ui/controls';
import { Icon } from '../ui/Icon';

export function PluginCard() {
  const p = curPlugin();
  if (!p) return <Intro />;
  const c = C(), on = isOn(c, p.id), used = usages(c, p.id);
  const about: [string, string | null][] = [['Версия', p.version || null], ['Автор', p.author], ['Сайт', p.homepage], ['Работает с', p.app],
    ['Системы', p.os.length ? osNames(p.os) : null], ['Обозначение', p.id]];
  return (
    <div class="scroll" key={p.id}>
      <div class="sec plgcard">
        <header class="plghead">
          {p.icon ? <img class="plgbig" src={p.icon} alt="" /> : <span class="bdg plgbig"><Icon name="puzzle" /></span>}
          <div><h1>{p.name}</h1>{p.description && <p class="hint">{p.description}</p>}</div>
        </header>
        {grouped([
          p.problem && <div class="note bad"><span>{p.problem}</span></div>,
          !p.problem && <Toggle label="Включён" value={on} onChange={v => setEnabled(p.id, v)} />,
          !p.problem && <p class="hint">{on ? 'Его действия — в списке «Что добавить» у кнопки, группой «' + p.name + '».'
            : 'Выключенный плагин ничего не стирает: его действия остаются на кнопках со всеми настройками, но не выполняются, пока его не включишь.'}</p>,
          p.actions.length > 0 && <h2>Действия</h2>,
          p.actions.map(a => (
            <div class={'plgact' + (a.here ? '' : ' off')}>
              <b>{a.name}</b>
              <small>{a.here ? a.description || '' : 'Только на ' + osNames(p.os.filter(o => o !== (MAC ? 'mac' : 'windows')))}</small>
            </div>
          )),
          p.problem ? null : <h2>Разрешения</h2>,
          p.problem ? null : p.permissions.length ? p.permissions.map(x => (
            <div class="perm"><span>{x.text}</span>{x.warn && <small class="warn"><Icon name="alert" />{x.warn}</small>}</div>
          )) : <p class="hint">Особых разрешений не просит: его действия безвредны — медиаклавиши, страницы, светодиоды и такое.</p>,
          <h2>Где стоит</h2>,
          used.length ? used.map(u => (
            <button class="plguse" onClick={() => { showTab('keys'); selectPage(u.page); selectKey(u.key); }}>
              <span>{u.text}</span><Icon name="right" />
            </button>
          )) : <p class="hint">Пока ни на одной кнопке: выбери кнопку и добавь действие из группы «{p.name}».</p>,
          <hr />,
          <dl class="kv">{about.filter(([, v]) => v).map(([k, v]) => [<dt>{k}</dt>, <dd>{v}</dd>])}</dl>,
          <div class="btns"><Remove p={p} /></div>,
        ])}
      </div>
    </div>
  );
}

/** «Удалить плагин» - вторым щелчком: вернуть его можно только снова из файла */
function Remove({ p }: { p: PluginInfo }) {
  const [ask, setAsk] = useState(false);
  useEffect(() => setAsk(false), [p.id]);
  if (!ask) return <button class="btn" onClick={() => setAsk(true)}><Icon name="trash" />Удалить плагин</button>;
  return (
    <div class="plgask">
      <span>Удалить {p.name}? Кнопки с его действиями останутся, но не будут работать, пока его не поставят снова.</span>
      <span class="plgaskb">
        <button class="btn" onClick={() => setAsk(false)}>Отмена</button>
        <button class="btn danger" disabled={pluginBusy.value} onClick={() => removePlugin(p.id)}>Удалить</button>
      </span>
    </div>
  );
}

/** Плагинов нет: что это и как поставить */
function Intro() {
  return (
    <div class="scroll">
      <div class="sec">
        <header>
          <h1>Плагины</h1>
          <p class="hint">Плагин добавляет кнопкам новые действия: включить плейлист в Spotify, открыть заметку в Obsidian. Он ставится файлом .deckling.</p>
        </header>
        {grouped([
          <div class="note plgintro">
            <span>Перед установкой программа покажет, что плагину будет можно, — например, «Управлять программой Spotify». Удалить плагин можно в любой момент: кнопки с его действиями останутся.</span>
            <button class="btn acc" onClick={installFromFile}>Установить из файла…</button>
          </div>,
          <More title="Где взять плагины" texts={[
            'Плагины Obsidian и Spotify лежат в папке plugins проекта StreamDeck: команда npm run plugins (в папке app) упакует их в plugins/dist.',
            'Скоро — двойной щелчок по файлу .deckling и каталог плагинов прямо здесь.',
          ]} />,
        ])}
      </div>
    </div>
  );
}
