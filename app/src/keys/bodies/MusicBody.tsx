// ================================================ // ДЕЙСТВИЕ «СВЕТОМУЗЫКА»
// Лента светится в такт звуку компьютера (src-tauri/src/music.rs). Кнопка включает и выключает её; как светиться -
// здесь же: включили другой кнопкой, пока горит, - светится так, как сказала она
import type { MusicMode } from '../../gen/MusicMode';
import type { ActionOf } from '../../lib/actions';
import { status } from '../../state/app';
import { ColorField, Hint, Seg, Slider, Tiles } from '../../ui/controls';

export const MUSIC_STYLES: [MusicMode, string, number[]][] = [
  ['spectrum', 'Спектр', [.7, 1, .45, .8, .3]], ['level', 'Уровень', [1, 1, 1, .18, .18]], ['pulse', 'Пульс', [.85, .85, .85, .85, .85]]];
const STYLE_HINT: Record<MusicMode, string> = {
  spectrum: 'У каждого светодиода своя полоса частот: слева бас, справа верха.',
  level: 'Лента заполняется слева направо по громкости.',
  pulse: 'Вся лента вспыхивает на ударах баса.',
};
const RAINBOW_HINT: Record<MusicMode, string> = {
  spectrum: 'От красного баса до фиолетовых верхов',
  level: 'От зелёного к красному',
  pulse: 'Каждый удар — новым цветом',
};

const upper = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

export function MusicBody({ a, changed }: { a: ActionOf<'music'>; changed: () => void }) {
  const off = a.mode === 'off', problem = status.value.musicProblem;
  return (
    <>
      <Seg opts={[['toggle', 'Вкл/выкл', 'нажал — включилась, нажал ещё раз — выключилась'], ['on', 'Включить'], ['off', 'Выключить']]}
        value={a.mode || 'toggle'} onChange={v => { a.mode = v; changed(); }} />
      {!off && <>
        <Tiles list={MUSIC_STYLES} value={a.style} onChange={v => { a.style = v; changed(); }} />
        <Hint>{STYLE_HINT[a.style]}</Hint>
        <Seg opts={[[1, 'Радуга'], [0, 'Один цвет']]} value={a.rainbow ? 1 : 0} onChange={v => { a.rainbow = !!v; changed(); }} />
        {a.rainbow ? <Hint>{RAINBOW_HINT[a.style]}</Hint> : <ColorField label="Цвет" value={a.color} onInput={v => { a.color = v; changed(); }} />}
        <Slider label="Чувствительность" min={0} max={100} step={5} value={a.gain} fmt={v => v + ' %'} onInput={v => { a.gain = v; changed(); }} />
      </>}
      {problem && <Hint>{upper(problem)}</Hint>}
    </>
  );
}
