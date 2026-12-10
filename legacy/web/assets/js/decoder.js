// Frame-exact video frames for export.
// MP4/MOV files are demuxed with mp4box.js and decoded with WebCodecs (hardware on phones), reading
// frames in order instead of seeking a <video> element for every frame. Seeking a <video> on Android
// WebView is slow (each seek decodes from the last keyframe) and can hand back the previous frame,
// which makes exported video stutter. Other files fall back to the <video> element.
(function () {
  const EF = (window.EF = window.EF || {});
  const CHUNK = 4 << 20;

  // Reads the moov box (and skips mdat) from a Blob without loading the whole file into memory.
  async function demux(blob) {
    const file = MP4Box.createFile(false);
    let info = null, err = null;
    file.onReady = (i) => (info = i);
    file.onError = (e) => (err = e);
    let pos = 0;
    while (!info && !err && pos < blob.size) {
      const buf = await blob.slice(pos, pos + CHUNK).arrayBuffer();
      buf.fileStart = pos;
      const next = file.appendBuffer(buf);
      pos = next > pos ? next : pos + buf.byteLength;
    }
    if (!info) throw new Error(err || 'no moov');
    return { file, info };
  }

  function description(trak) {
    for (const e of trak.mdia.minf.stbl.stsd.entries) {
      const box = e.avcC || e.hvcC || e.vpcC || e.av1C;
      if (box) {
        const s = new DataStream(undefined, 0, DataStream.BIG_ENDIAN);
        box.write(s);
        return new Uint8Array(s.buffer, 8); // drop the box header
      }
    }
    return undefined;
  }

  class DecodedSource {
    static async open(blob) {
      if (!('VideoDecoder' in window) || !window.MP4Box) return null;
      const head = new Uint8Array(await blob.slice(4, 8).arrayBuffer());
      if (String.fromCharCode(...head) !== 'ftyp') return null;
      const { file, info } = await demux(blob);
      const vt = info.videoTracks[0];
      if (!vt) return null;
      const trak = file.getTrackById(vt.id);
      const config = { codec: vt.codec.startsWith('vp08') ? 'vp8' : vt.codec, codedWidth: vt.video.width, codedHeight: vt.video.height, description: description(trak) };
      for (const hw of ['prefer-hardware', 'no-preference']) {
        const c = Object.assign({}, config, { hardwareAcceleration: hw });
        try { if ((await VideoDecoder.isConfigSupported(c)).supported) return new DecodedSource(blob, trak, vt, c); } catch (e) { }
      }
      return null;
    }

    constructor(blob, trak, vt, config) {
      this.blob = blob;
      this.config = config;
      const ts = trak.mdia.mdhd.timescale;
      // Samples in decode order, times in microseconds.
      // The first shown frame is time 0, as in players: encoders with B-frames shift every timestamp
      // and hide the shift with an edit list, which mp4box does not apply.
      const t0 = trak.samples.reduce((m, s) => Math.min(m, s.cts), Infinity);
      this.samples = trak.samples.map((s) => ({ off: s.offset, size: s.size, cts: ((s.cts - t0) * 1e6) / ts, dur: (s.duration * 1e6) / ts, key: s.is_sync }));
      this.frameUs = this.samples.length ? this.samples[0].dur || 33333 : 33333;
      // Track rotation from the tkhd matrix (phones store portrait video as rotated landscape).
      const m = vt.matrix || [65536, 0, 0, 0, 65536, 0];
      this.rot = ((Math.round((Math.atan2(m[1], m[0]) * 180) / Math.PI) % 360) + 360) % 360;
      const sw = vt.video.width, sh = vt.video.height;
      [this.w, this.h] = this.rot === 90 || this.rot === 270 ? [sh, sw] : [sw, sh];
      this.cur = null; this.out = []; this.next = 0; this.wake = null; this.dec = null;
      if (this.rot) { this.canvas = document.createElement('canvas'); this.canvas.width = this.w; this.canvas.height = this.h; }
    }

    _reset(from) {
      if (this.dec && this.dec.state !== 'closed') this.dec.close();
      this.out.forEach((f) => f.close()); this.out = [];
      if (this.cur) { this.cur.close(); this.cur = null; }
      this.dec = new VideoDecoder({
        output: (f) => { this.out.push(f); this.out.sort((a, b) => a.timestamp - b.timestamp); this._wake(); },
        error: (e) => { this.failed = e; this._wake(); },
      });
      this.dec.configure(this.config);
      this.next = from;
      this.flushed = false;
    }
    _wake() { const w = this.wake; this.wake = null; w && w(); }
    // Latest keyframe at or before time t (keyframes have cts close to dts).
    _keyBefore(tUs) {
      let k = 0;
      for (let i = 0; i < this.samples.length; i++) {
        const s = this.samples[i];
        if (s.key && s.cts <= tUs + 1) k = i;
        if (s.key && s.cts > tUs) break;
      }
      return k;
    }

    async _feed(n) {
      const end = Math.min(this.samples.length, this.next + n);
      for (; this.next < end; this.next++) {
        const s = this.samples[this.next];
        const data = new Uint8Array(await this.blob.slice(s.off, s.off + s.size).arrayBuffer());
        this.dec.decode(new EncodedVideoChunk({ type: s.key ? 'key' : 'delta', timestamp: s.cts, duration: s.dur, data }));
      }
    }

    async seek(t) {
      const tUs = t * 1e6, half = this.frameUs / 2;
      // Going back, or a later keyframe exists before the target: restart from the right keyframe.
      const k = this._keyBefore(tUs);
      const behind = this.cur && tUs < this.cur.timestamp - half;
      if (!this.dec || this.failed || behind || k > this.next) this._reset(k);
      for (let guard = 0; guard < 10000; guard++) {
        while (this.out.length && this.out[0].timestamp <= tUs + half) {
          if (this.cur) this.cur.close();
          this.cur = this.out.shift();
        }
        if (this.out.length || this.failed) break; // the next frame is past t, so cur is the frame at t
        if (this.next >= this.samples.length) {
          if (this.flushed) break;
          this.flushed = true;
          await this.dec.flush().catch(() => {});
          continue;
        }
        if (this.dec.decodeQueueSize < 4) await this._feed(4);
        await new Promise((r) => { this.wake = r; setTimeout(r, 400); });
      }
      if (this.failed && !this.cur) throw this.failed;
    }

    get img() {
      const f = this.cur;
      if (!f || !this.rot) return f;
      const x = this.canvas.getContext('2d');
      x.setTransform(1, 0, 0, 1, 0, 0);
      x.translate(this.w / 2, this.h / 2);
      x.rotate((this.rot * Math.PI) / 180);
      x.drawImage(f, -f.displayWidth / 2, -f.displayHeight / 2);
      return this.canvas;
    }
    close() {
      this.out.forEach((f) => f.close()); this.out = [];
      if (this.cur) this.cur.close();
      this.cur = null;
      if (this.dec && this.dec.state !== 'closed') this.dec.close();
    }
  }

  // Fallback: a <video> element, waiting for the seeked frame to be decoded before drawing it.
  class ElementSource {
    static async open(url) {
      const v = document.createElement('video');
      v.muted = true; v.playsInline = true; v.preload = 'auto'; v.src = url;
      await EF.waitEvent(v, 'loadeddata', 15000);
      return new ElementSource(v);
    }
    constructor(v) { this.v = v; this.w = v.videoWidth; this.h = v.videoHeight; this.rvfc = 'requestVideoFrameCallback' in v; }
    async seek(t) {
      const v = this.v;
      t = Math.max(0, Math.min(t, (v.duration || t) - 0.001));
      if (Math.abs(v.currentTime - t) < 1e-4 && v.readyState >= 2) return;
      const frame = this.rvfc ? new Promise((r) => { v.requestVideoFrameCallback(() => r(true)); setTimeout(() => r(false), 300); }) : null;
      const seeked = EF.waitEvent(v, 'seeked', 8000);
      v.currentTime = t;
      await seeked;
      // Stop waiting for frame callbacks on elements that never send them.
      if (frame && !(await frame)) this.rvfc = false;
    }
    get img() { return this.v; }
    close() { const v = this.v; v.pause(); v.removeAttribute('src'); v.load(); }
  }

  EF.openFrameSource = async function (info) {
    try {
      const d = await DecodedSource.open(info.blob);
      if (d) { await d.seek(0); return d; }
    } catch (e) { console.warn('decoder fallback', e); }
    return ElementSource.open(info.url);
  };
})();
