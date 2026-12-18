// ================================================ // СРАВНИТЬ СНИМКИ ОКНА
// npm run snap:diff -- <было> <стало> <#id или .класс>... [--names=p0k1,dev-fw] [--styles=no] [--max=60]
// Для каждого снимка (npm run snap) - разница поддеревьев: строка с этим id (или классом) и всё, что глубже по отступу.
// --styles=no - без строк вычисленных стилей (сначала добиться совпадения разметки, потом стилей),
// --names - только снимки с такими именами (или началом имени). Пишет различия построчно (diff -u)
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const args = process.argv.slice(2);
const opt = Object.fromEntries(args.filter(a => a.startsWith('--') && a.includes('=')).map(a => a.slice(2).split('=', 2) as [string, string]));
const [before, after, ...ids] = args.filter(a => !a.startsWith('--'));
if (!before || !after || !ids.length) { console.error('npm run snap:diff -- <было> <стало> <#id или .класс>...'); process.exit(1); }
const only = (opt.names || '').split(',').filter(Boolean);
const max = +(opt.max || 60);

function subtree(lines: string[], ident: string): string[] {
  const pat = ident.startsWith('#') ? new RegExp('id="' + ident.slice(1) + '"') : new RegExp('class="[^"]*\\b' + ident.replace(/^\./, '') + '\\b');
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i]!;
    if (!l.trimStart().startsWith('<') || !pat.test(l)) continue;
    const ind = l.length - l.trimStart().length, out = [l];
    for (i++; i < lines.length && lines[i]!.length - lines[i]!.trimStart().length > ind; i++) out.push(lines[i]!);
    return opt.styles === 'no' ? out.filter(x => !x.trimStart().startsWith('~')) : out;
  }
  return ['(нет ' + ident + ')'];
}

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'snap-diff-'));
let total = 0;
for (const f of fs.readdirSync(before).filter(f => f.endsWith('.txt') && f !== 'errors.txt').sort()) {
  const name = f.slice(4, -4);
  if (only.length && !only.some(n => name === n || name.startsWith(n))) continue;
  if (!fs.existsSync(path.join(after, f))) { console.log('### нет снимка ' + f); total++; continue; }
  const b = fs.readFileSync(path.join(before, f), 'utf8').split('\n'), a = fs.readFileSync(path.join(after, f), 'utf8').split('\n');
  for (const ident of ids) {
    const sb = subtree(b, ident), sa = subtree(a, ident);
    if (sb.join('\n') === sa.join('\n')) continue;
    total++;
    const pb = path.join(tmp, 'было'), pa = path.join(tmp, 'стало');
    fs.writeFileSync(pb, sb.join('\n') + '\n');
    fs.writeFileSync(pa, sa.join('\n') + '\n');
    const d = spawnSync('diff', ['-u', '--label', f + ' было ' + ident, '--label', f + ' стало ' + ident, pb, pa], { encoding: 'utf8' }).stdout;
    console.log(d.split('\n').slice(0, max).join('\n'));
  }
}
fs.rmSync(tmp, { recursive: true, force: true });
console.log('\nразличий: ' + total);
process.exit(total ? 1 : 0);
