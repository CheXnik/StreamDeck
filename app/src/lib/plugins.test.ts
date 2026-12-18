import { describe as group, expect, it } from 'vitest';
import type { Config } from '../gen/Config';
import type { PluginField } from '../gen/PluginField';
import type { PluginInfo } from '../gen/PluginInfo';
import { emptyBinding } from './actions';
import { catalogNote, fieldValue, fixUids, missing, newPluginAction, newUid, pluginSummary, renewUids, stateOf, trouble, type PluginStep, usages, when } from './plugins';

const field = (key: string, type: string, extra: Partial<PluginField> = {}): PluginField => ({
  key, type, label: key, hint: null, required: false, default: null, placeholder: null, multiline: false, min: null, max: null, step: null, unit: null,
  options: [], list: null, custom: false, extensions: [], redirect: null, ...extra,
});

const OBS: PluginInfo = {
  id: 'deckling.obsidian', name: 'Obsidian', version: '1.0.0', description: null, author: null, homepage: null, color: null, icon: '', os: ['mac', 'windows'],
  app: 'Obsidian', permissions: [], problem: null, settings: [], code: false, dev: null, replaces: null, appMissing: false,
  actions: [{ id: 'open', name: 'Открыть заметку', description: null, icon: null, here: true, keyboard: false, voice: false, indicator: false,
    fields: [field('vault', 'text', { required: true }), field('file', 'text', { default: 'Inbox' })] },
  { id: 'mac', name: 'Только Mac', description: null, icon: null, here: false, keyboard: false, voice: false, indicator: false, fields: [] }],
};

// числа по очереди - предсказуемые uid
const seq = (...xs: number[]) => { let i = 0; return () => xs[i++ % xs.length]!; };

function config(): Config {
  const page = (name: string) => ({ name, color: '#000000', leds: null, keys: Array.from({ length: 6 }, emptyBinding) });
  return { device: {} as Config['device'], pages: [page('Медиа'), page('')], screenshots: {} as Config['screenshots'], look: {} as Config['look'], plugins: {} };
}

group('uid экземпляров', () => {
  it('8 знаков a-z0-9', () => {
    expect(newUid(seq(0, 0.5, 0.99))).toBe('0iz0iz0i');
    expect(newUid()).toMatch(/^[0-9a-z]{8}$/);
  });
  it('новое действие - с uid и пустой формой', () => {
    expect(newPluginAction('deckling.obsidian', 'open', seq(0.1))).toEqual({ type: 'plugin', plugin: 'deckling.obsidian', action: 'open', uid: '33333333', settings: {} });
  });
  it('пустые и повторы - новые, остальные не трогает', () => {
    const c = config();
    const a = newPluginAction('x.y', 'a'), b = { ...newPluginAction('x.y', 'b'), uid: a.uid }, e = { ...newPluginAction('x.y', 'c'), uid: '' };
    c.pages[0]!.keys[0]!.press.push(a);
    c.pages[1]!.keys[5]!.release.push(b, e, { type: 'delay', ms: 10 });
    const keep = a.uid;
    expect(fixUids(c)).toBe(2);
    expect(a.uid).toBe(keep);
    expect(new Set([a.uid, b.uid, e.uid]).size).toBe(3);
    expect(fixUids(c)).toBe(0);
  });
  it('копия кнопки - свои uid', () => {
    const b = emptyBinding();
    const a = newPluginAction('x.y', 'a');
    b.hold.push({ ...a });
    renewUids(b);
    expect((b.hold[0] as PluginStep).uid).not.toBe(a.uid);
  });
});

group('форма', () => {
  it('значение - заполненное, иначе default', () => {
    const f = field('file', 'text', { default: 'Inbox' });
    expect(fieldValue(f, {})).toBe('Inbox');
    expect(fieldValue(f, { file: 'Ideas' })).toBe('Ideas');
    expect(fieldValue(f, { file: null })).toBe('Inbox');
    expect(fieldValue(field('n', 'number'), {})).toBeUndefined();
  });
  it('незаполненные обязательные', () => {
    const fields = OBS.actions[0]!.fields;
    expect(missing(fields, {}).map(f => f.key)).toEqual(['vault']);
    expect(missing(fields, { vault: '  ' }).map(f => f.key)).toEqual(['vault']);
    expect(missing(fields, { vault: 'Мой' })).toEqual([]);
  });
});

group('описание действия плагина', () => {
  const a = (action = 'open', settings = {}): PluginStep => ({ type: 'plugin', plugin: 'deckling.obsidian', action, uid: 'u', settings });
  it('что с ним не так', () => {
    expect(trouble(a(), undefined, true)).toBe('Плагин deckling.obsidian не установлен');
    expect(trouble(a(), OBS, false)).toBe('Плагин Obsidian выключен');
    expect(trouble(a('gone'), OBS, true)).toBe('В плагине Obsidian нет такого действия (gone)');
    expect(trouble(a('mac'), OBS, true)).toContain('другой системе');
    expect(trouble(a(), { ...OBS, problem: 'нужна версия новее' }, true)).toBe('нужна версия новее');
    expect(trouble(a(), OBS, true)).toBe('');
  });
  it('коротко - первое заполненное поле', () => {
    expect(pluginSummary(a('open', { vault: 'Работа' }), OBS.actions[0], OBS)).toBe('Obsidian · Работа');
    expect(pluginSummary(a('mac'), OBS.actions[1], OBS)).toBe('Obsidian');
  });
  it('где стоит', () => {
    const c = config();
    c.pages[0]!.keys[1]!.tap.push(a());
    c.pages[1]!.keys[0]!.hold.push(a());
    expect(usages(c, 'deckling.obsidian')).toEqual([{ page: 0, key: 2, text: 'Медиа · кнопка 2' }, { page: 1, key: 1, text: 'Страница 2 · кнопка 1' }]);
    expect(usages(c, 'deckling.spotify')).toEqual([]);
  });
});

group('состояние на колпачке', () => {
  it('первое действие плагина с подписью или картинкой', () => {
    const b = emptyBinding();
    const st = (title: string | null, image: string | null = null) => ({ title, image, on: false, color: null, pattern: null });
    b.tap = [newPluginAction('x', 'a', seq(0.1)), newPluginAction('x', 'b', seq(0.2))];
    b.hold = [newPluginAction('x', 'c', seq(0.3))];
    const [u1, u2] = [b.tap[0], b.tap[1]].map(a => (a as PluginStep).uid);
    const u3 = (b.hold[0] as PluginStep).uid;
    expect(stateOf(b, {})).toBeUndefined();
    expect(stateOf(b, { [u3!]: st('Hold') })?.title).toBe('Hold');
    expect(stateOf(b, { [u1!]: st(null), [u2!]: st('Song 2'), [u3!]: st('Hold') })?.title).toBe('Song 2');   // пустое - не в счёт
    expect(stateOf(b, { [u1!]: st(null, 'data:image/png;base64,AA') })?.image).toBe('data:image/png;base64,AA');
  });

  it('когда проверен каталог и что под ним написать', () => {
    const now = new Date(2026, 11, 19, 15, 0);
    expect(when(new Date(2026, 11, 19, 9, 5).getTime(), now)).toBe('сегодня в 09:05');
    expect(when(new Date(2026, 11, 18, 23, 40).getTime(), now)).toBe('вчера в 23:40');
    expect(when(new Date(2026, 11, 2, 7, 0).getTime(), now)).toBe('02.12 в 07:00');
    expect(catalogNote(null, false, null, 0, 0)).toContain('ещё не загружен');
    expect(catalogNote(1, true, null, 4, 1)).toBe('Проверяю…');
    expect(catalogNote(Date.now(), false, null, 4, 0)).toMatch(/^Всё из каталога уже установлено\. Проверен сегодня в /);
    expect(catalogNote(Date.now(), false, 'Каталог не получен: нет связи', 4, 2)).toMatch(/^Каталог не получен: нет связи\. Показан каталог от сегодня/);
  });
});
