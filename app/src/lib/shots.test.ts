import { describe, expect, it } from 'vitest';
import { shotName } from './shots';

describe('shotName', () => {
  const d = new Date(2026, 11, 18, 9, 5, 7);
  it('подставляет дату, время и номер монитора, как программа', () => {
    expect(shotName('Скриншот %Y-%m-%d в %H.%M.%S (%N)', 2, d)).toBe('Скриншот 2026-12-18 в 09.05.07 (2).png');
  });
  it('убирает запрещённые в имени файла знаки и точки в конце', () => {
    expect(shotName('a/b:c?. ', 1, d)).toBe('a-b-c-.png');
    expect(shotName('', 1, d)).toBe('Скриншот.png');
    expect(shotName('100%%', 1, d)).toBe('100%.png');
  });
});
