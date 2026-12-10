// .preset files and templates.
// A .preset is a JSON project where some image/video layers are "slots": when someone
// uses the template, their photos fill the slots and keep all keyframes and effects.
(function () {
  const EF = (window.EF = window.EF || {});
  const FORMAT = 'editfly.preset';
  const MAX_BYTES = 300 * 1024 * 1024;
  const OK_MIME = /^(image|video|audio)\//;

  function b64(u8) {
    let s = '';
    for (let i = 0; i < u8.length; i += 0x8000) s += String.fromCharCode.apply(null, u8.subarray(i, i + 0x8000));
    return btoa(s);
  }
  function unb64(s) {
    const bin = atob(s), u8 = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) u8[i] = bin.charCodeAt(i);
    return u8;
  }

  const num = (v, d, lo = -1e6, hi = 1e6) => (typeof v === 'number' && isFinite(v) ? EF.clamp(v, lo, hi) : d);
  const str = (v, d, max = 2000) => (typeof v === 'string' ? v.slice(0, max) : d);

  // Rebuilds a layer from untrusted input, keeping only known fields with sane values.
  function cleanLayer(src, p) {
    const type = ['image', 'video', 'text', 'shape', 'audio'].includes(src.type) ? src.type : null;
    if (!type) return null;
    const L = EF.newLayer(p, type);
    L.name = str(src.name, L.name, 80);
    L.track = Math.round(num(src.track, 0, 0, 200));
    L.start = num(src.start, 0, 0, 3600);
    L.dur = num(src.dur, 3, 0.05, 3600);
    L.trimIn = num(src.trimIn, 0, 0, 36000);
    for (const k of ['x', 'y']) L[k] = num(src[k], L[k]);
    L.scale = num(src.scale, 1, -100, 100);
    L.rot = num(src.rot, 0);
    L.opacity = num(src.opacity, 1, 0, 1);
    L.blur = num(src.blur, 0, 0, 500);
    L.volume = num(src.volume, 1, 0, 2);
    L.radius = num(src.radius, 0, 0, 5000);
    L.fit = src.fit === 'contain' ? 'contain' : 'cover';
    L.blend = str(src.blend, 'source-over', 30);
    L.slot = !!src.slot && (type === 'image' || type === 'video');
    L.slotLabel = str(src.slotLabel, '', 40);
    L.mediaId = L.slot ? null : str(src.mediaId, null, 64);
    // Clip tools: flip, crop, chroma key, blurred canvas, freeze/reverse, audio fades.
    L.flipX = !!src.flipX; L.flipY = !!src.flipY;
    if (src.crop && typeof src.crop === 'object') L.crop = { l: num(src.crop.l, 0, 0, 0.95), t: num(src.crop.t, 0, 0, 0.95), r: num(src.crop.r, 0, 0, 0.95), b: num(src.crop.b, 0, 0, 0.95) };
    if (src.chroma && typeof src.chroma === 'object') L.chroma = { color: /^#[0-9a-f]{6}$/i.test(src.chroma.color) ? src.chroma.color : '#00FF00', sim: num(src.chroma.sim, 0.28, 0, 1), smooth: num(src.chroma.smooth, 0.12, 0, 1), spill: num(src.chroma.spill, 0.5, 0, 1) };
    L.bgBlur = num(src.bgBlur, 0, 0, 1);
    if (src.removeBg && typeof src.removeBg === 'object') L.removeBg = { th: num(src.removeBg.th, 0.5, 0.05, 0.95), soft: num(src.removeBg.soft, 0.3, 0.02, 1) };
    if (src.reframe === true) L.reframe = true;
    if (src.faceBlur && typeof src.faceBlur === 'object') L.faceBlur = { mode: src.faceBlur.mode === 'mosaic' ? 'mosaic' : 'blur', amount: num(src.faceBlur.amount, 0.6, 0.1, 1) };
    if (type === 'video' && src.freeze != null) L.freeze = num(src.freeze, 0, 0, 36000);
    L.reverse = !!src.reverse && (type === 'video' || type === 'audio');
    L.fadeIn = num(src.fadeIn, 0, 0, 60); L.fadeOut = num(src.fadeOut, 0, 0, 60);
    if (src.kf && typeof src.kf === 'object') {
      for (const prop of EF.ANIM_PROPS) {
        const arr = src.kf[prop];
        if (!Array.isArray(arr)) continue;
        L.kf[prop] = arr.slice(0, 2000).map((q) => ({
          t: num(q && q.t, 0, 0, 3600), v: num(q && q.v, 0),
          ease: Array.isArray(q && q.ease) && q.ease.length === 4 ? q.ease.map((x) => num(x, 0, -5, 5)) : EF.EASES.smooth.c,
        })).sort((a, b) => a.t - b.t);
        if (!L.kf[prop].length) delete L.kf[prop];
      }
    }
    if (Array.isArray(src.effects)) {
      for (const e of src.effects.slice(0, 30)) {
        if (!e || !EF.EFFECTS[e.type]) continue;
        const ne = EF.newEffect(e.type);
        for (const k in EF.EFFECTS[e.type].params) {
          const [, lo, hi] = EF.EFFECTS[e.type].params[k];
          ne[k] = num(e[k], ne[k], lo, hi);
        }
        if (e.color) ne.color = str(e.color, ne.color, 30);
        if (e.color2) ne.color2 = str(e.color2, ne.color2, 30);
        L.effects.push(ne);
      }
    }
    L.speed = num(src.speed, 1, 0.1, 100);
    if (Array.isArray(src.curve)) L.curve = src.curve.slice(0, 64).map((q) => [num(q && q[0], 0, 0, 1), num(q && q[1], 1, 0.05, 100)]);
    if (src.mask && EF.MASKS[src.mask.type]) {
      const m = src.mask;
      L.mask = { type: m.type, x: num(m.x, 0), y: num(m.y, 0), w: num(m.w, 0, 0, 1e5), h: num(m.h, 0, 0, 1e5), rot: num(m.rot, 0), feather: num(m.feather, 0, 0, 500), round: num(m.round, 0, 0, 1e5), invert: !!m.invert };
    }
    if (src.trans && EF.TRANSITIONS[src.trans.type]) L.trans = { type: src.trans.type, dur: num(src.trans.dur, 0.5, 0.1, 3) };
    if (src.filter) L.filter = { name: EF.FILTERS[src.filter.name] ? src.filter.name : 'none', amount: num(src.filter.amount, 1, 0, 1) };
    if (src.adjust) for (const k in L.adjust) L.adjust[k] = num(src.adjust[k], 0, -1, 1);
    if (type === 'text') {
      L.text = str(src.text, L.text, 2000);
      L.font = str(src.font, 'Inter', 60);
      L.weight = Math.round(num(src.weight, 700, 100, 900));
      L.size = num(src.size, 100, 4, 2000);
      L.color = str(src.color, '#FFFFFF', 30);
      L.align = ['left', 'center', 'right'].includes(src.align) ? src.align : 'center';
      L.stroke = num(src.stroke, 0, 0, 200);
      L.strokeColor = str(src.strokeColor, '#000000', 30);
      L.shadow = num(src.shadow, 0, 0, 1);
      L.bg = str(src.bg, '', 30);
      L.letter = num(src.letter, 0, -50, 200);
      L.lineH = num(src.lineH, 1.15, 0.5, 4);
    }
    if (type === 'shape') {
      L.shape = ['rect', 'circle'].includes(src.shape) ? src.shape : 'rect';
      L.w = num(src.w, 600, 1, 20000); L.h = num(src.h, 600, 1, 20000);
      L.fill = str(src.fill, '#C8FF2E', 30);
    }
    return L;
  }

  function cleanProject(src) {
    const ratio = EF.RATIOS[src.ratio] ? src.ratio : '9:16';
    const p = EF.newProject(ratio);
    if (src.ratio === 'orig') p.ratio = 'orig'; // exact shape of the source clip; w/h below carry it
    p.name = str(src.name, p.name, 80);
    p.w = Math.round(num(src.w, p.w, 16, 8192));
    p.h = Math.round(num(src.h, p.h, 16, 8192));
    p.fps = [24, 25, 30, 50, 60].includes(src.fps) ? src.fps : 30;
    p.bg = str(src.bg, '#000000', 30);
    p.magnetic = !!src.magnetic;
    p.layers = (Array.isArray(src.layers) ? src.layers : []).slice(0, 500).map((l) => cleanLayer(l, p)).filter(Boolean);
    return p;
  }

  EF.preset = {
    // Builds a .preset object from a project. slotIds: layers to turn into slots.
    async fromProject(project, { slotIds, includeMedia = true, name, desc }) {
      const p = EF.clone(project);
      const media = {};
      let i = 0;
      const slots = p.layers.filter((L) => slotIds.has(L.id)).sort((a, b) => a.start - b.start || a.track - b.track);
      slots.forEach((L) => { L.slot = true; L.slotLabel = 'Foto ' + (++i); L.mediaId = null; });
      for (const L of p.layers) {
        if (!L.mediaId) continue;
        if (!includeMedia) { L.mediaId = null; continue; }
        if (!media[L.mediaId]) {
          const rec = await EF.store.get('media', L.mediaId);
          if (rec) media[L.mediaId] = { mime: rec.type || 'application/octet-stream', name: rec.name || '', data: b64(new Uint8Array(await rec.blob.arrayBuffer())) };
        }
      }
      delete p.id; delete p.thumb;
      return {
        format: FORMAT, version: 1, app: 'EditFly',
        name: name || project.name, desc: desc || '', slots: slots.length,
        created: new Date().toISOString(), cover: project.thumb || '',
        project: p, media,
      };
    },
    toBytes: (obj) => new TextEncoder().encode(JSON.stringify(obj)),
    // Parses an untrusted .preset file. Throws a readable error when invalid.
    async parse(file) {
      if (file.size > MAX_BYTES) throw new Error('File terlalu besar (maks 300 MB)');
      let obj;
      try { obj = JSON.parse(await file.text()); } catch (e) { throw new Error('Bukan file .preset yang valid'); }
      if (!obj || obj.format !== FORMAT) throw new Error('Format tidak dikenal. Pilih file .preset dari EditFly.');
      if (typeof obj.version !== 'number' || obj.version > 1) throw new Error('Preset dibuat versi EditFly yang lebih baru. Perbarui aplikasi.');
      if (!obj.project || !Array.isArray(obj.project.layers)) throw new Error('Isi preset rusak');
      return obj;
    },
    // Stores a parsed preset (and its embedded media) so it shows up under Template.
    async install(obj) {
      const p = cleanProject(obj.project);
      const idMap = {};
      const media = obj.media && typeof obj.media === 'object' ? obj.media : {};
      for (const oldId in media) {
        const m = media[oldId];
        if (!m || typeof m.data !== 'string' || !OK_MIME.test(m.mime || '')) continue;
        idMap[oldId] = await EF.store.addMedia(new Blob([unb64(m.data)], { type: m.mime }), str(m.name, '', 120));
      }
      for (const L of p.layers) if (L.mediaId) L.mediaId = idMap[L.mediaId] || null;
      const slots = p.layers.filter((L) => L.slot).length;
      const rec = {
        id: EF.uid(), name: str(obj.name, 'Preset', 80), desc: str(obj.desc, '', 300),
        slots, cover: /^data:image\/(jpeg|png|webp);base64,/.test(obj.cover || '') ? obj.cover.slice(0, 400000) : '',
        project: p, created: Date.now(), imported: true,
      };
      await EF.store.put('presets', rec);
      return rec;
    },
    // Creates a new project from a template, filling slots with the given media ids (cycled).
    instantiate(tpl, mediaIds, kinds) {
      const p = EF.clone(tpl.project);
      p.id = EF.uid(); p.created = p.updated = Date.now(); p.thumb = '';
      p.name = tpl.name;
      p.fromTemplate = tpl.name;
      const slots = p.layers.filter((L) => L.slot).sort((a, b) => a.start - b.start || a.track - b.track);
      slots.forEach((L, i) => {
        if (!mediaIds.length) return;
        const k = i % mediaIds.length;
        L.mediaId = mediaIds[k];
        L.type = kinds[k] === 'video' ? 'video' : 'image';
        L.trimIn = 0;
      });
      for (const L of p.layers) L.id = EF.uid();
      return p;
    },
    slotsOf: (p) => p.layers.filter((L) => L.slot).sort((a, b) => a.start - b.start || a.track - b.track),
  };

  // ---------- Built-in templates ----------
  const W = 1080, H = 1920, CX = W / 2, CY = H / 2;
  const E = EF.EASES;
  function base(name, extra) {
    const p = EF.newProject('9:16');
    p.name = name; p.magnetic = false;
    return Object.assign(p, extra || {});
  }
  function slot(p, i, start, dur, extra) {
    const L = EF.newLayer(p, 'image', { slot: true, slotLabel: 'Foto ' + (i + 1), mediaId: null, start, dur, name: 'Foto ' + (i + 1) });
    return Object.assign(L, extra || {});
  }
  const key = (t, v, e) => ({ t, v, ease: (E[e] || E.smooth).c });
  const fx = (type, o) => Object.assign(EF.newEffect(type), o || {});

  function velocityPop() {
    const p = base('Velocity Pop'), d = 0.6;
    for (let i = 0; i < 6; i++) {
      const L = slot(p, i, i * d, d);
      L.kf.scale = [key(0, 1.45, 'punch'), key(0.32, 1.0, 'linear'), key(d, 1.07, 'linear')];
      L.kf.rot = [key(0, i % 2 ? 6 : -6, 'punch'), key(0.32, 0, 'linear')];
      L.effects = [fx('motionblur', { samples: 8, shutter: 0.8 }), fx('flash', { dur: 0.16, power: 0.85 }), fx('shake', { amount: 16, freq: 18, rot: 1.5, fade: 1 })];
      L.filter = { name: 'vivid', amount: 0.7 };
      p.layers.push(L);
    }
    return p;
  }

  function smoothSlide() {
    const p = base('Smooth Slide'), d = 1.4, ov = 0.4;
    for (let i = 0; i < 5; i++) {
      const s = i * (d - ov);
      const L = slot(p, i, s, d, { track: i % 2 });
      L.kf.x = i === 0 ? [key(0, CX, 'linear')] : [key(0, CX + W * 1.05, 'snap'), key(ov, CX, 'linear')];
      L.kf.scale = [key(0, 1.12, 'out'), key(d, 1.0, 'linear')];
      L.effects = [fx('motionblur', { samples: 10, shutter: 0.9 }), fx('shadow', { blur: 60, dist: 0, alpha: 0.7 })];
      p.layers.push(L);
    }
    const T = EF.newLayer(p, 'text', { text: 'Our Summer', font: 'Montserrat', weight: 800, size: 120, track: 5, start: 0.2, dur: 2.4, y: H * 0.78, letter: 2 });
    T.kf.opacity = [key(0, 0, 'out'), key(0.5, 1, 'linear'), key(1.9, 1, 'in'), key(2.4, 0, 'linear')];
    T.kf.y = [key(0, H * 0.8, 'out'), key(0.6, H * 0.78, 'linear')];
    T.kf.blur = [key(0, 30, 'out'), key(0.5, 0, 'linear')];
    p.layers.push(T);
    return p;
  }

  function glitchBeat() {
    const p = base('Glitch Beat'), d = 0.5;
    for (let i = 0; i < 6; i++) {
      const L = slot(p, i, i * d, d);
      L.kf.scale = [key(0, 1.3, 'punch'), key(0.25, 1.0, 'linear')];
      L.effects = [fx('rgbsplit', { amount: 22, angle: i * 40, pulse: 1 }), fx('glitch', { amount: 70, slices: 10, freq: 14 }), fx('flash', { dur: 0.1, power: 0.6 })];
      L.filter = { name: i % 2 ? 'neon' : 'moody', amount: 0.6 };
      p.layers.push(L);
    }
    return p;
  }

  function cinematic() {
    const p = base('Cinematic'), d = 2.8, ov = 0.7;
    const n = 4;
    for (let i = 0; i < n; i++) {
      const s = i * (d - ov);
      const L = slot(p, i, s, d, { track: i % 2 });
      L.kf.scale = [key(0, 1.0, 'linear'), key(d, 1.16, 'linear')];
      L.kf.x = [key(0, CX + (i % 2 ? -30 : 30), 'linear'), key(d, CX + (i % 2 ? 30 : -30), 'linear')];
      if (i > 0) L.kf.opacity = [key(0, 0, 'inout'), key(ov, 1, 'linear')];
      L.filter = { name: 'teal', amount: 0.75 };
      L.effects = [fx('vignette', { amount: 0.6, size: 0.8 })];
      p.layers.push(L);
    }
    const total = (n - 1) * (d - ov) + d;
    for (const y of [130, H - 130]) p.layers.push(EF.newLayer(p, 'shape', { name: 'Letterbox', shape: 'rect', w: W, h: 260, y, fill: '#000000', track: 6, start: 0, dur: total }));
    const T = EF.newLayer(p, 'text', { text: 'CHAPTER ONE', font: 'Playfair Display', weight: 700, size: 86, letter: 18, track: 7, start: 0.4, dur: 2.6, y: CY });
    T.kf.opacity = [key(0, 0, 'inout'), key(0.8, 1, 'linear'), key(2.0, 1, 'inout'), key(2.6, 0, 'linear')];
    T.kf.scale = [key(0, 1.08, 'out'), key(2.6, 1.0, 'linear')];
    p.layers.push(T);
    return p;
  }

  function spinZoom() {
    const p = base('Spin Zoom'), d = 0.9, ov = 0.2;
    for (let i = 0; i < 5; i++) {
      const s = i * (d - ov);
      const L = slot(p, i, s, d, { track: i % 2 });
      L.kf.rot = [key(0, i % 2 ? 28 : -28, 'back'), key(0.45, 0, 'linear')];
      L.kf.scale = [key(0, 0.35, 'back'), key(0.45, 1.0, 'linear'), key(d - 0.2, 1.0, 'in'), key(d, 1.6, 'linear')];
      L.kf.opacity = [key(d - 0.2, 1, 'in'), key(d, 0, 'linear')];
      L.effects = [fx('motionblur', { samples: 10, shutter: 1.0 })];
      p.layers.push(L);
    }
    p.bg = '#0F0F11';
    return p;
  }

  function polaroid() {
    const p = base('Polaroid Stack', { bg: '#E9E2D4' });
    const total = 5.2, rots = [-8, 6, -3, 9], offs = [[-40, -60], [50, 20], [-20, 60], [30, -10]];
    for (let i = 0; i < 4; i++) {
      const s = i * 1.0;
      const L = slot(p, i, s, total - s, { track: i, scale: 0.62, x: CX + offs[i][0], y: CY + offs[i][1] - 80, rot: rots[i] });
      L.kf.y = [key(0, -H * 0.5, 'back'), key(0.6, L.y, 'linear')];
      L.kf.rot = [key(0, rots[i] * -3, 'back'), key(0.6, rots[i], 'linear')];
      L.effects = [fx('border', { width: 34, color: '#FFFFFF' }), fx('shadow', { blur: 50, dist: 24, alpha: 0.35 }), fx('motionblur', { samples: 6, shutter: 0.6 })];
      L.filter = { name: 'vintage', amount: 0.5 };
      p.layers.push(L);
    }
    const T = EF.newLayer(p, 'text', { text: 'memories', font: 'Pacifico', weight: 400, size: 130, color: '#1D1B18', shadow: 0, track: 9, start: 3.8, dur: total - 3.8, y: H * 0.86 });
    T.kf.opacity = [key(0, 0, 'out'), key(0.5, 1, 'linear')];
    T.kf.y = [key(0, H * 0.89, 'out'), key(0.6, H * 0.86, 'linear')];
    p.layers.push(T);
    return p;
  }

  EF.BUILTIN_TEMPLATES = [
    ['velocity', 'Velocity Pop', 'Zoom punch + motion blur + flash di tiap ketukan. Cocok buat lagu cepat.', velocityPop],
    ['slide', 'Smooth Slide', 'Foto masuk bergeser mulus dengan motion blur dan judul.', smoothSlide],
    ['glitch', 'Glitch Beat', 'RGB split dan glitch berdenyut ala edit TikTok.', glitchBeat],
    ['cine', 'Cinematic', 'Ken Burns pelan, crossfade, letterbox dan judul film.', cinematic],
    ['spin', 'Spin Zoom', 'Masuk berputar dengan overshoot, keluar zoom blur.', spinZoom],
    ['polaroid', 'Polaroid Stack', 'Foto berjatuhan jadi tumpukan polaroid.', polaroid],
  ].map(([id, name, desc, fn]) => {
    const project = fn();
    return { id: 'builtin-' + id, name, desc, project, slots: project.layers.filter((L) => L.slot).length, builtin: true };
  });

  // Colourful demo pictures so template previews show the motion without user photos.
  const demoCache = [];
  const DEMO = [['#FF6B6B', '#FFD93D'], ['#4D96FF', '#6BCB77'], ['#C8FF2E', '#00C2A8'], ['#B983FF', '#FF7AC6'], ['#FF9F45', '#F94892'], ['#2EC4B6', '#3A86FF']];
  EF.demoSource = function (i) {
    i = i % DEMO.length;
    if (!demoCache[i]) {
      const c = document.createElement('canvas');
      c.width = 540; c.height = 960;
      const x = c.getContext('2d');
      const g = x.createLinearGradient(0, 0, 540, 960);
      g.addColorStop(0, DEMO[i][0]); g.addColorStop(1, DEMO[i][1]);
      x.fillStyle = g; x.fillRect(0, 0, 540, 960);
      x.fillStyle = 'rgba(255,255,255,.22)';
      x.beginPath(); x.arc(380, 300, 170, 0, Math.PI * 2); x.fill();
      x.fillStyle = 'rgba(0,0,0,.18)';
      x.beginPath(); x.moveTo(0, 960); x.lineTo(220, 560); x.lineTo(380, 760); x.lineTo(470, 640); x.lineTo(540, 720); x.lineTo(540, 960); x.fill();
      x.fillStyle = 'rgba(255,255,255,.9)';
      x.font = '800 64px Inter, sans-serif'; x.textAlign = 'center';
      x.fillText(String(i + 1), 270, 900);
      demoCache[i] = { img: c, w: 540, h: 960 };
    }
    return demoCache[i];
  };
})();
