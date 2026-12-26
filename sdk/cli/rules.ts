// ================================================ // CHECKS BEYOND THE SCHEMA
// The rules of "Checks beyond the schema" in PLUGINS.md (1-8; the 9th is about the person's computer and is the app's
// business). The app checks the same at install, in app/src-tauri/src/plugins.rs (check_rules): keep them in agreement.
// Unlike the app, which stops at the first problem, this collects them all.
// Runs after the schema: the manifest already has the right shape here.

export type OS = 'mac' | 'windows';
type Step = { type: string; [prop: string]: unknown };
type Template = Step[] | { mac?: Step[]; windows?: Step[] };

export interface MField {
  key: string;
  type: string;
  default?: unknown;
  options?: { value: string }[] | { list: string };
  min?: number;
  max?: number;
  tokenUrl?: string;
  clientId?: string;
  params?: { [name: string]: string };
}

export interface MAction {
  id: string;
  os?: OS[];
  icon?: string;
  fields?: MField[];
  run?: Template;
  indicator?: boolean;
}

/** The parts of the manifest the rules look at (its full type is Manifest in src/api.ts) */
export interface MManifest {
  id: string;
  version: string;
  os: OS[];
  icon: string;
  permissions?: string[];
  main?: string;
  settings?: MField[];
  actions: MAction[];
}

/** A file of the plugin by its path in the package: its bytes, or undefined if there is none */
export type Files = (path: string) => Uint8Array | undefined;

export const MAX_ICON = 256 << 10;
const MIN_PNG = 128;
const MAC_ONLY = ['applescript', 'lang', 'raycast'];

// ---------- helpers, as in plugins.rs ----------
/** Where the action works: its own os within the plugin's */
export const actionOs = (m: MManifest, a: MAction): OS[] => m.os.filter(o => (a.os ?? m.os).includes(o));

export function forOs(t: Template | undefined, os: OS): Step[] | undefined {
  if (!t) return undefined;
  return Array.isArray(t) ? t : t[os];
}

/** Every step with the OS it is for: null - for any */
function allSteps(t: Template): [OS | null, Step][] {
  if (Array.isArray(t)) return t.map(s => [null, s]);
  return [...(t.mac ?? []).map(s => ['mac', s] as [OS, Step]), ...(t.windows ?? []).map(s => ['windows', s] as [OS, Step])];
}

const isKey = (s: string): boolean => /^[A-Za-z][A-Za-z0-9_]*$/.test(s);

/** Every {{key}} in a string: [start, end, key]. One pass: nothing inside a found {{…}} is searched again */
export function placeholders(s: string): [number, number, string][] {
  const out: [number, number, string][] = [];
  let from = 0;
  for (;;) {
    const i = s.indexOf('{{', from);
    if (i < 0) break;
    const j = s.indexOf('}}', i + 2);
    if (j < 0) break;
    const k = s.slice(i + 2, j).trim();
    if (isKey(k)) {
      out.push([i, j + 2, k]);
      from = j + 2;
    } else {
      from = i + 2;
    }
  }
  return out;
}

/** "{{ key }}" as the whole value -> key */
export function wholePlaceholder(s: string): string | undefined {
  if (!s.startsWith('{{') || !s.endsWith('}}') || s.length < 4) return undefined;
  const inner = s.slice(2, -2);
  const k = inner.trim();
  return isKey(k) && !inner.includes('}}') ? k : undefined;
}

/** Kind of each step property that a whole {{key}} can fill: a number, a boolean or a choice (step_props in plugins.rs) */
const PROP: { [step: string]: { [prop: string]: 'int' | 'bool' | 'choice' } } = {
  hotkey: { mode: 'choice', repeat: 'bool' },
  media: { key: 'choice' },
  led: { led: 'int', mode: 'choice', pattern: 'choice', ms: 'int' },
  delay: { ms: 'int' },
  screenshot: { to: 'choice', area: 'bool' },
  claude: { terminal: 'choice', voice: 'bool' },
  applescript: { launch: 'bool' },
};
const FITS = { int: ['number', 'led'], bool: ['toggle'], choice: ['select'] };

/** Scheme at the start of a link: "obsidian://…" -> obsidian. One letter and a colon is a Windows drive, not a link */
export function linkScheme(s: string): string | undefined {
  const c = s.indexOf(':');
  if (c < 0) return undefined;
  const scheme = s.slice(0, c);
  return scheme.length > 1 && /^[A-Za-z][A-Za-z0-9+.-]*$/.test(scheme) ? scheme.toLowerCase() : undefined;
}

/** `net:host` covers this host (`*.example.com` - its subdomains, but not example.com itself) */
export const netCovers = (perm: string, host: string): boolean =>
  perm.startsWith('*.') ? host.endsWith('.' + perm.slice(2)) : perm === host;

// ---------- AppleScript (PLUGINS.md, "AppleScript") ----------
const FORBIDDEN = ['application', 'app', 'script', 'shell', 'system', 'location', 'clipboard', 'file', 'folder', 'alias', 'posix', 'path',
  'read', 'write', 'access', 'info'];

/** The script without comments (--, #, (* … *) nested) and string literals ("…" with \ escapes): they never run */
function stripAppleScript(s: string): string {
  const c = [...s];
  let out = '';
  let i = 0;
  while (i < c.length) {
    const ch = c[i]!;
    if (ch === '"') {
      i++;
      while (i < c.length && c[i] !== '"') i += c[i] === '\\' ? 2 : 1;
      i++;
      out += ' ';
    } else if ((ch === '-' && c[i + 1] === '-') || ch === '#') {
      while (i < c.length && c[i] !== '\n' && c[i] !== '\r') i++;
    } else if (ch === '(' && c[i + 1] === '*') {
      let depth = 0;
      while (i < c.length) {
        if (c[i] === '(' && c[i + 1] === '*') { depth++; i += 2; }
        else if (c[i] === '*' && c[i + 1] === ')') { depth--; i += 2; if (!depth) break; }
        else i++;
      }
      out += ' ';
    } else if (ch === '|') {
      out += ' '; // |name| is just a name: |app| is app too
      i++;
    } else {
      out += ch;
      i++;
    }
  }
  return out;
}

/** Why the app would refuse the script; undefined - it would run it */
export function applescriptProblem(script: string): string | undefined {
  const code = stripAppleScript(script);
  if (code.includes('«')) return 'it has «…»: raw Apple events';
  const word = code.split(/[^\p{L}\p{N}_]+/u).find(w => FORBIDDEN.includes(w.toLowerCase()));
  return word ? `it has the word "${word}", and a plugin may only talk to its own program` : undefined;
}

// ---------- the rules ----------
/** The permission a template step needs; a link that starts with a {{key}} and a path are checked when the step runs */
function stepPermission(m: MManifest, step: Step, t: string): string | undefined {
  let need: string;
  switch (t) {
    case 'hotkey': case 'text': need = 'keyboard'; break;
    case 'run': case 'claude': need = 'shell'; break;
    case 'raycast': need = 'open:raycast'; break;
    case 'applescript': {
      // the words are checked here too: a {{key}} becomes a string, and strings are not checked
      const script = typeof step.script === 'string' ? step.script : '';
      let plain = '', from = 0;
      for (const [i, j] of placeholders(script)) { plain += script.slice(from, i) + '""'; from = j; }
      const problem = applescriptProblem(plain + script.slice(from));
      if (problem) return 'AppleScript: ' + problem;
      need = 'applescript:' + String(step.app ?? '');
      break;
    }
    case 'open': {
      const target = String(step.target ?? '').trim();
      if (!target || target.startsWith('{{')) return undefined;
      const scheme = linkScheme(target);
      if (scheme) { need = 'open:' + scheme; break; }
      if (target.startsWith('/') || target.startsWith('~') || target[1] === ':') return undefined;
      return 'a plugin may not open a program by its name: only links, files and folders';
    }
    default: return undefined;
  }
  return (m.permissions ?? []).includes(need) ? undefined : 'needs the permission ' + need;
}

function uniqueKeys(fields: MField[] | undefined, at: string, out: string[]): void {
  const seen = new Set<string>();
  for (const f of fields ?? []) {
    if (seen.has(f.key)) out.push(`${at}: field "${f.key}" is repeated`);
    seen.add(f.key);
  }
}

function checkDefaults(fields: MField[] | undefined, at: string, out: string[]): void {
  for (const f of fields ?? []) {
    if (f.type === 'select' && typeof f.default === 'string' && Array.isArray(f.options) && !f.options.some(o => o.value === f.default)) {
      out.push(`${at}: field "${f.key}": default "${f.default}" is not one of its options`);
    }
    if (f.type === 'number' && typeof f.default === 'number' && ((f.min !== undefined && f.default < f.min) || (f.max !== undefined && f.default > f.max))) {
      out.push(`${at}: field "${f.key}": default ${f.default} is outside min…max`);
    }
  }
}

/** PNG size from its header: [width, height] */
export function pngSize(b: Uint8Array): [number, number] | undefined {
  const sig = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
  if (b.length < 24 || sig.some((x, i) => b[i] !== x) || String.fromCharCode(...b.subarray(12, 16)) !== 'IHDR') return undefined;
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  return [v.getUint32(16), v.getUint32(20)];
}

function checkImage(files: Files, path: string, what: string, out: string[]): void {
  const bytes = files(path);
  if (!bytes) return void out.push(`${what}: there is no file ${path}`);
  if (bytes.length > MAX_ICON) out.push(`${what}: ${path} is bigger than ${MAX_ICON >> 10} KB`);
  if (path.endsWith('.png')) {
    const size = pngSize(bytes);
    if (!size) out.push(`${what}: ${path} is not a PNG`);
    else if (size[0] !== size[1] || size[0] < MIN_PNG) out.push(`${what}: ${path} must be square, at least ${MIN_PNG} px (it is ${size[0]}×${size[1]})`);
  }
}

export interface RuleOptions {
  /** check that the code file (main) is there: off while it is still to be built */
  code?: boolean;
}

/** Problems with the manifest beyond its shape, each with where it is; empty - none */
export function checkRules(m: MManifest, files: Files, opt: RuleOptions = {}): string[] {
  const out: string[] = [];
  // 1. action ids and field keys are unique
  const ids = new Set<string>();
  for (const a of m.actions) {
    if (ids.has(a.id)) out.push(`action "${a.id}" is repeated`);
    ids.add(a.id);
    uniqueKeys(a.fields, `action "${a.id}"`, out);
  }
  uniqueKeys(m.settings, 'settings', out);

  for (const a of m.actions) {
    const at = `action "${a.id}"`;
    const aos = actionOs(m, a);
    if (!aos.length) out.push(`${at}: its os does not overlap the plugin's os`);
    for (const [os, step] of a.run ? allSteps(a.run) : []) {
      const t = step.type;
      // 2. {{key}} names a field of this action; as a whole number, boolean or choice - a field of a fitting type
      for (const [prop, v] of Object.entries(step)) {
        if (typeof v !== 'string') continue;
        for (const [, , k] of placeholders(v)) {
          if (!a.fields?.some(f => f.key === k)) out.push(`${at}: step ${t}, ${prop}: {{${k}}} — the action has no such field`);
        }
        const k = wholePlaceholder(v);
        const kind = PROP[t]?.[prop];
        const field = k ? a.fields?.find(f => f.key === k) : undefined;
        if (field && kind && !FITS[kind].includes(field.type)) out.push(`${at}: step ${t}, ${prop}: field "${k}" (${field.type}) does not fit here`);
      }
      // 3. the step has its permission
      const problem = stepPermission(m, step, t);
      if (problem) out.push(`${at}: step ${t}: ${problem}`);
      // 4. macOS only - only in a mac template, or in an action for macOS only
      if (MAC_ONLY.includes(t) && os !== 'mac' && aos.includes('windows')) {
        out.push(`${at}: step ${t} exists only on macOS: put it into "run": { "mac": […] } or give the action "os": ["mac"]`);
      }
    }
    // 5. a template or code for each OS of the action; an indicator needs code
    for (const os of aos) {
      if (!forOs(a.run, os) && !m.main) out.push(`${at}: there is neither a template nor code (main) for ${os}`);
    }
    if (a.indicator && !m.main) out.push(`${at}: an indicator needs the plugin's code (main)`);
    // 7. a select default is one of its options, a number default is within min…max
    checkDefaults(a.fields, at, out);
  }
  checkDefaults(m.settings, 'settings', out);

  // 6. the files are there; a PNG icon is square, at least 128 px
  checkImage(files, m.icon, 'plugin icon', out);
  for (const a of m.actions) if (a.icon) checkImage(files, a.icon, `icon of action "${a.id}"`, out);
  if (m.main && opt.code !== false && !files(m.main)) out.push(`there is no code file ${m.main}: build it with deckling build`);

  // 8. the tokenUrl host of each oauth field has a net: permission; its {{key}} names a settings field
  for (const f of (m.settings ?? []).filter(f => f.type === 'oauth')) {
    const host = /^https:\/\/([^/?#]*)/.exec(f.tokenUrl ?? '')?.[1];
    const nets = (m.permissions ?? []).filter(p => p.startsWith('net:')).map(p => p.slice(4));
    if (host && !nets.some(p => netCovers(p, host))) out.push(`sign-in "${f.key}": needs the permission net:${host}`);
    for (const s of [f.clientId ?? '', ...Object.values(f.params ?? {})]) {
      for (const [, , k] of placeholders(s)) {
        if (!m.settings?.some(x => x.key === k)) out.push(`sign-in "${f.key}": {{${k}}} — the plugin settings have no such field`);
      }
    }
  }
  return out;
}
