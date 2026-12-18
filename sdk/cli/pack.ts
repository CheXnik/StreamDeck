// ================================================ // PACK
// The plugin folder -> <last part of the id>-<version>.deckling: a zip with manifest.json at its root (PLUGINS.md, "Package").
// Builds the code first. What does not go in: hidden files, node_modules, the sources and the tooling
// (src/, test/, dist/, package.json, lock files, tsconfig*.json, *.ts, *.map, *.md): the package carries the built
// plugin.js, the manifest, icons and whatever else the plugin reads at run time (images/…).
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { zipSync, type Zippable } from 'fflate';
import { buildProject, type BuildOptions } from './build';
import { CliError, kb, ok } from './out';
import { label, readProject, type Project } from './project';
import { validateProject } from './validate';

const MAX_UNPACKED = 20 << 20;
const MAX_FILES = 1000;
const MAX_MANIFEST = 256 << 10;
// the same date on every file: a package of the same files is the same bytes
const MTIME = new Date('2026-01-01T00:00:00Z');

const TOP_SKIP = new Set(['node_modules', 'src', 'test', 'tests', 'dist', 'package.json', 'package-lock.json', 'pnpm-lock.yaml', 'yarn.lock', 'bun.lockb']);
const skipFile = (name: string): boolean => /\.([mc]?ts|tsx|map|md)$/i.test(name) || /^tsconfig.*\.json$/.test(name);

/** Files of the package by their paths inside it, sorted */
export function packageFiles(dir: string, skip: string[] = []): Map<string, Uint8Array> {
  const out = new Map<string, Uint8Array>();
  const walk = (d: string, base: string) => {
    for (const e of fs.readdirSync(d, { withFileTypes: true }).sort((a, b) => (a.name < b.name ? -1 : 1))) {
      const abs = path.join(d, e.name);
      if (e.name.startsWith('.') || e.name === 'node_modules' || skip.includes(abs)) continue;
      if (!base && TOP_SKIP.has(e.name)) continue;
      const rel = base ? `${base}/${e.name}` : e.name;
      if (e.isDirectory()) walk(abs, rel);
      else if (e.isFile() && !skipFile(e.name)) out.set(rel, fs.readFileSync(abs));
      else if (e.isSymbolicLink()) throw new CliError(`${rel} is a link: a package cannot hold links`);
    }
  };
  walk(dir, '');
  return out;
}

/** The package limits of the app (read_package in plugins.rs) */
export function checkLimits(files: Map<string, Uint8Array>): void {
  if (files.size > MAX_FILES) throw new CliError(`The package would have ${files.size} files, the app takes at most ${MAX_FILES}`);
  const total = [...files.values()].reduce((n, b) => n + b.length, 0);
  if (total > MAX_UNPACKED) throw new CliError(`The package would be ${kb(total)} unpacked, the app takes at most ${MAX_UNPACKED >> 20} MB`);
  const manifest = files.get('manifest.json');
  if (!manifest) throw new CliError('There is no manifest.json at the root of the folder');
  if (manifest.length > MAX_MANIFEST) throw new CliError(`manifest.json is ${kb(manifest.length)}, the app takes at most ${MAX_MANIFEST >> 10} KB`);
}

/** The package file is named by the last part of the id: deckling.obsidian -> obsidian-1.1.0.deckling */
export const fileName = (p: Project): string => String(p.manifest.id).split('.').pop() || 'plugin';

export interface PackOptions extends BuildOptions {
  /** folder for the .deckling; dist/ in the plugin folder by default */
  out?: string;
  /** do not build the code first: pack plugin.js as it is */
  build?: boolean;
}

export async function packProject(p: Project, opt: PackOptions = {}): Promise<string> {
  if (opt.build !== false) await buildProject(p, opt);
  validateProject(p);
  const out = path.resolve(p.dir, opt.out ?? 'dist');
  const files = packageFiles(p.dir, [out]);
  checkLimits(files);
  const zip: Zippable = {};
  for (const [rel, data] of files) zip[rel] = [data, { mtime: MTIME }];
  const bytes = zipSync(zip, { level: 9 });
  const name = fileName(p);
  fs.mkdirSync(out, { recursive: true });
  // earlier versions of this plugin: only the fresh one stays
  for (const old of fs.readdirSync(out)) if (old.startsWith(name + '-') && old.endsWith('.deckling')) fs.rmSync(path.join(out, old));
  const file = path.join(out, `${name}-${String(p.manifest.version)}.deckling`);
  fs.writeFileSync(file, bytes);
  const sha = createHash('sha256').update(bytes).digest('hex');
  ok(`${label(p)} → ${path.relative(process.cwd(), file) || file} (${kb(bytes.length)}, ${files.size} files, sha256 ${sha})`);
  return file;
}

/** deckling pack [folder] */
export async function pack(dir: string | undefined, opt: PackOptions): Promise<void> {
  await packProject(readProject(dir), opt);
}
