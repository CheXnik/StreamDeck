// ================================================ // DEV
// deckling dev [folder]: the plugin from its folder in the running StreamDeck, without installing it.
//   1. builds the code and links the folder to the app (`--dev-link`, app.ts): the app shows its Plugins tab with it;
//   2. rebuilds on every save of the sources (esbuild watch) and of the manifest, icons and other files, checks the
//      manifest and asks the app to read the folder again and restart the plugin (`--dev-reload`);
//   3. checks the types after every build, without holding up the reload;
//   4. prints the plugin's log (log.ts) until Ctrl+C. The folder stays linked: the app's Plugins tab unlinks it.
// The app loads linked folders only in its developer mode (Plugins → Developer mode).
import fs from 'node:fs';
import path from 'node:path';
import process from 'node:process';
import * as esbuild from 'esbuild';
import { DEV_SINCE, appPaths, devMode, findApp, logMark, older, startedVersion, tellApp, waitAnswer } from './app';
import { buildErrors, checkOutput, esbuildOptions, findTsc, typecheck } from './build';
import { follow, stamp } from './log';
import { CliError, bold, dim, green, info, kb, red, yellow } from './out';
import { diskFiles, label, mainOf, readProject } from './project';
import { checkManifest } from './validate';

export interface DevOptions {
  /** check the types after each build (default) */
  check?: boolean;
}

/** The app did not write that it took the folder: an old StreamDeck, or none running */
function noAnswer(): string {
  const v = startedVersion();
  if (v && older(v, DEV_SINCE)) {
    return red(`— StreamDeck ${v} did not take it: developer mode needs StreamDeck ${DEV_SINCE} or newer. `
      + 'Install the new one, quit the old one (tray → Quit) and run deckling dev again');
  }
  return yellow(`— StreamDeck did not answer (nothing about this folder in its log ${appPaths().log}). `
    + 'Is it running? The folder can also be linked by hand: Plugins → Link a folder…');
}

export async function dev(dir: string | undefined, opt: DevOptions): Promise<void> {
  let p = readProject(dir);
  const id = String(p.manifest.id);
  const main = mainOf(p);
  const app = findApp();
  info(bold(`deckling dev — ${label(p)}`) + dim(` (${p.dir})`));
  if (!app) {
    info(yellow('StreamDeck is not found (set DECKLING_APP to the app): the plugin is built and checked, but not loaded'));
  }

  let linked = false;
  let devOff = false;
  /** Check the manifest; fine - the app reads the folder again */
  const reload = async (why: string) => {
    const problems = checkManifest(p.manifest, diskFiles(p.dir));
    if (problems.length) {
      info(stamp(red('manifest.json: ') + problems.join('\n  ')));
      return;
    }
    if (!app) return info(stamp(green(why)));
    const what = linked ? 'reload' : 'link';
    try {
      const mark = logMark();
      const r = await tellApp(app, what, p.dir);
      // the app answers in its log; a start takes longer than a running app does
      if (await waitAnswer(what, p.dir, mark, r === 'started' ? 20000 : 4000)) {
        info(stamp(green(why) + dim(linked ? ' — reloaded in StreamDeck' : r === 'started' ? ' — StreamDeck started with it' : ' — linked to StreamDeck')));
        linked = true;
      } else {
        info(stamp(green(why) + ' ' + noAnswer()));
      }
    } catch (e) {
      info(stamp(red((e as Error).message)));
    }
    const mode = devMode();
    if (!mode?.on && !devOff) info(yellow('Developer mode is off in StreamDeck: turn it on in Plugins → Developer mode, then the folder loads'));
    devOff = !mode?.on;
  };

  // ---------- the code: esbuild watch ----------
  let ctx: esbuild.BuildContext | undefined;
  if (main) {
    const tsc = opt.check === false ? undefined : findTsc(p.dir);
    if (opt.check !== false && !tsc) info(yellow('Types are not checked: no TypeScript or no tsconfig.json in the plugin folder'));
    let checking = false;
    const types = async () => {
      if (!tsc || checking) return;
      checking = true;
      const errors = await typecheck(p.dir, tsc);
      checking = false;
      if (errors.length) info(stamp(red('type errors:') + '\n  ' + errors.join('\n  ')));
    };
    ctx = await esbuild.context({
      ...esbuildOptions(p),
      plugins: [{
        name: 'deckling-dev',
        setup(b) {
          b.onEnd(async r => {
            if (r.errors.length) return info(stamp(red(`${main} is not built:`) + '\n  ' + buildErrors(r).join('\n  ')));
            try {
              const size = checkOutput(p, r.metafile!);
              await reload(`built ${main} (${kb(size)})`);
            } catch (e) {
              info(stamp(red(e instanceof Error ? e.message : String(e))));
            }
            void types();
          });
        },
      }],
    });
    await ctx.watch();
  } else {
    await reload('templates only, nothing to build');
  }

  // ---------- the manifest, icons, images: anything but the sources and what the build writes ----------
  let timer: NodeJS.Timeout | undefined;
  const skip = (rel: string) => {
    const top = rel.split(/[\\/]/)[0] ?? '';
    return top.startsWith('.') || ['src', 'node_modules', 'dist', 'package.json', 'package-lock.json'].includes(top) || rel === main || /^tsconfig/.test(top);
  };
  let files: fs.FSWatcher | undefined;
  try {
    files = fs.watch(p.dir, { recursive: true }, (_, name) => {
      if (!name || skip(String(name))) return;
      clearTimeout(timer);
      timer = setTimeout(() => {
        try {
          const next = readProject(p.dir);
          if (next.manifest.id !== id || mainOf(next) !== main) {
            info(stamp(yellow('the manifest changed "id" or "main": restart deckling dev')));
          }
          p = next;
          void reload(`${String(name)} changed`);
        } catch (e) {
          info(stamp(red(e instanceof CliError ? e.message : String(e))));
        }
      }, 150);
    });
  } catch {
    info(yellow('This system cannot watch the folder: only the sources are rebuilt on save'));
  }

  // ---------- the log ----------
  const log = appPaths().log;
  const stopLog = follow(log, id, s => info(s));
  info(dim(`Watching ${path.relative(process.cwd(), p.dir) || '.'}; the plugin's log follows. Ctrl+C stops.`));

  await new Promise<void>(resolve => {
    const stop = () => {
      process.off('SIGINT', stop);
      process.off('SIGTERM', stop);
      resolve();
    };
    process.on('SIGINT', stop);
    process.on('SIGTERM', stop);
  });
  stopLog();
  files?.close();
  await ctx?.dispose();
  info(dim('\nStopped.' + (linked ? ' The folder stays linked to StreamDeck: unlink it in Plugins → its card.' : '')));
}

