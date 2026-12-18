// ================================================ // ДАТЫ В ФОРМАТЕ MOMENT.JS
// Obsidian называет ежедневные заметки по формату moment.js («YYYY-MM-DD», «YYYY/MM/DD dddd»…) и подставляет даты
// в шаблоны так же. moment в плагин не тащим: здесь его токены, которые встречаются в настройках Obsidian.
// Названия месяцев и дней - английские, как у moment по умолчанию (Obsidian на другом языке пишет их на своём:
// тогда имя файла не совпадёт - лучше формат из цифр).
const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];
const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];

const pad = (n: number, w = 2): string => String(n).padStart(w, '0');

/** 1st, 2nd, 3rd, 4th, 11th… */
function ordinal(n: number): string {
  const t = n % 100;
  if (t >= 11 && t <= 13) return n + 'th';
  return n + (['th', 'st', 'nd', 'rd'][n % 10] ?? 'th');
}

/** Неделя и год по ISO 8601: неделя с понедельника, первая - та, где первый четверг года */
function isoWeek(d: Date): { week: number; year: number } {
  const t = new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()));
  const day = t.getUTCDay() || 7;
  t.setUTCDate(t.getUTCDate() + 4 - day);
  const start = Date.UTC(t.getUTCFullYear(), 0, 1);
  return { week: Math.ceil(((t.getTime() - start) / 86400000 + 1) / 7), year: t.getUTCFullYear() };
}

function dayOfYear(d: Date): number {
  return Math.round((Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()) - Date.UTC(d.getFullYear(), 0, 1)) / 86400000) + 1;
}

const TOKENS = /\[([^\]]*)]|YYYY|YY|Q|MMMM|MMM|MM|M|DDDD|DDD|Do|DD|D|dddd|ddd|dd|d|E|GGGG|gggg|WW|W|ww|w|HH|H|hh|h|kk|k|mm|m|ss|s|A|a|X|x/g;

/** Дата по формату moment.js */
export function format(d: Date, fmt: string): string {
  const h12 = d.getHours() % 12 || 12;
  return fmt.replace(TOKENS, (tok, literal: string | undefined) => {
    if (literal !== undefined) return literal;
    switch (tok) {
      case 'YYYY': return String(d.getFullYear());
      case 'YY': return pad(d.getFullYear() % 100);
      case 'Q': return String(Math.floor(d.getMonth() / 3) + 1);
      case 'MMMM': return MONTHS[d.getMonth()]!;
      case 'MMM': return MONTHS[d.getMonth()]!.slice(0, 3);
      case 'MM': return pad(d.getMonth() + 1);
      case 'M': return String(d.getMonth() + 1);
      case 'DDDD': return pad(dayOfYear(d), 3);
      case 'DDD': return String(dayOfYear(d));
      case 'Do': return ordinal(d.getDate());
      case 'DD': return pad(d.getDate());
      case 'D': return String(d.getDate());
      case 'dddd': return DAYS[d.getDay()]!;
      case 'ddd': return DAYS[d.getDay()]!.slice(0, 3);
      case 'dd': return DAYS[d.getDay()]!.slice(0, 2);
      case 'd': return String(d.getDay());
      case 'E': return String(d.getDay() || 7);
      case 'GGGG': case 'gggg': return String(isoWeek(d).year);
      case 'WW': case 'ww': return pad(isoWeek(d).week);
      case 'W': case 'w': return String(isoWeek(d).week);
      case 'HH': return pad(d.getHours());
      case 'H': return String(d.getHours());
      case 'hh': return pad(h12);
      case 'h': return String(h12);
      case 'kk': return pad(d.getHours() || 24);
      case 'k': return String(d.getHours() || 24);
      case 'mm': return pad(d.getMinutes());
      case 'm': return String(d.getMinutes());
      case 'ss': return pad(d.getSeconds());
      case 's': return String(d.getSeconds());
      case 'A': return d.getHours() < 12 ? 'AM' : 'PM';
      case 'a': return d.getHours() < 12 ? 'am' : 'pm';
      case 'X': return String(Math.floor(d.getTime() / 1000));
      case 'x': return String(d.getTime());
    }
    return tok;
  });
}
