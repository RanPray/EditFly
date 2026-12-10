// Media cache: decodes stored blobs into things the renderer can draw.
(function () {
  const EF = (window.EF = window.EF || {});
  const PREVIEW_MAX = 1600;
  const cache = new Map(); // mediaId -> info
  const videos = new Map(); // layerId -> HTMLVideoElement (one per clip so splits play independently)
  const lastFrames = new Map(); // layerId -> { c: canvas, at, ok } last good frame of each video clip
  const audios = new Map(); // layerId -> HTMLAudioElement

  function kind(type, name) {
    if (/^video\//.test(type)) return 'video';
    if (/^audio\//.test(type)) return 'audio';
    if (/^image\//.test(type)) return 'image';
    if (/\.(mp4|mov|webm|mkv|3gp)$/i.test(name || '')) return 'video';
    if (/\.(mp3|m4a|aac|wav|ogg|flac|opus)$/i.test(name || '')) return 'audio';
    return 'image';
  }
  EF.mediaKind = kind;

  function waitEvent(el, ev, ms = 8000) {
    return new Promise((res, rej) => {
      const to = setTimeout(() => { cleanup(); rej(new Error('timeout ' + ev)); }, ms);
      const ok = () => { cleanup(); res(); };
      const bad = () => { cleanup(); rej(el.error || new Error('media error')); };
      function cleanup() { clearTimeout(to); el.removeEventListener(ev, ok); el.removeEventListener('error', bad); }
      el.addEventListener(ev, ok, { once: true });
      el.addEventListener('error', bad, { once: true });
    });
  }
  EF.waitEvent = waitEvent;

  async function makeThumb(drawable, w, h) {
    const c = document.createElement('canvas');
    const k = 160 / Math.max(w, h);
    c.width = Math.max(1, Math.round(w * k)); c.height = Math.max(1, Math.round(h * k));
    c.getContext('2d').drawImage(drawable, 0, 0, c.width, c.height);
    return c.toDataURL('image/jpeg', 0.7);
  }

  async function peaksOf(blob) {
    try {
      const ac = new (window.OfflineAudioContext || window.webkitOfflineAudioContext)(1, 1, 44100);
      const buf = await ac.decodeAudioData(await blob.arrayBuffer());
      const ch = buf.getChannelData(0), per = Math.floor(buf.sampleRate / 40), out = [];
      for (let i = 0; i < ch.length; i += per) {
        let m = 0;
        for (let j = i; j < Math.min(ch.length, i + per); j += 8) m = Math.max(m, Math.abs(ch[j]));
        out.push(m);
      }
      return { peaks: out, rate: 40, dur: buf.duration };
    } catch (e) { return null; }
  }

  EF.media = {
    get: (id) => cache.get(id),
    async load(id) {
      if (!id) return null;
      if (cache.has(id)) return cache.get(id).ready;
      const info = { id };
      cache.set(id, info);
      info.ready = (async () => {
        const rec = await EF.store.get('media', id);
        if (!rec) { info.missing = true; return info; }
        info.blob = rec.blob;
        info.kind = kind(rec.type, rec.name);
        info.url = URL.createObjectURL(rec.blob);
        if (info.kind === 'image') {
          const full = await createImageBitmap(rec.blob);
          info.w = full.width; info.h = full.height;
          const k = Math.min(1, PREVIEW_MAX / Math.max(info.w, info.h));
          info.img = k < 1
            ? await createImageBitmap(full, { resizeWidth: Math.round(info.w * k), resizeHeight: Math.round(info.h * k), resizeQuality: 'high' })
            : full;
          if (k < 1) full.close && full.close();
          info.thumb = await makeThumb(info.img, info.w, info.h);
        } else if (info.kind === 'video') {
          const v = document.createElement('video');
          v.muted = true; v.playsInline = true; v.preload = 'auto'; v.src = info.url;
          await waitEvent(v, 'loadeddata');
          info.w = v.videoWidth; info.h = v.videoHeight; info.dur = v.duration;
          try { v.currentTime = Math.min(0.2, v.duration / 2); await waitEvent(v, 'seeked', 3000); } catch (e) { }
          info.thumb = await makeThumb(v, info.w, info.h);
          v.removeAttribute('src'); v.load();
          peaksOf(rec.blob).then((p) => { info.audio = p; EF.emit && EF.emit('media', id); });
        } else {
          const a = new Audio();
          a.preload = 'metadata'; a.src = info.url;
          try { await waitEvent(a, 'loadedmetadata'); info.dur = a.duration; } catch (e) { info.dur = 10; }
          info.audio = await peaksOf(rec.blob);
          if (info.audio) info.dur = info.audio.dur;
        }
        return info;
      })().catch((e) => { console.warn('media load failed', id, e); info.missing = true; return info; });
      return info.ready;
    },
    video(L) {
      let v = videos.get(L.id);
      const info = cache.get(L.mediaId);
      if (!info || !info.url) return null;
      if (!v || v._mid !== L.mediaId) {
        if (v) { v.pause(); v.removeAttribute('src'); }
        v = document.createElement('video');
        v.playsInline = true; v.preload = 'auto';
        v.src = info.url; v._mid = L.mediaId;
        v.addEventListener('seeked', () => EF.emit && EF.emit('frame'));
        v.addEventListener('loadeddata', () => EF.emit && EF.emit('frame'));
        videos.set(L.id, v);
      }
      v.volume = EF.clamp(L.volume * (v._fade == null ? 1 : v._fade), 0, 1);
      v.muted = L.volume <= 0;
      return v;
    },
    audio(L) {
      let a = audios.get(L.id);
      const info = cache.get(L.mediaId);
      if (!info || !info.url) return null;
      if (!a || a._mid !== L.mediaId) {
        if (a) { a.pause(); a.removeAttribute('src'); }
        a = new Audio(); a.preload = 'auto'; a.src = info.url; a._mid = L.mediaId;
        audios.set(L.id, a);
      }
      a.volume = EF.clamp(L.volume * (a._fade == null ? 1 : a._fade), 0, 1);
      return a;
    },
    // Source for the renderer in preview mode.
    src(L) {
      if (!L.mediaId) return null;
      const info = cache.get(L.mediaId);
      if (!info || info.missing || !info.w) return null;
      if (info.kind === 'image') return { img: info.img, w: info.w, h: info.h };
      if (info.kind === 'video') {
        const v = EF.media.video(L);
        // While a video seeks or buffers (Android drops readyState), show its last good frame
        // instead of nothing; a small copy is refreshed a few times a second.
        let f = lastFrames.get(L.id);
        if (v && v.readyState >= 2 && !v.seeking) {
          const now = performance.now();
          if (!f || now - f.at > 150) {
            if (!f) { f = { c: document.createElement('canvas'), at: 0 }; lastFrames.set(L.id, f); }
            const k = Math.min(1, 640 / Math.max(info.w, info.h));
            const cw = Math.max(2, Math.round(info.w * k)), ch = Math.max(2, Math.round(info.h * k));
            if (f.c.width !== cw || f.c.height !== ch) { f.c.width = cw; f.c.height = ch; }
            try { f.c.getContext('2d').drawImage(v, 0, 0, cw, ch); f.at = now; f.ok = true; } catch (e) { }
          }
          return { img: v, w: info.w, h: info.h };
        }
        return { img: f && f.ok ? f.c : null, w: info.w, h: info.h, loading: true };
      }
      return null;
    },
    pauseAll() { for (const v of videos.values()) v.pause(); for (const a of audios.values()) a.pause(); },
    releaseLayers(keepIds) {
      for (const id of [...lastFrames.keys()]) if (!keepIds.has(id)) lastFrames.delete(id);
      for (const [id, v] of videos) if (!keepIds.has(id)) { v.pause(); v.removeAttribute('src'); v.load(); videos.delete(id); }
      for (const [id, a] of audios) if (!keepIds.has(id)) { a.pause(); a.removeAttribute('src'); audios.delete(id); }
    },
    elements: () => ({ videos, audios }),
  };
})();
