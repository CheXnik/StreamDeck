// Сборка окна программы. Tauri берёт окно с dev-сервера (npm run dev, порт 1420) или из dist (npm run build).
// --mode demo - окно с ненастоящей платой (src/demo): для браузера, артефакта с дизайном и стенда замеров
import { readFileSync } from 'node:fs';
import { transformWithEsbuild, type Plugin } from 'vite';
import { defineConfig } from 'vitest/config';
import preact from '@preact/preset-vite';

// src/early.ts - прямо в <head>: классы стекла и кнопок окна ставятся до первой отрисовки. Модуль выполнился бы
// позже, и панели на миг мигнули бы сплошными
function inlineEarly(): Plugin {
  const file = new URL('./src/early.ts', import.meta.url);
  return {
    name: 'inline-early',
    async transformIndexHtml() {
      const { code } = await transformWithEsbuild(readFileSync(file, 'utf8'), file.pathname, { loader: 'ts', format: 'iife', minify: true });
      return [{ tag: 'script', children: code, injectTo: 'head' }];
    },
  };
}

export default defineConfig(({ mode }) => ({
  plugins: [preact(), inlineEarly()],
  clearScreen: false,                 // ошибки Rust в терминале не стираются
  // ../plugins - манифесты и значки официальных плагинов: их показывает демо (src/demo/plugins.ts)
  server: { port: 1420, strictPort: true, watch: { ignored: ['**/src-tauri/**'] }, fs: { allow: ['.', '../plugins', '../sdk/examples'] } },
  define: { __DEMO__: JSON.stringify(mode === 'demo') },
  build: {
    // окно - WKWebView на macOS 14+ и WebView2 на Windows
    target: process.env.TAURI_ENV_PLATFORM === 'windows' ? 'chrome105' : 'safari16',
    sourcemap: true,
    minify: mode !== 'demo',          // демо уходит в артефакт с дизайном: его код читают
    chunkSizeWarningLimit: 1200,      // three.js - отдельный кусок, грузится вместе с 3D-видом
  },
  test: { include: ['src/**/*.test.ts'] },
}));
