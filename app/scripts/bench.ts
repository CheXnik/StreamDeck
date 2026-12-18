// ================================================ // СТЕНД ЗАМЕРОВ ОКНА
// npm run bench [-- ширина высота]: замеры окна в WKWebView (тот же движок, что у программы). Как читать - claude-docs/perf.md.
// Собирает демо-окно (vite --mode demo: ненастоящая плата внутри), скрипты замеров из claude-docs/bench/*.ts и сам стенд
// (wkbench.swift - если его ещё нет или исходник новее), потом запускает. Всё собранное - во временной папке, не в репозитории.
// Переменные стенда (BENCH_COLD, BENCH_MAXPX, BENCH_REPLACE, BENCH_CONFIG) передаются как есть. Только macOS
import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { build, transformWithEsbuild } from 'vite';

if (process.platform !== 'darwin') {
  console.error('Стенд замеров - только на macOS: он меряет окно в WKWebView');
  process.exit(1);
}

const app = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const benchDir = path.resolve(app, '../claude-docs/bench');
const out = path.join(os.tmpdir(), 'streamdeck-bench');
const ui = path.join(out, 'ui');
fs.mkdirSync(out, { recursive: true });

await build({ root: app, mode: 'demo', logLevel: 'warn', build: { outDir: ui, emptyOutDir: true } });

for (const name of ['perf-init', 'wk-driver']) {
  const src = path.join(benchDir, name + '.ts');
  const { code } = await transformWithEsbuild(fs.readFileSync(src, 'utf8'), src, { loader: 'ts', target: 'safari16' });
  fs.writeFileSync(path.join(out, name + '.js'), code);
}

const swift = path.join(benchDir, 'wkbench.swift'), bin = path.join(out, 'wkbench');
if (!fs.existsSync(bin) || fs.statSync(bin).mtimeMs < fs.statSync(swift).mtimeMs) {
  console.error('Собираю стенд (swiftc)…');
  execFileSync('swiftc', ['-O', swift, '-o', bin], { stdio: 'inherit' });
}

const run = spawnSync(bin, [ui, out, ...process.argv.slice(2)], { stdio: 'inherit' });
process.exit(run.status ?? 1);
