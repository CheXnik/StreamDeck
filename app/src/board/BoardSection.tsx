// ================================================ // «ПЛАТА», СПРАВА: ОТКРЫТЫЙ РАЗДЕЛ
// Заголовок, подсказка под ним, содержимое группами строк (grouped). Рисует содержимое #dev (секцию рисует App).
// Сменили раздел - прокрутка с начала; тот же раздел перерисовался - прокрутка на месте
import { useEffect } from 'preact/hooks';
import { section } from '../state/ui';
import { grouped, type SectionBody } from './grouped';
import { sectionMeta, SECTIONS } from './sections';
import { secApp } from './sections/app';
import { secBt } from './sections/bt';
import { secColor } from './sections/color';
import { secFw } from './sections/fw';
import { secFx } from './sections/fx';
import { secKeys } from './sections/keys';
import { secLink } from './sections/link';
import { secShots } from './sections/shots';
import { secSleep } from './sections/sleep';
import { secStrip } from './sections/strip';
import { secUi } from './sections/ui';

const BODY: Record<string, () => SectionBody> = {
  link: secLink, bt: secBt, fw: secFw, sleep: secSleep, keys: secKeys,
  strip: secStrip, fx: secFx, color: secColor, shots: secShots, ui: secUi, app: secApp,
};

export function BoardSection() {
  const known = !!sectionMeta(section.value);
  // раздела нет (сохранён в прошлой версии) - первый
  useEffect(() => { if (!known) section.value = 'link'; }, [known]);
  const cur = sectionMeta(section.value) || SECTIONS[0]!;
  const [intro, ...body] = BODY[cur.id]!();
  return (
    <div class="scroll" key={cur.id}>
      <div class="sec">
        <header><h1>{cur.name}</h1>{intro && <p class="hint">{intro}</p>}</header>
        {grouped(body)}
      </div>
    </div>
  );
}
