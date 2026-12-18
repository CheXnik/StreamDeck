// ================================================ // CATALOG
// deckling catalog <.deckling files or folders> --out catalog.json [--url <where the files are served>]
// Makes (or updates) the catalog the app reads (PLUGINS.md, "Catalog"): one entry per package with its id, name,
// version, API, systems, the lowest app version it needs, the URL of the file, its SHA-256 and size, its icon and
// permissions. Each package is checked as an install would check it.
// An existing catalog is updated: entries of other plugins stay; of the same plugin the newest entry for each
// `minApp` stays, so an older app still finds the last version it can run.
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import process from 'node:process';
import { unzipSync } from 'fflate';
import type { CatalogEntry, CatalogFile, Manifest } from '../src/api';
import { CliError, bold, dim, info, kb, ok } from './out';
import { checkManifest } from './validate';

/** The first app version of each plugin API (PLUGINS.md, "Versions") */
export const API_SINCE: Record<number, string> = { 1: '0.16.0', 2: '0.17.0' };
/** The catalog format this SDK writes; the app refuses a newer one with a clear message */
export const CATALOG_FORMAT = 1;
const MAX_ICON = 64 << 10;
const MAX_FILE = 25 << 20;

/** x.y.z (with a pre-release) compared by numbers, as the app does */
export function semverCmp(a: string, b: string): number {
  const split = (v: string): [number[], string | undefined] => {
    const [core = '', pre] = v.split(/-(.*)/s);
    return [core.split('.').slice(0, 3).map(n => Number.parseInt(n, 10) || 0), pre];
  };
  const [[an, ap], [bn, bp]] = [split(a), split(b)];
  for (let i = 0; i < 3; i++) if ((an[i] ?? 0) !== (bn[i] ?? 0)) return (an[i] ?? 0) - (bn[i] ?? 0);
  if (ap === bp) return 0;
  if (ap === undefined) return 1;
  if (bp === undefined) return -1;
  const [x, y] = [ap.split('.'), bp.split('.')];
  for (let i = 0; i < Math.min(x.length, y.length); i++) {
    const [p, q] = [x[i]!, y[i]!];
    const [pn, qn] = [/^\d+$/.test(p), /^\d+$/.test(q)];
    const c = pn && qn ? Number(p) - Number(q) : pn ? -1 : qn ? 1 : p < q ? -1 : p > q ? 1 : 0;
    if (c) return c;
  }
  return x.length - y.length;
}

const dataUrl = (file: string, bytes: Uint8Array): string =>
  `data:${file.toLowerCase().endsWith('.png') ? 'image/png' : 'image/svg+xml'};base64,${Buffer.from(bytes).toString('base64')}`;

/** One package -> its catalog entry. `url` - where the file will be; problems - an error for the person */
export function entryOf(file: string, bytes: Uint8Array, url: string): CatalogEntry {
  if (bytes.length > MAX_FILE) throw new CliError(`${file} is ${kb(bytes.length)}: the app takes at most ${MAX_FILE >> 20} MB`);
  let files: Record<string, Uint8Array>;
  try {
    files = unzipSync(bytes);
  } catch (e) {
    throw new CliError(`${file} is not a .deckling (zip): ${(e as Error).message}`);
  }
  const raw = files['manifest.json'];
  if (!raw) throw new CliError(`${file} has no manifest.json at its root`);
  let m: Manifest;
  try {
    m = JSON.parse(new TextDecoder().decode(raw)) as Manifest;
  } catch (e) {
    throw new CliError(`${file}: manifest.json is not JSON: ${(e as Error).message}`);
  }
  const problems = checkManifest(m, p => files[p]);
  if (problems.length) throw new CliError(`${file}: manifest.json has ${problems.length === 1 ? 'a problem' : problems.length + ' problems'}:`, problems);
  const since = API_SINCE[m.api];
  if (!since) throw new CliError(`${file}: API ${m.api} is newer than this SDK knows`);
  const icon = files[m.icon];
  const e: CatalogEntry = {
    id: m.id, name: m.name, version: m.version, api: m.api, os: m.os, minApp: since,
    url, sha256: createHash('sha256').update(bytes).digest('hex'), size: bytes.length,
  };
  if (m.description) e.description = m.description;
  if (m.author) e.author = m.author;
  if (m.homepage) e.homepage = m.homepage;
  if (m.color) e.color = m.color;
  if (icon && icon.length <= MAX_ICON) e.icon = dataUrl(m.icon, icon);
  if (m.app) e.app = m.app;
  if (m.permissions?.length) e.permissions = m.permissions;
  return e;
}

/** Old and new entries: the new ones replace the same id and version; of one plugin, the newest per minApp stays */
export function merge(old: CatalogEntry[], fresh: CatalogEntry[]): CatalogEntry[] {
  const key = (e: CatalogEntry) => `${e.id}\n${e.version}`;
  const all = new Map<string, CatalogEntry>();
  for (const e of [...old, ...fresh]) all.set(key(e), e);
  const best = new Map<string, CatalogEntry>();
  for (const e of all.values()) {
    const k = `${e.id}\n${e.minApp}`, cur = best.get(k);
    if (!cur || semverCmp(e.version, cur.version) > 0) best.set(k, e);
  }
  return [...best.values()].sort((a, b) => (a.id === b.id ? semverCmp(b.version, a.version) : a.id < b.id ? -1 : 1));
}

/** The .deckling files among the arguments: files as they are, folders - the packages in them */
function packages(inputs: string[]): string[] {
  const out: string[] = [];
  for (const i of inputs) {
    const abs = path.resolve(i);
    if (!fs.existsSync(abs)) throw new CliError(`There is no ${i}`);
    if (fs.statSync(abs).isDirectory()) {
      for (const f of fs.readdirSync(abs).sort()) if (f.endsWith('.deckling')) out.push(path.join(abs, f));
    } else {
      out.push(abs);
    }
  }
  if (!out.length) throw new CliError(`No .deckling files in ${inputs.join(', ') || 'the arguments'}: pack the plugins first (deckling pack)`);
  return out;
}

export interface CatalogOptions {
  /** the catalog file: read if it exists, then written */
  out?: string;
  /** where the packages are served: the file name is added to it. Without it the URL is just the file name, next to the catalog */
  url?: string;
}

/** deckling catalog <files or folders> */
export function catalog(inputs: string[], opt: CatalogOptions): void {
  if (!opt.out) throw new CliError('Where to write the catalog? --out catalog.json');
  const out = path.resolve(opt.out);
  let old: CatalogEntry[] = [];
  if (fs.existsSync(out)) {
    let c: CatalogFile;
    try {
      c = JSON.parse(fs.readFileSync(out, 'utf8')) as CatalogFile;
    } catch (e) {
      throw new CliError(`${opt.out} is not JSON: ${(e as Error).message}`);
    }
    if (c.catalog !== CATALOG_FORMAT || !Array.isArray(c.plugins)) throw new CliError(`${opt.out} is not a catalog of format ${CATALOG_FORMAT}`);
    old = c.plugins;
  }
  const base = opt.url ? (opt.url.endsWith('/') ? opt.url : opt.url + '/') : '';
  const fresh = packages(inputs).map(f => {
    const name = path.basename(f);
    return entryOf(name, fs.readFileSync(f), base + encodeURIComponent(name));
  });
  const ids = new Set(fresh.map(e => e.id));
  if (ids.size !== fresh.length) throw new CliError('Two packages of the same plugin among the arguments: one version at a time');
  const plugins = merge(old, fresh);
  const file: CatalogFile = { catalog: CATALOG_FORMAT, plugins };
  fs.mkdirSync(path.dirname(out), { recursive: true });
  fs.writeFileSync(out, JSON.stringify(file, null, 2) + '\n');
  for (const e of fresh) info(`  ${bold(e.id)} ${e.version} ${dim(`API ${e.api}, StreamDeck ${e.minApp}+, ${kb(e.size)}, sha256 ${e.sha256.slice(0, 16)}…`)}`);
  ok(`${path.relative(process.cwd(), out) || out}: ${plugins.length} ${plugins.length === 1 ? 'entry' : 'entries'}`);
}
