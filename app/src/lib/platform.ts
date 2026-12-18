// ================================================ // ГДЕ ЗАПУЩЕНО ОКНО
// Окно рассчитано на macOS: значки клавиш, Ghostty, языки ввода. На Windows часть настроек скрыта

// navigator есть в окне, но не в Node 20, где идут тесты (vitest): там считаем, что не Mac, и тесты передают mac сами
export const MAC = typeof navigator !== 'undefined' && /Mac/.test(navigator.platform || navigator.userAgent);

/** Числа, которые держат в согласии с прошивкой и config.rs */
export const NUM_KEYS = 6, NUM_LEDS = 5;

/** Модификатор сочетаний окна: ⌘ на Mac, Ctrl+ на Windows */
export const MOD = MAC ? '⌘' : 'Ctrl+';

/** localStorage, который не падает: в закрытом хранилище - пусто */
export const store = {
  get: (k: string): string => { try { return localStorage.getItem(k) || ''; } catch { return ''; } },
  set: (k: string, v: string | number): void => { try { localStorage.setItem(k, String(v)); } catch { /* хранилище закрыто */ } },
  remove: (...keys: string[]): void => { try { for (const k of keys) localStorage.removeItem(k); } catch { /* хранилище закрыто */ } },
};
