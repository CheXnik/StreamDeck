// ================================================ // ЧИСЛА, СЛОВА, ВРЕМЯ
// Мелочи для текстов окна: без DOM и состояния, проверяются тестами (format.test.ts)

/** Обрезать до n знаков с «…»; пусто - «…» */
export const short = (s: string | null | undefined, n: number): string => !s ? '…' : s.length > n ? s.slice(0, n - 1) + '…' : s;

/** Глубокая копия данных из JSON (настройки, действия) */
export const clone = <T>(o: T): T => JSON.parse(JSON.stringify(o));

/** «1 кнопка», «2 кнопки», «5 кнопок» */
export const num = (n: number, one: string, few: string, many: string): string =>
  n + ' ' + (n % 10 === 1 && n % 100 !== 11 ? one : n % 10 >= 2 && n % 10 <= 4 && (n % 100 < 12 || n % 100 > 14) ? few : many);

export const two = (n: number): string => String(n).padStart(2, '0');

/** 14:05:09 - по-местному */
export const fmtTime = (ms: number): string => { const d = new Date(ms); return two(d.getHours()) + ':' + two(d.getMinutes()) + ':' + two(d.getSeconds()); };

/** 2026-12-18 14:05:09 - для файла и буфера обмена */
export const fullStamp = (ms: number): string => { const d = new Date(ms); return d.getFullYear() + '-' + two(d.getMonth() + 1) + '-' + two(d.getDate()) + ' ' + fmtTime(ms); };

/** 45 с, 2 мин, 2 мин 30 с */
export const fmtSec = (v: number): string => v < 60 ? v + ' с' : Math.floor(v / 60) + ' мин' + (v % 60 ? ' ' + v % 60 + ' с' : '');

/** Тёмный ли цвет #rrggbb: на нём - белый текст */
export const isDark = (c: string): boolean => { const v = parseInt(c.slice(1), 16); return (v >> 16) * .3 + (v >> 8 & 255) * .59 + (v & 255) * .11 < 140; };

/** macOS сама меняет "кавычки" на “типографские”: в команде `say “привет"` оболочка падает. То же делает Rust (straight_quotes) */
export const straightQuotes = (s: string): string => s.replace(/[“”„«»]/g, '"').replace(/[‘’‚]/g, "'");
export const hasCurlyQuotes = (s: string): boolean => /[“”„«»‘’‚]/.test(s);
