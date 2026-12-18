// ================================================ // СООБЩЕНИЕ ВНИЗУ
// toast(текст) - коротко, что случилось; с кнопкой (act: [надпись, что сделать]) - например «Отменить» после удаления
import { signal } from '@preact/signals';
import './toast.css';

interface ToastState { text: string; act: [string, () => void] | null; show: boolean }
const state = signal<ToastState>({ text: '', act: null, show: false });
let timer: ReturnType<typeof setTimeout> | undefined;

export function toast(text: string, act?: [string, () => void]): void {
  state.value = { text, act: act || null, show: true };
  clearTimeout(timer);
  timer = setTimeout(() => { state.value = { ...state.value, show: false }; }, act ? 7000 : 3500);
}

export function Toast() {
  const { text, act, show } = state.value;
  return (
    <div id="toast" role="status" class={show ? 'show' : undefined}>
      {text && <span>{text}</span>}
      {act && <button type="button" onClick={() => { state.value = { ...state.value, show: false }; act[1](); }}>{act[0]}</button>}
    </div>
  );
}
