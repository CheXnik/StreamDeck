// ================================================ // 3D-ВИД: ЧТО ОКНО МОЖЕТ ЕМУ СКАЗАТЬ
// Окно только сообщает, что показать (подписи и состояние кнопок, лента, цвета, ракурс), и узнаёт, по какой кнопке
// щёлкнули (onPick). Сам вид - deck3d.ts, грузится отдельно (import()), вместе с three.js
import type { LedLook } from '../gen/LedLook';

/** Кнопка 1..6 на колпачке */
export interface KeyFace {
  n: number;
  menu: boolean;
  empty: boolean;
  icon?: string;                 // путь значка lucide (24×24)
  iconName?: string;             // его имя в ICON - для плоской сетки
  glyph?: string;                // сочетание клавиш знаками - вместо значка
  img: HTMLImageElement | null;  // логотип программы (Raycast, Claude Code)
  title: string;
  selected: boolean;
  down: boolean;
  held: boolean;
}

/** Сколько пикселей с каждого края занимают панели */
export interface Free { l: number; t: number; r: number; b: number }

/** Настройки ленты из config.device, которые видны на модели */
export interface StripOptions { brightness?: number; pressFx?: string; pressColor?: string; pressMs?: number; pageShowMs?: number }

export type ViewName = 'home' | 'top' | 'strip' | 'usb' | 'inside';

export interface DeckView {
  el: HTMLElement;
  onPick: ((k: number) => void) | null;
  /** снимок кадра для следующего запуска: data: URL, ракурс и размер элемента */
  onSnapshot: ((url: string, mode: string, w: number, h: number) => void) | null;
  /** нужен ли снимок кадра сейчас; нет - вид его и не снимает */
  shotWanted: (() => boolean) | null;
  /** снять кадр сейчас (окно прячут), если он изменился - ответ придёт в onSnapshot. Обещание - снят и отдан */
  snapshot(): Promise<void>;
  setView(name: string, ms?: number): void;
  setFree(f: Free, ms?: number): void;
  resetView(): void;
  setPlugged(on: boolean): void;
  setFlashing(on: boolean): void;
  setKeys(list: KeyFace[]): void;
  /** лента 1..5, как её рисует плата (status.leds) или просто 0xRRGGBB. Пусто - платы нет, всё погашено */
  setLeds(list: (LedLook | number)[]): void;
  setDots(list: number[]): void;
  showPage(): void;
  setStripOptions(d: StripOptions): void;
  press(k: number): void;
  setLook(look: { case: string; keys: string[] }): void;
  show(): void;
}
