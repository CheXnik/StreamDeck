// ================================================ // ЗАПИСАТЬ СОЧЕТАНИЕ: НАЖАТЬ ЕГО НА КЛАВИАТУРЕ
// Системные сочетания на это время выключает программа (capture_hotkeys), иначе macOS выполнит их сама.
// Включаются обратно при любом выходе из записи: записали, Esc, «Отмена», ушли из окна (app/shortcuts.ts),
// редактор закрыли. Одни модификаторы (⌘⌃ для push-to-talk) записываются, когда их все отпустят, не нажав
// другой клавиши: иначе не узнать, что человек не собирался нажать ещё и букву
import type { RefObject } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { invoke } from '../api/tauri';
import { codeName, keyCaps, MODS, modsOf, type ModKeys } from '../lib/hotkeys';
import { recording, setRecording } from '../state/recorder';
import { Icon } from '../ui/Icon';
import { toast } from '../ui/toast';

/** Что показать в рамке во время записи: зажатое сейчас и подсказку; null - не записываем */
type Shown = { keys: string; text: string } | null;

/** keys - сочетание сейчас; done(новое) - записали */
export function useRecorder(done: (keys: string) => void) {
  const [shown, setShown] = useState<Shown>(null);
  const stopRef = useRef<(() => void) | null>(null);
  const alive = useRef(true);
  const doneRef = useRef(done);
  doneRef.current = done;
  // редактор закрыли или перерисовали без этого поля - запись заканчивается
  useEffect(() => () => { alive.current = false; stopRef.current?.(); }, []);

  const toggle = () => {
    if (stopRef.current) { stopRef.current(); return; }
    invoke('capture_hotkeys', { on: true }).then(ok => {
      if (!ok && stopRef.current) toast('Системные сочетания выключить не вышло: их выбери из готовых или впиши руками');
    });
    // все модификаторы, что были зажаты вместе за это нажатие: ⌘, потом ⌃, отпустил ⌃, отпустил ⌘ - это ⌘⌃
    const seen: ModKeys = { metaKey: false, ctrlKey: false, altKey: false, shiftKey: false };
    const showHeld = (e: ModKeys) => setShown({ keys: modsOf(e).join('+'), text: 'Нажимай… Esc — отмена' });
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      const mods = modsOf(e);
      if (MODS.has(e.code)) {                       // пока только модификаторы: ждём основную клавишу или отпускания
        seen.metaKey ||= e.metaKey; seen.ctrlKey ||= e.ctrlKey; seen.altKey ||= e.altKey; seen.shiftKey ||= e.shiftKey;
        showHeld(e);
        return;
      }
      if (e.code === 'Escape' && !mods.length) { stop(); return; }
      const name = codeName(e.code);
      if (!name) { toast('Эту клавишу не знаю — впиши руками'); return; }
      stop();
      doneRef.current([...mods, name].join('+'));
    };
    const onUp = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (!MODS.has(e.code)) return;
      if (modsOf(e).length) { showHeld(e); return; } // отпустили не все
      const mods = modsOf(seen);
      if (!mods.length) return;                     // только Caps Lock или Fn - их в сочетании не бывает
      stop();
      doneRef.current(mods.join('+'));
    };
    const stop = () => {
      window.removeEventListener('keydown', onKey, true);
      window.removeEventListener('keyup', onUp, true);
      invoke('capture_hotkeys', { on: false });
      stopRef.current = null;
      setRecording(null);
      if (alive.current) setShown(null);
    };
    window.addEventListener('keydown', onKey, true);
    window.addEventListener('keyup', onUp, true);
    stopRef.current = stop;
    setRecording({ stop });
    setShown({ keys: '', text: 'Нажми сочетание… Esc — отмена' });
  };
  return { shown, toggle };
}

/** Клавиши сочетания; щелчок - вписать его текстом в поле */
export function Combo({ keys, shown, input }: { keys: string; shown: Shown; input: RefObject<HTMLInputElement | null> }) {
  const k = shown ? shown.keys : keys, text = shown ? shown.text : keys ? '' : 'Впиши сочетание или запиши его';
  return (
    <div class={'combo' + (shown ? ' rec' : '')} title="Щёлкни, чтобы вписать сочетание текстом"
      onClick={() => { if (!recording() && input.current) { input.current.focus(); input.current.select(); } }}>
      {keyCaps(k).map(c => <kbd>{c}</kbd>)}
      {text && <span class="go">{text}</span>}
    </div>
  );
}

export function RecordButton({ shown, toggle }: { shown: Shown; toggle: () => void }) {
  return (
    <button class={'btn' + (shown ? ' acc' : '')} type="button" title="Нажать сочетание на клавиатуре" onClick={toggle}>
      {shown ? 'Отмена' : <><Icon name="rec" />Записать</>}
    </button>
  );
}
