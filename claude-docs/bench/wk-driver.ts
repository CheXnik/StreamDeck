// Сценарии замеров внутри страницы (для WKWebView, где нет Playwright): вкладки, разделы «Платы», ползунок, подпись, снимок.
// Окно - демо-сборка (src/demo): плата - window.__deck, вход в окно - window.__ui (src/demo/bench.ts).
// Стенд вставляет это в страницу после её разметки; собирает из TS app/scripts/bench.ts
/* eslint-disable @typescript-eslint/no-explicit-any */
type DrvAny = any;
(async () => {
  const W = window as DrvAny;
  const send = (o: object) => W.webkit.messageHandlers.bench.postMessage(JSON.stringify(o));
  const sleep = (ms: number) => new Promise(r => setTimeout(r, ms));
  const P: DrvAny = W.__perf;
  const q = (a: number[], p: number) => { if (!a.length) return 0; const s = [...a].sort((x, y) => x - y); return s[Math.min(s.length - 1, Math.floor(p * s.length))]; };
  const avg = (a: number[]) => a.length ? a.reduce((s, v) => s + v, 0) / a.length : 0;
  const r1 = (v: number) => Math.round(v * 10) / 10;
  const UI = () => W.__ui;
  const has = () => { try { return !!UI()?.view && P.renders.length > 0; } catch { return false; } };
  const t00 = performance.now();
  while (!has()) { await sleep(20); if (performance.now() - t00 > 30000) { send({ error: 'вид не загрузился' }); send({ done: true }); return; } }
  const sum = (list: DrvAny[]) => {
    const by: Record<string, { n: number; ms: number; max: number }> = {};
    for (const c of list) { const b = by[c.n] = by[c.n] || { n: 0, ms: 0, max: 0 }; b.n++; b.ms += c.d; b.max = Math.max(b.max, c.d); }
    return Object.fromEntries(Object.entries(by).map(([k, v]) => [k, v.n + '× ' + Math.round(v.ms) + 'ms (max ' + Math.round(v.max) + ')']));
  };
  async function measure(name: string, fn: () => Promise<unknown>, extra?: () => object) {
    const t0 = performance.now();
    await fn();
    await sleep(150);
    const t1 = performance.now(), inr = (e: DrvAny) => e.t >= t0 && e.t <= t1;
    const rs: DrvAny[] = P.renders.filter(inr), fr: number[] = P.frames.filter(inr).map((f: DrvAny) => f.d), cost = P.costly.filter(inr);
    const gaps = rs.slice(1).map((r, i) => r.t - rs[i].t).filter(g => g < 100);
    const o = {
      scen: name, renders: rs.length, fps: gaps.length ? r1(1000 / avg(gaps)) : 0,
      cpuAvg: r1(avg(rs.map(r => r.d))), cpuP95: r1(q(rs.map(r => r.d), 0.95)),
      vsync: r1(q(fr, 0.5)), worst: Math.round(Math.max(0, ...fr)), over50: fr.filter(d => d > 50).map(Math.round),
      slow: sum(cost),
      ...(extra ? extra() : {}),
    };
    send(o);
    return o;
  }
  // кадры подряд без движения камеры: resetView каждые 400 мс держит вид в «полёте»
  async function spin(ms: number) { const end = performance.now() + ms; while (performance.now() < end) { UI().view.resetView(); await sleep(400); } }
  // полное время кадра вместе с GPU: render + gl.finish
  async function gpu(n = 30) {
    W.__finish = true;
    const t0 = performance.now();
    await spin(n * 8 + 400);
    W.__finish = false;
    const rs: number[] = P.renders.filter((r: DrvAny) => r.t >= t0).slice(-n).map((r: DrvAny) => r.d);
    return { finAvg: r1(avg(rs)), finP95: r1(q(rs, 0.95)) };
  }
  // сколько окно держит главный поток на перерисовку панелей - js.render (src/demo/bench.ts)
  const click = (sel: string) => { const b = document.querySelector<HTMLElement>(sel); if (!b) send({ error: 'нет ' + sel }); else b.click(); };

  send({ engine: 'WKWebView', ua: navigator.userAgent.slice(0, 120), dpr: devicePixelRatio, W: innerWidth, H: innerHeight, info: P.info,
    firstRender: Math.round(P.renders[0].t), canvas: P.renders[0].w + '×' + P.renders[0].h });
  await sleep(2500);
  send({ scen: 'load', over50: P.frames.filter((f: DrvAny) => f.t < performance.now()).map((f: DrvAny) => f.d).filter((d: number) => d > 50).map(Math.round), slow: sum(P.costly) });

  await measure('idle (снимок кадра)', () => sleep(2500));
  let g = await gpu();
  await measure('keys: кадры подряд', () => spin(2000), () => g);

  // нажатия кнопок с платы: сколько от события key до первого кадра (колпачок пошёл вниз) и что держит окно
  await measure('нажатия (другая кнопка)', async () => {
    const lat: number[][] = [];
    for (const k of [1, 2, 4, 1, 5, 2, 4, 1, 5, 2]) {
      const t = performance.now();
      W.__deck.keyDown(k);
      const sync = performance.now() - t;
      await new Promise(r => requestAnimationFrame(r));
      const first = P.renders.find((r: DrvAny) => r.t >= t);
      lat.push([Math.round(sync), first ? Math.round(first.t - t) : -1]);
      await sleep(110); W.__deck.keyUp(k); await sleep(400);
      const gaps = P.frames.filter((f: DrvAny) => f.t >= t).map((f: DrvAny) => [Math.round(f.t - t), Math.round(f.d)]).filter((g: number[]) => g[1]! > 30);
      const cost = P.costly.filter((c: DrvAny) => c.t >= t).map((c: DrvAny) => c.n + ' ' + Math.round(c.t - t) + '+' + Math.round(c.d));
      if (gaps.length) send({ key: k, longFrames: gaps, costly: cost });
    }
    send({ pressLatency: lat.map(([a, b]) => a + '/' + b).join(' ') + '  (обработка/до кадра, мс)' });
  });
  await measure('нажатия (та же кнопка)', async () => {
    const lat: number[][] = [];
    for (let i = 0; i < 6; i++) {
      const t = performance.now();
      W.__deck.keyDown(2);
      const sync = performance.now() - t;
      await new Promise(r => requestAnimationFrame(r));
      const first = P.renders.find((r: DrvAny) => r.t >= t);
      lat.push([Math.round(sync), first ? Math.round(first.t - t) : -1]);
      await sleep(110); W.__deck.keyUp(2); await sleep(400);
    }
    send({ pressLatency: lat.map(([a, b]) => a + '/' + b).join(' ') + '  (обработка/до кадра, мс)' });
  });
  await measure('вкладки', async () => { for (const t of ['dev', 'log', 'keys', 'dev', 'keys']) { const t0 = performance.now(); click('.tabs button[data-tab=' + t + ']'); const t1 = performance.now(); document.body.offsetHeight; const t2 = performance.now(); P.costly.push({ t: t0, d: t1 - t0, n: 'click ' + t }); P.costly.push({ t: t1, d: t2 - t1, n: 'layout after ' + t }); await sleep(1100); } });

  // «Плата»: каждый раздел дважды - щелчок (переезд камеры), потом кадры подряд в его ракурсе
  click('.tabs button[data-tab=dev]'); await sleep(1300);
  for (const pass of [1, 2]) {
    const SECTIONS: [string, string][] = UI().sections;
    for (let i = 0; i < SECTIONS.length; i++) {
      const [id, cam] = SECTIONS[i]!;
      await measure('плата ' + pass + ' ' + id + ' → ' + cam + ': щелчок', async () => { document.querySelectorAll<HTMLElement>('#devNav button')[i]!.click(); await sleep(1100); });
      if (pass === 2) { g = await gpu(20); await measure('плата ' + id + ' → ' + cam + ': кадры', () => spin(1200), () => g); }
    }
  }
  // ползунок «Яркость»: тянут мышью - input 60 раз в секунду
  document.querySelectorAll<HTMLElement>('#devNav button')[(UI().sections as [string, string][]).findIndex(s => s[0] === 'strip')]!.click(); await sleep(1200);
  await measure('ползунок яркости', async () => {
    const r = document.querySelector<HTMLInputElement>('#dev input[type=range]')!;
    let worst = 0;
    for (let i = 0; i < 90; i++) { r.value = String(40 + (i * 3) % 200); const t = performance.now(); r.dispatchEvent(new Event('input', { bubbles: true })); worst = Math.max(worst, performance.now() - t); await sleep(16); }
    send({ sliderHandlerWorst: r1(worst) });
    await sleep(600);
  });
  // подпись кнопки: печатают в поле
  click('.tabs button[data-tab=keys]'); await sleep(1200);
  UI().selectKey(1); await sleep(500);
  await measure('печать подписи', async () => {
    const inp = document.querySelector<HTMLInputElement>('#editor input[type=text]')!;
    const base = inp.value;
    let worst = 0;
    for (const ch of ' быстрый тест') { inp.value += ch; const t = performance.now(); inp.dispatchEvent(new Event('input', { bubbles: true })); worst = Math.max(worst, performance.now() - t); await sleep(70); }
    inp.value = base; inp.dispatchEvent(new Event('input', { bubbles: true }));
    send({ typeHandlerWorst: r1(worst) });
    await sleep(500);
  });
  await measure('покой после правки (снимок)', () => sleep(2600));
  // окно прячут: снимок должен сняться сейчас, если картинка изменилась (выбрали другую кнопку - рамка)
  const before = localStorage.getItem(UI().shotKey) || '';
  UI().selectKey(2); await sleep(1500);
  const vis: string[] = [];
  document.addEventListener('visibilitychange', () => vis.push(document.visibilityState));
  await measure('окно спрятали (снимок)', async () => {
    send({ cmd: 'hide' }); await sleep(1500);
    const after = localStorage.getItem(UI().shotKey) || '';
    send({ hiddenShot: after !== before, vis, before: before.length, after: after.length, w: after && JSON.parse(after).w, h: after && JSON.parse(after).h });
    send({ cmd: 'show' }); await sleep(800);
  });
  send({ done: true });
})();
