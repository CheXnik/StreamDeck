// Плагины, вшитые в программу (src-tauri/src/shipped.rs): Claude Code и Raycast - с 0.17.0 это плагины Deckling.
// Запускается сам перед `tauri build` (beforeBuildCommand в tauri.conf.json, npm run shipped): собирает их SDK-ом
// (npm run shipped в корне → deckling pack в plugins/dist) и кладёт .deckling в src-tauri/shipped/ со списком list.json.
// build.rs вкладывает их в программу. Старые стираются до сборки: упадёт сборка плагинов - упадёт и сборка программы,
// а не выйдет программа с прошлыми плагинами.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

/** Какие плагины вшиты: папка в plugins/ (имя файла .deckling - последняя часть id, как у deckling pack) */
const SHIPPED = ['claude-code', 'raycast'];

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const dist = path.join(root, 'plugins', 'dist');
const outDir = path.resolve(here, '../src-tauri/shipped');
fs.mkdirSync(outDir, { recursive: true });
for (const f of fs.readdirSync(outDir)) if (f.endsWith('.deckling') || f === 'list.json') fs.rmSync(path.join(outDir, f));

if (!fs.existsSync(path.join(root, 'node_modules', '.bin', 'deckling'))) {
  console.error('Нет SDK плагинов: в корне проекта нужен npm install (workspaces: sdk, plugins). Без него Claude Code и Raycast не вшить.');
  process.exit(1);
}
execFileSync('npm', ['run', 'shipped'], { cwd: root, stdio: 'inherit', shell: process.platform === 'win32' });

const files: string[] = [];
for (const name of SHIPPED) {
  const found = fs.readdirSync(dist).filter(f => f.startsWith(name + '-') && f.endsWith('.deckling'));
  if (found.length !== 1) throw new Error(`в ${dist} не один ${name}-*.deckling: ${found.join(', ') || 'ни одного'}`);
  fs.copyFileSync(path.join(dist, found[0]!), path.join(outDir, found[0]!));
  files.push(found[0]!);
}
fs.writeFileSync(path.join(outDir, 'list.json'), JSON.stringify(files, null, 2) + '\n');
console.log('Вшитые плагины: ' + files.join(', '));
