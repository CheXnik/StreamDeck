import { describe as group, expect, it } from 'vitest';
import type { Binding } from '../gen/Binding';
import { ACTIONS, describe, emptyBinding, faceOf, isEmpty, needsDelay, newAction, summary, type DescribeCtx } from './actions';

const ctx: DescribeCtx = { langName: id => id === 'com.apple.keylayout.Russian' ? 'Русская' : id, pageName: n => n === 1 ? 'Медиа' : n === 2 ? '' : undefined, monLabel: () => 'монитор 1' };

group('actions', () => {
  it('новое действие любого типа - с полями по умолчанию', () => {
    for (const [type] of ACTIONS) expect(newAction(type).type).toBe(type);
    expect(newAction('claude')).toEqual({ type: 'claude', folder: '', terminal: 'auto', voice: true, key: 'space' });
  });
  it('коротко описывает действие', () => {
    expect(describe({ type: 'hotkey', keys: 'cmd+c', mode: 'tap' }, ctx, true)).toBe('⌘C');
    expect(describe({ type: 'hotkey', keys: 'ctrl', mode: 'down', repeat: true }, ctx, true)).toBe('⌃ зажать с повтором');
    expect(describe({ type: 'page', to: '1' }, ctx)).toBe('страница 1, Медиа');
    expect(describe({ type: 'page', to: '2' }, ctx)).toBe('страница 2, без названия');
    expect(describe({ type: 'page', to: '7' }, ctx)).toBe('страница 7');
    expect(describe({ type: 'page', to: 'next' }, ctx)).toBe('следующая');
    expect(describe({ type: 'lang', to: 'com.apple.keylayout.Russian' }, ctx)).toBe('Русская');
    expect(describe({ type: 'claude', folder: '/Users/me/Projects/StreamDeck/', terminal: 'auto', voice: true, key: 'space' }, ctx)).toBe('папка StreamDeck');
    expect(describe({ type: 'raycast', link: 'raycast://extensions/raycast/system-actions/lock-screen', title: '' }, ctx)).toBe('raycast/system-actions/lock…');
  });
  it('кнопка: пустая, сводка, чем нарисовать', () => {
    const b: Binding = { ...emptyBinding(), tap: [{ type: 'media', key: 'next' }, { type: 'delay', ms: 100 }] };
    expect(isEmpty(emptyBinding())).toBe(true);
    expect(summary(b, ctx)).toBe('Вперёд +1');
    expect(faceOf(b)).toEqual({ icon: 'next', app: 'media' });
    expect(faceOf({ ...emptyBinding(), press: [{ type: 'hotkey', keys: 'cmd+shift+4', mode: 'tap' }] }, true)).toEqual({ glyph: '⌘⇧4', icon: 'hotkey' });
  });
  it('«Проверить» ждёт 2 с, только если действие уйдёт в окно с фокусом', () => {
    expect(needsDelay([{ type: 'text', text: 'a' }])).toBe(true);
    expect(needsDelay([{ type: 'raycast', link: 'raycast://extensions/raycast/window-management/left-half', title: '' }])).toBe(true);
    expect(needsDelay([{ type: 'media', key: 'mute' }])).toBe(false);
  });
});
