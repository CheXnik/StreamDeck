// Настройка платы поменялась: в config.device и программе (save перерисует, что от неё зависит)
import type { Device } from '../gen/Device';
import { C } from '../state/app';
import { save } from '../state/config';

export function devSet(p: Partial<Device>): void {
  Object.assign(C().device, p);
  save();
}
