# Deckling plugins

Deckling is the plugin format and SDK of the StreamDeck app in this repository: the desktop app for a home-made
macro pad with 6 keys and a strip of 5 LEDs. A plugin adds actions a person can put on the keys: "Play a Spotify
playlist", "Add to today's Obsidian note", "Now playing" with the track on the key and an LED lit while music plays.

This file is the source of truth for plugins: the manifest, how plugin code talks to the app, and permissions.
The exact types are in [src/api.ts](src/api.ts) (with the runtime globals in [src/globals.d.ts](src/globals.d.ts));
[manifest.schema.json](manifest.schema.json) checks a manifest in the editor. If they disagree with this text,
one of them is a bug.

> **Status: API 2.** Since 0.14.0 the app installs plugins from a file and runs templates; since 0.15.0 it runs
> plugin code (`main`) in its own process, shows state on the keys and the LED strip, builds lists and signs in.
> Since 0.16.0 there is the SDK — the package `@deckling/sdk` with the types and the `deckling` command line — and the
> app's developer mode, which runs a plugin straight from its folder (see "SDK"). Since 0.17.0 (API 2) a `.deckling`
> opens with a double-click, the app has a catalog of plugins with updates, and list choices have groups, search words
> and fields of their own (see "Lists for fields", "Distribution"). API versions only grow (see "Versions").

"Stream Deck" is a trademark of Elgato. Deckling has nothing to do with Elgato's `.sdPlugin` format or their SDK.

## The device and the app, in short

- **6 keys, 5 LEDs, up to 8 pages.** Each page gives every key its own actions. The board has no screens: what a
  plugin shows appears on the LED strip and on the key caps of the 3D model in the app's window.
- **A key has four lists of actions**, run at different moments of a press:

  | list | when it runs |
  |---|---|
  | `press` | at once when the key goes down |
  | `tap` | on release if the key was not held long enough to count as held, or on any release if the key has nothing in `hold` |
  | `hold` | when the key has been held long enough (still down). Works *while* the key is held: hotkeys stay pressed, an LED stays lit |
  | `release` | on any release |

  Each list runs its steps in order, one after another. A failed step stops the rest of that list, and the window
  shows the error.
- **A plugin action is one more kind of step.** The person adds it to any list, like a built-in action, and fills in
  its form. One action can be on many keys; each copy (an **instance**) has its own settings and a stable `uid`.
- The app runs on **macOS and Windows**. Plugins too: a plugin names the systems it supports, and anything
  macOS-specific (AppleScript) has a Windows path of its own or is left out there.

## A plugin

A plugin is a `.deckling` file: a zip with `manifest.json` at its root, an icon, and optionally code.

```
weather.deckling            (zip)
├── manifest.json
├── icon.svg
├── plugin.js               the code, if the plugin has any: one ES module, built from TypeScript
└── images/…                anything else the plugin needs: state images, data
```

An action works in one of two ways:

- **Template** (`run` in the manifest): a list of the app's built-in actions with the form's values filled in
  (`obsidian://open?vault={{vault}}`). No code. Most of an Obsidian or simple Spotify plugin is templates.
- **Code** (a handler in `plugin.js`): when the action needs state, lists, network or files. Code is written in
  TypeScript against `@deckling/sdk` and runs in its own process (see "Code").

An action can mix them: a template for macOS and code for Windows, or a template for the key press and code that
shows state on the key.

The smallest plugin is a manifest and an icon:

```json
{
  "$schema": "../../sdk/manifest.schema.json",
  "id": "com.example.mute",
  "name": "Mute",
  "version": "0.1.0",
  "api": 1,
  "os": ["mac", "windows"],
  "icon": "icon.png",
  "actions": [
    { "id": "mute", "name": "Mute and light an LED",
      "fields": [{ "key": "led", "type": "led", "label": "LED", "default": 5 }],
      "run": [{ "type": "media", "key": "mute" }, { "type": "led", "led": "{{led}}", "mode": "toggle", "color": "#ff0000" }] }
  ]
}
```

## Package

- A zip archive with the `.deckling` extension. `manifest.json` is at the root, not in a folder.
- Paths inside use `/` between parts; no absolute paths, no `.` or `..` parts, no hidden files, no links.
- At most 20 MB unpacked and 1000 files; `manifest.json` at most 256 KB; each icon at most 256 KB.
- `__MACOSX/` and `.DS_Store`, which Finder's "Compress" adds, are skipped; any other hidden file fails the install.
- No source code inside: `plugin.js` is the built bundle (see "Code: building").
- The app unpacks a plugin into its own folder (see "Inside the app") and never writes there: a plugin's own data
  lives elsewhere (`sd.paths.data`) and survives updates.

## Manifest

`manifest.json`, UTF-8. Types: `Manifest` in [api.ts](src/api.ts); checks: [manifest.schema.json](manifest.schema.json).

| field | required | what it is |
|---|---|---|
| `$schema` | | path or URL of the schema, for the editor; the app ignores it |
| `id` | ✔ | reverse-DNS id in lowercase, `com.example.weather`; never changes. `deckling.*` is for the official plugins |
| `name` | ✔ | text (see "Text for people") |
| `version` | ✔ | semantic version, `1.2.3` or `1.2.3-beta.1`; an update must be greater |
| `api` | ✔ | API version the plugin is written for: `1` |
| `os` | ✔ | where it works: `["mac", "windows"]`, `["mac"]`… The app refuses to install it elsewhere |
| `icon` | ✔ | path in the package: SVG, or square PNG of at least 128 px; at most 256 KB |
| `description` | | text: what the plugin is for |
| `author` | | name |
| `homepage` | | https URL |
| `color` | | `#rrggbb`: accent for the plugin's tiles in the window |
| `app` | | the program the plugin works with (see below) |
| `permissions` | | what the plugin may do beyond harmless built-in actions (see "Permissions") |
| `main` | | path of the code (`plugin.js`). Required when some action has no template for some OS, or is an `indicator` |
| `settings` | | plugin-wide fields, on the plugin's card in the Plugins tab (see "Fields") |
| `actions` | ✔ | at least one action |

### The program a plugin works with: `app`

```json
"app": { "name": "Spotify", "bundleId": "com.spotify.client", "scheme": "spotify" }
```

The program counts as installed if, on macOS, an app with `bundleId` is installed, or, on any OS, some program
handles `scheme:` links. On Windows only `scheme` is used. The app says "Spotify is not found on this computer" on the
plugin's card and in the install dialog (since 0.16.0), and will use it to suggest the plugin to people who have the
program. It never blocks installing or running.

### Actions

| field | required | what it is |
|---|---|---|
| `id` | ✔ | unique within the plugin; letters, digits, `-`, starts with a lowercase letter. Never changes: keys refer to it |
| `name` | ✔ | text |
| `description` | | text: one line under the name in the action picker |
| `icon` | | path in the package; the plugin's icon if absent. Shown on the key cap |
| `os` | | narrower than the plugin's `os`: elsewhere the action is hidden |
| `fields` | | the action's form (see "Fields") |
| `run` | | template (see "Templates") |
| `indicator` | | `true`: the action lights an LED from code. The app adds its own field "LED" to the form, so the person picks which LED (or none) |

When a step of a list reaches a plugin action, the app runs its template for the current OS if it has one, and
otherwise calls the code handler `run` with the same id. Showing state (`appear`) is always code.

### Text for people

Names, labels and hints are either one string or one per language:

```json
"name": { "en": "Play / pause", "ru": "Пауза / играть" }
```

The app shows its own language if it is there, else `en`, else the first one. Code learns the window's language
from `sd.lang` and localizes its own messages and list labels.

## Fields

Fields make a form. An action's `fields` are filled in for each instance; the plugin's `settings` once, on its card
in the Plugins tab. Types: `Field` and `SettingsField` in [api.ts](src/api.ts).

Every field has:

| property | required | what it is |
|---|---|---|
| `key` | ✔ | name of the value: `ctx.settings.key` in code, `{{key}}` in templates. Letters, digits, `_`, starts with a letter; unique within the form |
| `type` | ✔ | see below |
| `label` | ✔ | text |
| `hint` | | text: one line under the field |
| `required` | | the action is not run until the field is filled: the window marks it, and a run fails with "fill in …" |
| `os` | | show the field only on these systems |

| `type` | value | its own properties |
|---|---|---|
| `text` | string | `default`, `placeholder`, `multiline` |
| `number` | number | `default`, `min`, `max`, `step`, `unit` (text after the number: "ms", "%") |
| `toggle` | boolean | `default` |
| `select` | string | `options` (required): a list of `{ value, label, hint? }`, or `{ "list": "<name>" }` — a list the code builds; `default`; `custom`: the person may also type any value (a link, a path); `placeholder` |
| `folder` | absolute path | `access`: `read` or `write` — the plugin may read (or also write) files in the folder the person picked |
| `file` | absolute path | `access` as for `folder`; `extensions`: `["md", "txt"]` |
| `color` | `#rrggbb` | `default` |
| `hotkey` | `cmd+shift+k` | `default`; the window records it like the built-in hotkey action |
| `led` | 1–5, or 0 for all five | `default`; the same numbers as the built-in LED action |

Only in the plugin's `settings`:

| `type` | what it is |
|---|---|
| `secret` | a password or API key. Kept in the Keychain (Credential Manager on Windows), never in the app's settings file. Code reads it with `sd.secrets.get(key)`; it is not in `sd.settings` |
| `oauth` | a "Sign in" button. Properties: `authorizeUrl`, `tokenUrl`, `clientId` (required), `scopes`, `params`. The app runs OAuth 2.0 (authorization code with PKCE) in the browser and keeps the tokens in the Keychain; code gets a fresh access token with `sd.oauth.token(key)`. In `clientId` and `params` values `{{key}}` takes another settings field: a client id the person entered. The redirect URI to register with the provider is `http://127.0.0.1:47391/callback` (`sd.oauth.redirectUri`), the same for all plugins; the app listens there only while someone signs in. If that port is not available, the app uses any free one: with PKCE providers accept any port on `127.0.0.1` (RFC 8252, 7.3), the path stays the same. Best: register one app yourself and put its client id into the manifest — then the person only presses "Sign in". When `clientId` takes a settings field (the person's own app), the window shows the redirect URI next to the button |

Values are saved as JSON with each instance (action fields) or with the plugin (settings). A field the person has
not touched has its `default`, or is absent.

## Templates

`run` is a list of steps for every OS, or one per OS:

```json
"run": [{ "type": "open", "target": "obsidian://open?vault={{vault}}&file={{file}}" }]

"run": {
  "mac": [{ "type": "applescript", "app": "com.spotify.client", "script": "playpause", "launch": true }],
  "windows": [{ "type": "media", "key": "playPause" }]
}
```

On an OS with no steps, the action runs its code instead (and without `main` it is hidden there).

### Steps

A step is a built-in action of the app, written as in the app's settings (`Action` in `app/src/gen`, documented in
`app/CLAUDE.md`, "Настройки программы"), or `applescript`. Properties left out take the app's defaults; only
`media` needs its `key`.

| `type` | properties | permission |
|---|---|---|
| `hotkey` | `keys` (`cmd+shift+4`; by physical key, any layout), `mode` (`tap`, `down`, `up`), `repeat` (in `hold`: repeat while held) | `keyboard` |
| `text` | `text`: types it | `keyboard` |
| `open` | `target`: a link, or a file or folder | `open:<scheme>` for a link; read access for a file or folder |
| `run` | `command`: a shell command in the background | `shell` |
| `media` | `key`: `playPause`, `next`, `prev`, `volumeUp`, `volumeDown`, `mute` | — |
| `page` | `to`: `next`, `prev`, `first`, or a page number from 1 | — |
| `led` | `led` (1–5, 0 — all), `mode` (`toggle`, `on`, `off`), `color`, `color2`, `pattern` (`solid`, `blink`, `breathe`, `strobe`, `run`), `ms` | — |
| `ledsAuto` | — : turns off all indicators | — |
| `music` | `mode` (`toggle`, `on`, `off`), `style` (`spectrum`, `level`, `pulse`), `rainbow`, `color`, `gain` (0–100): light music — the strip follows the sound the computer plays. macOS | — |
| `lang` | `to`: `next`, `last` (like ⌃Space), or a layout id. macOS | — |
| `delay` | `ms`, up to 10 000 | — |
| `screenshot` | `monitor` (empty: under the mouse), `to` (`file`, `clipboard`, `both`), `area` (the person selects a part of the screen and can draw on it; Windows) | — |
| `claude` | `folder`, `terminal` (`auto`, `ghostty`, `terminal`), `voice`, `key`: Claude Code in a terminal | `shell` |
| `raycast` | `link` (`raycast://…`), `title`. macOS | `open:raycast` |
| `applescript` | `app` (bundle id), `script`, `launch`. macOS; see "AppleScript" | `applescript:<app>` |

Opening a program by name (`open` with `Safari`) is not available to plugins.

A plugin action's template runs in place of the action, as part of the key's list: the next step of the list waits
for it, and a failed step stops the list. In `hold` the steps behave as they do on a key: hotkeys stay pressed and
an LED stays lit while the key is held, `claude` with `voice` dictates while it is held.

### Placeholders

`{{key}}` takes the value of the action's field `key` (spaces inside the braces are allowed). It is replaced once:
a value containing `{{…}}` is not replaced again. A placeholder must name a field of the same action. There is no
way to write a literal `{{key}}`.

| where `{{key}}` is | what is inserted |
|---|---|
| it is the whole value: `"led": "{{led}}"`, `"target": "{{url}}"` | the value with its own type (number, boolean, string), as is. This is the only way to fill a number, a boolean or a choice like `mode` |
| `open.target` that starts with a scheme (`obsidian://…`), `raycast.link` | percent-encoded, like `encodeURIComponent` |
| `run.command` | one quoted shell argument: `'…'` on macOS (`'` becomes `'\''`); `"…"` on Windows, where a value containing `"` or `%` fails the step instead |
| `applescript.script` | an AppleScript string literal: `"…"` with `\` and `"` escaped |
| anywhere else (`text.text`, `hotkey.keys`, a path in `open.target`) | as is |

Numbers are written as in JSON (`42`, `0.5`), booleans as `true` and `false`, an empty or absent value as an empty
string. Escaping protects against values that break a link or a command by accident (a note called `Q&A`, a
playlist with a quote); the values come from the person's own settings.

## Code

### Runtime

- Each plugin with code runs in **its own process**: the app starts itself as `StreamDeck --plugin-host <folder>`.
  A crash or an endless loop in a plugin does not touch the app or other plugins.
- The engine is **QuickJS**: ECMAScript 2023, ES modules, `async`/`await`. It is not Node and not a browser:
  - there is no DOM, no `require`, no `process`, no Node modules (`fs`, `net`, `child_process`), no `Buffer`;
  - there is no global `fetch` — use `sd.fetch`;
  - globals beyond ECMAScript: `console`, `setTimeout`/`setInterval` and their `clear…`, `queueMicrotask`,
    `TextEncoder`/`TextDecoder` (UTF-8), `atob`/`btoa`, `crypto.getRandomValues`/`randomUUID`.
    That is all: [src/globals.d.ts](src/globals.d.ts).
- `plugin.js` is **one ES module**. Its only import is `@deckling/sdk`, which the host provides. npm packages work if
  they need nothing beyond the above; they are bundled into `plugin.js`.
- Everything the plugin does to the system goes through `sd`, and `sd` checks it against the plugin's permissions.
  That is why plugins are TypeScript and nothing else.

### Building

`deckling build` (see "SDK") bundles `src/plugin.ts` and its dependencies with esbuild into the manifest's `main`:
`format: "esm"`, `platform: "neutral"` (with `mainFields: ["module", "main"]`, so npm packages resolve),
`target: "es2023"`, `external: ["@deckling/sdk"]`, no minification, source map inline but without the sources
(`sourcesContent: false`): the host maps the places in error stacks to the TypeScript (`plugin.js:41:13` becomes
`src/plugin.ts:27:9` in the log), and the package still carries no source code. Anything else left outside the
bundle fails the build. Before bundling it checks the types with the plugin's own TypeScript (`tsc --noEmit`), with
`"lib": ["es2023"]` and `"types": []` plus the SDK's globals (`tsconfig.plugin.json` of the package): the DOM or
Node typings would promise globals that do not exist.

### The module

`plugin.js` exports a plugin definition as default:

```ts
import { action, definePlugin } from '@deckling/sdk';

export default definePlugin({
  actions: {
    // by action id from the manifest
    playlist: action<{ uri: string }>({
      async run(ctx) { /* ctx.settings.uri */ },
    }),
  },
  lists: {
    // for select fields with "options": { "list": "playlists" }
    async playlists(ctx) { return [{ value: 'spotify:playlist:…', label: 'Focus' }]; },
  },
  start() { /* once, before anything else */ },
  stop() { /* before the process ends */ },
});
```

`action<S>()` only gives the handlers the type of their settings; describe it with a `type`, not an `interface`.
Without it, `ctx.settings` is `Settings`: every value is `string | number | boolean | undefined`.

### Running: `run`

`run(ctx)` is called when a key's list reaches the action and it has no template for this OS.

- `ctx.trigger` says which list: `press`, `tap`, `hold`, `release`. `ctx.key` is the key (1–6, or 0 when the window's
  "Test" button runs it), `ctx.page` its page (from 1).
- The rest of the list waits: `run` must settle within **5 s**, otherwise the step fails as timed out.
- **Hold.** In the `hold` list, `run` may return (or resolve to) a function: the app calls it when the key is released.
  So an action works while the key is held — press a key on start, release it in the returned function.
- A thrown error (or a rejected promise) fails the step: the rest of the list does not run, and the window shows
  "<plugin>: <message>". Write the message for people, in `sd.lang`.
- `sd.do(…)` called during `run` belongs to that list: it runs right there, in order.

### Visibility: `appear`

An instance is **visible** while its page is the current page and someone can see it: the board is connected or
the app's window is open. When an instance becomes visible, `appear(ctx)` is called. It may return a function;
the app calls it when the instance disappears (another page, board disconnected and window closed, the action was
removed, the plugin stops).

This is where state is shown and kept fresh. Poll only while visible:

```ts
appear: ctx => ctx.every(2000, () => show(ctx)),
```

`ctx.every(ms, fn)` calls `fn` at once and then every `ms` (at least 250) after the previous call settled, while
the instance is visible; it stops by itself when the instance disappears. A thrown error is logged and does not
stop it. It returns a function that stops it.

When the person changes an instance's settings while it is visible, the app ends it (the function from `appear`
runs) and calls `appear` again with the new settings.

### State on the key: `ctx.setState`

```ts
ctx.setState({ title: 'Song 2', image: coverDataUrl, on: true, color: '#1db954' });
```

| field | what it shows |
|---|---|
| `title` | replaces the key's label on the key cap in the window: a track name. Up to 40 characters are shown |
| `image` | replaces the icon on the key cap: a path in the package (`images/on.svg`) or a `data:` URL — PNG, JPEG or SVG, up to 256 KB (`sd.toDataUrl` makes one from bytes) |
| `on` | the LED the person picked for this action is lit. Only for actions with `indicator: true` |
| `color` | colour of that LED; the plugin's `color`, or white |
| `pattern` | `solid` (default), `blink`, `breathe`, `strobe`, `run` |

Each call is merged into the instance's last state: a field left out is kept, `null` clears it, `setState(null)`
clears everything. The app keeps the last state until the plugin sets another or its process stops.

The board has no screens, so on the device only the LED shows. It shows while the instance is visible. It covers the
page's own lighting and page dots; an indicator lit by the built-in LED action, the LED of a held key and the window's
test fill cover it. For an LED that stays lit on every page, use the built-in LED action: `sd.do({ type: 'led', … })`.

### Lists for fields

A `select` field with `"options": { "list": "vaults" }` asks `lists.vaults(ctx)` when the form opens. `ctx.settings`
holds the form's values as they are now (possibly incomplete) — the values of the manifest's fields, not those of
choices' fields — so a list can depend on another field. Return `Option`s (`{ value, label, hint?, icon? }`); settle
within **10 s**. A thrown error is shown under the field.

With API 2 (StreamDeck 0.17.0) a choice can say more:

| property | what it is |
|---|---|
| `icon` | a `data:` URL or a path in the package, as before — and also the absolute path of an image file the plugin may read (PNG, JPEG, SVG; see "Files"). PNGs are scaled down to 64 px: the list shows them small |
| `group` | heading of the group the choice is under. A list with groups, or one of more than 12 choices, is shown as a list with a search field instead of a drop-down |
| `keywords` | more words the search finds the choice by (another language, synonyms); not shown |
| `fields` | fields of this choice, shown under the list while it is chosen: the arguments of a command. Their values are saved in the instance's settings by their keys, like those of the manifest's fields (keep the keys apart from them); when another choice is picked, the window drops the values of the old one's fields. Only the simple types: `text`, `number`, `toggle`, `select` with fixed `options`, `color`, `hotkey`, `led`; at most 12 |

```ts
lists: {
  async commands() {
    return [{ value: 'raycast://extensions/raycast/system-actions/set-volume', label: 'Set Volume', group: 'System Actions',
      icon: 'images/power.svg', keywords: 'громкость', fields: [{ key: 'arg_volume', type: 'text', label: 'Volume (0-100)', required: true }] }];
  },
},
```

A choice's fields are for code: templates cannot name them (a `{{key}}` must name a field of the manifest). The window
marks a required one, but the action still runs without it: check in `run`.

### The `sd` object

| member | what it does | permission |
|---|---|---|
| `sd.do(actions)` | runs built-in actions, like a key's list | that of each action (table in "Templates: Steps") |
| `sd.fetch(url, init?)` | HTTP request; rejects only when there is no response — check `ok` | `net:<host>` |
| `sd.applescript(app, script, { launch? })` | AppleScript in the program `app`; returns the result as text | `applescript:<app>` |
| `sd.shell(command, { timeout? })` | a command in the person's shell; `{ code, stdout, stderr }` | `shell` |
| `sd.fs.readText`, `readBytes`, `writeText`, `appendText`, `list`, `stat`, `mkdir` | files | see "Files" |
| `sd.storage.get`, `set`, `delete`, `keys` | the plugin's own JSON store, up to 1 MB | — |
| `sd.secrets.get`, `set`, `delete` | the plugin's own secrets in the Keychain / Credential Manager | — |
| `sd.oauth.token(key)` | a valid access token of the `oauth` settings field `key`, or `undefined` | `net:` for the token host |
| `sd.log.debug`, `info`, `warn`, `error` | the app's technical log, as `plugin:<id>` (`console` does the same) | — |
| `sd.toDataUrl(bytes, type)` | `data:` URL for `image` and list icons | — |
| `sd.os`, `sd.lang`, `sd.appVersion`, `sd.api`, `sd.plugin` | where and in what the plugin runs | — |
| `sd.settings` | plugin-wide settings, without secrets and sign-ins | — |
| `sd.paths.home`, `appData`, `documents`, `data`, `plugin`; `sd.path.join`, `dirname`, `basename` | absolute paths with the OS's separators | — |

Every `sd` call rejects with `SdError`; its `code` is `permission`, `timeout`, `network`, `not-found`, `not-running`,
`unsupported` or `failed`, and its message is written for people. Code may throw its own:
`throw new SdError('Sign in first', 'permission')` (`code` is `failed` if left out).

`sd.do` outside `run` (from `appear` or a timer) queues its actions as a list of their own. A macOS-only action
(`lang`, `raycast`) fails with `unsupported` on Windows.

`sd.applescript` rejects with `not-running` when the program is not running, unless `launch` is set: polling a
program must not start it. On Windows it always rejects with `unsupported`.

### Lifecycle

- The plugin's process starts when it is first needed: an instance becomes visible, a `run`, a list. Then
  `start()` (within **5 s**), then the events.
- It stops after **5 minutes** with nothing visible and no calls, when the plugin is turned off or updated, when its
  settings change (it starts again with the new ones), and when the app quits. `stop()` gets **1 s**.
  So keep what matters in `sd.storage`, not in variables.
- A process that crashes or stops answering is restarted. After **3 crashes in a minute** the plugin is paused: its
  card in the Plugins tab shows the error and a "Restart" button, its actions fail with that error.

### Limits

| what | limit |
|---|---|
| `run` | settles within 5 s |
| function from `run` (hold end) or `appear` | 2 s |
| `start` / `stop` | 5 s / 1 s |
| a list | 10 s |
| JavaScript running without a pause (no `await`) | 1 s, then it is interrupted with an error |
| memory of the process | 64 MB |
| `sd.fetch` | 10 s by default, `timeout` up to 30 s; response up to 10 MB |
| `sd.shell` | 10 s by default, `timeout` up to 60 s; output up to 1 MB |
| `sd.storage` | 1 MB |
| `ctx.every` | at least every 250 ms |
| `image` in state | 256 KB |

## SDK

The npm package `@deckling/sdk` (Node 20.12 or newer): the types of `'@deckling/sdk'` and the command line `deckling`.
It is not on npm yet: in this repository `npm install` in the root builds it and links it to the examples and the
official plugins, and `node_modules/.bin/deckling` runs it.

```sh
npx @deckling/sdk create my-plugin   # or: npm install --save-dev @deckling/sdk, then npx deckling …
cd my-plugin && npm install
npm run dev                          # deckling dev
```

| command | what it does |
|---|---|
| `deckling create <folder>` | a new plugin in TypeScript: `manifest.json`, `icon.svg`, `src/plugin.ts`, `package.json` with the scripts below, `tsconfig.json`. Asks for the name and the id on a terminal; `--name`, `--id`, `--yes` |
| `deckling dev [folder]` | runs the plugin in the app straight from its folder (see "Developer mode"): builds, links the folder, rebuilds on every save of the sources, the manifest or the icons, checks the manifest and asks the app to reload the plugin; checks the types after each build without holding up the reload; prints the plugin's log until Ctrl+C |
| `deckling build [folder]` | checks the manifest and the types, bundles the code (see "Code: building"). `--no-check` skips the types |
| `deckling validate [folder]` | `manifest.json` against the schema and the rules beyond it (see "Inside the app: checks beyond the schema"), and the files it names. Lists every problem with its place: `actions[2].run[0].key: …` |
| `deckling pack [folder]` | builds, validates and packs into `dist/<last part of the id>-<version>.deckling` (`--out <dir>`), printing its SHA-256. Hidden files, `node_modules`, the sources and the tooling (`src/`, `test/`, `dist/`, `package.json`, lock files, `tsconfig*.json`, `*.ts`, `*.map`, `*.md`) stay out; everything else in the folder goes in |
| `deckling catalog <packages or folders>` | makes or updates a catalog (see "Catalog") from `.deckling` files, checking each as an install would: `--out catalog.json`, `--url <where the files will be>` (the file name is added; without it, the URL is the file name, next to the catalog). Entries of other plugins stay; of the same plugin, the newest entry for each `minApp` |

A plugin folder made by `create`:

```
my-plugin/
├── manifest.json        "$schema": "./node_modules/@deckling/sdk/manifest.schema.json"
├── icon.svg
├── src/plugin.ts        import { action, definePlugin, sd } from '@deckling/sdk'
├── package.json         scripts: dev, build, check, validate, pack
└── tsconfig.json        { "extends": "@deckling/sdk/tsconfig.plugin.json", "include": ["src"] }
```

The package also holds this file (`PLUGINS.md`) and `manifest.schema.json`. Two examples are in the repository:
`sdk/examples/hello` (a greeting on the key cap: `appear`, `run`, `setState`, a form field) and `sdk/examples/counter`
(an indicator: state on the key cap, an LED of the strip, `sd.storage`, `ctx.trigger`).

### Developer mode

The app's Plugins tab has a "Developer mode" switch at the bottom of its list. With it on, the app loads plugins
straight from linked folders, without packing and installing them:

- A folder is linked by `deckling dev` or by "Link a folder…" in the Plugins tab, and stays linked until "Unlink" on
  its card. Links and the switch are kept by the app (`dev.json` next to its `config.json`).
- A plugin from a folder goes through the same checks as an install, except the version. It works like an installed
  one, keeps the same settings, data, secrets and sign-ins (they belong to its id) and **wins over an installed plugin
  with the same id** while its folder is linked: the official plugins are debugged on the keys that already use them.
  Two linked folders with the same id: the second one is refused.
- The app does not watch the folder. It reads it again on "Reload" on the plugin's card, or when `deckling dev` asks
  after a build; then it restarts the plugin's process.
- The card shows the folder and the plugin's log (`sd.log`, `console`, errors, the process starting and crashing).
  In developer mode every plugin with code shows its log and gets a "Restart" button.

How `deckling dev` reaches the app: it starts the app's executable once more with `--dev-link <folder>` or
`--dev-reload <folder>`. The app runs only once, so that second start hands its arguments to the running copy and
quits at once. Then `dev` waits for the app to write in its log that it took the folder: an app older than 0.16.0
ignores the arguments, and `dev` says so instead of reporting a link that did not happen. When the app is not running, it starts with the folder linked (on macOS through `open`, so that macOS
sees the app itself, not a child of the terminal). `deckling dev` looks for the app in `/Applications` and
`~/Applications` on macOS (then by its bundle id), in `%LOCALAPPDATA%\StreamDeck` and `%ProgramFiles%\StreamDeck` on
Windows; `DECKLING_APP` points to it elsewhere. The plugin's log comes from the app's log file, `streamdeck.log`.

## Permissions

A plugin can do only what its manifest asks for, and the person agrees to it when installing. Built-in actions that
cannot hurt need nothing: `media`, `page`, `led`, `ledsAuto`, `music` (the plugin does not hear the sound), `lang`,
`delay`, `screenshot` (it saves into the person's own screenshot folder; the plugin does not see the picture).

| permission | allows | the install dialog says |
|---|---|---|
| `keyboard` | `hotkey` and `text` | "Press keys and type text in any program". **Warning**: this is as much as a person at the keyboard can do |
| `shell` | `run`, `claude`, `sd.shell` | "Run commands on this computer". **Warning**: full access to files and programs |
| `open:<scheme>` | `open` of links of this scheme; `open:raycast` also `raycast` | "Open obsidian:// links" |
| `applescript:<bundle id>` | AppleScript to this one program (macOS) | "Control Spotify" (the program's name). **Warning** for programs through which a script reaches everything: terminals, System Events, Finder, script editors, Shortcuts |
| `net:<host>` | `sd.fetch` to this host over https (http only for `localhost` and `127.0.0.1`). `net:*.example.com` covers subdomains, not `example.com` itself; a port is written `net:localhost:8080` | "Connect to api.spotify.com" |
| `fs.read:<path>` | read files under the path | "Read …/obsidian/obsidian.json" |
| `fs.write:<path>` | read and write files under the path | "Change files in Documents/Notes" |

`keyboard` and `shell` are effectively full access: a plugin that types can open a terminal and type into it.
The dialog says so, and a plugin that can do without them should.

### Files

A plugin may read and write files only:
- in its own data folder `sd.paths.data` (read and write) and its package `sd.paths.plugin` (read);
- in a folder or file the person picked in a `folder` or `file` field with `access`: the choice is the permission,
  so nothing is asked at install. The pick of any instance counts, as long as it is saved in the app's settings;
- under the paths of its `fs.read:` and `fs.write:` permissions.

Permission paths start with `{home}`, `{appData}` (`~/Library/Application Support` on macOS, `%APPDATA%` on
Windows) or `{documents}`, and use `/` on every OS: `fs.read:{appData}/obsidian/obsidian.json`. A path covers
itself and everything below it. Links are resolved before the check.

### Network

Only https to the hosts of `net:` permissions; redirects are followed only to such hosts too. The OAuth token host
also needs a `net:` permission.

### AppleScript

AppleScript is how many macOS programs are controlled, but a script can reach far beyond its program. So:

- The app runs `script` inside `tell application id "<app>" … end tell`, and only for an `app` named in an
  `applescript:` permission.
- Before running, it removes comments and string literals and refuses the script if what is left contains any of
  the words `application`, `app`, `script`, `shell`, `system`, `location`, `clipboard`, `file`, `folder`, `alias`,
  `POSIX`, `path`, `read`, `write`, `access`, `info`, or the character `«`. That keeps the script talking to its
  own program: no other programs, no `do shell script`, no files, no raw Apple events.
- This check is a safeguard, not a sandbox. The other line is macOS itself: the first script to a program asks the
  person to allow it ("Automation"). Plugins in the catalog are also read before they get there.
- The plugin process is the app itself, so macOS does not ask again for a program the app already controls (it
  opens Claude Code in Terminal and Ghostty). That is why the install dialog warns about programs through which a
  script can do anything: terminals type commands, System Events presses keys, Finder handles files. A host signed
  on its own, with its own Automation grants, may come when the catalog opens to other authors.

### Install and update

The install dialog lists every permission in the people's words above. An update that asks for more permissions
asks again; one that asks for fewer updates quietly. Templates use the same permissions as code: a template with a
`hotkey` step needs `keyboard`.

## Versions

- `api` in the manifest is the API version the plugin is written for. The app supports every API version up to its
  own and refuses a plugin with a newer one: "This plugin needs StreamDeck 0.17.0 or newer".
- After the SDK ships, API versions only grow: a new version adds (functions, field types, permissions) and never
  breaks a plugin written for an older one. Until then, API 1 may still change.

  | API | first app version | what it adds |
  |---|---|---|
  | 1 | 0.16.0 (templates since 0.14.0, code since 0.15.0) | |
  | 2 | 0.17.0 | list choices: `group`, `keywords`, `fields`, `icon` from a readable file (see "Lists for fields") |

  Use the lowest API that has what the plugin needs: a plugin with `"api": 2` does not install in 0.16.0.

- A plugin's `version` decides updates: only a greater version replaces an installed one.
- A plugin that is turned off or removed takes nothing with it: keys keep its actions and their settings, the window
  shows "Plugin Spotify is not installed" (or "is turned off") on them, and running one fails with that message.

## Distribution

- **From a file** (from 0.14.0): "Install from file…" in the Plugins tab. The install dialog lists the permissions;
  an update marks the new ones.
- **Double-click** on a `.deckling` (from 0.17.0), or "Open With → StreamDeck": the app opens (or comes forward) with
  the same install dialog. The app registers the type `local.streamdeck.host.deckling` on macOS and the extension on
  Windows.
- **Catalog** (from 0.17.0): the Plugins tab lists the plugins of the catalog that are not installed yet, and marks
  the installed ones that have a newer version (the tab shows how many). See "Catalog".
- **The SDK** (0.16.0): see "SDK". The official plugins (Obsidian, Spotify, Claude Code, Raycast) live in `plugins/` of
  this repository and are built with the same SDK: `npm run plugins` (in the root or in `app/`) runs `deckling pack`
  for each into `plugins/dist/<name>-<version>.deckling`; the app's own tests check their manifests and run their code.
- **Shipped with the app** (0.17.0): Claude Code and Raycast were built-in actions; now they are the plugins
  `deckling.claude-code` and `deckling.raycast`, packed into the app itself. On start the app installs one (without a
  dialog: it is part of the app) if its program is on the computer or a key still has the old built-in action, and
  moves those keys to the plugin with the same settings. A plugin the person removed does not come back by itself.

### Catalog

A JSON file the app reads over https. The official one is `plugins/catalog.json` in the repository of the app, and
the packages are assets of its release `plugins`; `npm run catalog` in the root packs the official plugins and writes
it. At first it lists only them (`deckling.*`); opening it to others will not change the format. Types: `CatalogFile`
and `CatalogEntry` in [api.ts](src/api.ts).

```json
{
  "catalog": 1,
  "plugins": [
    { "id": "deckling.obsidian", "name": "Obsidian", "version": "1.1.0", "api": 1, "os": ["mac", "windows"],
      "minApp": "0.16.0", "url": "https://github.com/…/releases/download/plugins/obsidian-1.1.0.deckling",
      "sha256": "cb182ded…", "size": 7448, "description": { "en": "…", "ru": "…" }, "author": "Deckling",
      "color": "#7c3aed", "icon": "data:image/svg+xml;base64,…", "app": { "name": "Obsidian", "bundleId": "md.obsidian" },
      "permissions": ["open:obsidian", "fs.read:{appData}/obsidian/obsidian.json"] }
  ]
}
```

- `catalog` is the format: `1`. An app that knows an older format says it needs a newer StreamDeck.
- One entry is one package. `minApp` is the lowest app version that runs it (the first one with its API, or later),
  `url` an https URL or a path relative to the catalog, `sha256` and `size` those of the file. `name`, `description`,
  `icon` (a `data:` URL up to 64 KB: the window never goes online), `app` and `permissions` are for the list and the
  card before the download; the package's own manifest is what counts at install.
- A plugin may have several entries: for each, the app takes the newest one it can run (its OS, its API, `minApp`), and
  shows the newest one it cannot with the reason ("Needs StreamDeck 0.18.0 or newer").
- An entry with a mistake is skipped; the rest of the catalog works.

The app reads the catalog a minute after it starts, then once a day, and on "Check" in the Plugins tab; the last one
it got stays next to its settings, so the list is there offline. "Install" downloads the file (no more than `size`),
checks its size and SHA-256 against the entry — a file that does not match is refused — and shows the install dialog,
as for a file. An update that asks for no new permissions installs at once; one that does shows the dialog with the
new ones marked. `DECKLING_CATALOG` (a URL or a file) points the app to another catalog, to try one.

## Examples

### Obsidian: templates and a little code

```json
{
  "id": "deckling.obsidian",
  "name": "Obsidian",
  "version": "1.0.0",
  "api": 1,
  "os": ["mac", "windows"],
  "icon": "icon.svg",
  "color": "#7c3aed",
  "app": { "name": "Obsidian", "bundleId": "md.obsidian", "scheme": "obsidian" },
  "permissions": ["open:obsidian", "fs.read:{appData}/obsidian/obsidian.json"],
  "main": "plugin.js",
  "actions": [
    { "id": "open", "name": { "en": "Open a note", "ru": "Открыть заметку" },
      "fields": [
        { "key": "vault", "type": "select", "label": { "en": "Vault", "ru": "Хранилище" }, "options": { "list": "vaults" }, "required": true },
        { "key": "file", "type": "text", "label": { "en": "Note", "ru": "Заметка" }, "placeholder": "Inbox/Ideas" }
      ],
      "run": [{ "type": "open", "target": "obsidian://open?vault={{vault}}&file={{file}}" }] },
    { "id": "append", "name": { "en": "Add to daily note", "ru": "Дописать в ежедневную заметку" },
      "fields": [
        { "key": "vault", "type": "folder", "access": "write", "label": { "en": "Vault folder", "ru": "Папка хранилища" }, "required": true },
        { "key": "text", "type": "text", "multiline": true, "default": "- [ ] ", "label": { "en": "Text", "ru": "Текст" } }
      ] }
  ]
}
```

```ts
import { action, definePlugin, sd } from '@deckling/sdk';

// vaults Obsidian knows: its own settings file (permission fs.read:{appData}/obsidian/obsidian.json)
async function vaults(): Promise<{ value: string; label: string; hint: string }[]> {
  const file = sd.path.join(sd.paths.appData, 'obsidian', 'obsidian.json');
  const conf = JSON.parse(await sd.fs.readText(file)) as { vaults?: { [id: string]: { path: string } } };
  return Object.values(conf.vaults ?? {}).map(v => ({ value: sd.path.basename(v.path), label: sd.path.basename(v.path), hint: v.path }));
}

// "YYYY-MM-DD" and the like: the tokens Obsidian's default daily note format uses
const pad = (n: number) => String(n).padStart(2, '0');
const formatDate = (d: Date, format: string) =>
  format.replace('YYYY', String(d.getFullYear())).replace('MM', pad(d.getMonth() + 1)).replace('DD', pad(d.getDate()));

type Append = { vault: string; text: string };

export default definePlugin({
  actions: {
    append: action<Append>({
      async run(ctx) {
        const { vault, text } = ctx.settings;
        // the vault folder was picked in a folder field with access "write": that is the permission
        const confFile = sd.path.join(vault, '.obsidian', 'daily-notes.json');
        const conf = (await sd.fs.stat(confFile))
          ? JSON.parse(await sd.fs.readText(confFile)) as { folder?: string; format?: string }
          : {};
        const name = formatDate(new Date(), conf.format || 'YYYY-MM-DD');
        await sd.fs.appendText(sd.path.join(vault, conf.folder ?? '', `${name}.md`), `\n${text}`);
      },
    }),
  },
  lists: { vaults },
});
```

### Spotify: AppleScript on macOS, the Web API on Windows

On macOS Spotify is controlled with its own AppleScript and needs no sign-in. On Windows there is no AppleScript:
playback keys go through the media keys, and everything else through the Spotify Web API, which needs a sign-in.
The plugin's author registers one app at developer.spotify.com (redirect URI `http://127.0.0.1:47391/callback`) and puts
its client id into the manifest: the person only presses "Sign in". Spotify lets an app of its Personal tier sign in at
most 5 accounts; more needs its Business tier. (A plugin can also let each person enter their own client id:
`"clientId": "{{clientId}}"` with a `text` settings field — then the window shows the redirect URI to register.)

```json
{
  "id": "deckling.spotify",
  "name": "Spotify",
  "version": "1.0.0",
  "api": 1,
  "os": ["mac", "windows"],
  "icon": "icon.svg",
  "color": "#1db954",
  "app": { "name": "Spotify", "bundleId": "com.spotify.client", "scheme": "spotify" },
  "permissions": ["applescript:com.spotify.client", "net:api.spotify.com", "net:accounts.spotify.com", "net:i.scdn.co"],
  "main": "plugin.js",
  "settings": [
    { "key": "account", "type": "oauth", "label": { "en": "Spotify account", "ru": "Аккаунт Spotify" },
      "authorizeUrl": "https://accounts.spotify.com/authorize", "tokenUrl": "https://accounts.spotify.com/api/token",
      "clientId": "0123456789abcdef0123456789abcdef", "scopes": ["user-read-playback-state", "user-modify-playback-state", "playlist-read-private"] }
  ],
  "actions": [
    { "id": "playPause", "name": { "en": "Play / pause", "ru": "Пауза / играть" },
      "run": {
        "mac": [{ "type": "applescript", "app": "com.spotify.client", "script": "playpause", "launch": true }],
        "windows": [{ "type": "media", "key": "playPause" }]
      } },
    { "id": "playlist", "name": { "en": "Play a playlist", "ru": "Включить плейлист" },
      "fields": [{ "key": "uri", "type": "select", "label": { "en": "Playlist", "ru": "Плейлист" },
                   "options": { "list": "playlists" }, "custom": true, "required": true }],
      "run": { "mac": [{ "type": "applescript", "app": "com.spotify.client", "script": "play track {{uri}}", "launch": true }] } },
    { "id": "nowPlaying", "name": { "en": "Now playing", "ru": "Сейчас играет" }, "indicator": true }
  ]
}
```

```ts
import { action, definePlugin, sd, SdError, type InstanceContext } from '@deckling/sdk';

const SPOTIFY = 'com.spotify.client';
type Track = { title: string; playing: boolean; art?: string };

// macOS: Spotify's own AppleScript, no sign-in needed
async function trackMac(): Promise<Track | undefined> {
  const out = await sd.applescript(SPOTIFY,
    'if player state is stopped then return ""\n' +
    'return (name of current track) & linefeed & (player state as text) & linefeed & (artwork url of current track)');
  if (!out) return undefined;
  const [title = '', state, art] = out.split('\n');
  return { title, playing: state === 'playing', art };
}

// Windows (and lists on both): the Web API with the account from the plugin settings
async function api<T>(path: string, init: { method?: string; body?: string } = {}): Promise<T | undefined> {
  const token = await sd.oauth.token('account');
  if (!token) throw new Error(sd.lang === 'ru' ? 'Войдите в Spotify в настройках плагина' : 'Sign in to Spotify in the plugin settings');
  const res = await sd.fetch(`https://api.spotify.com/v1${path}`, { ...init, headers: { authorization: `Bearer ${token}` } });
  if (!res.ok) throw new Error(`Spotify: ${res.status}`);
  return res.status === 204 ? undefined : res.json<T>();
}

type Playing = { is_playing: boolean; item?: { name: string; album: { images: { url: string }[] } } };
async function trackWeb(): Promise<Track | undefined> {
  const data = await api<Playing>('/me/player/currently-playing');
  if (!data?.item) return undefined;
  return { title: data.item.name, playing: data.is_playing, art: data.item.album.images.at(-1)?.url };
}

const covers = new Map<string, string>();
async function cover(url: string | undefined): Promise<string | null> {
  if (!url) return null;
  let image = covers.get(url);
  if (!image) {
    image = sd.toDataUrl(await (await sd.fetch(url)).bytes(), 'image/jpeg');
    covers.set(url, image);
  }
  return image;
}

async function show(ctx: InstanceContext): Promise<void> {
  let track: Track | undefined;
  try {
    track = sd.os === 'mac' ? await trackMac() : await trackWeb();
  } catch (e) {
    if (!(e instanceof SdError && e.code === 'not-running')) throw e;
  }
  ctx.setState(track ? { title: track.title, image: await cover(track.art), on: track.playing, color: '#1db954' } : null);
}

export default definePlugin({
  actions: {
    nowPlaying: action({
      appear: ctx => ctx.every(2000, () => show(ctx)),
      async run() {
        if (sd.os === 'mac') await sd.applescript(SPOTIFY, 'playpause', { launch: true });
        else await sd.do({ type: 'media', key: 'playPause' });
      },
    }),
    // on macOS the template plays it; on Windows there is no template, so this runs
    playlist: action<{ uri: string }>({
      async run(ctx) {
        await api('/me/player/play', { method: 'PUT', body: JSON.stringify({ context_uri: ctx.settings.uri }) });
      },
    }),
  },
  lists: {
    async playlists() {
      const page = await api<{ items: { uri: string; name: string; tracks: { total: number } }[] }>('/me/playlists?limit=50');
      return (page?.items ?? []).map(p => ({ value: p.uri, label: p.name, hint: String(p.tracks.total) }));
    },
  },
});
```

---

## Inside the app

For whoever builds the plugin support into the app (stages 3–6 of the plan) and the SDK. Plugin authors do not need this.

### Where things are

| what | where |
|---|---|
| installed plugins | `<app data>/local.streamdeck.host/plugins/<id>/` — the unpacked package, replaced on update |
| a plugin's own data | `<app data>/local.streamdeck.host/plugin-data/<id>/` — `sd.paths.data`; `storage.json` for `sd.storage` |
| secrets and OAuth tokens | Keychain / Credential Manager, service `local.streamdeck.host.plugin.<id>`, account — the key |

`<app data>` is `~/Library/Application Support` on macOS and `%APPDATA%` on Windows, as for `config.json`.

### In `config.json`

A plugin action on a key is one more variant of `Action` (`config.rs`, stage 3):

```json
{ "type": "plugin", "plugin": "deckling.spotify", "action": "playlist", "uid": "k3f9q2m1",
  "settings": { "uri": "spotify:playlist:37i9dQZF1DX0XUsuxWHRQd" }, "led": 0 }
```

- `uid` is made when the action is added and never changes when keys and actions are moved; a copied action gets
  a new one.
- `settings` are the form's values, kept as JSON as they are: `normalized()` does not touch them, and a plugin that
  is missing does not lose them.
- `led` only for `indicator` actions: the LED the person picked, 1–5; 0 or absent — none.

Plugin-wide settings and whether a plugin is on: `"plugins": { "deckling.spotify": { "enabled": true,
"settings": { "clientId": "…" } } }`. No entry means on. Removing a plugin removes its entry. Secrets and tokens are
never here.

`uid` is made by the window (8 characters, `a-z0-9`): when an action is added, when a copied key is pasted, and at
start for any that is empty or repeated. The app does not make them: the window sends the whole settings and never
gets them back, so a `uid` made by the app would be lost on the next save.

### Templates in the app (0.14.0)

- `src-tauri/src/plugins.rs`: the package, the checks, install and update (unpacked into `.new-<id>`, then swapped with
  the old folder), the installed plugins in memory, and `plan`: a plugin step on a key becomes built-in actions with the
  values filled in and each step checked against the permissions. The actions thread runs them as part of the key's list.
- The checks report the first problem in the app's language, with where it is (`actions[2].run[0].key: …`). The shape
  check repeats [manifest.schema.json](manifest.schema.json); a test runs good and broken manifests through both.
- `applescript` runs `osascript` with the script on stdin, inside `tell application id "<app>"`; without `launch`, inside
  `if application id "<app>" is running … else error number -600`. The step waits up to 5 s; the first script to a
  program waits for the person to answer macOS's Automation question, so after 5 s the step fails and `osascript` goes
  on by itself.
- Window commands: `list_plugins`, `read_plugin` (what a `.deckling` holds and which permissions are new; installs
  nothing), `install_plugin`, `remove_plugin`. The window gets texts in its own language and icons as `data:` URLs.

### The plugin host process

`StreamDeck --plugin-host <plugin folder>`. The flag is read at the very start of `main()`, before Tauri: otherwise
`single-instance` takes the start for a second copy of the app and only shows its window. The host is the same
signed binary, so macOS asks for Automation in the name of StreamDeck.

The app and the host talk like the app and the board: one JSON object per line over the host's stdin and stdout
(the host's `console` goes into `log` messages, never to stdout). This protocol is internal: both ends ship in the
same binary, so it changes without an API version.

The host does system work itself (fetch, files, AppleScript, shell, storage, secrets) and checks permissions itself:
it has the manifest and the grants. The JavaScript inside cannot get past it. Only what belongs to the app goes to
the app: running built-in actions, state, the log.

Messages beyond what plugin authors see are marked *(internal)*.

App → host:

| `t` | fields | meaning |
|---|---|---|
| `init` | `manifest`, `settings`, `grants`, `lang`, `os`, `app`, `paths` | first message; the host loads `main` and calls `start()`, then answers `ready` |
| `grants` | `grants`: `[{ path, write }]` | folders and files picked in fields with `access` changed |
| `appear` | `uid`, `action`, `settings`, `page`, `key` | an instance became visible |
| `disappear` | `uid` | it is no longer visible |
| `run` | `id`, `uid`, `action`, `settings`, `page`, `key`, `trigger` | run the handler; answer `done` |
| `end` | `id`, `run` | the hold of run `run` ended: call its function; answer `done` with this `id` |
| `list` | `id`, `list`, `action`, `settings` | build a list; answer `items` |
| `reply` | `id`, `error?` | answer to `do` |
| `ping` | `id` | answer `pong` within 5 s, or the app kills and restarts the host |
| `stop` | — | call `stop()` and exit |

Host → app:

| `t` | fields | meaning |
|---|---|---|
| `ready` | `appear`, `error?` | loaded, `start()` done. `appear` *(internal)*: ids of actions that have an `appear` handler — the app starts the process for a visible instance only if its action is one of them. `error`: the code did not load or `start()` threw; the plugin is paused with this error (restarting would not help) |
| `done` | `id`, `error?` (`{ code, message }`), `hold?` | a `run` or `end` settled; `hold` *(internal)*: a `run` in `hold` returned a function, so release needs `end` |
| `items` | `id`, `items` or `error` | a list |
| `do` | `id`, `run?`, `actions` | run built-in actions; with `run`, as part of that run's list |
| `state` | `uid`, `state` | `setState` |
| `log` | `level`, `msg` | `sd.log`, `console`, errors of timers |
| `pong` | `id` | |

The actions thread runs a key's list. When it reaches a plugin step it sends `run` and waits for `done`, and while
it waits it runs the `do` requests of that run right there: otherwise a plugin calling `sd.do` from `run` would wait
for the thread that waits for it. Hold: `Hold::End` sends `end`.

### Code in the app (0.15.0)

- `src-tauri/src/host/`: the process. `mod.rs` — QuickJS (crate `rquickjs`) with a 64 MB memory limit and an interrupt
  after 1 s of JavaScript without a pause, the event loop (lines from the app, answers of `sd` calls from worker threads,
  timers), the natives behind `sd`; `sys.rs` — files, network, shell, storage and every permission check (also for
  `sd.do`: the same table as template steps); `sdk.js` — the module `@deckling/sdk` and the dispatcher of events
  (`run`, `appear`, `list`… → the handlers of the plugin, `setState` merging, `ctx.every`, timers). Everything that
  touches the system is in Rust, so code that breaks `sdk.js` (it runs in the same engine) cannot get past the checks.
  `sd.do` called while exactly one `run` (or `end`) is in progress belongs to that run.
- An interrupted `run`, `end` or `list` is answered at once with an error instead of waiting for the app's limit.
- `src-tauri/src/plugin_host.rs`: the app's side. One process per plugin, started when first needed; ping every 10 s;
  a crash restarts it (at once if its instances are visible, else on the next call); 3 crashes in a minute pause it:
  its card shows the error and "Restart", its actions fail with that error. The host's stderr goes to the technical
  log as `plugin:<id>`; `log` messages at `error` level also go to the window, the same text at most every 5 minutes.
- Visibility: the current page is the board's, or without the board the one open in the window. The window is "open"
  while it is shown (closing it only hides it). The LED layer of plugins is computed here and sent to the board thread
  (`Session::looks`: above page lighting and dots, below indicators, held keys and the window's fill).
- Sign-in (`oauth.rs`): PKCE with S256, the browser comes back to `http://127.0.0.1:47391/callback` (port taken: to any
  free port, same path; `listen`); tokens are kept as
  JSON (`access`, `refresh`, `expires`) under the account `oauth:<key>`, so `sd.secrets` refuses keys that start with
  `oauth:`. The host refreshes an expired token itself; a refused refresh signs out.
- Window commands: `plugin_list`, `plugin_secrets` (which secrets are set and which sign-ins are done — never the
  values), `set_plugin_secret`, `plugin_sign_in`, `plugin_sign_out`, `restart_plugin`; events `plugin_state` (state of
  an instance: title and image for the key cap) and `plugin_runtime` (running, paused).
- `sd.fetch` uses the system's TLS (Security.framework, SChannel) and its root certificates.

### Developer mode and the SDK in the app (0.16.0)

- `src-tauri/src/dev.rs`: whether developer mode is on and which folders are linked, kept in `dev.json` next to
  `config.json`. Only the app writes it: the window asks (`dev_set`, `dev_link`, `dev_unlink`, `dev_reload`), and so
  does `deckling dev`, through a second start of the app (`--dev-link`, `--dev-reload`; `single-instance` hands its
  arguments to the running copy, which handles them in its callback; a first start with them handles them after setup).
  Not in `config.json`: the window sends the whole settings, and a folder linked from a terminal would be lost.
- `plugins.rs` keeps the plugins of linked folders next to the installed ones (`set_dev`, `reload_dev`): `get(id)`
  takes a folder's first, `list()` shows an installed plugin that a folder replaces only as the folder's
  (`PluginInfo.dev`, `replaces`). A folder that does not load is listed by `dev:<folder>` with its problem.
  After any change the app restarts the processes of the plugins concerned (`Hosts::plugin_changed`, which also forgets
  which actions have `appear`: a folder's code changes without a new version) and sends the window `plugins` and `dev`.
- The plugin's log for the window: `diag` hands every line about a plugin (target `plugin:<id>`, or target `plugin`
  starting with its id) to the window as `plugin_log` while developer mode is on; `plugin_log` (command) gives the
  last lines from memory. `show_plugin` opens the Plugins tab on a folder `deckling dev` just linked.
- Source maps (`host/sourcemap.rs`): the host reads the inline map at the end of `main` and rewrites `plugin.js:L:C`
  in the texts it logs and in load errors.
- `app` (`app_found` in `plugins.rs`): macOS — `NSWorkspace` by bundle id, then the handler of `scheme://`; Windows —
  `HKEY_CLASSES_ROOT\<scheme>` with a `URL Protocol` value. `PluginInfo.appMissing` is worked out on every `list()`.
- The SDK (`sdk/`): `src/api.ts` imports `Action` from `app/src/gen`; `npm run build` in `sdk/` copies those generated
  files into `dist/gen/` and points the types there, since a published package cannot reach into the app. The command
  line is `cli/*.ts`, bundled into `dist/cli.js`. In this repository `sdk/`, `sdk/examples/*` and `plugins/*` are npm
  workspaces of the root `package.json`: one `npm install` in the root links them and builds the SDK.

### Distribution in the app (0.17.0)

- `src-tauri/src/catalog.rs`: the catalog — its format (an entry with a mistake is skipped), which entry of a plugin
  fits this app and OS (`choose`, `unfit`), the state for the window (`CatalogState`: installed, update, problem),
  reading it on a schedule (a thread: a minute after start, then daily, an hour after a failure), the last one in
  `catalog.json` next to `config.json`, and the download: no more than `size`, then the size and SHA-256 are checked
  and the file goes to a temporary folder. Window commands `catalog_check`, `catalog_download` (answers the path for
  `read_plugin` and `install_plugin`); event `catalog`. The window never goes online.
- Double-click: `bundle.fileAssociations` in `tauri.conf.json` (an exported type on macOS). macOS hands the file to the
  app as `RunEvent::Opened` (running or started by it), Windows as an argument (a second start goes through
  `single-instance`). The files wait in the app until the window takes them (`opened_files`, event `opened`): a window
  that is still loading would miss an event.
- `src-tauri/src/shipped.rs`: plugins packed into the app (`build.rs` embeds `src-tauri/shipped/*.deckling`, which
  `app/scripts/shipped.ts` packs before each build), installed or updated on start; `shipped.json` next to `config.json`
  remembers what was installed, so a plugin the person removed stays removed. `migrate` turns the old built-in `claude`
  and `raycast` actions on keys into actions of those plugins (a Raycast link into `command`, `arg_<name>` and
  `background`) and keeps the Raycast title as the key's label when it had none.
- Choices of lists (API 2): the host checks them (`list_items` in `host/mod.rs`): a choice's fields go through the same
  shape check as the manifest's (`item_field` in `plugins.rs`), icons from files only where the plugin may read, and
  PNGs are scaled down (`thumb.rs`).

### Checks beyond the schema

The schema checks shapes. The app (when installing) and `validate` (SDK) also check:

1. Action ids are unique; field keys are unique within each form.
2. Each `{{key}}` names a field of the same action (`oauth` values: a settings field). A whole-value placeholder
   in a number, boolean or choice property names a field of a fitting type (`number` or `led`; `toggle`; `select`).
3. Each template step has its permission (table in "Templates: Steps"); an `open` target with a literal scheme
   needs `open:<scheme>`, a target that begins with a placeholder is checked when it runs.
4. `applescript`, `lang` and `raycast` steps only in `mac` templates, or in plugins and actions for macOS only.
5. For each OS of an action there is a template or `main`; `indicator` actions have `main`. Missing handlers in the
   code are found when it loads: the action fails with "the plugin has no code for this action".
6. Files named in `icon`, `main` and actions' `icon` exist; a PNG icon is square and at least 128 px.
7. A static `select` `default` is one of its options; a `number` `default` is within `min`…`max`.
8. The `tokenUrl` host of each `oauth` field is in a `net:` permission.
9. The OS is in `os`, `api` is supported, the version is greater than the installed one.

### What to keep in agreement

- **`manifest.schema.json` ↔ `Action` in `config.rs`.** A new built-in action is a new template step: add it to
  the schema (with the same defaults and enums), decide its permission and add it to the table in "Templates: Steps".
  `BuiltinAction` in `api.ts` follows by itself (the types come from `app/src/gen`).
- **`Manifest` and the field types in `api.ts` ↔ `manifest.schema.json`.**
- **`api.ts` ↔ the host.** What `sd` and the runtime globals offer is what `api.ts` and `globals.d.ts` say.
- **The checks beyond the schema: `check_rules` in `plugins.rs` ↔ `sdk/cli/rules.ts`** (`validate`). The SDK's tests
  (`npm test` in the root) run the repository's plugins and broken manifests through it.
- The types from `app/src/gen` go into the package when it is built (`sdk/scripts/build.ts`): the package cannot import
  from the app.
- **The catalog: `CatalogFile`/`CatalogEntry` in `api.ts` ↔ `Entry` in `catalog.rs` ↔ `deckling catalog` (`cli/catalog.ts`).**
  The first app version of each API: `API_SINCE` in `cli/catalog.ts` ↔ `api_since` in `plugins.rs` ↔ the table in "Versions".
- **Item fields: `ItemField` in `api.ts` ↔ `ITEM_FIELDS` in `plugins.rs`.**

Check the types: `npm run check` in the root (the SDK, its command line, the examples and the official plugins);
`npm run check` in `app/` checks `sdk/src` against the app's generated types too.
