// ================================================ // НАСТРОЙКИ ДЕЙСТВИЯ
// Раскрытое действие: поля своего типа. hold - действие из удержания: действует, пока держат кнопку.
// Новое действие в программе - сюда его редактор (большие - в bodies/)
import type { Action } from '../gen/Action';
import { MEDIA } from '../lib/actions';
import { MAC } from '../lib/platform';
import { C } from '../state/app';
import { showTab } from '../state/nav';
import { CAT, selectPlugin } from '../state/plugins';
import { langName, langs } from '../state/catalogs';
import { Hint, More, Select, Slider, Tiles } from '../ui/controls';
import { HotkeyBody } from './bodies/HotkeyBody';
import { LedBody } from './bodies/LedBody';
import { PluginBody } from './bodies/PluginBody';
import { ScreenshotBody } from './bodies/ScreenshotBody';
import { CodeInput } from './CodeInput';

export function ActionBody({ a, changed, hold }: { a: Action; changed: () => void; hold: boolean }) {
  switch (a.type) {
    case 'hotkey': return <HotkeyBody a={a} changed={changed} hold={hold} />;
    case 'text': return <textarea rows={3} placeholder="Что напечатать" aria-label="Текст" value={a.text || ''} onInput={e => { a.text = e.currentTarget.value; changed(); }} />;
    case 'open': return (
      <>
        <CodeInput value={a.target || ''} placeholder={MAC ? 'https://…, ~/Documents или Safari' : 'https://…, ~/Documents или notepad'} label="Что открыть" onValue={v => { a.target = v; changed(); }} />
        <Hint>{MAC ? 'Ссылка, файл, папка или название программы.' : 'Ссылка, файл, папка или программа: имя (notepad, chrome) или полный путь к .exe.'}</Hint>
      </>
    );
    case 'run': return (
      <>
        <CodeInput value={a.command || ''} placeholder={MAC ? 'say "Привет"' : 'notepad'} label="Команда" onValue={v => { a.command = v; changed(); }} />
        <Hint>{(MAC ? 'Команда оболочки, выполняется в фоне.' : 'Команда cmd, выполняется в фоне без окна (нужно окно — через start).') + ' Если она завершится с ошибкой, это будет видно в журнале.'}</Hint>
      </>
    );
    case 'media': return <Tiles list={MEDIA} value={a.key} onChange={v => { a.key = v; changed(); }} />;
    case 'lang': {
      const list = langs();
      const opts: [string, string][] = [['last', 'Как ⌃Space: на предыдущий, подряд — дальше'], ['next', 'Следующий, по кругу'], ...list.map((l): [string, string] => [l.id, l.name])];
      if (a.to !== 'next' && a.to !== 'last' && !list.some(l => l.id === a.to)) opts.push([a.to, langName(a.to) + ' (не включён в системе)']);
      return (
        <>
          <Select opts={opts} value={a.to} onChange={v => { a.to = v; changed(); }} aria-label="Язык" />
          <More title="Чем отличаются варианты" texts={[
            '«Как ⌃Space»: одно нажатие — на предыдущий язык, ещё одно — обратно; несколько нажатий подряд (меньше секунды между ними) — дальше по недавним языкам, по кругу. «По кругу» — все по очереди.',
            'Или сразу на нужный: например, одна кнопка на русский, другая на английский. Список языков — из Системных настроек → Клавиатура → Источники ввода.',
          ]} />
        </>
      );
    }
    case 'page': return (
      <Select opts={[['next', 'Следующая'], ['prev', 'Предыдущая'], ['first', 'Первая'], ...C().pages.map((p, i): [string, string] => [String(i + 1), (i + 1) + '. ' + (p.name || 'без названия')])]}
        value={a.to} onChange={v => { a.to = v; changed(); }} aria-label="Какая страница" />
    );
    case 'led': return <LedBody a={a} changed={changed} hold={hold} />;
    case 'ledsAuto': return <Hint>Гасит все индикаторы, зажжённые действиями «Светодиод»: лента снова показывает подсветку страницы.</Hint>;
    case 'delay': return <Slider label="Сколько ждать" min={50} max={5000} step={50} value={a.ms} fmt={v => v + ' мс'} onInput={v => { a.ms = v; changed(); }} />;
    case 'screenshot': return <ScreenshotBody a={a} changed={changed} />;
    case 'claude': return <Legacy name="Claude Code" id="deckling.claude-code" />;
    case 'raycast': return <Legacy name="Raycast" id="deckling.raycast" />;
    case 'plugin': return <PluginBody a={a} changed={changed} />;
  }
  return null;
}

/** Встроенные Claude Code и Raycast (до 0.17.0): теперь это плагины. Программа переносит кнопки в плагин сама, как только
 *  он установлен (shipped.rs); такая кнопка видна, только если плагина нет - его можно поставить из каталога */
function Legacy({ name, id }: { name: string; id: string }) {
  return (
    <div class="note">
      <span>«{name}» теперь плагин. Поставь его из каталога на вкладке «Плагины» — программа сама перенесёт эту кнопку в него
        со всеми настройками. Пока плагина нет, кнопка работает как раньше.</span>
      <button class="btn" onClick={() => { selectPlugin(CAT + id); showTab('plug'); }}>Открыть «Плагины»</button>
    </div>
  );
}
