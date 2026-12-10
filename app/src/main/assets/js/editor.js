// The editor screen: preview, transport, multi-track timeline and tool panels.
(function () {
  const EF = (window.EF = window.EF || {});
  const UI = EF.ui, { h, $, esc } = UI;

  const TEXT_STYLES = [
    ['Bersih', { props: {} }],
    ['Outline', { props: { stroke: 10, strokeColor: '#000000' } }],
    ['Kotak', { props: { bg: '#0F0F11', color: '#FFFFFF' } }],
    ['Stabilo', { props: { bg: '#FFD93D', color: '#0F0F11' } }],
    ['Bayangan', { props: { shadow: 1 } }],
    ['Neon', { props: { color: '#C8FF2E' }, glow: { amount: 0.9, radius: 26 } }],
    ['Pop', { props: { color: '#FF7AC6', stroke: 8, strokeColor: '#FFFFFF', shadow: 0.6 } }],
  ];
  const STICKERS = [
    ['Reaksi', ['😂', '🤣', '😭', '🥹', '😍', '🤯', '😱', '😎', '🥶', '🤡', '💀', '👀', '🙏', '👏', '🫶', '💯']],
    ['Efek', ['🔥', '✨', '💥', '⚡', '💫', '🌟', '❤️', '💔', '💖', '🎉', '🎶', '💨', '💦', '🌈', '☀️', '🌙']],
    ['Penunjuk', ['👉', '👈', '👆', '👇', '⬆️', '⬇️', '➡️', '⬅️', '✅', '❌', '⭕', '❗', '❓', '🆕', '🔴', '📍']],
  ];
  const FONTS = [['Inter', 800], ['Montserrat', 800], ['Bebas Neue', 400], ['Anton', 400], ['Pacifico', 400], ['Playfair Display', 700], ['Permanent Marker', 400], ['Space Grotesk', 700]];
  const BLENDS = [['source-over', 'Normal'], ['screen', 'Screen'], ['multiply', 'Multiply'], ['overlay', 'Overlay'], ['lighter', 'Add'], ['soft-light', 'Soft Light'], ['darken', 'Darken'], ['lighten', 'Lighten'], ['difference', 'Difference'], ['color-dodge', 'Dodge']];
  const AUDIO_TRACK = 100;
  const MIN_DUR = 0.1;

  EF.openEditor = async function (project, { onExit } = {}) {
    const p = project;
    const root = h(`<div class="screen ed">
      <div class="ed-top">
        <button class="iconbtn glass" data-press data-a="close" aria-label="Tutup">${icon('x')}</button>
        <div class="sp"></div>
        <button class="res glass" data-press data-a="export-cfg"></button>
        <button class="exp glass tint" data-press data-a="export">${icon('upload')}Ekspor</button>
      </div>
      <div class="ed-preview"><canvas></canvas></div>
      <div class="ed-transport">
        <div class="time"><b>00:00</b> / 00:00</div>
        <div class="sp"></div>
        <button class="play glass" data-press data-a="play" aria-label="Putar">${icon('play')}</button>
        <div class="sp"></div>
        <button class="iconbtn kfbtn" data-a="kf" aria-label="Keyframe">${icon('diamond')}</button>
        <button class="iconbtn" data-a="undo" aria-label="Undo">${icon('undo-2')}</button>
        <button class="iconbtn" data-a="redo" aria-label="Redo">${icon('redo-2')}</button>
      </div>
      <div class="tl">
        <div class="tl-ruler"><canvas></canvas></div>
        <div class="tl-body"><div class="tl-rows"></div></div>
        <div class="tl-snap"></div>
        <div class="tl-playhead"></div>
      </div>
      <div class="toolbar glass"></div>
    </div>`);
    document.getElementById('app').appendChild(root);
    UI.animate(root, 'anim-zoom');

    const canvas = $(root, '.ed-preview canvas');
    const prevBox = $(root, '.ed-preview');
    const timeEl = $(root, '.time');
    const playBtn = $(root, '[data-a=play]');
    const kfBtn = $(root, '[data-a=kf]');
    const tl = $(root, '.tl'), rowsEl = $(root, '.tl-rows'), rulerCv = $(root, '.tl-ruler canvas'), snapEl = $(root, '.tl-snap');
    const toolbar = $(root, '.toolbar');

    let sel = null; // selected layer id
    let pps = 90; // timeline pixels per second
    let scrollY = 0;
    let rowsMeta = []; // [{track, top, height}]
    let openSheet = null;
    const settings = EF.settings();
    const exportCfg = { res: settings.res, fps: p.fps >= 50 ? 60 : settings.fps, quality: settings.quality, watermark: !!settings.watermark };

    // ---------- History ----------
    const history = [JSON.stringify(p.layers.concat([{ _meta: metaOf() }]))];
    let hIdx = 0;
    function metaOf() { return { ratio: p.ratio, w: p.w, h: p.h, bg: p.bg, fps: p.fps }; }
    let saveTimer = 0;
    function commit() {
      history.splice(hIdx + 1);
      history.push(JSON.stringify(p.layers.concat([{ _meta: metaOf() }])));
      if (history.length > 80) history.shift();
      hIdx = history.length - 1;
      p.updated = Date.now();
      clearTimeout(saveTimer);
      saveTimer = setTimeout(() => EF.store.put('projects', p), 700);
      refreshAll();
    }
    function restore(i) {
      hIdx = i;
      const arr = JSON.parse(history[i]);
      const meta = arr.pop()._meta;
      p.layers = arr;
      Object.assign(p, meta);
      if (sel && !layer(sel)) sel = null;
      player.resize();
      clearTimeout(saveTimer);
      saveTimer = setTimeout(() => EF.store.put('projects', p), 700);
      refreshAll();
      if (openSheet) openSheet.close();
    }

    const layer = (id) => p.layers.find((L) => L.id === id);
    const selL = () => (sel ? layer(sel) : null);
    const isActive = (L, t) => t >= L.start && t < L.start + L.dur;

    // ---------- Player ----------
    await Promise.all(p.layers.filter((L) => L.mediaId).map((L) => EF.media.load(L.mediaId)));
    const player = new EF.Player(canvas, () => p);
    player.onTime = (t) => { syncTime(t); };
    player.onPlay = (on) => { root.classList.toggle('playing', on); playBtn.innerHTML = icon(on ? 'pause' : 'play'); playBtn.firstElementChild.classList.add('swap'); };
    player.overlay = drawOverlay;
    const ro = new ResizeObserver(() => { player.resize(); layoutTimeline(); });
    ro.observe(prevBox);
    ro.observe(tl);

    function syncTime(t) {
      timeEl.innerHTML = `<b>${EF.fmtTime(t, true)}</b> / ${EF.fmtTime(player.duration())}`;
      applyScroll();
      updateKfBtn();
      if (openSheet && openSheet.onTime) openSheet.onTime(t);
    }

    function refreshAll() {
      $(root, '[data-a=undo]').disabled = hIdx <= 0;
      $(root, '[data-a=redo]').disabled = hIdx >= history.length - 1;
      $(root, '[data-a=export-cfg]').innerHTML = `${exportCfg.res.toUpperCase()} · ${exportCfg.fps}${icon('chevron-down')}`;
      renderTimeline();
      renderToolbar();
      player.invalidate();
      syncTime(player.time);
    }

    // ---------- Overlay (selection box on the preview) ----------
    function drawOverlay(ctx, s) {
      const L = selL();
      if (!L || !EF.isVisual(L) || !isActive(L, player.time) || player.playing) return;
      const P = EF.propsAt(L, player.time - L.start, p);
      const box = EF.layerBox(L, p, EF.media.src(L), ctx);
      if (!box) return;
      const [bw, bh] = box;
      ctx.save();
      ctx.setTransform(s, 0, 0, s, 0, 0);
      ctx.translate(P.x, P.y);
      ctx.rotate((P.rot * Math.PI) / 180);
      const w = bw * P.scale, hh = bh * P.scale, lw = 2 / s;
      ctx.strokeStyle = 'rgba(255,255,255,.95)'; ctx.lineWidth = lw;
      ctx.strokeRect(-w / 2, -hh / 2, w, hh);
      ctx.fillStyle = '#fff';
      for (const [x, y] of [[-w / 2, -hh / 2], [w / 2, -hh / 2], [-w / 2, hh / 2], [w / 2, hh / 2]]) {
        ctx.beginPath(); ctx.arc(x, y, 7 / s, 0, Math.PI * 2); ctx.fill();
      }
      ctx.restore();
    }

    // ---------- Preview gestures: drag to move, pinch to scale + rotate ----------
    const pts = new Map();
    let pg = null;
    function designPt(e) {
      const r = canvas.getBoundingClientRect();
      return [(e.clientX - r.left) / player.cssScale, (e.clientY - r.top) / player.cssScale];
    }
    function hitTest(x, y) {
      const t = player.time;
      const list = p.layers.filter((L) => EF.isVisual(L) && isActive(L, t)).sort((a, b) => b.track - a.track || b.start - a.start);
      for (const L of list) {
        const P = EF.propsAt(L, t - L.start, p);
        const box = EF.layerBox(L, p, EF.media.src(L), player.ctx);
        if (!box) continue;
        const a = (-P.rot * Math.PI) / 180, dx = x - P.x, dy = y - P.y;
        const lx = (dx * Math.cos(a) - dy * Math.sin(a)) / P.scale, ly = (dx * Math.sin(a) + dy * Math.cos(a)) / P.scale;
        if (Math.abs(lx) <= box[0] / 2 && Math.abs(ly) <= box[1] / 2) return L;
      }
      return null;
    }
    prevBox.addEventListener('pointerdown', (e) => {
      prevBox.setPointerCapture(e.pointerId);
      pts.set(e.pointerId, designPt(e));
      player.pause();
      if (pts.size === 1) {
        const [x, y] = pts.get(e.pointerId);
        const hit = hitTest(x, y);
        const cur = selL();
        const keepCur = cur && isActive(cur, player.time) && hit && hit.id === cur.id;
        let target = keepCur ? cur : hit;
        pg = { mode: 'pending', x0: x, y0: y, target: target ? target.id : null, moved: false };
        if (target && target.id !== sel) { sel = target.id; renderTimeline(); renderToolbar(); player.invalidate(); }
        if (target) startTransform(target);
      } else if (pts.size === 2 && pg && pg.target) {
        startTransform(layer(pg.target));
        pg.mode = 'pinch';
      }
    });
    function startTransform(L) {
      const lt = player.time - L.start;
      const [a, b] = [...pts.values()];
      pg.base = { x: EF.valueAt(L, 'x', lt), y: EF.valueAt(L, 'y', lt), scale: EF.valueAt(L, 'scale', lt), rot: EF.valueAt(L, 'rot', lt) };
      pg.start = [...pts.values()].map((q) => q.slice());
      if (b) { pg.d0 = Math.hypot(b[0] - a[0], b[1] - a[1]); pg.a0 = Math.atan2(b[1] - a[1], b[0] - a[0]); pg.m0 = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2]; }
    }
    prevBox.addEventListener('pointermove', (e) => {
      if (!pts.has(e.pointerId) || !pg) return;
      pts.set(e.pointerId, designPt(e));
      const L = pg.target && layer(pg.target);
      if (!L || !isActive(L, player.time)) return;
      const lt = player.time - L.start;
      const cur = [...pts.values()];
      if (pts.size === 1 && pg.mode !== 'pinch') {
        const dx = cur[0][0] - pg.start[0][0], dy = cur[0][1] - pg.start[0][1];
        if (pg.mode === 'pending' && Math.hypot(dx, dy) * player.cssScale > 4) pg.mode = 'move';
        if (pg.mode === 'move') {
          let nx = pg.base.x + dx, ny = pg.base.y + dy;
          // Soft snap to canvas centre lines.
          if (Math.abs(nx - p.w / 2) < 12 / player.cssScale) nx = p.w / 2;
          if (Math.abs(ny - p.h / 2) < 12 / player.cssScale) ny = p.h / 2;
          EF.writeProp(L, 'x', lt, nx);
          EF.writeProp(L, 'y', lt, ny);
          pg.moved = true;
          player.invalidate();
        }
      } else if (pts.size >= 2 && pg.d0) {
        const [a, b] = cur;
        const d = Math.hypot(b[0] - a[0], b[1] - a[1]), ang = Math.atan2(b[1] - a[1], b[0] - a[0]);
        const m = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
        let rot = pg.base.rot + ((ang - pg.a0) * 180) / Math.PI;
        const snapped = Math.round(rot / 90) * 90;
        if (Math.abs(rot - snapped) < 3) rot = snapped;
        EF.writeProp(L, 'scale', lt, EF.clamp(pg.base.scale * (d / pg.d0), 0.02, 40));
        EF.writeProp(L, 'rot', lt, rot);
        EF.writeProp(L, 'x', lt, pg.base.x + m[0] - pg.m0[0]);
        EF.writeProp(L, 'y', lt, pg.base.y + m[1] - pg.m0[1]);
        pg.moved = true;
        player.invalidate();
      }
    });
    const endPreview = (e) => {
      if (!pts.has(e.pointerId)) return;
      pts.delete(e.pointerId);
      if (!pg) return;
      if (pts.size === 1 && pg.mode === 'pinch' && pg.target) {
        // Continue as a one-finger move from the remaining finger.
        startTransform(layer(pg.target));
        pg.mode = 'move';
        return;
      }
      if (pts.size === 0) {
        if (pg.moved) commit();
        else if (!pg.target && sel) { sel = null; renderTimeline(); renderToolbar(); player.invalidate(); }
        pg = null;
        if (openSheet && openSheet.onTime) openSheet.onTime(player.time);
      }
    };
    prevBox.addEventListener('pointerup', endPreview);
    prevBox.addEventListener('pointercancel', endPreview);

    // ---------- Timeline ----------
    function tracksInUse() {
      const vis = new Set([0]), aud = new Set();
      for (const L of p.layers) (L.type === 'audio' ? aud : vis).add(L.track);
      return [[...vis].sort((a, b) => b - a), [...aud].sort((a, b) => a - b)];
    }
    function maxVisualTrack() { return p.layers.filter((L) => L.type !== 'audio').reduce((m, L) => Math.max(m, L.track), 0); }

    function renderTimeline() {
      rowsEl.innerHTML = '';
      rowsMeta = [];
      const [vis, aud] = tracksInUse();
      let top = 6;
      const addRow = (track) => {
        const main = track === 0;
        const row = h(`<div class="tl-row ${main ? 'main' : ''}" data-track="${track}"></div>`);
        const hgt = main ? 58 : 50;
        rowsMeta.push({ track, top, height: hgt });
        top += hgt + 6;
        for (const L of p.layers.filter((q) => q.track === track)) {
          row.appendChild(clipEl(L));
          if (L.type !== 'audio' && EF.prevClip(p, L)) {
            const tb = h(`<button class="trans-btn ${L.trans && L.trans.type ? 'on' : ''}" data-trans="${L.id}" aria-label="Transisi">${icon(L.trans && L.trans.type ? 'blend' : 'plus')}</button>`);
            tb.style.left = L.start * pps + 'px';
            row.appendChild(tb);
          }
        }
        if (main) {
          const add = h(`<button class="tl-add" aria-label="Tambah ke track utama">${icon('plus')}</button>`);
          add.style.left = Math.max(EF.projectDuration(p), lastEnd(0)) * pps + 14 + 'px';
          add.onclick = () => addMedia('main');
          row.appendChild(add);
        }
        rowsEl.appendChild(row);
      };
      vis.forEach(addRow);
      aud.forEach(addRow);
      layoutTimeline();
    }
    function lastEnd(track) { return p.layers.filter((L) => L.track === track).reduce((m, L) => Math.max(m, L.start + L.dur), 0); }

    function clipEl(L) {
      const info = L.mediaId && EF.media.get(L.mediaId);
      const cls = ['clip', L.type, L.id === sel ? 'sel' : '', L.slot && !L.mediaId ? 'slot' : ''].join(' ');
      const ic = { image: 'image', video: 'film', text: 'type', shape: 'shapes', audio: 'music' }[L.type];
      const label = L.type === 'text' ? L.text : L.slot ? (L.slotLabel || 'Slot') + (L.mediaId ? '' : ' (kosong)') : L.name;
      const el = h(`<div class="${cls}" data-id="${L.id}"><div class="lab">${icon(L.slot ? 'replace' : ic)}${esc(label)}</div>
        <div class="h l" data-h="l"></div><div class="h r" data-h="r"></div></div>`);
      el.style.left = L.start * pps + 'px';
      el.style.width = Math.max(4, L.dur * pps) + 'px';
      if (info && info.thumb && (L.type === 'image' || L.type === 'video')) el.style.backgroundImage = `url(${info.thumb})`;
      if (info && info.audio && (L.type === 'audio' || L.type === 'video')) el.appendChild(waveCanvas(L, info.audio));
      if ((L.speed || 1) !== 1 || L.curve) el.appendChild(h(`<div class="spd">${L.curve ? 'Kurva' : (+L.speed.toFixed(2)) + 'x'}</div>`));
      if (L.type === 'audio' && info && info.audio) {
        for (const bt of beatsOf(L)) { const k = h(`<div class="beat"></div>`); k.style.left = (bt - L.start) * pps + 'px'; el.appendChild(k); }
      }
      if (L.effects.length) {
        const d = h(`<div class="fxdot"></div>`);
        L.effects.slice(0, 4).forEach(() => d.appendChild(document.createElement('i')));
        el.appendChild(d);
      }
      if (L.id === sel) for (const t of EF.keyTimes(L)) {
        if (t < -1e-3 || t > L.dur + 1e-3) continue;
        const k = h(`<div class="kf"></div>`);
        k.style.left = t * pps + 'px';
        el.appendChild(k);
      }
      return el;
    }
    function waveCanvas(L, a) {
      const w = Math.min(4000, Math.max(4, Math.round(L.dur * pps))), hh = 24;
      const c = document.createElement('canvas');
      c.width = w; c.height = hh; c.style.width = w + 'px';
      const x = c.getContext('2d');
      x.fillStyle = L.type === 'audio' ? '#5FE39A' : 'rgba(255,255,255,.55)';
      for (let i = 0; i < w; i += 2) {
        const t = L.trimIn + (i / w) * L.dur;
        const v = a.peaks[Math.floor(t * a.rate)] || 0;
        const bh = Math.max(1, v * hh);
        x.fillRect(i, hh - bh, 1.4, bh);
      }
      return c;
    }

    function layoutTimeline() {
      const vw = tl.clientWidth;
      const bodyH = tl.clientHeight - 24;
      const total = rowsMeta.length ? rowsMeta[rowsMeta.length - 1].top + rowsMeta[rowsMeta.length - 1].height + 10 : 0;
      scrollY = EF.clamp(scrollY, 0, Math.max(0, total - bodyH));
      rowsEl.style.width = (player.duration() + 30) * pps + 'px';
      const dpr = window.devicePixelRatio || 1;
      rulerCv.width = Math.round(vw * dpr); rulerCv.height = Math.round(24 * dpr);
      applyScroll();
    }
    function applyScroll() {
      const vw = tl.clientWidth;
      const off = vw / 2 - player.time * pps;
      rowsEl.style.transform = `translate3d(${off}px, ${-scrollY}px, 0)`;
      drawRuler(off);
    }
    function drawRuler(off) {
      const c = rulerCv, x = c.getContext('2d'), dpr = c.width / Math.max(1, tl.clientWidth);
      x.setTransform(dpr, 0, 0, dpr, 0, 0);
      x.clearRect(0, 0, c.width, c.height);
      const steps = [0.1, 0.25, 0.5, 1, 2, 5, 10, 30, 60];
      const major = steps.find((s) => s * pps >= 70) || 60;
      const minor = major / (major >= 1 ? 2 : 5);
      const t0 = Math.max(0, -off / pps), t1 = (tl.clientWidth - off) / pps;
      x.fillStyle = '#5c5c66'; x.font = '600 10px Inter, sans-serif'; x.textAlign = 'center';
      for (let t = Math.floor(t0 / minor) * minor; t <= t1; t += minor) {
        const px = off + t * pps;
        const isMajor = Math.abs(t / major - Math.round(t / major)) < 1e-6;
        x.fillRect(px, isMajor ? 15 : 18, 1, isMajor ? 9 : 6);
        if (isMajor) x.fillText(major < 1 ? t.toFixed(major < 0.5 ? 2 : 1) + 's' : EF.fmtTime(t), px, 11);
      }
    }

    // Timeline gestures
    const tpts = new Map();
    let tg = null, inertia = 0;
    function rowAtY(clientY) {
      const r = tl.getBoundingClientRect();
      const y = clientY - r.top - 24 + scrollY;
      for (const m of rowsMeta) if (y >= m.top - 3 && y < m.top + m.height + 3) return m;
      return y < (rowsMeta[0] ? rowsMeta[0].top : 0) ? { track: 'new' } : null;
    }
    // Beat times (project time) of an audio layer, cached per media file.
    const beatCache = new Map();
    function beatsOf(L) {
      const info = EF.media.get(L.mediaId);
      if (!info || !info.audio) return [];
      if (!beatCache.has(L.mediaId)) beatCache.set(L.mediaId, EF.detectBeats(info.audio));
      return beatCache.get(L.mediaId).filter((b) => b >= L.trimIn && b <= L.trimIn + EF.srcSpan(L)).map((b) => L.start + (b - L.trimIn) / (L.speed || 1));
    }
    function allBeats() { return p.layers.filter((L) => L.type === 'audio').flatMap(beatsOf).sort((a, b) => a - b); }
    let lastSnap = null;
    function snapTime(t, exclude) {
      const pts2 = [player.time, 0];
      for (const L of p.layers) if (L.id !== exclude) pts2.push(L.start, L.start + L.dur);
      if (p.beatSnap !== false) pts2.push(...allBeats());
      let best = t, bd = 10 / pps;
      for (const q of pts2) if (Math.abs(q - t) < bd) { bd = Math.abs(q - t); best = q; }
      if (best !== t) { snapEl.style.display = 'block'; snapEl.style.left = tl.clientWidth / 2 + (best - player.time) * pps + 'px'; }
      // A short tick when a clip edge locks onto a snap point, like CapCut.
      if (best !== t && best !== lastSnap) UI.haptic(6);
      lastSnap = best !== t ? best : null;
      return best;
    }
    function overlaps(L, track, start, dur) {
      return p.layers.some((q) => q.id !== L.id && q.track === track && start < q.start + q.dur - 1e-3 && q.start < start + dur - 1e-3);
    }

    tl.addEventListener('pointerdown', (e) => {
      const tb = e.target.closest('.trans-btn');
      if (tb) { e.stopPropagation(); player.pause(); sel = tb.dataset.trans; renderTimeline(); renderToolbar(); transSheet(layer(sel)); return; }
      cancelAnimationFrame(inertia);
      tl.setPointerCapture(e.pointerId);
      tpts.set(e.pointerId, [e.clientX, e.clientY]);
      if (tpts.size === 2) {
        clearTimeout(tg && tg.lp);
        if (tg && tg.el) tg.el.classList.remove('drag');
        const [a, b] = [...tpts.values()];
        tg = { mode: 'pinch', d0: Math.abs(a[0] - b[0]) || 1, pps0: pps };
        return;
      }
      player.pause();
      const clip = e.target.closest('.clip');
      const handle = e.target.closest('.h');
      tg = { mode: 'pending', x0: e.clientX, y0: e.clientY, t0: player.time, sy0: scrollY, last: [[e.clientX, performance.now()]] };
      if (clip) {
        tg.id = clip.dataset.id; tg.el = clip;
        const L = layer(tg.id);
        tg.orig = { start: L.start, dur: L.dur, trimIn: L.trimIn, track: L.track, kf: EF.clone(L.kf) };
        if (handle && tg.id === sel) { tg.mode = 'trim'; tg.side = handle.dataset.h; return; }
        tg.lp = setTimeout(() => {
          if (tg && tg.mode === 'pending') {
            tg.mode = 'drag';
            UI.haptic(18);
            if (tg.id !== sel) { sel = tg.id; renderTimeline(); renderToolbar(); tg.el = rowsEl.querySelector(`[data-id="${tg.id}"]`); }
            tg.el.classList.add('drag');
          }
        }, 320);
      }
    });
    tl.addEventListener('pointermove', (e) => {
      if (!tpts.has(e.pointerId) || !tg) return;
      tpts.set(e.pointerId, [e.clientX, e.clientY]);
      if (tg.mode === 'pinch') {
        const [a, b] = [...tpts.values()];
        if (!b) return;
        pps = EF.clamp(tg.pps0 * (Math.abs(a[0] - b[0]) / tg.d0), 6, 900);
        renderTimeline();
        return;
      }
      const dx = e.clientX - tg.x0, dy = e.clientY - tg.y0;
      if (tg.mode === 'pending' && Math.hypot(dx, dy) > 7) {
        clearTimeout(tg.lp);
        tg.mode = Math.abs(dx) >= Math.abs(dy) ? 'pan' : 'vpan';
      }
      if (tg.mode === 'pan') {
        player.seek(tg.t0 - dx / pps);
        tg.last.push([e.clientX, performance.now()]);
        if (tg.last.length > 5) tg.last.shift();
      } else if (tg.mode === 'vpan') {
        scrollY = tg.sy0 - dy;
        layoutTimeline();
      } else if (tg.mode === 'trim') {
        const L = layer(tg.id), o = tg.orig, d = dx / pps;
        const info = L.mediaId && EF.media.get(L.mediaId);
        const srcDur = info && (L.type === 'video' || L.type === 'audio') ? info.dur : Infinity;
        if (tg.side === 'l') {
          let ns = snapTime(o.start + d, L.id);
          let delta = ns - o.start;
          delta = Math.max(delta, -o.start, -(isFinite(srcDur) ? o.trimIn / (L.speed || 1) : Infinity));
          delta = Math.min(delta, o.dur - MIN_DUR);
          L.start = o.start + delta; L.dur = o.dur - delta;
          if (L.type === 'video' || L.type === 'audio') L.trimIn = Math.max(0, o.trimIn + delta * (L.speed || 1));
          L.kf = EF.clone(o.kf);
          for (const pr in L.kf) for (const q of L.kf[pr]) q.t -= delta;
        } else {
          let ne = snapTime(o.start + o.dur + d, L.id);
          L.dur = EF.clamp(ne - o.start, MIN_DUR, isFinite(srcDur) ? (srcDur - o.trimIn) / ((L.speed || 1) * (L.curve ? EF.curveAvg(L.curve) : 1)) : 3600);
        }
        tg.el.style.left = L.start * pps + 'px';
        tg.el.style.width = L.dur * pps + 'px';
        tg.moved = true;
        player.invalidate();
      } else if (tg.mode === 'drag') {
        const L = layer(tg.id), o = tg.orig;
        const ns = Math.max(0, snapTime(o.start + dx / pps, L.id));
        const ne = snapTime(ns + o.dur, L.id);
        L.start = Math.max(0, ns !== o.start + dx / pps ? ns : ne - o.dur);
        tg.el.style.left = L.start * pps + 'px';
        tg.el.style.transform = `translateY(${dy}px) scale(1.03)`;
        tg.row = rowAtY(e.clientY);
        tg.moved = true;
      }
    });
    const endTl = (e) => {
      if (!tpts.has(e.pointerId)) return;
      tpts.delete(e.pointerId);
      snapEl.style.display = 'none';
      if (!tg) return;
      if (tg.mode === 'pinch') { if (tpts.size === 0) tg = null; else tg = { mode: 'done' }; return; }
      if (tpts.size) return;
      clearTimeout(tg.lp);
      const g = tg;
      tg = null;
      if (g.mode === 'pending') {
        if (g.id) { if (sel !== g.id) { sel = g.id; renderTimeline(); renderToolbar(); player.invalidate(); } }
        else if (sel) { sel = null; renderTimeline(); renderToolbar(); player.invalidate(); }
      } else if (g.mode === 'pan') {
        const a = g.last[0], b = g.last[g.last.length - 1];
        let v = b[1] - a[1] > 0 ? (b[0] - a[0]) / (b[1] - a[1]) : 0; // px per ms
        let prev = performance.now();
        const step = (now) => {
          const dt = now - prev; prev = now;
          v *= Math.pow(0.994, dt);
          if (Math.abs(v) < 0.02) return;
          player.seek(player.time - (v * dt) / pps);
          inertia = requestAnimationFrame(step);
        };
        if (Math.abs(v) > 0.15) inertia = requestAnimationFrame(step);
      } else if (g.mode === 'trim') {
        if (g.moved) { if (p.magnetic) pack(0); commit(); }
      } else if (g.mode === 'drag') {
        const L = layer(g.id), o = g.orig;
        let track = o.track;
        if (g.row) {
          if (g.row.track === 'new') track = L.type === 'audio' ? AUDIO_TRACK : maxVisualTrack() + 1;
          else if ((g.row.track >= AUDIO_TRACK) === (L.type === 'audio')) track = g.row.track;
        }
        if (p.magnetic && track === 0 && o.track === 0) {
          // Main track is magnetic: dropping reorders clips instead of leaving gaps.
          const others = p.layers.filter((q) => q.track === 0 && q.id !== L.id).sort((a, b) => a.start - b.start);
          const center = L.start + L.dur / 2;
          let idx = others.findIndex((q) => center < q.start + q.dur / 2);
          if (idx < 0) idx = others.length;
          others.splice(idx, 0, L);
          let t = 0;
          for (const q of others) { q.start = t; t += q.dur; }
          commit();
        } else if (overlaps(L, track, L.start, L.dur)) {
          L.start = o.start; L.track = o.track;
          UI.toast('Bertabrakan dengan klip lain');
          refreshAll();
        } else {
          L.track = track;
          if (p.magnetic && o.track === 0) pack(0);
          if (p.magnetic && track === 0) pack(0);
          commit();
        }
      }
    };
    tl.addEventListener('pointerup', endTl);
    tl.addEventListener('pointercancel', endTl);

    function pack(track) {
      let t = 0;
      for (const q of p.layers.filter((q) => q.track === track).sort((a, b) => a.start - b.start)) { q.start = t; t += q.dur; }
    }

    // ---------- Actions ----------
    async function addMedia(mode, files) {
      files = files || await UI.pickFiles(mode === 'audio' ? 'audio/*' : 'image/*,video/*', true);
      if (!files.length) return;
      const prog = UI.progress('Mengimpor media…');
      prog.onCancel(() => {});
      try {
        let i = 0;
        for (const f of files) {
          prog.set(i++ / files.length, null, 'Mengimpor ' + f.name);
          const id = await EF.store.addMedia(f, f.name);
          const info = await EF.media.load(id);
          if (info.missing) { UI.toast('Gagal membaca ' + f.name); continue; }
          const kind = info.kind;
          const dur = kind === 'image' ? 3 : Math.max(MIN_DUR, info.dur || 3);
          if (kind === 'audio' || mode === 'audio') {
            const track = trackForRange(AUDIO_TRACK, player.time, dur, true);
            p.layers.push(EF.newLayer(p, 'audio', { mediaId: id, name: f.name.replace(/\.[^.]+$/, ''), start: player.time, dur, track }));
          } else if (mode === 'main') {
            // First picture in an empty project sets the frame shape.
            if (!p.layers.some((q) => q.type === 'image' || q.type === 'video') && info.w && info.h) setFrame(...EF.frameFor(info.w, info.h));
            p.layers.push(EF.newLayer(p, kind, { mediaId: id, name: f.name.replace(/\.[^.]+$/, ''), start: lastEnd(0), dur, track: 0, fit: EF.fitFor(p, info.w, info.h) }));
          } else {
            const L = EF.newLayer(p, kind, { mediaId: id, name: f.name.replace(/\.[^.]+$/, ''), start: player.time, dur, track: maxVisualTrack() + 1, scale: 0.6 });
            p.layers.push(L);
            sel = L.id;
          }
        }
      } finally { prog.close(); }
      commit();
    }
    function trackForRange(base, start, dur, audio) {
      for (let t = base; t < base + 50; t++) if (!p.layers.some((q) => q.track === t && (q.type === 'audio') === audio && start < q.start + q.dur && q.start < start + dur)) return t;
      return base;
    }

    function addText() {
      const L = EF.newLayer(p, 'text', { start: player.time, dur: 3, track: maxVisualTrack() + 1 });
      p.layers.push(L);
      sel = L.id;
      commit();
      textSheet(L, true);
    }
    function addShape() {
      const L = EF.newLayer(p, 'shape', { start: player.time, dur: 3, track: maxVisualTrack() + 1 });
      p.layers.push(L);
      sel = L.id;
      commit();
      shapeSheet(L);
    }

    function splitKf(L, at) {
      const A = EF.clone(L.kf), B = {};
      for (const pr in L.kf) {
        const v = EF.valueAt(L, pr, at);
        const ease = (L.kf[pr].filter((q) => q.t <= at).pop() || L.kf[pr][0]).ease;
        A[pr] = L.kf[pr].filter((q) => q.t < at - 1e-4).concat([{ t: at, v, ease }]);
        B[pr] = [{ t: 0, v, ease }].concat(L.kf[pr].filter((q) => q.t > at + 1e-4).map((q) => ({ ...q, t: q.t - at })));
      }
      return [A, B];
    }
    function split(silent) {
      const L = selL();
      if (!L) return;
      const lt = player.time - L.start;
      if (lt < MIN_DUR || lt > L.dur - MIN_DUR) { UI.toast('Taruh playhead di tengah klip'); return; }
      const B = EF.clone(L);
      const [ka, kb] = splitKf(L, lt);
      B.id = EF.uid(); B.start = player.time; B.dur = L.dur - lt; B.kf = kb;
      if (L.reverse) { B.trimIn = L.trimIn; L.trimIn += (L.dur - lt) * (L.speed || 1); }
      else if (L.type === 'video' || L.type === 'audio') B.trimIn = EF.srcTime(L, lt);
      if (L.curve) { const u = lt / L.dur; B.curve = EF.sliceCurve(L.curve, u, 1); L.curve = EF.sliceCurve(L.curve, 0, u); }
      B.trans = null;
      B.effects = B.effects.map((e) => ({ ...e, id: EF.uid() }));
      L.dur = lt; L.kf = ka;
      p.layers.splice(p.layers.indexOf(L) + 1, 0, B);
      sel = B.id;
      if (!silent) commit();
      return B;
    }
    function remove() {
      const L = selL();
      if (!L) return;
      p.layers.splice(p.layers.indexOf(L), 1);
      if (p.magnetic && L.track === 0) pack(0);
      sel = null;
      commit();
    }
    function duplicate() {
      const L = selL();
      if (!L) return;
      const D = EF.clone(L);
      D.id = EF.uid();
      D.start = L.start + L.dur;
      if (overlaps(D, D.track, D.start, D.dur)) {
        if (p.magnetic && L.track === 0) {
          for (const q of p.layers) if (q.track === 0 && q.start >= D.start - 1e-3) q.start += D.dur;
        } else {
          D.start = L.start;
          D.track = L.type === 'audio' ? trackForRange(AUDIO_TRACK, D.start, D.dur, true) : maxVisualTrack() + 1;
        }
      }
      p.layers.push(D);
      sel = D.id;
      commit();
    }
    function moveTrack(dir) {
      const L = selL();
      if (!L || L.type === 'audio') return;
      const target = L.track + dir;
      if (target < 0) {
        for (const q of p.layers) if (q !== L && q.type !== 'audio') q.track += 1;
        L.track = 0;
      } else if (!overlaps(L, target, L.start, L.dur)) {
        L.track = target;
      } else if (dir > 0) {
        for (const q of p.layers) if (q !== L && q.type !== 'audio' && q.track > target) q.track += 1;
        L.track = target + 1;
      } else {
        for (const q of p.layers) if (q !== L && q.type !== 'audio' && q.track >= target) q.track += 1;
        L.track = target;
      }
      commit();
      UI.toast(dir > 0 ? 'Dipindah ke atas' : 'Dipindah ke bawah', 1000);
    }
    async function replaceMedia() {
      const L = selL();
      if (!L) return;
      const [f] = await UI.pickFiles('image/*,video/*', false);
      if (!f) return;
      const id = await EF.store.addMedia(f, f.name);
      const info = await EF.media.load(id);
      if (info.missing) return UI.toast('Gagal membaca file');
      L.mediaId = id; L.type = info.kind === 'video' ? 'video' : 'image'; L.trimIn = 0;
      if (L.type === 'video' && info.dur < L.dur) L.dur = info.dur;
      commit();
    }

    function toggleKeyframeAll() {
      const L = selL();
      if (!L || !EF.isVisual(L) || !isActive(L, player.time)) { UI.toast('Pilih klip dan taruh playhead di atasnya'); return; }
      const lt = player.time - L.start;
      const any = EF.ANIM_PROPS.some((pr) => EF.hasKeyAt(L, pr, lt));
      if (any) for (const pr of EF.ANIM_PROPS) EF.removeKey(L, pr, lt);
      else for (const pr of ['x', 'y', 'scale', 'rot', 'opacity']) EF.setKey(L, pr, lt, EF.valueAt(L, pr, lt));
      UI.haptic();
      commit();
    }
    function updateKfBtn() {
      const L = selL();
      const show = L && EF.isVisual(L);
      kfBtn.style.visibility = show ? 'visible' : 'hidden';
      if (!show) return;
      const lt = player.time - L.start;
      kfBtn.classList.toggle('on', isActive(L, player.time) && EF.ANIM_PROPS.some((pr) => EF.hasKeyAt(L, pr, lt)));
    }
    function jumpKey(dir) {
      const L = selL();
      if (!L) return;
      const times = EF.keyTimes(L).map((t) => t + L.start);
      const t = player.time;
      const next = dir > 0 ? times.find((q) => q > t + 1e-3) : times.reverse().find((q) => q < t - 1e-3);
      if (next != null) player.seek(next);
    }

    // ---------- Toolbar ----------
    function tool(id, ic, label, extra = '') { return `<button class="tool ${extra}" data-t="${id}">${icon(ic)}<span>${label}</span></button>`; }
    let tbMode = null;
    function renderToolbar() {
      const L = selL();
      let html = '';
      if (!L) {
        html = tool('media', 'image', 'Overlay') + tool('main', 'film', 'Media') + tool('audio', 'music', 'Audio') + tool('text', 'type', 'Teks') +
          tool('shape', 'shapes', 'Bentuk') + tool('sticker', 'smile', 'Stiker') + tool('voice', 'mic', 'Rekam suara') + tool('ratio', 'proportions', 'Rasio') + tool('bg', 'paint-bucket', 'Latar') + tool('preset', 'save', 'Preset') + tool('help', 'book-open', 'Tutorial');
      } else if (L.type === 'audio') {
        html = tool('back', 'chevron-left', '', 'back') + tool('split', 'scissors', 'Split') + tool('speed', 'gauge', 'Speed') + tool('volume', 'volume-2', 'Volume') +
          tool('reverse', 'rewind', L.reverse ? 'Reverse ✓' : 'Reverse', L.reverse ? 'on' : '') + tool('beat', 'music', 'Beat') + tool('dup', 'copy', 'Duplikat') + tool('del', 'trash-2', 'Hapus', 'danger');
      } else {
        const vid = L.type === 'video', pic = vid || L.type === 'image';
        html = tool('back', 'chevron-left', '', 'back') + (pic ? tool('ai', 'brain', 'AI', L.reframe || L.faceBlur || L.removeBg ? 'on' : '') : '') + tool('split', 'scissors', 'Split') + (vid && L.freeze == null ? tool('speed', 'gauge', 'Speed') : '') +
          (vid ? tool('freeze', 'snowflake', 'Freeze') + (L.freeze == null ? tool('reverse', 'rewind', L.reverse ? 'Reverse ✓' : 'Reverse', L.reverse ? 'on' : '') + tool('extract', 'audio-lines', 'Ekstrak audio') : '') : '') +
          (pic ? tool('crop', 'crop', 'Crop') + tool('chroma', 'pipette', 'Hapus latar', L.chroma || L.removeBg ? 'on' : '') + tool('canvas', 'frame', 'Kanvas', L.bgBlur > 0 ? 'on' : '') : '') +
          tool('anim', 'wand-sparkles', 'Animasi') +
          tool('fx', 'sparkles', 'Efek') + tool('transform', 'move', 'Transform') + tool('ease', 'spline', 'Easing') +
          (L.type === 'text' ? tool('textedit', 'text-cursor-input', 'Edit Teks') : '') +
          (L.type === 'shape' ? tool('shapeedit', 'shapes', 'Bentuk') : '') +
          tool('filter', 'palette', 'Filter') + tool('adjust', 'sliders-horizontal', 'Sesuaikan') +
          (L.type === 'video' ? tool('volume', 'volume-2', 'Volume') : '') +
          tool('mask', 'circle', 'Mask') + tool('blend', 'blend', 'Blend') +
          (L.type === 'image' || L.type === 'video' ? tool('replace', 'replace', 'Ganti') + tool('slot', 'layout-template', L.slot ? 'Slot ✓' : 'Jadi Slot', L.slot ? 'on' : '') : '') +
          tool('copystyle', 'clipboard-copy', 'Salin gaya') + (EF.styleClip ? tool('pastestyle', 'clipboard-paste', 'Tempel gaya') : '') +
          tool('up', 'arrow-up-down', 'Urutan') + tool('dup', 'copy', 'Duplikat') + tool('del', 'trash-2', 'Hapus', 'danger');
      }
      toolbar.innerHTML = html;
      // Slide only when switching between the main tools and a clip's tools.
      const mode = !L ? 'root' : L.type === 'audio' ? 'audio' : 'clip';
      if (tbMode && mode !== tbMode) {
        toolbar.scrollLeft = 0;
        toolbar.classList.remove('tb-fwd', 'tb-back');
        void toolbar.offsetWidth;
        toolbar.classList.add(mode === 'root' ? 'tb-back' : 'tb-fwd');
      }
      tbMode = mode;
      updateKfBtn();
    }
    toolbar.addEventListener('click', (e) => {
      const b = e.target.closest('[data-t]');
      if (!b) return;
      const L = selL();
      player.pause();
      lastTool = b; lastToolAt = performance.now();
      switch (b.dataset.t) {
        case 'back': sel = null; renderTimeline(); renderToolbar(); player.invalidate(); break;
        case 'media': addMedia('overlay'); break;
        case 'main': addMedia('main'); break;
        case 'audio': addMedia('audio'); break;
        case 'text': addText(); break;
        case 'shape': addShape(); break;
        case 'ratio': ratioSheet(); break;
        case 'bg': bgSheet(); break;
        case 'preset': presetSheet(); break;
        case 'help': EF.app.tutorial(); break;
        case 'split': split(); break;
        case 'del': remove(); break;
        case 'dup': duplicate(); break;
        case 'replace': replaceMedia(); break;
        case 'slot': L.slot = !L.slot; if (L.slot) L.slotLabel = L.slotLabel || 'Foto'; commit(); UI.toast(L.slot ? 'Klip jadi slot template' : 'Slot dilepas', 1200); break;
        case 'up': orderSheet(); break;
        case 'anim': animSheet(L); break;
        case 'fx': fxSheet(L); break;
        case 'transform': transformSheet(L); break;
        case 'ease': easeSheet(L); break;
        case 'filter': filterSheet(L); break;
        case 'adjust': adjustSheet(L); break;
        case 'volume': volumeSheet(L); break;
        case 'blend': blendSheet(L); break;
        case 'textedit': textSheet(L); break;
        case 'shapeedit': shapeSheet(L); break;
        case 'speed': speedSheet(L); break;
        case 'mask': maskSheet(L); break;
        case 'beat': beatSheet(L); break;
        case 'sticker': stickerSheet(); break;
        case 'voice': voiceSheet(); break;
        case 'freeze': freezeFrame(); break;
        case 'reverse': toggleReverse(L); break;
        case 'extract': extractAudio(L); break;
        case 'ai': aiSheet(L); break;
        case 'crop': cropSheet(L); break;
        case 'chroma': chromaSheet(L); break;
        case 'canvas': canvasSheet(L); break;
        case 'copystyle': copyStyle(L); break;
        case 'pastestyle': pasteStyle(L); break;
      }
    });

    // ---------- Sheets ----------
    let lastTool = null, lastToolAt = 0;
    function sheet(title, build, opts = {}) {
      if (openSheet) openSheet.close();
      const from = performance.now() - lastToolAt < 400 ? lastTool : null;
      lastTool = null;
      const s = UI.sheet(title, build, Object.assign({ parent: root, from, onClose: () => { if (openSheet === s) openSheet = null; } }, opts));
      openSheet = s;
      return s;
    }
    const lt = (L) => EF.clamp(player.time - L.start, 0, L.dur);

    function propSlider(L, pr, label, min, max, fmt, s) {
      const state = () => (EF.hasKeyAt(L, pr, lt(L)) ? 'on' : L.kf[pr] ? 'has' : '');
      const el = UI.slider({
        label, min, max, value: EF.valueAt(L, pr, lt(L)), fmt,
        onInput: (v) => { EF.writeProp(L, pr, lt(L), v); player.invalidate(); },
        onChange: () => commit(),
        kf: { state: state(), onToggle: () => {
          const t = lt(L);
          if (EF.hasKeyAt(L, pr, t)) EF.removeKey(L, pr, t); else EF.setKey(L, pr, t, EF.valueAt(L, pr, t));
          UI.haptic(); commit(); s.rebuild();
        } },
      });
      el.refresh = () => { el.set(EF.valueAt(L, pr, lt(L))); const k = $(el, '.sl-kf'); k.className = 'sl-kf ' + state(); };
      return el;
    }

    function transformSheet(L) {
      const s = sheet('Transform', (b, s) => {
        const sliders = [
          propSlider(L, 'x', 'Posisi X', -p.w * 0.5, p.w * 1.5, (v) => Math.round(v), s),
          propSlider(L, 'y', 'Posisi Y', -p.h * 0.5, p.h * 1.5, (v) => Math.round(v), s),
          propSlider(L, 'scale', 'Skala', 0.05, 5, (v) => Math.round(v * 100) + '%', s),
          propSlider(L, 'rot', 'Rotasi', -360, 360, (v) => Math.round(v) + '°', s),
          propSlider(L, 'opacity', 'Opasitas', 0, 1, (v) => Math.round(v * 100) + '%', s),
        ];
        sliders.forEach((x) => b.appendChild(x));
        s.onTime = () => sliders.forEach((x) => x.refresh());
        const qa = h(`<div class="qrow"><button class="btn ghost ${L.flipX ? 'on' : ''}" data-q="fx">${icon('flip-horizontal-2')}Balik H</button><button class="btn ghost ${L.flipY ? 'on' : ''}" data-q="fy">${icon('flip-vertical-2')}Balik V</button><button class="btn ghost" data-q="r90">${icon('rotate-cw-square')}Putar 90°</button></div>`);
        qa.onclick = (e) => {
          const q = e.target.closest('[data-q]');
          if (!q) return;
          if (q.dataset.q === 'fx') L.flipX = !L.flipX;
          if (q.dataset.q === 'fy') L.flipY = !L.flipY;
          if (q.dataset.q === 'r90') { const t = lt(L); EF.writeProp(L, 'rot', t, Math.round((EF.valueAt(L, 'rot', t) + 90) / 90) * 90); }
          UI.haptic(8); commit(); s.rebuild();
        };
        b.appendChild(qa);
        if (L.type === 'image' || L.type === 'video') {
          b.appendChild(h(`<div class="lbl">Isi bingkai</div>`));
          b.appendChild(UI.seg([['cover', 'Penuh (crop)'], ['contain', 'Utuh']], L.fit, (v) => { L.fit = v; commit(); }));
          b.appendChild(UI.slider({ label: 'Sudut bulat', min: 0, max: 400, value: L.radius, fmt: (v) => Math.round(v), onInput: (v) => { L.radius = v; player.invalidate(); }, onChange: commit }));
        }
        const reset = h(`<button class="btn ghost block" style="margin-top:10px">${icon('rotate-cw')}Reset transform</button>`);
        reset.onclick = () => {
          for (const pr of ['x', 'y', 'scale', 'rot', 'opacity']) delete L.kf[pr];
          Object.assign(L, { x: p.w / 2, y: p.h / 2, scale: 1, rot: 0, opacity: 1 });
          commit(); s.rebuild();
        };
        b.appendChild(reset);
        b.appendChild(h(`<div class="note">Tekan ◆ di samping nilai untuk keyframe properti itu. Kalau sudah ada keyframe, menggeser objek di preview otomatis membuat keyframe baru di posisi playhead.</div>`));
      });
    }

    function adjustSheet(L) {
      sheet('Sesuaikan', (b, s) => {
        const ad = L.adjust;
        for (const [k, label] of [['bri', 'Kecerahan'], ['con', 'Kontras'], ['sat', 'Saturasi'], ['hue', 'Hue'], ['temp', 'Suhu']]) {
          b.appendChild(UI.slider({ label, min: -1, max: 1, value: ad[k], fmt: (v) => Math.round(v * 100), onInput: (v) => { ad[k] = v; player.invalidate(); }, onChange: commit }));
        }
        const bl = propSlider(L, 'blur', 'Blur', 0, 80, (v) => Math.round(v), s);
        b.appendChild(bl);
        s.onTime = () => bl.refresh();
      });
    }

    function filterSheet(L) {
      sheet('Filter', (b, s) => {
        const info = L.mediaId && EF.media.get(L.mediaId);
        const thumb = info && info.thumb;
        const grid = h(`<div class="grid-tiles"></div>`);
        for (const k in EF.FILTERS) {
          const f = EF.filterString({ filter: { name: k, amount: 1 }, adjust: {} }, 0);
          const t = h(`<button class="tile ${L.filter.name === k ? 'on' : ''}"><div class="sq" style="${thumb ? `background-image:url(${thumb});` : 'background:linear-gradient(135deg,#FF6B6B,#4D96FF);'}filter:${f}"></div>${esc(EF.FILTERS[k].name)}</button>`);
          t.onclick = () => { L.filter.name = k; if (k !== 'none' && !L.filter.amount) L.filter.amount = 1; commit(); s.rebuild(); };
          grid.appendChild(t);
        }
        b.appendChild(grid);
        b.appendChild(UI.slider({ label: 'Kekuatan', min: 0, max: 1, value: L.filter.amount, fmt: (v) => Math.round(v * 100) + '%', onInput: (v) => { L.filter.amount = v; player.invalidate(); }, onChange: commit }));
      });
    }

    const FX_GROUPS = [
      ['Gerak', ['velocity', 'squash', 'shake', 'swing', 'bounce', 'pulse', 'spin', 'zoompulse', 'motionblur', 'flicker', 'strobe']],
      ['Tampilan', ['hd', 'smooth', 'gradient', 'glow', 'stroke', 'shadow', 'border', 'vignette', 'lightleak', 'invert']],
      ['Distorsi', ['rgbsplit', 'glitch', 'vhs', 'grain', 'pixelate', 'zoomblur', 'dirblur', 'mirror', 'flash']],
    ];
    let fxTab = 'fx';
    function fxSheet(L) {
      sheet('Efek', (b, s) => {
        b.appendChild(UI.seg([['fx', 'Efek'], ['mine', 'Efek saya']], fxTab, (v) => { fxTab = v; s.rebuild(); }));
        if (fxTab === 'mine') return myFxPane(L, b, s);
        for (const e of L.effects) {
          const def = EF.EFFECTS[e.type];
          if (!def) continue;
          const card = h(`<div class="fxcard"><div class="hd">${icon(def.icon)}<span class="grow">${esc(def.name)}</span><button class="iconbtn" data-del aria-label="Hapus">${icon('trash-2')}</button></div></div>`);
          $(card, '[data-del]').onclick = () => { L.effects.splice(L.effects.indexOf(e), 1); commit(); s.rebuild(); };
          for (const k in def.params) {
            const [, lo, hi, label, options] = def.params[k];
            const isBool = lo === 0 && hi === 1 && (k === 'fade' || k === 'pulse' || k === 'end');
            if (isBool || options) {
              card.appendChild(h(`<div class="lbl">${esc(label)}</div>`));
              const list = options ? options.map((o, i) => [i, o]) : [[0, 'Tidak'], [1, 'Ya']];
              card.appendChild(UI.seg(list, options ? Math.round(e[k]) : e[k] ? 1 : 0, (v) => { e[k] = v; commit(); }));
              continue;
            }
            card.appendChild(UI.slider({ label, min: lo, max: hi, step: hi - lo > 20 ? 1 : (hi - lo) / 100, value: e[k], onInput: (v) => { e[k] = v; player.invalidate(); }, onChange: commit }));
          }
          if (def.color) card.appendChild(UI.swatches(e.color, (c) => { e.color = c; player.invalidate(); commit(); }));
          if (def.colors) {
            card.appendChild(h(`<div class="lbl">Warna 1</div>`));
            card.appendChild(UI.swatches(e.color, (c) => { e.color = c; player.invalidate(); commit(); }));
            card.appendChild(h(`<div class="lbl">Warna 2</div>`));
            card.appendChild(UI.swatches(e.color2, (c) => { e.color2 = c; player.invalidate(); commit(); }));
          }
          b.appendChild(card);
        }
        for (const [group, types] of FX_GROUPS) {
          b.appendChild(h(`<div class="lbl">${esc(group)}</div>`));
          const grid = h(`<div class="grid-tiles"></div>`);
          for (const k of types) {
            const has = L.effects.some((e) => e.type === k);
            const t = h(`<button class="tile ${has ? 'on' : ''}" ${has ? 'disabled' : ''}><div class="sq">${icon(EF.EFFECTS[k].icon)}</div>${esc(EF.EFFECTS[k].name)}</button>`);
            t.onclick = () => { L.effects.push(EF.newEffect(k)); UI.haptic(8); commit(); s.rebuild(); };
            grid.appendChild(t);
          }
          b.appendChild(grid);
        }
      });
    }

    // Saved effect stacks: ready-made ones, the user's own, and imported .efek files.
    function myFxPane(L, b, s) {
      const row = h(`<div class="qrow"><button class="btn ghost" data-m="save">${icon('save')}Simpan jadi efek</button><button class="btn ghost" data-m="import">${icon('file-up')}Impor .efek</button></div>`);
      row.onclick = async (e) => {
        const m = e.target.closest('[data-m]');
        if (!m) return;
        if (m.dataset.m === 'import') { if (await EF.app.importEfek()) s.rebuild(); return; }
        if (!L.effects.length) { UI.toast('Tambahkan efek dulu, lalu simpan'); return; }
        const name = await UI.prompt('Nama efek', L.effects.map((x) => EF.EFFECTS[x.type].name).join(' + ').slice(0, 40));
        if (!name) return;
        EF.myfx.add(EF.myfx.fromLayer(L, name, true));
        UI.toast('Efek disimpan di Efek saya', 1400);
        s.rebuild();
      };
      b.appendChild(row);
      const tile = (o) => {
        const t = h(`<button class="tile myfx"><div class="sq">${icon('sparkles')}</div><span data-noi18n>${esc(o.name)}</span></button>`);
        t.onclick = () => { EF.myfx.apply(L, o); UI.haptic(8); commit(); UI.toast(EF.T('Efek "{n}" dipasang', { n: o.name }), 1200); };
        return t;
      };
      const mine = EF.myfx.list();
      b.appendChild(h(`<div class="lbl">Buatanku</div>`));
      if (!mine.length) b.appendChild(h(`<div class="note">Belum ada. Pasang beberapa efek, atur nilainya, lalu tekan Simpan jadi efek. Efek bisa dipakai di klip mana pun dan dibagikan sebagai file .efek.</div>`));
      mine.forEach((o, i) => {
        const r = h(`<div class="myrow"><button class="grow" data-a="use"><b data-noi18n>${esc(o.name)}</b><span>${EF.T("{n} efek", { n: o.effects.length })}</span></button><button class="iconbtn" data-a="share" aria-label="Bagikan">${icon('share-2')}</button><button class="iconbtn" data-a="del" aria-label="Hapus">${icon('trash-2')}</button></div>`);
        r.onclick = async (e) => {
          const a = e.target.closest('[data-a]');
          if (!a) return;
          if (a.dataset.a === 'use') { EF.myfx.apply(L, o); UI.haptic(8); commit(); UI.toast(EF.T('Efek "{n}" dipasang', { n: o.name }), 1200); }
          if (a.dataset.a === 'share') { try { EF.saveFile(EF.myfx.fileName(o), 'application/octet-stream', EF.myfx.toBytes(o), 'share'); } catch (err) { UI.toast(err.message); } }
          if (a.dataset.a === 'del' && await UI.confirm('Hapus efek?', o.name, 'Hapus', true)) { EF.myfx.remove(i); s.rebuild(); }
        };
        b.appendChild(r);
      });
      b.appendChild(h(`<div class="lbl">Siap pakai</div>`));
      const grid = h(`<div class="grid-tiles"></div>`);
      EF.myfx.builtin().forEach((o) => grid.appendChild(tile(o)));
      b.appendChild(grid);
    }

    function speedSheet(L) {
      const info = EF.media.get(L.mediaId);
      const srcLen = () => EF.srcSpan(L); // source seconds used by the clip
      const setDur = (span) => {
        let d = span / ((L.speed || 1) * (L.curve ? EF.curveAvg(L.curve) : 1));
        if (info && info.dur) d = Math.min(d, (info.dur - L.trimIn) / ((L.speed || 1) * (L.curve ? EF.curveAvg(L.curve) : 1)));
        const old = L.dur;
        L.dur = Math.max(MIN_DUR, d);
        if (p.magnetic && L.track === 0) for (const q of p.layers) if (q.track === 0 && q !== L && q.start >= L.start + old - 1e-3) q.start += L.dur - old;
      };
      let mode = L.curve ? 'curve' : 'normal';
      sheet('Speed', (b, s) => {
        b.appendChild(UI.seg([['normal', 'Normal'], ['curve', 'Kurva']], mode, (v) => { mode = v; s.rebuild(); }));
        if (mode === 'normal') {
          b.appendChild(UI.slider({ label: 'Kecepatan', min: -1, max: 1, step: 0.01, value: Math.log10(L.speed || 1),
            fmt: (v) => (+Math.pow(10, v).toFixed(2)) + 'x',
            onInput: (v) => { const span = srcLen(); L.curve = null; L.speed = +Math.pow(10, v).toFixed(2); setDur(span); renderTimeline(); player.invalidate(); },
            onChange: () => commit() }));
          b.appendChild(h(`<div class="hint">0.1x sampai 10x. Durasi klip menyesuaikan.</div>`));
        } else {
          const grid = h(`<div class="grid-tiles"></div>`);
          const none = h(`<button class="tile ${!L.curve ? 'on' : ''}"><div class="sq">${icon('x')}</div>Tanpa</button>`);
          none.onclick = () => { const span = srcLen(); L.curve = null; setDur(span); commit(); s.rebuild(); };
          grid.appendChild(none);
          for (const k in EF.SPEED_CURVES) {
            const c = EF.SPEED_CURVES[k];
            const on = L.curve && JSON.stringify(L.curve) === JSON.stringify(c.pts);
            const t = h(`<button class="tile ${on ? 'on' : ''}"><div class="sq"><svg viewBox="0 0 40 24" width="40" height="24"><polyline fill="none" stroke="currentColor" stroke-width="2" points="${c.pts.map(([u, v]) => `${u * 40},${22 - Math.min(5, v) * 4}`).join(' ')}"/></svg></div>${esc(c.name)}</button>`);
            t.onclick = () => { const span = srcLen(); L.curve = EF.clone(c.pts); setDur(span); commit(); player.seek(L.start); player.play(); s.rebuild(); };
            grid.appendChild(t);
          }
          b.appendChild(grid);
        }
      });
    }

    function maskSheet(L) {
      const box = EF.layerBox(L, p);
      sheet('Mask', (b, s) => {
        const grid = h(`<div class="grid-tiles"></div>`);
        const icons = { none: 'x', linear: 'square', mirror: 'rectangle-vertical', circle: 'circle', rect: 'square' };
        const cur = (L.mask && L.mask.type) || 'none';
        for (const k in EF.MASKS) {
          const t = h(`<button class="tile ${cur === k ? 'on' : ''}"><div class="sq">${icon(icons[k])}</div>${esc(EF.MASKS[k])}</button>`);
          t.onclick = () => {
            L.mask = k === 'none' ? null : Object.assign({ x: 0, y: 0, w: box[0] * 0.6, h: box[1] * 0.4, rot: 0, feather: 0, round: 0, invert: false }, L.mask || {}, { type: k });
            commit(); s.rebuild();
          };
          grid.appendChild(t);
        }
        b.appendChild(grid);
        if (!L.mask) return;
        const m = L.mask;
        const sl = (label, key, min, max, fmt) => b.appendChild(UI.slider({ label, min, max, value: m[key] || 0, fmt, onInput: (v) => { m[key] = v; player.invalidate(); }, onChange: () => commit() }));
        const big = Math.max(box[0], box[1]);
        sl('Posisi X', 'x', -box[0] / 2, box[0] / 2, Math.round);
        sl('Posisi Y', 'y', -box[1] / 2, box[1] / 2, Math.round);
        if (m.type !== 'linear') { if (m.type !== 'mirror') sl('Lebar', 'w', 10, big * 1.5, Math.round); sl('Tinggi', 'h', 10, big * 1.5, Math.round); }
        sl('Rotasi', 'rot', -180, 180, (v) => Math.round(v) + '°');
        sl('Feather', 'feather', 0, 200, Math.round);
        if (m.type === 'rect') sl('Sudut', 'round', 0, big / 2, Math.round);
        const inv = h(`<button class="btn glass block" data-press style="margin-top:6px">${icon('replace')}<span style="position:relative;z-index:3">${m.invert ? 'Balik: aktif' : 'Balik mask'}</span></button>`);
        inv.onclick = () => { m.invert = !m.invert; commit(); s.rebuild(); };
        b.appendChild(inv);
      });
    }

    function transSheet(L) {
      sheet('Transisi', (b, s) => {
        const A = EF.prevClip(p, L);
        const maxD = Math.max(0.1, Math.min(2, A ? A.dur : 1, L.dur));
        const grid = h(`<div class="grid-tiles"></div>`);
        const icons = { fade: 'circle', slide: 'chevron-right', push: 'skip-forward', zoom: 'maximize', spin: 'rotate-cw', blur: 'sun-medium', flash: 'zap', glitch: 'sparkles', wipe: 'rectangle-vertical', circle: 'circle' };
        const none = h(`<button class="tile ${!L.trans ? 'on' : ''}"><div class="sq">${icon('x')}</div>Tanpa</button>`);
        none.onclick = () => { L.trans = null; commit(); s.rebuild(); };
        grid.appendChild(none);
        for (const k in EF.TRANSITIONS) {
          const t = h(`<button class="tile ${L.trans && L.trans.type === k ? 'on' : ''}"><div class="sq">${icon(icons[k])}</div>${esc(EF.TRANSITIONS[k])}</button>`);
          t.onclick = () => {
            L.trans = { type: k, dur: Math.min(maxD, (L.trans && L.trans.dur) || 0.5) };
            commit();
            player.seek(Math.max(0, L.start - L.trans.dur / 2 - 0.4)); player.play();
            s.rebuild();
          };
          grid.appendChild(t);
        }
        b.appendChild(grid);
        if (L.trans) b.appendChild(UI.slider({ label: 'Durasi', min: 0.1, max: maxD, value: L.trans.dur, fmt: (v) => v.toFixed(1) + 's', onInput: (v) => { L.trans.dur = v; player.invalidate(); }, onChange: () => commit() }));
        const all = h(`<button class="btn glass block" data-press style="margin-top:6px">${icon('copy')}<span style="position:relative;z-index:3">Terapkan ke semua</span></button>`);
        all.onclick = () => { for (const q of p.layers) if (q.track === L.track && EF.prevClip(p, q)) q.trans = L.trans ? EF.clone(L.trans) : null; commit(); UI.toast('Transisi diterapkan', 1000); };
        b.appendChild(all);
      });
    }

    function beatSheet(L) {
      const beats = beatsOf(L);
      sheet('Beat', (b) => {
        b.appendChild(h(`<div class="hint">${EF.T('{n} beat terdeteksi. Klip menempel ke beat saat digeser atau di-trim.', { n: beats.length })}</div>`));
        const snapBtn = h(`<button class="row"><div class="grow">Tempel ke beat</div><span class="switch ${p.beatSnap !== false ? 'on' : ''}"></span></button>`);
        snapBtn.onclick = () => { p.beatSnap = p.beatSnap === false; $(snapBtn, '.switch').classList.toggle('on', p.beatSnap !== false); commit(); };
        b.appendChild(snapBtn);
        const every = { v: 1 };
        b.appendChild(UI.seg([['1', 'Tiap beat'], ['2', 'Tiap 2'], ['4', 'Tiap 4']], '1', (v) => (every.v = +v)));
        const sync = h(`<button class="btn lime block" style="margin-top:10px">${icon('zap')}Beat sync track utama</button>`);
        sync.onclick = () => {
          const main = p.layers.filter((q) => q.track === 0 && q.type !== 'audio').sort((a, c) => a.start - c.start);
          const cuts = beats.filter((_, i) => i % every.v === 0);
          if (main.length < 1 || cuts.length < 2) return UI.toast('Butuh klip di track utama dan beat yang cukup');
          let t = main[0].start;
          main.forEach((q, i) => {
            const end = cuts.find((c) => c > t + MIN_DUR * 2) ?? t + q.dur;
            const nd = end - t;
            if (q.type === 'image' || q.type === 'text' || q.type === 'shape') q.dur = nd;
            else { const info = EF.media.get(q.mediaId); q.dur = Math.min(nd, info ? (info.dur - q.trimIn) / (q.speed || 1) : nd); }
            q.start = t; t += q.dur;
          });
          commit();
          UI.toast('Klip disinkron ke beat', 1200);
        };
        b.appendChild(sync);
      });
    }

    function animSheet(L) {
      let dir = 'in', dur = Math.min(0.5, L.dur / 2);
      sheet('Animasi', (b, s) => {
        b.appendChild(UI.seg([['in', 'Masuk'], ['out', 'Keluar']], dir, (v) => { dir = v; s.rebuild(); }));
        const grid = h(`<div class="grid-tiles"></div>`);
        const icons = { fade: 'circle', zoomin: 'maximize', zoomout: 'maximize', pop: 'star', slidel: 'chevron-left', slider: 'chevron-right', slideu: 'arrow-up-down', slided: 'chevron-down', spin: 'rotate-cw', blurin: 'sun-medium', blurout: 'sun-medium', punch: 'zap', swing: 'spline' };
        for (const k in EF.ANIMS[dir]) {
          const t = h(`<button class="tile"><div class="sq">${icon(icons[k] || 'sparkles')}</div>${esc(EF.ANIMS[dir][k].name)}</button>`);
          t.onclick = () => {
            EF.applyAnim(L, p, dir, k, dur);
            commit();
            player.seek(dir === 'in' ? L.start : Math.max(L.start, L.start + L.dur - dur - 0.3));
            player.play();
          };
          grid.appendChild(t);
        }
        b.appendChild(grid);
        b.appendChild(UI.slider({ label: 'Durasi', min: 0.1, max: Math.max(0.2, Math.min(3, L.dur)), value: dur, fmt: (v) => v.toFixed(1) + 's', onInput: (v) => (dur = v) }));
        const clr = h(`<button class="btn danger block" style="margin-top:6px">${icon('trash-2')}Hapus semua keyframe</button>`);
        clr.onclick = async () => {
          if (!(await UI.confirm('Hapus keyframe?', 'Semua animasi keyframe di klip ini akan dihapus.', 'Hapus', true))) return;
          for (const pr in L.kf) L[pr] = EF.valueAt(L, pr, lt(L));
          L.kf = {};
          commit();
        };
        b.appendChild(clr);
      });
    }

    function easeSheet(L) {
      sheet('Easing (Graph)', (b, s) => {
        const t = lt(L);
        const times = EF.keyTimes(L);
        let a = null, z = null;
        for (let i = 0; i < times.length - 1; i++) if (times[i] <= t + 1e-3 && t < times[i + 1] - 1e-3) { a = times[i]; z = times[i + 1]; }
        if (a == null && times.length >= 2 && t >= times[times.length - 1] - 1e-3) { a = times[times.length - 2]; z = times[times.length - 1]; }
        if (a == null) {
          b.appendChild(h(`<div class="note">Butuh minimal 2 keyframe. Tambahkan keyframe ◆ di dua posisi, lalu taruh playhead di antaranya untuk mengatur kurva geraknya.</div>`));
          s.onTime = () => s.rebuild();
          return;
        }
        s.onTime = null;
        const keys = [];
        for (const pr in L.kf) for (const q of L.kf[pr]) if (Math.abs(q.t - a) < 1e-3) keys.push(q);
        let c = (keys[0] && keys[0].ease ? keys[0].ease : EF.EASES.linear.c).slice();
        b.appendChild(h(`<div class="note">${EF.T('Segmen {a}s → {b}s · {n} properti. Geser titik putih untuk kurva custom.', { a: a.toFixed(2), b: z.toFixed(2), n: keys.length })}</div>`));
        const cv = h(`<canvas class="graph"></canvas>`);
        b.appendChild(cv);
        const apply = () => { for (const q of keys) q.ease = c.slice(); player.invalidate(); draw(); };
        const draw = () => {
          const r = cv.getBoundingClientRect(), dpr = window.devicePixelRatio || 1;
          cv.width = r.width * dpr; cv.height = r.height * dpr;
          const x = cv.getContext('2d');
          x.setTransform(dpr, 0, 0, dpr, 0, 0);
          const W = r.width, H = r.height, pad = 22;
          const X = (u) => pad + u * (W - pad * 2), Y = (v) => H - pad - ((v + 0.5) / 2) * (H - pad * 2);
          x.strokeStyle = '#2f2f37'; x.lineWidth = 1;
          for (const v of [0, 1]) { x.beginPath(); x.moveTo(X(0), Y(v)); x.lineTo(X(1), Y(v)); x.stroke(); }
          x.strokeStyle = '#8B8B95'; x.setLineDash([4, 4]);
          x.beginPath(); x.moveTo(X(0), Y(0)); x.lineTo(X(c[0]), Y(c[1])); x.moveTo(X(1), Y(1)); x.lineTo(X(c[2]), Y(c[3])); x.stroke();
          x.setLineDash([]);
          x.strokeStyle = '#C8FF2E'; x.lineWidth = 3;
          x.beginPath(); x.moveTo(X(0), Y(0)); x.bezierCurveTo(X(c[0]), Y(c[1]), X(c[2]), Y(c[3]), X(1), Y(1)); x.stroke();
          x.fillStyle = '#fff';
          for (const [u, v] of [[c[0], c[1]], [c[2], c[3]]]) { x.beginPath(); x.arc(X(u), Y(v), 9, 0, Math.PI * 2); x.fill(); }
          x.fillStyle = '#C8FF2E';
          for (const [u, v] of [[0, 0], [1, 1]]) { x.beginPath(); x.arc(X(u), Y(v), 5, 0, Math.PI * 2); x.fill(); }
          cv._map = { X, Y, W, H, pad };
        };
        let drag = -1;
        cv.addEventListener('pointerdown', (e) => {
          const m = cv._map, r = cv.getBoundingClientRect(), px = e.clientX - r.left, py = e.clientY - r.top;
          const d1 = Math.hypot(px - m.X(c[0]), py - m.Y(c[1])), d2 = Math.hypot(px - m.X(c[2]), py - m.Y(c[3]));
          drag = d1 < d2 ? 0 : 2;
          cv.setPointerCapture(e.pointerId);
        });
        cv.addEventListener('pointermove', (e) => {
          if (drag < 0) return;
          const m = cv._map, r = cv.getBoundingClientRect();
          const u = EF.clamp((e.clientX - r.left - m.pad) / (m.W - m.pad * 2), 0, 1);
          const v = EF.clamp(((m.H - m.pad - (e.clientY - r.top)) / (m.H - m.pad * 2)) * 2 - 0.5, -0.5, 1.5);
          c[drag] = +u.toFixed(3); c[drag + 1] = +v.toFixed(3);
          apply();
        });
        cv.addEventListener('pointerup', () => { if (drag >= 0) { drag = -1; commit(); } });
        requestAnimationFrame(draw);
        const chips = h(`<div class="chips" style="padding:12px 0 4px"></div>`);
        for (const k in EF.EASES) {
          const ch = h(`<button class="chip">${esc(EF.EASES[k].name)}</button>`);
          ch.onclick = () => { c = EF.EASES[k].c.slice(); apply(); commit(); };
          chips.appendChild(ch);
        }
        b.appendChild(chips);
        const pv = h(`<button class="btn ghost block">${icon('play')}Putar segmen</button>`);
        pv.onclick = () => { player.seek(L.start + a); player.play(); setTimeout(() => player.pause(), (z - a) * 1000 + 150); };
        b.appendChild(pv);
      });
    }

    function textSheet(L, isNew) {
      sheet('Teks', (b, s) => {
        const ta = h(`<textarea class="field" rows="2" maxlength="2000"></textarea>`);
        ta.value = L.text;
        ta.addEventListener('input', () => { L.text = ta.value; player.invalidate(); });
        ta.addEventListener('change', () => commit());
        b.appendChild(ta);
        if (isNew) setTimeout(() => { ta.focus(); ta.select(); }, 250);
        b.appendChild(h(`<div class="lbl">Gaya</div>`));
        const styles = h(`<div class="chips" style="padding:0 0 4px"></div>`);
        TEXT_STYLES.forEach(([name, st], i) => {
          const c = h(`<button class="chip txs txs${i}">${esc(name)}</button>`);
          c.onclick = () => {
            Object.assign(L, { stroke: 0, strokeColor: '#000000', shadow: 0, bg: '' }, st.props);
            L.effects = L.effects.filter((e) => e.type !== 'glow');
            if (st.glow) L.effects.push(Object.assign(EF.newEffect('glow'), st.glow));
            UI.haptic(8); commit(); s.rebuild();
          };
          styles.appendChild(c);
        });
        b.appendChild(styles);
        b.appendChild(h(`<div class="lbl">Font</div>`));
        const fonts = h(`<div class="chips" style="padding:0 0 4px"></div>`);
        for (const [f, w] of FONTS) {
          const c = h(`<button class="chip ${L.font === f ? 'on' : ''}" style="font-family:'${f}';font-weight:${w}">${esc(f)}</button>`);
          c.onclick = async () => {
            L.font = f; L.weight = w;
            try { await document.fonts.load(`${w} 40px "${f}"`); } catch (e) { }
            commit(); s.rebuild();
          };
          fonts.appendChild(c);
        }
        b.appendChild(fonts);
        b.appendChild(UI.slider({ label: 'Ukuran', min: 20, max: 400, value: L.size, fmt: (v) => Math.round(v), onInput: (v) => { L.size = v; player.invalidate(); }, onChange: commit }));
        b.appendChild(h(`<div class="lbl">Warna</div>`));
        b.appendChild(UI.swatches(L.color, (c) => { L.color = c; player.invalidate(); commit(); }));
        b.appendChild(UI.seg([['left', 'Kiri'], ['center', 'Tengah'], ['right', 'Kanan']], L.align, (v) => { L.align = v; commit(); }));
        b.appendChild(UI.slider({ label: 'Jarak huruf', min: -10, max: 60, value: L.letter, fmt: (v) => Math.round(v), onInput: (v) => { L.letter = v; player.invalidate(); }, onChange: commit }));
        b.appendChild(UI.slider({ label: 'Outline', min: 0, max: 40, value: L.stroke, fmt: (v) => Math.round(v), onInput: (v) => { L.stroke = v; player.invalidate(); }, onChange: commit }));
        b.appendChild(UI.swatches(L.strokeColor, (c) => { L.strokeColor = c; player.invalidate(); commit(); }));
        b.appendChild(UI.slider({ label: 'Bayangan', min: 0, max: 1, value: L.shadow, fmt: (v) => Math.round(v * 100) + '%', onInput: (v) => { L.shadow = v; player.invalidate(); }, onChange: commit }));
        b.appendChild(h(`<div class="lbl">Latar teks</div>`));
        b.appendChild(UI.swatches(L.bg, (c) => { L.bg = c; player.invalidate(); commit(); }, true));
      });
    }

    function shapeSheet(L) {
      sheet('Bentuk', (b) => {
        b.appendChild(UI.seg([['rect', 'Kotak'], ['circle', 'Lingkaran']], L.shape, (v) => { L.shape = v; commit(); }));
        b.appendChild(UI.swatches(L.fill, (c) => { L.fill = c; player.invalidate(); commit(); }));
        b.appendChild(UI.slider({ label: 'Lebar', min: 10, max: p.w * 2, value: L.w, fmt: Math.round, onInput: (v) => { L.w = v; player.invalidate(); }, onChange: commit }));
        b.appendChild(UI.slider({ label: 'Tinggi', min: 10, max: p.h * 2, value: L.h, fmt: Math.round, onInput: (v) => { L.h = v; player.invalidate(); }, onChange: commit }));
        b.appendChild(UI.slider({ label: 'Sudut bulat', min: 0, max: 500, value: L.radius, fmt: Math.round, onInput: (v) => { L.radius = v; player.invalidate(); }, onChange: commit }));
      });
    }

    function volumeSheet(L) {
      sheet('Volume', (b) => {
        b.appendChild(UI.slider({ label: 'Volume', min: 0, max: 1, value: L.volume, fmt: (v) => Math.round(v * 100) + '%', onInput: (v) => { L.volume = v; const el = L.type === 'video' ? EF.media.video(L) : EF.media.audio(L); if (el) { el.volume = v; el.muted = v <= 0; } }, onChange: commit }));
        const fmax = Math.max(0.1, Math.min(10, L.dur / 2)), sec = (v) => v.toFixed(1) + 's';
        b.appendChild(UI.slider({ label: 'Fade in', min: 0, max: fmax, step: 0.1, value: Math.min(L.fadeIn || 0, fmax), fmt: sec, onInput: (v) => { L.fadeIn = v; }, onChange: commit }));
        b.appendChild(UI.slider({ label: 'Fade out', min: 0, max: fmax, step: 0.1, value: Math.min(L.fadeOut || 0, fmax), fmt: sec, onInput: (v) => { L.fadeOut = v; }, onChange: commit }));
      });
    }

    function blendSheet(L) {
      sheet('Blend', (b, s) => {
        const grid = h(`<div class="chips" style="flex-wrap:wrap;padding:4px 0 10px"></div>`);
        for (const [k, n] of BLENDS) {
          const c = h(`<button class="chip ${L.blend === k ? 'on' : ''}">${n}</button>`);
          c.onclick = () => { L.blend = k; commit(); s.rebuild(); };
          grid.appendChild(c);
        }
        b.appendChild(grid);
        const op = propSlider(L, 'opacity', 'Opasitas', 0, 1, (v) => Math.round(v * 100) + '%', s);
        b.appendChild(op);
        s.onTime = () => op.refresh();
      });
    }

    function orderSheet() {
      sheet('Urutan layer', (b) => {
        const up = h(`<button class="btn block" style="margin-bottom:10px">${icon('chevron-down')}<span style="transform:rotate(180deg);display:inline-flex"></span>Bawa ke atas</button>`);
        up.innerHTML = `${icon('layers')}Bawa ke atas (depan)`;
        up.onclick = () => moveTrack(1);
        const dn = h(`<button class="btn block">${icon('layers')}Kirim ke bawah (belakang)</button>`);
        dn.onclick = () => moveTrack(-1);
        b.appendChild(up); b.appendChild(dn);
        b.appendChild(h(`<div class="note">Track lebih atas digambar di depan. Kamu juga bisa tahan klip di timeline lalu geser ke track lain.</div>`));
      });
    }

    // Resize the frame, keeping every layer at the same relative spot.
    function setFrame(r, nw, nh) {
      const kx = nw / p.w, ky = nh / p.h;
      for (const L of p.layers) {
        L.x *= kx; L.y *= ky;
        for (const q of L.kf.x || []) q.v *= kx;
        for (const q of L.kf.y || []) q.v *= ky;
      }
      p.ratio = r; p.w = nw; p.h = nh;
      player.resize();
    }
    function ratioSheet() {
      sheet('Rasio', (b, s) => {
        const grid = h(`<div class="grid-tiles"></div>`);
        const first = p.layers.filter((L) => L.track === 0 && L.mediaId).sort((a, c) => a.start - c.start)[0];
        const info = first && EF.media.get(first.mediaId);
        const opts = [];
        // "Original": the first main clip's own shape (a standard ratio or its exact shape).
        if (info && info.w) { const [fr, fw, fh] = EF.frameFor(info.w, info.h); opts.push([fr, EF.T ? EF.T('Asli') : 'Asli', fw, fh]); }
        for (const r in EF.RATIOS) opts.push([r, r, ...EF.RATIOS[r]]);
        for (const [r, label, w, hh] of opts) {
          const k = 34 / Math.max(w, hh), on = p.ratio === r && p.w === w && p.h === hh;
          const t = h(`<button class="tile ${on ? 'on' : ''}"><div class="sq"><i style="display:block;width:${w * k}px;height:${hh * k}px;border:2px solid currentColor;border-radius:4px"></i></div>${esc(label)}</button>`);
          t.onclick = () => { setFrame(r, w, hh); commit(); s.rebuild(); };
          grid.appendChild(t);
        }
        b.appendChild(grid);
      });
    }

    function bgSheet() {
      sheet('Latar', (b) => {
        b.appendChild(UI.swatches(p.bg, (c) => { p.bg = c; player.invalidate(); commit(); }));
        const main = p.layers.filter((L) => L.track === 0 && (L.type === 'image' || L.type === 'video'));
        if (main.length) {
          b.appendChild(UI.slider({ label: 'Blur latar (semua klip utama)', min: 0, max: 1, value: main[0].bgBlur || 0, fmt: (v) => Math.round(v * 100) + '%',
            onInput: (v) => { main.forEach((L) => (L.bgBlur = v)); player.invalidate(); }, onChange: commit }));
          b.appendChild(h(`<div class="note">Isi ruang kosong di samping foto/video dengan versi blur-nya, seperti kanvas blur di editor populer. Pakai bersama Transform → Utuh.</div>`));
        }
      });
    }

    // ---------- Clip tools: freeze, reverse, extract audio, crop, chroma, canvas, style ----------
    function freezeFrame() {
      let L = selL();
      if (!L || !isActive(L, player.time)) { UI.toast('Taruh playhead di atas klip'); return; }
      const t = player.time, lt0 = t - L.start, at = EF.srcTime(L, lt0);
      const base = {};
      for (const pr of EF.ANIM_PROPS) base[pr] = EF.valueAt(L, pr, lt0);
      if (lt0 > MIN_DUR && lt0 < L.dur - MIN_DUR) split(true);
      const F = Object.assign(EF.clone(L), base, { id: EF.uid(), name: L.name, freeze: at, reverse: false, curve: null, speed: 1, start: t, dur: 3, kf: {}, trans: null, volume: 0, fadeIn: 0, fadeOut: 0 });
      F.effects = F.effects.map((e) => ({ ...e, id: EF.uid() }));
      // Push later clips on this track, plus audio extracted from this video, to make room.
      for (const q of p.layers) if (q.start >= t - 1e-3 && ((q.track === L.track && q.type !== 'audio') || (q.type === 'audio' && q.mediaId === L.mediaId))) q.start += F.dur;
      p.layers.push(F);
      sel = F.id;
      commit();
      UI.toast('Freeze frame 3 detik ditambahkan', 1400);
    }
    function toggleReverse(L) {
      if (L.curve) { L.speed = (L.speed || 1) * EF.curveAvg(L.curve); L.curve = null; }
      L.reverse = !L.reverse;
      commit();
      UI.toast(L.reverse ? 'Klip diputar mundur' : 'Reverse dimatikan', 1200);
    }
    function extractAudio(L) {
      const info = EF.media.get(L.mediaId);
      if (!info || !info.audio) { UI.toast('Video ini tidak punya audio'); return; }
      const A = EF.newLayer(p, 'audio', { mediaId: L.mediaId, name: L.name + ' (audio)', start: L.start, dur: L.dur, trimIn: L.trimIn, speed: L.speed, curve: L.curve ? EF.clone(L.curve) : null, reverse: !!L.reverse, volume: L.volume || 1 });
      A.track = trackForRange(AUDIO_TRACK, A.start, A.dur, true);
      L.volume = 0;
      p.layers.push(A);
      sel = A.id;
      commit();
      UI.toast('Audio dipisah ke track sendiri', 1400);
    }
    function cropSheet(L) {
      const info = EF.media.get(L.mediaId);
      const c = (L.crop = L.crop || { l: 0, t: 0, r: 0, b: 0 });
      sheet('Crop', (b, s) => {
        const sw = (info && info.w) || p.w, sh = (info && info.h) || p.h;
        const ratios = [['free', 'Bebas'], ['1:1', '1:1'], ['9:16', '9:16'], ['16:9', '16:9'], ['4:5', '4:5'], ['3:4', '3:4']];
        const chips = h(`<div class="chips" style="padding:0 0 6px"></div>`);
        for (const [k, n] of ratios) {
          const ch = h(`<button class="chip">${n}</button>`);
          ch.onclick = () => {
            Object.assign(c, { l: 0, t: 0, r: 0, b: 0 });
            if (k !== 'free') {
              const [a, d] = k.split(':').map(Number), want = a / d, have = sw / sh;
              if (have > want) { const cut = (1 - want / have) / 2; c.l = c.r = cut; } else { const cut = (1 - have / want) / 2; c.t = c.b = cut; }
            }
            EF.dropKeyCache(L.id); commit(); s.rebuild();
          };
          chips.appendChild(ch);
        }
        b.appendChild(chips);
        for (const [k, label] of [['l', 'Kiri'], ['r', 'Kanan'], ['t', 'Atas'], ['b', 'Bawah']]) {
          const other = { l: 'r', r: 'l', t: 'b', b: 't' }[k];
          b.appendChild(UI.slider({ label, min: 0, max: 0.9, step: 0.005, value: c[k], fmt: (v) => Math.round(v * 100) + '%',
            onInput: (v) => { c[k] = Math.min(v, 0.95 - c[other]); EF.dropKeyCache(L.id); player.invalidate(); }, onChange: commit }));
        }
      });
    }
    let pipette = null;
    canvas.addEventListener('pointerdown', (e) => {
      if (!pipette) return;
      e.stopImmediatePropagation(); e.preventDefault();
      const { L, done } = pipette; pipette = null;
      const keep = L.chroma; L.chroma = null;
      const r = canvas.getBoundingClientRect(), ctx = canvas.getContext('2d');
      EF.render(ctx, p, player.time, { scale: player.scale, src: player.src });
      const x = Math.round(((e.clientX - r.left) / r.width) * canvas.width), y = Math.round(((e.clientY - r.top) / r.height) * canvas.height);
      const d = ctx.getImageData(EF.clamp(x, 0, canvas.width - 1), EF.clamp(y, 0, canvas.height - 1), 1, 1).data;
      L.chroma = keep;
      keep.color = '#' + [d[0], d[1], d[2]].map((v) => v.toString(16).padStart(2, '0')).join('');
      prevBox.classList.remove('picking');
      EF.dropKeyCache(L.id); UI.haptic(10); done();
    }, true);
    // Background removal: automatic (people, on-device AI) or green/blue screen (chroma key).
    function chromaSheet(L) {
      sheet('Hapus latar', (b, s) => {
        const mode = L.removeBg ? 'ai' : L.chroma ? 'key' : 'off';
        b.appendChild(UI.seg([['off', 'Mati'], ['ai', 'Otomatis'], ['key', 'Green screen']], mode, async (v) => {
          L.removeBg = v === 'ai' ? L.removeBg || { th: 0.5, soft: 0.3 } : null;
          L.chroma = v === 'key' ? L.chroma || { color: '#00FF00', sim: 0.28, smooth: 0.12, spill: 0.5 } : null;
          EF.dropKeyCache(L.id); EF.bgRemove.drop(L.id);
          commit(); s.rebuild();
          if (v === 'ai') {
            const prog = EF.bgRemove.ready ? null : UI.progress('Memuat AI hapus latar…');
            const ok = await EF.bgRemove.init();
            prog && prog.close();
            if (!ok) UI.toast('Hapus latar otomatis tidak bisa dimuat di HP ini', 3000);
            player.invalidate();
          }
        }));
        if (mode === 'off') { b.appendChild(h(`<div class="note">Otomatis: AI di HP memisahkan orang dari latarnya, tanpa internet dan tanpa green screen. Green screen: hapus latar hijau/biru. Setelah itu taruh klip di atas klip lain.</div>`)); return; }
        if (mode === 'ai') {
          const ai = L.removeBg;
          b.appendChild(UI.slider({ label: 'Ambang', min: 0.05, max: 0.95, value: ai.th, fmt: (v) => Math.round(v * 100), onInput: (v) => { ai.th = v; EF.bgRemove.drop(L.id); player.invalidate(); }, onChange: commit }));
          b.appendChild(UI.slider({ label: 'Halus tepi', min: 0.02, max: 1, value: ai.soft, fmt: (v) => Math.round(v * 100), onInput: (v) => { ai.soft = v; EF.bgRemove.drop(L.id); player.invalidate(); }, onChange: commit }));
          b.appendChild(h(`<div class="note">Paling bagus untuk orang. Benda atau hewan pakai Green screen atau Mask.</div>`));
          return;
        }
        const ck = L.chroma;
        const row = h(`<div class="qrow"><span class="dot" style="background:${esc(ck.color)}"></span><button class="btn ghost" data-k="#00FF00">Hijau</button><button class="btn ghost" data-k="#0047FF">Biru</button><button class="btn ghost" data-k="pick">${icon('pipette')}Pipet</button></div>`);
        row.onclick = (e) => {
          const k = e.target.closest('[data-k]');
          if (!k) return;
          if (k.dataset.k === 'pick') {
            pipette = { L, done: () => { commit(); s.rebuild(); } };
            prevBox.classList.add('picking');
            UI.toast('Ketuk warna latar di preview', 1600);
            return;
          }
          ck.color = k.dataset.k; EF.dropKeyCache(L.id); commit(); s.rebuild();
        };
        b.appendChild(row);
        for (const [k, label] of [['sim', 'Kekuatan'], ['smooth', 'Halus tepi'], ['spill', 'Hapus pantulan warna']]) {
          b.appendChild(UI.slider({ label, min: 0, max: 1, value: ck[k], fmt: (v) => Math.round(v * 100), onInput: (v) => { ck[k] = v; EF.dropKeyCache(L.id); player.invalidate(); }, onChange: commit }));
        }
      });
    }
    // ---------- AI tools: everything runs on the phone (GPU first, CPU fallback), offline ----------
    function aiRow(ic, title, sub, right = '') {
      return h(`<button class="row airow">${icon(ic)}<div class="grow"><b>${esc(EF.T(title))}</b><span>${esc(EF.T(sub))}</span></div>${right}</button>`);
    }
    async function loadFaceAi() {
      if (EF.ai.face.ready) return true;
      const prog = UI.progress('Memuat AI wajah…');
      const ok = await EF.ai.face.init();
      prog.close();
      if (!ok) UI.toast('AI wajah tidak bisa dimuat di HP ini', 3000);
      return ok;
    }
    function aiSheet(L) {
      sheet('AI', (b, s) => {
        const enh = aiRow('sun', 'Tingkatkan otomatis', 'Atur cahaya, kontras, dan warna dari isi gambar');
        enh.onclick = () => {
          const src = EF.media.src(L);
          if (!src || !src.img) { UI.toast('Tunggu media selesai dimuat'); return; }
          const img = src.img, w = img.videoWidth || img.naturalWidth || img.width, hh = img.videoHeight || img.naturalHeight || img.height;
          L.adjust = Object.assign({}, L.adjust, EF.ai.enhance(img, [0, 0, w, hh]));
          commit(); UI.haptic(10); UI.toast('Ditingkatkan otomatis — atur lagi di Sesuaikan', 1600);
        };
        b.appendChild(enh);
        const rf = aiRow('scan-face', 'Reframe otomatis', 'Isi bingkai, kamera ikut wajah', `<span class="switch ${L.reframe ? 'on' : ''}"></span>`);
        rf.onclick = async () => {
          if (!L.reframe && !(await loadFaceAi())) return;
          L.reframe = !L.reframe || null;
          commit(); renderToolbar(); s.rebuild();
        };
        b.appendChild(rf);
        b.appendChild(aiRow('eye-off', 'Sensor wajah', 'Blur atau mosaik semua wajah'));
        b.appendChild(UI.seg([['off', 'Mati'], ['blur', 'Blur'], ['mosaic', 'Mosaik']], L.faceBlur ? L.faceBlur.mode : 'off', async (v) => {
          if (v !== 'off' && !(await loadFaceAi())) { s.rebuild(); return; }
          L.faceBlur = v === 'off' ? null : { mode: v, amount: L.faceBlur ? L.faceBlur.amount : 0.6 };
          commit(); renderToolbar(); s.rebuild();
        }));
        if (L.faceBlur) b.appendChild(UI.slider({ label: 'Kekuatan', min: 0.1, max: 1, value: L.faceBlur.amount, fmt: (v) => Math.round(v * 100), onInput: (v) => { L.faceBlur.amount = v; player.invalidate(); }, onChange: commit }));
        if (L.type === 'video') {
          const sc = aiRow('clapperboard', 'Potong adegan otomatis', 'Split klip di setiap pergantian adegan');
          sc.onclick = () => { s.close(); sceneSplit(L); };
          b.appendChild(sc);
        }
        b.appendChild(h(`<div class="lbl">${esc(EF.T('Edit otomatis'))}</div>`));
        const sq = aiRow('proportions', 'Gepeng pelan', 'Normal ke gepeng dalam 3 detik, atur di Efek');
        sq.onclick = () => {
          L.effects = L.effects.filter((e) => e.type !== 'squash');
          const e = EF.newEffect('squash');
          e.dur = Math.min(3, Math.max(0.3, +(L.dur - 0.05).toFixed(2)));
          L.effects.push(e);
          commit(); UI.haptic(10); UI.toast('Gepeng dipasang — atur di Efek', 1500);
        };
        b.appendChild(sq);
        const fz = aiRow('scan-face', 'Zoom ke wajah', 'Kamera pelan mendekat ke wajah');
        fz.onclick = () => faceZoom(L);
        b.appendChild(fz);
        const kb = aiRow('move', 'Ken Burns', 'Zoom dan geser pelan sepanjang klip');
        kb.onclick = () => {
          const T = L.dur, s0 = EF.valueAt(L, 'scale', 0), x0 = EF.valueAt(L, 'x', 0);
          L.kf.scale = []; L.kf.x = [];
          EF.setKey(L, 'scale', 0, s0, EF.EASES.inout.c); EF.setKey(L, 'scale', T, +(s0 * 1.18).toFixed(3));
          EF.setKey(L, 'x', 0, x0, EF.EASES.inout.c); EF.setKey(L, 'x', T, Math.round(x0 - p.w * 0.04));
          commit(); UI.haptic(10); UI.toast('Ken Burns dipasang', 1300);
        };
        b.appendChild(kb);
        b.appendChild(h(`<div class="lbl">${esc(EF.T('Lainnya'))}</div>`));
        const bg = aiRow('pipette', 'Hapus latar', 'Pisahkan orang dari latar', L.removeBg || L.chroma ? `<span class="switch on"></span>` : '');
        bg.onclick = () => { s.close(); setTimeout(() => chromaSheet(L), 250); };
        b.appendChild(bg);
        b.appendChild(h(`<div class="note">${esc(EF.T('Semua AI jalan di HP, tanpa internet.'))}${EF.ai.delegate ? ' ' + esc(EF.T('Prosesor: {d}', { d: EF.ai.delegate })) : ''}</div>`));
      });
    }
    // Slow push-in that ends with the face in the middle of the frame (over 3 s, or the clip if shorter).
    async function faceZoom(L) {
      if (!(await loadFaceAi())) return;
      const src = EF.media.src(L);
      if (!src || !src.img) { UI.toast('Tunggu media selesai dimuat'); return; }
      const img = src.img, iw = img.videoWidth || img.naturalWidth || img.width, ih = img.videoHeight || img.naturalHeight || img.height;
      const c = L.crop || { l: 0, t: 0, r: 0, b: 0 };
      const r = [iw * c.l, ih * c.t, iw * (1 - c.l - c.r), ih * (1 - c.t - c.b)];
      const faces = EF.ai.face.detect({ id: 'zoom:' + L.id, type: 'video' }, img, r);
      if (!faces.length) { UI.toast('Wajah tidak ditemukan di frame ini', 1800); return; }
      const f = faces.reduce((a, q) => (q.w * q.h > a.w * a.h ? q : a));
      const box = EF.layerBox(L, p, src, player.ctx) || [p.w, p.h];
      const T = Math.min(3, L.dur), s0 = EF.valueAt(L, 'scale', 0), s1 = +(s0 * 1.45).toFixed(3);
      const x0 = EF.valueAt(L, 'x', 0), y0 = EF.valueAt(L, 'y', 0);
      // With reframe on, the face is already kept centred: only zoom.
      const dx = L.reframe ? 0 : (f.x + f.w / 2 - 0.5) * box[0] * s1, dy = L.reframe ? 0 : (f.y + f.h / 2 - 0.5) * box[1] * s1;
      L.kf.scale = []; L.kf.x = []; L.kf.y = [];
      EF.setKey(L, 'scale', 0, s0, EF.EASES.smooth.c); EF.setKey(L, 'scale', T, s1);
      EF.setKey(L, 'x', 0, x0, EF.EASES.smooth.c); EF.setKey(L, 'x', T, Math.round(x0 - dx));
      EF.setKey(L, 'y', 0, y0, EF.EASES.smooth.c); EF.setKey(L, 'y', T, Math.round(y0 - dy));
      commit(); UI.haptic(10); UI.toast('Zoom ke wajah dipasang', 1300);
    }
    async function sceneSplit(L) {
      if (L.reverse || L.curve) { UI.toast('Matikan Reverse dan kurva kecepatan dulu', 2200); return; }
      const info = EF.media.get(L.mediaId);
      if (!info || !info.url) { UI.toast('Tunggu media selesai dimuat'); return; }
      const sp = L.speed || 1, t0 = L.trimIn || 0, t1 = t0 + L.dur * sp;
      let stop = false;
      const prog = UI.progress('Mencari pergantian adegan…');
      prog.onCancel(() => { stop = true; });
      let cuts = [];
      try { cuts = await EF.ai.scenes(info.url, t0, t1, (f) => prog.set(f), () => stop); }
      catch (e) { console.warn(e); UI.toast('Video tidak bisa dianalisis'); }
      prog.close();
      if (stop) return;
      if (!cuts.length) { UI.toast('Tidak ada pergantian adegan', 1800); return; }
      const id = L.id, keep = player.time;
      let n = 0;
      // Latest cut first, so the clip being split is always the original one.
      for (const st of cuts.slice().reverse()) {
        sel = id;
        player.seek(L.start + (st - t0) / sp);
        if (split(true)) n++;
      }
      sel = id; player.seek(keep);
      commit();
      UI.toast(EF.T('{n} adegan dipisah', { n: n + 1 }), 1800);
    }
    function canvasSheet(L) {
      sheet('Kanvas', (b, s) => {
        b.appendChild(UI.slider({ label: 'Blur latar', min: 0, max: 1, value: L.bgBlur || 0, fmt: (v) => Math.round(v * 100) + '%', onInput: (v) => { L.bgBlur = v; player.invalidate(); }, onChange: () => { commit(); renderToolbar(); } }));
        b.appendChild(h(`<div class="lbl">Isi bingkai</div>`));
        b.appendChild(UI.seg([['cover', 'Penuh (crop)'], ['contain', 'Utuh']], L.fit, (v) => { L.fit = v; commit(); }));
        const all = h(`<button class="btn ghost block" style="margin-top:10px">${icon('layers')}Terapkan ke semua klip utama</button>`);
        all.onclick = () => {
          for (const q of p.layers) if (q.track === 0 && (q.type === 'image' || q.type === 'video')) { q.bgBlur = L.bgBlur || 0; q.fit = L.fit; }
          commit(); UI.toast('Diterapkan', 1000);
        };
        b.appendChild(all);
      });
    }
    function copyStyle(L) {
      EF.styleClip = EF.clone({ effects: L.effects, filter: L.filter, adjust: L.adjust, blend: L.blend, mask: L.mask, chroma: L.chroma || null, removeBg: L.removeBg || null, bgBlur: L.bgBlur || 0 });
      renderToolbar();
      UI.toast('Gaya disalin: efek, filter, sesuaikan, mask', 1400);
    }
    function pasteStyle(L) {
      const st = EF.clone(EF.styleClip);
      st.effects = st.effects.map((e) => ({ ...e, id: EF.uid() }));
      if (L.type !== 'image' && L.type !== 'video') { delete st.chroma; delete st.removeBg; delete st.bgBlur; }
      Object.assign(L, st);
      EF.dropKeyCache(L.id);
      commit();
      UI.toast('Gaya ditempel', 1000);
    }

    // ---------- Stickers and voiceover ----------
    function stickerSheet() {
      sheet('Stiker', (b) => {
        for (const [group, list] of STICKERS) {
          b.appendChild(h(`<div class="lbl">${esc(group)}</div>`));
          const g = h(`<div class="stickers"></div>`);
          for (const e of list) {
            const t = h(`<button class="stk" data-noi18n>${e}</button>`);
            t.onclick = () => {
              const L = EF.newLayer(p, 'text', { name: EF.T ? EF.T('Stiker') : 'Stiker', text: e, font: 'Inter', weight: 400, size: 280, shadow: 0.25, start: player.time, dur: 3, track: maxVisualTrack() + 1 });
              p.layers.push(L);
              sel = L.id;
              EF.applyAnim && EF.applyAnim(L, p, 'in', 'pop', 0.4);
              UI.haptic(8);
              commit();
              openSheet && openSheet.close();
            };
            g.appendChild(t);
          }
          b.appendChild(g);
        }
      });
    }
    function voiceSheet() {
      let rec = null, chunks = [], stream = null, t0 = 0, timer = 0;
      const s = sheet('Rekam suara', (b) => {
        b.appendChild(h(`<div class="vo"><button class="vo-btn" aria-label="Rekam"><i></i></button><div class="vo-t">00:00</div><div class="note">Preview ikut diputar saat merekam. Pakai earphone supaya suara video tidak ikut terekam.</div></div>`));
        const btn = $(b, '.vo-btn'), tEl = $(b, '.vo-t');
        btn.onclick = async () => {
          if (rec) { rec.stop(); return; }
          try { stream = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true } }); }
          catch (e) { UI.toast('Izin mikrofon ditolak'); return; }
          chunks = [];
          rec = new MediaRecorder(stream);
          rec.ondataavailable = (e) => e.data.size && chunks.push(e.data);
          const start = player.time;
          rec.onstop = async () => {
            clearInterval(timer);
            stream.getTracks().forEach((tr) => tr.stop());
            player.pause();
            btn.classList.remove('on');
            rec = null;
            const prog = UI.progress('Menyimpan rekaman…');
            try {
              const wav = await toWav(new Blob(chunks, { type: chunks[0] ? chunks[0].type : 'audio/webm' }));
              const id = await EF.store.addMedia(wav, 'Voiceover.wav');
              const info = await EF.media.load(id);
              if (info.missing || !info.dur) throw new Error('empty');
              const A = EF.newLayer(p, 'audio', { mediaId: id, name: EF.T ? EF.T('Rekam suara') : 'Rekam suara', start, dur: info.dur });
              A.track = trackForRange(AUDIO_TRACK, start, info.dur, true);
              p.layers.push(A);
              sel = A.id;
              commit();
              s.close();
            } catch (e) { UI.toast('Rekaman gagal disimpan'); }
            finally { prog.close(); }
          };
          rec.start(250);
          t0 = performance.now();
          btn.classList.add('on');
          UI.haptic(14);
          player.play();
          timer = setInterval(() => (tEl.textContent = EF.fmtTime((performance.now() - t0) / 1000)), 200);
        };
      }, { onClose: () => { if (rec) rec.stop(); } });
    }
    // Recordings become WAV so the audio element can seek them precisely (recorder WebM has no index).
    async function toWav(blob) {
      const ac = new OfflineAudioContext(1, 1, 48000);
      const buf = await ac.decodeAudioData(await blob.arrayBuffer());
      const ch = buf.getChannelData(0), n = ch.length, out = new DataView(new ArrayBuffer(44 + n * 2));
      const str = (o, t) => { for (let i = 0; i < t.length; i++) out.setUint8(o + i, t.charCodeAt(i)); };
      str(0, 'RIFF'); out.setUint32(4, 36 + n * 2, true); str(8, 'WAVEfmt '); out.setUint32(16, 16, true);
      out.setUint16(20, 1, true); out.setUint16(22, 1, true); out.setUint32(24, buf.sampleRate, true); out.setUint32(28, buf.sampleRate * 2, true);
      out.setUint16(32, 2, true); out.setUint16(34, 16, true); str(36, 'data'); out.setUint32(40, n * 2, true);
      for (let i = 0; i < n; i++) out.setInt16(44 + i * 2, Math.max(-1, Math.min(1, ch[i])) * 32767, true);
      return new Blob([out], { type: 'audio/wav' });
    }

    function presetSheet() {
      const media = p.layers.filter((L) => L.type === 'image' || L.type === 'video');
      const slotIds = new Set(media.filter((L) => L.slot).map((L) => L.id));
      if (!slotIds.size) media.forEach((L) => slotIds.add(L.id));
      let name = p.name, includeMedia = true;
      sheet('Simpan sebagai .preset', (b, s) => {
        const nm = h(`<input type="text" class="field" maxlength="80" placeholder="Nama preset">`);
        nm.value = name;
        nm.oninput = () => (name = nm.value);
        b.appendChild(nm);
        b.appendChild(h(`<div class="lbl">Slot foto (diganti pengguna)</div>`));
        if (!media.length) b.appendChild(h(`<div class="note">Belum ada foto/video. Tambahkan media dulu supaya preset punya slot.</div>`));
        media.sort((a, c) => a.start - c.start).forEach((L, i) => {
          const info = L.mediaId && EF.media.get(L.mediaId);
          const row = h(`<button class="row" style="padding:8px 0"><div class="th" style="${info && info.thumb ? `background-image:url(${info.thumb})` : ''}"></div>
            <div class="grow"><div>${esc(L.name || 'Klip ' + (i + 1))}</div><div class="sub">${EF.fmtTime(L.start, true)} · ${L.dur.toFixed(1)}s</div></div>
            <span class="chip ${slotIds.has(L.id) ? 'on' : ''}">${slotIds.has(L.id) ? 'Slot' : 'Tetap'}</span></button>`);
          row.onclick = () => { slotIds.has(L.id) ? slotIds.delete(L.id) : slotIds.add(L.id); s.rebuild(); };
          b.appendChild(row);
        });
        b.appendChild(h(`<div class="lbl">Sertakan media non-slot</div>`));
        b.appendChild(UI.seg([[1, 'Ya (musik, stiker ikut)'], [0, 'Tidak']], includeMedia ? 1 : 0, (v) => (includeMedia = !!v)));
        const go = async (target) => {
          const prog = UI.progress('Membuat preset…');
          try {
            p.thumb = await thumbnail();
            const obj = await EF.preset.fromProject(p, { slotIds, includeMedia, name: name || p.name });
            await EF.preset.install(obj);
            const file = (name || 'preset').replace(/[^\w\- ]+/g, '').trim().replace(/\s+/g, '_') + '.preset';
            const where = EF.saveFile(file, 'application/octet-stream', EF.preset.toBytes(obj), target);
            prog.close();
            UI.toast(target === 'share' ? 'Preset siap dibagikan' : 'Tersimpan: ' + where, 3200);
            s.close();
          } catch (e) { prog.close(); UI.toast('Gagal: ' + e.message, 3500); }
        };
        const row = h(`<div style="display:flex;gap:10px;margin-top:14px"></div>`);
        const sv = h(`<button class="btn lime" style="flex:1;height:48px">${icon('download')}Simpan</button>`);
        const sh = h(`<button class="btn" style="flex:1;height:48px">${icon('share-2')}Bagikan</button>`);
        sv.onclick = () => go('downloads');
        sh.onclick = () => go('share');
        row.append(sv, sh);
        b.appendChild(row);
        b.appendChild(h(`<div class="note">File .preset tersimpan di Download/EditFly dan langsung muncul di tab Template. Orang lain bisa mengimpornya lewat Pengaturan → Impor .preset.</div>`));
      });
    }

    // ---------- Export ----------
    async function exportSheet(startNow) {
      const supported = await EF.supportedResolutions(p, exportCfg.fps).catch(() => ({}));
      sheet('Ekspor', (b, s) => {
        b.appendChild(UI.seg([['video', 'Video'], ['live', 'Live Photo'], ['photo', 'Foto']], exportCfg.format || 'video', (v) => { exportCfg.format = v; s.rebuild(); }));
        const fmt = exportCfg.format || 'video';
        if (fmt !== 'video') {
          exportCfg.cover = EF.clamp(exportCfg.cover != null ? exportCfg.cover : player.time, 0, player.duration());
          b.appendChild(UI.slider({ label: fmt === 'live' ? 'Foto sampul' : 'Ambil frame', min: 0, max: Math.max(0.01, player.duration()), step: 0.01, value: exportCfg.cover,
            fmt: (v) => EF.fmtTime(v, true), onInput: (v) => { exportCfg.cover = v; player.seek(v); } }));
          b.appendChild(h(`<div class="hint">${fmt === 'live' ? 'Live Photo = foto + video dalam satu file .jpg (Motion Photo). Durasi bebas, ikut panjang proyek. Bisa diputar di Google Photos dan galeri yang mendukung Motion Photo.' : 'Simpan satu frame sebagai foto JPG resolusi penuh.'}</div>`));
        }
        const wmRow = h(`<button class="row airow" data-k="wm">${icon('stamp')}<div class="grow"><b>${esc(EF.T('Watermark EditFly'))}</b><span>${esc(EF.T('Logo dan nama aplikasi di pojok kanan bawah. Mati = tanpa watermark.'))}</span></div><span class="switch ${exportCfg.watermark ? 'on' : ''}"></span></button>`);
        wmRow.onclick = () => { exportCfg.watermark = !exportCfg.watermark; s.rebuild(); };
        b.appendChild(wmRow);
        const resRow = h(`<div class="chips" style="padding:4px 0"></div>`);
        for (const r in EF.RESOLUTIONS) {
          const ok = supported[r] !== false;
          const c = h(`<button class="chip ${exportCfg.res === r ? 'on' : ''}" ${ok ? '' : 'disabled'}>${r}</button>`);
          c.onclick = () => { exportCfg.res = r; refreshAll(); s.rebuild(); };
          resRow.appendChild(c);
        }
        b.appendChild(h(`<div class="lbl">Resolusi</div>`)); b.appendChild(resRow);
        const fpsRow = h(`<div class="chips" style="padding:4px 0"></div>`);
        for (const f of [24, 25, 30, 50, 60]) {
          const c = h(`<button class="chip ${exportCfg.fps === f ? 'on' : ''}">${f} fps</button>`);
          c.onclick = async () => { exportCfg.fps = f; p.fps = f; refreshAll(); exportSheet(); };
          fpsRow.appendChild(c);
        }
        if (fmt === 'photo') {
          const [W, H] = EF.exportSize(p, exportCfg.res);
          b.appendChild(h(`<div class="note">${W}×${H} · JPG</div>`));
          const go = h(`<button class="btn lime block">${icon('image')}Simpan foto</button>`);
          go.onclick = () => { s.close(); runExport(); };
          b.appendChild(go);
          return;
        }
        b.appendChild(h(`<div class="lbl">Frame rate</div>`)); b.appendChild(fpsRow);
        b.appendChild(h(`<div class="lbl">Kualitas</div>`));
        b.appendChild(UI.seg([['standard', 'Standar'], ['high', 'Tinggi'], ['max', 'Maks']], exportCfg.quality, (v) => { exportCfg.quality = v; s.rebuild(); }));
        const [W, H] = EF.exportSize(p, exportCfg.res);
        const bpp = { standard: 0.08, high: 0.13, max: 0.2 }[exportCfg.quality];
        const mb = (Math.min(120e6, W * H * exportCfg.fps * bpp) * player.duration()) / 8 / 1e6;
        b.appendChild(h(`<div class="note">${W}×${H} · ${exportCfg.fps} fps · ${EF.fmtTime(player.duration())} · ${EF.T('perkiraan {mb} MB. Render frame-per-frame, jadi tidak ada frame yang hilang. Resolusi abu-abu tidak didukung encoder HP ini.', { mb: mb < 1 ? '<1' : Math.round(mb) })}</div>`));
        const go = h(`<button class="btn lime block">${icon('upload')}Ekspor sekarang</button>`);
        go.onclick = () => { s.close(); runExport(); };
        b.appendChild(go);
      }, { modal: true });
    }
    async function runExport() {
      player.pause();
      const s = EF.settings();
      Object.assign(s, { res: exportCfg.res, fps: exportCfg.fps, quality: exportCfg.quality, watermark: exportCfg.watermark });
      EF.saveSettings(s);
      const prog = UI.progress('Menyiapkan…');
      const ac = new AbortController();
      prog.onCancel(() => ac.abort());
      const entry = { close: () => ac.abort() };
      UI.stack.push(entry);
      try {
        const fn = exportCfg.format === 'photo' ? EF.exportPhoto : EF.exportVideo;
        const r = await fn(p, { ...exportCfg, name: p.name, signal: ac.signal, onProgress: (f, c, m) => prog.set(f, c, m) });
        const acts = h(`<div style="display:flex;gap:10px"></div>`);
        const share = h(`<button class="btn">${icon('share-2')}Bagikan</button>`);
        const done = h(`<button class="btn lime">Selesai</button>`);
        share.onclick = () => window.EditFlyNative ? EditFlyNative.shareLast(r.name, r.mime) : UI.toast('Sudah diunduh');
        done.onclick = () => prog.close();
        acts.append(share, done);
        prog.done(`${esc(EF.T('Tersimpan di galeri'))}<br><b>${esc(r.where)}</b><br>${r.w}×${r.h}${r.mime === 'video/mp4' || exportCfg.format === 'live' ? ' · ' + exportCfg.fps + ' fps' : ''}`, acts);
      } catch (e) {
        prog.close();
        if (e.message !== 'Dibatalkan') UI.dialog({ title: 'Ekspor gagal', text: e.message || String(e), cancel: null });
        else UI.toast('Ekspor dibatalkan');
      } finally {
        UI.stack.splice(UI.stack.indexOf(entry), 1);
      }
    }

    async function thumbnail() {
      const c = document.createElement('canvas');
      const k = 360 / Math.max(p.w, p.h);
      c.width = Math.round(p.w * k); c.height = Math.round(p.h * k);
      const t = Math.min(EF.projectDuration(p) * 0.3, 1.5);
      EF.render(c.getContext('2d'), p, t, { scale: k, src: EF.media.src, mbOverride: false });
      return c.toDataURL('image/jpeg', 0.75);
    }

    // ---------- Wiring ----------
    root.addEventListener('click', async (e) => {
      const a = e.target.closest('[data-a]');
      if (!a) return;
      switch (a.dataset.a) {
        case 'close': exit(); break;
        case 'play': player.toggle(); break;
        case 'undo': if (hIdx > 0) restore(hIdx - 1); break;
        case 'redo': if (hIdx < history.length - 1) restore(hIdx + 1); break;
        case 'kf': toggleKeyframeAll(); break;
        case 'export': case 'export-cfg': player.pause(); exportSheet(); break;
      }
    });
    kfBtn.addEventListener('contextmenu', (e) => { e.preventDefault(); jumpKey(1); });

    let exiting = false;
    async function exit() {
      if (exiting) return;
      exiting = true;
      player.pause();
      clearTimeout(saveTimer);
      try { p.thumb = await thumbnail(); } catch (e) { }
      p.updated = Date.now();
      await EF.store.put('projects', p);
      ro.disconnect();
      player.destroy();
      EF.media.releaseLayers(new Set());
      root.remove();
      EF.app.editor = null;
      onExit && onExit(p);
    }

    const api = {
      root, player,
      back() { if (UI.closeTop()) return true; if (sel) { sel = null; refreshAll(); return true; } exit(); return true; },
      pause() { player.pause(); EF.store.put('projects', p); },
    };
    EF.app.editor = api;
    player.resize();
    refreshAll();
    player.seek(0);
    return api;
  };
})();
