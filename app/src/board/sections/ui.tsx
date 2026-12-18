// ================================================ // «ПЛАТА» → «ОФОРМЛЕНИЕ»
// Насколько прозрачны панели и насколько размыто то, что за окном. Только у этого окна (localStorage), на плату не влияет
import { MAC } from '../../lib/platform';
import { invoke } from '../../api/tauri';
import { BLUR_DEF, blurNative, blurPx, glassMode, glassOff, see, SEE_DEF, setBlur, setSee } from '../../state/glass';
import { Icon } from '../../ui/Icon';
import { Slider } from '../../ui/controls';
import type { SectionBody } from '../grouped';

export function secUi(): SectionBody {
  if (glassOff.value) return ['Как выглядит само окно.',
    <div class="note"><h2>Прозрачность выключена в Windows</h2>
      {'Поэтому панели сплошные: пока «Эффекты прозрачности» выключены, Windows не показывает программам, что за их окном. ' +
        'Включи их — и шапка с панелями сразу станут стеклом, а здесь появятся ползунки прозрачности и размытия.'}
      <div class="btns"><button class="btn" onClick={() => void invoke('open_transparency_settings')}>Открыть настройки Windows</button></div></div>];
  if (!glassMode.value) return ['Как выглядит само окно.',
    <div class="note"><h2>Окно сейчас не прозрачное</h2>
      {/* программа сообщает glass: 'native', когда окно прозрачное (tauri.conf.json: transparent): macOS и Windows 11 */}
      {MAC ? 'Поэтому панели сплошные: эта сборка программы сделана без прозрачного окна.'
        : 'Поэтому панели сплошные. Стекло, сквозь которое видно обои и окна позади, есть на macOS и Windows 11.'}</div>];
  const same = see.value === SEE_DEF && blurPx.value === BLUR_DEF;
  const noBlur = blurNative.value === false;           // эта сборка программы не умеет менять размытие
  // Windows размывает не слабее 30 px экрана (glass_win.rs, BUILT_IN): меньшие значения выглядели бы одинаково, поэтому
  // после «нет» ползунок сразу идёт с них. Крайнее левое деление, на шаг ниже самого слабого, - «нет»
  const weak = !MAC && glassMode.value === 'native' ? 2 * Math.ceil(15 / devicePixelRatio) : 2, none = weak - 2;
  return ['Сквозь шапку и боковые панели видно то, что за окном: обои или другие окна, размытые. Хранится только здесь, на плату и её настройки не влияет.',
    <Slider label="Прозрачность панелей" min={0} max={100} step={5} value={see.value} fmt={v => !v ? 'сплошные' : v === 100 ? 'без подложки' : v + ' %'} onInput={setSee} />,
    <Slider label="Размытие" min={none} max={60} step={2} value={blurPx.value ? Math.max(weak, blurPx.value) : none}
      fmt={v => v > none ? v + ' px' : 'нет'} onInput={v => setBlur(v > none ? v : 0)} disabled={noBlur} />,
    <p class="hint">Прозрачность: влево до упора — тёмная подложка панелей совсем непрозрачная, вправо до упора — её нет вовсе. Размытие: насколько расплываются обои и окна за панелями; «нет» — видно чётко.</p>,
    noBlur && <p class="hint">{MAC ? 'Эта сборка программы не умеет менять размытие — за панелями размывает сама macOS, как обычно. Чтобы ползунок заработал, в программу нужна команда set_blur.'
      : 'Windows не дала размыть то, что за окном, — видно как есть. Почему — в техническом журнале программы.'}</p>,
    <p class="hint">Меньше прозрачности или больше размытия — текст спокойнее читается на пёстрых обоях. {MAC ? '3D рисуется лишь между панелями, поэтому видеокарте всё это ничего не стоит.'
      : 'Видеокарту размытие занимает, только когда под окном что-то движется, и совсем немного.'}</p>,
    glassMode.value === 'demo' && <p class="hint">В демо за окном — нарисованные обои для примера: настоящие страница из браузера не видит.</p>,
    <div class="btns"><button class="btn" disabled={same} onClick={() => { setSee(SEE_DEF); setBlur(BLUR_DEF); }}><Icon name="reset" />Как было</button></div>];
}
