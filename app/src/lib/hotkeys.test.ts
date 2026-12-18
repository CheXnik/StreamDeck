import { describe, expect, it } from 'vitest';
import { codeName, keyCaps, modsOf, prettyKeys } from './hotkeys';

describe('hotkeys', () => {
  it('рисует сочетание знаками macOS и словами Windows', () => {
    expect(keyCaps('cmd+shift+4', true)).toEqual(['⌘', '⇧', '4']);
    expect(prettyKeys('cmd+shift+4', true)).toBe('⌘⇧4');
    expect(prettyKeys('ctrl+alt+delete', false)).toBe('Ctrl+Alt+Del');
    expect(prettyKeys('space', true)).toBe('Space');
    expect(keyCaps('', true)).toEqual([]);
  });
  it('физическая клавиша -> имя для hotkey.rs', () => {
    expect(codeName('KeyC')).toBe('c');
    expect(codeName('Digit7')).toBe('7');
    expect(codeName('F13')).toBe('f13');
    expect(codeName('ArrowLeft')).toBe('left');
    expect(codeName('IntlBackslash')).toBeUndefined();
  });
  it('модификаторы - в порядке, который понимает программа', () => {
    expect(modsOf({ metaKey: true, ctrlKey: true, altKey: false, shiftKey: true }, true)).toEqual(['cmd', 'ctrl', 'shift']);
    expect(modsOf({ metaKey: true, ctrlKey: false, altKey: true, shiftKey: false }, false)).toEqual(['win', 'alt']);
  });
});
