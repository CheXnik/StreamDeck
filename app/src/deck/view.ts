// ================================================ // 3D-ВИД В ОКНЕ
// Модель StreamDeck (deck3d.ts, public/model/streamdeck.glb): подписи на колпачках, нажатия, свет ленты в окошках.
// Холст - под всем окном, устройство - посередине между панелями. Щелчок по колпачку - выбрать кнопку.
// Ракурс зависит от вкладки и раздела настроек (moveCamera). Цвета корпуса и кнопок - в настройках (look)
import { effect, signal } from '@preact/signals';
import { sectionMeta } from '../board/sections';
import { MAC, store } from '../lib/platform';
import { C, config, rev, status } from '../state/app';
import { pickKey } from '../state/nav';
import { section, tab, viewMode } from '../state/ui';
import { toast } from '../ui/toast';
import { pageFaces } from './keyInfo';
import type { DeckView, Free } from './types';

/** Готовый 3D-вид; null - ещё грузится или не загрузился */
export const deckView = signal<DeckView | null>(null);
/** Почему 3D-вида нет: тогда кнопки - плоской сеткой */
export const viewErr = signal('');
/** Заглушка на месте модели, пока она грузится: снимок прошлого раза или текст; null - убрана */
export const waiting = signal<{ text: string; shot: string } | null>({ text: 'Загружаю…', shot: '' });

const SHOT_KEY = 'deckShot6';
store.remove('deckShot:3d', 'deckShot:top', 'deckShot3', 'deckShot4', 'deckShot5');   // снимки прошлого дизайна

/** Снимок последнего кадра: при запуске программы он виден сразу, пока 3D готовится. Годится, только если открыта
 *  та же вкладка и окно того же размера */
export function cachedShot(): string {
  try {
    const s = JSON.parse(store.get(SHOT_KEY) || 'null'), r = document.getElementById('stage')!.getBoundingClientRect();
    return s && tab.value === 'keys' && s.mode === (viewMode.value === 'top' ? 'top' : 'home') && Math.abs(s.w - r.width) < 3 && Math.abs(s.h - r.height) < 3 ? s.url : '';
  } catch { return ''; }
}

let loading: Promise<DeckView> | null = null;

/** Начать грузить 3D сейчас - там, где оно ждёт показа окна (startView) */
export let viewNow = (): void => {};

/** 3D-вид начинает грузиться сразу, вместе со страницей, а не после настроек от программы. На Windows - наоборот, когда
 *  окно уже показано (start → viewNow): там оно создаётся заново при каждом открытии, а 3D занимает страницу на ~0,7 с,
 *  и панели ждали бы его вместе с человеком. Пока 3D нет - снимок прошлого раза */
export function startView(): void {
  const load = () => {
    const shot = cachedShot();
    return import('./deck3d').then(m => m.createDeckView({ model: '/model/streamdeck.glb', shot }));
  };
  loading = MAC ? load() : new Promise<void>(r => { viewNow = r; }).then(load);
  loading.catch(() => {});   // ошибку разберёт loadView
}

/** Настройки пришли: поставить вид в окно (или сказать, почему его нет) */
export async function loadView(): Promise<void> {
  const shot = cachedShot();
  waiting.value = { text: shot ? '' : 'Загружаю модель…', shot };
  try {
    if (!loading) throw new Error('вид не начал грузиться');
    const v = await loading;
    v.onPick = pickKey;
    v.onSnapshot = (url, mode, w, h) => { if (tab.peek() === 'keys') store.set(SHOT_KEY, JSON.stringify({ url, mode, w, h })); };
    v.shotWanted = () => tab.peek() === 'keys';   // снимок нужен только «Кнопкам»: с них окно и открывается
    // окно закрыли (оно прячется в трей) - снять кадр сейчас: его уже не видно, и рывка от снимка тоже
    document.addEventListener('visibilitychange', () => { if (document.hidden) void v.snapshot(); });
    const S = status.peek();
    v.setDots(S.dots);
    v.setPlugged(!!(S.connected || S.asleep || S.port));
    document.getElementById('stage')!.append(v.el);
    deckView.value = v;           // эффекты ниже отдадут виду кнопки, цвета, ленту
    moveCamera(0);
    v.show();
    new ResizeObserver(() => v.setFree(freeSpace())).observe(document.getElementById('mid')!);
  } catch (e) {
    viewErr.value = String((e as Error)?.message || e);
    toast('3D-вид не загрузился: ' + viewErr.value);
  }
  waiting.value = null;
}

/** Где на столе свободно: между панелями, под подсказкой и над кнопками вида */
function freeSpace(): Free {
  const s = document.getElementById('stage')!.getBoundingClientRect(), m = document.getElementById('mid')!.getBoundingClientRect(), low = m.height < 420;
  // стол лежит и под шапкой, и под панелями (стекло): свободно только то, что между ними
  return { l: m.left - s.left, r: s.right - m.right, t: m.top - s.top + (low ? 4 : 12), b: s.bottom - m.bottom + (low ? 74 : 92) };
}

/** Камера показывает то, что сейчас настраивают. Зовут после того, как окно перерисовалось (moveCameraSoon) */
export function moveCamera(ms: number): void {
  const v = deckView.peek();
  if (!v) return;
  const to = tab.peek() === 'dev' ? sectionMeta(section.peek())?.view : tab.peek() === 'keys' && viewMode.peek() === 'top' ? 'top' : 'home';
  v.setFree(freeSpace(), ms);
  v.setView(to || 'home', ms);
}
/** Сменили вкладку или раздел: панели встанут по-новому после перерисовки - тогда и двигать камеру */
export const moveCameraSoon = (ms: number): void => { setTimeout(() => moveCamera(ms), 0); };

/** Цвета модели: все кнопки одним цветом - цвет первой */
const effLook = () => { const L = C().look; return { case: L.case, keys: L.sameKeys ? L.keys.map(() => L.keys[0]!) : L.keys }; };

/** Вид получает всё, что показывает, сам: эффекты следят за настройками, связью и выбором */
export function deckEffects(): void {
  // подписи и состояние кнопок открытой страницы
  effect(() => { const v = deckView.value; if (v && config.value) v.setKeys(pageFaces()); });
  // цвета корпуса и кнопок - только если поменялись (подпись перерисуется, если колпачок стал светлым или тёмным)
  let look = '';
  effect(() => {
    const v = deckView.value;
    if (!v || !config.value) return;
    const l = effLook(), s = JSON.stringify(l);
    if (s !== look) { look = s; v.setLook(l); }
  });
  // яркость и эффект нажатия - модель сразу как лента (после каждой правки, как save() раньше)
  effect(() => { void rev.value; const v = deckView.value; if (v && config.value) v.setStripOptions(config.value.device); });
  // лента: программа присылает её целиком (status.leds), узоры 3D-вид крутит сам. Пока играет светомузыка - её кадры
  // (событие music, status.ts): иначе любое другое изменение состояния на кадр вернуло бы ленту без музыки
  effect(() => { const v = deckView.value, s = status.value; if (v && !s.music) v.setLeds(s.leds || []); });
}
