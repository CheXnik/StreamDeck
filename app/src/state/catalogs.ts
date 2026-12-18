// ================================================ // СПИСКИ ОТ ПРОГРАММЫ
// Языки ввода, мониторы, расширения Raycast: спрашиваем у программы, когда понадобятся (один раз за запуск окна)
// Описание действий и кнопок со знанием этих списков и настроек - describeA, summaryB
import { signal } from '@preact/signals';
import { invoke } from '../api/tauri';
import type { Action } from '../gen/Action';
import type { Binding } from '../gen/Binding';
import type { InputSource } from '../gen/InputSource';
import type { Monitor } from '../gen/Monitor';
import type { RaycastCatalog } from '../gen/RaycastCatalog';
import { actTitle, describe, pluginTrouble, summary, type DescribeCtx } from '../lib/actions';
import { MAC } from '../lib/platform';
import { rcItems, type RaycastItem } from '../lib/raycast';
import { C } from './app';
import { missing } from '../lib/plugins';
import { optionLabel, pluginById, pluginOn } from './plugins';

// ---------- языки ввода macOS (действие «Язык ввода») ----------
const LANGS = signal<InputSource[]>([]);
let langsAsked = false;
export function langs(): InputSource[] {
  if (!langsAsked) {
    langsAsked = true;
    invoke('list_input_sources').then(l => { LANGS.value = l; }).catch(() => {});
  }
  return LANGS.value;
}
export const langName = (id: string): string => langs().find(l => l.id === id)?.name || id.split('.').pop() || id;

// ---------- мониторы (действие «Скриншот»), слева направо ----------
const MONITORS = signal<Monitor[]>([]);
export const monitorsErr = signal('');
let monitorsAsked = false;
export function monitors(): Monitor[] {
  if (!monitorsAsked) {
    monitorsAsked = true;
    invoke('list_monitors').then(l => { MONITORS.value = l; monitorsErr.value = ''; }).catch(e => { monitorsErr.value = String(e); });
  }
  return MONITORS.value;
}
export const monLabel = (id: string): string => { const m = monitors().find(m => m.id === id); return m ? 'монитор ' + m.n : 'монитор не подключён'; };

// ---------- Raycast: установленные расширения ----------
export type RaycastState = RaycastCatalog & { err?: string };
const RC = signal<RaycastState>({ installed: true, extensions: [] });
let rcAsked = false;
/** again - спросить заново (поставили расширение и нажали ↻) */
export function rcCatalog(again?: boolean): RaycastState {
  if (!rcAsked || again) {
    rcAsked = true;
    invoke('list_raycast')
      .then(c => { RC.value = c || { installed: true, extensions: [] }; })   // null - нет такой команды (демо)
      .catch(e => { RC.value = { installed: true, extensions: [], err: String(e) }; });
  }
  return RC.value;
}
export const raycastItems = (): RaycastItem[] => rcItems(rcCatalog(), MAC);

// ---------- описать действие и кнопку ----------
export const describeCtx: DescribeCtx = { langName, pageName: n => C().pages[n - 1]?.name, monLabel, plugin: pluginById, pluginOn, optionLabel };
export const describeA = (a: Action): string => describe(a, describeCtx);
export const titleA = (a: Action): string => actTitle(a, describeCtx);
/** С действием плагина что-то не так (не установлен, выключен…) - текст; иначе '' */
export const troubleA = (a: Action): string => (a.type === 'plugin' ? pluginTrouble(a, describeCtx) : '');
/** У действия плагина не заполнены обязательные поля: не выполнится, пока не заполнят */
export const unfilledA = (a: Action): boolean => {
  if (a.type !== 'plugin' || troubleA(a)) return false;
  return missing(pluginById(a.plugin)?.actions.find(x => x.id === a.action)?.fields || [], a.settings).length > 0;
};
export const summaryB = (b: Binding): string => summary(b, describeCtx);
