// ================================================ // «ПЛАТА» → «ОФОРМЛЕНИЕ»
// Насколько прозрачны панели и насколько размыто то, что за окном. Только у этого окна (localStorage), на плату не влияет
import { MAC } from '../../lib/platform';
import { BLUR_DEF, blurNative, blurPx, glassMode, see, SEE_DEF, setBlur, setSee } from '../../state/glass';
import { Icon } from '../../ui/Icon';
import { Slider } from '../../ui/controls';
import type { SectionBody } from '../grouped';

export function secUi(): SectionBody {
  if (!glassMode.value) return ['Как выглядит само окно.',
    <div class="note"><h2>Окно сейчас не прозрачное</h2>
      {/* программа сообщает glass: 'native', когда окно прозрачное (tauri.conf.json: transparent), - только на macOS */}
      {MAC ? 'Поэтому панели сплошные: эта сборка программы сделана без прозрачного окна.'
        : 'Поэтому панели сплошные. Стекло, сквозь которое видно обои и окна позади, пока есть только на macOS.'}</div>];
  const same = see.value === SEE_DEF && blurPx.value === BLUR_DEF;
  const noBlur = blurNative.value === false;           // эта сборка программы не умеет менять размытие
  return ['Сквозь шапку и боковые панели видно то, что за окном: обои или другие окна, размытые. Хранится только здесь, на плату и её настройки не влияет.',
    <Slider label="Прозрачность панелей" min={0} max={100} step={5} value={see.value} fmt={v => !v ? 'сплошные' : v === 100 ? 'без подложки' : v + ' %'} onInput={setSee} />,
    <Slider label="Размытие" min={0} max={60} step={2} value={blurPx.value} fmt={v => v ? v + ' px' : 'нет'} onInput={setBlur} disabled={noBlur} />,
    <p class="hint">Прозрачность: влево до упора — тёмная подложка панелей совсем непрозрачная, вправо до упора — её нет вовсе. Размытие: насколько расплываются обои и окна за панелями; 0 — видно чётко.</p>,
    noBlur && <p class="hint">Эта сборка программы не умеет менять размытие — за панелями размывает сама macOS, как обычно. Чтобы ползунок заработал, в программу нужна команда set_blur.</p>,
    <p class="hint">Меньше прозрачности или больше размытия — текст спокойнее читается на пёстрых обоях. 3D рисуется лишь между панелями, поэтому видеокарте всё это ничего не стоит.</p>,
    glassMode.value === 'demo' && <p class="hint">В демо за окном — нарисованные обои для примера: настоящие страница из браузера не видит.</p>,
    <div class="btns"><button class="btn" disabled={same} onClick={() => { setSee(SEE_DEF); setBlur(BLUR_DEF); }}><Icon name="reset" />Как было</button></div>];
}
