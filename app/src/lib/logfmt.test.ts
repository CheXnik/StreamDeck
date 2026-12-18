import { describe, expect, it } from 'vitest';
import { boardLine, isBad, isPress, logText, pressLine } from './logfmt';

describe('logfmt', () => {
  it('строка нажатия: кнопка, страница, когда и что', () => {
    expect(pressLine('Кнопка 2 · Медиа: нажатие → пауза')).toEqual({ key: 2, page: 'Медиа', when: 'нажатие', what: ['пауза'] });
    expect(pressLine('Плата на связи')).toBeNull();
    expect(isPress({ at: 0, level: 'info', text: 'Кнопка 1 · x: y' })).toBe(true);
    expect(isBad({ at: 0, level: 'warn', text: '' })).toBe(true);
  });
  it('строка журнала платы: время отдельно, уровень - классом', () => {
    expect(boardLine('[12:00:01.5] WARN host gap 2000 ms')).toEqual({ time: '12:00:01.5', text: 'host gap 2000 ms', cls: ' warn' });
    expect(boardLine('+0:01:02 ERROR brownout')).toEqual({ time: '', text: '+0:01:02 ERROR brownout', cls: ' bad' });
    expect(boardLine('[00:00:00] INFO boot: power on').cls).toBe(' boot');
  });
  it('журнал текстом: время, пометка уровня, текст', () => {
    const at = new Date(2026, 0, 2, 3, 4, 5).getTime();
    expect(logText([{ at, level: 'error', text: 'нет платы' }, 'строка платы'])).toBe('2026-01-02 03:04:05  ОШИБКА: нет платы\nстрока платы\n');
  });
});
