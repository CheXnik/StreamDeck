import { describe, expect, it } from 'vitest';
import { rcGroup, rcItems, rcLink, rcParse, rcTitle } from './raycast';

describe('raycast', () => {
  const link = 'raycast://extensions/raycast/system-actions/set-volume?arguments=%7B%22volume%22%3A%2240%22%7D&launchType=background';
  it('разбирает ссылку: основа, аргументы, «в фоне»', () => {
    const p = rcParse(link);
    expect(p.base).toBe('raycast://extensions/raycast/system-actions/set-volume');
    expect(p.args).toEqual({ volume: '40' });
    expect(p.background).toBe(true);
    expect(rcParse('raycast://confetti?arguments=не-json').args).toEqual({});
  });
  it('собирает ссылку заново: пустые аргументы не пишет, остальные параметры не трогает', () => {
    expect(rcLink(link, { volume: '' }, false)).toBe('raycast://extensions/raycast/system-actions/set-volume');
    expect(rcLink('raycast://x/y?fallbackText=a', { q: 1 }, true)).toBe('raycast://x/y?fallbackText=a&arguments=%7B%22q%22%3A1%7D&launchType=background');
  });
  it('название и группа встроенной команды', () => {
    const items = rcItems({ installed: true, extensions: [] }, true);
    expect(rcTitle(link, items)).toBe('Set Volume');
    expect(rcTitle('raycast://script-commands/my-cool_script', items)).toBe('My Cool Script');
    expect(rcGroup('raycast://extensions/raycast/window-management/left-half')?.[0]).toBe('window-management');
    expect(rcGroup('raycast://extensions/someone/x/y')).toBeNull();
  });
  it('на Windows встроенных команд в списке нет', () => {
    expect(rcItems({ installed: true, extensions: [] }, false)).toEqual([]);
  });
});
