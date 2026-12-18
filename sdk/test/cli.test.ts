// Tests of the command line: the manifest checks (they must agree with the app's, app/src-tauri/src/plugins.rs), the
// messages of the schema, the log filter of `dev`, what goes into a package.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { zipSync } from 'fflate';
import { describe, expect, test } from 'vitest';
import * as rc from '../../plugins/raycast/src/link';
import { answered, older, startedVersion } from '../cli/app';
import { entryOf, merge, semverCmp } from '../cli/catalog';
import { LogFilter } from '../cli/log';
import { packageFiles } from '../cli/pack';
import { diskFiles, isPackagePath } from '../cli/project';
import { applescriptProblem, checkRules, linkScheme, netCovers, placeholders, pngSize, wholePlaceholder, type MManifest } from '../cli/rules';
import { checkManifest, where } from '../cli/validate';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const svg = new TextEncoder().encode('<svg xmlns="http://www.w3.org/2000/svg"/>');
const files = (extra: Record<string, Uint8Array> = {}) => (p: string) => ({ 'icon.svg': svg, 'plugin.js': svg, ...extra })[p];

/** A manifest as JSON: the tests break it on purpose */
type Loose = { [k: string]: unknown; actions: object[] };
const base = (): Loose => ({
  id: 'com.example.test', name: 'Test', version: '1.0.0', api: 1, os: ['mac', 'windows'], icon: 'icon.svg',
  actions: [{ id: 'a', name: 'A', run: [{ type: 'ledsAuto' }] }],
});
const withAction = (a: object): Loose => ({ ...base(), actions: [{ id: 'a', name: 'A', ...a }] });
const problems = (m: object) => checkManifest(m, files());

describe('plugins of this repository', () => {
  const dirs = ['plugins/obsidian', 'plugins/spotify', 'plugins/claude-code', 'plugins/raycast', 'sdk/examples/hello', 'sdk/examples/counter'];
  test.each(dirs)('%s passes', dir => {
    const abs = path.join(repo, dir);
    const m = JSON.parse(fs.readFileSync(path.join(abs, 'manifest.json'), 'utf8'));
    expect(checkManifest(m, diskFiles(abs), { code: false })).toEqual([]);
  });
});

describe('rules beyond the schema', () => {
  test('a good manifest', () => expect(problems(base())).toEqual([]));
  test('1. repeated ids and keys', () => {
    const m = { ...base(), actions: [...base().actions, ...base().actions] };
    expect(problems(m)).toEqual(['action "a" is repeated']);
    const f = { key: 'x', type: 'text', label: 'X' };
    expect(problems(withAction({ fields: [f, f], run: [{ type: 'ledsAuto' }] }))).toEqual(['action "a": field "x" is repeated']);
  });
  test('2. placeholders name fields of a fitting type', () => {
    expect(problems(withAction({ run: [{ type: 'page', to: '{{nope}}' }] }))).toEqual(['action "a": step page, to: {{nope}} — the action has no such field']);
    const text = { key: 'n', type: 'text', label: 'N' };
    expect(problems(withAction({ fields: [text], run: [{ type: 'led', led: '{{n}}' }] }))).toEqual(['action "a": step led, led: field "n" (text) does not fit here']);
    const led = { key: 'n', type: 'led', label: 'N' };
    expect(problems(withAction({ fields: [led], run: [{ type: 'led', led: '{{ n }}' }] }))).toEqual([]);
  });
  test('3. steps need their permissions', () => {
    expect(problems(withAction({ run: [{ type: 'hotkey', keys: 'cmd+k' }] }))).toEqual(['action "a": step hotkey: needs the permission keyboard']);
    expect(problems(withAction({ run: [{ type: 'open', target: 'obsidian://open' }] }))).toEqual(['action "a": step open: needs the permission open:obsidian']);
    expect(problems({ ...withAction({ run: [{ type: 'open', target: 'obsidian://open' }] }), permissions: ['open:obsidian'] })).toEqual([]);
    expect(problems(withAction({ run: [{ type: 'open', target: '~/Notes' }] }))).toEqual([]);
    expect(problems(withAction({ run: [{ type: 'open', target: 'Safari' }] }))[0]).toMatch(/by its name/);
  });
  test('4. macOS-only steps', () => {
    expect(problems(withAction({ run: [{ type: 'lang', to: 'next' }] }))[0]).toMatch(/only on macOS/);
    expect(problems(withAction({ run: { mac: [{ type: 'lang', to: 'next' }], windows: [{ type: 'ledsAuto' }] } }))).toEqual([]);
    expect(problems(withAction({ os: ['mac'], run: [{ type: 'lang', to: 'next' }] }))).toEqual([]);
  });
  test('5. a template or code on each OS, code for an indicator', () => {
    expect(problems(withAction({ run: { mac: [{ type: 'ledsAuto' }] } }))).toEqual(['action "a": there is neither a template nor code (main) for windows']);
    expect(problems({ ...withAction({ run: { mac: [{ type: 'ledsAuto' }] } }), main: 'plugin.js' })).toEqual([]);
  });
  test('6. files', () => {
    expect(checkManifest({ ...base(), main: 'plugin.js' }, files({ 'plugin.js': undefined as unknown as Uint8Array }))).toEqual(['there is no code file plugin.js: build it with deckling build']);
    expect(checkManifest({ ...base(), main: 'plugin.js' }, p => (p === 'icon.svg' ? svg : undefined), { code: false })).toEqual([]);
    const png = new Uint8Array(24);
    png.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 100, 0, 0, 0, 80]);
    expect(pngSize(png)).toEqual([100, 80]);
    expect(checkManifest({ ...base(), icon: 'icon.png' }, files({ 'icon.png': png }))[0]).toMatch(/must be square, at least 128 px \(it is 100×80\)/);
  });
  test('7. defaults', () => {
    const sel = { key: 's', type: 'select', label: 'S', options: [{ value: 'x', label: 'X' }], default: 'y' };
    expect(problems(withAction({ fields: [sel], run: [{ type: 'ledsAuto' }] }))).toEqual(['action "a": field "s": default "y" is not one of its options']);
  });
  test('8. sign-in', () => {
    const oauth = { key: 'acc', type: 'oauth', label: 'A', authorizeUrl: 'https://x.example.com/a', tokenUrl: 'https://t.example.com/t', clientId: '{{cid}}' };
    expect(problems({ ...base(), settings: [oauth] })).toEqual(['sign-in "acc": needs the permission net:t.example.com', 'sign-in "acc": {{cid}} — the plugin settings have no such field']);
    expect(problems({ ...base(), permissions: ['net:*.example.com'], settings: [{ key: 'cid', type: 'text', label: 'C' }, oauth] })).toEqual([]);
  });
  test('the rules alone skip the code file while it is to be built', () => {
    expect(checkRules({ ...base(), main: 'plugin.js' } as unknown as MManifest, () => svg, { code: false })).toEqual([]);
  });
});

describe('helpers, as in plugins.rs', () => {
  test('placeholders', () => {
    expect(placeholders('a {{x}} b {{ y_1 }} {{1}} {{z')).toEqual([[2, 7, 'x'], [10, 19, 'y_1']]);
    expect(wholePlaceholder('{{ led }}')).toBe('led');
    expect(wholePlaceholder('{{a}}{{b}}')).toBeUndefined();
    expect(wholePlaceholder('x{{a}}')).toBeUndefined();
  });
  test('links and hosts', () => {
    expect(linkScheme('obsidian://open')).toBe('obsidian');
    expect(linkScheme('C:\\Notes')).toBeUndefined();
    expect(netCovers('*.example.com', 'api.example.com')).toBe(true);
    expect(netCovers('*.example.com', 'example.com')).toBe(false);
  });
  test('AppleScript words', () => {
    expect(applescriptProblem('playpause')).toBeUndefined();
    expect(applescriptProblem('-- the app\nplaypause (* script (* nested *) *) # file')).toBeUndefined();
    expect(applescriptProblem('play track "spotify:app:script"')).toBeUndefined();
    expect(applescriptProblem('do shell script "ls"')).toMatch(/"shell"/);
    expect(applescriptProblem('tell |app| to quit')).toMatch(/"app"/);
    expect(applescriptProblem('«event aevtquit»')).toMatch(/raw Apple events/);
  });
  test('package paths', () => {
    expect(isPackagePath('images/on.svg')).toBe(true);
    for (const bad of ['', '/abs', '../x', 'a//b', 'a\\b', './x', 'C:x']) expect(isPackagePath(bad)).toBe(false);
  });
});

describe('schema messages', () => {
  test('places as the app writes them', () => {
    expect(where('/actions/2/run/0/key')).toBe('actions[2].run[0].key');
    expect(where('')).toBe('manifest');
  });
  test('the deepest problem, in words', () => {
    expect(problems({ ...base(), version: '1.0' })).toEqual(['version: must be a semantic version: 1.2.3 or 1.2.3-beta.1']);
    expect(problems({ ...base(), extra: 1 })).toEqual(['manifest: unknown property "extra"']);
    expect(problems(withAction({ run: [{ type: 'hotkey', mode: 'tapp' }] }))).toEqual(['actions[0].run[0].mode: must be one of "tap", "down", "up" or must be a whole {{field}}']);
  });
});

describe('the log of dev', () => {
  test('entries of one plugin and their continuation lines', () => {
    const f = new LogFilter('com.example.counter');
    expect(f.line('2026-12-18 14:02:07.630 INFO  [plugin:com.example.counter] count 3')).toEqual({ time: '14:02:07', level: 'info', app: false, text: 'count 3' });
    expect(f.line('    at show (src/plugin.ts:12:3)')).toBe('    at show (src/plugin.ts:12:3)');
    expect(f.line('2026-12-18 14:02:07.700 DEBUG [wire  ] > {"t":"set"}')).toBeUndefined();
    expect(f.line('    not ours')).toBeUndefined();
    expect(f.line('2026-12-18 14:02:08.000 ERROR [plugin] com.example.counter: process crashed: boom')).toMatchObject({ level: 'error', app: true });
    expect(f.line('2026-12-18 14:02:08.000 INFO  [plugin] com.example.counterfeit: ready')).toBeUndefined();
    expect(f.line('2026-12-18 14:02:08.000 INFO  [plugin:com.example.other] hi')).toBeUndefined();
  });
});

describe('the app answers dev', () => {
  const log = [
    '2026-12-18 21:48:49.604 INFO  [app   ] StreamDeck 0.15.0 started (pid 3768), config /x/config.json',
    '2026-12-18 22:10:00.000 INFO  [app   ] StreamDeck 0.16.0 started (pid 4100), config /x/config.json',
    '2026-12-18 22:10:01.000 INFO  [plugin] deckling dev links /Users/me/counter',
    '2026-12-18 22:10:05.000 DEBUG [plugin] deckling dev reloads /Users/me/counter',
  ].join('\n');
  test('its line about the folder', () => {
    expect(answered(log, 'link', '/Users/me/counter')).toBe(true);
    expect(answered(log, 'reload', '/Users/me/counter')).toBe(true);
    expect(answered(log, 'link', '/Users/me/count')).toBe(false);   // another folder, a prefix of this one
    expect(answered('', 'link', '/Users/me/counter')).toBe(false);
  });
  test('the version that started last', () => {
    expect(startedVersion(log)).toBe('0.16.0');
    expect(startedVersion('nothing here')).toBeUndefined();
    expect(older('0.15.0', '0.16.0')).toBe(true);
    expect(older('0.16.0', '0.16.0')).toBe(false);
    expect(older('0.17.1', '0.16.0')).toBe(false);
    expect(older('0.9.5', '0.16.0')).toBe(true);
  });
});

describe('catalog', () => {
  const zip = (manifest: object, extra: Record<string, Uint8Array> = {}) =>
    zipSync({ 'manifest.json': new TextEncoder().encode(JSON.stringify(manifest)), 'icon.svg': svg, ...extra });
  test('an entry from a package: what the app needs, checked like an install', () => {
    const m = { ...base(), version: '1.2.0', permissions: ['keyboard'], app: { name: 'X', scheme: 'x' } };
    const bytes = zip(m);
    const e = entryOf('test-1.2.0.deckling', bytes, 'https://example.com/test-1.2.0.deckling');
    expect(e).toMatchObject({ id: 'com.example.test', version: '1.2.0', api: 1, minApp: '0.16.0', size: bytes.length, permissions: ['keyboard'] });
    expect(e.sha256).toMatch(/^[0-9a-f]{64}$/);
    expect(e.icon?.startsWith('data:image/svg+xml;base64,')).toBe(true);
    expect(entryOf('x', zip({ ...base(), api: 2 }), 'x').minApp).toBe('0.17.0');
    expect(() => entryOf('bad.deckling', zip({ ...base(), id: 'Bad' }), 'x')).toThrow(/a problem/);
    expect(() => entryOf('nozip.deckling', new Uint8Array([1, 2, 3]), 'x')).toThrow(/not a \.deckling/);
  });
  test('updating keeps other plugins and the newest version for each app', () => {
    const e = (id: string, version: string, minApp: string) => ({ id, name: id, version, api: 1 as const, os: ['mac' as const], minApp, url: '', sha256: '', size: 1 });
    const old = [e('a', '1.0.0', '0.16.0'), e('a', '1.1.0', '0.16.0'), e('b', '1.0.0', '0.16.0')];
    const out = merge(old, [e('a', '2.0.0', '0.17.0'), e('b', '1.0.0', '0.16.0')]);
    expect(out.map(x => x.id + ' ' + x.version)).toEqual(['a 2.0.0', 'a 1.1.0', 'b 1.0.0']);
    expect(semverCmp('1.10.0', '1.9.0')).toBeGreaterThan(0);
    expect(semverCmp('1.0.0', '1.0.0-beta.2')).toBeGreaterThan(0);
    expect(semverCmp('1.0.0-beta.2', '1.0.0-beta.10')).toBeLessThan(0);
  });
});

describe('the Raycast plugin: links', () => {
  test('a link to fields and back', () => {
    const vol = 'raycast://extensions/raycast/system-actions/set-volume';
    expect(rc.parse(vol + '?arguments=%7B%22volume%22%3A%2240%22%7D&launchType=background')).toEqual({ base: vol, args: { volume: '40' }, background: true });
    expect(rc.build(vol, { volume: '40' }, false)).toBe(vol + '?arguments=%7B%22volume%22%3A%2240%22%7D');
    expect(rc.build(vol, { volume: '' }, true)).toBe(vol + '?launchType=background');
    // other parameters stay, the link's own arguments are overridden by the fields
    expect(rc.build('raycast://script-commands/x?fallbackText=a%20b&arguments=%7B%22q%22%3A%221%22%7D', { q: '2' }, false))
      .toBe('raycast://script-commands/x?fallbackText=a%20b&arguments=%7B%22q%22%3A%222%22%7D');
    expect(rc.parse('raycast://x/y?arguments=%7B').base).toBe('raycast://x/y?arguments=%7B');
    expect(rc.titleOf('raycast://extensions/mattisssa/spotify-player/togglePlayPause')).toBe('Toggle Play Pause');
    expect(rc.titleOf(vol + '?arguments=%7B%7D')).toBe('Set Volume');
    expect(rc.argKey('query')).toBe('arg_query');
    expect(rc.argKey('a-b')).toBeUndefined();
    expect(rc.isRaycast(' RAYCAST://confetti')).toBe(true);
    expect(rc.isRaycast('https://raycast.com')).toBe(false);
  });
});

describe('pack', () => {
  test('only what the plugin needs at run time', () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'deckling-pack-'));
    const put = (rel: string) => { fs.mkdirSync(path.dirname(path.join(dir, rel)), { recursive: true }); fs.writeFileSync(path.join(dir, rel), 'x'); };
    for (const f of ['manifest.json', 'icon.svg', 'plugin.js', 'images/on.svg', 'src/plugin.ts', 'node_modules/x/index.js', 'images/node_modules/y.js',
      'dist/old.deckling', 'package.json', 'tsconfig.json', 'README.md', '.DS_Store', '.git/config', 'images/.hidden', 'lib/types.d.ts']) put(f);
    expect([...packageFiles(dir).keys()]).toEqual(['icon.svg', 'images/on.svg', 'manifest.json', 'plugin.js']);
    fs.rmSync(dir, { recursive: true, force: true });
  });
});
