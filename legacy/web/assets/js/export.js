// Export: renders every frame offline (not a screen recording), encodes H.264 with
// WebCodecs (hardware encoder on most phones) and muxes MP4 with mp4-muxer.
// Because frames are rendered one by one, 60 fps and 4K never drop frames;
// slow devices just take longer.
(function () {
  const EF = (window.EF = window.EF || {});

  EF.RESOLUTIONS = { '480p': 480, '720p': 720, '1080p': 1080, '2K': 1440, '4K': 2160 };

  EF.exportSize = function (p, res) {
    const short = EF.RESOLUTIONS[res] || 1080;
    const k = short / Math.min(p.w, p.h);
    const even = (n) => Math.max(2, Math.round(n / 2) * 2);
    return [even(p.w * k), even(p.h * k)];
  };

  const AVC = ['avc1.640034', 'avc1.640033', 'avc1.64002A', 'avc1.640028', 'avc1.4D4034', 'avc1.4D0028', 'avc1.42E01F'];

  EF.pickVideoCodec = async function (w, h, fps, bitrate) {
    if (!('VideoEncoder' in window)) return null;
    for (const codec of AVC) {
      for (const hw of ['prefer-hardware', 'no-preference']) {
        const cfg = { codec, width: w, height: h, framerate: fps, bitrate, hardwareAcceleration: hw, avc: { format: 'avc' }, latencyMode: 'quality' };
        try {
          const r = await VideoEncoder.isConfigSupported(cfg);
          if (r.supported) return r.config;
        } catch (e) { }
      }
    }
    return null;
  };

  // Which export sizes this device can encode at the given fps.
  EF.supportedResolutions = async function (p, fps) {
    const out = {};
    for (const r in EF.RESOLUTIONS) {
      const [w, h] = EF.exportSize(p, r);
      out[r] = !!(await EF.pickVideoCodec(w, h, fps, 8e6));
    }
    return out;
  };

  function b64(u8) {
    let s = '';
    for (let i = 0; i < u8.length; i += 0x8000) s += String.fromCharCode.apply(null, u8.subarray(i, i + 0x8000));
    return btoa(s);
  }

  // A sink that streams bytes to the Android side, or collects them for a browser download.
  function makeSink(name, mime) {
    const N = window.EditFlyNative;
    if (N) {
      const id = N.openOutput(name, mime);
      if (id < 0) throw new Error('Tidak bisa membuat file output');
      return {
        native: true,
        write(data, pos) { if (!N.write(id, b64(data), pos)) throw new Error('Gagal menulis file (memori penuh?)'); },
        close(target) { return N.closeOutput(id, target); },
      };
    }
    const parts = [];
    let size = 0;
    return {
      native: false,
      write(data, pos) { parts.push([pos, data.slice()]); size = Math.max(size, pos + data.length); },
      close() {
        const all = new Uint8Array(size);
        for (const [pos, d] of parts) all.set(d, pos);
        const url = URL.createObjectURL(new Blob([all], { type: mime }));
        const a = document.createElement('a');
        a.href = url; a.download = name; document.body.appendChild(a); a.click(); a.remove();
        setTimeout(() => URL.revokeObjectURL(url), 60000);
        return 'Unduhan: ' + name;
      },
    };
  }
  EF.makeSink = makeSink;

  // Saves a small text/binary file (e.g. .preset) through the same sink.
  EF.saveFile = function (name, mime, u8, target) {
    const s = makeSink(name, mime);
    for (let i = 0; i < u8.length; i += 1 << 20) s.write(u8.subarray(i, i + (1 << 20)), i);
    return s.close(target || 'downloads');
  };

  async function mixAudio(p, dur) {
    const sr = 48000;
    const items = p.layers.filter((L) => (L.type === 'video' || L.type === 'audio') && L.mediaId && L.volume > 0 && L.freeze == null);
    if (!items.length) return null;
    const off = new OfflineAudioContext(2, Math.ceil(dur * sr), sr);
    const decoded = new Map();
    let any = false;
    for (const L of items) {
      let buf = decoded.get(L.mediaId);
      if (buf === undefined) {
        try {
          const info = await EF.media.load(L.mediaId);
          buf = await off.decodeAudioData(await info.blob.arrayBuffer());
        } catch (e) { buf = null; }
        decoded.set(L.mediaId, buf);
      }
      if (!buf) continue;
      if (L.reverse) {
        let rb = decoded.get('rev:' + L.mediaId);
        if (!rb) {
          rb = off.createBuffer(buf.numberOfChannels, buf.length, buf.sampleRate);
          for (let c = 0; c < buf.numberOfChannels; c++) rb.getChannelData(c).set(buf.getChannelData(c).slice().reverse());
          decoded.set('rev:' + L.mediaId, rb);
        }
        buf = rb;
      }
      const src = off.createBufferSource();
      src.buffer = buf;
      const g = off.createGain();
      g.gain.value = L.volume;
      // Short fades at clip edges avoid clicks at cuts; user fades stretch them.
      const fi = Math.max(Math.min(0.01, L.dur / 4), Math.min(L.fadeIn || 0, L.dur / 2));
      const fo = Math.max(Math.min(0.01, L.dur / 4), Math.min(L.fadeOut || 0, L.dur / 2));
      g.gain.setValueAtTime(0, L.start);
      g.gain.linearRampToValueAtTime(L.volume, L.start + fi);
      g.gain.setValueAtTime(L.volume, L.start + L.dur - fo);
      g.gain.linearRampToValueAtTime(0, L.start + L.dur);
      src.connect(g).connect(off.destination);
      if (L.curve) {
        const sp = new Float32Array(64);
        for (let i = 0; i < 64; i++) sp[i] = EF.speedAt(L, (i / 63) * L.dur);
        src.playbackRate.setValueCurveAtTime(sp, L.start, L.dur);
      } else src.playbackRate.value = L.speed || 1;
      // Reversed buffer: the clip's source range [a, a+span] sits at buf.duration - (a+span).
      const span = Math.max(0.01, EF.srcSpan(L));
      src.start(L.start, L.reverse ? Math.max(0, buf.duration - L.trimIn - span) : L.trimIn, span);
      any = true;
    }
    if (!any) return null;
    return off.startRendering();
  }

  async function pickAudioCodec() {
    if (!('AudioEncoder' in window)) return null;
    const tries = [['mp4a.40.2', 'aac'], ['opus', 'opus']];
    for (const [codec, mux] of tries) {
      const cfg = { codec, sampleRate: 48000, numberOfChannels: 2, bitrate: 192000 };
      try { if ((await AudioEncoder.isConfigSupported(cfg)).supported) return { cfg, mux }; } catch (e) { }
    }
    return null;
  }

  // Full-resolution sources for export (preview uses downscaled bitmaps).
  async function exportSources(p) {
    const imgs = new Map(), vids = new Map();
    for (const L of p.layers) {
      if (!L.mediaId) continue;
      const info = await EF.media.load(L.mediaId);
      if (!info || info.missing) continue;
      if (info.kind === 'image' && !imgs.has(L.mediaId)) imgs.set(L.mediaId, await createImageBitmap(info.blob));
      // One reader per clip, so split parts of the same file read forward independently.
      if (info.kind === 'video' && !vids.has(L.id)) vids.set(L.id, await EF.openFrameSource(info));
    }
    return { imgs, vids };
  }


  /**
   * opts: { res, fps, quality: 'standard'|'high'|'max', name, onProgress(frac, canvas), signal }
   * Returns a display string of where the file went.
   */
  // ---------- Live Photo (Google Motion Photo v1: JPEG + XMP, MP4 appended) ----------
  // Lengths are unknown until the MP4 is finished, so they are written as fixed-width
  // placeholders and patched at the end through the positioned sink.
  const LEN_DIGITS = 12;
  function motionHeader(jpeg, coverUs) {
    const pad = '0'.repeat(LEN_DIGITS);
    const xmp = '<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="EditFly"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">' +
      '<rdf:Description rdf:about="" xmlns:GCamera="http://ns.google.com/photos/1.0/camera/" xmlns:Container="http://ns.google.com/photos/1.0/container/" xmlns:Item="http://ns.google.com/photos/1.0/container/item/"' +
      ` GCamera:MotionPhoto="1" GCamera:MotionPhotoVersion="1" GCamera:MotionPhotoPresentationTimestampUs="${coverUs}"` +
      ` GCamera:MicroVideo="1" GCamera:MicroVideoVersion="1" GCamera:MicroVideoOffset="${pad}" GCamera:MicroVideoPresentationTimestampUs="${coverUs}">` +
      '<Container:Directory><rdf:Seq>' +
      '<rdf:li rdf:parseType="Resource"><Container:Item Item:Mime="image/jpeg" Item:Semantic="Primary" Item:Length="0" Item:Padding="0"/></rdf:li>' +
      `<rdf:li rdf:parseType="Resource"><Container:Item Item:Mime="video/mp4" Item:Semantic="MotionPhoto" Item:Length="${pad}" Item:Padding="0"/></rdf:li>` +
      '</rdf:Seq></Container:Directory></rdf:Description></rdf:RDF></x:xmpmeta>';
    const enc = new TextEncoder();
    const body = enc.encode('http://ns.adobe.com/xap/1.0/\0' + xmp);
    const seg = new Uint8Array(4 + body.length);
    seg.set([0xff, 0xe1, (body.length + 2) >> 8, (body.length + 2) & 255]);
    seg.set(body, 4);
    // Insert after SOI and an optional JFIF APP0 segment.
    let at = 2;
    if (jpeg[2] === 0xff && jpeg[3] === 0xe0) at = 4 + ((jpeg[4] << 8) | jpeg[5]);
    const out = new Uint8Array(jpeg.length + seg.length);
    out.set(jpeg.subarray(0, at), 0);
    out.set(seg, at);
    out.set(jpeg.subarray(at), at + seg.length);
    // Byte offsets of the two placeholders inside `out`.
    const text = new TextDecoder('latin1').decode(out.subarray(at, at + seg.length));
    const offs = [];
    for (const key of ['MicroVideoOffset="', 'Item:Mime="video/mp4" Item:Semantic="MotionPhoto" Item:Length="']) offs.push(at + text.indexOf(key) + key.length);
    return { bytes: out, offs };
  }
  EF.motionHeader = motionHeader;
  // Optional watermark (off by default): app logo + name in the bottom-right corner.
  let wmLogo = null;
  function loadLogo() {
    if (!wmLogo) wmLogo = new Promise((res) => { const i = new Image(); i.onload = () => res(i); i.onerror = () => res(null); i.src = 'img/logo.svg'; });
    return wmLogo;
  }
  function drawWatermark(ctx, W, H, logo) {
    const u = Math.min(W, H) * 0.045, pad = u * 0.7;
    ctx.save();
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.globalAlpha = 0.88; ctx.filter = 'none'; ctx.globalCompositeOperation = 'source-over';
    ctx.font = `800 ${Math.round(u * 0.78)}px Inter, sans-serif`;
    ctx.textBaseline = 'middle';
    const tw = ctx.measureText('EditFly').width, gap = u * 0.3;
    const x = W - pad - tw - gap - u, y = H - pad - u;
    ctx.shadowColor = 'rgba(0,0,0,.45)'; ctx.shadowBlur = u * 0.35; ctx.shadowOffsetY = u * 0.05;
    if (logo && logo.width) ctx.drawImage(logo, x, y, u, u);
    ctx.fillStyle = '#fff';
    ctx.fillText('EditFly', x + u + gap, y + u / 2);
    ctx.restore();
  }
  EF.drawWatermark = drawWatermark;

  async function canvasJpeg(canvas, q) {
    const blob = await new Promise((r) => canvas.toBlob(r, 'image/jpeg', q));
    return new Uint8Array(await blob.arrayBuffer());
  }
  async function seekAll(p, src, t) {
    for (const it of EF.renderList(p, t)) {
      const parts = it.pair ? [[it.A, it.ltA], [it.B, it.ltB]] : [[it.L, it.lt]];
      for (const [L, lt] of parts) {
        const v = L.type === 'video' && src.vids.get(L.id);
        if (v) await v.seek(EF.srcTime(L, lt));
      }
    }
  }
  function sourceFn(src) {
    return (L) => {
      if (L.type === 'image') { const b = src.imgs.get(L.mediaId); return b ? { img: b, w: b.width, h: b.height } : null; }
      if (L.type === 'video') { const v = src.vids.get(L.id); return v && v.img ? { img: v.img, w: v.w, h: v.h } : null; }
      return null;
    };
  }
  function releaseSources(src) {
    if (!src) return;
    for (const b of src.imgs.values()) b.close && b.close();
    for (const v of src.vids.values()) v.close();
  }
  const baseName = (opts) => (opts.name || 'EditFly').replace(/[^\w\- ]+/g, '').trim() || 'EditFly';

  // Still photo (JPEG) of one frame at full export resolution.
  EF.exportPhoto = async function (p, opts) {
    const [W, H] = EF.exportSize(p, opts.res);
    if (document.fonts) await document.fonts.ready;
    const canvas = document.createElement('canvas');
    canvas.width = W; canvas.height = H;
    if (EF.bgRemove.needed(p) && !(await EF.bgRemove.init())) throw new Error(EF.T('Hapus latar otomatis tidak bisa dimuat di HP ini'));
    if (EF.ai.face.needed(p) && !(await EF.ai.face.init())) throw new Error(EF.T('AI wajah tidak bisa dimuat di HP ini'));
    const src = await exportSources(p);
    try {
      await seekAll(p, src, opts.cover || 0);
      EF.render(canvas.getContext('2d', { alpha: false }), p, opts.cover || 0, { scale: W / p.w, src: sourceFn(src) });
      if (opts.watermark) drawWatermark(canvas.getContext('2d'), W, H, await loadLogo());
      const jpg = await canvasJpeg(canvas, 0.95);
      const name = baseName(opts) + '_' + Date.now().toString().slice(-6) + '.jpg';
      const where = EF.saveFile(name, 'image/jpeg', jpg, 'photo');
      if (!where) throw new Error('Gagal menyimpan ke galeri');
      return { where, name, w: W, h: H, mime: 'image/jpeg' };
    } finally { releaseSources(src); }
  };

  EF.exportVideo = async function (project, opts) {
    const p = project;
    const fps = opts.fps;
    const [W, H] = EF.exportSize(p, opts.res);
    const dur = EF.projectDuration(p);
    const bpp = { standard: 0.08, high: 0.13, max: 0.2 }[opts.quality || 'high'];
    const bitrate = Math.min(120e6, Math.round(W * H * fps * bpp));

    const vcfg = await EF.pickVideoCodec(W, H, fps, bitrate);
    if (!vcfg) throw new Error(`HP ini tidak mendukung ekspor ${opts.res} ${fps}fps. Coba resolusi lebih kecil.`);
    if (document.fonts) await document.fonts.ready;

    const N = window.EditFlyNative;
    N && N.keepAwake(true);
    const canvas = document.createElement('canvas');
    canvas.width = W; canvas.height = H;
    const ctx = canvas.getContext('2d', { alpha: false });
    const scale = W / p.w;
    let src = null, sink = null, enc = null, aenc = null;
    try {
      opts.onProgress && opts.onProgress(0, null, 'Menyiapkan media…');
      if (EF.bgRemove.needed(p) && !(await EF.bgRemove.init())) throw new Error(EF.T('Hapus latar otomatis tidak bisa dimuat di HP ini'));
      if (EF.ai.face.needed(p) && !(await EF.ai.face.init())) throw new Error(EF.T('AI wajah tidak bisa dimuat di HP ini'));
      src = await exportSources(p);
      const audioBuf = await mixAudio(p, dur).catch(() => null);
      const ac = audioBuf ? await pickAudioCodec() : null;

      const live = opts.format === 'live';
      const stamp = Date.now().toString().slice(-6);
      const name = baseName(opts) + '_' + opts.res + '_' + fps + 'fps_' + stamp + (live ? '.MP.jpg' : '.mp4');
      sink = makeSink(name, live ? 'image/jpeg' : 'video/mp4');
      const wm = opts.watermark ? (await loadLogo()) || true : null;
      let head = null, base = 0, end = 0;
      if (live) {
        const cover = EF.clamp(opts.cover || 0, 0, Math.max(0, dur - 1 / fps));
        await seekAll(p, src, cover);
        EF.render(ctx, p, cover, { scale, src: sourceFn(src) });
        if (wm) drawWatermark(ctx, W, H, wm);
        head = motionHeader(await canvasJpeg(canvas, 0.93), Math.round(cover * 1e6));
        sink.write(head.bytes, 0);
        base = head.bytes.length;
      }
      const M = window.Mp4Muxer;
      const muxer = new M.Muxer({
        target: new M.StreamTarget({ onData: (d, pos) => { sink.write(d, base + pos); end = Math.max(end, pos + d.length); }, chunked: true, chunkSize: 1 << 22 }),
        video: { codec: 'avc', width: W, height: H, frameRate: fps },
        audio: ac ? { codec: ac.mux, numberOfChannels: 2, sampleRate: 48000 } : undefined,
        fastStart: false,
        firstTimestampBehavior: 'offset',
      });

      let err = null;
      enc = new VideoEncoder({ output: (c, m) => muxer.addVideoChunk(c, m), error: (e) => (err = e) });
      enc.configure(vcfg);

      const total = Math.max(1, Math.round(dur * fps));
      const sourceFor = sourceFn(src);
      for (let i = 0; i < total; i++) {
        if (opts.signal && opts.signal.aborted) throw new Error('Dibatalkan');
        if (err) throw err;
        const t = i / fps;
        await seekAll(p, src, t);
        EF.render(ctx, p, t, { scale, src: sourceFor });
        if (wm) drawWatermark(ctx, W, H, wm);
        const frame = new VideoFrame(canvas, { timestamp: Math.round((i * 1e6) / fps), duration: Math.round(1e6 / fps) });
        enc.encode(frame, { keyFrame: i % (fps * 2) === 0 });
        frame.close();
        while (enc.encodeQueueSize > 3) await new Promise((r) => setTimeout(r, 2));
        if (i % 3 === 0 || i === total - 1) {
          opts.onProgress && opts.onProgress((i + 1) / total * (ac ? 0.95 : 1), canvas, `Render frame ${i + 1}/${total}`);
          await new Promise((r) => setTimeout(r, 0));
        }
      }
      await enc.flush();
      if (err) throw err;

      if (ac && audioBuf) {
        opts.onProgress && opts.onProgress(0.96, canvas, 'Encode audio…');
        aenc = new AudioEncoder({ output: (c, m) => muxer.addAudioChunk(c, m), error: (e) => (err = e) });
        aenc.configure(ac.cfg);
        const L0 = audioBuf.getChannelData(0), R0 = audioBuf.numberOfChannels > 1 ? audioBuf.getChannelData(1) : L0;
        const n = 4800;
        for (let i = 0; i < audioBuf.length; i += n) {
          const len = Math.min(n, audioBuf.length - i);
          const data = new Float32Array(len * 2);
          data.set(L0.subarray(i, i + len), 0);
          data.set(R0.subarray(i, i + len), len);
          const ad = new AudioData({ format: 'f32-planar', sampleRate: 48000, numberOfFrames: len, numberOfChannels: 2, timestamp: Math.round((i / 48000) * 1e6), data });
          aenc.encode(ad);
          ad.close();
          while (aenc.encodeQueueSize > 8) await new Promise((r) => setTimeout(r, 1));
        }
        await aenc.flush();
        if (err) throw err;
      }
      muxer.finalize();
      if (head) {
        const digits = new TextEncoder().encode(String(end).padStart(LEN_DIGITS, '0'));
        if (digits.length > LEN_DIGITS) throw new Error('Video terlalu besar untuk Live Photo');
        for (const o of head.offs) sink.write(digits, o);
      }
      opts.onProgress && opts.onProgress(1, canvas, 'Menyimpan…');
      const where = sink.close(head ? 'photo' : 'gallery');
      sink = null;
      if (!where) throw new Error('Gagal menyimpan ke galeri');
      return { where, name, w: W, h: H, mime: head ? 'image/jpeg' : 'video/mp4' };
    } finally {
      try { enc && enc.state !== 'closed' && enc.close(); } catch (e) { }
      try { aenc && aenc.state !== 'closed' && aenc.close(); } catch (e) { }
      if (src) {
        for (const b of src.imgs.values()) b.close && b.close();
        for (const v of src.vids.values()) v.close();
      }
      if (sink && sink.native) { try { sink.close('discard'); } catch (e) { } }
      N && N.keepAwake(false);
    }
  };
})();
