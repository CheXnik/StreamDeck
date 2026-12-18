// ================================================ // СТОЛ С МОДЕЛЬЮ
// Холст 3D-вида кладёт в #stage loadView (view.ts) - один раз за запуск: Preact его не трогает.
// Пока модель грузится - снимок прошлого раза или текст; 3D не загрузился - кнопки плоской сеткой (Flat)
import { config } from '../state/app';
import { pickKey } from '../state/nav';
import { Icon } from '../ui/Icon';
import { pageFaces } from './keyInfo';
import { viewErr, waiting } from './view';
import './Stage.css';

export function Stage() {
  const w = waiting.value;
  return (
    <div class="stage" id="stage">
      {w && (w.shot
        ? <div class="view3d shot" id="wait" style={{ '--shot': 'url("' + w.shot + '")' }} />
        : <div class="wait" id="wait">{w.text}</div>)}
    </div>
  );
}

/** 3D не получился - плоская сетка, как на корпусе: [1][2][3] / [4][5][6] */
export function Flat() {
  if (!viewErr.value || !config.value) return <div id="flat" hidden />;
  return (
    <div id="flat" class="flat">
      {pageFaces().map(s => (
        <button class={(s.selected ? 'on ' : '') + (s.down ? 'down ' : '') + (s.held ? 'held' : '')} onClick={() => pickKey(s.n)}>
          <em>{s.n}</em>
          {s.glyph ? <b>{s.glyph}</b> : s.img ? <img class="appimg" src={s.img.src} alt="" /> : s.icon ? <Icon name={s.iconName!} /> : <Icon name="plus" />}
          {s.title}
        </button>
      ))}
    </div>
  );
}
