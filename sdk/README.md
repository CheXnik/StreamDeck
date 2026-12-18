# @deckling/sdk

Write plugins for the StreamDeck app — a home-made macro pad with 6 keys and a strip of 5 LEDs — in TypeScript.
A plugin adds actions people put on the keys: "Play a playlist", "Add to today's note", "Now playing" with the track
on the key and an LED lit while music plays.

This package holds the types of `'@deckling/sdk'` and the command line `deckling`. Everything about plugins — the
manifest, the API, permissions, limits — is in [PLUGINS.md](PLUGINS.md).

## Start

```sh
npx @deckling/sdk create my-plugin
cd my-plugin
npm install
npm run dev
```

`npm run dev` builds the plugin and runs it in the StreamDeck app straight from its folder; every save rebuilds it and
reloads it there, and its log follows in the terminal. Turn on Plugins → Developer mode in the app first.

```ts
import { action, definePlugin, sd } from '@deckling/sdk';

export default definePlugin({
  actions: {
    greet: action<{ who: string }>({
      appear: ctx => ctx.setState({ title: `Hello, ${ctx.settings.who || 'world'}!` }),
      run: ctx => sd.log.info(`pressed: key ${ctx.key}`),
    }),
  },
});
```

## Commands

| command | |
|---|---|
| `deckling create <folder>` | a new plugin: manifest, icon, `src/plugin.ts`, scripts, tsconfig |
| `deckling dev [folder]` | run it in the app from its folder: rebuild and reload on save, its log here |
| `deckling build [folder]` | check the types, bundle `src/plugin.ts` into the manifest's `main` |
| `deckling validate [folder]` | check `manifest.json` and the files it names |
| `deckling pack [folder]` | build and pack into `dist/<name>-<version>.deckling`, to install from a file |
| `deckling catalog <packages>` | make or update a catalog of plugins the app offers: `--out catalog.json --url <where the files are>` |

Plugin code runs in QuickJS inside the app, not in Node or a browser: only ECMAScript 2023, the globals of this
package (`console`, timers, `TextEncoder`…) and `sd`. Your `tsconfig.json` extends
`@deckling/sdk/tsconfig.plugin.json`, which says exactly that to TypeScript.

"Stream Deck" is a trademark of Elgato. Deckling has nothing to do with Elgato's `.sdPlugin` format or their SDK.
