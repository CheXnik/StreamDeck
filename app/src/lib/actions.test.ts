import { describe as group, expect, it } from 'vitest';
import type { Action } from '../gen/Action';
import type { Binding } from '../gen/Binding';
import { ACTIONS, actTitle, describe, doubleShot, emptyBinding, faceOf, holdMsOf, isEmpty, needsDelay, newAction, putBinding, splitShots, summary, type DescribeCtx } from './actions';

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
    const b: Binding = { ...emptyBinding(), press: [{ type: 'screenshot', monitor: '', to: 'file' }], hold: [{ type: 'screenshot', monitor: '', to: 'clipboard', area: true }] };
    expect(doubleShot(b)).toBe(true);
    splitShots(b, 100);
    expect([doubleShot(b), b.press.length, b.tap.length, b.hold.length, b.holdMs]).toEqual([false, 0, 1, 1, 300]);
    expect([holdMsOf(emptyBinding(), 100), holdMsOf({ ...emptyBinding(), holdMs: 300 }, 100), holdMsOf({ ...emptyBinding(), holdMs: 300 }, 600)]).toEqual([100, 300, 600]);
    expect(describe({ type: 'screenshot', monitor: '', to: 'file' }, ctx)).toBe('монитор под курсором, в папку');
    expect(describe({ type: 'screenshot', monitor: '', to: 'both', area: true }, ctx)).toBe('область с пометками, в папку и буфер');
    expect(describe({ type: 'claude', folder: '/Users/me/Projects/StreamDeck/', terminal: 'auto', voice: true, key: 'space' }, ctx)).toBe('папка StreamDeck');
    expect(describe({ type: 'raycast', link: 'raycast://extensions/raycast/system-actions/lock-screen', title: '' }, ctx)).toBe('raycast/system-actions/lock…');
  });
  it('перенос снимка в «Короткое» не теряет другой снимок', () => {
    const shot = (monitor: string): Action => ({ type: 'screenshot', monitor, to: 'file' });
    const b: Binding = { ...emptyBinding(), press: [shot('1'), shot('2')], tap: [shot('2')], hold: [{ type: 'screenshot', monitor: '', to: 'file', area: true }] };
    splitShots(b, 300);
    expect([b.press, b.tap, b.holdMs]).toEqual([[], [shot('2'), shot('1')], undefined]);
  });
  it('на место кнопки со своим временем удержания - другая: чужое время не остаётся', () => {
    const b: Binding = { ...emptyBinding(), holdMs: 800 };
    putBinding(b, emptyBinding());
    expect(b).toEqual(emptyBinding());
    putBinding(b, { ...emptyBinding(), holdMs: 300 });
    expect(b.holdMs).toBe(300);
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

group('действие плагина', () => {
  const spotify = {
    id: 'deckling.spotify', name: 'Spotify', version: '1.0.0', description: null, author: null, homepage: null, color: null, icon: '', os: ['mac' as const], app: null,
    permissions: [], problem: null, settings: [], code: false, dev: null, replaces: null, appMissing: false,
    actions: [{ id: 'play', name: 'Включить плейлист', description: null, icon: null, here: true, keyboard: false, voice: false, indicator: false, fields: [{ key: 'uri', type: 'text', label: 'Ссылка',
      hint: null, required: true, default: null, placeholder: null, multiline: false, min: null, max: null, step: null, unit: null, options: [], list: null, custom: false,
      extensions: [], redirect: null }] },
    { id: 'keys', name: 'Сочетание', description: null, icon: null, here: true, keyboard: true, voice: false, indicator: false, fields: [] }],
  };
  const pctx: DescribeCtx = { ...ctx, plugin: id => (id === spotify.id ? spotify : undefined), pluginOn: () => true };
  const a = (action: string, settings = {}) => ({ type: 'plugin' as const, plugin: 'deckling.spotify', action, uid: 'u1', settings });
  it('название и описание - из плагина; нет его - так и сказано', () => {
    expect(actTitle(a('play'), pctx)).toBe('Включить плейлист');
    expect(describe(a('play', { uri: 'spotify:playlist:1' }), pctx)).toBe('Spotify · spotify:playlist:1');
    expect(describe(a('play'), { ...ctx })).toBe('Плагин deckling.spotify не установлен');
    expect(actTitle(a('play'), ctx)).toBe('Действие плагина');
    expect(describe(a('play'), { ...pctx, pluginOn: () => false })).toBe('Плагин Spotify выключен');
    expect(describe(a('play'), pctx)).toBe('заполни: Ссылка');
  });
  it('на кнопке - значок плагина, в сводке - название действия', () => {
    const b = emptyBinding();
    b.tap.push(a('play'));
    expect(faceOf(b)).toEqual({ icon: 'puzzle', app: 'plugin:deckling.spotify/play' });
    expect(summary(b, pctx)).toBe('Включить плейлист');
  });
  it('«Проверить» ждёт, если действие плагина жмёт клавиши', () => {
    expect(needsDelay([a('play')], x => x.action === 'keys')).toBe(false);
    expect(needsDelay([a('keys')], x => x.action === 'keys')).toBe(true);
  });
});
