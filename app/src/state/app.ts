// ================================================ // ДАННЫЕ ПРОГРАММЫ
// Что окно знает от программы: настройки (config.json), связь с платой, журнал, пути и версия.
// Настройки - один изменяемый объект, как в config.rs: правки меняют его на месте (a.keys = v), потом save() -
// счётчик rev растёт, и всё, что читает настройки через C(), перерисовывается
import { signal } from '@preact/signals';
import type { Config } from '../gen/Config';
import type { Firmware } from '../gen/Firmware';
import type { LogLine } from '../gen/LogLine';
import type { PortInfo } from '../gen/PortInfo';
import type { Status } from '../gen/Status';

export const config = signal<Config | null>(null);
/** Растёт после каждой правки настроек на месте */
export const rev = signal(0);

/** Настройки. В компоненте и в effect подписывает на любые правки; до get_state не звать */
export function C(): Config {
  void rev.value;
  return config.value!;
}
/** Настройки поменяли на месте - перерисовать (сохранить - save() в state/config.ts) */
export const touch = (): void => { rev.value++; };

const NO_STATUS: Status = { connected: false, port: null, device: null, page: 0, problem: null, fill: 'off', leds: [], dots: [], keyboard: true, bt: false, flash: null, asleep: false, music: false, musicProblem: null };
/** Связь с платой: событие status от программы */
export const status = signal<Status>(NO_STATUS);
/** Журнал программы: последние 500 строк */
export const programLog = signal<LogLine[]>([]);

export interface AppInfo { configPath: string; shotFolder: string; logDir: string; version: string; firmware: Firmware | null }
export const info = signal<AppInfo>({ configPath: '', shotFolder: '', logDir: '', version: '', firmware: null });

/** Порты для «Настройки» → «Подключение» */
export const ports = signal<PortInfo[]>([]);
/** Запуск при входе в систему */
export const autostart = signal(false);
/** Кнопки, нажатые сейчас на плате (событие key) */
export const down = signal<ReadonlySet<number>>(new Set());
export const held = signal<ReadonlySet<number>>(new Set());

/** Сколько страниц умеет плата */
export const maxPages = (): number => status.value.device?.max || 8;
