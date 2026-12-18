// ================================================ // THE STREAMDECK APP
// `deckling dev` talks to the running app without a port and without the app watching the disk: it starts the app's
// own executable with `--dev-link <folder>` (or `--dev-reload <folder>` after a build). The app allows only one copy of
// itself, so that second start hands its arguments to the running copy and exits; the running copy links the folder
// (or reads it again) and restarts the plugin. If the app is not running, it starts with these arguments.
// The plugin's log is read from the app's technical log file, streamdeck.log (log.ts).
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import process from 'node:process';

/** The app's identifier: its folders and its single-instance socket are named after it */
export const APP_ID = 'local.streamdeck.host';
const MAC = process.platform === 'darwin';
const WIN = process.platform === 'win32';

/** Where the app keeps its settings (dev.json among them) and its technical log */
export function appPaths(): { config: string; log: string } {
  const home = os.homedir();
  if (MAC) {
    return {
      config: path.join(home, 'Library', 'Application Support', APP_ID),
      log: path.join(home, 'Library', 'Logs', APP_ID, 'streamdeck.log'),
    };
  }
  const roaming = process.env.APPDATA ?? path.join(home, 'AppData', 'Roaming');
  const local = process.env.LOCALAPPDATA ?? path.join(home, 'AppData', 'Local');
  return { config: path.join(roaming, APP_ID), log: path.join(local, APP_ID, 'logs', 'streamdeck.log') };
}

/** Developer mode of the app (dev.json, written by the app): undefined - the app never had it on */
export function devMode(): { on: boolean; folders: string[] } | undefined {
  try {
    const v = JSON.parse(fs.readFileSync(path.join(appPaths().config, 'dev.json'), 'utf8')) as { on?: boolean; folders?: string[] };
    return { on: !!v.on, folders: v.folders ?? [] };
  } catch {
    return undefined;
  }
}

export interface AppLocation {
  /** the .app bundle on macOS */
  bundle?: string;
  exe: string;
}

function macBundle(bundle: string): AppLocation | undefined {
  const dir = path.join(bundle, 'Contents', 'MacOS');
  for (const name of ['streamdeck', 'StreamDeck']) if (fs.existsSync(path.join(dir, name))) return { bundle, exe: path.join(dir, name) };
  return undefined;
}

/** Find the installed app: DECKLING_APP (the .app or the executable), else the usual places */
export function findApp(): AppLocation | undefined {
  const given = process.env.DECKLING_APP;
  if (given) return given.endsWith('.app') ? macBundle(given) : fs.existsSync(given) ? { exe: given } : undefined;
  if (MAC) {
    for (const b of ['/Applications/StreamDeck.app', path.join(os.homedir(), 'Applications', 'StreamDeck.app')]) {
      const found = macBundle(b);
      if (found) return found;
    }
    const r = spawnSync('mdfind', [`kMDItemCFBundleIdentifier == "${APP_ID}"`], { encoding: 'utf8' });
    for (const b of (r.stdout ?? '').split('\n').filter(Boolean)) {
      const found = macBundle(b);
      if (found) return found;
    }
    return undefined;
  }
  if (WIN) {
    const roots = [process.env.LOCALAPPDATA, process.env.ProgramFiles, process.env['ProgramFiles(x86)']].filter((r): r is string => !!r);
    for (const r of roots) {
      for (const name of ['streamdeck.exe', 'StreamDeck.exe']) {
        const exe = path.join(r, 'StreamDeck', name);
        if (fs.existsSync(exe)) return { exe };
      }
    }
  }
  return undefined;
}

/** The app is running: on macOS its single-instance socket exists (it is removed when the app quits) */
const macRunning = (): boolean => fs.existsSync(`/tmp/${APP_ID.replace(/[.-]/g, '_')}_si.sock`);

/**
 * Tell the app to link a plugin folder (`link`: also shows its window) or to read it again (`reload`).
 * Answer: `sent` - the running app got it; `started` - the app was not running and starts with it.
 */
export function tellApp(app: AppLocation, what: 'link' | 'reload', folder: string): Promise<'sent' | 'started'> {
  const args = [`--dev-${what}`, folder];
  // not running on macOS: start it through Launch Services, so that macOS sees StreamDeck itself (its permissions,
  // the Dock), and not a child of this terminal
  if (MAC && app.bundle && !macRunning()) {
    spawnSync('open', ['-a', app.bundle, '--args', '--dev-link', folder]);
    return Promise.resolve('started');
  }
  return new Promise((resolve, reject) => {
    const child = spawn(app.exe, args, { detached: true, stdio: 'ignore', windowsHide: true });
    // a second copy hands over its arguments and exits at once; one that keeps running became the app itself
    const timer = setTimeout(() => {
      child.unref();
      resolve('started');
    }, 8000);
    child.on('exit', () => {
      clearTimeout(timer);
      resolve('sent');
    });
    child.on('error', e => {
      clearTimeout(timer);
      reject(new Error(`${app.exe} did not start: ${e.message}`));
    });
  });
}
