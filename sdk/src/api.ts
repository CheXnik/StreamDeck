/// <reference path="./globals.d.ts" />
/**
 * Deckling plugin API, version 1.
 *
 * This file is the exact description of the API: the manifest (`manifest.json`) and what plugin code can call.
 * ../PLUGINS.md explains it in prose and is the source of truth for behaviour (timing, permissions, limits).
 * ../manifest.schema.json checks a manifest in the editor; it must agree with the manifest types below.
 *
 * The app's own data types (`Action` and its parts) are generated from the app's Rust code
 * (app/src-tauri/src/config.rs → app/src/gen, by ts-rs) and imported from there, never copied by hand.
 *
 * Plugin code imports from '@deckling/sdk'. At run time the plugin host provides that module itself,
 * so a built plugin.js carries no copy of it: everything below that is not a type is a `declare`.
 */
import type { Action } from '../../app/src/gen/Action';
import type { Media } from '../../app/src/gen/Media';
import type { Pattern } from '../../app/src/gen/Pattern';

export type { Action, Media, Pattern };

// ================================================ // VERSIONS AND BASICS

/**
 * API versions this file describes. A manifest names the version it was written for in `api`:
 * `1` — StreamDeck 0.16.0; `2` — 0.17.0 (list choices with groups and their own fields, list icons from files).
 */
export type ApiVersion = 1 | 2;

/** Operating systems a plugin can run on. */
export type OS = 'mac' | 'windows';

/** Any JSON value: what storage, `fetch().json()` and settings are made of. */
export type Json = string | number | boolean | null | Json[] | { [key: string]: Json };

/** `#rrggbb`. */
export type Color = `#${string}`;

/**
 * Text shown to the person: either one string, or one per language (`{ "en": "Play", "ru": "Играть" }`).
 * The app shows its own language if present, else `en`, else the first one.
 */
export type LocalizedString = string | { [lang: string]: string };

/** A built-in action of the app, as stored in a key's lists. Plugins run them with `sd.do` and in templates. */
export type BuiltinAction = Exclude<Action, { type: 'plugin' }>;

// ================================================ // MANIFEST

/** manifest.json at the root of a plugin package. */
export interface Manifest {
  /** Path or URL of manifest.schema.json, for the editor. The app ignores it. */
  $schema?: string;
  /** Reverse-DNS id, lowercase: `com.example.weather`. Never changes. `deckling.*` is for the official plugins. */
  id: string;
  name: LocalizedString;
  /** Semantic version `1.2.3` (a pre-release suffix like `1.2.3-beta.1` is allowed). */
  version: string;
  api: ApiVersion;
  /** Where the plugin works. The app refuses to install it elsewhere. */
  os: OS[];
  /** Path inside the package: SVG, or square PNG at least 128 px. Shown in the window and on key caps. */
  icon: string;
  description?: LocalizedString;
  author?: string;
  /** https URL. */
  homepage?: string;
  /** Accent for the plugin's tiles in the window. */
  color?: Color;
  /** The program this plugin works with: the app looks for it to suggest the plugin and to warn when it is missing. */
  app?: AppRef;
  /** What the plugin may do beyond the harmless built-in actions; asked at install. */
  permissions?: Permission[];
  /** Path of the code inside the package (`plugin.js`). Required if any action has no template for some OS, or is an `indicator`. */
  main?: string;
  /** Plugin-wide settings, shown on the plugin's card in the Plugins tab. */
  settings?: SettingsField[];
  actions: ManifestAction[];
}

/**
 * The program a plugin works with. It is found if, on macOS, an app with `bundleId` is installed,
 * or, on any OS, some program handles `scheme:` links.
 */
export interface AppRef {
  name: string;
  /** macOS bundle id: `com.spotify.client`. */
  bundleId?: string;
  /** URL scheme without `:` — `spotify`, `obsidian`. */
  scheme?: string;
}

/**
 * One action a person can put on a key. It runs as a template (`run`) when it has one for the current OS,
 * and otherwise as code (the handler of the same id in plugin.js).
 */
export interface ManifestAction {
  /** Unique within the plugin, never changes: settings saved in keys refer to it. */
  id: string;
  name: LocalizedString;
  /** One line under the name in the action picker. */
  description?: LocalizedString;
  /** Path inside the package; the plugin's icon if absent. */
  icon?: string;
  /** Narrower than the plugin's `os`: the action is hidden elsewhere. */
  os?: OS[];
  /** The action's form: one value per field is saved with each copy of the action on a key. */
  fields?: Field[];
  run?: Template;
  /**
   * The action lights an LED of the strip from code (`KeyState.on`). The app then adds its own field
   * "LED" to the form, so the person picks which one (or none). Needs `main`: state always comes from code,
   * even when the key press runs a template.
   */
  indicator?: boolean;
}

// ================================================ // PERMISSIONS

/** Roots for file permissions: the home folder, app data (`~/Library/Application Support`, `%APPDATA%`), documents. */
export type PathRoot = '{home}' | '{appData}' | '{documents}';

/**
 * What the plugin may do. See "Permissions" in PLUGINS.md for exact rules and what the install dialog says.
 * - `keyboard` — `hotkey` and `text` actions: pressing keys and typing into any program.
 * - `shell` — `run` and `claude` actions, `sd.shell`: running commands.
 * - `open:<scheme>` — opening links of that scheme (`open:obsidian`, `open:https`); `open:raycast` covers `raycast`.
 * - `applescript:<bundle id>` — AppleScript to that one program (macOS).
 * - `net:<host>` — `sd.fetch` to that host over https; `net:*.example.com` covers its subdomains.
 * - `fs.read:<path>`, `fs.write:<path>` — files under a path that starts with a `PathRoot`, with `/` between parts.
 */
export type Permission =
  | 'keyboard'
  | 'shell'
  | `open:${string}`
  | `applescript:${string}`
  | `net:${string}`
  | `fs.read:${PathRoot}${string}`
  | `fs.write:${PathRoot}${string}`;

// ================================================ // FIELDS

interface FieldBase {
  /** Name of the value: `ctx.settings[key]`, `{{key}}` in templates. Letters, digits, `_`; starts with a letter. */
  key: string;
  label: LocalizedString;
  /** One line under the field. */
  hint?: LocalizedString;
  /** The action is not run until the field is filled; the window marks it. */
  required?: boolean;
  /** Show the field only on these systems. */
  os?: OS[];
}

export interface TextField extends FieldBase {
  type: 'text';
  default?: string;
  placeholder?: LocalizedString;
  multiline?: boolean;
}

export interface NumberField extends FieldBase {
  type: 'number';
  default?: number;
  min?: number;
  max?: number;
  step?: number;
  /** Shown after the number: "ms", "%". */
  unit?: LocalizedString;
}

export interface ToggleField extends FieldBase {
  type: 'toggle';
  default?: boolean;
}

export interface SelectField extends FieldBase {
  type: 'select';
  default?: string;
  /** Fixed choices, or `{ list }` — the name of a list the code builds (`PluginDefinition.lists`). */
  options: ManifestOption[] | { list: string };
  /** The person may also type a value that is not in the list (a link, a path). */
  custom?: boolean;
  placeholder?: LocalizedString;
}

export interface ManifestOption {
  value: string;
  label: LocalizedString;
  hint?: LocalizedString;
}

/**
 * A folder the person picks. With `access` the plugin may read (or also write) files in it:
 * the person's choice is the permission, nothing is asked at install.
 */
export interface FolderField extends FieldBase {
  type: 'folder';
  access?: 'read' | 'write';
}

export interface FileField extends FieldBase {
  type: 'file';
  access?: 'read' | 'write';
  /** Without dots: `["md", "txt"]`. */
  extensions?: string[];
}

export interface ColorField extends FieldBase {
  type: 'color';
  default?: Color;
}

/** A key combination, recorded in the window like the built-in hotkey action: `cmd+shift+k`. */
export interface HotkeyField extends FieldBase {
  type: 'hotkey';
  default?: string;
}

/** An LED of the strip: 1–5, or 0 for all five — the same numbers as the built-in LED action. */
export interface LedField extends FieldBase {
  type: 'led';
  default?: number;
}

/** A field of an action's form. */
export type Field =
  | TextField
  | NumberField
  | ToggleField
  | SelectField
  | FolderField
  | FileField
  | ColorField
  | HotkeyField
  | LedField;

/** A password or API key. Kept in the Keychain (Credential Manager on Windows); code reads it with `sd.secrets`. */
export interface SecretField extends FieldBase {
  type: 'secret';
  placeholder?: LocalizedString;
}

/**
 * A "Sign in" button: the app runs OAuth 2.0 (authorization code with PKCE) in the browser and keeps the tokens
 * in the Keychain. Code gets a fresh access token with `sd.oauth.token(key)`. The redirect URI the provider
 * must accept is shown next to the button and is `sd.oauth.redirectUri`.
 * In `clientId` and `params` values, `{{key}}` takes another settings field (a client id the person entered).
 */
export interface OAuthField extends FieldBase {
  type: 'oauth';
  authorizeUrl: string;
  tokenUrl: string;
  clientId: string;
  scopes?: string[];
  /** Extra query parameters for the authorize URL. */
  params?: { [name: string]: string };
}

/** A field of the plugin-wide settings: all action fields, plus secrets and sign-in. */
export type SettingsField = Field | SecretField | OAuthField;

/** Value of a field: text, select, folder, file, color and hotkey give strings; number and led — numbers; toggle — booleans. */
export type FieldValue = string | number | boolean;

/**
 * Values of a form, by field key. An empty field may be absent. Describe your own settings with a `type`
 * (`type S = { uri: string }`), not an `interface`: only a type literal fits this index signature.
 */
export type Settings = { [key: string]: FieldValue | undefined };

// ================================================ // TEMPLATES

/** `{{key}}` — the value of a field of the same action. */
export type Placeholder = `{{${string}}}`;

/** Runs AppleScript in the given program (macOS): the app wraps `script` in `tell application id "<app>"`. */
export interface AppleScriptStep {
  type: 'applescript';
  /** Bundle id; needs the permission `applescript:<app>`. */
  app: string;
  script: string;
  /** Start the program if it is not running. Without it the step fails when it is not. */
  launch?: boolean | Placeholder;
}

/** In JSON every property but `type` may be left out (the app fills in the same defaults as in its own settings) or be a placeholder. */
type Templated<A> = A extends { type: infer T } ? { type: T } & { [P in Exclude<keyof A, 'type'>]?: A[P] | Placeholder } : never;

/** One step of a template: a built-in action (with placeholders) or AppleScript. `media` needs its `key`. */
export type TemplateStep =
  | Templated<Exclude<BuiltinAction, { type: 'media' }>>
  | { type: 'media'; key: Media | Placeholder }
  | AppleScriptStep;

/** Steps for every OS, or per OS. An OS without steps runs the action's code. */
export type Template = TemplateStep[] | { [O in OS]?: TemplateStep[] };

// ================================================ // CODE: PLUGIN MODULE

/**
 * What plugin.js exports as default: `export default definePlugin({ ... })`.
 */
export interface PluginDefinition {
  /** Handlers by action id from the manifest. Template actions need none. */
  actions?: { [id: string]: ActionHandlers };
  /** Lists for `select` fields with `options: { list: name }`. Settle within 10 s. */
  lists?: { [name: string]: (ctx: ListContext) => Option[] | Promise<Option[]> };
  /** Once, after the code is loaded and before any other call. Settle within 5 s. */
  start?(): void | Promise<void>;
  /** Before the process ends: app quits, plugin is turned off, updated or idle. Gets 1 s. */
  stop?(): void | Promise<void>;
}

/** What `run` and `appear` may return: called when the hold ends or the action disappears. Gets 2 s. */
export type Cleanup = () => void | Promise<void>;

export interface ActionHandlers<S extends Settings = Settings> {
  /**
   * The action was reached in a key's list: the key was pressed, tapped, held or released (`ctx.trigger`).
   * The rest of the list waits for it: settle within 5 s, or the step fails as timed out.
   * In `hold`, a returned function is called when the key is released: the action works while the key is held.
   * A thrown error stops the list, like a failed built-in step, and its message is shown in the window.
   */
  run?(ctx: RunContext<S>): void | Cleanup | Promise<void | Cleanup>;
  /**
   * This copy of the action became visible (see "Visibility" in PLUGINS.md): start showing state.
   * A returned function is called when it disappears. Timers from `ctx.every` stop by themselves.
   */
  appear?(ctx: InstanceContext<S>): void | Cleanup | Promise<void | Cleanup>;
}

/** Trigger lists of a key: `press` — pressed, `tap` — released quickly, `hold` — held long enough, `release` — released. */
export type Trigger = 'press' | 'tap' | 'hold' | 'release';

/** One copy of the action on a key. */
export interface InstanceContext<S extends Settings = Settings> {
  /** Stable id of this copy: kept when keys and actions are moved around. */
  readonly uid: string;
  /** Action id from the manifest. */
  readonly action: string;
  readonly settings: Readonly<S>;
  /** Page of the key, from 1. */
  readonly page: number;
  /** Key 1–6; 0 when the window's "Test" button runs the key. */
  readonly key: number;
  readonly visible: boolean;
  /** Shows state on the key: merged into the last state; `null` clears a part, `setState(null)` clears all. */
  setState(state: KeyState | null): void;
  /**
   * Calls `fn` now and then every `ms` (at least 250) after the previous call settled, while the copy is visible.
   * A thrown error is logged and does not stop it. Returns a function that stops it.
   */
  every(ms: number, fn: () => void | Promise<void>): () => void;
}

export interface RunContext<S extends Settings = Settings> extends InstanceContext<S> {
  readonly trigger: Trigger;
}

export interface ListContext {
  /** Name of the list. */
  readonly list: string;
  /** Action whose form asks; absent for plugin settings. */
  readonly action?: string;
  /** Form values as they are now: possibly incomplete. */
  readonly settings: Readonly<Settings>;
}

/** A choice in a list built by code. */
export interface Option {
  value: string;
  label: string;
  hint?: string;
  /**
   * `data:` URL or a path inside the package; with API 2 also the absolute path of an image file the plugin may read
   * (PNG, JPEG, SVG). PNG icons are scaled down to 64 px: the window shows them small.
   */
  icon?: string;
  /** API 2: heading of the group this choice is under. A list with groups, or a long one, is shown with a search field. */
  group?: string;
  /** API 2: more words the search finds this choice by (other languages, synonyms); not shown. */
  keywords?: string;
  /**
   * API 2: fields of this choice, shown under the list while it is chosen (the arguments of a command). Their values
   * are saved in the action's settings by their keys, like those of the manifest's fields; keep the keys apart from them.
   * The window drops the values of a choice's fields when another choice is picked.
   */
  fields?: ItemField[];
}

/** Fields a list choice may bring (API 2): the simple ones, without access to files; `select` only with fixed options. */
export type ItemField =
  | TextField
  | NumberField
  | ToggleField
  | (Omit<SelectField, 'options'> & { options: ManifestOption[] })
  | ColorField
  | HotkeyField
  | LedField;

/**
 * State of an action on its key. Key caps exist only in the window's 3D view; the board itself has no screens,
 * so on the device only the LED shows.
 */
export interface KeyState {
  /** Replaces the key's label on the cap: a track name. Up to 40 characters are shown. */
  title?: string | null;
  /** Replaces the icon on the cap: a path inside the package or a `data:` URL (PNG, JPEG, SVG, up to 256 KB). */
  image?: string | null;
  /** The LED the person picked for this action is lit. Indicator actions only. */
  on?: boolean;
  /** Colour of that LED; the plugin's `color` or white if not set. */
  color?: Color | null;
  pattern?: Pattern;
}

// ================================================ // CODE: THE `sd` OBJECT

export interface Sd {
  readonly api: ApiVersion;
  /** The app's version: `0.15.0`. */
  readonly appVersion: string;
  readonly os: OS;
  /** The window's language: `ru`, `en`. Use it for messages and list labels. */
  readonly lang: string;
  readonly plugin: { readonly id: string; readonly version: string };
  /** Plugin-wide settings (without secret and sign-in fields). They never change while the code runs: a change restarts the plugin. */
  readonly settings: Readonly<Settings>;
  readonly paths: Paths;
  readonly path: PathHelpers;

  /**
   * Runs built-in actions in order, like a key's list. Called from `run`, they are part of that list;
   * otherwise they queue as a list of their own. Needs the permission of each action (see "Permissions").
   */
  do(actions: BuiltinAction | BuiltinAction[]): Promise<void>;
  /** HTTP request to a host named in a `net:` permission. Rejects only when there is no response; check `ok`. */
  fetch(url: string, init?: FetchInit): Promise<FetchResponse>;
  /**
   * Runs AppleScript in the program `app` (bundle id) and returns its result as text. macOS only;
   * needs `applescript:<app>`. The app wraps the script in `tell application id "<app>"`. Rejects with
   * `not-running` if the program is not running, unless `launch` is set.
   */
  applescript(app: string, script: string, options?: { launch?: boolean }): Promise<string>;
  /** Runs a command in the person's shell (`$SHELL -lc`, `cmd /S /C` on Windows). Needs `shell`. */
  shell(command: string, options?: { timeout?: number }): Promise<ShellResult>;

  readonly fs: Fs;
  /** The plugin's own small JSON store; kept across restarts and updates. */
  readonly storage: KeyValueStore;
  /** The plugin's own secrets in the Keychain (Credential Manager on Windows); `secret` settings fields are here by their key. */
  readonly secrets: Secrets;
  readonly oauth: OAuth;
  /** The app's technical log, as `plugin:<id>`. Errors also appear in the window. */
  readonly log: Log;

  /** `data:` URL of image bytes, for `KeyState.image` and `Option.icon`. */
  toDataUrl(bytes: Uint8Array, type: ImageType): string;
}

export type ImageType = 'image/png' | 'image/jpeg' | 'image/svg+xml';

/** Absolute paths, with the OS's own separators. */
export interface Paths {
  readonly home: string;
  /** `~/Library/Application Support` on macOS, `%APPDATA%` on Windows. */
  readonly appData: string;
  readonly documents: string;
  /** The plugin's own folder for anything it wants to keep: always readable and writable. */
  readonly data: string;
  /** The unpacked package: always readable, never writable. */
  readonly plugin: string;
}

export interface PathHelpers {
  /** Joins with the OS's separator; `..` and `.` are resolved. */
  join(...parts: string[]): string;
  dirname(path: string): string;
  basename(path: string): string;
}

export interface FetchInit {
  /** `GET` by default. */
  method?: string;
  headers?: { [name: string]: string };
  body?: string | Uint8Array;
  /** Milliseconds; 10 000 by default, at most 30 000. */
  timeout?: number;
}

export interface FetchResponse {
  /** After redirects (each of them must be to an allowed host too). */
  readonly url: string;
  readonly status: number;
  /** `status` is 200–299. */
  readonly ok: boolean;
  /** Names in lowercase. */
  readonly headers: Readonly<{ [name: string]: string }>;
  text(): Promise<string>;
  /** Parses the body; the type is not checked. */
  json<T = Json>(): Promise<T>;
  bytes(): Promise<Uint8Array>;
}

export interface ShellResult {
  /** Exit code: a non-zero code does not reject, only a timeout or a failure to start does. */
  code: number;
  stdout: string;
  stderr: string;
}

/**
 * Files, by absolute path. Allowed: `sd.paths.data` and `sd.paths.plugin` (read only), folders and files
 * the person picked in `folder` and `file` fields with `access`, and paths of `fs.read:` / `fs.write:` permissions.
 */
export interface Fs {
  readText(path: string): Promise<string>;
  readBytes(path: string): Promise<Uint8Array>;
  /** Creates missing folders; replaces the file at once (never half-written). */
  writeText(path: string, text: string): Promise<void>;
  /** Creates the file and missing folders. */
  appendText(path: string, text: string): Promise<void>;
  list(dir: string): Promise<DirEntry[]>;
  /** `null` if there is nothing at `path`. */
  stat(path: string): Promise<FileStat | null>;
  /** Creates the folder and missing parents. */
  mkdir(path: string): Promise<void>;
}

export interface DirEntry {
  name: string;
  kind: 'file' | 'dir';
}

export interface FileStat {
  kind: 'file' | 'dir';
  size: number;
  /** Milliseconds since 1970. */
  modified: number;
}

/** Up to 1 MB in all. */
export interface KeyValueStore {
  /** The value is not checked against `T`. */
  get<T extends Json = Json>(key: string): Promise<T | undefined>;
  set(key: string, value: Json): Promise<void>;
  delete(key: string): Promise<void>;
  keys(): Promise<string[]>;
}

export interface Secrets {
  get(key: string): Promise<string | undefined>;
  set(key: string, value: string): Promise<void>;
  delete(key: string): Promise<void>;
}

export interface OAuth {
  /** The redirect URI the provider must accept; the same for all plugins. */
  readonly redirectUri: string;
  /** A valid access token of the `oauth` settings field `key` (refreshed when needed), or `undefined` if not signed in. */
  token(key: string): Promise<string | undefined>;
}

/** Arguments are joined like `console.log` does. */
export interface Log {
  debug(...data: unknown[]): void;
  info(...data: unknown[]): void;
  warn(...data: unknown[]): void;
  error(...data: unknown[]): void;
}

/** Why an `sd` call failed. */
export type SdErrorCode =
  /** Not allowed by the manifest or the person's choices. */
  | 'permission'
  /** Took longer than its limit. */
  | 'timeout'
  /** No response: offline, DNS, TLS. */
  | 'network'
  /** No such file, key or program. */
  | 'not-found'
  /** `sd.applescript` without `launch` and the program is not running. */
  | 'not-running'
  /** Not on this OS: `sd.applescript` on Windows, a macOS-only built-in action. */
  | 'unsupported'
  /** Anything else; the message says what. */
  | 'failed';

/**
 * Every `sd` call rejects with this. Its message is written for people and may be shown in the window as is.
 * Plugin code may throw its own: `throw new SdError('Sign in first', 'permission')`; `code` is `failed` if left out.
 */
export declare class SdError extends Error {
  constructor(message: string, code?: SdErrorCode);
  readonly code: SdErrorCode;
}

// ================================================ // CODE: EXPORTS OF '@deckling/sdk'

export declare const sd: Sd;

/** Marks the default export of plugin.js. Returns its argument. */
export declare function definePlugin(plugin: PluginDefinition): PluginDefinition;

/** Types one action's handlers with its settings: `action<{ uri: string }>({ run(ctx) { ctx.settings.uri } })`. */
export declare function action<S extends Settings = Settings>(handlers: ActionHandlers<S>): ActionHandlers<S>;

// ================================================ // DISTRIBUTION: THE CATALOG

/** The catalog of plugins the app offers in its Plugins tab (PLUGINS.md, "Catalog"). `deckling catalog` writes it. */
export interface CatalogFile {
  /** Format of the catalog: `1`. The app refuses a newer one with a clear message. */
  catalog: 1;
  plugins: CatalogEntry[];
}

/** One package of a plugin. A plugin may have several entries: the app takes the newest one it can run. */
export interface CatalogEntry {
  id: string;
  name: LocalizedString;
  description?: LocalizedString;
  author?: string;
  homepage?: string;
  color?: Color;
  /** The plugin's icon as a `data:` URL, up to 64 KB: the window never goes online. */
  icon?: string;
  version: string;
  api: ApiVersion;
  os: OS[];
  /** The lowest app version that runs it: the first one with its API, or later. */
  minApp: string;
  /** Where the `.deckling` is: an https URL, or a path relative to the catalog. */
  url: string;
  /** SHA-256 of the file, in hex: the app refuses a download that does not match. */
  sha256: string;
  /** Size of the file in bytes: the app downloads no more than that. */
  size: number;
  app?: AppRef;
  /** As in the manifest: the window shows them before the download; the package's own are what counts. */
  permissions?: Permission[];
}
