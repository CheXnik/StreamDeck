// ================================================ // BUILD
// src/plugin.ts and everything it imports -> one ES module, `main` of the manifest (PLUGINS.md, "Code: building"):
// esbuild with format esm, platform neutral, target es2023, '@deckling/sdk' left outside (the app gives it), no
// minification, source map inline without the sources: errors in the app's log point into the TypeScript, and the
// package still carries no source code. Before that the types are checked with the plugin's own TypeScript (tsc
// --noEmit): esbuild only strips them.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import process from 'node:process';
import * as esbuild from 'esbuild';
import { CliError, dim, info, kb, ok, warn } from './out';
import { entryOf, label, mainOf, readProject, type Project } from './project';
import { validateProject } from './validate';

/** The host refuses bigger code (MAX_MAIN in app/src-tauri/src/host/mod.rs) */
const MAX_MAIN = 20 << 20;
export const SDK = '@deckling/sdk';

export interface BuildOptions {
  /** check the types (default) */
  check?: boolean;
}

export function esbuildOptions(p: Project): esbuild.BuildOptions & { metafile: true } {
  return {
    entryPoints: [entryOf(p)],
    outfile: path.join(p.dir, mainOf(p)!),
    bundle: true,
    format: 'esm',
    platform: 'neutral',
    target: 'es2023',
    mainFields: ['module', 'main'], // npm packages: platform neutral looks at none by default
    external: [SDK],
    minify: false,
    sourcemap: 'inline',
    sourcesContent: false,
    legalComments: 'none',
    charset: 'utf8',
    logLevel: 'silent',
    metafile: true,
  };
}

const where = (m: esbuild.Message): string =>
  m.location ? `${m.location.file}:${m.location.line}:${m.location.column + 1}: ${m.text}` : m.text;

/** Messages of a failed esbuild run, for people */
export const buildErrors = (e: unknown): string[] =>
  e && typeof e === 'object' && 'errors' in e ? (e as esbuild.BuildFailure).errors.map(where) : [String(e)];

/** After a build: only '@deckling/sdk' may stay outside, and the host takes at most MAX_MAIN */
export function checkOutput(p: Project, meta: esbuild.Metafile): number {
  const out = Object.entries(meta.outputs).find(([f]) => path.resolve(f) === path.join(p.dir, mainOf(p)!))?.[1];
  const outside = (out?.imports ?? []).filter(i => i.external && i.path !== SDK).map(i => i.path);
  if (outside.length) {
    throw new CliError(`${mainOf(p)} imports ${outside.join(', ')}: plugin code can import only ${SDK}, everything else is bundled into it`);
  }
  const size = out?.bytes ?? 0;
  if (size > MAX_MAIN) throw new CliError(`${mainOf(p)} is ${kb(size)}, the app takes at most ${MAX_MAIN >> 20} MB`);
  return size;
}

/** tsc of the plugin itself: undefined - TypeScript is not installed there or there is no tsconfig.json */
export function findTsc(dir: string): string | undefined {
  if (!fs.existsSync(path.join(dir, 'tsconfig.json'))) return undefined;
  try {
    const req = createRequire(path.join(dir, 'package.json'));
    const pkgFile = req.resolve('typescript/package.json');
    const bin = (JSON.parse(fs.readFileSync(pkgFile, 'utf8')) as { bin?: { tsc?: string } }).bin?.tsc;
    return bin ? path.join(path.dirname(pkgFile), bin) : undefined;
  } catch {
    return undefined;
  }
}

/** tsc --noEmit: the errors as lines; [] - none */
export function typecheck(dir: string, tsc: string): Promise<string[]> {
  return new Promise(resolve => {
    const child = spawn(process.execPath, [tsc, '--noEmit', '--pretty', 'false', '-p', dir], { cwd: dir });
    let text = '';
    child.stdout.on('data', d => (text += d));
    child.stderr.on('data', d => (text += d));
    child.on('error', e => resolve([`tsc did not start: ${e.message}`]));
    child.on('close', code => resolve(code === 0 ? [] : text.split('\n').map(l => l.trimEnd()).filter(Boolean)));
  });
}

/** Build the code of a plugin folder. Answer: the size of the code; undefined - the plugin has no code */
export async function buildProject(p: Project, opt: BuildOptions = {}): Promise<number | undefined> {
  validateProject(p, { code: false });
  const main = mainOf(p);
  if (!main) {
    info(dim(`${label(p)}: no "main" in the manifest — templates only, nothing to build`));
    return undefined;
  }
  if (opt.check !== false) {
    const tsc = findTsc(p.dir);
    if (!tsc) {
      warn('types are not checked: ' + (fs.existsSync(path.join(p.dir, 'tsconfig.json'))
        ? 'TypeScript is not installed for this plugin (npm install --save-dev typescript)' : 'there is no tsconfig.json'));
    } else {
      const errors = await typecheck(p.dir, tsc);
      if (errors.length) throw new CliError('Type errors (deckling build --no-check builds anyway):', errors);
    }
  }
  let result: esbuild.BuildResult<{ metafile: true }>;
  try {
    result = await esbuild.build(esbuildOptions(p));
  } catch (e) {
    throw new CliError(`${main} is not built:`, buildErrors(e));
  }
  return checkOutput(p, result.metafile);
}

/** deckling build [folder] */
export async function build(dir: string | undefined, opt: BuildOptions): Promise<void> {
  const p = readProject(dir);
  const size = await buildProject(p, opt);
  if (size !== undefined) ok(`${label(p)}: ${mainOf(p)} (${kb(size)})`);
}
