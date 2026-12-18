// ================================================ // СТЕКЛО: ПРОЗРАЧНОСТЬ И РАЗМЫТИЕ
// Сквозь шапку и панели видно то, что за окном: обои или другие окна, размытые. Окно прозрачное (tauri.conf.json:
// transparent) - программа сообщает это в get_state (glass: 'native'); размывает macOS: с силой из ползунка, если
// программа умеет set_blur, иначе своим windowEffects. В демо за окном - нарисованные обои, размывает их браузер.
// Иначе окно не прозрачное - панели сплошные. Всё это - своё у этого окна (localStorage), на плату не влияет
import { signal } from '@preact/signals';
import { invoke } from '../api/tauri';
import { store } from '../lib/platform';

/** Насколько прозрачны панели, % */
export const SEE_DEF = 70;
export const see = signal(store.get('see') === '' ? SEE_DEF : Math.max(0, Math.min(100, Math.round(+store.get('see')) || 0)));
/** 'native' - окно прозрачное, 'demo' - демо в браузере, '' - сплошное */
export const glassMode = signal(store.get('glassMode'));

export function applyGlass(): void {
  const r = document.documentElement, g = glassMode.value, s = see.value;
  r.classList.toggle('native', g === 'native');
  r.classList.toggle('demo', g === 'demo');
  r.classList.toggle('solid', !g || !s);
  r.style.setProperty('--ga', g && s ? (1 - s / 100).toFixed(3) : '1');   // 0 % - подложка непрозрачная (1), 100 % - её нет (0)
}

/** Сила размытия, px. В демо размывает браузер (backdrop-filter), в программе - macOS (set_blur) */
export const BLUR_DEF = 30;
export const blurPx = signal(store.get('blurPx') === '' ? BLUR_DEF : Math.max(0, Math.min(60, Math.round(+store.get('blurPx')) || 0)));
/** Программа умеет set_blur: true / false; null - ещё не спрашивали */
export const blurNative = signal<boolean | null>(null);

export function applyBlur(send: boolean): void {
  const px = blurPx.value;
  document.documentElement.style.setProperty('--blur', px ? 'blur(' + px + 'px) saturate(150%)' : 'none');
  if (!send || glassMode.value !== 'native' || blurNative.value === false) return;
  invoke('set_blur', { radius: px }).then(() => { blurNative.value = true; }, () => { blurNative.value = false; });
}

export function setSee(v: number): void { see.value = v; store.set('see', v); applyGlass(); }
export function setBlur(v: number): void { blurPx.value = v; store.set('blurPx', v); applyBlur(true); }

// ползунок размытия прошлой версии
store.remove('blur');
