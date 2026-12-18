// ================================================ // OUTPUT
// What the command line prints: plain text, in colour only on a terminal (and not with NO_COLOR).
import process from 'node:process';

const color = !!process.stdout.isTTY && !process.env.NO_COLOR;
const paint = (code: number) => (s: string): string => (color ? `\x1b[${code}m${s}\x1b[0m` : s);

export const bold = paint(1);
export const dim = paint(2);
export const red = paint(31);
export const green = paint(32);
export const yellow = paint(33);
export const cyan = paint(36);

/** An error for the person: printed as is, without a stack, and the command exits with 1 */
export class CliError extends Error {
  constructor(message: string, readonly details: string[] = []) {
    super(message);
  }
}

export const info = (s: string): void => console.log(s);
export const ok = (s: string): void => console.log(green('✓') + ' ' + s);
export const warn = (s: string): void => console.log(yellow('!') + ' ' + s);
export const fail = (s: string): void => console.error(red('✗') + ' ' + s);

/** A list of problems under a heading */
export function problems(head: string, list: string[]): void {
  fail(head);
  for (const p of list) console.error('  ' + red('·') + ' ' + p);
}

export const kb = (n: number): string => (n < 1024 ? `${n} B` : `${(n / 1024).toFixed(1)} KB`);

/** Current time for the log of `dev`: 14:02:07 */
export function clock(d = new Date()): string {
  return [d.getHours(), d.getMinutes(), d.getSeconds()].map(n => String(n).padStart(2, '0')).join(':');
}
