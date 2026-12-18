// "Counter": state on the key cap and an LED of the strip.
//   - The action is an indicator ("indicator": true in manifest.json): the app adds an "LED" field to its form, and the
//     person picks which LED of the strip it lights. setState({ on: true }) lights that LED while the key is visible.
//   - Each copy of the action on a key has its own count, kept in sd.storage by the copy's uid: it survives the
//     plugin's restarts (the process stops after 5 minutes with nothing to do) and updates of the plugin.
//   - The person puts the action into Tap to count and into Hold to reset: ctx.trigger says which list runs it.
import { action, definePlugin, sd, type Color, type InstanceContext } from '@deckling/sdk';

type Count = { goal: number; color: Color };

const ru = sd.lang === 'ru';
const slot = (uid: string): string => `count:${uid}`;

async function load(uid: string): Promise<number> {
  return (await sd.storage.get<number>(slot(uid))) ?? 0;
}

function show(ctx: InstanceContext<Count>, n: number): void {
  const goal = ctx.settings.goal || 10;
  const done = n >= goal;
  ctx.setState({
    title: done ? (ru ? `${n} — цель!` : `${n} — goal!`) : `${n} / ${goal}`,
    on: done,
    color: ctx.settings.color || '#22c55e',
    pattern: done ? 'breathe' : 'solid',
  });
}

export default definePlugin({
  actions: {
    count: action<Count>({
      async appear(ctx) {
        show(ctx, await load(ctx.uid));
      },
      async run(ctx) {
        const n = ctx.trigger === 'hold' ? 0 : (await load(ctx.uid)) + 1;
        await sd.storage.set(slot(ctx.uid), n);
        show(ctx, n);
        sd.log.debug(`key ${ctx.key}: ${n}`);
      },
    }),
  },
});
