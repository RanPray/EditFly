// Liquid Glass for the web view.
// Refraction follows Kyant's AndroidLiquidGlass lens shader (Apache-2.0): a rounded-rect
// signed distance field bends the backdrop near the edges with a circle profile
// (circleMap). Here the bend is baked into a displacement map and applied with an SVG
// feDisplacementMap inside backdrop-filter, which Chromium (and so Android WebView) supports.
(function () {
  const EF = (window.EF = window.EF || {});
  const root = document.documentElement;

  // ---------- System bar insets (sent by MainActivity) ----------
  window.EFInsets = function (o) {
    if (typeof o === 'string') o = JSON.parse(o);
    root.style.setProperty('--sat', (o.t || 0) + 'px');
    root.style.setProperty('--sab', (o.b || 0) + 'px');
    root.style.setProperty('--sal', (o.l || 0) + 'px');
    root.style.setProperty('--sar', (o.r || 0) + 'px');
    root.style.setProperty('--kb', (o.k || 0) + 'px');
    EF.emit && EF.emit('insets', o);
  };
  try { if (window.EditFlyNative && EditFlyNative.insets) window.EFInsets(JSON.parse(EditFlyNative.insets())); } catch (e) { }

  // ---------- Springs ----------
  // Critically-damped-ish spring integrator; one rAF loop drives all of them.
  const springs = new Set();
  let raf = 0;
  function loop(ts) {
    raf = 0;
    const now = ts || performance.now();
    for (const s of springs) {
      const dt = Math.min(0.032, (now - s.t) / 1000);
      s.t = now;
      if (dt <= 0) continue;
      const steps = Math.ceil(dt / 0.004), h = dt / steps;
      for (let i = 0; i < steps; i++) {
        const f = -s.k * (s.x - s.target) - s.c * s.v;
        s.v += f * h; s.x += s.v * h;
      }
      if (Math.abs(s.v) < s.eps && Math.abs(s.x - s.target) < s.eps) { s.x = s.target; s.v = 0; springs.delete(s); }
      s.onUpdate(s.x, s.v);
    }
    if (springs.size) raf = requestAnimationFrame(loop);
  }
  EF.spring = function (x, onUpdate, { stiffness = 300, damping = 0.75, eps = 0.0005 } = {}) {
    // damping is a ratio (1 = critical) like Compose spring(dampingRatio, stiffness).
    const s = { x, v: 0, target: x, k: stiffness, c: 2 * damping * Math.sqrt(stiffness), eps, onUpdate, t: 0 };
    return {
      get value() { return s.x; },
      get velocity() { return s.v; },
      to(target, v) {
        s.target = target;
        if (v !== undefined) s.v = v;
        if (EF.reduceMotion && EF.reduceMotion()) { s.x = target; s.v = 0; onUpdate(s.x, 0); return; }
        if (!springs.has(s)) { s.t = performance.now(); springs.add(s); }
        if (!raf) raf = requestAnimationFrame(loop);
      },
      snap(v) { s.x = s.target = v; s.v = 0; springs.delete(s); onUpdate(v, 0); },
    };
  };

  // ---------- Lens refraction ----------
  const svgNS = 'http://www.w3.org/2000/svg';
  let defs = null;
  function ensureDefs() {
    if (defs) return defs;
    const svg = document.createElementNS(svgNS, 'svg');
    svg.setAttribute('width', '0'); svg.setAttribute('height', '0');
    svg.setAttribute('aria-hidden', 'true');
    svg.style.position = 'absolute';
    defs = document.createElementNS(svgNS, 'defs');
    svg.appendChild(defs);
    document.body.appendChild(svg);
    return defs;
  }

  function sdRoundedRect(px, py, hx, hy, r) {
    const cx = Math.abs(px) - (hx - r), cy = Math.abs(py) - (hy - r);
    const ox = Math.max(cx, 0), oy = Math.max(cy, 0);
    return Math.hypot(ox, oy) - r + Math.min(Math.max(cx, cy), 0);
  }
  function gradSd(px, py, hx, hy, r) {
    const cx = Math.abs(px) - (hx - r), cy = Math.abs(py) - (hy - r);
    let gx, gy;
    if (cx >= 0 || cy >= 0) {
      const ox = Math.max(cx, 0), oy = Math.max(cy, 0), l = Math.hypot(ox, oy) || 1;
      gx = ox / l; gy = oy / l;
    } else { gx = cy <= cx ? 1 : 0; gy = 1 - gx; }
    return [Math.sign(px) * gx, Math.sign(py) * gy];
  }
  const circleMap = (x) => 1 - Math.sqrt(Math.max(0, 1 - x * x));

  const mapCache = new Map();
  // Displacement map in R/G (0.5 = no shift). Built at half resolution; the filter scales it.
  function lensMap(w, h, r, height) {
    const key = [w, h, r, height].join('x');
    if (mapCache.has(key)) return mapCache.get(key);
    const k = 0.5, W = Math.max(2, Math.round(w * k)), H = Math.max(2, Math.round(h * k));
    const c = document.createElement('canvas');
    c.width = W; c.height = H;
    const x = c.getContext('2d'), img = x.createImageData(W, H), d = img.data;
    const hx = w / 2, hy = h / 2, rr = Math.min(r, hx, hy), gr = Math.min(rr * 1.5, hx, hy);
    for (let j = 0; j < H; j++) {
      for (let i = 0; i < W; i++) {
        const px = (i + 0.5) / k - hx, py = (j + 0.5) / k - hy;
        let sd = sdRoundedRect(px, py, hx, hy, rr);
        let vx = 0, vy = 0;
        if (-sd < height) {
          sd = Math.min(sd, 0);
          const m = circleMap(1 - -sd / height);
          let [gx, gy] = gradSd(px, py, hx, hy, gr);
          // depth effect: a little radial pull, like the shader's depthEffect term
          const l0 = Math.hypot(px, py) || 1;
          gx += 0.15 * px / l0; gy += 0.15 * py / l0;
          const l = Math.hypot(gx, gy) || 1;
          // Sample inward (backdrop-filter cannot read outside the element).
          vx = -m * gx / l; vy = -m * gy / l;
        }
        const o = (j * W + i) * 4;
        d[o] = Math.round((0.5 + vx * 0.5) * 255);
        d[o + 1] = Math.round((0.5 + vy * 0.5) * 255);
        d[o + 2] = 128; d[o + 3] = 255;
      }
    }
    x.putImageData(img, 0, 0);
    const url = c.toDataURL('image/png');
    mapCache.set(key, url);
    if (mapCache.size > 40) mapCache.delete(mapCache.keys().next().value);
    return url;
  }

  let lensSupported = null;
  EF.lensSupported = function () {
    if (lensSupported === null) {
      lensSupported = !!(window.CSS && CSS.supports && CSS.supports('backdrop-filter', 'url(#a) blur(1px)')) && !/Firefox/.test(navigator.userAgent);
    }
    return lensSupported;
  };

  let nextId = 1;
  /**
   * Gives el a refracting glass backdrop. opts: { height, amount, blur, sat }.
   * Re-runs on resize. Returns { update(opts), destroy() }.
   */
  EF.lens = function (el, opts = {}) {
    const id = 'eflens' + nextId++;
    const st = Object.assign({ height: 18, amount: 22, blur: 10, sat: 1.5 }, opts);
    let filter = null, lastKey = '';
    function apply() {
      const g = EF.glassLevel ? EF.glassLevel() : 1;
      const blur = st.blur * (0.4 + g * 0.9);
      const base = `blur(${blur.toFixed(1)}px) saturate(${st.sat})`;
      const rect = el.getBoundingClientRect();
      const w = Math.round(el.offsetWidth || rect.width), h = Math.round(el.offsetHeight || rect.height);
      if (!EF.lensSupported() || !w || !h || EF.reduceTransparency()) {
        el.style.backdropFilter = el.style.webkitBackdropFilter = EF.reduceTransparency() ? 'none' : base;
        return;
      }
      const r = parseFloat(getComputedStyle(el).borderTopLeftRadius) || 0;
      const key = [w, h, r, st.height, st.amount, blur].join(',');
      if (key === lastKey) return;
      lastKey = key;
      const url = lensMap(w, h, r, Math.min(st.height, w / 2, h / 2));
      if (!filter) {
        filter = document.createElementNS(svgNS, 'filter');
        filter.setAttribute('id', id);
        filter.setAttribute('color-interpolation-filters', 'sRGB');
        filter.setAttribute('x', '0'); filter.setAttribute('y', '0');
        filter.setAttribute('width', '100%'); filter.setAttribute('height', '100%');
        filter.innerHTML = `<feImage result="map" preserveAspectRatio="none"/><feDisplacementMap in="SourceGraphic" in2="map" xChannelSelector="R" yChannelSelector="G"/>`;
        ensureDefs().appendChild(filter);
      }
      const im = filter.querySelector('feImage');
      im.setAttribute('href', url);
      im.setAttribute('x', '0'); im.setAttribute('y', '0');
      im.setAttribute('width', w); im.setAttribute('height', h);
      filter.querySelector('feDisplacementMap').setAttribute('scale', (st.amount * 2).toFixed(1));
      const v = `url(#${id}) ${base}`;
      el.style.backdropFilter = v;
      el.style.webkitBackdropFilter = v;
    }
    const ro = new ResizeObserver(() => apply());
    ro.observe(el);
    const onLevel = () => { lastKey = ''; apply(); };
    EF.on && EF.on('glass', onLevel);
    apply();
    return {
      update(o) { Object.assign(st, o); lastKey = ''; apply(); },
      destroy() { ro.disconnect(); EF.off && EF.off('glass', onLevel); filter && filter.remove(); },
    };
  };

  // ---------- Interactive glass: press grows, highlight follows the finger ----------
  EF.pressable = function (el, { grow = 6, onTap } = {}) {
    let pressed = false;
    const sp = EF.spring(0, (v) => {
      const w = el.offsetWidth || 1;
      el.style.setProperty('--press', v.toFixed(3));
      el.style.transform = `scale(${(1 + (grow / w) * 2 * v).toFixed(4)})`;
    }, { stiffness: 380, damping: 0.55 });
    el.addEventListener('pointerdown', (e) => {
      pressed = true;
      const r = el.getBoundingClientRect();
      el.style.setProperty('--hx', ((e.clientX - r.left) / r.width) * 100 + '%');
      el.style.setProperty('--hy', ((e.clientY - r.top) / r.height) * 100 + '%');
      sp.to(1);
    });
    el.addEventListener('pointermove', (e) => {
      if (!pressed) return;
      const r = el.getBoundingClientRect();
      el.style.setProperty('--hx', ((e.clientX - r.left) / r.width) * 100 + '%');
      el.style.setProperty('--hy', ((e.clientY - r.top) / r.height) * 100 + '%');
    });
    const up = () => { if (!pressed) return; pressed = false; sp.to(0); };
    el.addEventListener('pointerup', up);
    el.addEventListener('pointercancel', up);
    el.addEventListener('pointerleave', up);
    if (onTap) el.addEventListener('click', onTap);
    return sp;
  };

  // ---------- Liquid selector: a glass capsule that slides between options ----------
  // Used by the tab bar and segmented controls. The capsule can be dragged; it swells while
  // pressed and squashes with velocity, then springs onto the nearest option (after Kyant's
  // LiquidBottomTabs). Options are the bar's direct <button> children; the capsule is `.ind`.
  EF.liquidSelect = function (bar, { index = 0, onPick, pad = 4, lens: useLens = true } = {}) {
    const ind = bar.querySelector(':scope > .ind');
    const items = () => [...bar.querySelectorAll(':scope > button')];
    const cellW = () => (bar.clientWidth - pad * 2) / Math.max(1, items().length);
    let cur = index, lens = null;
    const paint = () => {
      const x = pos.value, v = pos.velocity / 10, pr = press.value, w = cellW();
      let sx = 1 + pr * 0.14, sy = 1 + pr * 0.14;
      sx /= 1 - EF.clamp(v * 0.75, -0.2, 0.2);
      sy *= 1 - EF.clamp(Math.abs(v) * 0.25, 0, 0.2);
      ind.style.width = w + 'px';
      ind.style.transform = `translateX(${(x * w).toFixed(2)}px) scale(${sx.toFixed(3)}, ${sy.toFixed(3)})`;
      ind.style.setProperty('--press', pr.toFixed(3));
      if (lens) lens.update({ amount: 12 * pr });
      const near = Math.round(x);
      items().forEach((b, i) => b.classList.toggle('on', i === near));
    };
    const pos = EF.spring(index, paint, { stiffness: 420, damping: 0.74 });
    const press = EF.spring(0, paint, { stiffness: 360, damping: 0.6 });
    if (useLens && EF.lensSupported()) lens = EF.lens(ind, { height: 10, amount: 0, blur: 1.5, sat: 1.3 });
    new ResizeObserver(paint).observe(bar);
    // Finger x in the bar's own (unscaled) pixels, so taps stay right while a sheet scales in.
    const local = (clientX, d) => (clientX - d.left) / d.k;
    const at = (clientX, d) => EF.clamp(Math.floor((local(clientX, d) - pad) / cellW()), 0, items().length - 1);
    let drag = null;
    bar.addEventListener('pointerdown', (e) => {
      if (bar.classList.contains('mini')) return;
      const r = bar.getBoundingClientRect();
      drag = { x0: e.clientX, moved: false, left: r.left, k: r.width / (bar.offsetWidth || r.width || 1) || 1, id: e.pointerId };
      press.to(1);
      EF.ui && EF.ui.haptic(6);
    });
    bar.addEventListener('pointermove', (e) => {
      if (!drag) return;
      if (!drag.moved && Math.abs(e.clientX - drag.x0) > 6) { drag.moved = true; try { bar.setPointerCapture(drag.id); } catch (err) { } }
      if (drag.moved) pos.to(EF.clamp((local(e.clientX, drag) - pad - cellW() / 2) / cellW(), 0, items().length - 1));
    });
    const end = (e, cancel) => {
      if (!drag) return;
      const d = drag;
      drag = null;
      press.to(0);
      // The finger position decides, not the still-moving spring.
      const idx = cancel ? cur : at(e.clientX, d);
      pos.to(idx);
      if (idx !== cur) { cur = idx; EF.ui && EF.ui.haptic(10); onPick && onPick(idx); }
    };
    bar.addEventListener('pointerup', (e) => end(e));
    bar.addEventListener('pointercancel', (e) => end(e, true));
    paint();
    return { set(i) { cur = i; pos.to(i); }, get index() { return cur; }, paint };
  };

  // ---------- Specular rim follows the phone's tilt ----------
  let tiltRaf = 0, tilt = 0;
  window.addEventListener('deviceorientation', (e) => {
    if (e.gamma == null) return;
    tilt = e.gamma;
    if (tiltRaf || EF.reduceMotion()) return;
    tiltRaf = requestAnimationFrame(() => {
      tiltRaf = 0;
      root.style.setProperty('--la', (150 + EF.clamp(tilt, -45, 45) * 1.2).toFixed(1) + 'deg');
    });
  });

  // Auto-wire every [data-press] element added to the page.
  const mo = new MutationObserver((list) => {
    for (const m of list) for (const n of m.addedNodes) {
      if (n.nodeType !== 1) continue;
      if (n.matches && n.matches('[data-press]') && !n._pressed) { n._pressed = 1; EF.pressable(n); }
      if (n.querySelectorAll) n.querySelectorAll('[data-press]').forEach((q) => { if (!q._pressed) { q._pressed = 1; EF.pressable(q); } });
      if (n.matches && n.matches('[data-lens]') && !n._lens) n._lens = EF.lens(n, lensOpts(n));
      if (n.querySelectorAll) n.querySelectorAll('[data-lens]').forEach((q) => { if (!q._lens) q._lens = EF.lens(q, lensOpts(q)); });
    }
  });
  function lensOpts(n) {
    const [height, amount, blur] = (n.dataset.lens || '').split(',').map(Number);
    return { height: height || 18, amount: amount || 20, blur: blur || 10 };
  }
  mo.observe(document.documentElement, { childList: true, subtree: true });

  // ---------- Material from shayann07/liquidglass (<liquid-glass>, Apache-2.0) ----------
  // Where it can refract the live page (Chromium/WebView), each .glass surface gets the library's
  // measured material as a background layer; our own lens stays on the drag capsules.
  let lgOn = false;
  // iOS 27-style slider: 0 = clear, 1 = fully tinted; the clearest setting still keeps a dark veil
  // so text over busy video stays readable.
  const lgTint = () => `rgb(20 20 25 / ${(0.28 + EF.glassLevel() * 0.5).toFixed(2)})`;
  EF.on && EF.on('glass', () => document.querySelectorAll('liquid-glass.lg-bg').forEach((n) => n.setAttribute('tint', lgTint())));
  function glassify(el) {
    if (el._lg || el.classList.contains('tint') || el.classList.contains('ind')) return;
    // Controls only: over big panels this clear material lets busy content show through and text
    // stops being readable, so sheets and dialogs keep the frosted panel (as iOS sheets do).
    if (el.matches('.sheet, .box, .group, .fxcard') || el.offsetHeight > 96) return;
    el._lg = true;
    const cs = getComputedStyle(el), r = parseFloat(cs.borderTopLeftRadius) || 0;
    const lg = document.createElement('liquid-glass');
    lg.className = 'lg-bg';
    lg.setAttribute('scheme', 'dark');
    lg.setAttribute('tint', lgTint());
    if (r * 2 >= Math.min(el.offsetWidth, el.offsetHeight) - 1 && el.offsetHeight) lg.setAttribute('shape', 'capsule');
    else { lg.setAttribute('shape', 'rect'); lg.setAttribute('radius', String(Math.round(r))); }
    el.prepend(lg);
    el.classList.add('lg-on');
  }
  const scan = (n) => {
    if (n.nodeType !== 1) return;
    if (n.matches('.glass')) glassify(n);
    n.querySelectorAll('.glass').forEach(glassify);
  };
  if (window.customElements) customElements.whenDefined('liquid-glass').then(() => {
    const C = customElements.get('liquid-glass');
    if (!C.lensingSupported) return; // frosted-only browsers keep our own lens, which refracts
    lgOn = true;
    scan(document.body);
    new MutationObserver((list) => { for (const m of list) m.addedNodes.forEach(scan); }).observe(document.body, { childList: true, subtree: true });
  });
  EF.liquidGlassActive = () => lgOn;

  // ---------- Preferences: glass level (iOS 27-style slider) and motion ----------
  EF.glassLevel = () => { const s = EF.settings ? EF.settings() : {}; return s.glass == null ? 0.7 : s.glass; };
  EF.reduceTransparency = () => { const s = EF.settings ? EF.settings() : {}; return !!s.solid; };
  EF.reduceMotion = () => {
    const s = EF.settings ? EF.settings() : {};
    return !!s.lessMotion || (window.matchMedia && matchMedia('(prefers-reduced-motion: reduce)').matches);
  };
  EF.applyLook = function () {
    const g = EF.glassLevel();
    // 0 = clear, 1 = frosted: the surface tint grows with the level.
    root.style.setProperty('--glass-a', (0.22 + g * 0.5).toFixed(3));
    root.style.setProperty('--glass-blur', (6 + g * 22).toFixed(1) + 'px');
    root.classList.toggle('solid', EF.reduceTransparency());
    root.classList.toggle('still', EF.reduceMotion());
    EF.emit && EF.emit('glass');
  };
})();
