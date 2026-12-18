// ================================================ // OBSIDIAN: КОД ПЛАГИНА
// Открыть, создать, дописать, искать - шаблоны со ссылками obsidian:// в manifest.json. Здесь - то, для чего нужен код:
//   - список хранилищ для полей «Хранилище»: из настроек самого Obsidian (obsidian.json; разрешение fs.read на него);
//   - «Дописать в ежедневную заметку» - прямо в файл: Obsidian не нужен открытым и не выходит вперёд (решение 0.15.0;
//     ссылка obsidian://daily умеет то же, но открывает Obsidian). Папку, формат имени и шаблон новой заметки плагин
//     берёт из настроек «Ежедневных заметок» хранилища; папку хранилища человек выбирает в форме - это и есть
//     разрешение писать в неё.
import { action, definePlugin, sd, SdError, type Option } from '@deckling/sdk';
import { format } from './moment';

const ru = sd.lang === 'ru';
const say = (r: string, e: string): string => (ru ? r : e);
const { join } = sd.path;

// ---------- хранилища ----------
type Vault = { path: string; ts?: number; open?: boolean };

async function vaults(): Promise<Option[]> {
  const file = join(sd.paths.appData, 'obsidian', 'obsidian.json');
  let conf: { vaults?: Record<string, Vault> };
  try {
    conf = JSON.parse(await sd.fs.readText(file)) as typeof conf;
  } catch (e) {
    if (e instanceof SdError && e.code === 'not-found') {
      throw new SdError(say('Obsidian не найден на этом компьютере — впиши название хранилища сам', 'Obsidian is not found here: type the vault name yourself'));
    }
    throw e;
  }
  // недавно открытые - сверху, как в списке хранилищ самого Obsidian
  return Object.values(conf.vaults ?? {})
    .sort((a, b) => (b.ts ?? 0) - (a.ts ?? 0))
    .map(v => ({ value: sd.path.basename(v.path), label: sd.path.basename(v.path), hint: v.path }));
}

// ---------- ежедневная заметка ----------
async function readJson<T>(file: string): Promise<T | undefined> {
  if (!(await sd.fs.stat(file))) return undefined;
  try {
    return JSON.parse(await sd.fs.readText(file)) as T;
  } catch {
    return undefined; // испорченные настройки - как будто их нет
  }
}

/** {{date}}, {{time}}, {{title}} и {{date:ФОРМАТ}} - как подставляет core-плагин Templates */
function expand(text: string, now: Date, formats: { date: string; time: string }, title: string): string {
  return text.replace(/{{\s*(date|time|title)(?::([^}]*))?\s*}}/gi, (_, what: string, fmt?: string) => {
    const w = what.toLowerCase();
    if (w === 'title') return title;
    return format(now, fmt?.trim() || (w === 'date' ? formats.date : formats.time));
  });
}

/** Вставить строку в конец раздела с этим заголовком; заголовка нет - добавить его в конец заметки */
export function underHeading(body: string, line: string, heading: string): string {
  const lines = body.split('\n');
  const want = heading.trim().replace(/^#+\s*/, '').toLowerCase();
  const at = lines.findIndex(l => /^#{1,6}\s/.test(l) && l.replace(/^#+\s*/, '').trim().toLowerCase() === want);
  if (at < 0) {
    const base = body === '' || body.endsWith('\n') ? body : body + '\n';
    return `${base}${base.trim() ? '\n' : ''}## ${heading.trim().replace(/^#+\s*/, '')}\n${line}\n`;
  }
  const level = /^#+/.exec(lines[at]!)![0].length;
  let end = lines.findIndex((l, i) => i > at && new RegExp(`^#{1,${level}}\\s`).test(l));
  if (end < 0) end = lines.length;
  while (end - 1 > at && lines[end - 1]!.trim() === '') end--; // пустые строки в конце раздела - после вставленной
  lines.splice(end, 0, line);
  return lines.join('\n');
}

type Daily = { folder: string; text: string; heading?: string };

async function addToDaily(s: Daily): Promise<void> {
  const vault = s.folder;
  const now = new Date();
  const daily = (await readJson<{ folder?: string; format?: string; template?: string }>(join(vault, '.obsidian', 'daily-notes.json'))) ?? {};
  const tpl = (await readJson<{ dateFormat?: string; timeFormat?: string }>(join(vault, '.obsidian', 'templates.json'))) ?? {};
  const formats = { date: tpl.dateFormat || 'YYYY-MM-DD', time: tpl.timeFormat || 'HH:mm' };
  const name = format(now, daily.format || 'YYYY-MM-DD');
  const note = join(vault, ...(daily.folder?.trim() ? [daily.folder.trim()] : []), `${name}.md`);
  const title = sd.path.basename(name);
  const line = expand(s.text ?? '', now, { date: 'YYYY-MM-DD', time: 'HH:mm' }, title);
  if (!line.trim()) throw new SdError(say('Нечего дописывать: поле «Текст» пустое', 'Nothing to add: the text is empty'));

  const exists = await sd.fs.stat(note);
  // заметки ещё нет - как Obsidian: из шаблона ежедневных заметок, если он задан
  let body = '';
  if (!exists && daily.template?.trim()) {
    const t = daily.template.trim();
    const file = join(vault, t.endsWith('.md') ? t : `${t}.md`);
    if (await sd.fs.stat(file)) body = expand(await sd.fs.readText(file), now, formats, title);
    else sd.log.warn(`шаблона ежедневной заметки нет: ${file}`);
  }
  if (exists && !s.heading?.trim()) {
    // просто в конец: дописать, не переписывая файл (Obsidian мог как раз его сохранять)
    const old = await sd.fs.readText(note);
    await sd.fs.appendText(note, (old === '' || old.endsWith('\n') ? '' : '\n') + line + '\n');
    return;
  }
  if (exists) body = await sd.fs.readText(note);
  const next = s.heading?.trim()
    ? underHeading(body, line, s.heading)
    : `${body}${body === '' || body.endsWith('\n') ? '' : '\n'}${line}\n`;
  await sd.fs.writeText(note, next);
}

export default definePlugin({
  actions: {
    daily: action<Daily>({ run: ctx => addToDaily(ctx.settings) }),
  },
  lists: { vaults },
});
