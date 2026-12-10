// EditFly core: data model, easing, keyframe interpolation and the frame renderer.
// The same render() draws the live preview and every exported frame, so what you
// see while editing is exactly what gets exported.
(function () {
  const EF = (window.EF = window.EF || {});

  EF.uid = () => Math.random().toString(36).slice(2, 10) + Date.now().toString(36).slice(-4);
  EF.clamp = (v, a, b) => Math.max(a, Math.min(b, v));
  EF.lerp = (a, b, t) => a + (b - a) * t;
  EF.clone = (o) => JSON.parse(JSON.stringify(o));
  EF.fmtTime = (s, frac) => {
    s = Math.max(0, s);
    const m = Math.floor(s / 60), r = s - m * 60;
    const base = String(m).padStart(2, '0') + ':' + String(Math.floor(r)).padStart(2, '0');
    return frac ? base + '.' + String(Math.floor((r % 1) * 10)) : base;
  };

  // ---------- Easing ----------
  // Each keyframe stores the curve used to travel to the NEXT keyframe as a
  // cubic-bezier [x1, y1, x2, y2], like CSS and motion-design graph editors.
  EF.EASES = {
    linear: { name: 'Linear', c: [0, 0, 1, 1] },
    in: { name: 'Ease In', c: [0.42, 0, 1, 1] },
    out: { name: 'Ease Out', c: [0, 0, 0.58, 1] },
    inout: { name: 'Ease In-Out', c: [0.42, 0, 0.58, 1] },
    smooth: { name: 'Smooth', c: [0.65, 0, 0.35, 1] },
    snap: { name: 'Snap', c: [0.9, 0, 0.1, 1] },
    punch: { name: 'Punch', c: [0.05, 0.9, 0.2, 1] },
    back: { name: 'Overshoot', c: [0.34, 1.56, 0.64, 1] },
    anticip: { name: 'Anticipate', c: [0.6, -0.4, 0.74, 0.05] },
  };

  const bezierCache = new Map();
  EF.bezier = function (c) {
    const key = c.join(',');
    let f = bezierCache.get(key);
    if (f) return f;
    const [x1, y1, x2, y2] = c;
    if (x1 === y1 && x2 === y2) f = (t) => t;
    else {
      const cx = 3 * x1, bx = 3 * (x2 - x1) - cx, ax = 1 - cx - bx;
      const cy = 3 * y1, by = 3 * (y2 - y1) - cy, ay = 1 - cy - by;
      const sx = (t) => ((ax * t + bx) * t + cx) * t;
      const sy = (t) => ((ay * t + by) * t + cy) * t;
      const dx = (t) => (3 * ax * t + 2 * bx) * t + cx;
      f = (x) => {
        if (x <= 0) return 0;
        if (x >= 1) return 1;
        let t = x;
        for (let i = 0; i < 8; i++) {
          const e = sx(t) - x, d = dx(t);
          if (Math.abs(e) < 1e-5) return sy(t);
          if (Math.abs(d) < 1e-6) break;
          t -= e / d;
        }
        let lo = 0, hi = 1;
        t = x;
        for (let i = 0; i < 30; i++) {
          const v = sx(t);
          if (Math.abs(v - x) < 1e-5) break;
          if (v < x) lo = t; else hi = t;
          t = (lo + hi) / 2;
        }
        return sy(t);
      };
    }
    bezierCache.set(key, f);
    return f;
  };

  // ---------- Model ----------
  EF.ANIM_PROPS = ['x', 'y', 'scale', 'rot', 'opacity', 'blur'];
  EF.PROP_LABEL = { x: 'Posisi X', y: 'Posisi Y', scale: 'Skala', rot: 'Rotasi', opacity: 'Opasitas', blur: 'Blur' };

  EF.RATIOS = {
    '9:16': [1080, 1920], '16:9': [1920, 1080], '1:1': [1080, 1080],
    '4:5': [1080, 1350], '3:4': [1080, 1440], '4:3': [1440, 1080], '3:2': [1620, 1080], '2:3': [1080, 1620], '21:9': [2520, 1080],
  };

  // Frame for a picture's own shape: a standard ratio when one is within 3%, otherwise its exact
  // shape ('orig', long side 1920). Returns [ratio, w, h].
  EF.frameFor = (w, h) => {
    let best = '9:16', d = 1e9;
    for (const r in EF.RATIOS) { const [rw, rh] = EF.RATIOS[r], e = Math.abs(Math.log((w / h) / (rw / rh))); if (e < d) { d = e; best = r; } }
    if (d <= 0.03) return [best, ...EF.RATIOS[best]];
    const k = 1920 / Math.max(w, h), even = (v) => Math.max(2, Math.round((v * k) / 2) * 2);
    return ['orig', even(w), even(h)];
  };
  // Clips whose shape differs from the frame are shown whole (with bars), not cropped.
  EF.fitFor = (p, w, h) => (Math.abs(Math.log((w / h) / (p.w / p.h))) > 0.15 ? 'contain' : 'cover');
  EF.newProject = function (ratio = '9:16') {
    const [w, h] = EF.RATIOS[ratio];
    return {
      id: EF.uid(), name: (EF.T ? EF.T('Proyek ') : 'Proyek ') + new Date().toLocaleDateString(EF.locale || 'id', { day: 'numeric', month: 'short' }),
      created: Date.now(), updated: Date.now(),
      ratio, w, h, fps: 30, bg: '#000000', layers: [], thumb: '',
    };
  };

  EF.newLayer = function (p, type, extra) {
    const L = {
      id: EF.uid(), type, name: type, track: 0, start: 0, dur: 3, trimIn: 0,
      x: p.w / 2, y: p.h / 2, scale: 1, rot: 0, opacity: 1, blur: 0,
      kf: {}, effects: [], blend: 'source-over',
      filter: { name: 'none', amount: 1 }, adjust: { bri: 0, con: 0, sat: 0, hue: 0, temp: 0 },
      fit: 'cover', radius: 0, volume: 1, speed: 1, curve: null, mask: null, trans: null,
    };
    if (type === 'text') Object.assign(L, {
      name: 'Teks', text: EF.T ? EF.T('Teks kamu') : 'Teks kamu', font: 'Inter', weight: 800, size: 110, color: '#FFFFFF',
      align: 'center', stroke: 0, strokeColor: '#000000', shadow: 0.4, bg: '', letter: 0, lineH: 1.15,
    });
    if (type === 'shape') Object.assign(L, {
      name: 'Bentuk', shape: 'rect', w: 600, h: 600, fill: '#C8FF2E', radius: 0,
    });
    return Object.assign(L, extra || {});
  };

  EF.projectDuration = (p) => p.layers.reduce((m, l) => Math.max(m, l.start + l.dur), 0) || 3;

  // ---------- Keyframes ----------
  EF.valueAt = function (L, prop, lt) {
    const k = L.kf[prop];
    if (!k || !k.length) return L[prop];
    if (lt <= k[0].t) return k[0].v;
    const last = k[k.length - 1];
    if (lt >= last.t) return last.v;
    let i = 0;
    while (i < k.length - 1 && k[i + 1].t < lt) i++;
    const a = k[i], b = k[i + 1];
    const u = (lt - a.t) / Math.max(1e-6, b.t - a.t);
    return a.v + (b.v - a.v) * EF.bezier(a.ease || EF.EASES.linear.c)(u);
  };

  EF.setKey = function (L, prop, t, v, ease) {
    const k = (L.kf[prop] = L.kf[prop] || []);
    const eps = 1 / 120;
    const ex = k.find((q) => Math.abs(q.t - t) < eps);
    if (ex) { ex.v = v; if (ease) ex.ease = ease; }
    else {
      k.push({ t, v, ease: ease || EF.EASES.smooth.c });
      k.sort((a, b) => a.t - b.t);
    }
  };

  EF.removeKey = function (L, prop, t) {
    const k = L.kf[prop];
    if (!k) return;
    const i = k.findIndex((q) => Math.abs(q.t - t) < 1 / 120);
    if (i >= 0) k.splice(i, 1);
    if (!k.length) delete L.kf[prop];
  };

  EF.hasKeyAt = (L, prop, t) => !!(L.kf[prop] || []).find((q) => Math.abs(q.t - t) < 1 / 120);
  EF.keyTimes = function (L) {
    const s = new Set();
    for (const p in L.kf) for (const q of L.kf[p]) s.add(Math.round(q.t * 1000) / 1000);
    return [...s].sort((a, b) => a - b);
  };

  // Writes a property the way motion editors do: if it is animated, key it at the playhead.
  EF.writeProp = function (L, prop, lt, v) {
    if (L.kf[prop] && L.kf[prop].length) EF.setKey(L, prop, lt, v);
    else L[prop] = v;
  };

  // ---------- Filters ----------
  const ID = { gray: 0, sepia: 0, sat: 1, con: 1, bri: 1, hue: 0, inv: 0 };
  EF.FILTERS = {
    none: { name: 'Asli', f: {} },
    vivid: { name: 'Vivid', f: { sat: 1.45, con: 1.12 } },
    warm: { name: 'Hangat', f: { sepia: 0.28, sat: 1.25, hue: -8 } },
    cool: { name: 'Dingin', f: { sat: 1.1, hue: 14, bri: 1.03 } },
    teal: { name: 'Teal Orange', f: { sat: 1.35, con: 1.1, hue: -14 } },
    vintage: { name: 'Vintage', f: { sepia: 0.5, con: 0.9, bri: 1.06, sat: 0.9 } },
    fade: { name: 'Fade', f: { con: 0.78, bri: 1.1, sat: 0.8 } },
    bw: { name: 'B&W', f: { gray: 1, con: 1.2 } },
    noir: { name: 'Noir', f: { gray: 1, con: 1.65, bri: 0.88 } },
    dream: { name: 'Dreamy', f: { sat: 1.3, bri: 1.12, con: 0.92 } },
    moody: { name: 'Moody', f: { sat: 0.75, con: 1.25, bri: 0.9 } },
    neon: { name: 'Neon', f: { sat: 1.9, con: 1.2, hue: 20 } },
  };

  EF.filterString = function (L, blurPx) {
    const pre = (EF.FILTERS[L.filter && L.filter.name] || EF.FILTERS.none).f;
    const a = L.filter ? L.filter.amount : 1;
    const v = {};
    for (const k in ID) v[k] = EF.lerp(ID[k], pre[k] === undefined ? ID[k] : pre[k], a);
    const ad = L.adjust || {};
    v.bri *= 1 + (ad.bri || 0) * 0.6;
    v.con *= 1 + (ad.con || 0) * 0.8;
    v.sat *= 1 + (ad.sat || 0);
    v.hue += (ad.hue || 0) * 180;
    if (ad.temp) { v.sepia = Math.min(1, v.sepia + Math.max(0, ad.temp) * 0.35); v.hue += Math.min(0, ad.temp) * -25; }
    let s = '';
    if (blurPx > 0.05) s += `blur(${blurPx.toFixed(2)}px) `;
    if (v.gray) s += `grayscale(${v.gray.toFixed(3)}) `;
    if (v.sepia) s += `sepia(${v.sepia.toFixed(3)}) `;
    if (v.sat !== 1) s += `saturate(${v.sat.toFixed(3)}) `;
    if (v.con !== 1) s += `contrast(${v.con.toFixed(3)}) `;
    if (v.bri !== 1) s += `brightness(${v.bri.toFixed(3)}) `;
    if (v.hue) s += `hue-rotate(${v.hue.toFixed(1)}deg) `;
    return s.trim() || 'none';
  };

  // ---------- Effects ----------
  EF.EFFECTS = {
    shake: { name: 'Shake', icon: 'zap', params: { amount: [40, 0, 200, 'Kekuatan'], freq: [14, 1, 40, 'Kecepatan'], rot: [3, 0, 30, 'Rotasi'], fade: [1, 0, 1, 'Mereda'] } },
    motionblur: { name: 'Motion Blur', icon: 'gauge', params: { samples: [8, 2, 16, 'Sampel'], shutter: [0.6, 0.1, 1.5, 'Shutter'] } },
    glow: { name: 'Glow', icon: 'sun-medium', params: { amount: [0.6, 0, 1.5, 'Intensitas'], radius: [24, 2, 120, 'Radius'] } },
    rgbsplit: { name: 'RGB Split', icon: 'blend', params: { amount: [14, 0, 80, 'Jarak'], angle: [0, 0, 360, 'Sudut'], pulse: [1, 0, 1, 'Berdenyut'] } },
    glitch: { name: 'Glitch', icon: 'sparkles', params: { amount: [40, 0, 200, 'Geser'], slices: [8, 2, 24, 'Irisan'], freq: [10, 1, 30, 'Frekuensi'] } },
    flash: { name: 'Flash', icon: 'zap', params: { dur: [0.25, 0.05, 1.5, 'Durasi'], power: [1, 0, 1, 'Kekuatan'], end: [0, 0, 1, 'Di akhir'] } },
    strobe: { name: 'Strobe', icon: 'zap', params: { freq: [8, 1, 30, 'Kecepatan'], min: [0, 0, 1, 'Opasitas min'] } },
    vignette: { name: 'Vignette', icon: 'circle', params: { amount: [0.55, 0, 1, 'Kekuatan'], size: [0.75, 0.2, 1.5, 'Ukuran'] } },
    shadow: { name: 'Bayangan', icon: 'layers', params: { blur: [30, 0, 150, 'Blur'], dist: [16, 0, 120, 'Jarak'], alpha: [0.6, 0, 1, 'Gelap'] } },
    border: { name: 'Border', icon: 'square', params: { width: [18, 1, 80, 'Tebal'] }, color: '#FFFFFF' },
    zoompulse: { name: 'Beat Zoom', icon: 'maximize', params: { bpm: [120, 40, 220, 'BPM'], amount: [0.08, 0, 0.5, 'Zoom'] } },
    // Motion
    squash: { name: 'Gepeng', icon: 'proportions', params: { amount: [0.45, 0, 0.9, 'Kekuatan'], dur: [3, 0.3, 10, 'Durasi'], delay: [0, 0, 10, 'Mulai'], dir: [0, 0, 1, 'Arah', ['Melebar', 'Meninggi']], mode: [0, 0, 2, 'Gaya', ['Pelan', 'Bolak-balik', 'Kenyal']] } },
    velocity: { name: 'Velocity', icon: 'gauge', params: { period: [0.8, 0.2, 3, 'Interval'], amount: [0.22, 0, 1, 'Kekuatan'], blur: [16, 0, 60, 'Blur gerak'] } },
    swing: { name: 'Ayun', icon: 'rotate-cw', params: { angle: [8, 0, 45, 'Sudut'], freq: [1.2, 0.1, 6, 'Kecepatan'] } },
    bounce: { name: 'Pantul', icon: 'arrow-up-down', params: { height: [60, 0, 400, 'Tinggi'], freq: [2, 0.2, 8, 'Kecepatan'] } },
    pulse: { name: 'Denyut', icon: 'maximize', params: { amount: [0.06, 0, 0.4, 'Zoom'], freq: [2, 0.2, 8, 'Kecepatan'] } },
    spin: { name: 'Putar', icon: 'rotate-cw', params: { speed: [90, -720, 720, 'Derajat/detik'] } },
    flicker: { name: 'Kedip', icon: 'zap', params: { amount: [0.5, 0, 1, 'Kekuatan'], freq: [12, 1, 40, 'Kecepatan'] } },
    // Look
    gradient: { name: 'Gradien', icon: 'palette', params: { angle: [90, 0, 360, 'Sudut'], opacity: [0.7, 0, 1, 'Opasitas'], mode: [0, 0, 3, 'Mode', ['Normal', 'Overlay', 'Screen', 'Warna']] }, colors: ['#FF4D5E', '#4D9BFF'] },
    smooth: { name: 'Halus kulit', icon: 'sparkles', params: { amount: [0.5, 0, 1, 'Kekuatan'], radius: [6, 1, 20, 'Radius'] } },
    hd: { name: 'HD', icon: 'sparkles', params: { amount: [0.6, 0, 2, 'Ketajaman'], clarity: [0.15, 0, 0.6, 'Kejelasan'] } },
    stroke: { name: 'Stroke', icon: 'square', params: { width: [8, 1, 60, 'Tebal'] }, color: '#FFFFFF' },
    invert: { name: 'Invert', icon: 'blend', params: { amount: [1, 0, 1, 'Kekuatan'] } },
    pixelate: { name: 'Pixelate', icon: 'shapes', params: { size: [16, 2, 120, 'Ukuran'] } },
    zoomblur: { name: 'Zoom Blur', icon: 'maximize', params: { amount: [0.15, 0, 0.6, 'Kekuatan'], samples: [8, 2, 16, 'Sampel'] } },
    dirblur: { name: 'Blur Arah', icon: 'move', params: { amount: [30, 0, 200, 'Jarak'], angle: [0, 0, 360, 'Sudut'], samples: [8, 2, 16, 'Sampel'] } },
    mirror: { name: 'Cermin', icon: 'flip-horizontal-2', params: { mode: [0, 0, 2, 'Arah', ['Kiri-kanan', 'Atas-bawah', '4 sisi']] } },
    grain: { name: 'Grain', icon: 'sparkles', params: { amount: [0.25, 0, 1, 'Kekuatan'] } },
    vhs: { name: 'VHS', icon: 'film', params: { amount: [0.35, 0, 1, 'Garis'], lines: [3, 1, 10, 'Jarak garis'], shift: [4, 0, 30, 'Geser warna'] } },
    lightleak: { name: 'Light Leak', icon: 'sun-medium', params: { amount: [0.6, 0, 1, 'Kekuatan'], speed: [0.5, 0.05, 3, 'Kecepatan'] }, colors: ['#FF9F45', '#FF4D5E'] },
  };
  // Effects that work on the layer's rendered pixels (drawn through an offscreen canvas).
  const PIXEL_FX = new Set(['smooth', 'gradient', 'stroke', 'pixelate', 'zoomblur', 'dirblur', 'mirror', 'grain', 'vhs', 'lightleak']);
  EF.newEffect = function (type) {
    const def = EF.EFFECTS[type], e = { id: EF.uid(), type };
    for (const k in def.params) e[k] = def.params[k][0];
    if (def.color) e.color = def.color;
    if (def.colors) [e.color, e.color2] = def.colors;
    return e;
  };

  // Smooth deterministic noise so shake looks identical in preview and export.
  function hash(n) { const s = Math.sin(n * 127.1 + 311.7) * 43758.5453; return s - Math.floor(s); }
  function noise(x, seed) {
    const i = Math.floor(x), f = x - i, u = f * f * (3 - 2 * f);
    return EF.lerp(hash(i + seed * 17.13), hash(i + 1 + seed * 17.13), u) * 2 - 1;
  }

  // ---------- Renderer ----------
  // src(layer) returns {img, w, h} for image/video layers (img drawable) or null.
  // opt: { scale, src, time, mbOverride, selected }
  const pool = [];
  function scratch(w, h, i) {
    let c = pool[i];
    if (!c) c = pool[i] = document.createElement('canvas');
    if (c.width !== w || c.height !== h) { c.width = w; c.height = h; }
    const x = c.getContext('2d');
    x.setTransform(1, 0, 0, 1, 0, 0);
    x.globalAlpha = 1; x.globalCompositeOperation = 'source-over'; x.filter = 'none';
    x.clearRect(0, 0, w, h);
    return [c, x];
  }

  // Resolves all animated props of a layer at local time lt, including shake/beat offsets.
  EF.propsAt = function (L, lt, project) {
    const P = {};
    for (const k of EF.ANIM_PROPS) P[k] = EF.valueAt(L, k, lt);
    P.sx = 1; P.sy = 1;
    for (const e of L.effects) {
      if (e.type === 'squash') {
        // Normal shape to squashed over `dur` seconds: smooth, ping-pong, or springy settle.
        const m = Math.round(e.mode), tt = Math.max(0, lt - e.delay), u = EF.clamp(tt / Math.max(0.05, e.dur), 0, 1);
        const k = m === 1 ? 0.5 - 0.5 * Math.cos((Math.PI * 2 * tt) / Math.max(0.05, e.dur))
          : m === 2 ? (u <= 0 ? 0 : u >= 1 ? 1 : Math.pow(2, -10 * u) * Math.sin((u * 10 - 0.75) * ((2 * Math.PI) / 3)) + 1)
          : u * u * (3 - 2 * u);
        const f = e.amount * k;
        if (Math.round(e.dir) === 0) { P.sy *= 1 - f; P.sx *= 1 + f * 0.35; } else { P.sx *= 1 - f; P.sy *= 1 + f * 0.35; }
      } else if (e.type === 'shake') {
        const fade = e.fade ? Math.max(0, 1 - lt / Math.max(0.05, L.dur)) : 1;
        const tt = lt * e.freq;
        P.x += noise(tt, 1) * e.amount * fade;
        P.y += noise(tt, 2) * e.amount * fade;
        P.rot += noise(tt, 3) * e.rot * fade;
        // Overscan so the shaken layer never reveals the background edge.
        if (L.type === 'image' || L.type === 'video') P.scale *= 1 + (2.2 * e.amount * fade) / Math.min(project.w, project.h) + Math.sin((e.rot * fade * Math.PI) / 180) * 0.6;
      } else if (e.type === 'zoompulse') {
        const beat = 60 / e.bpm, ph = (lt % beat) / beat;
        P.scale *= 1 + e.amount * Math.pow(1 - ph, 3);
      } else if (e.type === 'velocity') {
        const k = Math.pow(1 - (lt % e.period) / e.period, 4);
        P.scale *= 1 + e.amount * k;
        P.blur += e.blur * k;
      } else if (e.type === 'swing') {
        P.rot += Math.sin(2 * Math.PI * e.freq * lt) * e.angle;
      } else if (e.type === 'bounce') {
        P.y -= Math.abs(Math.sin(Math.PI * e.freq * lt)) * e.height;
      } else if (e.type === 'pulse') {
        P.scale *= 1 + e.amount * (0.5 - 0.5 * Math.cos(2 * Math.PI * e.freq * lt));
      } else if (e.type === 'spin') {
        P.rot += e.speed * lt;
      } else if (e.type === 'flicker') {
        P.opacity *= 1 - e.amount * Math.max(0, noise(lt * e.freq, 7));
      } else if (e.type === 'strobe') {
        const on = Math.floor(lt * e.freq * 2) % 2 === 0;
        if (!on) P.opacity *= e.min;
      }
    }
    return P;
  };

  // Crop as fractions cut from each edge: { l, t, r, b }.
  const cropOf = (L) => L.crop || { l: 0, t: 0, r: 0, b: 0 };
  function contentSize(L, s, project) {
    if (L.type === 'shape') return [L.w, L.h];
    if (L.type === 'text') return null;
    if (!s) return [project.w * 0.6, project.h * 0.6];
    if (L.reframe) return [project.w, project.h];
    const c = cropOf(L);
    const sw = s.w * Math.max(0.05, 1 - c.l - c.r), sh = s.h * Math.max(0.05, 1 - c.t - c.b), pw = project.w, ph = project.h;
    const k = L.fit === 'contain' ? Math.min(pw / sw, ph / sh) : Math.max(pw / sw, ph / sh);
    return [sw * k, sh * k];
  }

  const natSize = (img) => [img.videoWidth || img.naturalWidth || img.displayWidth || img.width, img.videoHeight || img.naturalHeight || img.displayHeight || img.height];
  // Source rectangle after crop, in the drawable's own pixels (preview bitmaps are downscaled).
  function srcRect(L, img) {
    const [iw, ih] = natSize(img), c = cropOf(L);
    const sw = Math.max(1, iw * (1 - c.l - c.r)), sh = Math.max(1, ih * (1 - c.t - c.b));
    return [iw * c.l, ih * c.t, sw, sh];
  }

  // Chroma key in YCbCr with soft edge and spill removal. Stills are cached; video reuses one canvas per clip.
  const keyCache = new Map();
  function chromaKey(L, img, r, cap) {
    const ck = L.chroma, k = Math.min(1, Math.min(1920, Math.max(256, cap)) / Math.max(r[2], r[3]));
    const w = Math.max(1, Math.round(r[2] * k)), h = Math.max(1, Math.round(r[3] * k));
    const sig = [ck.color, ck.sim, ck.smooth, ck.spill, r.join(','), w].join('|');
    let e = keyCache.get(L.id);
    if (!e) { e = { c: document.createElement('canvas') }; keyCache.set(L.id, e); if (keyCache.size > 24) keyCache.delete(keyCache.keys().next().value); }
    if (L.type === 'image' && e.sig === sig && e.img === img) return e.c;
    e.sig = sig; e.img = img;
    if (e.c.width !== w || e.c.height !== h) { e.c.width = w; e.c.height = h; }
    const x = e.c.getContext('2d', { willReadFrequently: true });
    x.clearRect(0, 0, w, h);
    x.drawImage(img, r[0], r[1], r[2], r[3], 0, 0, w, h);
    const d = x.getImageData(0, 0, w, h), px = d.data;
    const hex = parseInt((ck.color || '#00ff00').slice(1), 16);
    const kr = (hex >> 16) & 255, kg = (hex >> 8) & 255, kb = hex & 255;
    const kcb = -0.1687 * kr - 0.3313 * kg + 0.5 * kb, kcr = 0.5 * kr - 0.4187 * kg - 0.0813 * kb;
    const lo = ck.sim * 180, hi = lo + Math.max(1, ck.smooth * 180), sp = ck.spill;
    for (let i = 0; i < px.length; i += 4) {
      const R = px[i], G = px[i + 1], B = px[i + 2];
      const cb = -0.1687 * R - 0.3313 * G + 0.5 * B, cr = 0.5 * R - 0.4187 * G - 0.0813 * B;
      const dist = Math.hypot(cb - kcb, cr - kcr);
      if (dist >= hi) continue;
      const a = dist <= lo ? 0 : (dist - lo) / (hi - lo);
      px[i + 3] = px[i + 3] * a * a * (3 - 2 * a);
      if (sp > 0) {
        // Pull the key hue out of the edge by moving toward grey.
        const y = 0.299 * R + 0.587 * G + 0.114 * B, m = sp * (1 - a);
        px[i] = R + (y - R) * m; px[i + 1] = G + (y - G) * m; px[i + 2] = B + (y - B) * m;
      }
    }
    x.putImageData(d, 0, 0);
    return e.c;
  }
  EF.dropKeyCache = (id) => keyCache.delete(id);

  function textLines(L) { return String(L.text || '').split('\n'); }
  function textFont(L) { return `${L.weight || 700} ${L.size}px "${L.font || 'Inter'}", Inter, sans-serif`; }

  // Local-space bounds (centered) used by the selection box and hit testing.
  EF.layerBox = function (L, project, src, ctx) {
    if (L.type === 'text') {
      ctx.save(); ctx.font = textFont(L);
      if ('letterSpacing' in ctx) ctx.letterSpacing = (L.letter || 0) + 'px';
      const lines = textLines(L);
      let w = 0;
      for (const ln of lines) w = Math.max(w, ctx.measureText(ln).width);
      ctx.restore();
      const h = lines.length * L.size * (L.lineH || 1.15);
      return [w + L.size * 0.3, h + L.size * 0.2];
    }
    return contentSize(L, src, project);
  };

  function drawContent(ctx, L, project, src, P) {
    if (L.type === 'image' || L.type === 'video') {
      const [w, h] = contentSize(L, src, project);
      if (!src || !src.img) {
        // A real clip that is still loading draws nothing (never the slot placeholder).
        if (L.mediaId) return [w, h];
        // Empty template slot: a calm placeholder that still shows the motion.
        ctx.fillStyle = '#1D1D22';
        roundRect(ctx, -w / 2, -h / 2, w, h, L.radius);
        ctx.fill();
        ctx.strokeStyle = 'rgba(200,255,46,.55)'; ctx.lineWidth = 6; ctx.setLineDash([24, 18]);
        roundRect(ctx, -w / 2 + 12, -h / 2 + 12, w - 24, h - 24, Math.max(0, L.radius - 12));
        ctx.stroke(); ctx.setLineDash([]);
        ctx.fillStyle = 'rgba(255,255,255,.75)';
        ctx.font = `700 ${Math.round(Math.min(w, h) * 0.09)}px Inter, sans-serif`;
        ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
        ctx.fillText(L.slotLabel || 'Foto', 0, 0);
        return [w, h];
      }
      if (L.radius > 0) { ctx.save(); roundRect(ctx, -w / 2, -h / 2, w, h, L.radius); ctx.clip(); }
      let img = src.img, r = srcRect(L, img);
      const cap = Math.max(ctx.canvas.width, ctx.canvas.height);
      if (L.reframe && EF.ai) r = EF.ai.reframe(L, img, r, w / h);
      if (L.faceBlur && EF.ai) { const c = EF.ai.blurFaces(L, img, r, cap); if (c) { img = c; r = [0, 0, c.width, c.height]; } }
      if (L.chroma) { img = chromaKey(L, img, r, cap); r = [0, 0, img.width, img.height]; }
      if (L.removeBg && EF.bgRemove) { const c = EF.bgRemove.cut(L, img, r, cap); if (c) { img = c; r = [0, 0, c.width, c.height]; } }
      ctx.drawImage(img, r[0], r[1], r[2], r[3], -w / 2, -h / 2, w, h);
      if (L.radius > 0) ctx.restore();
      return [w, h];
    }
    if (L.type === 'shape') {
      ctx.fillStyle = L.fill;
      if (L.shape === 'circle') { ctx.beginPath(); ctx.ellipse(0, 0, L.w / 2, L.h / 2, 0, 0, Math.PI * 2); ctx.fill(); }
      else { roundRect(ctx, -L.w / 2, -L.h / 2, L.w, L.h, L.radius || 0); ctx.fill(); }
      return [L.w, L.h];
    }
    if (L.type === 'text') {
      ctx.font = textFont(L);
      if ('letterSpacing' in ctx) ctx.letterSpacing = (L.letter || 0) + 'px';
      ctx.textBaseline = 'middle';
      ctx.textAlign = L.align || 'center';
      const lines = textLines(L), lh = L.size * (L.lineH || 1.15);
      let w = 0;
      for (const ln of lines) w = Math.max(w, ctx.measureText(ln).width);
      const h = lines.length * lh;
      const ax = L.align === 'left' ? -w / 2 : L.align === 'right' ? w / 2 : 0;
      if (L.bg) {
        ctx.fillStyle = L.bg;
        roundRect(ctx, -w / 2 - L.size * 0.3, -h / 2 - L.size * 0.15, w + L.size * 0.6, h + L.size * 0.3, L.size * 0.22);
        ctx.fill();
      }
      lines.forEach((ln, i) => {
        const y = -h / 2 + lh * (i + 0.5);
        if (L.shadow > 0) { ctx.shadowColor = `rgba(0,0,0,${L.shadow})`; ctx.shadowBlur = L.size * 0.25; ctx.shadowOffsetY = L.size * 0.06; }
        if (L.stroke > 0) {
          ctx.lineJoin = 'round'; ctx.strokeStyle = L.strokeColor; ctx.lineWidth = L.stroke;
          ctx.strokeText(ln, ax, y);
          ctx.shadowColor = 'transparent';
        }
        ctx.fillStyle = L.color;
        ctx.fillText(ln, ax, y);
        ctx.shadowColor = 'transparent';
      });
      return [w, h];
    }
    return [0, 0];
  }

  function roundRect(ctx, x, y, w, h, r) {
    r = Math.max(0, Math.min(r || 0, Math.abs(w) / 2, Math.abs(h) / 2));
    ctx.beginPath();
    ctx.moveTo(x + r, y);
    ctx.arcTo(x + w, y, x + w, y + h, r);
    ctx.arcTo(x + w, y + h, x, y + h, r);
    ctx.arcTo(x, y + h, x, y, r);
    ctx.arcTo(x, y, x + w, y, r);
    ctx.closePath();
  }
  EF.roundRect = roundRect;

  // Draws one layer, at props P, into ctx (already scaled to design px).
  function drawLayerAt(ctx, L, project, src, P, scale) {
    const fx = (t) => L.effects.find((e) => e.type === t);
    const shadow = fx('shadow'), border = fx('border'), glow = fx('glow');
    ctx.save();
    ctx.translate(P.x, P.y);
    ctx.rotate((P.rot * Math.PI) / 180);
    ctx.scale(P.scale * P.sx, P.scale * P.sy);
    if (L.flipX || L.flipY) ctx.scale(L.flipX ? -1 : 1, L.flipY ? -1 : 1);
    let filt = EF.filterString(L, P.blur * scale * P.scale);
    const hd = fx('hd'), inv = fx('invert');
    if (hd || inv) {
      let extra = '';
      if (hd && hd.amount > 0) extra += sharpUrl(hd.amount) + ' ';
      if (hd && hd.clarity > 0) extra += `contrast(${(1 + hd.clarity * 0.6).toFixed(3)}) saturate(${(1 + hd.clarity).toFixed(3)}) `;
      if (inv && inv.amount > 0) extra += `invert(${inv.amount.toFixed(3)}) `;
      filt = (filt === 'none' ? '' : filt + ' ') + extra.trim() || 'none';
    }
    if (glow && glow.amount > 0) {
      ctx.save();
      ctx.globalCompositeOperation = 'lighter';
      ctx.globalAlpha = Math.min(1, glow.amount);
      ctx.filter = `blur(${(glow.radius * scale).toFixed(1)}px) brightness(1.25)` + (filt !== 'none' ? ' ' + filt : '');
      drawContent(ctx, L, project, src, P);
      ctx.restore();
    }
    if (shadow) {
      ctx.shadowColor = `rgba(0,0,0,${shadow.alpha})`;
      ctx.shadowBlur = shadow.blur * scale * P.scale;
      ctx.shadowOffsetY = shadow.dist * scale * P.scale;
    }
    ctx.filter = filt;
    const [w, h] = drawContent(ctx, L, project, src, P);
    ctx.shadowColor = 'transparent';
    ctx.filter = 'none';
    if (border && L.type !== 'text') {
      ctx.strokeStyle = border.color || '#fff';
      ctx.lineWidth = border.width;
      if (L.type === 'shape' && L.shape === 'circle') { ctx.beginPath(); ctx.ellipse(0, 0, w / 2, h / 2, 0, 0, Math.PI * 2); ctx.stroke(); }
      else { roundRect(ctx, -w / 2 + border.width / 2, -h / 2 + border.width / 2, w - border.width, h - border.width, L.radius); ctx.stroke(); }
    }
    ctx.restore();
  }

  EF.isVisual = (L) => L.type !== 'audio';

  // ---------- Speed (constant + curve, like CapCut "Curve" speed) ----------
  EF.SPEED_CURVES = {
    montage: { name: 'Montage', pts: [[0, 0.6], [0.2, 0.6], [0.3, 3], [0.5, 3], [0.6, 0.6], [0.8, 0.6], [0.9, 3], [1, 3]] },
    hero: { name: 'Hero', pts: [[0, 1], [0.35, 1], [0.5, 0.25], [0.65, 1], [1, 1]] },
    bullet: { name: 'Bullet', pts: [[0, 3], [0.4, 3], [0.5, 0.2], [0.6, 3], [1, 3]] },
    jump: { name: 'Jump Cut', pts: [[0, 0.6], [0.4, 0.6], [0.5, 5], [0.6, 0.6], [1, 0.6]] },
    flashin: { name: 'Flash In', pts: [[0, 5], [0.35, 1], [1, 1]] },
    flashout: { name: 'Flash Out', pts: [[0, 1], [0.65, 1], [1, 5]] },
    velocity: { name: 'Velocity', pts: [[0, 2.5], [0.3, 2.5], [0.45, 0.35], [0.75, 0.35], [1, 2.5]] },
  };
  function curveAt(pts, u) {
    if (u <= pts[0][0]) return pts[0][1];
    for (let i = 0; i < pts.length - 1; i++) {
      const [a, va] = pts[i], [b, vb] = pts[i + 1];
      if (u <= b) { const f = (u - a) / Math.max(1e-6, b - a); return va + (vb - va) * (0.5 - 0.5 * Math.cos(Math.PI * f)); }
    }
    return pts[pts.length - 1][1];
  }
  EF.speedAt = (L, lt) => (L.speed || 1) * (L.curve ? curveAt(L.curve, EF.clamp(lt / Math.max(1e-6, L.dur), 0, 1)) : 1);
  EF.curveAvg = (pts) => { let s = 0; for (let i = 0; i < 64; i++) s += curveAt(pts, (i + 0.5) / 64); return s / 64; };
  // Source media time for a local timeline time (integrates the speed curve).
  // Clips that hold the element paused and seek it: freeze frames and reversed video.
  // Audio fade in/out gain (0..1) at clip-local time.
  EF.fadeGain = (L, lt) => Math.min(1, L.fadeIn > 0 ? lt / L.fadeIn : 1, L.fadeOut > 0 ? (L.dur - lt) / L.fadeOut : 1);
  EF.isStill = (L) => L.freeze != null || !!L.reverse;
  // Source seconds a clip uses, whatever the direction.
  EF.srcSpan = (L) => (L.freeze != null ? 0 : L.reverse ? L.dur * (L.speed || 1) : EF.srcTime(L, L.dur) - L.trimIn);
  EF.srcTime = function (L, lt) {
    const sp = L.speed || 1;
    if (L.freeze != null) return L.freeze;
    // Reverse keeps a constant speed (the speed sheet clears curves), so the span is dur * speed.
    if (L.reverse) return L.trimIn + Math.max(0, L.dur - lt) * sp;
    if (!L.curve) return L.trimIn + lt * sp;
    const n = Math.max(8, Math.ceil(lt * 60)), h = lt / n;
    let s = 0;
    for (let i = 0; i < n; i++) s += EF.speedAt(L, (i + 0.5) * h);
    return L.trimIn + s * h;
  };
  // Slices a curve to the part [u0, u1], renormalised to 0..1 (used when splitting).
  EF.sliceCurve = function (pts, u0, u1) {
    const out = [];
    for (let i = 0; i <= 16; i++) { const u = u0 + ((u1 - u0) * i) / 16; out.push([i / 16, curveAt(pts, u)]); }
    return out;
  };

  // ---------- Masks ----------
  EF.MASKS = { none: 'Tanpa', linear: 'Linear', mirror: 'Cermin', circle: 'Lingkaran', rect: 'Kotak' };
  function drawMask(ctx, L, box, scale) {
    const m = L.mask;
    if (!m || m.type === 'none') return;
    const [bw, bh] = box;
    ctx.save();
    ctx.globalAlpha = 1;
    ctx.globalCompositeOperation = m.invert ? 'destination-out' : 'destination-in';
    ctx.filter = m.feather > 0 ? `blur(${(m.feather * scale).toFixed(1)}px)` : 'none';
    ctx.translate(m.x || 0, m.y || 0);
    ctx.rotate(((m.rot || 0) * Math.PI) / 180);
    ctx.fillStyle = '#000';
    const big = (bw + bh) * 4;
    if (m.type === 'linear') ctx.fillRect(-big, 0, big * 2, big);
    else if (m.type === 'mirror') ctx.fillRect(-big, -(m.h || bh * 0.4) / 2, big * 2, m.h || bh * 0.4);
    else if (m.type === 'circle') { ctx.beginPath(); ctx.ellipse(0, 0, (m.w || bw * 0.6) / 2, (m.h || bw * 0.6) / 2, 0, 0, Math.PI * 2); ctx.fill(); }
    else if (m.type === 'rect') { roundRect(ctx, -(m.w || bw * 0.6) / 2, -(m.h || bh * 0.6) / 2, m.w || bw * 0.6, m.h || bh * 0.6, m.round || 0); ctx.fill(); }
    ctx.restore();
  }
  const hasMask = (L) => L.mask && L.mask.type && L.mask.type !== 'none';

  // ---------- Transitions between adjacent clips on a track ----------
  EF.TRANSITIONS = {
    fade: 'Fade', slide: 'Geser', push: 'Dorong', zoom: 'Zoom', spin: 'Spin', blur: 'Blur',
    flash: 'Flash', glitch: 'Glitch', wipe: 'Wipe', circle: 'Lingkaran',
  };
  EF.prevClip = (project, L) => project.layers.find((q) => q !== L && q.track === L.track && q.type !== 'audio' && Math.abs(q.start + q.dur - L.start) < 1e-3);

  // What is on screen at t: plain layers and transition pairs, back to front.
  EF.renderList = function (project, t) {
    const out = [], skip = new Set();
    for (const L of project.layers) {
      if (!EF.isVisual(L) || !L.trans || !L.trans.type) continue;
      const A = EF.prevClip(project, L);
      if (!A) continue;
      const d = Math.min(L.trans.dur || 0.5, A.dur, L.dur);
      const t0 = L.start - d / 2;
      if (t < t0 || t >= t0 + d) continue;
      skip.add(A.id); skip.add(L.id);
      out.push({ pair: true, A, B: L, type: L.trans.type, p: (t - t0) / d, ltA: EF.clamp(t - A.start, 0, A.dur - 1e-3), ltB: EF.clamp(t - L.start, 0, L.dur), track: L.track, start: L.start });
    }
    for (const L of project.layers) {
      if (!EF.isVisual(L) || skip.has(L.id) || t < L.start || t >= L.start + L.dur - 1e-6) continue;
      out.push({ L, lt: t - L.start, track: L.track, start: L.start });
    }
    return out.sort((a, b) => a.track - b.track || a.start - b.start);
  };

  // Draws one layer at local time lt into ctx (full-frame canvas).
  function drawLayer(ctx, project, L, lt, opt) {
    const scale = opt.scale, W = ctx.canvas.width, H = ctx.canvas.height, fps = project.fps || 30;
    const src = opt.src(L, lt);
    const P = EF.propsAt(L, lt, project);
    const fx = (k) => L.effects.find((e) => e.type === k);
    const mb = opt.mbOverride === false ? null : fx('motionblur');
    const rgb = fx('rgbsplit'), gl = fx('glitch');
    const masked = hasMask(L);
    const pix = L.effects.filter((e) => PIXEL_FX.has(e.type));
    const needOff = mb || masked || (rgb && rgb.amount > 0) || (gl && gl.amount > 0) || pix.length;
    let target = ctx, off = null;
    if (L.bgBlur > 0 && src && src.img) drawBlurBg(ctx, L, src, W, H, scale, opt.alpha == null ? 1 : opt.alpha);
    if (needOff) { const s = scratch(W, H, 0); off = s[0]; target = s[1]; }
    target.setTransform(scale, 0, 0, scale, 0, 0);
    if (!needOff) {
      target.globalAlpha = EF.clamp(P.opacity, 0, 1) * (opt.alpha == null ? 1 : opt.alpha);
      target.globalCompositeOperation = L.blend || 'source-over';
    }
    if (mb) {
      // Progressive average of sub-frame samples: the classic motion-design motion blur.
      const n = Math.max(2, Math.round(mb.samples)), span = mb.shutter / fps;
      let moved = false;
      const P0 = EF.propsAt(L, Math.max(0, lt - span), project);
      for (const k of ['x', 'y', 'scale', 'rot']) if (Math.abs(P0[k] - P[k]) > (k === 'scale' ? 0.002 : 0.5)) moved = true;
      if (!moved) drawLayerAt(target, L, project, src, P, scale);
      else for (let i = 0; i < n; i++) {
        const Pi = EF.propsAt(L, Math.max(0, lt - span * (i / (n - 1))), project);
        target.globalAlpha = 1 / (i + 1);
        drawLayerAt(target, L, project, src, Pi, scale);
      }
      target.globalAlpha = 1;
    } else {
      drawLayerAt(target, L, project, src, P, scale);
    }
    if (masked) {
      target.setTransform(scale, 0, 0, scale, 0, 0);
      target.translate(P.x, P.y);
      target.rotate((P.rot * Math.PI) / 180);
      target.scale(P.scale * P.sx, P.scale * P.sy);
      drawMask(target, L, EF.layerBox(L, project, src, target) || [project.w, project.h], scale * P.scale);
      target.setTransform(1, 0, 0, 1, 0, 0);
    }
    if (needOff) {
      let comp = off;
      if (rgb && rgb.amount > 0) {
        const amt = rgb.amount * scale * (rgb.pulse ? 0.35 + 0.65 * Math.abs(noise(lt * 6, 9)) : 1);
        comp = rgbSplit(comp, W, H, amt, (rgb.angle * Math.PI) / 180);
      }
      if (gl && gl.amount > 0) comp = glitch(comp, W, H, gl.amount * scale, Math.round(gl.slices), Math.floor(lt * gl.freq));
      pix.forEach((e, i) => { comp = pixelFx(e, comp, W, H, scale, lt, P, 6 + (i % 2)); });
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.globalAlpha = EF.clamp(P.opacity, 0, 1) * (opt.alpha == null ? 1 : opt.alpha);
      ctx.globalCompositeOperation = L.blend || 'source-over';
      ctx.drawImage(comp, 0, 0);
    }
    ctx.globalAlpha = 1;
    ctx.globalCompositeOperation = 'source-over';
    const fl = fx('flash');
    if (fl) {
      const d = fl.end ? L.dur - lt : lt;
      if (d >= 0 && d < fl.dur) {
        ctx.setTransform(1, 0, 0, 1, 0, 0);
        ctx.globalAlpha = fl.power * Math.pow(1 - d / fl.dur, 2);
        ctx.fillStyle = '#fff'; ctx.fillRect(0, 0, W, H);
        ctx.globalAlpha = 1;
      }
    }
    const vg = fx('vignette');
    if (vg) {
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      const r = Math.hypot(W, H) / 2;
      const g = ctx.createRadialGradient(W / 2, H / 2, r * vg.size * 0.45, W / 2, H / 2, r * vg.size * 1.05);
      g.addColorStop(0, 'rgba(0,0,0,0)'); g.addColorStop(1, `rgba(0,0,0,${vg.amount})`);
      ctx.fillStyle = g; ctx.fillRect(0, 0, W, H);
    }
    ctx.setTransform(1, 0, 0, 1, 0, 0);
  }

  // CapCut-style canvas: a blurred, zoomed copy of the clip fills the frame behind it.
  function drawBlurBg(ctx, L, src, W, H, scale, alpha) {
    const r = srcRect(L, src.img), k = Math.max(W / r[2], H / r[3]) * 1.08;
    const w = r[2] * k, h = r[3] * k;
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.globalAlpha = alpha;
    ctx.filter = `blur(${Math.max(1, L.bgBlur * 60 * scale).toFixed(1)}px) brightness(.85)`;
    ctx.drawImage(src.img, r[0], r[1], r[2], r[3], (W - w) / 2, (H - h) / 2, w, h);
    ctx.filter = 'none';
    ctx.globalAlpha = 1;
  }

  // Sharpen (unsharp kernel) as an SVG filter the canvas can reference; one per strength step.
  function sharpUrl(amount) {
    const q = Math.round(EF.clamp(amount, 0, 2) * 10), id = 'ef-sharp-' + q;
    if (!document.getElementById(id)) {
      let svg = document.getElementById('ef-filters');
      if (!svg) {
        svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
        svg.id = 'ef-filters'; svg.setAttribute('width', '0'); svg.setAttribute('height', '0');
        svg.style.cssText = 'position:absolute;width:0;height:0;overflow:hidden';
        document.body.appendChild(svg);
      }
      const k = q / 10 * 0.5, c = 1 + 4 * k;
      svg.insertAdjacentHTML('beforeend', `<filter id="${id}" color-interpolation-filters="sRGB"><feConvolveMatrix order="3" preserveAlpha="true" kernelMatrix="0 ${-k} 0 ${-k} ${c} ${-k} 0 ${-k} 0"/></filter>`);
    }
    return `url(#${id})`;
  }

  let grainTile = null;
  function grainCanvas(seed) {
    if (!grainTile) {
      grainTile = [];
      for (let n = 0; n < 4; n++) {
        const c = document.createElement('canvas'); c.width = c.height = 256;
        const x = c.getContext('2d'), d = x.createImageData(256, 256);
        for (let i = 0; i < d.data.length; i += 4) { const v = hash(i * 0.37 + n * 911) * 255; d.data[i] = d.data[i + 1] = d.data[i + 2] = v; d.data[i + 3] = 255; }
        x.putImageData(d, 0, 0); grainTile.push(c);
      }
    }
    return grainTile[seed % 4];
  }

  const GRAD_MODES = ['source-over', 'overlay', 'screen', 'color'];
  // Paints `paint(x)` only where the layer has pixels, then blends it over the layer.
  function layerOnly(comp, W, H, idx, op, alpha, paint) {
    const [m, mx] = scratch(W, H, 8);
    paint(mx);
    mx.globalCompositeOperation = 'destination-in'; mx.drawImage(comp, 0, 0);
    const [o, ox] = scratch(W, H, idx);
    ox.drawImage(comp, 0, 0);
    ox.globalCompositeOperation = op; ox.globalAlpha = alpha; ox.drawImage(m, 0, 0);
    return o;
  }
  function pixelFx(e, comp, W, H, scale, lt, P, idx) {
    switch (e.type) {
      case 'gradient': {
        const a = (e.angle * Math.PI) / 180, r = Math.hypot(W, H) / 2, cx = W / 2, cy = H / 2;
        return layerOnly(comp, W, H, idx, GRAD_MODES[Math.round(e.mode) || 0], e.opacity, (x) => {
          const g = x.createLinearGradient(cx - Math.cos(a) * r, cy - Math.sin(a) * r, cx + Math.cos(a) * r, cy + Math.sin(a) * r);
          g.addColorStop(0, e.color || '#FF4D5E'); g.addColorStop(1, e.color2 || '#4D9BFF');
          x.fillStyle = g; x.fillRect(0, 0, W, H);
        });
      }
      case 'lightleak': {
        const t = lt * e.speed;
        return layerOnly(comp, W, H, idx, 'screen', e.amount, (x) => {
          [[e.color || '#FF9F45', 0], [e.color2 || '#FF4D5E', 2.1]].forEach(([col, ph]) => {
            const px = W * (0.5 + 0.6 * Math.sin(t + ph)), py = H * (0.5 + 0.5 * Math.cos(t * 0.8 + ph));
            const g = x.createRadialGradient(px, py, 0, px, py, Math.max(W, H) * 0.55);
            g.addColorStop(0, col); g.addColorStop(1, 'rgba(0,0,0,0)');
            x.globalCompositeOperation = 'lighter'; x.fillStyle = g; x.fillRect(0, 0, W, H);
          });
        });
      }
      case 'grain':
        return layerOnly(comp, W, H, idx, 'overlay', e.amount, (x) => {
          x.fillStyle = x.createPattern(grainCanvas(Math.floor(lt * 24)), 'repeat'); x.fillRect(0, 0, W, H);
        });
      case 'stroke': {
        const [t, tx] = scratch(W, H, 8);
        tx.drawImage(comp, 0, 0);
        tx.globalCompositeOperation = 'source-in'; tx.fillStyle = e.color || '#fff'; tx.fillRect(0, 0, W, H);
        const [o, ox] = scratch(W, H, idx), w = e.width * scale * P.scale, n = 16;
        for (let i = 0; i < n; i++) { const a = (i / n) * Math.PI * 2; ox.drawImage(t, Math.cos(a) * w, Math.sin(a) * w); }
        ox.drawImage(comp, 0, 0);
        return o;
      }
      case 'smooth': {
        // Soft-skin look: a blurred copy laid over the layer, lightening only, so texture softens
        // but dark details (eyes, brows, hair) keep their edges.
        const [o, ox] = scratch(W, H, idx);
        ox.drawImage(comp, 0, 0);
        ox.globalCompositeOperation = 'lighten'; ox.globalAlpha = e.amount;
        ox.filter = `blur(${(e.radius * scale * P.scale).toFixed(1)}px)`;
        ox.drawImage(comp, 0, 0);
        ox.filter = 'none'; ox.globalAlpha = 1;
        ox.globalCompositeOperation = 'destination-in'; ox.drawImage(comp, 0, 0);
        return o;
      }
      case 'pixelate': {
        const s = Math.max(1, e.size * scale), sw = Math.max(1, Math.round(W / s)), sh = Math.max(1, Math.round(H / s));
        const [t, tx] = scratch(sw, sh, 9);
        tx.imageSmoothingEnabled = true; tx.drawImage(comp, 0, 0, sw, sh);
        const [o, ox] = scratch(W, H, idx);
        ox.imageSmoothingEnabled = false; ox.drawImage(t, 0, 0, W, H); ox.imageSmoothingEnabled = true;
        return o;
      }
      case 'zoomblur': case 'dirblur': {
        const [o, ox] = scratch(W, H, idx), n = Math.max(2, Math.round(e.samples));
        const cx = P.x * scale, cy = P.y * scale, a = ((e.angle || 0) * Math.PI) / 180;
        for (let i = 0; i < n; i++) {
          const u = i / (n - 1);
          ox.globalAlpha = 1 / (i + 1);
          if (e.type === 'zoomblur') { const k = 1 + e.amount * u; ox.setTransform(k, 0, 0, k, cx - cx * k, cy - cy * k); }
          else { const d = (u - 0.5) * e.amount * scale; ox.setTransform(1, 0, 0, 1, Math.cos(a) * d, Math.sin(a) * d); }
          ox.drawImage(comp, 0, 0);
        }
        ox.setTransform(1, 0, 0, 1, 0, 0); ox.globalAlpha = 1;
        return o;
      }
      case 'mirror': {
        const [o, ox] = scratch(W, H, idx), m = Math.round(e.mode) || 0;
        const half = (sx, sy) => { ox.save(); ox.translate(sx < 0 ? W : 0, sy < 0 ? H : 0); ox.scale(sx, sy); ox.drawImage(comp, 0, 0, m === 1 ? W : W / 2, m === 0 ? H : H / 2, 0, 0, m === 1 ? W : W / 2, m === 0 ? H : H / 2); ox.restore(); };
        half(1, 1);
        if (m === 0) half(-1, 1);
        else if (m === 1) half(1, -1);
        else { half(-1, 1); half(1, -1); half(-1, -1); }
        return o;
      }
      case 'vhs': {
        const shifted = e.shift > 0 ? rgbSplit(comp, W, H, e.shift * scale, 0) : comp;
        const [o, ox] = scratch(W, H, idx);
        ox.drawImage(shifted, 0, 0);
        const step = Math.max(2, e.lines * 2 * scale), off = (lt * 40 * scale) % step;
        ox.globalCompositeOperation = 'source-atop'; ox.fillStyle = `rgba(0,0,0,${e.amount})`;
        for (let y = -step + off; y < H; y += step) ox.fillRect(0, y, W, step / 2);
        return o;
      }
    }
    return comp;
  }

  function rgbSplit(comp, W, H, amt, a) {
    const dx = Math.cos(a) * amt, dy = Math.sin(a) * amt;
    const [c2, x2] = scratch(W, H, 1);
    const chan = (color, ox, oy, op) => {
      const [c3, x3] = scratch(W, H, 2);
      x3.drawImage(comp, 0, 0);
      x3.globalCompositeOperation = 'multiply'; x3.fillStyle = color; x3.fillRect(0, 0, W, H);
      x3.globalCompositeOperation = 'destination-in'; x3.drawImage(comp, 0, 0);
      x2.globalCompositeOperation = op; x2.drawImage(c3, ox, oy);
    };
    chan('#ff0000', -dx, -dy, 'source-over');
    chan('#00ff00', 0, 0, 'lighter');
    chan('#0000ff', dx, dy, 'lighter');
    return c2;
  }
  function glitch(comp, W, H, amount, n, step) {
    const [c4, x4] = scratch(W, H, 3);
    const hs = H / n;
    for (let i = 0; i < n; i++) {
      const r = hash(i * 7.3 + step * 13.1);
      const sh = r > 0.55 ? (hash(i + step * 3.7) * 2 - 1) * amount : 0;
      x4.drawImage(comp, 0, i * hs, W, hs + 1, sh, i * hs, W, hs + 1);
    }
    return c4;
  }

  function drawTransition(ctx, project, it, opt) {
    const W = ctx.canvas.width, H = ctx.canvas.height, p = it.p;
    const e = 0.5 - 0.5 * Math.cos(Math.PI * p); // eased progress
    const [ca, xa] = scratch(W, H, 4), [cb, xb] = scratch(W, H, 5);
    drawLayer(xa, project, it.A, it.ltA, opt);
    drawLayer(xb, project, it.B, it.ltB, opt);
    const put = (c, alpha, tx, ty, sc, rot, filt) => {
      ctx.save();
      ctx.globalAlpha = alpha;
      ctx.filter = filt || 'none';
      ctx.translate(W / 2 + tx, H / 2 + ty);
      if (rot) ctx.rotate(rot);
      ctx.scale(sc, sc);
      ctx.drawImage(c, -W / 2, -H / 2);
      ctx.restore();
    };
    switch (it.type) {
      case 'slide': put(ca, 1, 0, 0, 1); put(cb, 1, (1 - e) * W, 0, 1); break;
      case 'push': put(ca, 1, -e * W, 0, 1); put(cb, 1, (1 - e) * W, 0, 1); break;
      case 'zoom': put(ca, 1 - e, 0, 0, 1 + e * 0.8); put(cb, e, 0, 0, 0.6 + 0.4 * e); break;
      case 'spin': put(ca, 1 - e, 0, 0, 1 + e * 0.3, e * Math.PI); put(cb, e, 0, 0, 1.3 - 0.3 * e, (e - 1) * Math.PI); break;
      case 'blur': {
        const b = Math.sin(Math.PI * p) * 40 * opt.scale;
        put(ca, 1, 0, 0, 1, 0, `blur(${b.toFixed(1)}px)`); put(cb, e, 0, 0, 1, 0, `blur(${b.toFixed(1)}px)`); break;
      }
      case 'flash': {
        put(p < 0.5 ? ca : cb, 1, 0, 0, 1);
        ctx.globalAlpha = Math.sin(Math.PI * p);
        ctx.fillStyle = '#fff'; ctx.fillRect(0, 0, W, H); ctx.globalAlpha = 1; break;
      }
      case 'glitch': {
        const amt = Math.sin(Math.PI * p) * 50 * opt.scale;
        let c = p < 0.5 ? ca : cb;
        if (amt > 0.5) { c = rgbSplit(c, W, H, amt * 0.6, 0); c = glitch(c, W, H, amt * 2, 12, Math.floor(p * 12)); }
        put(c, 1, 0, 0, 1); break;
      }
      case 'wipe': {
        put(ca, 1, 0, 0, 1);
        ctx.save(); ctx.beginPath(); ctx.rect(0, 0, W * e, H); ctx.clip(); put(cb, 1, 0, 0, 1); ctx.restore(); break;
      }
      case 'circle': {
        put(ca, 1, 0, 0, 1);
        ctx.save(); ctx.beginPath(); ctx.arc(W / 2, H / 2, Math.hypot(W, H) / 2 * e, 0, Math.PI * 2); ctx.clip(); put(cb, 1, 0, 0, 1); ctx.restore(); break;
      }
      default: put(ca, 1, 0, 0, 1); put(cb, e, 0, 0, 1);
    }
  }

  // Render the whole frame at time t into ctx whose canvas is project.w*scale wide.
  EF.render = function (ctx, project, t, opt) {
    EF.renderNo = (EF.renderNo || 0) + 1;
    const W = ctx.canvas.width, H = ctx.canvas.height;
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.globalAlpha = 1; ctx.globalCompositeOperation = 'source-over'; ctx.filter = 'none';
    ctx.fillStyle = project.bg || '#000';
    ctx.fillRect(0, 0, W, H);
    for (const it of EF.renderList(project, t)) {
      if (it.pair) drawTransition(ctx, project, it, opt);
      else drawLayer(ctx, project, it.L, it.lt, opt);
    }
    ctx.setTransform(1, 0, 0, 1, 0, 0);
  };

  // Beat detection on an audio envelope (peaks at `rate` Hz): spectral-flux style onsets.
  EF.detectBeats = function (a) {
    if (!a || !a.peaks || a.peaks.length < 8) return [];
    const p = a.peaks, n = p.length, flux = new Float32Array(n);
    for (let i = 1; i < n; i++) flux[i] = Math.max(0, p[i] - p[i - 1]);
    const out = [], minGap = Math.round(a.rate * 0.28), win = Math.round(a.rate * 0.6);
    let last = -minGap;
    for (let i = 1; i < n - 1; i++) {
      let s = 0, c = 0;
      for (let j = Math.max(0, i - win); j < Math.min(n, i + win); j++) { s += flux[j]; c++; }
      const thr = (s / c) * 1.6 + 0.02;
      if (flux[i] > thr && flux[i] >= flux[i - 1] && flux[i] >= flux[i + 1] && i - last >= minGap) { out.push(i / a.rate); last = i; }
    }
    return out;
  };

  // ---------- Animation presets (applied to one layer) ----------
  // Each returns keyframes relative to the window [0, d] (in) or [dur-d, dur] (out).
  EF.ANIMS = {
    in: {
      fade: { name: 'Fade', k: (L) => ({ opacity: [[0, 0], [1, L.opacity]] }), e: 'out' },
      zoomin: { name: 'Zoom In', k: (L) => ({ scale: [[0, L.scale * 0.6], [1, L.scale]], opacity: [[0, 0], [0.4, L.opacity]] }), e: 'smooth' },
      zoomout: { name: 'Zoom Out', k: (L) => ({ scale: [[0, L.scale * 1.6], [1, L.scale]] }), e: 'snap' },
      pop: { name: 'Pop', k: (L) => ({ scale: [[0, 0], [1, L.scale]] }), e: 'back' },
      slidel: { name: 'Geser Kiri', k: (L, p) => ({ x: [[0, L.x + p.w], [1, L.x]] }), e: 'snap' },
      slider: { name: 'Geser Kanan', k: (L, p) => ({ x: [[0, L.x - p.w], [1, L.x]] }), e: 'snap' },
      slideu: { name: 'Geser Atas', k: (L, p) => ({ y: [[0, L.y + p.h], [1, L.y]] }), e: 'snap' },
      slided: { name: 'Jatuh', k: (L, p) => ({ y: [[0, L.y - p.h * 0.6], [1, L.y]], rot: [[0, L.rot - 12], [1, L.rot]] }), e: 'back' },
      spin: { name: 'Spin', k: (L) => ({ rot: [[0, L.rot - 180], [1, L.rot]], scale: [[0, L.scale * 0.3], [1, L.scale]] }), e: 'snap' },
      blurin: { name: 'Blur In', k: (L) => ({ blur: [[0, 40], [1, 0]], opacity: [[0, 0], [0.6, L.opacity]] }), e: 'out' },
      punch: { name: 'Velocity', k: (L) => ({ scale: [[0, L.scale * 1.45], [1, L.scale]] }), e: 'punch', fx: ['motionblur'] },
      swing: { name: 'Swing', k: (L) => ({ rot: [[0, L.rot + 25], [0.5, L.rot - 8], [1, L.rot]] }), e: 'smooth' },
    },
    out: {
      fade: { name: 'Fade', k: (L) => ({ opacity: [[0, L.opacity], [1, 0]] }), e: 'in' },
      zoomin: { name: 'Zoom In', k: (L) => ({ scale: [[0, L.scale], [1, L.scale * 1.7]], opacity: [[0.5, L.opacity], [1, 0]] }), e: 'in' },
      zoomout: { name: 'Zoom Out', k: (L) => ({ scale: [[0, L.scale], [1, 0]] }), e: 'anticip' },
      slidel: { name: 'Geser Kiri', k: (L, p) => ({ x: [[0, L.x], [1, L.x - p.w]] }), e: 'snap' },
      slider: { name: 'Geser Kanan', k: (L, p) => ({ x: [[0, L.x], [1, L.x + p.w]] }), e: 'snap' },
      slideu: { name: 'Geser Atas', k: (L, p) => ({ y: [[0, L.y], [1, L.y - p.h]] }), e: 'snap' },
      spin: { name: 'Spin', k: (L) => ({ rot: [[0, L.rot], [1, L.rot + 180]], scale: [[0, L.scale], [1, 0]] }), e: 'in' },
      blurout: { name: 'Blur Out', k: (L) => ({ blur: [[0, 0], [1, 40]], opacity: [[0.4, L.opacity], [1, 0]] }), e: 'in' },
      punch: { name: 'Velocity', k: (L) => ({ scale: [[0, L.scale], [1, L.scale * 1.5]] }), e: 'snap', fx: ['motionblur'] },
    },
  };

  EF.applyAnim = function (L, project, dir, id, d) {
    const A = EF.ANIMS[dir][id];
    d = Math.min(d, L.dur);
    const t0 = dir === 'in' ? 0 : L.dur - d;
    // Base values = what the layer looks like outside the animation window.
    const base = EF.clone(L);
    for (const p of EF.ANIM_PROPS) base[p] = EF.valueAt(L, p, dir === 'in' ? d : t0);
    const keys = A.k(base, project);
    for (const p in keys) {
      const k = (L.kf[p] = (L.kf[p] || []).filter((q) => q.t < t0 - 1e-3 || q.t > t0 + d + 1e-3));
      for (const [u, v] of keys[p]) k.push({ t: t0 + u * d, v, ease: EF.EASES[A.e].c });
      k.sort((a, b) => a.t - b.t);
    }
    for (const f of A.fx || []) if (!L.effects.some((e) => e.type === f)) L.effects.push(EF.newEffect(f));
  };
})();
