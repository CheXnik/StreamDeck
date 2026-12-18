# __PLUGIN_NAME__

A plugin for the StreamDeck app (Deckling format).

```sh
npm install
npm run dev     # builds on every save and runs it in StreamDeck: turn on Plugins → Developer mode there
npm run pack    # dist/<folder>-<version>.deckling: StreamDeck → Plugins → Install from file…
```

- `manifest.json` — what the plugin is and what actions it adds.
- `src/plugin.ts` — the code of those actions.
- How it all works: `node_modules/@deckling/sdk/PLUGINS.md`.
