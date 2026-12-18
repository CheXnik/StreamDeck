// ================================================ // PLUGIN RUNTIME GLOBALS
// Plugin code runs in QuickJS inside the plugin host (see "Runtime" in ../PLUGINS.md). Besides the ECMAScript 2023
// built-ins, these are the only globals it has. There is no DOM, no Node (`require`, `process`, `fs`, `Buffer`)
// and no global `fetch`: system access goes through `sd` from '@deckling/sdk'.
//
// Compile plugin code with `"lib": ["es2023"]` and `"types": []`: the DOM or Node typings would declare
// globals that do not exist at run time, and some of them clash with the ones below.

/** Writes to the app's technical log as `plugin:<id>`, like `sd.log`. Never to stdout: that is the host's channel. */
interface Console {
  debug(...data: unknown[]): void;
  log(...data: unknown[]): void;
  info(...data: unknown[]): void;
  warn(...data: unknown[]): void;
  error(...data: unknown[]): void;
}
declare var console: Console;

declare function setTimeout(handler: () => void, ms?: number): number;
declare function clearTimeout(id: number | undefined): void;
declare function setInterval(handler: () => void, ms?: number): number;
declare function clearInterval(id: number | undefined): void;
declare function queueMicrotask(callback: () => void): void;

/** Base64 of a "binary string" (one char per byte), as in browsers. For bytes use `sd.toDataUrl` or TextEncoder. */
declare function atob(data: string): string;
declare function btoa(data: string): string;

/** UTF-8 only. */
declare class TextEncoder {
  readonly encoding: 'utf-8';
  encode(input?: string): Uint8Array;
}
/** UTF-8 only. */
declare class TextDecoder {
  constructor(label?: 'utf-8' | 'utf8');
  readonly encoding: 'utf-8';
  decode(input?: Uint8Array): string;
}

interface Crypto {
  /** Cryptographically strong random values, from the operating system. */
  getRandomValues<T extends Uint8Array | Uint16Array | Uint32Array>(array: T): T;
  randomUUID(): string;
}
declare var crypto: Crypto;
