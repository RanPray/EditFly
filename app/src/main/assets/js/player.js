// Preview player: drives time, keeps <video>/<audio> elements in sync and redraws the canvas.
(function () {
  const EF = (window.EF = window.EF || {});
  const listeners = {};
  EF.on = (ev, fn) => (listeners[ev] = listeners[ev] || []).push(fn);
  EF.off = (ev, fn) => { listeners[ev] = (listeners[ev] || []).filter((f) => f !== fn); };
  EF.emit = (ev, a) => (listeners[ev] || []).forEach((f) => f(a));

  EF.Player = class {
    constructor(canvas, getProject) {
      this.canvas = canvas;
      this.ctx = canvas.getContext('2d');
      this.getProject = getProject;
      this.time = 0;
      this.playing = false;
      this.loop = false;
      this.onTime = null;
      this.src = EF.media.src; // swap for template previews with demo pictures
      this.overlay = null; // (ctx, scale) => void, draws selection UI
      this._raf = 0;
      this._dirty = true;
      this._frame = () => { this._dirty = true; this.kick(); };
      EF.on('frame', this._frame);
      EF.on('media', this._frame);
    }
    destroy() { this.pause(); EF.off('frame', this._frame); EF.off('media', this._frame); cancelAnimationFrame(this._raf); }
    resize() {
      const p = this.getProject();
      const box = this.canvas.parentElement.getBoundingClientRect();
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      const k = Math.min(box.width / p.w, box.height / p.h);
      const cw = Math.max(2, Math.floor(p.w * k)), ch = Math.max(2, Math.floor(p.h * k));
      this.canvas.style.width = cw + 'px';
      this.canvas.style.height = ch + 'px';
      // Cap the backing store so preview stays smooth on phones; export renders at full size.
      const maxPx = 1280;
      const s = Math.min(dpr, maxPx / Math.max(cw, ch));
      this.canvas.width = Math.round(cw * s);
      this.canvas.height = Math.round(ch * s);
      this.scale = this.canvas.width / p.w;
      this.cssScale = cw / p.w;
      this.invalidate();
    }
    duration() { return EF.projectDuration(this.getProject()); }
    invalidate() { this._dirty = true; this.kick(); }
    kick() { if (!this._raf) this._raf = requestAnimationFrame((ts) => this._tick(ts)); }
    seek(t) {
      this.time = EF.clamp(t, 0, this.duration());
      if (!this.playing) this._syncMedia(true);
      this.invalidate();
      this.onTime && this.onTime(this.time);
    }
    play() {
      if (this.playing) return;
      if (this.time >= this.duration() - 0.02) this.time = 0;
      this.playing = true;
      this._last = performance.now();
      this._syncMedia(true);
      this.kick();
      this.onPlay && this.onPlay(true);
    }
    pause() {
      if (!this.playing) return;
      this.playing = false;
      EF.media.pauseAll();
      this.onPlay && this.onPlay(false);
      this._syncMedia(true);
      this.invalidate();
    }
    toggle() { this.playing ? this.pause() : this.play(); }
    _syncMedia(hard) {
      const p = this.getProject(), t = this.time;
      for (const L of p.layers) {
        if (L.type !== 'video' && L.type !== 'audio') continue;
        const el = L.type === 'video' ? EF.media.video(L) : EF.media.audio(L);
        if (!el) continue;
        const active = t >= L.start && t < L.start + L.dur;
        const lt = EF.clamp(t - L.start, 0, L.dur);
        const want = EF.srcTime(L, lt);
        if (!active) { if (!el.paused) el.pause(); continue; }
        el._fade = EF.clamp(EF.fadeGain(L, lt), 0, 1);
        el.volume = EF.clamp(L.volume * el._fade, 0, 1);
        if (this.playing && !EF.isStill(L)) {
          const rate = EF.clamp(EF.speedAt(L, lt), 0.0625, 16);
          if (Math.abs(el.playbackRate - rate) > 0.01) el.playbackRate = rate;
          if ((hard && Math.abs(el.currentTime - want) > 0.05) || (!el.seeking && Math.abs(el.currentTime - want) > 0.3 * Math.max(1, rate))) el.currentTime = want;
          if (el.paused) el.play().catch(() => {});
        } else {
          if (!el.paused) el.pause();
          if (hard || Math.abs(el.currentTime - want) > 1 / 60) {
            // Throttle seeks while scrubbing: only one in flight per element.
            if (!el.seeking) el.currentTime = want; else el._pending = want;
            if (!el._hooked) {
              el._hooked = true;
              el.addEventListener('seeked', () => { if (el._pending != null) { const w = el._pending; el._pending = null; el.currentTime = w; } });
            }
          }
        }
      }
    }
    _stalled() {
      const p = this.getProject(), t = this.time;
      for (const L of p.layers) {
        if ((L.type !== 'video' && L.type !== 'audio') || EF.isStill(L) || t < L.start || t >= L.start + L.dur) continue;
        const el = L.type === 'video' ? EF.media.video(L) : EF.media.audio(L);
        // Only a real gap (no current frame) holds the clock; a dip in the buffer does not.
        if (el && (el.seeking || el.readyState < 2)) return true;
      }
      return false;
    }
    _tick(ts) {
      this._raf = 0;
      if (this.playing) {
        const now = performance.now();
        // Hold the clock while an active clip is seeking or buffering, so picture and sound
        // stay together instead of the player seeking again and again (gives up after 1.5 s).
        const stalled = this._stalled();
        if (stalled) this._stallMs = (this._stallMs || 0) + (now - this._last);
        else this._stallMs = 0;
        if (!stalled || this._stallMs > 1500) this.time += (now - this._last) / 1000;
        this._last = now;
        const d = this.duration();
        if (this.time >= d) {
          if (this.loop) { this.time = 0; this._syncMedia(true); }
          else { this.time = d; this.pause(); }
        }
        this._syncMedia(false);
        this._dirty = true;
        this.onTime && this.onTime(this.time);
      }
      if (this._dirty) {
        this._dirty = false;
        const p = this.getProject();
        EF.render(this.ctx, p, this.time, { scale: this.scale, src: this.src });
        if (this.overlay) this.overlay(this.ctx, this.scale);
      }
      if (this.playing) this.kick();
    }
  };
})();
