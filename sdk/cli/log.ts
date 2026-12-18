// ================================================ // THE PLUGIN'S LOG IN THE TERMINAL
// The app writes its technical log to streamdeck.log, one entry per line (a message may go on over several lines):
//   2026-12-18 14:02:07.630 INFO  [plugin:com.example.counter] count 3
//   2026-12-18 14:02:07.102 INFO  [plugin] com.example.counter 0.1.0: process started
// `dev` follows the file (fs.watch: woken by the system when it grows, not by polling) and prints the entries of one
// plugin: `plugin:<id>` (sd.log, console, the process's stderr) and the app's own `plugin` entries about it.
// The file is renamed to streamdeck.1.log at 2 MB and a new one begins: then reading starts over.
import fs from 'node:fs';
import path from 'node:path';
import { clock, cyan, dim, red, yellow } from './out';

const ENTRY = /^\d{4}-\d\d-\d\d (\d\d:\d\d:\d\d)\.\d{3} (DEBUG|INFO |WARN |ERROR) \[([^\]]*)\] ?(.*)$/;

export interface Entry {
  time: string;
  level: 'debug' | 'info' | 'warn' | 'error';
  /** the app's own entry about the plugin (target `plugin`), not the plugin's */
  app: boolean;
  text: string;
}

/** Splits log lines into entries of one plugin; lines that go on a message are added to it */
export class LogFilter {
  private mine = false;
  constructor(private readonly id: string) {}

  /** An entry of this plugin, a continuation line of one (a string), or nothing */
  line(l: string): Entry | string | undefined {
    const m = ENTRY.exec(l);
    if (!m) return this.mine && l ? l : undefined;
    const [, time = '', lvl = '', target = '', text = ''] = m;
    const t = target.trim();
    const about = t === 'plugin' && (text.startsWith(this.id + ' ') || text.startsWith(this.id + ':') || text.startsWith(`plugin ${this.id} `));
    this.mine = t === `plugin:${this.id}` || about;
    if (!this.mine) return undefined;
    return { time, level: lvl.trim().toLowerCase() as Entry['level'], app: about, text };
  }
}

export function format(e: Entry | string): string {
  if (typeof e === 'string') return '         ' + dim(e);
  const lvl = { debug: dim('debug'), info: cyan('info '), warn: yellow('warn '), error: red('error') }[e.level];
  return `${dim(e.time)} ${lvl} ${e.app ? dim('app: ' + e.text) : e.text}`;
}

/** Follow the log file from its current end: each new entry of the plugin goes to `print`. Answer: stop */
export function follow(file: string, id: string, print: (s: string) => void): () => void {
  const filter = new LogFilter(id);
  let pos = size(file);
  let rest = '';
  const read = () => {
    const now = size(file);
    if (now < pos) { pos = 0; rest = ''; } // a new file after the old one was renamed
    if (now === pos) return;
    let fd: number | undefined;
    try {
      fd = fs.openSync(file, 'r');
      const buf = Buffer.alloc(now - pos);
      fs.readSync(fd, buf, 0, buf.length, pos);
      pos = now;
      const lines = (rest + buf.toString('utf8')).split('\n');
      rest = lines.pop() ?? '';
      for (const l of lines) {
        const e = filter.line(l.replace(/\r$/, ''));
        if (e !== undefined) print(format(e));
      }
    } catch {
      // the file is between rename and create: the next event reads it
    } finally {
      if (fd !== undefined) fs.closeSync(fd);
    }
  };
  let watcher: fs.FSWatcher | undefined;
  try {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    watcher = fs.watch(path.dirname(file), (_, name) => { if (!name || name === path.basename(file)) read(); });
  } catch {
    print(dim(`(the log ${file} cannot be followed)`));
  }
  return () => watcher?.close();
}

function size(file: string): number {
  try {
    return fs.statSync(file).size;
  } catch {
    return 0;
  }
}

export const stamp = (s: string): string => `${dim(clock())} ${s}`;
