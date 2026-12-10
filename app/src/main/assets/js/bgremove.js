// Background removal without a green screen: MediaPipe's selfie segmenter (on-device, offline)
// finds people in each frame; everything else becomes transparent. Loaded on first use (~15 MB wasm).
(function () {
  const EF = (window.EF = window.EF || {});
  const IN_MAX = 384; // the model works at 256 px; a little more keeps edges stable
  let seg = null;
  const cache = new Map(); // layer id -> { c, sig, img }
  const small = document.createElement('canvas');
  const maskC = document.createElement('canvas');

  const api = (EF.bgRemove = {
    ready: null,
    failed: null,
    init() {
      if (!api.ready) api.ready = (async () => {
        seg = await EF.ai.create('ImageSegmenter', {
          baseOptions: { modelAssetPath: EF.ai.BASE + 'selfie_segmenter.tflite' },
          runningMode: 'VIDEO', outputConfidenceMasks: true, outputCategoryMask: false,
        });
        EF.emit && EF.emit('frame');
        return true;
      })().catch((e) => { console.warn('bg remove unavailable', e); api.failed = e; return false; });
      return api.ready;
    },
    // Cut-out of the source rect r of img for layer L, or null while the model is not loaded yet.
    cut(L, img, r, cap) {
      if (!seg) { api.init(); return null; }
      const o = L.removeBg, k = Math.min(1, Math.min(1920, Math.max(256, cap)) / Math.max(r[2], r[3]));
      const w = Math.max(1, Math.round(r[2] * k)), h = Math.max(1, Math.round(r[3] * k));
      const sig = [o.th, o.soft, r.join(','), w].join('|');
      let e = cache.get(L.id);
      if (!e) { e = { c: document.createElement('canvas') }; cache.set(L.id, e); if (cache.size > 24) cache.delete(cache.keys().next().value); }
      if (L.type === 'image' && e.sig === sig && e.img === img) return e.c;
      e.sig = sig; e.img = img;
      // Small copy for the model.
      const ks = Math.min(1, IN_MAX / Math.max(r[2], r[3]));
      const sw = Math.max(1, Math.round(r[2] * ks)), sh = Math.max(1, Math.round(r[3] * ks));
      if (small.width !== sw || small.height !== sh) { small.width = sw; small.height = sh; }
      const sx = small.getContext('2d', { willReadFrequently: true });
      sx.drawImage(img, r[0], r[1], r[2], r[3], 0, 0, sw, sh);
      const res = seg.segmentForVideo(small, EF.ai.ts());
      const m = res.confidenceMasks && res.confidenceMasks[0];
      if (!m) { res.close && res.close(); return null; }
      const conf = m.getAsFloat32Array(), mw = m.width, mh = m.height;
      if (maskC.width !== mw || maskC.height !== mh) { maskC.width = mw; maskC.height = mh; }
      const mx = maskC.getContext('2d'), d = mx.createImageData(mw, mh), px = d.data;
      const lo = Math.max(0, o.th - o.soft / 2), hi = Math.min(1, o.th + o.soft / 2 + 1e-3);
      for (let i = 0; i < conf.length; i++) {
        const a = EF.clamp((conf[i] - lo) / (hi - lo), 0, 1);
        px[i * 4 + 3] = 255 * a * a * (3 - 2 * a);
      }
      mx.putImageData(d, 0, 0);
      res.close && res.close();
      // Full-size cut-out: the frame, kept only where the (smoothly upscaled) mask is.
      if (e.c.width !== w || e.c.height !== h) { e.c.width = w; e.c.height = h; }
      const x = e.c.getContext('2d');
      x.globalCompositeOperation = 'source-over'; x.clearRect(0, 0, w, h);
      x.drawImage(img, r[0], r[1], r[2], r[3], 0, 0, w, h);
      x.globalCompositeOperation = 'destination-in'; x.imageSmoothingQuality = 'high';
      x.drawImage(maskC, 0, 0, w, h);
      x.globalCompositeOperation = 'source-over';
      return e.c;
    },
    drop: (id) => cache.delete(id),
    needed: (p) => p.layers.some((L) => L.removeBg),
  });
})();
