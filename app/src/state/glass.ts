// ================================================ // СТЕКЛО: ПРОЗРАЧНОСТЬ И РАЗМЫТИЕ
// Сквозь шапку и панели видно то, что за окном: обои или другие окна, размытые. Окно прозрачное (tauri.conf.json:
// transparent) - программа сообщает это в get_state (glass: 'native'); размывает система: с силой из ползунка, если
// программа умеет set_blur, иначе (macOS) своим windowEffects. В демо за окном - нарисованные обои, размывает их браузер.
// Иначе окно не прозрачное - панели сплошные; так и на Windows с выключенными «Эффектами прозрачности» (glass: 'off').
// Всё это - своё у этого окна (localStorage), на плату не влияет
import { signal } from '@preact/signals';
import { invoke } from '../api/tauri';
import { MAC, store } from '../lib/platform';

/** Насколько прозрачны панели, % */
export const SEE_DEF = 70;
export const see = signal(store.get('see') === '' ? SEE_DEF : Math.max(0, Math.min(100, Math.round(+store.get('see')) || 0)));
/** 'native' - окно прозрачное, 'demo' - демо в браузере, '' - сплошное */
export const glassMode = signal(store.get('glassMode'));
/** В Windows выключены «Эффекты прозрачности»: система не показывает, что за окном, и панели сплошные */
export const glassOff = signal(false);

export function applyGlass(): void {
  const r = document.documentElement, g = glassMode.value, s = see.value;
  r.classList.toggle('native', g === 'native');
  r.classList.toggle('demo', g === 'demo');
  r.classList.toggle('solid', !g || !s);
  r.style.setProperty('--ga', g && s ? (1 - s / 100).toFixed(3) : '1');   // 0 % - подложка непрозрачная (1), 100 % - её нет (0)
}

/** Сила размытия, px. В демо размывает браузер (backdrop-filter), в программе - система (set_blur) */
export const BLUR_DEF = 30;
export const blurPx = signal(store.get('blurPx') === '' ? BLUR_DEF : Math.max(0, Math.min(60, Math.round(+store.get('blurPx')) || 0)));
/** Программа умеет set_blur: true / false; null - ещё не спрашивали */
export const blurNative = signal<boolean | null>(null);

export function applyBlur(send: boolean): void {
  const px = blurPx.value;
  document.documentElement.style.setProperty('--blur', px ? 'blur(' + px + 'px) saturate(150%)' : 'none');
  if (!send || glassMode.value !== 'native' || blurNative.value === false) return;
  // Windows: панели сплошные - и размывать нечего, иначе система считала бы невидимое
  invoke('set_blur', { radius: MAC || see.value ? px : 0 }).then(() => { blurNative.value = true; }, () => { blurNative.value = false; });
}

/** Что сказала программа: native, demo, off или '' (get_state, на Windows ещё и событие glass). Запомнить: early.ts */
export function setGlass(v: string): void {
  glassOff.value = v === 'off';
  glassMode.value = v === 'native' || v === 'demo' ? v : '';
  store.set('glassMode', glassMode.value);
  blurNative.value = null;
  applyGlass();
  applyBlur(true);
}

export function setSee(v: number): void {
  const solid = !see.value !== !v;   // панели стали сплошными или перестали
  see.value = v;
  store.set('see', v);
  applyGlass();
  if (solid) applyBlur(true);
}
export function setBlur(v: number): void { blurPx.value = v; store.set('blurPx', v); applyBlur(true); }

// ползунок размытия прошлой версии
store.remove('blur');
