// Прошивка платы внутрь программы. Запускается сам перед `tauri build` (beforeBuildCommand в tauri.conf.json, npm run firmware):
// собирает прошивку PlatformIO и кладёт её образы в src-tauri/firmware/ вместе со списком images.json.
// build.rs вкладывает их в программу, и окно прошивает плату само (вкладка «Плата» → «Прошивка платы»).
// Каждая сборка программы несёт свежую прошивку: старые образы стираются до сборки, а без PlatformIO сборка падает.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ENV = 'esp32c3';
const here = path.dirname(fileURLToPath(import.meta.url));
const fwDir = path.resolve(here, '../../firmware');
const outDir = path.resolve(here, '../src-tauri/firmware');
fs.mkdirSync(outDir, { recursive: true });

// pio обычно не в PATH: он лежит в ~/.platformio (на Windows - penv\Scripts\pio.exe)
function findPio(): string | null {
  const home = os.homedir();
  const known = [process.env.PIO, path.join(home, '.platformio/penv/bin/pio'), path.join(home, '.platformio/penv/Scripts/pio.exe')];
  const found = known.find(p => p && fs.existsSync(p));
  if (found) return found;
  try {
    execFileSync(process.platform === 'win32' ? 'where' : 'which', ['pio'], { stdio: 'ignore' });
    return 'pio';
  } catch {
    return null;
  }
}

// Первый раздел программы в таблице разделов: туда PlatformIO кладёт firmware.bin. Запись таблицы - 32 байта:
// 0xAA 0x50, тип (0 - программа), подтип, адрес, размер, имя
function appOffset(partitions: string): number {
  const d = fs.readFileSync(partitions);
  for (let i = 0; i + 32 <= d.length && d[i] === 0xaa && d[i + 1] === 0x50; i += 32) {
    if (d[i + 2] === 0) return d.readUInt32LE(i + 4);
  }
  throw new Error('в ' + partitions + ' нет раздела для программы');
}

// Старое стираем сразу: если дальше что-то упадёт, в программу не попадёт прошлая прошивка
for (const f of fs.readdirSync(outDir)) {
  if (f.endsWith('.bin') || f === 'images.json') fs.rmSync(path.join(outDir, f));
}

const pio = findPio();
if (!pio) {
  console.error('PlatformIO не найден: без него прошивку в программу не вложить. Поставь PlatformIO (расширение для VS Code ' +
    'или pip install platformio) или укажи путь к pio в переменной PIO.');
  process.exit(1);
}
execFileSync(pio, ['run', '-e', ENV], { cwd: fwDir, stdio: 'inherit' });

// что PlatformIO собрал и куда это писать (pio project metadata)
interface PioMeta { prog_path: string; extra: { flash_images: { offset: string; path: string }[] } }
const meta: PioMeta = JSON.parse(execFileSync(pio, ['project', 'metadata', '-e', ENV, '--json-output'], { cwd: fwDir, encoding: 'utf8' }))[ENV];
const app = meta.prog_path.replace(/\.elf$/, '.bin');
const images = meta.extra.flash_images.map(i => ({ offset: parseInt(i.offset, 16), src: i.path }));
const table = images.find(i => path.basename(i.src) === 'partitions.bin');
if (!table) throw new Error('PlatformIO не назвал таблицу разделов (partitions.bin)');
images.push({ offset: appOffset(table.src), src: app });
images.sort((a, b) => a.offset - b.offset);

for (const i of images) fs.copyFileSync(i.src, path.join(outDir, path.basename(i.src)));
const list = {
  built: Math.round(fs.statSync(app).mtimeMs), // когда собрана прошивка - окно покажет дату
  images: images.map(i => ({ offset: i.offset, file: path.basename(i.src) })),
};
fs.writeFileSync(path.join(outDir, 'images.json'), JSON.stringify(list, null, 2) + '\n');

const sha = fs.readFileSync(app).subarray(0xb0, 0xb8).toString('hex'); // как поле fw платы
const kb = (n: number) => Math.round(n / 1024) + ' КБ';
console.log('Прошивка для программы: сборка ' + sha + ', ' +
  images.map(i => path.basename(i.src) + ' @0x' + i.offset.toString(16) + ' (' + kb(fs.statSync(i.src).size) + ')').join(', '));
