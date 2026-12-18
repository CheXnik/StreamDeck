// ================================================ // «ПЛАГИНЫ», СПРАВА: ОТКРЫТЫЙ ПЛАГИН
// Как раздел «Платы»: заголовок со значком, группы строк (grouped) - включён ли, общие настройки (поля, секреты,
// вход в аккаунт), действия, разрешения, где стоит, о плагине и «Удалить». Код плагина упал 3 раза за минуту
// или не загрузился - ошибка и «Перезапустить». Плагинов нет - что это и как поставить.
// Рисует содержимое #plugin (секцию рисует App)
import { useEffect, useState } from 'preact/hooks';
import { grouped } from '../board/grouped';
import type { PluginField } from '../gen/PluginField';
import type { PluginInfo } from '../gen/PluginInfo';
import { PluginInput } from '../keys/bodies/PluginBody';
import { MAC } from '../lib/platform';
import { fieldValue, isOn, missing, osNames, usages } from '../lib/plugins';
import { C } from '../state/app';
import { selectKey, selectPage, showTab } from '../state/nav';
import {
  curPlugin, installFromFile, loadSecrets, pluginBusy, pluginSettings, removePlugin, restartPlugin, runtimeOf, saveSecret, secrets,
  setEnabled, setPluginSetting, signIn, signingIn, signOut,
} from '../state/plugins';
import { More, Toggle } from '../ui/controls';
import { Icon } from '../ui/Icon';
import { toast } from '../ui/toast';

export function PluginCard() {
  const p = curPlugin();
  if (!p) return <Intro />;
  const c = C(), on = isOn(c, p.id), used = usages(c, p.id), run = runtimeOf(p.id);
  const about: [string, string | null][] = [['Версия', p.version || null], ['Автор', p.author], ['Сайт', p.homepage], ['Работает с', p.app],
    ['Системы', p.os.length ? osNames(p.os) : null], ['Код', p.code ? (run?.running ? 'работает сейчас' : 'запускается, когда нужен') : null],
    ['Обозначение', p.id]];
  return (
    <div class="scroll" key={p.id}>
      <div class="sec plgcard">
        <header class="plghead">
          {p.icon ? <img class="plgbig" src={p.icon} alt="" /> : <span class="bdg plgbig"><Icon name="puzzle" /></span>}
          <div><h1>{p.name}</h1>{p.description && <p class="hint">{p.description}</p>}</div>
        </header>
        {grouped([
          p.problem && <div class="note bad"><span>{p.problem}</span></div>,
          !p.problem && run?.paused && (
            <div class="note bad plgrun">
              <span>Код плагина остановлен. {run.paused}</span>
              <button class="btn" onClick={() => restartPlugin(p.id)}>Перезапустить</button>
            </div>
          ),
          !p.problem && <Toggle label="Включён" value={on} onChange={v => setEnabled(p.id, v)} />,
          !p.problem && <p class="hint">{on ? 'Его действия — в списке «Что добавить» у кнопки, группой «' + p.name + '».'
            : 'Выключенный плагин ничего не стирает: его действия остаются на кнопках со всеми настройками, но не выполняются, пока его не включишь.'}</p>,
          !p.problem && p.settings.length > 0 && <h2>Настройки</h2>,
          !p.problem && p.settings.length > 0 && <Settings p={p} />,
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

/** Общие настройки плагина: поля - в config.plugins (программа перезапустит его код с новыми), secret и oauth -
 *  в Связке ключей (окно знает только, заполнено ли) */
function Settings({ p }: { p: PluginInfo }) {
  useEffect(() => { if (p.settings.some(f => f.type === 'secret' || f.type === 'oauth')) loadSecrets(p.id); }, [p.id]);
  const values = pluginSettings(p.id), empty = new Set(missing(p.settings, values).map(f => f.key));
  return (
    <>
      {p.settings.map(f => {
        if (f.type === 'secret') return <Secret key={p.id + f.key} p={p} f={f} />;
        if (f.type === 'oauth') return <Account key={p.id + f.key} p={p} f={f} />;
        return <PluginInput key={p.id + f.key} f={f} value={fieldValue(f, values)} set={v => setPluginSetting(p.id, f.key, v)} empty={empty.has(f.key)}
          list={{ plugin: p.id, action: null, values }} />;
      })}
    </>
  );
}

/** Пароль или ключ: в Связке ключей. Окно его не показывает - только «сохранён», заменить или удалить */
function Secret({ p, f }: { p: PluginInfo; f: PluginField }) {
  const has = secrets.value[p.id]?.secrets.includes(f.key) ?? false;
  const [v, setV] = useState('');
  const [edit, setEdit] = useState(false);
  const store = async (value: string | null) => { await saveSecret(p.id, f.key, value); setV(''); setEdit(false); };
  return (
    <div class="f">
      <div class="lab"><span>{f.label}{f.required && <span class="req">обязательно</span>}</span></div>
      {has && !edit ? (
        <div class="plgsecret">
          <span class="hint">Сохранён в {MAC ? 'Связке ключей' : 'Диспетчере учётных данных'}</span>
          <button class="btn" onClick={() => setEdit(true)}>Заменить</button>
          <button class="btn" onClick={() => store(null)}>Удалить</button>
        </div>
      ) : (
        <div class="plgsecret">
          <input type="password" value={v} placeholder={f.placeholder || ''} aria-label={f.label} autocomplete="off" onInput={e => setV(e.currentTarget.value)}
            onKeyDown={e => { if (e.key === 'Enter' && v) store(v); }} />
          <button class="btn acc" disabled={!v} onClick={() => store(v)}>Сохранить</button>
          {has && <button class="btn" onClick={() => { setV(''); setEdit(false); }}>Отмена</button>}
        </div>
      )}
      {f.hint && <p class="hint">{f.hint}</p>}
    </div>
  );
}

/** Вход в аккаунт (OAuth): «Войти» открывает браузер, программа ждёт возврата на свой адрес. Адрес показан - его
 *  вписывают в своё приложение у сервиса (Spotify: Redirect URIs) */
function Account({ p, f }: { p: PluginInfo; f: PluginField }) {
  const signed = secrets.value[p.id]?.accounts.includes(f.key) ?? false;
  const busy = signingIn.value === p.id + '/' + f.key;
  const copy = () => navigator.clipboard?.writeText(f.redirect || '').then(() => toast('Адрес скопирован'), () => toast('Не скопировалось'));
  return (
    <div class="f">
      <div class="lab"><span>{f.label}</span></div>
      <div class="plgacct">
        <span class={'who' + (signed ? ' ok' : '')}>{busy ? 'Жду, пока войдёшь в браузере…' : signed ? <b>Вход выполнен</b> : 'Не выполнен вход'}</span>
        {signed
          ? <button class="btn" onClick={() => signOut(p.id, f.key)}>Выйти</button>
          : <button class="btn acc" disabled={!!signingIn.value} onClick={() => signIn(p.id, f.key)}>{busy ? 'Вход…' : 'Войти'}</button>}
      </div>
      {f.hint && <p class="hint">{f.hint}</p>}
      {f.redirect && (
        <>
          <div class="plgredir">
            <code>{f.redirect}</code>
            <button class="ib" title="Скопировать адрес" aria-label="Скопировать адрес" onClick={copy}><Icon name="copy" /></button>
          </div>
          <p class="hint">Адрес возврата (Redirect URI): впиши его в своё приложение у сервиса — один на все плагины.</p>
        </>
      )}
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
