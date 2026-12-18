// Замеры в странице: длинные задачи, длинные кадры (LoAF) с виновниками, каждый renderer.render (CPU и GPU время).
// Стенд (wkbench.swift) вставляет это в страницу до её кода; собирает из TS app/scripts/bench.ts.
// Типы здесь нестрогие: это заплатки на WebGL и прототипы браузера, а не код окна
/* eslint-disable @typescript-eslint/no-explicit-any */
type PerfAny = any;
(() => {
  const W = window as PerfAny;
  const P: PerfAny = W.__perf = { longtasks: [], loafs: [], renders: [], gpu: [], marks: {}, info: {}, costly: [], frames: [] };
  // снимок кадра для следующего запуска: чтение холста, JPEG, запись в localStorage
  const wrap = (obj: PerfAny, name: string, label: string, cond?: (self: PerfAny, args: IArguments) => boolean) => {
    const f = obj[name];
    obj[name] = function (this: PerfAny) { if (cond && !cond(this, arguments)) return f.apply(this, arguments); const t = performance.now(); try { return f.apply(this, arguments); } finally { const d = performance.now() - t; if (d > 1) P.costly.push({ t, d, n: label }); } };
  };
  wrap(HTMLCanvasElement.prototype, 'toDataURL', 'canvas.toDataURL');
  wrap(CanvasRenderingContext2D.prototype, 'drawImage', 'ctx2d.drawImage(canvas)', (c, a) => a[0] instanceof HTMLCanvasElement);
  wrap(Storage.prototype, 'setItem', 'localStorage.setItem');
  wrap(CanvasRenderingContext2D.prototype, 'getImageData', 'ctx2d.getImageData');
  try {
    new PerformanceObserver(l => { for (const e of l.getEntries() as PerfAny[]) P.longtasks.push({ t: e.startTime, d: e.duration }); })
      .observe({ type: 'longtask', buffered: true });
  } catch (e) {}
  try {
    new PerformanceObserver(l => {
      for (const e of l.getEntries() as PerfAny[]) {
        P.loafs.push({
          t: e.startTime, d: e.duration, block: e.blockingDuration, render: e.renderStart ? e.startTime + e.duration - e.renderStart : 0,
          style: e.styleAndLayoutStart ? e.startTime + e.duration - e.styleAndLayoutStart : 0,
          scripts: (e.scripts || []).map((s: PerfAny) => ({ d: Math.round(s.duration), inv: s.invoker, fn: s.sourceFunctionName, src: (s.sourceURL || '').split('/').pop() + ':' + s.sourceCharPosition, layout: Math.round(s.forcedStyleAndLayoutDuration) })),
        });
      }
    }).observe({ type: 'long-animation-frame', buffered: true });
  } catch (e) {}
  // deck3d зовёт это, когда создал renderer (bench.__onRenderer в src/deck/deck3d.ts)
  W.__onRenderer = (renderer: PerfAny) => {
    const gl: PerfAny = renderer.getContext();
    const ext = gl.getExtension('EXT_disjoint_timer_query_webgl2');
    const dbg = gl.getExtension('WEBGL_debug_renderer_info');
    P.info.gpu = dbg ? gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL) : '?';
    P.info.timer = !!ext;
    P.info.dpr = window.devicePixelRatio;
    P.info.samples = gl.getParameter(gl.SAMPLES);
    P.info.parallel = !!gl.getExtension('KHR_parallel_shader_compile');
    const pending: PerfAny[] = [];
    let depth = 0;
    // блокирующие вызовы WebGL: сборка шейдеров, загрузка текстур - кто и сколько держит окно
    for (const name of ['compileShader', 'linkProgram', 'getProgramParameter', 'getShaderParameter', 'getProgramInfoLog', 'getShaderInfoLog', 'texImage2D', 'texSubImage2D', 'generateMipmap', 'readPixels', 'getError', 'getActiveUniform', 'getUniformLocation']) {
      const f = gl[name];
      if (!f) continue;
      gl[name] = function () { const t = performance.now(); try { return f.apply(gl, arguments); } finally { const d = performance.now() - t; if (d > 1) P.costly.push({ t, d, n: 'gl.' + name }); } };
    }
    const orig = renderer.render.bind(renderer);
    renderer.render = (scene: PerfAny, cam: PerfAny) => {
      depth++;
      const top = depth === 1 && cam && cam.isPerspectiveCamera && scene.isScene && !W.__noMeasure;
      let q: PerfAny = null;
      if (top && ext) { q = gl.createQuery(); gl.beginQuery(ext.TIME_ELAPSED_EXT, q); }
      const t = performance.now();
      try { orig(scene, cam); if (top && W.__finish) gl.finish(); } finally {
        const d = performance.now() - t;
        if (q) gl.endQuery(ext.TIME_ELAPSED_EXT);
        depth--;
        if (top) {
          const i = renderer.info.render;
          const rec: PerfAny = { t, d, calls: i.calls, tris: i.triangles, w: gl.drawingBufferWidth, h: gl.drawingBufferHeight, shadow: renderer.shadowMap.needsUpdate || renderer.shadowMap.autoUpdate };
          P.renders.push(rec);
          if (q) pending.push({ q, rec });
        }
      }
    };
    const poll = () => {
      if (ext && gl.getParameter(ext.GPU_DISJOINT_EXT)) { for (const p of pending.splice(0)) gl.deleteQuery(p.q); }
      while (pending.length && gl.getQueryParameter(pending[0].q, gl.QUERY_RESULT_AVAILABLE)) {
        const p = pending.shift();
        p.rec.gpu = gl.getQueryParameter(p.q, gl.QUERY_RESULT) / 1e6;
        gl.deleteQuery(p.q);
      }
      setTimeout(poll, 30);
    };
    poll();
  };
  W.__onDeck = (inside: PerfAny) => { P.deck = inside; };
  // промежутки между кадрами страницы: большой промежуток - окно подвисло (на любом движке)
  let lastF = 0;
  const tick = (t: number) => { if (lastF) P.frames.push({ t, d: t - lastF }); lastF = t; requestAnimationFrame(tick); };
  requestAnimationFrame(tick);
})();
