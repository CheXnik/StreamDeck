// ================================================ // СНИМКИ ОКНА: «КАК БЫЛО» И «КАК СТАЛО»
// npm run snap -- <папка> [--url=адрес] [--no-build] [--shots]
// Проходит по окну с демо-платой (src/demo) - все страницы, кнопки, вкладки событий, действия, меню, цвет пластика,
// разделы «Платы», журналы - и после каждого шага пишет в папку разметку панелей: теги, атрибуты по алфавиту,
// значения полей, текст и ~40 вычисленных стилей каждого элемента (строки «~»); --shots - ещё и скриншоты.
// Сравнить две папки - npm run snap:diff. Так 0.13.0 (окно на Preact) сверено с 0.12.1 (один index.html): 117 состояний.
// Перед переделкой окна снять «как было», после - «как стало»; разница должна быть только та, что задумана.
// Без --url собирает демо (vite --mode demo) во временную папку и раздаёт её сам. Браузер - Chromium из Playwright:
// нет его - npx playwright-core install chromium-headless-shell
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';
import { build, preview } from 'vite';

const args = process.argv.slice(2);
const opt = (name: string) => args.find(a => a.startsWith('--' + name))?.split('=')[1] ?? (args.includes('--' + name) ? '' : undefined);
const out = args.find(a => !a.startsWith('--'));
if (!out) { console.error('npm run snap -- <папка> [--url=адрес] [--no-build] [--shots]'); process.exit(1); }
fs.mkdirSync(out, { recursive: true });

const app = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
let url = opt('url'), server: Awaited<ReturnType<typeof preview>> | null = null;
if (!url) {
  const ui = path.join(os.tmpdir(), 'streamdeck-snap');
  if (opt('no-build') === undefined) await build({ root: app, mode: 'demo', logLevel: 'warn', build: { outDir: ui, emptyOutDir: true } });
  server = await preview({ root: app, mode: 'demo', logLevel: 'warn', build: { outDir: ui }, preview: { port: 0, open: false } });
  url = server.resolvedUrls!.local[0]!;
}

const browser = await chromium.launch({ args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--ignore-gpu-blocklist'] });
const page = await browser.newPage({ viewport: { width: 1280, height: 820 }, deviceScaleFactor: 1, locale: 'ru-RU', timezoneId: 'Europe/Moscow' });
const errors: string[] = [];
page.on('pageerror', e => errors.push('pageerror: ' + e.message));
page.on('console', m => { if (m.type() === 'error') errors.push('console: ' + m.text()); });
await page.clock.setFixedTime(new Date('2026-12-18T12:00:00+03:00'));   // время в журнале и именах файлов - одно и то же
// tsx (esbuild) оборачивает функции в __name(…), а функции для страницы Playwright передаёт текстом: там помощника нет
await page.addInitScript('window.__name = (f) => f;');
await page.addInitScript(() => { (window as Window & { __DEMO_OPTS?: object }).__DEMO_OPTS = { glass: '' }; try { localStorage.clear(); } catch { /* закрыто */ } });
await page.goto(url);
await page.addStyleTag({ content: '*,*::before,*::after{transition:none!important;animation:none!important}' });   // стили - конечные, не на полпути
await page.waitForSelector('#editor .scroll', { timeout: 20000 });
await page.waitForFunction(() => document.querySelector('#stage canvas') || !document.querySelector<HTMLElement>('#flat')?.hidden, null, { timeout: 30000 })
  .catch(() => errors.push('3D не загрузился за 30 с'));
await page.waitForTimeout(1500);
// 3D больше не рисуем: программная видеокарта тормозит скриншоты, а разметке панелей кадры не нужны
await page.evaluate(() => { window.requestAnimationFrame = () => 0; });

/** Разметка без 3D: теги, атрибуты по алфавиту, значения полей, текст, вычисленные стили (выполняется в странице) */
const serialize = () => {
  const PROPS = ['display', 'position', 'inset', 'z-index', 'grid-template-columns', 'grid-template-rows', 'grid-area', 'flex', 'flex-direction', 'align-items',
    'justify-content', 'gap', 'width', 'height', 'min-height', 'padding', 'margin', 'border', 'border-radius', 'background-color', 'background-image',
    'color', 'font', 'letter-spacing', 'text-align', 'white-space', 'box-shadow', 'opacity', 'outline', 'transform', 'visibility', 'overflow',
    'cursor', 'backdrop-filter', '-webkit-backdrop-filter', 'clip-path', 'pointer-events', 'user-select', 'text-overflow', 'stroke', 'fill'];
  const ser = (n: Node, d: number): string => {
    const pad = '  '.repeat(d);
    if (n.nodeType === 3) { const t = (n.textContent || '').replace(/\s+/g, ' ').trim(); return t ? pad + JSON.stringify(t) + '\n' : ''; }
    if (!(n instanceof Element)) return '';
    if (n.id === 'stage' || n.tagName === 'CANVAS') return pad + '<' + n.tagName.toLowerCase() + ' id=' + n.id + ' …>\n';
    const attrs = [...n.attributes].map(a => a.name + '=' + JSON.stringify(a.name === 'style' ? a.value.replace(/\s+/g, '').replace(/;$/, '') : a.value)).sort();
    if (n instanceof HTMLInputElement || n instanceof HTMLTextAreaElement || n instanceof HTMLSelectElement) attrs.push('.value=' + JSON.stringify(n.value));
    if (n instanceof HTMLInputElement && /checkbox|radio/.test(n.type)) attrs.push('.checked=' + n.checked);
    if (n instanceof HTMLOptionElement) attrs.push('.selected=' + n.selected);
    if (n instanceof HTMLDetailsElement) attrs.push('.open=' + n.open);
    let s = pad + '<' + n.tagName.toLowerCase() + (attrs.length ? ' ' + attrs.join(' ') : '') + '>\n';
    const cs = getComputedStyle(n);
    s += pad + '  ~ ' + PROPS.map(p => cs.getPropertyValue(p)).join(' | ') + '\n';
    for (const ps of ['::before', '::after']) {
      const c = getComputedStyle(n, ps);
      if (c.content && c.content !== 'none' && c.content !== 'normal') s += pad + '  ~' + ps + ' ' + c.content + ' | ' + PROPS.map(p => c.getPropertyValue(p)).join(' | ') + '\n';
    }
    for (const c of n.childNodes) s += ser(c, d + 1);
    return s;
  };
  // меню (.menu) лежит прямо в body; заголовок раздела - как в первых снимках (0.12.1)
  return [['header.bar', 'header.bar'], ['#left', '#left'], ['#mid', '#mid'], ['#right', '#right'], ['body > .menu', '.menu']]
    .map(([title, sel]) => { const el = document.querySelector(sel!); return '### ' + title + '\n' + (el ? ser(el, 0) : '(нет)\n'); }).join('');
};

let n = 0;
async function cap(name: string): Promise<void> {
  await page.waitForTimeout(120);
  const s = await page.evaluate(serialize);
  const id = String(++n).padStart(3, '0') + '-' + name;
  fs.writeFileSync(path.join(out!, id + '.txt'), s);
  if (opt('shots') !== undefined) {
    await page.addStyleTag({ content: '#stage canvas{visibility:hidden!important}' });
    await page.screenshot({ path: path.join(out!, id + '.png'), timeout: 60000 });
  }
}
const click = async (sel: string, o?: { button?: 'left' | 'right' }) => { const el = await page.$(sel); if (!el) { errors.push('нет ' + sel); return; } await el.click(o); };
const esc = () => page.keyboard.press('Escape');
const editorKey = () => page.$eval('#editor', e => (e as HTMLElement).dataset.k);

await cap('start');
// «Кнопки»: каждая страница, каждая кнопка, каждая вкладка события, каждое действие раскрытым
const pages = await page.$$eval('#pagesBox .pg', l => l.length);
for (let p = 0; p < pages; p++) {
  await click(`#pagesBox .pg[data-i="${p}"]`);
  await cap(`p${p}`);
  for (let k = 1; k <= 6; k++) {
    if (await editorKey() !== String(k)) await click(`#editor .pad button[data-k="${k}"], #editor .klist button:nth-child(${k})`);
    await cap(`p${p}k${k}`);
    const trigs = await page.$$eval('#editor .wtabs button', l => l.length);
    for (let t = 0; t < trigs; t++) {
      await click(`#editor .wtabs button:nth-child(${t + 1})`);
      await cap(`p${p}k${k}t${t}`);
      const acts = await page.$$eval('#editor .act', l => l.length);
      for (let a = 0; a < acts && acts > 1; a++) {
        await click(`#editor .act[data-i="${a}"] .at`);
        await cap(`p${p}k${k}t${t}a${a}`);
      }
    }
  }
}
// добавить действие, меню кнопки, меню страницы, своя подсветка страницы
await click('#pagesBox .pg[data-i="0"]');
await click('#editor .pad button[data-k="2"]');
await click('#editor .add');
await cap('picker');
await click('#editor .pkhead .tbtn');
await click('#editor .pull');
await cap('keymenu');
await esc();
await click('#pagesBox .pg[data-i="1"]', { button: 'right' });
await cap('pagemenu');
await esc();
await click('#pageCard .strip button:nth-child(3)');
await cap('pagecard-led3');
// цвет пластика, вид сверху
await click('#tools .btn.ghost');
await cap('look-case');
await click('.look .seg button:nth-child(2)');
await cap('look-keys');
await click('.look .head .ib');
await click('#tools .seg button:nth-child(2)');
await cap('view-top');
await click('#tools .seg button:nth-child(1)');
// нажатие на плате
await page.evaluate(() => (window as Window & { __deck?: { keyDown(k: number): void } }).__deck!.keyDown(4));
await cap('board-down4');
await page.evaluate(() => (window as Window & { __deck?: { keyUp(k: number): void } }).__deck!.keyUp(4));
await cap('board-up4');
// без выбранной кнопки - список
await click(`#editor .pad button[data-k="${await editorKey()}"]`);
await cap('klist');
// «Плата»: каждый раздел, поиск
await click('.tabs button[data-tab="dev"]');
await cap('dev');
for (const id of await page.$$eval('#devNav .nav button[data-id]', l => l.map(b => (b as HTMLElement).dataset.id!))) {
  await click(`#devNav .nav button[data-id="${id}"]`);
  await cap('dev-' + id);
}
await page.fill('#devNav input[type=search]', 'свет');
await cap('dev-search');
await page.fill('#devNav input[type=search]', 'ничего такого');
await cap('dev-search-none');
await page.fill('#devNav input[type=search]', '');
// «Журнал»: фильтры, поиск, журнал платы
await click('.tabs button[data-tab="log"]');
await cap('log');
await click('#log .seg button:nth-child(2)');
await cap('log-keys');
await click('#log .seg button:nth-child(3)');
await cap('log-bad');
await click('#log .seg button:nth-child(1)');
await page.fill('#log input[type=search]', 'номер 11');
await cap('log-find');
await page.fill('#log input[type=search]', '');
await click('#log .ltabs button:nth-child(2)');
await page.waitForTimeout(400);
await cap('log-board');
await click('#log .ltabs button:nth-child(1)');
await click('.tabs button[data-tab="keys"]');
await cap('back-keys');

fs.writeFileSync(path.join(out, 'errors.txt'), errors.join('\n') + '\n');
console.log(n + ' снимков в ' + out + ', ошибок: ' + errors.length);
if (errors.length) console.log(errors.slice(0, 10).join('\n'));
await browser.close();
if (server) await new Promise<void>(r => server!.httpServer.close(() => r()));
