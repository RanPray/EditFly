// Small UI toolkit shared by every screen.
(function () {
  const EF = (window.EF = window.EF || {});
  const UI = (EF.ui = {});

  UI.esc = (s) => String(s == null ? '' : s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  UI.h = function (html) {
    const t = document.createElement('template');
    t.innerHTML = html.trim();
    return t.content.firstElementChild;
  };
  UI.$ = (root, sel) => root.querySelector(sel);
  UI.$$ = (root, sel) => [...root.querySelectorAll(sel)];

  let lastToast = null;
  UI.toast = function (msg, ms = 2200) {
    if (lastToast) lastToast.remove();
    const t = UI.h(`<div class="toast glass"><span>${UI.esc(msg)}</span></div>`);
    lastToast = t;
    document.getElementById('app').appendChild(t);
    setTimeout(() => { t.classList.add('out'); setTimeout(() => t.remove(), 360); }, ms);
  };

  // Screen transitions (iOS-style push / pop / zoom). Resolves when the animation ends.
  UI.animate = function (el, cls) {
    return new Promise((res) => {
      if (EF.reduceMotion && EF.reduceMotion()) { res(); return; }
      el.classList.add(cls);
      const done = () => { el.classList.remove(cls); res(); };
      el.addEventListener('animationend', done, { once: true });
      setTimeout(done, 450);
    });
  };
  UI.stagger = function (container) {
    [...container.children].forEach((c, i) => c.style.setProperty('--i', Math.min(i, 12)));
    container.classList.add('stagger');
  };

  UI.haptic = (ms = 12) => { try { navigator.vibrate && navigator.vibrate(ms); } catch (e) { } };

  // Stack of open overlays so the Android back button closes the top one first.
  UI.stack = [];
  UI.closeTop = function () {
    const top = UI.stack[UI.stack.length - 1];
    if (top) { top.close(); return true; }
    return false;
  };

  UI.dialog = function ({ title, text, body, ok = 'OK', cancel = 'Batal', danger }) {
    return new Promise((res) => {
      const d = UI.h(`<div class="dialog"><div class="box glass">
        ${title ? `<h3>${UI.esc(title)}</h3>` : ''}${text ? `<p>${UI.esc(text)}</p>` : ''}
        <div class="bd"></div>
        <div class="acts">${cancel ? `<button class="btn ghost" data-a="0">${UI.esc(cancel)}</button>` : ''}
        <button class="btn ${danger ? 'danger' : 'lime'}" data-a="1">${UI.esc(ok)}</button></div></div></div>`);
      if (body) UI.$(d, '.bd').appendChild(body);
      const entry = { close: () => done(false) };
      function done(v) {
        d.remove();
        UI.stack.splice(UI.stack.indexOf(entry), 1);
        res(v);
      }
      d.addEventListener('click', (e) => {
        const a = e.target.closest('[data-a]');
        if (a) done(a.dataset.a === '1');
        else if (e.target === d) done(false);
      });
      UI.stack.push(entry);
      document.getElementById('app').appendChild(d);
      const inp = d.querySelector('input,textarea');
      if (inp) setTimeout(() => inp.focus(), 50);
    });
  };
  UI.confirm = (title, text, ok = 'Ya', danger) => UI.dialog({ title, text, ok, danger });
  UI.prompt = async function (title, value) {
    const inp = UI.h(`<input type="text" class="field" maxlength="80">`);
    inp.value = value || '';
    const ok = await UI.dialog({ title, body: inp, ok: 'Simpan' });
    return ok ? inp.value.trim() : null;
  };

  /**
   * Bottom sheet. opts: { title, modal, onClose, actions: html }
   * build(body, sheetApi) fills the body. Returns api { el, body, close, rebuild }.
   */
  UI.sheet = function (title, build, opts = {}) {
    const wrap = UI.h(`<div class="sheet-wrap ${opts.modal ? 'modal' : ''}"><div class="sheet glass">
      <div class="grabzone"></div><div class="grab"></div>
      <div class="sheet-h"><b>${UI.esc(title)}</b>${opts.actions || ''}<button class="iconbtn glass" data-close data-press aria-label="Selesai">${icon('check')}</button></div>
      <div class="sheet-b"></div></div></div>`);
    const body = UI.$(wrap, '.sheet-b');
    const api = {
      el: wrap, body,
      close() {
        if (api.closed) return;
        api.closed = true;
        UI.stack.splice(UI.stack.indexOf(api), 1);
        const s = UI.$(wrap, '.sheet');
        s.style.transform = '';
        s.classList.add(s.classList.contains('morph') ? 'unmorph' : 'closing');
        wrap.classList.add('closing');
        setTimeout(() => wrap.remove(), 230);
        opts.onClose && opts.onClose();
      },
      rebuild() { const st = body.scrollTop; body.innerHTML = ''; build(body, api); body.scrollTop = st; },
    };
    UI.$(wrap, '[data-close]').onclick = () => api.close();
    // Drag the grabber down to dismiss, with rubber-banding upwards.
    const sheetEl = UI.$(wrap, '.sheet'), gz = UI.$(wrap, '.grabzone');
    let dy0 = null, last = [];
    gz.addEventListener('pointerdown', (e) => { gz.setPointerCapture(e.pointerId); dy0 = e.clientY; last = [[e.clientY, performance.now()]]; sheetEl.style.animation = 'none'; sheetEl.style.transition = 'none'; });
    gz.addEventListener('pointermove', (e) => {
      if (dy0 == null) return;
      let d = e.clientY - dy0;
      if (d < 0) d = -Math.sqrt(-d) * 3;
      sheetEl.style.transform = `translateY(${d}px)`;
      last.push([e.clientY, performance.now()]); if (last.length > 5) last.shift();
    });
    const endDrag = (e) => {
      if (dy0 == null) return;
      const d = e.clientY - dy0, a = last[0], b = last[last.length - 1];
      const v = b[1] > a[1] ? (b[0] - a[0]) / (b[1] - a[1]) : 0;
      dy0 = null;
      if (d > 110 || v > 0.6) { sheetEl.style.transition = 'transform .28s cubic-bezier(.32,.72,0,1)'; sheetEl.style.transform = 'translateY(120%)'; setTimeout(() => api.close(), 200); }
      else { sheetEl.style.transition = 'transform .45s cubic-bezier(.34,1.56,.64,1)'; sheetEl.style.transform = ''; }
    };
    gz.addEventListener('pointerup', endDrag);
    gz.addEventListener('pointercancel', endDrag);
    if (opts.modal) wrap.addEventListener('click', (e) => { if (e.target === wrap) api.close(); });
    build(body, api);
    UI.stack.push(api);
    (opts.parent || document.getElementById('app')).appendChild(wrap);
    // Liquid Glass morph: the sheet grows out of the control that opened it, and shrinks back into it.
    if (opts.from && opts.from.isConnected) {
      const a = opts.from.getBoundingClientRect(), r = sheetEl.getBoundingClientRect();
      sheetEl.style.transformOrigin = `${a.left + a.width / 2 - r.left}px ${a.top + a.height / 2 - r.top}px`;
      sheetEl.style.setProperty('--msx', Math.max(0.08, a.width / r.width).toFixed(3));
      sheetEl.style.setProperty('--msy', Math.max(0.05, a.height / r.height).toFixed(3));
      sheetEl.classList.add('morph');
    }
    return api;
  };

  /**
   * Slider row. o: { label, min, max, step, value, fmt, onInput(v), onChange(v), kf: { state:'on'|'has'|'', onToggle } }
   */
  UI.slider = function (o) {
    const el = UI.h(`<div class="sl"><div class="sl-top"><label>${UI.esc(o.label)}</label><output></output>
      ${o.kf ? `<button class="sl-kf ${o.kf.state || ''}" title="Keyframe">${icon('diamond')}</button>` : ''}</div>
      <input type="range"></div>`);
    const r = UI.$(el, 'input'), out = UI.$(el, 'output');
    r.min = o.min; r.max = o.max; r.step = o.step || (o.max - o.min) / 200; r.value = o.value;
    const fmt = o.fmt || ((v) => (Math.abs(v) >= 10 ? Math.round(v) : (+v).toFixed(2)));
    const paint = () => {
      out.textContent = fmt(+r.value);
      r.style.setProperty('--p', ((r.value - o.min) / (o.max - o.min)) * 100 + '%');
    };
    paint();
    r.addEventListener('input', () => { paint(); o.onInput && o.onInput(+r.value); });
    r.addEventListener('change', () => o.onChange && o.onChange(+r.value));
    if (o.kf) UI.$(el, '.sl-kf').onclick = () => o.kf.onToggle();
    el.set = (v) => { r.value = v; paint(); };
    return el;
  };

  UI.PALETTE = ['#FFFFFF', '#0F0F11', '#C8FF2E', '#FFD93D', '#FF9F45', '#FF4D5E', '#FF7AC6', '#B983FF', '#4D9BFF', '#2ED1B0', '#6BCB77', '#8B8B95'];
  UI.swatches = function (value, onPick, allowNone) {
    const el = UI.h(`<div class="swatches"></div>`);
    const draw = (v) => {
      el.innerHTML = '';
      if (allowNone) {
        const n = UI.h(`<button class="sw ${!v ? 'on' : ''}" style="background:linear-gradient(135deg,#222 45%,#FF4D5E 46%,#FF4D5E 54%,#222 55%)" title="Tanpa"></button>`);
        n.onclick = () => { onPick(''); draw(''); };
        el.appendChild(n);
      }
      for (const c of UI.PALETTE) {
        const b = UI.h(`<button class="sw ${c.toLowerCase() === String(v).toLowerCase() ? 'on' : ''}" style="background:${c}"></button>`);
        b.onclick = () => { onPick(c); draw(c); };
        el.appendChild(b);
      }
      const cu = UI.h(`<label class="sw custom"><input type="color"></label>`);
      const inp = UI.$(cu, 'input');
      inp.value = /^#[0-9a-f]{6}$/i.test(v) ? v : '#ffffff';
      inp.addEventListener('input', () => onPick(inp.value));
      inp.addEventListener('change', () => draw(inp.value));
      el.appendChild(cu);
    };
    draw(value);
    return el;
  };

  // Segmented control with a sliding glass capsule. Sheets often rebuild right after a pick,
  // so the last pick is remembered and the new control springs from the old position.
  let segMemo = null;
  UI.seg = function (opts, value, onPick) {
    const el = UI.h(`<div class="seg"><div class="ind glass"></div>${opts.map(([k, label]) => `<button>${UI.esc(label)}</button>`).join('')}</div>`);
    const key = opts.map((o) => o[0]).join('|');
    const idx = Math.max(0, opts.findIndex((o) => o[0] === value));
    const from = segMemo && segMemo.key === key && performance.now() - segMemo.t < 500 ? segMemo.from : idx;
    let prev = idx;
    const sel = EF.liquidSelect(el, { index: from, pad: 3, lens: false, onPick: (i) => {
      segMemo = { key, from: prev, t: performance.now() };
      prev = i;
      onPick(opts[i][0]);
    } });
    if (from !== idx) requestAnimationFrame(() => sel.set(idx));
    return el;
  };

  // File picker that works in the Android WebView (handled by onShowFileChooser).
  UI.pickFiles = function (accept, multiple) {
    return new Promise((res) => {
      const inp = document.createElement('input');
      inp.type = 'file';
      inp.accept = accept;
      inp.multiple = !!multiple;
      inp.style.display = 'none';
      document.body.appendChild(inp);
      let done = false;
      inp.addEventListener('change', () => { done = true; res([...inp.files]); inp.remove(); });
      // If the user backs out, some WebViews fire no event; resolve empty on next focus.
      window.addEventListener('focus', function f() {
        window.removeEventListener('focus', f);
        setTimeout(() => { if (!done) { res([]); inp.remove(); } }, 1200);
      });
      inp.click();
    });
  };

  UI.progress = function (title) {
    const el = UI.h(`<div class="progress">
      <canvas class="pv" width="10" height="10"></canvas>
      <div class="pct">0%</div><div class="bar"><i></i></div>
      <div class="msg">${UI.esc(title)}</div>
      <button class="btn ghost" data-c>Batal</button></div>`);
    const pv = UI.$(el, '.pv'), pct = UI.$(el, '.pct'), bar = UI.$(el, '.bar i'), msg = UI.$(el, '.msg');
    document.getElementById('app').appendChild(el);
    let last = 0;
    return {
      el,
      set(f, canvas, text) {
        pct.textContent = Math.floor(f * 100) + '%';
        bar.style.width = f * 100 + '%';
        if (text) msg.textContent = text;
        const now = performance.now();
        if (canvas && now - last > 250) {
          last = now;
          const k = 360 / Math.max(canvas.width, canvas.height);
          pv.width = Math.round(canvas.width * k); pv.height = Math.round(canvas.height * k);
          pv.getContext('2d').drawImage(canvas, 0, 0, pv.width, pv.height);
        }
      },
      onCancel(fn) { UI.$(el, '[data-c]').onclick = fn; },
      done(text, actions) {
        pct.outerHTML = `<div class="ok">${icon('check')}</div>`;
        UI.$(el, '.bar').remove();
        msg.innerHTML = text;
        const c = UI.$(el, '[data-c]');
        c.replaceWith(actions);
      },
      close() { el.remove(); },
    };
  };
})();
