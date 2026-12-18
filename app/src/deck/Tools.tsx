// ================================================ // КНОПКИ ВИДА
// Внизу стола: объём или сверху (только на «Кнопках»), камера на место, цвет пластика
import { config } from '../state/app';
import { store } from '../lib/platform';
import { lookAt, lookOpen, tab, viewMode } from '../state/ui';
import { Icon, IconButton } from '../ui/Icon';
import { Seg } from '../ui/controls';
import { deckView, moveCameraSoon, viewErr } from './view';
import './Tools.css';

export function setViewMode(m: '3d' | 'top'): void {
  viewMode.value = m;
  store.set('view', m);
  moveCameraSoon(700);
}

export const toggleLook = (on: boolean): void => { lookOpen.value = on; if (!on) lookAt.value = 'case'; };

export function Tools() {
  if (viewErr.value) return <div class="tools" id="tools" hidden />;
  if (!config.value) return <div class="tools" id="tools" />;
  const keys = tab.value === 'keys', open = lookOpen.value;
  return (
    <div class="tools" id="tools">
      {keys && <Seg opts={[['3d', 'Объём', 'Потяни мышью, чтобы повернуть. Колесо приближает'], ['top', 'Сверху', 'Плоский вид сверху']]} value={viewMode.value} onChange={setViewMode} />}
      <IconButton icon="reset" title="Вернуть камеру на место (двойной щелчок по столу)" onClick={() => deckView.peek()?.resetView()} />
      {keys && <button class={'btn ghost' + (open ? ' on' : '')} aria-expanded={open} onClick={() => toggleLook(!open)}><Icon name="paint" />Цвет пластика</button>}
    </div>
  );
}
