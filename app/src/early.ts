// Встраивается в <head> при сборке (vite.config.ts: inlineEarly) и выполняется до первой отрисовки.
// Прозрачно ли окно и чьи у него кнопки - знает только программа, окно запомнило это с прошлого раза
// (state/glass.ts: setGlass; state/status.ts: start): классы ставятся сразу, иначе панели на миг мигнут сплошными
try {
  const d = document.documentElement, m = localStorage.getItem('glassMode'), s = localStorage.getItem('see');
  if (localStorage.getItem('tl') === '1') d.classList.add('tl');       // кнопки окна macOS поверх окна
  if (localStorage.getItem('fake') === '1') d.classList.add('fake');   // в демо кнопки окна нарисованы
  if (localStorage.getItem('win') === '1') d.classList.add('win');     // свои кнопки окна на Windows (app/WinButtons.tsx)
  if (m === 'native' || m === 'demo') {
    const v = s === null ? 70 : +s;
    d.classList.add(m);
    if (v > 0) d.style.setProperty('--ga', (1 - v / 100).toFixed(3)); else d.classList.add('solid');
    const bp = localStorage.getItem('blurPx');                         // сила размытия (applyBlur)
    if (bp !== null) d.style.setProperty('--blur', +bp ? 'blur(' + +bp + 'px) saturate(150%)' : 'none');
  }
} catch { /* хранилище закрыто - классы поставит само окно */ }
