// ================================================ // THE PLUGIN FOLDER
// A plugin is a folder with manifest.json at its root (PLUGINS.md, "A plugin"). Commands take its path (the current
// folder if none) and read its files only by package paths: '/' between parts, no '..', nothing outside the folder.
import fs from 'node:fs';
import path from 'node:path';
import { CliError } from './out';
import type { Files, MManifest } from './rules';

export interface Project {
  dir: string;
  /** manifest.json as JSON: its shape is checked by `validate`, not here */
  manifest: MManifest & { name: unknown; [k: string]: unknown };
}

/** A package path: parts with '/', no empty, '.' or '..' parts, no backslash, not absolute (archive_path_ok in plugins.rs) */
export const isPackagePath = (p: string): boolean =>
  !!p && !p.includes('\\') && !p.startsWith('/') && !/^[A-Za-z]:/.test(p) && p.split('/').every(s => s && s !== '.' && s !== '..');

export function readProject(dir = '.'): Project {
  const abs = path.resolve(dir);
  const file = path.join(abs, 'manifest.json');
  let text: string;
  try {
    text = fs.readFileSync(file, 'utf8');
  } catch {
    throw new CliError(`There is no manifest.json in ${abs}: is this a plugin folder? A new one: deckling create <folder>`);
  }
  try {
    return { dir: abs, manifest: JSON.parse(text) };
  } catch (e) {
    throw new CliError(`manifest.json is not JSON: ${(e as Error).message}`);
  }
}

/** The plugin's files by package path, from the disk */
export function diskFiles(dir: string): Files {
  return p => {
    if (!isPackagePath(p)) return undefined;
    try {
      const f = path.join(dir, ...p.split('/'));
      return fs.statSync(f).isFile() ? fs.readFileSync(f) : undefined;
    } catch {
      return undefined;
    }
  };
}

/** Where the code goes: `main` of the manifest, plugin.js if it has none (then nothing is built) */
export const mainOf = (p: Project): string | undefined => (typeof p.manifest.main === 'string' ? p.manifest.main : undefined);

/** The TypeScript entry of the code: src/plugin.ts (or .js) */
export function entryOf(p: Project): string {
  for (const name of ['src/plugin.ts', 'src/plugin.tsx', 'src/plugin.js']) {
    const f = path.join(p.dir, name);
    if (fs.existsSync(f)) return f;
  }
  throw new CliError(`The manifest has "main": "${mainOf(p)}", but there is no src/plugin.ts to build it from`);
}

/** id and version as text for messages: com.example.weather 1.0.0 */
export const label = (p: Project): string => `${String(p.manifest.id)} ${String(p.manifest.version)}`;
