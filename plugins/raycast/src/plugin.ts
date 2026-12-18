// ================================================ // RAYCAST: КОД ПЛАГИНА
// Любая команда Raycast - его ссылкой (link.ts). До 0.17.0 это было встроенное действие программы; теперь - этот плагин
// (вшит в программу, ставится сам, если Raycast есть или его команды стоят на кнопках). Сам запуск - встроенный шаг
// raycast программы: `open -g` (Raycast не выходит вперёд) и несколько секунд после - журнал Raycast: не выполнил
// ссылку - ошибка в окне. Здесь - то, для чего нужен код:
//   - список команд для формы (lists.commands, API 2: группы, значки, свои поля у команд с аргументами и «В фоне»):
//     расширения из магазина - их package.json в ~/.config/raycast/extensions (разрешение fs.read), встроенные - builtins.ts;
//   - собрать ссылку из полей формы (command, arg_<имя>, background) и запустить её.
// Своё (квиклинки, сниппеты, AI-команды, скрипты) Raycast не отдаёт: их берут ссылкой из Raycast (⇧⌘C) - «Своё значение…».
import { action, definePlugin, sd, SdError, type ItemField, type Option, type Settings } from '@deckling/sdk';
import { RAYCAST } from './builtins';
import { argKey, build, isRaycast, parse, titleOf } from './link';

const ru = sd.lang === 'ru';
const say = (r: string, e: string): string => (ru ? r : e);

interface Arg { name: string; label: string; required: boolean; options: { value: string; label: string }[] }
interface Command {
  link: string;
  title: string;
  group: string;
  sub?: string;
  words?: string;
  icon?: string;          // путь в пакете (встроенные) или файл значка расширения
  args: Arg[];
  background: boolean;    // команда без своего окна (no-view, menu-bar): можно «в фоне»
}

// ---------- встроенные ----------
const BUILTINS: Command[] = RAYCAST.flatMap(([ext, group, icon, words, list]) => list.map(([name, title, args]): Command => ({
  link: `raycast://extensions/raycast/${ext}/${name}`, title, group, words,
  icon: icon === 'raycast' ? 'icon.svg' : `images/${icon}.svg`,
  args: (args || []).map(([n, label, req]) => ({ name: n, label, required: !!req, options: [] })),
  background: false,
})));

const same = (a: string, b: string): boolean => a.toLowerCase() === b.toLowerCase();
const builtin = (base: string): Command | undefined => BUILTINS.find(c => same(c.link, base));

// ---------- из магазина ----------
const extensions = (): string => sd.path.join(sd.paths.home, '.config', 'raycast', 'extensions');
const str = (v: unknown): string => (typeof v === 'string' ? v.trim() : '');

interface Pkg { name?: unknown; title?: unknown; owner?: unknown; author?: unknown; icon?: unknown; commands?: unknown }
interface PkgCommand { name?: unknown; title?: unknown; subtitle?: unknown; mode?: unknown; arguments?: unknown }
interface PkgArg { name?: unknown; placeholder?: unknown; type?: unknown; required?: unknown; data?: unknown }

/** Команды установленных расширений, по названию расширения. Raycast нет или папки нет - пусто */
async function store(): Promise<Command[]> {
  let dirs;
  try {
    dirs = await sd.fs.list(extensions());
  } catch {
    return [];
  }
  const found: { title: string; cmds: Command[] }[] = [];
  for (const d of dirs) {
    if (d.kind !== 'dir') continue;
    const dir = sd.path.join(extensions(), d.name);
    let m: Pkg;
    try {
      m = JSON.parse(await sd.fs.readText(sd.path.join(dir, 'package.json'))) as Pkg;
    } catch {
      continue; // не расширение (служебная папка) или испорченный файл
    }
    // в ссылке - организация, иначе автор: как у самого Raycast
    const name = str(m.name), owner = str(m.owner) || str(m.author);
    if (!name || !owner || !Array.isArray(m.commands)) continue;
    const title = str(m.title) || name;
    const icon = str(m.icon) ? sd.path.join(dir, 'assets', str(m.icon)) : undefined;
    const cmds = (m.commands as PkgCommand[]).flatMap((c): Command[] => {
      const cname = str(c.name);
      if (!cname) return [];
      const sub = str(c.subtitle);
      const mode = str(c.mode) || 'view';
      return [{
        link: `raycast://extensions/${owner}/${name}/${cname}`, title: str(c.title) || cname, group: title,
        sub: sub && sub !== title ? sub : undefined,   // подзаголовок часто повторяет название расширения
        icon, args: Array.isArray(c.arguments) ? (c.arguments as PkgArg[]).flatMap(arg) : [],
        background: mode === 'no-view' || mode === 'menu-bar',
      }];
    });
    if (cmds.length) found.push({ title, cmds });
  }
  found.sort((a, b) => a.title.toLowerCase().localeCompare(b.title.toLowerCase()));
  return found.flatMap(e => e.cmds);
}

function arg(a: PkgArg): Arg[] {
  const name = str(a.name);
  if (!name) return [];
  const options = str(a.type) === 'dropdown' && Array.isArray(a.data)
    ? (a.data as { title?: unknown; value?: unknown }[]).map(o => ({ value: str(o.value), label: str(o.title) || str(o.value) })).filter(o => o.value)
    : [];
  return [{ name, label: str(a.placeholder) || name, required: a.required === true, options }];
}

// для запуска: команда по ссылке. Магазин читается не чаще раза в 30 с (кнопку жмут подряд)
let cache: { at: number; list: Command[] } | undefined;
async function find(base: string): Promise<Command | undefined> {
  const b = builtin(base);
  if (b) return b;
  if (!cache || Date.now() - cache.at > 30_000) cache = { at: Date.now(), list: await store() };
  return cache.list.find(c => same(c.link, base));
}

// ---------- форма ----------
/** Пункт списка: команда с группой и значком; аргументы и «В фоне» - её поля (API 2) */
function option(c: Command): Option {
  const fields: ItemField[] = [];
  for (const a of c.args) {
    const key = argKey(a.name);
    if (!key) continue; // имя не годится в ключ поля - аргумент вписывают в ссылку сами
    fields.push(a.options.length
      ? { key, type: 'select', label: a.label, required: a.required, options: a.options }
      : { key, type: 'text', label: a.label, required: a.required, placeholder: a.label });
  }
  if (c.background) {
    fields.push({ key: 'background', type: 'toggle', label: say('В фоне', 'In the background'),
      hint: say('Без окна Raycast, как его запуск по расписанию. Некоторые расширения в фоне ничего не показывают.',
        'Without the Raycast window, as when it runs on a schedule. Some extensions show nothing in the background.') });
  }
  return { value: c.link, label: c.title, hint: c.sub, group: c.group, icon: c.icon, keywords: c.words, fields: fields.length ? fields : undefined };
}

type Form = Settings & { command?: string; background?: boolean };

export default definePlugin({
  actions: {
    command: action<Form>({
      async run(ctx) {
        const command = String(ctx.settings.command ?? '').trim();
        if (!command) throw new SdError(say('Не выбрана команда Raycast', 'No Raycast command chosen'));
        if (!isRaycast(command)) throw new SdError(say(`Это не ссылка Raycast, нужна raycast://…: ${command}`, `Not a Raycast link (raycast://…): ${command}`));
        const base = parse(command).base;
        const s = ctx.settings;
        const filled = (k: string): boolean => s[k] !== undefined && s[k] !== null && String(s[k]) !== '';
        const extra = Object.keys(s).some(k => k.startsWith('arg_') && filled(k)) || s.background === true;
        // аргументы - те, что у команды есть (поля прошлой выбранной команды окно убирает, но вдруг); своя ссылка - все
        const def = extra ? await find(base) : builtin(base);
        const names = def ? def.args.map(a => a.name) : Object.keys(s).filter(k => k.startsWith('arg_')).map(k => k.slice(4));
        const args: Record<string, string> = {};
        for (const n of names) {
          const k = argKey(n);
          if (k && filled(k)) args[n] = String(s[k]);
        }
        const link = build(command, args, s.background === true && (!def || def.background));
        await sd.do({ type: 'raycast', link, title: def?.title ?? titleOf(command) });
      },
    }),
  },
  lists: {
    // сначала расширения из магазина (по названию), потом встроенные
    async commands() {
      return [...(await store()), ...BUILTINS].map(option);
    },
  },
});
