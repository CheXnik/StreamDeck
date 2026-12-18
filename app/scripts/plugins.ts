// Официальные плагины (../plugins/<имя>/) в файлы .deckling, пока нет SDK с его `pack` (этап 5): npm run plugins.
// Каждая папка с manifest.json - zip с её файлами (без скрытых), manifest.json - в корне архива.
// Результат - ../plugins/dist/<имя>-<версия>.deckling (в git не попадает); ставится в программе:
// вкладка «Плагины» → «Установить из файла…».
// Манифесты проверяет программа той же проверкой, что и при установке: cargo test official_plugins_are_valid
// (src-tauri/src/plugins.rs) - этот скрипт только упаковывает.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { zipSync, type Zippable } from 'fflate';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../../plugins');
const out = path.join(root, 'dist');
// одна и та же дата у всех файлов: архив из тех же файлов выходит байт в байт тем же
const MTIME = new Date('2026-01-01T00:00:00Z');

/** Файлы папки по путям с / (как внутри пакета), без скрытых */
function files(dir: string, base = ''): Zippable {
  const list: Zippable = {};
  for (const e of fs.readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
    if (e.name.startsWith('.')) continue;
    const rel = base ? base + '/' + e.name : e.name;
    if (e.isDirectory()) Object.assign(list, files(path.join(dir, e.name), rel));
    else if (e.isFile()) list[rel] = [fs.readFileSync(path.join(dir, e.name)), { mtime: MTIME }];
  }
  return list;
}

fs.mkdirSync(out, { recursive: true });
let n = 0;
for (const name of fs.readdirSync(root).sort()) {
  const dir = path.join(root, name);
  const manifest = path.join(dir, 'manifest.json');
  if (name === 'dist' || !fs.existsSync(manifest)) continue;
  const { id, version } = JSON.parse(fs.readFileSync(manifest, 'utf8')) as { id: string; version: string };
  // прошлые версии этого плагина - убрать, чтобы в dist лежала одна, свежая
  for (const old of fs.readdirSync(out)) if (old.startsWith(name + '-') && old.endsWith('.deckling')) fs.rmSync(path.join(out, old));
  const file = path.join(out, `${name}-${version}.deckling`);
  fs.writeFileSync(file, zipSync(files(dir), { level: 9 }));
  console.log(`${id} ${version} → ${path.relative(process.cwd(), file)} (${(fs.statSync(file).size / 1024).toFixed(1)} КБ)`);
  n++;
}
if (!n) {
  console.error(`В ${root} нет плагинов (папок с manifest.json)`);
  process.exit(1);
}
