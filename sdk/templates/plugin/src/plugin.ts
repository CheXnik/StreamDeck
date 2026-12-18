// The code of the plugin: handlers of the actions in manifest.json, by their id.
// What `ctx` and `sd` can do: node_modules/@deckling/sdk/PLUGINS.md ("Code") and the types of '@deckling/sdk'.
import { action, definePlugin, sd } from '@deckling/sdk';

// the values of the action's form (its "fields" in manifest.json)
type Greet = { who: string };

let presses = 0;

export default definePlugin({
  actions: {
    greet: action<Greet>({
      // the key is visible (its page is open): show the greeting on its cap in the window
      appear(ctx) {
        ctx.setState({ title: `Hello, ${ctx.settings.who || 'world'}!` });
      },
      // the key was pressed
      run(ctx) {
        presses++;
        ctx.setState({ title: `${presses} × hello` });
        sd.log.info(`pressed: key ${ctx.key}, page ${ctx.page}, ${presses} times since start`);
      },
    }),
  },
});
