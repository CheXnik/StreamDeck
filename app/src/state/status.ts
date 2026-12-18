// ================================================ // СОБЫТИЯ ОТ ПРОГРАММЫ И ЗАПУСК ОКНА
// status - связь с платой, key - нажатия на плате, log - журнал программы, plugin_state и plugin_runtime - плагины с кодом,
// catalog - каталог плагинов, opened - файл .deckling открыли двойным щелчком, music - кадр светомузыки (прямо 3D-виду:
// 40 раз в секунду, через сигналы окно перерисовывало бы лишнее)
import { inApp, invoke, listen } from '../api/tauri';
import type { KeyNote } from '../gen/KeyNote';
import type { LogLine } from '../gen/LogLine';
import type { Status } from '../gen/Status';
import { deckView, loadView, viewNow, waiting } from '../deck/view';
import { NUM_KEYS, store } from '../lib/platform';
import { toast } from '../ui/toast';
import { autostart, C, config, down, held, info, programLog, status } from './app';
import { refreshPorts } from './board';
import { readBoard } from './boardlog';
import { fixUids } from '../lib/plugins';
import { save, startHistory, unpackHistory } from './config';
import { setGlass } from './glass';
import { catalog, devMode, onPluginLog, onPluginState, pluginRuntime, setPluginStates, setPlugins, showPlugin, takeOpened } from './plugins';
import { selectKey, typing } from './nav';
import { key, logTab, openAct, sel, tab } from './ui';
import { closing, showDrawn, winButtons } from './window';

export function onStatus(s: Status): void {
  const prev = status.peek();
  status.value = s;
  if (!config.peek()) return;
  const v = deckView.peek();
  if (v) {
    v.setDots(s.dots);
    v.setPlugged(!!(s.connected || s.asleep || s.flash || s.port));
    v.setFlashing(!!s.flash);
    // сменилась страница - плата на время показывает её номер, модель тоже
    if (s.connected && prev.connected && s.page !== prev.page) v.showPage();
  }
  // переключили страницу на плате - окно показывает её же
  if (s.connected && (!prev.connected || s.page !== prev.page) && s.page !== sel.peek() && s.page < C().pages.length) {
    sel.value = s.page;
    openAct.value = null;
  }
  // плата пропала или вернулась, пока открыт её журнал: вернулась - забрать его заново, там есть причина перезагрузки
  if (tab.peek() === 'log' && logTab.peek() === 'board' && !!prev.connected !== !!s.connected && s.connected) readBoard();
}

export function onKey(m: KeyNote): void {
  const d = new Set(down.peek()), h = new Set(held.peek());
  if (m.e === 'up') { d.delete(m.k); h.delete(m.k); } else { d.add(m.k); if (m.e === 'hold') h.add(m.k); }
  down.value = d;
  held.value = h;
  if (m.e === 'down') deckView.peek()?.press(m.k);   // эффект нажатия плата рисует сама - модель повторяет
  // нажали кнопку на плате - открыть её в редакторе (если сейчас ничего не печатают)
  if (m.e === 'down' && tab.peek() === 'keys' && key.peek() !== m.k && !typing()) selectKey(m.k);
}

export function onLog(l: LogLine): void {
  const log = programLog.peek().concat(l);
  programLog.value = log.length > 500 ? log.slice(-500) : log;
  if (l.level === 'error') toast(l.text);
}

/** Настройки и состояние от программы, подписка на события; дальше окно живёт событиями */
export async function start(): Promise<void> {
  if (!inApp()) {
    waiting.value = { text: 'Это окно программы StreamDeck: открой его через саму программу.', shot: '' };
    return;
  }
  await listen('status', onStatus);
  await listen('key', onKey);
  await listen('log', onLog);
  await listen('plugin_state', onPluginState);
  await listen('plugin_runtime', r => { pluginRuntime.value = r; });
  await listen('plugins', setPlugins);
  await listen('dev', m => { devMode.value = m; });
  await listen('plugin_log', onPluginLog);
  await listen('show_plugin', showPlugin);
  await listen('catalog', c => { catalog.value = c; });
  await listen('opened', () => void takeOpened());
  await listen('music', c => { if (status.peek().music) deckView.peek()?.setLeds(c); });
  await listen('closing', () => void closing());
  const st = await invoke('get_state');
  // у каждого действия плагина - свой uid (файл правили руками, старая копия кнопки): поправить до начала истории
  // правок, иначе ⌘Z вернул бы пустые; поправили - сохранить
  const fixed = fixUids(st.config);
  startHistory(st.config);
  unpackHistory(st.keep);   // окно закрывали и открыли снова (Windows) - история отмены на месте
  status.value = st.status;
  programLog.value = st.log;
  info.value = { configPath: st.configPath, shotFolder: st.shotFolder, logDir: st.logDir, version: st.version, firmware: st.firmware };
  // прозрачно ли окно: знает только программа - запомнить, чтобы при следующем запуске не мигнуло (early.ts).
  // Кнопки окна macOS лежат поверх окна (titleBarStyle: Overlay) - программа сообщает titlebar: 'overlay'. Тогда боковая
  // панель идёт во всю высоту и кнопки окна - на ней, как в программах Apple. В демо кнопки окна нарисованы
  const tl = st.titlebar === 'overlay' || st.glass === 'demo', fake = tl && st.titlebar !== 'overlay';
  document.documentElement.classList.toggle('tl', tl);
  document.documentElement.classList.toggle('fake', fake);
  store.set('tl', tl ? '1' : '');
  store.set('fake', fake ? '1' : '');
  winButtons(st.titlebar === 'windows');
  setGlass(st.glass);
  await listen('glass', setGlass);   // Windows: включили или выключили «Эффекты прозрачности»
  sel.value = st.status.connected && st.status.page < st.config.pages.length ? st.status.page : 0;
  const k = store.get('key') === '' ? 1 : +store.get('key') || 0;   // последняя открытая кнопка; первый запуск - первая
  key.value = k > NUM_KEYS ? 1 : k;
  setPlugins(st.plugins);
  setPluginStates(st.pluginStates || []);
  pluginRuntime.value = st.pluginRuntime || [];
  devMode.value = st.dev || { on: false, folders: [] };
  if (st.catalog) catalog.value = st.catalog;
  config.value = st.config;            // окно рисует настройки с этого момента
  if (fixed) save();
  loadView();
  if (st.titlebar === 'windows') void showDrawn().then(viewNow); else viewNow();
  refreshPorts();
  if (tab.peek() === 'log' && logTab.peek() === 'board') readBoard();
  invoke('get_autostart').then(v => { autostart.value = v; });
  void takeOpened();   // программу запустили двойным щелчком по .deckling - окно установки сразу
}
