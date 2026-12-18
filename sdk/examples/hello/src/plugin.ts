// "Hello, world": the smallest plugin with code.
//   - appear: the action's key is visible (its page is open and the board or the window is there) - put a greeting
//     on its cap in the window's 3D view;
//   - run: the key was pressed (or released, held - whichever list the person put the action into).
// The form of the action is "fields" in manifest.json; its values come in ctx.settings.
import { action, definePlugin, sd } from '@deckling/sdk';

type Hello = { who: string };

const ru = sd.lang === 'ru';
const greeting = (who: string | undefined): string => (ru ? `Привет, ${who || 'мир'}!` : `Hello, ${who || 'world'}!`);

export default definePlugin({
  actions: {
    hello: action<Hello>({
      appear(ctx) {
        ctx.setState({ title: greeting(ctx.settings.who) });
      },
      run(ctx) {
        sd.log.info(`${greeting(ctx.settings.who)} (key ${ctx.key}, page ${ctx.page}, ${ctx.trigger})`);
        // an answer on the cap for a second, then the greeting again
        ctx.setState({ title: ru ? 'И тебе привет!' : 'Hello to you too!' });
        setTimeout(() => ctx.setState({ title: greeting(ctx.settings.who) }), 1000);
      },
    }),
  },
});
