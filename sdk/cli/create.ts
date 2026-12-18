// ================================================ // CREATE
// deckling create <folder>: a new plugin in TypeScript from templates/plugin - manifest, icon, src/plugin.ts,
// package.json with build/dev/pack scripts, tsconfig.json on top of the SDK's. Asks for the name and the id on a
// terminal (--yes takes the defaults; --name and --id give them).
import fs from 'node:fs';
import path from 'node:path';
import process from 'node:process';
import { createInterface } from 'node:readline/promises';
import { fileURLToPath } from 'node:url';
import { CliError, bold, dim, ok } from './out';

const ID = /^[a-z][a-z0-9-]*(\.[a-z][a-z0-9-]*)+$/;

export interface CreateOptions {
  id?: string;
  name?: string;
  yes?: boolean;
}

/** Folder name -> part of an id: "My Clock" -> my-clock */
export const slug = (s: string): string =>
  s.toLowerCase().replace(/[^a-z0-9-]+/g, '-').replace(/^[^a-z]+/, '').replace(/-+$/, '').replace(/-{2,}/g, '-') || 'plugin';

/** Folder name -> name for people: "my-clock" -> My clock */
export const title = (s: string): string => {
  const t = s.replace(/[-_.]+/g, ' ').trim();
  return t ? t[0]!.toUpperCase() + t.slice(1) : 'My plugin';
};

function sdkPackage(): { version: string; devDependencies?: Record<string, string> } {
  return JSON.parse(fs.readFileSync(fileURLToPath(new URL('../package.json', import.meta.url)), 'utf8'));
}

/** Copy the template folder, filling in __NAME__-like marks. `gitignore` becomes `.gitignore` (npm drops dot files from packages) */
function copy(from: string, to: string, vars: Record<string, string>): string[] {
  const made: string[] = [];
  for (const e of fs.readdirSync(from, { withFileTypes: true })) {
    const src = path.join(from, e.name);
    const dst = path.join(to, e.name === 'gitignore' ? '.gitignore' : e.name);
    if (e.isDirectory()) {
      fs.mkdirSync(dst, { recursive: true });
      made.push(...copy(src, dst, vars));
    } else {
      let text = fs.readFileSync(src, 'utf8');
      for (const [k, v] of Object.entries(vars)) text = text.split(k).join(v);
      fs.writeFileSync(dst, text);
      made.push(dst);
    }
  }
  return made;
}

export async function create(folder: string | undefined, opt: CreateOptions): Promise<void> {
  const ask = process.stdin.isTTY && process.stdout.isTTY && !opt.yes;
  const rl = ask ? createInterface({ input: process.stdin, output: process.stdout }) : undefined;
  const question = async (q: string, def: string): Promise<string> => (rl ? (await rl.question(`${q} ${dim('(' + def + ')')} `)).trim() || def : def);
  try {
    if (!folder) {
      if (!rl) throw new CliError('Which folder? deckling create <folder>');
      folder = await question('Folder for the new plugin:', 'my-plugin');
    }
    const dir = path.resolve(folder);
    if (fs.existsSync(dir) && fs.readdirSync(dir).length) throw new CliError(`${dir} is not empty: pick a new folder`);
    const base = path.basename(dir);
    const name = opt.name ?? (await question('Name of the plugin:', title(base)));
    let id = opt.id ?? (await question('Id (reverse DNS, never changes):', `com.example.${slug(base)}`));
    while (!ID.test(id)) {
      if (!rl) throw new CliError(`"${id}" is not an id: lowercase reverse DNS, like com.example.${slug(base)}`);
      id = await question('Lowercase reverse DNS, like com.example.weather:', `com.example.${slug(base)}`);
    }
    if (id.startsWith('deckling.')) throw new CliError('Ids deckling.* are for the official plugins: take your own domain');

    const sdk = sdkPackage();
    fs.mkdirSync(dir, { recursive: true });
    copy(fileURLToPath(new URL('../templates/plugin', import.meta.url)), dir, {
      __PLUGIN_ID__: id,
      __PLUGIN_NAME__: name.replace(/["\\]/g, ''),
      __PACKAGE_NAME__: slug(base),
      __SDK_VERSION__: sdk.version,
      __TS_VERSION__: sdk.devDependencies?.typescript ?? '^7.1.2',
    });
    ok(`${bold(name)} (${id}) in ${dir}`);
    const rel = path.relative(process.cwd(), dir) || '.';
    console.log(`
Next:
  cd ${rel}
  npm install
  npm run dev        ${dim('# builds on every save and runs it in StreamDeck (Plugins → Developer mode)')}
  npm run pack       ${dim('# dist/' + (id.split('.').pop() ?? '') + '-0.1.0.deckling, to install from a file')}

The plugin's code is src/plugin.ts; what the app shows and runs is manifest.json.
All of it is explained in node_modules/@deckling/sdk/PLUGINS.md.`);
  } finally {
    rl?.close();
  }
}
