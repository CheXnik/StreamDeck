// Builds the package into dist/ (npm run build; the root `npm install` runs it too):
//   - dist/index.d.ts, dist/globals.d.ts - the API types (src/). src/api.ts takes Action and its parts from the app
//     (app/src/gen, generated from the app's Rust code by ts-rs): a published package cannot reach into the app,
//     so those files are copied into dist/gen/ and the imports are pointed there;
//   - dist/cli.js - the command line (cli/*.ts) in one file; its npm dependencies stay outside.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const gen = path.resolve(root, '../app/src/gen');
const dist = path.join(root, 'dist');
const FROM_APP = /(['"])\.\.\/\.\.\/app\/src\/gen\/([\w/]+)\1/g;
const IMPORT = /from\s+(['"])(\.{1,2}\/[\w/]+)\1/g;

fs.rmSync(dist, { recursive: true, force: true });
fs.mkdirSync(path.join(dist, 'gen'), { recursive: true });

// ---------- types ----------
const api = fs.readFileSync(path.join(root, 'src/api.ts'), 'utf8');
const wanted = [...api.matchAll(FROM_APP)].map(m => m[2]!);
if (!wanted.length) throw new Error('src/api.ts imports nothing from app/src/gen: is this the right file?');
fs.writeFileSync(path.join(dist, 'index.d.ts'), api.replace(FROM_APP, (_, q: string, name: string) => `${q}./gen/${name}${q}`));
fs.copyFileSync(path.join(root, 'src/globals.d.ts'), path.join(dist, 'globals.d.ts'));

// the generated files and everything they import, as .d.ts (they hold only types)
const seen = new Set<string>();
const queue = [...wanted];
while (queue.length) {
  const name = queue.pop()!;
  if (seen.has(name)) continue;
  seen.add(name);
  const file = path.join(gen, name + '.ts');
  if (!fs.existsSync(file)) throw new Error(`${file} is missing: run cargo test in app/src-tauri to generate the types`);
  const text = fs.readFileSync(file, 'utf8');
  const out = path.join(dist, 'gen', name + '.d.ts');
  fs.mkdirSync(path.dirname(out), { recursive: true });
  fs.writeFileSync(out, text);
  for (const m of text.matchAll(IMPORT)) queue.push(path.posix.join(path.posix.dirname(name), m[2]!));
}

// ---------- command line ----------
await build({
  entryPoints: [path.join(root, 'cli/main.ts')],
  outfile: path.join(dist, 'cli.js'),
  bundle: true,
  platform: 'node',
  format: 'esm',
  target: 'node20',
  packages: 'external',
  sourcemap: 'linked',
  logLevel: 'warning',
});

console.log(`@deckling/sdk → dist/ (types with ${seen.size} files from app/src/gen, cli.js)`);
