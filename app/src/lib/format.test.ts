import { describe, expect, it } from 'vitest';
import { fmtSec, isDark, num, short, straightQuotes } from './format';

describe('format', () => {
  it('склоняет числа по-русски', () => {
    expect(num(1, 'кнопка', 'кнопки', 'кнопок')).toBe('1 кнопка');
    expect(num(3, 'кнопка', 'кнопки', 'кнопок')).toBe('3 кнопки');
    expect(num(5, 'кнопка', 'кнопки', 'кнопок')).toBe('5 кнопок');
    expect(num(11, 'кнопка', 'кнопки', 'кнопок')).toBe('11 кнопок');
    expect(num(21, 'кнопка', 'кнопки', 'кнопок')).toBe('21 кнопка');
    expect(num(14, 'кнопка', 'кнопки', 'кнопок')).toBe('14 кнопок');
  });
  it('обрезает с многоточием', () => {
    expect(short('', 5)).toBe('…');
    expect(short('абв', 5)).toBe('абв');
    expect(short('абвгдеж', 5)).toBe('абвг…');
  });
  it('время сна - секундами и минутами', () => {
    expect(fmtSec(45)).toBe('45 с');
    expect(fmtSec(120)).toBe('2 мин');
    expect(fmtSec(150)).toBe('2 мин 30 с');
  });
  it('светлый и тёмный пластик', () => {
    expect(isDark('#1c1f24')).toBe(true);
    expect(isDark('#ecebe6')).toBe(false);
  });
  it('выпрямляет кавычки, которые подставляет macOS', () => {
    expect(straightQuotes('say “привет” ‘a’')).toBe('say "привет" \'a\'');
  });
});
