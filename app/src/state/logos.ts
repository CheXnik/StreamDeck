// ================================================ // ЛОГОТИПЫ ПРОГРАММ
// Raycast и Claude Code - их векторами (lib/icons.ts: LOGOS). Картинкой: её же 3D рисует на колпачке
import { signal } from '@preact/signals';
import { LOGOS } from '../lib/icons';
import { store } from '../lib/platform';

/** Загруженные логотипы по типу действия; пока не загрузились - значок действия */
export const appImgs = signal<Record<string, HTMLImageElement>>({});

export function loadLogos(): void {
  for (const [a, svg] of Object.entries(LOGOS)) {
    const im = new Image();
    im.onload = () => { appImgs.value = { ...appImgs.value, [a]: im }; };
    im.src = 'data:image/svg+xml,' + encodeURIComponent(svg);
  }
  store.remove('appicon:raycast', 'appicon:claude');   // прошлая версия брала значки у программ
}
