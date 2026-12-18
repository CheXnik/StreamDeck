// ================================================ // ПОЛЕ ДЛЯ КОМАНД, ССЫЛОК, СОЧЕТАНИЙ
// Без автозамены macOS, кавычки - прямые: macOS сама меняет "кавычки" на “типографские”, и в команде `say “привет"`
// оболочка падает. Выпрямляем на лету, курсор остаётся на месте
import type { RefObject } from 'preact';
import { hasCurlyQuotes, straightQuotes } from '../lib/format';

/** Без автозамены macOS: атрибутом, а не свойством - у свойства autocorrect в Chromium логическое значение, 'off' стало бы true */
export const noAutocorrect = (el: HTMLInputElement | null): void => { el?.setAttribute('autocorrect', 'off'); };

/** Выпрямить кавычки в поле, не сдвинув курсор */
export function straighten(inp: HTMLInputElement): void {
  if (!hasCurlyQuotes(inp.value)) return;
  const pos = inp.selectionStart;
  inp.value = straightQuotes(inp.value);
  inp.setSelectionRange(pos, pos);
}

interface Props { value: string; placeholder: string; label: string; onValue: (v: string) => void; onChange?: () => void; inputRef?: RefObject<HTMLInputElement | null> }

export function CodeInput({ value, placeholder, label, onValue, onChange, inputRef }: Props) {
  return (
    <input type="text" value={value} placeholder={placeholder} autocomplete="off" aria-label={label} autocapitalize="off"
      ref={el => { noAutocorrect(el); if (inputRef) inputRef.current = el; }}
      onInput={e => { straighten(e.currentTarget); onValue(e.currentTarget.value); }} onChange={onChange} />
  );
}
