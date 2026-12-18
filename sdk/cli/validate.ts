// ================================================ // VALIDATE
// The manifest against manifest.schema.json (ajv; strict: false, because the schema is built on if/then and ajv's
// strict mode complains about its style), then the rules beyond the schema (rules.ts) and the files it names.
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import Ajv, { type ErrorObject, type ValidateFunction } from 'ajv';
import { label, readProject, diskFiles, type Project } from './project';
import { checkRules, type Files, type MManifest, type RuleOptions } from './rules';
import { CliError, ok } from './out';

let compiled: ValidateFunction | undefined;
function schema(): ValidateFunction {
  if (!compiled) {
    const text = fs.readFileSync(fileURLToPath(new URL('../manifest.schema.json', import.meta.url)), 'utf8');
    compiled = new Ajv({ strict: false, allErrors: true }).compile(JSON.parse(text));
  }
  return compiled;
}

/** /actions/2/run/0/key -> actions[2].run[0].key, as the app writes it */
export const where = (pointer: string): string =>
  pointer.split('/').slice(1).map(s => s.replace(/~1/g, '/').replace(/~0/g, '~'))
    .reduce((a, s) => (/^\d+$/.test(s) ? `${a}[${s}]` : a ? `${a}.${s}` : s), '') || 'manifest';

/** Patterns of the schema in words; the others are shown as they are */
const PATTERNS: [RegExp, string][] = [
  [/^\^\\\{\\\{/, 'a whole {{field}}'],
  [/^\^\(0\|\[1-9\]/, 'a semantic version: 1.2.3 or 1.2.3-beta.1'],
  [/^\^\[a-z\]\[a-z0-9-\]\*\(\\\.\[a-z\]/, 'a lowercase reverse-DNS id: com.example.weather'],
  [/^\^#\[0-9a-fA-F\]\{6\}\$$/, 'a colour #rrggbb'],
  [/^\^https:\/\/$/, 'an https:// URL'],
];

function say(e: ErrorObject): string {
  const p = e.params as { additionalProperty?: string; allowedValues?: unknown[]; allowedValue?: unknown; missingProperty?: string; pattern?: string };
  switch (e.keyword) {
    case 'additionalProperties': return `unknown property "${p.additionalProperty}"`;
    case 'required': return `"${p.missingProperty}" is required`;
    case 'enum': return 'must be one of ' + (p.allowedValues ?? []).map(v => JSON.stringify(v)).join(', ');
    case 'const': return 'must be ' + JSON.stringify(p.allowedValue);
    case 'pattern': {
      const words = PATTERNS.find(([re]) => re.test(p.pattern ?? ''))?.[1];
      return words ? 'must be ' + words : (e.message ?? e.keyword);
    }
    default: return e.message ?? e.keyword;
  }
}

/** Errors of ajv for people: alternatives (anyOf, if/then) give errors from every branch, so keep the deepest places */
export function schemaProblems(errors: ErrorObject[]): string[] {
  const real = errors.filter(e => !['anyOf', 'oneOf', 'if', 'allOf', 'not'].includes(e.keyword));
  const list = real.length ? real : errors;
  const byPlace = new Map<string, Set<string>>();
  for (const e of list) {
    const at = where(e.instancePath);
    if (!byPlace.has(at)) byPlace.set(at, new Set());
    byPlace.get(at)!.add(say(e));
  }
  const depth = (at: string) => at.split(/[.[]/).length;
  // a place whose deeper place also failed is only a consequence of it
  const places = [...byPlace.keys()].filter(at => ![...byPlace.keys()].some(o => o !== at && o.startsWith(at) && /^[.[]/.test(o.slice(at.length))));
  return places.sort((a, b) => depth(b) - depth(a)).slice(0, 8).map(at => `${at}: ${[...byPlace.get(at)!].join(' or ')}`);
}

/** All problems of the manifest: the shape first; with the wrong shape the rules would only add noise */
export function checkManifest(manifest: unknown, files: Files, opt: RuleOptions = {}): string[] {
  const v = schema();
  if (!v(manifest)) return schemaProblems(v.errors ?? []);
  return checkRules(manifest as MManifest, files, opt);
}

/** Check a plugin folder; problems - an error for the person */
export function validateProject(p: Project, opt: RuleOptions = {}): void {
  const list = checkManifest(p.manifest, diskFiles(p.dir), opt);
  if (list.length) throw new CliError(`manifest.json of ${p.dir} has ${list.length === 1 ? 'a problem' : list.length + ' problems'}:`, list);
}

/** deckling validate [folder] */
export function validate(dir?: string): void {
  const p = readProject(dir);
  validateProject(p);
  ok(`${label(p)}: the manifest and its files are fine`);
}
