// ================================================ // «ПЛАТА», СЛЕВА: РАЗДЕЛЫ
// Поиск разделов - по названию и словам, которыми о нём спрашивают; заголовок группы - только если в ней что-то осталось.
// Рисует содержимое #devNav (секцию рисует App)
import { openSection } from '../state/nav';
import { navQ, section } from '../state/ui';
import { Icon } from '../ui/Icon';
import { SECTIONS } from './sections';
import { sectionValue } from './values';

export function BoardNav() {
  const cur = section.value, q = navQ.value;
  const w = q.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const shown = SECTIONS.map(s => w.every(x => (s.name + ' ' + s.words + ' ' + (s.group || '')).toLowerCase().includes(x)));
  // группа видна, если в ней видна хоть одна кнопка: от её заголовка до следующего
  const groupShown = (i: number) => { for (let j = i; j < SECTIONS.length && (j === i || !SECTIONS[j]!.group); j++) if (shown[j]) return true; return false; };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === 'Escape' && navQ.value) { e.preventDefault(); e.stopPropagation(); navQ.value = ''; }
    if (e.key === 'Enter') document.querySelector<HTMLButtonElement>('#devNav .nav button:not([hidden])')?.click();
  };
  return (
    <>
      <div class="navfind">
        <Icon name="search" />
        <input type="search" placeholder="Поиск" aria-label="Найти раздел" value={q}
          onInput={e => { navQ.value = e.currentTarget.value; }} onKeyDown={onKey} />
      </div>
      <div class="scroll nav">
        {SECTIONS.map((s, i) => [
          s.group && <h3 data-g={s.group} hidden={!groupShown(i)}>{s.group}</h3>,
          <button class={s.id === cur ? 'on' : ''} aria-current={s.id === cur ? 'true' : 'false'} data-id={s.id} hidden={!shown[i]} onClick={() => openSection(s.id)}>
            <span class="bdg" style={'--b1:' + s.badge[0] + ';--b2:' + s.badge[1]}><Icon name={s.icon} /></span>
            <span>{s.name}</span>
            <span class="val" data-v={s.id}>{sectionValue(s.id)}</span>
          </button>,
        ])}
        {!shown.some(Boolean) && <p class="none hint">Нет такого раздела</p>}
      </div>
    </>
  );
}
