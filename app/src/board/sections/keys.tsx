// ================================================ // «ПЛАТА» → «КНОПКИ»
// Через сколько нажатие становится удержанием и какая кнопка листает страницы прямо на плате (одна на все страницы)
import { C } from '../../state/app';
import { setMenuKey } from '../../state/nav';
import { Field, Slider } from '../../ui/controls';
import { Pad } from '../../ui/Pad';
import { devSet } from '../devSet';
import type { SectionBody } from '../grouped';

export function secKeys(): SectionBody {
  const d = C().device;
  return ['Как плата понимает нажатия. Действует на всех страницах.',
    <Slider label="Удержание начинается через" min={100} max={2000} step={50} value={d.holdMs} fmt={v => v + ' мс'} onInput={v => devSet({ holdMs: v })} />,
    <hr />,
    <Field label="Кнопка меню" hint={d.menuKey ? 'Кнопка ' + d.menuKey + ' листает страницы прямо на плате: нажать — следующая, удержать — первая. Щёлкни её ещё раз, чтобы освободить.'
      : 'Не назначена: все 6 кнопок свободны, страницы листай действием «Страница». Щёлкни кнопку, чтобы сделать её кнопкой меню.'}>
      <Pad on={d.menuKey} pick={k => setMenuKey(C().device.menuKey === k ? 0 : k)} />
    </Field>];
}
