// ================================================ // ВХОД ДЛЯ СТЕНДА ЗАМЕРОВ
// Только в демо-сборке (claude-docs/bench, npm run bench): сценарии стенда трогают окно через window.__ui,
// а время перерисовки панелей (Preact) попадает в замеры строкой js.render
import { options } from 'preact';
import { SECTIONS } from '../board/sections';
import { deckView } from '../deck/view';
import { selectKey } from '../state/nav';

interface Perf { costly: { t: number; d: number; n: string }[] }
declare global {
  interface Window {
    __perf?: Perf;
    __ui?: { readonly view: unknown; sections: [string, string][]; selectKey(k: number): void; shotKey: string };
  }
}

export function exposeForBench(): void {
  window.__ui = {
    get view() { return deckView.peek(); },
    sections: SECTIONS.map(s => [s.id, s.view]),
    selectKey,
    shotKey: 'deckShot6',
  };
  const later = options.debounceRendering || ((f: () => void) => { Promise.resolve().then(f); });
  options.debounceRendering = cb => later(() => {
    const t = performance.now();
    cb();
    const d = performance.now() - t;
    if (d > 1) window.__perf?.costly.push({ t, d, n: 'js.render' });
  });
}
