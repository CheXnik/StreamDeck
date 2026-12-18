#!/usr/bin/env node
// The command line is cli/*.ts, built into dist/cli.js (npm run build): this file only starts it.
import('../dist/cli.js').catch(e => {
  const unbuilt = e?.code === 'ERR_MODULE_NOT_FOUND' && String(e.message).includes('cli.js');
  console.error(unbuilt ? 'deckling: dist/cli.js is missing, build the SDK first (npm run build in sdk/)' : e);
  process.exitCode = 1;
});
