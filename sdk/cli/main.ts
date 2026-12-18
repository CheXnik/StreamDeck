// ================================================ // deckling: THE COMMAND LINE OF THE SDK
// create, dev, build, validate, pack (PLUGINS.md, "SDK"). Each takes the plugin folder (the current one by default).
// catalog takes packages: the catalog of plugins the app offers (PLUGINS.md, "Catalog").
import fs from 'node:fs';
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { build } from './build';
import { catalog } from './catalog';
import { create } from './create';
import { dev } from './dev';
import { CliError, bold, dim, problems } from './out';
import { pack } from './pack';
import { validate } from './validate';

const HELP = `${bold('deckling')} — plugins for the StreamDeck app

  deckling create <folder>   a new plugin in TypeScript          --name <text> --id <id> --yes
  deckling dev [folder]      run it in StreamDeck from its folder: rebuild and reload on save, its log here
  deckling build [folder]    check the types, bundle src/plugin.ts into the manifest's "main"
  deckling validate [folder] check manifest.json and the files it names
  deckling pack [folder]     build and pack into <name>-<version>.deckling       --out <dir> (dist/)
  deckling catalog <.deckling files or folders>   make or update a catalog        --out <catalog.json> --url <where the files are>

  --no-check   build without checking the types (build, dev, pack)
  --no-build   pack the code as it is (pack)

${dim('The folder is the current one if not given. Everything about plugins: PLUGINS.md in this package.')}`;

function version(): string {
  return (JSON.parse(fs.readFileSync(fileURLToPath(new URL('../package.json', import.meta.url)), 'utf8')) as { version: string }).version;
}

async function main(argv: string[]): Promise<void> {
  const { values, positionals } = parseArgs({
    args: argv,
    allowPositionals: true,
    options: {
      help: { type: 'boolean', short: 'h' },
      version: { type: 'boolean', short: 'v' },
      'no-check': { type: 'boolean' },
      'no-build': { type: 'boolean' },
      out: { type: 'string' },
      url: { type: 'string' },
      id: { type: 'string' },
      name: { type: 'string' },
      yes: { type: 'boolean', short: 'y' },
    },
  });
  const [cmd, folder, ...extra] = positionals;
  if (values.version) return console.log(version());
  if (values.help || !cmd || cmd === 'help') return console.log(HELP);
  if (cmd === 'catalog') return catalog(positionals.slice(1), { out: values.out, url: values.url });
  if (extra.length) throw new CliError(`Too many arguments: ${extra.join(' ')}. One folder at a time.`);
  const check = !values['no-check'];
  switch (cmd) {
    case 'create': return create(folder, { id: values.id, name: values.name, yes: values.yes });
    case 'dev': return dev(folder, { check });
    case 'build': return build(folder, { check });
    case 'validate': return validate(folder);
    case 'pack': return pack(folder, { check, out: values.out, build: !values['no-build'] });
    default: throw new CliError(`No command "${cmd}". deckling --help lists them.`);
  }
}

main(process.argv.slice(2)).catch((e: unknown) => {
  if (e instanceof CliError) {
    if (e.details.length) problems(e.message, e.details);
    else if (e.message) problems(e.message, []);
  } else if (e instanceof Error && 'code' in e && String(e.code).startsWith('ERR_PARSE_ARGS')) {
    problems(e.message + '. deckling --help lists the commands.', []);
  } else {
    console.error(e);
  }
  process.exitCode = 1;
});
