// ================================================ // ДЕЙСТВИЕ «RAYCAST»
// Любая команда Raycast - его ссылкой. Выбрать из списка (встроенные и расширения из магазина) или вставить свою
// ссылку (Copy Deeplink, ⇧⌘C). У команд с аргументами - поля, у команд без своего окна - «В фоне»
import type { ActionOf } from '../../lib/actions';
import { MAC } from '../../lib/platform';
import { rcFind, rcLink, rcParse, rcTitle, type RaycastItem } from '../../lib/raycast';
import { rcCatalog, raycastItems } from '../../state/catalogs';
import { Field, Hint, More, Select, Toggle } from '../../ui/controls';
import { Icon } from '../../ui/Icon';
import { AppImg, hasAppImg } from '../../ui/Pad';
import { noAutocorrect, straighten } from '../CodeInput';
import { rcClose, rcIsOpen, rcOpen, rcQuery, rcShow } from '../raycastState';
import { RaycastPicker } from './RaycastPicker';

export function RaycastBody({ a, changed }: { a: ActionOf<'raycast'>; changed: () => void }) {
  const cat = rcCatalog(), items = raycastItems(), cur = rcFind(a.link, items), p = rcParse(a.link);
  const open = rcIsOpen(a);
  // выбрали из списка - ссылка заново, без аргументов
  const pick = (it: RaycastItem) => { a.link = it.link; a.title = it.title; rcOpen.value = null; rcQuery.value = ''; changed(); };
  const face = cur && cur.img ? <img src={cur.img} alt="" /> : (!cur || cur.icon === 'raycast') && hasAppImg('raycast') ? <AppImg type="raycast" /> : <Icon name={cur ? cur.icon : 'raycast'} />;
  const setArg = (name: string, v: string) => {
    const now = rcParse(a.link);
    a.link = rcLink(a.link, Object.assign({}, now.args, { [name]: v }), now.background);
    changed();
  };
  const bg = cur && cur.store && (cur.mode === 'no-view' || cur.mode === 'menu-bar');
  return (
    <>
      {!cat.installed && <Hint>Raycast не найден в «Программах»: кнопка сработает, когда он будет установлен (raycast.com).</Hint>}
      {cat.err && <Hint>{'Список расширений Raycast не получить: ' + cat.err}</Hint>}
      <Field label="Команда">
        <button type="button" class={'rccur' + (open ? ' on' : '')} aria-expanded={open}
          onClick={() => { if (open) rcClose(a); else rcShow(a); }}>
          <span class="rci">{face}</span>
          <span><b>{a.title || 'Выбрать команду'}</b><small>{cur ? cur.group + (cur.sub ? ' · ' + cur.sub : '') : a.link ? 'своя ссылка' : 'из списка или своей ссылкой'}</small></span>
          <Icon name="down" />
        </button>
      </Field>
      {open && <RaycastPicker a={a} link={a.link} pick={pick} />}
      {cur && cur.args.map(g => {
        const val = p.args[g.name] == null ? '' : String(p.args[g.name]);
        const ctl = g.type === 'dropdown' && g.options.length
          ? <Select opts={[['', '—'], ...g.options.map(([t, v]): [string, string] => [v, t || v])]} value={val} onChange={v => setArg(g.name, v)} />
          : <input type="text" value={val} placeholder={g.placeholder || g.name} autocomplete="off" aria-label={g.placeholder || g.name}
            onInput={e => { straighten(e.currentTarget); setArg(g.name, e.currentTarget.value); }} />;
        return <Field label={(g.placeholder || g.name) + (g.required ? '' : ' (можно пусто)')}>{ctl}</Field>;
      })}
      {bg && <Toggle label="В фоне" hint="Без окна Raycast, как его запуск по расписанию. Некоторые расширения в фоне ничего не показывают."
        value={p.background} onChange={v => { a.link = rcLink(a.link, rcParse(a.link).args, v); changed(); }} />}
      {/* ссылка - главное: из «Copy Deeplink» сюда вставляют любую команду. Название - по ней же */}
      <Field label="Ссылка" hint="Любая команда Raycast — свой скрипт, квиклинк, AI-команда: выдели её в Raycast, нажми ⇧⌘C (Copy Deeplink) и вставь сюда.">
        <input type="text" value={a.link || ''} placeholder="raycast://extensions/…" autocomplete="off" aria-label="Ссылка Raycast" autocapitalize="off" ref={noAutocorrect}
          onInput={e => { straighten(e.currentTarget); a.link = e.currentTarget.value.trim(); a.title = a.link ? rcTitle(a.link, items) : ''; changed(); }}
          onChange={() => changed()} />
      </Field>
      <Hint>В первый раз Raycast спросит, можно ли запускать команду извне, — нажми «Always Run Command». Дальше без вопросов.</Hint>
      <More title="Что ещё знать" texts={[
        MAC && 'Если Raycast команду не выполнит (расширение удалено, опечатка в ссылке), программа увидит это в его журнале и покажет ошибку.',
        'Расширения из магазина программа находит сама: поставил новое — открой список и нажми ↻. ' + (MAC ? 'Встроенные команды в списке — из Raycast 2.18.' : ''),
        'Кроме команд, Raycast понимает и другие ссылки, их тоже можно вписать: raycast://confetti, raycast://focus/toggle, raycast://ai-chat/add-text?text=Привет.',
      ]} />
    </>
  );
}
