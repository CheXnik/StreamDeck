// ================================================ // СПИСОК КОМАНД RAYCAST: ЧТО ОТКРЫТО
// Только в окне: у какого действия открыт список команд и что ищут в нём. У пустого действия список открыт сам,
// пока его не закрыли руками (rcShut: не в настройках - чтобы не попало в файл)
import { signal } from '@preact/signals';
import type { Action } from '../gen/Action';

export const rcOpen = signal<Action | null>(null);
export const rcQuery = signal('');
const rcShut = new WeakSet<Action>();
/** Растёт, когда список закрывают или открывают руками: WeakSet сам перерисовку не вызывает */
const shutRev = signal(0);

/** Открыт ли список команд у действия */
export function rcIsOpen(a: Action & { link: string }): boolean {
  void shutRev.value;
  return rcOpen.value === a || (!a.link && !rcShut.has(a));
}
/** Закрыть руками (Esc, щелчок по выбранной команде) */
export function rcClose(a: Action): void { rcShut.add(a); rcOpen.value = null; shutRev.value++; }
/** Открыть руками */
export function rcShow(a: Action): void { rcShut.delete(a); rcOpen.value = a; shutRev.value++; }
