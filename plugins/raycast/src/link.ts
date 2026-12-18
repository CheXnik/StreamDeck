// ================================================ // RAYCAST: ССЫЛКИ КОМАНД
// Команда Raycast - его ссылкой, как «Copy Deeplink» (⇧⌘C): raycast://extensions/<автор>/<расширение>/<команда>,
// аргументы - ?arguments={json}, «в фоне» - &launchType=background (только командам без своего окна: no-view, menu-bar).
// В форме действия ссылка разложена на поля: command - ссылка без аргументов и «в фоне», arg_<имя> - аргументы
// (поля пункта списка, API 2), background - «В фоне». Программа раскладывает так же старые кнопки, когда переносит их
// в плагин (shipped.rs, raycast_settings). Здесь - без sd: эту логику проверяют тесты SDK (sdk/test/plugins.test.ts)

/** Ключ поля аргумента: arg_<имя>. Имя, которое не годится в ключ поля (не буквы, цифры и _), - undefined */
export function argKey(name: string): string | undefined {
  return /^[A-Za-z0-9_]+$/.test(name) && name.length <= 28 ? 'arg_' + name : undefined;
}

export interface Parsed {
  /** ссылка без arguments и launchType (остальные параметры - на месте) */
  base: string;
  args: Record<string, string>;
  background: boolean;
}

/** Ссылка -> основа, аргументы ({имя: значение}) и «в фоне» */
export function parse(link: string): Parsed {
  const s = link.trim(), q = s.indexOf('?');
  const head = q < 0 ? s : s.slice(0, q);
  const keep: string[] = [], args: Record<string, string> = {};
  let background = false;
  for (const pair of (q < 0 ? '' : s.slice(q + 1)).split('&').filter(Boolean)) {
    const eq = pair.indexOf('='), k = eq < 0 ? pair : pair.slice(0, eq), v = eq < 0 ? '' : pair.slice(eq + 1);
    if (k === 'launchType' && v === 'background') { background = true; continue; }
    if (k === 'arguments') {
      try {
        const o: unknown = JSON.parse(decodeURIComponent(v.replace(/\+/g, ' ')));
        if (o && typeof o === 'object' && !Array.isArray(o)) {
          for (const [n, x] of Object.entries(o as Record<string, unknown>)) if (x !== '' && x != null) args[n] = typeof x === 'string' ? x : JSON.stringify(x);
          continue;
        }
      } catch { /* не JSON - оставить в ссылке как было */ }
    }
    keep.push(pair);
  }
  return { base: head + (keep.length ? '?' + keep.join('&') : ''), args, background };
}

/** Собрать ссылку: основа (её свои аргументы - тоже), аргументы поверх (пустые не пишем), «в фоне» */
export function build(command: string, args: Record<string, string>, background: boolean): string {
  const p = parse(command);
  const all = { ...p.args };
  for (const [k, v] of Object.entries(args)) if (v !== '') all[k] = v; else delete all[k];
  const q: string[] = [];
  const [base, rest] = p.base.split(/\?(.*)/s);
  if (rest) q.push(rest);
  if (Object.keys(all).length) q.push('arguments=' + encodeURIComponent(JSON.stringify(all)));
  if (background || p.background) q.push('launchType=background');
  return base + (q.length ? '?' + q.join('&') : '');
}

/** Название по ссылке, когда команды нет в списке: последняя часть пути (left-half -> Left Half) */
export function titleOf(link: string): string {
  let last = parse(link).base.replace(/\?.*$/s, '').replace(/^[a-z.-]+:\/\//i, '').split('/').filter(Boolean).pop() || '';
  try { last = decodeURIComponent(last); } catch { /* битая %-последовательность - как есть */ }
  return last.replace(/([a-z0-9])([A-Z])/g, '$1 $2').split(/[-_\s]+/).filter(Boolean).map(w => w[0]!.toUpperCase() + w.slice(1)).join(' ');
}

/** Ссылка Raycast? Схемы, которые Raycast регистрирует в системе; «Copy Deeplink» даёт raycast:// */
export const isRaycast = (link: string): boolean => /^(raycast|raycast-x|com\.raycast|com\.raycast-x):\/\//i.test(link.trim());
