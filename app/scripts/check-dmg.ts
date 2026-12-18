// ================================================ // ПРОВЕРКА ОКНА УСТАНОВЩИКА (DMG)
// Значки в окне .dmg расставляет Finder: сборка открывает образ и AppleScript-ом двигает значки (create-dmg в Tauri),
// Finder записывает места в .DS_Store образа. Иногда он записывает не то: значок программы съезжает с подложки
// (так было с 0.1.0 и 0.8.0, остальные сборки ровные). Заметно это только при установке, поэтому после сборки
// образ проверяется: места значков из .DS_Store сверяются с bundle.macOS.dmg в tauri.conf.json. Не совпали -
// образ собирается заново (`tauri bundle --bundles app,dmg`: код не компилируется, только упаковка), не больше TRIES раз.
// Именно app,dmg: с одним dmg Tauri после упаковки стирает bundle/macos/StreamDeck.app как промежуточный.
//
// Запуск: `npx tsx scripts/check-dmg.ts` (сам идёт после `tauri build` в `npm run build`). Не macOS - ничего не делает.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const TRIES = 2;
const app = join(dirname(fileURLToPath(import.meta.url)), '..');
const conf = JSON.parse(readFileSync(join(app, 'src-tauri/tauri.conf.json'), 'utf8'));
const dmgConf = conf.bundle?.macOS?.dmg;

if (process.platform !== 'darwin') process.exit(0);
if (!dmgConf?.appPosition || !dmgConf?.applicationFolderPosition) {
  console.log('check-dmg: в tauri.conf.json не заданы места значков - сверять не с чем');
  process.exit(0);
}

type Place = { x: number; y: number };
const want: Record<string, Place> = {
  [`${conf.productName}.app`]: dmgConf.appPosition,
  Applications: dmgConf.applicationFolderPosition,
};
const dir = join(app, 'src-tauri/target/release/bundle/dmg');

function findDmg(): string {
  const name = readdirSync(dir).find(f => f.startsWith(`${conf.productName}_${conf.version}_`) && f.endsWith('.dmg'));
  if (!name) throw new Error(`нет образа ${conf.productName}_${conf.version}_*.dmg в ${dir}`);
  return join(dir, name);
}

// Места значков из .DS_Store: запись «Iloc» = имя (длина uint32 + UTF-16BE), 'Iloc', 'blob', длина, x uint32, y uint32
function iconPlaces(ds: Buffer): Record<string, Place> {
  const out: Record<string, Place> = {};
  for (let i = ds.indexOf('Iloc'); i >= 0; i = ds.indexOf('Iloc', i + 4)) {
    if (ds.toString('latin1', i + 4, i + 8) !== 'blob') continue;
    for (let n = 1; n <= 255 && i - 4 - 2 * n >= 0; n++) {
      const at = i - 4 - 2 * n;
      if (ds.readUInt32BE(at) !== n) continue;
      const name = Buffer.from(ds.subarray(at + 4, i)).swap16().toString('utf16le');
      out[name] = { x: ds.readUInt32BE(i + 12), y: ds.readUInt32BE(i + 16) };
      break;
    }
  }
  return out;
}

// Смонтировать образ только для чтения, без окна Finder, прочитать .DS_Store, отмонтировать
function readPlaces(dmg: string): Record<string, Place> {
  const mnt = mkdtempSync(join(tmpdir(), 'check-dmg-'));
  execFileSync('hdiutil', ['attach', '-readonly', '-nobrowse', '-noautoopen', '-noverify', '-mountpoint', mnt, dmg], { stdio: 'ignore' });
  try {
    return iconPlaces(readFileSync(join(mnt, '.DS_Store')));
  } finally {
    execFileSync('hdiutil', ['detach', mnt, '-force'], { stdio: 'ignore' });
    rmSync(mnt, { recursive: true, force: true });
  }
}

// Что не на своём месте: пусто - всё ровно
function wrong(places: Record<string, Place>): string[] {
  return Object.entries(want)
    .filter(([name, p]) => places[name]?.x !== p.x || places[name]?.y !== p.y)
    .map(([name, p]) => `${name}: ${places[name] ? `${places[name].x},${places[name].y}` : 'нет'} вместо ${p.x},${p.y}`);
}

for (let attempt = 0; ; attempt++) {
  const dmg = findDmg();
  const bad = wrong(readPlaces(dmg));
  if (!bad.length) {
    console.log(`check-dmg: значки в окне ${dmg.split('/').pop()} на своих местах`);
    break;
  }
  console.log(`check-dmg: Finder сбил раскладку окна установщика (${bad.join('; ')})`);
  if (attempt >= TRIES) {
    console.error(`check-dmg: за ${TRIES} пересборки образа раскладка не выправилась - окно установщика будет кривым`);
    process.exit(1);
  }
  console.log('check-dmg: собираю образ заново (код не компилируется, только упаковка)…');
  execFileSync('npx', ['tauri', 'bundle', '--bundles', 'app,dmg'], { cwd: app, stdio: 'inherit' });
}
