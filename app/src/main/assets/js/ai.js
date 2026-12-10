// On-device AI shared by background removal and the face tools. MediaPipe Tasks (Apache-2.0), loaded on
// first use, offline. Every model tries the phone's GPU (WebGL2) first and falls back to the CPU.
(function () {
  const EF = (window.EF = window.EF || {});
  const BASE = 'js/vendor/mediapipe/';
  let filesP = null, ts = 0;

  function loadScript(src) {
    return new Promise((res, rej) => {
      if (window.Vision) return res();
      const s = document.createElement('script');
      s.src = src; s.onload = res; s.onerror = () => rej(new Error('load ' + src));
      document.head.appendChild(s);
    });
  }

  const ai = (EF.ai = {
    BASE,
    delegate: null, // 'GPU' or 'CPU', once a model has loaded
    files() {
      if (!filesP) filesP = loadScript(BASE + 'vision_bundle.js').then(() => Vision.FilesetResolver.forVisionTasks(BASE + 'wasm'));
      return filesP;
    },
    async create(task, opts) {
      const files = await ai.files();
      let err;
      for (const d of ai.delegate === 'CPU' ? ['CPU'] : ['GPU', 'CPU']) {
        try {
          const t = await Vision[task].createFromOptions(files, { ...opts, baseOptions: { ...opts.baseOptions, delegate: d } });
          if (!ai.delegate || d === 'CPU') ai.delegate = d;
          return t;
        } catch (e) { err = e; console.warn('AI ' + task + ' on ' + d + ' failed', e); }
      }
      throw err;
    },
    // Timestamps must only grow for each model in VIDEO mode.
    ts: () => (ts += 33),
  });

  // ---------- Face detection (BlazeFace short range, 230 KB) ----------
  let fd = null, fdP = null;
  const small = document.createElement('canvas');
  const faceCache = new Map(); // layer id -> { key, faces }
  const face = (ai.face = {
    get ready() { return !!fd; },
    failed: null,
    init() {
      if (!fdP) fdP = ai.create('FaceDetector', {
        baseOptions: { modelAssetPath: BASE + 'blaze_face_short_range.tflite' },
        runningMode: 'VIDEO', minDetectionConfidence: 0.5,
      }).then((t) => { fd = t; EF.emit && EF.emit('frame'); return true; })
        .catch((e) => { face.failed = e; return false; });
      return fdP;
    },
    // Faces in source rect r of img, as fractions of r: [{ x, y, w, h }]. Empty while the model loads.
    // One detection per layer per rendered frame, shared by reframe and face blur.
    detect(L, img, r) {
      if (!fd) { face.init(); return []; }
      const key = EF.renderNo + '|' + r.join(',');
      const c = faceCache.get(L.id);
      if (c && (c.key === key || (L.type === 'image' && c.img === img && c.r === r.join(',')))) return c.faces;
      const k = Math.min(1, 320 / Math.max(r[2], r[3]));
      const w = Math.max(1, Math.round(r[2] * k)), h = Math.max(1, Math.round(r[3] * k));
      if (small.width !== w || small.height !== h) { small.width = w; small.height = h; }
      small.getContext('2d', { willReadFrequently: true }).drawImage(img, r[0], r[1], r[2], r[3], 0, 0, w, h);
      let faces = [];
      try {
        const res = fd.detectForVideo(small, ai.ts());
        faces = (res.detections || []).map((d) => {
          const b = d.boundingBox;
          return { x: b.originX / w, y: b.originY / h, w: b.width / w, h: b.height / h };
        });
      } catch (e) { console.warn('face detect', e); }
      faceCache.set(L.id, { key, img, r: r.join(','), faces });
      if (faceCache.size > 32) faceCache.delete(faceCache.keys().next().value);
      return faces;
    },
    needed: (p) => p.layers.some((L) => L.reframe || L.faceBlur),
  });

  // ---------- Auto reframe: a window of the frame's shape that follows the main face ----------
  const follow = new Map(); // layer id -> smoothed centre { x, y }
  ai.reframe = function (L, img, r, aspect) {
    let ww = r[2], wh = r[3];
    if (ww / wh > aspect) ww = wh * aspect; else wh = ww / aspect;
    const faces = face.detect(L, img, r);
    let st = follow.get(L.id);
    if (!st) { st = { x: 0.5, y: 0.45 }; follow.set(L.id, st); }
    if (faces.length) {
      const f = faces.reduce((a, b) => (b.w * b.h > a.w * a.h ? b : a));
      const tx = f.x + f.w / 2, ty = f.y + f.h / 2;
      // Jump on a cut (face far away), glide otherwise, so the camera feels operated, not jittery.
      const far = Math.hypot(tx - st.x, ty - st.y) > 0.35;
      st.x = far ? tx : st.x + (tx - st.x) * 0.18;
      st.y = far ? ty : st.y + (ty - st.y) * 0.18;
    }
    const x = EF.clamp(st.x * r[2] - ww / 2, 0, r[2] - ww), y = EF.clamp(st.y * r[3] - wh / 2, 0, r[3] - wh);
    return [r[0] + x, r[1] + y, ww, wh];
  };

  // ---------- Face blur / mosaic for privacy ----------
  const blurCache = new Map();
  const tmp = document.createElement('canvas');
  ai.blurFaces = function (L, img, r, cap) {
    const faces = face.detect(L, img, r);
    if (!faces.length) return null;
    const k = Math.min(1, Math.min(1920, Math.max(256, cap)) / Math.max(r[2], r[3]));
    const w = Math.max(1, Math.round(r[2] * k)), h = Math.max(1, Math.round(r[3] * k));
    let c = blurCache.get(L.id);
    if (!c) { c = document.createElement('canvas'); blurCache.set(L.id, c); if (blurCache.size > 16) blurCache.delete(blurCache.keys().next().value); }
    if (c.width !== w || c.height !== h) { c.width = w; c.height = h; }
    const x = c.getContext('2d');
    x.clearRect(0, 0, w, h);
    x.drawImage(img, r[0], r[1], r[2], r[3], 0, 0, w, h);
    const o = L.faceBlur, amt = EF.clamp(o.amount, 0.1, 1);
    for (const f of faces) {
      // A little larger than the box so hair line and chin are covered too.
      const cx = (f.x + f.w / 2) * w, cy = (f.y + f.h / 2) * h, rx = f.w * w * 0.68, ry = f.h * h * 0.82;
      x.save();
      x.beginPath(); x.ellipse(cx, cy, rx, ry, 0, 0, Math.PI * 2); x.clip();
      if (o.mode === 'mosaic') {
        const cell = Math.max(4, Math.round(rx * 0.35 * amt));
        const tw = Math.max(1, Math.round((rx * 2) / cell)), th = Math.max(1, Math.round((ry * 2) / cell));
        tmp.width = tw; tmp.height = th;
        tmp.getContext('2d').drawImage(c, cx - rx, cy - ry, rx * 2, ry * 2, 0, 0, tw, th);
        x.imageSmoothingEnabled = false;
        x.drawImage(tmp, 0, 0, tw, th, cx - rx, cy - ry, rx * 2, ry * 2);
      } else {
        x.filter = `blur(${Math.max(2, rx * 0.25 * amt).toFixed(1)}px)`;
        x.drawImage(c, 0, 0);
      }
      x.restore();
    }
    return c;
  };

  // ---------- Auto enhance: exposure, contrast, colour and white balance from the picture itself ----------
  const probe = document.createElement('canvas');
  ai.enhance = function (img, r) {
    probe.width = 64; probe.height = 64;
    const x = probe.getContext('2d', { willReadFrequently: true });
    x.drawImage(img, r[0], r[1], r[2], r[3], 0, 0, 64, 64);
    const d = x.getImageData(0, 0, 64, 64).data, n = d.length / 4, hist = new Uint32Array(256);
    let sr = 0, sb = 0, ssat = 0, sl = 0;
    for (let i = 0; i < d.length; i += 4) {
      const R = d[i], G = d[i + 1], B = d[i + 2];
      const l = Math.round(0.2126 * R + 0.7152 * G + 0.0722 * B);
      hist[l]++; sl += l; sr += R; sb += B;
      const mx = Math.max(R, G, B), mn = Math.min(R, G, B);
      ssat += mx ? (mx - mn) / mx : 0;
    }
    const pct = (q) => { let acc = 0; for (let i = 0; i < 256; i++) { acc += hist[i]; if (acc >= q * n) return i / 255; } return 1; };
    const lo = pct(0.02), hi = pct(0.98), mean = sl / n / 255, sat = ssat / n, warm = (sr - sb) / n / 255;
    return {
      bri: +EF.clamp((0.5 / Math.max(0.05, mean) - 1) * 0.45, -0.35, 0.45).toFixed(2),
      con: +EF.clamp((0.9 / Math.max(0.1, hi - lo) - 1) / 0.8 * 0.7, -0.2, 0.5).toFixed(2),
      sat: +EF.clamp((0.38 / Math.max(0.05, sat) - 1) * 0.45, -0.2, 0.45).toFixed(2),
      hue: 0,
      temp: +EF.clamp(-warm * 2.2, -0.4, 0.4).toFixed(2),
    };
  };

  // ---------- Scene detection: colour-histogram jumps between sampled frames ----------
  // Returns source times (seconds) where a new shot starts, inside [t0, t1].
  ai.scenes = async function (url, t0, t1, onProgress, isCancelled) {
    const v = document.createElement('video');
    v.muted = true; v.playsInline = true; v.preload = 'auto'; v.src = url;
    await new Promise((res, rej) => { v.onloadeddata = res; v.onerror = () => rej(new Error('video')); });
    const c = document.createElement('canvas'); c.width = 48; c.height = 27;
    const x = c.getContext('2d', { willReadFrequently: true });
    const step = Math.max(0.2, (t1 - t0) / 400);
    const cuts = [];
    let prev = null, lastCut = t0;
    for (let t = t0; t <= t1; t += step) {
      if (isCancelled && isCancelled()) break;
      v.currentTime = t;
      await new Promise((res) => { v.onseeked = res; setTimeout(res, 1500); });
      x.drawImage(v, 0, 0, 48, 27);
      const d = x.getImageData(0, 0, 48, 27).data, hgram = new Float32Array(24), n = d.length / 4;
      for (let i = 0; i < d.length; i += 4) { hgram[d[i] >> 5]++; hgram[8 + (d[i + 1] >> 5)]++; hgram[16 + (d[i + 2] >> 5)]++; }
      if (prev) {
        let diff = 0;
        for (let i = 0; i < 24; i++) diff += Math.abs(hgram[i] - prev[i]);
        diff /= n * 6; // 0 = same picture, 1 = nothing in common
        if (diff > 0.28 && t - lastCut >= 0.6 && t1 - t >= 0.3) { cuts.push(t - step / 2); lastCut = t; }
      }
      prev = hgram;
      onProgress && onProgress((t - t0) / Math.max(0.01, t1 - t0));
    }
    v.removeAttribute('src'); v.load();
    return cuts;
  };
})();
