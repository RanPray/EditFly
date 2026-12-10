// App shell: home, templates, template use flow, settings, tutorial and back handling.
(function () {
  const EF = (window.EF = window.EF || {});
  const UI = EF.ui, { h, $, esc } = UI;
  const app = (EF.app = { tab: 'home', editor: null, sub: null });
  const appEl = document.getElementById('app');

  EF.settings = () => Object.assign({ res: '1080p', fps: 30, quality: 'high' }, JSON.parse(localStorage.getItem('ef.settings') || '{}'));
  EF.saveSettings = (s) => localStorage.setItem('ef.settings', JSON.stringify(s));

  let shell = null, tabs = null;
  const TABS = ['home', 'templates', 'settings'];
  function renderShell() {
    if (shell) shell.remove();
    shell = h(`<div class="screen">
      <div class="body" style="flex:1;display:flex;flex-direction:column;min-height:0;position:relative"></div>
      <div class="edge-top"></div><div class="edge-bottom"></div>
      <div class="navbar glass"><b></b></div>
      <nav class="tabbar glass" data-lens="22,20,10">
        <div class="ind glass"></div>
        <button data-tab="home">${icon('clapperboard')}<span>Edit</span></button>
        <button data-tab="templates">${icon('layout-template')}<span>Template</span></button>
        <button data-tab="settings">${icon('settings')}<span>Pengaturan</span></button>
      </nav></div>`);
    appEl.appendChild(shell);
    const bar = $(shell, '.tabbar');
    tabs = EF.liquidSelect(bar, { index: TABS.indexOf(app.tab), onPick: (i) => go(TABS[i]) });
    // Minimized bar: a tap expands it again (iOS 26 tab bar minimize-on-scroll).
    bar.addEventListener('click', () => { if (bar.classList.contains('mini')) setMini(false); });
    $(shell, '.body').addEventListener('scroll', onScroll, true);
    go(app.tab, true);
  }

  // Scrolling down shrinks the tab bar to a capsule and turns the large title into a
  // compact glass bar; scrolling up brings both back.
  let lastY = 0, mini = false;
  function setMini(v) {
    if (mini === v) return;
    mini = v;
    $(shell, '.tabbar').classList.toggle('mini', v);
  }
  function onScroll(e) {
    const el = e.target;
    if (!el.classList || !el.classList.contains('scroll')) return;
    const y = el.scrollTop, dy = y - lastY;
    lastY = y;
    if (y < 30 || dy < -8) setMini(false);
    else if (dy > 8 && y > 90) setMini(true);
    const title = el.querySelector('.largetitle');
    const nav = $(shell, '.navbar');
    const p = EF.clamp((y - 24) / 44, 0, 1);
    if (title) {
      title.style.opacity = (1 - p).toFixed(3);
      title.style.transform = `scale(${(1 - p * 0.06).toFixed(4)})`;
    }
    nav.style.opacity = p.toFixed(3);
    nav.style.transform = `translateY(${((1 - p) * -8).toFixed(1)}px)`;
    nav.classList.toggle('on', p > 0.5);
  }

  function go(tab, first) {
    app.tab = tab;
    tabs && tabs.set(TABS.indexOf(tab));
    const body = $(shell, '.body');
    // Pages still fading out from earlier fast taps are dropped right away.
    [...body.children].forEach((c) => { if (c.classList.contains('leaving')) c.remove(); });
    const old = body.firstElementChild;
    const page = h(`<div class="screen tabpage" style="background:transparent"></div>`);
    body.appendChild(page);
    ({ home, templates, settings })[tab](page);
    lastY = 0;
    setMini(false);
    const nav = $(shell, '.navbar');
    nav.style.opacity = 0;
    nav.classList.remove('on');
    const t = page.querySelector('.largetitle');
    $(nav, 'b').textContent = tab === 'home' ? 'EditFly' : t ? t.textContent : '';
    if (!old) return;
    if (first || EF.reduceMotion()) { old.remove(); return; }
    old.classList.add('leaving');
    page.classList.add('entering');
    setTimeout(() => { old.remove(); page.classList.remove('entering'); }, 220);
  }
  app.go = (t) => { closeSub(); go(t); };

  // ---------- Home ----------
  async function home(body) {
    const el = h(`<div class="scroll page">
      <div class="appbar"><div class="brand"><img src="img/logo.svg" alt=""><b>EditFly</b></div><div class="sp"></div>
        <button class="iconbtn glass" data-a="tutorial" data-press aria-label="Tutorial">${icon('book-open')}</button>
        <button class="iconbtn glass" data-a="settings" data-press aria-label="Pengaturan">${icon('settings')}</button></div>
      <div class="largetitle">Buat sesuatu<br>yang bergerak.</div>
      <button class="hero" data-a="new" data-press><div class="shine"></div><div class="plus">${icon('plus')}</div><div><b>Proyek baru</b><span>Pilih foto & video untuk mulai edit</span></div>
        <img class="deco" src="img/mark.svg" alt=""></button>
      <div class="quick">
        <button data-a="templates" data-press>${icon('layout-template')}Template</button>
        <button data-a="import" data-press>${icon('file-up')}Impor .preset</button>
        <button data-a="blank" data-press>${icon('rectangle-vertical')}Kanvas kosong</button>
        <button data-a="tutorial" data-press>${icon('book-open')}Tutorial</button>
      </div>
      <div class="sechead"><h2>Proyek</h2><span class="count"></span></div>
      <div class="list"></div>
    </div>`);
    body.appendChild(el);
    UI.stagger($(el, '.quick'));
    el.onclick = async (e) => {
      const a = e.target.closest('[data-a]');
      if (!a) return;
      if (a.dataset.a === 'new') newProject();
      if (a.dataset.a === 'blank') blankProject();
      if (a.dataset.a === 'templates') go('templates');
      if (a.dataset.a === 'settings') go('settings');
      if (a.dataset.a === 'import') importPreset();
      if (a.dataset.a === 'tutorial') app.tutorial();
    };
    const projects = (await EF.store.all('projects')).sort((a, b) => b.updated - a.updated);
    $(el, '.count').textContent = projects.length ? EF.T('{n} proyek', { n: projects.length }) : '';
    const list = $(el, '.list');
    if (!projects.length) {
      list.appendChild(h(`<div class="empty"><b>Belum ada proyek</b>Tekan “Proyek baru” atau coba salah satu template.</div>`));
      return;
    }
    const grid = h(`<div class="grid2"></div>`);
    for (const p of projects) {
      const c = h(`<div class="pcard"><button class="th" data-press style="${p.thumb ? `background-image:url(${p.thumb})` : ''};width:100%"><span class="dur glass">${EF.fmtTime(EF.projectDuration(p))}</span></button>
        <div class="nm">${esc(p.name)}</div><div class="meta">${new Date(p.updated).toLocaleDateString(EF.locale, { day: 'numeric', month: 'short', year: 'numeric' })} · ${esc(p.ratio)}</div>
        <button class="iconbtn more" aria-label="Menu">${icon('ellipsis-vertical')}</button></div>`);
      $(c, '.th').onclick = () => openProject(p);
      $(c, '.more').onclick = () => projectMenu(p);
      grid.appendChild(c);
    }
    UI.stagger(grid);
    list.appendChild(grid);
  }

  function projectMenu(p) {
    UI.sheet(p.name, (b, s) => {
      const items = [['Buka', 'folder-open', () => openProject(p)], ['Ganti nama', 'type', async () => {
        const n = await UI.prompt('Nama proyek', p.name);
        if (n) { p.name = n; await EF.store.put('projects', p); go('home'); }
      }], ['Duplikat', 'copy', async () => {
        const c = EF.clone(p); c.id = EF.uid(); c.name = p.name + EF.T(' (salinan)'); c.updated = Date.now();
        await EF.store.put('projects', c); go('home');
      }], ['Hapus', 'trash-2', async () => {
        if (await UI.confirm('Hapus proyek?', `“${p.name}” akan dihapus permanen.`, 'Hapus', true)) {
          await EF.store.del('projects', p.id); EF.store.gc(); go('home');
        }
      }]];
      for (const [label, ic, fn] of items) {
        const r = h(`<button class="row">${icon(ic)}<div class="grow">${label}</div></button>`);
        r.onclick = () => { s.close(); fn(); };
        b.appendChild(r);
      }
    }, { modal: true });
  }

  async function newProject() {
    const files = await UI.pickFiles('image/*,video/*', true);
    if (!files.length) return;
    const p = EF.newProject('9:16');
    p.magnetic = true;
    const prog = UI.progress('Mengimpor media…');
    try {
      let t = 0, i = 0;
      for (const f of files) {
        prog.set(i++ / files.length, null, 'Mengimpor ' + f.name);
        const id = await EF.store.addMedia(f, f.name);
        const info = await EF.media.load(id);
        if (info.missing || info.kind === 'audio') continue;
        if (!p.layers.length && info.w && info.h) [p.ratio, p.w, p.h] = EF.frameFor(info.w, info.h);
        const dur = info.kind === 'image' ? 3 : info.dur;
        p.layers.push(EF.newLayer(p, info.kind, { mediaId: id, name: f.name.replace(/\.[^.]+$/, ''), start: t, dur, track: 0, fit: EF.fitFor(p, info.w, info.h) }));
        t += dur;
      }
    } finally { prog.close(); }
    if (!p.layers.length) return UI.toast('Tidak ada media yang bisa dibuka');
    await EF.store.put('projects', p);
    openProject(p);
  }
  async function blankProject() {
    const p = EF.newProject('9:16');
    p.magnetic = true;
    const T = EF.newLayer(p, 'text', { text: 'EditFly', dur: 3, track: 1 });
    p.layers.push(T);
    await EF.store.put('projects', p);
    openProject(p);
  }

  async function openProject(p) {
    if (app.editor) return;
    closeSub();
    await EF.openEditor(p, { onExit: () => go(app.tab === 'templates' ? 'templates' : 'home') });
  }
  app.openProject = openProject;

  // ---------- Templates ----------
  async function allTemplates() {
    const imported = (await EF.store.all('presets')).sort((a, b) => b.created - a.created);
    return imported.concat(EF.BUILTIN_TEMPLATES);
  }

  // Animated preview of a template with demo pictures in the slots.
  function previewSrc(tpl) {
    const slots = EF.preset.slotsOf(tpl.project);
    const off = [...String(tpl.id)].reduce((a, c) => a + c.charCodeAt(0), 0);
    return (L) => {
      if (L.slot && !L.mediaId) return EF.demoSource(slots.indexOf(L) + off);
      return EF.media.src(L);
    };
  }
  async function drawCover(cv, tpl) {
    const p = tpl.project;
    await Promise.all(p.layers.filter((L) => L.mediaId).map((L) => EF.media.load(L.mediaId)));
    const k = 240 / Math.max(p.w, p.h);
    cv.width = Math.round(p.w * k); cv.height = Math.round(p.h * k);
    const d = EF.projectDuration(p);
    EF.render(cv.getContext('2d'), p, Math.min(d * 0.45, d - 0.05), { scale: k, src: previewSrc(tpl), mbOverride: false });
  }

  async function templates(body) {
    const el = h(`<div class="scroll page">
      <div class="appbar"><div class="sp"></div>
        <button class="btn glass" data-a="import" data-press style="height:40px">${icon('file-up')}<span style="position:relative;z-index:3">Impor .preset</span></button></div>
      <div class="largetitle">Template</div>
      <div class="chips"><button class="chip on" data-f="all">Semua</button><button class="chip" data-f="mine">Preset saya</button><button class="chip" data-f="builtin">Bawaan</button></div>
      <div class="grid2 list"></div></div>`);
    body.appendChild(el);
    let filter = 'all';
    $(el, '[data-a=import]').onclick = importPreset;
    $(el, '.chips').onclick = (e) => {
      const c = e.target.closest('[data-f]');
      if (!c) return;
      filter = c.dataset.f;
      el.querySelectorAll('[data-f]').forEach((x) => x.classList.toggle('on', x === c));
      fill();
    };
    const all = await allTemplates();
    function fill() {
      const list = $(el, '.list');
      list.innerHTML = '';
      const items = all.filter((t) => filter === 'all' || (filter === 'mine' ? !t.builtin : t.builtin));
      if (!items.length) {
        list.style.display = 'block';
        list.appendChild(h(`<div class="empty"><b>Belum ada preset</b>Impor file .preset lewat tombol di atas atau dari Pengaturan. Kamu juga bisa membuat preset sendiri dari editor → Preset.</div>`));
        return;
      }
      list.style.display = '';
      for (const t of items) {
        const card = h(`<button class="tcard" data-press><canvas></canvas>${t.builtin ? '' : '<span class="badge">PRESET</span>'}
          <span class="slots glass">${icon('image')}${t.slots}</span>
          <div class="nm">${esc(t.name)}</div><div class="meta">${EF.fmtTime(EF.projectDuration(t.project))} · ${t.slots} foto</div></button>`);
        const cv = $(card, 'canvas');
        if (t.cover) { const c2 = h(`<div class="cv" style="background-image:url(${t.cover})"></div>`); cv.replaceWith(c2); }
        else drawCover(cv, t);
        card.onclick = () => templateDetail(t);
        list.appendChild(card);
      }
      UI.stagger(list);
    }
    fill();
  }

  function templateDetail(tpl) {
    let player = null;
    const s = UI.sheet(tpl.name, (b) => {
      const box = h(`<div style="height:min(52vh,460px);display:grid;place-items:center;background:#000;border-radius:16px;overflow:hidden;position:relative"><canvas style="border-radius:8px"></canvas></div>`);
      b.appendChild(box);
      b.appendChild(h(`<div class="note" style="padding-top:12px">${esc(tpl.desc || '')}<br>${tpl.slots} slot foto · ${EF.fmtTime(EF.projectDuration(tpl.project))} · ${esc(tpl.project.ratio)}</div>`));
      const use = h(`<button class="btn lime block">${icon('image')}Gunakan template</button>`);
      use.onclick = async () => {
        const files = await UI.pickFiles('image/*,video/*', true);
        if (!files.length) return;
        s.close();
        useTemplate(tpl, files);
      };
      b.appendChild(use);
      if (!tpl.builtin) {
        const del = h(`<button class="btn danger block" style="margin-top:10px">${icon('trash-2')}Hapus preset</button>`);
        del.onclick = async () => {
          if (!(await UI.confirm('Hapus preset?', `“${tpl.name}” akan dihapus dari Template.`, 'Hapus', true))) return;
          await EF.store.del('presets', tpl.id); EF.store.gc(); s.close(); go('templates');
        };
        b.appendChild(del);
      }
      requestAnimationFrame(async () => {
        await Promise.all(tpl.project.layers.filter((L) => L.mediaId).map((L) => EF.media.load(L.mediaId)));
        const cv = $(box, 'canvas');
        const src = previewSrc(tpl);
        player = new EF.Player(cv, () => tpl.project);
        player.loop = true;
        player.src = src;
        player.resize();
        player.play();
      });
    }, { modal: true, onClose: () => { player && player.destroy(); EF.media.pauseAll(); } });
  }

  async function filesToMedia(files, prog) {
    const ids = [], kinds = [];
    let i = 0;
    for (const f of files) {
      prog && prog.set(i++ / files.length, null, 'Mengimpor ' + f.name);
      const id = await EF.store.addMedia(f, f.name);
      const info = await EF.media.load(id);
      if (info.missing || info.kind === 'audio') continue;
      ids.push(id); kinds.push(info.kind);
    }
    return [ids, kinds];
  }

  async function useTemplate(tpl, files) {
    const prog = UI.progress('Menyiapkan template…');
    let p;
    try {
      const [ids, kinds] = await filesToMedia(files, prog);
      if (!ids.length) { prog.close(); return UI.toast('Tidak ada foto/video yang bisa dibuka'); }
      p = EF.preset.instantiate(tpl, ids, kinds);
      await EF.store.put('projects', p);
    } finally { prog.close(); }
    if (files.length < tpl.slots) UI.toast(`Template butuh ${tpl.slots} foto, foto kamu dipakai berulang`, 3000);
    templateUse(p);
  }

  // Simple CapCut-style "use template" screen: preview, replace slots, export or edit further.
  async function templateUse(p) {
    closeSub();
    await Promise.all(p.layers.filter((L) => L.mediaId).map((L) => EF.media.load(L.mediaId)));
    const el = h(`<div class="screen ed">
      <div class="ed-top"><button class="iconbtn glass" data-press data-a="back" aria-label="Kembali">${icon('chevron-left')}</button><b style="font-size:16px">${esc(p.name)}</b><div class="sp"></div>
        <button class="exp glass tint" data-press data-a="export">${icon('upload')}Ekspor</button></div>
      <div class="ed-preview"><canvas></canvas></div>
      <div class="ed-transport"><div class="time"></div><div class="sp"></div><button class="play glass" data-press data-a="play">${icon('pause')}</button><div class="sp"></div>
        <button class="btn glass" data-press data-a="edit" style="height:40px">${icon('sliders-horizontal')}<span style="position:relative;z-index:3">Edit</span></button></div>
      <canvas class="scrub"></canvas>
      <div class="note" style="padding:6px 16px 0">Ketuk slot untuk ganti foto. “Edit” membuka editor lengkap (keyframe, efek, hapus klip).</div>
      <div class="slotbar"></div>
    </div>`);
    appEl.appendChild(el);
    UI.animate(el, 'anim-push');
    app.sub = { el, close: () => { player.destroy(); EF.media.releaseLayers(new Set()); app.sub = null; UI.animate(el, 'anim-popout').then(() => el.remove()); } };
    const player = new EF.Player($(el, '.ed-preview canvas'), () => p);
    player.loop = true;
    const timeEl = $(el, '.time'), scrub = $(el, '.scrub');
    const drawScrub = () => {
      const r = scrub.getBoundingClientRect(), dpr = window.devicePixelRatio || 1;
      if (scrub.width !== Math.round(r.width * dpr)) { scrub.width = Math.round(r.width * dpr); scrub.height = Math.round(r.height * dpr); }
      const x = scrub.getContext('2d'), W = scrub.width, H = scrub.height, f = player.time / player.duration();
      x.clearRect(0, 0, W, H);
      x.fillStyle = '#32323A'; x.fillRect(0, H / 2 - 2 * dpr, W, 4 * dpr);
      x.fillStyle = '#C8FF2E'; x.fillRect(0, H / 2 - 2 * dpr, W * f, 4 * dpr);
      x.fillStyle = '#fff'; x.beginPath(); x.arc(EF.clamp(W * f, 8 * dpr, W - 8 * dpr), H / 2, 8 * dpr, 0, Math.PI * 2); x.fill();
    };
    player.onTime = (t) => { timeEl.innerHTML = `<b>${EF.fmtTime(t, true)}</b> / ${EF.fmtTime(player.duration())}`; drawScrub(); };
    player.onPlay = (on) => { $(el, '[data-a=play]').innerHTML = icon(on ? 'pause' : 'play'); };
    const scrubAt = (e) => { const r = scrub.getBoundingClientRect(); player.seek(((e.clientX - r.left) / r.width) * player.duration()); };
    scrub.addEventListener('pointerdown', (e) => { scrub.setPointerCapture(e.pointerId); player.pause(); scrubAt(e); });
    scrub.addEventListener('pointermove', (e) => { if (e.buttons || e.pressure) scrubAt(e); });
    const ro = new ResizeObserver(() => player.resize());
    ro.observe($(el, '.ed-preview'));
    const bar = $(el, '.slotbar');
    function slots() {
      bar.innerHTML = '';
      EF.preset.slotsOf(p).forEach((L, i) => {
        const info = L.mediaId && EF.media.get(L.mediaId);
        const b = h(`<button style="${info && info.thumb ? `background-image:url(${info.thumb})` : ''}"><span>${i + 1}</span></button>`);
        b.onclick = async () => {
          player.seek(L.start + 0.01);
          bar.querySelectorAll('button').forEach((x) => x.classList.remove('on'));
          b.classList.add('on');
          const [f] = await UI.pickFiles('image/*,video/*', false);
          if (!f) return;
          const [ids, kinds] = await filesToMedia([f]);
          if (!ids.length) return;
          L.mediaId = ids[0]; L.type = kinds[0]; L.trimIn = 0;
          await EF.store.put('projects', p);
          slots(); player.invalidate();
        };
        bar.appendChild(b);
      });
    }
    slots();
    el.onclick = async (e) => {
      const a = e.target.closest('[data-a]');
      if (!a) return;
      if (a.dataset.a === 'back') { ro.disconnect(); app.sub.close(); }
      if (a.dataset.a === 'play') player.toggle();
      if (a.dataset.a === 'edit') { ro.disconnect(); player.pause(); app.sub.close(); openProject(p); }
      if (a.dataset.a === 'export') { ro.disconnect(); player.pause(); app.sub.close(); const ed = await EF.openEditor(p, { onExit: () => go('home') }); ed.root.querySelector('[data-a=export]').click(); }
    };
    player.resize();
    player.play();
  }
  function closeSub() { if (app.sub) app.sub.close(); }

  async function importPreset() {
    const files = await UI.pickFiles('.preset,application/json,application/octet-stream,*/*', true);
    if (!files.length) return;
    let n = 0;
    for (const f of files) {
      try {
        if (!/\.preset$/i.test(f.name) && !/json/.test(f.type)) throw new Error('Pilih file berakhiran .preset');
        const obj = await EF.preset.parse(f);
        await EF.preset.install(obj);
        n++;
      } catch (e) { UI.dialog({ title: 'Gagal impor ' + f.name, text: e.message, cancel: null }); }
    }
    if (n) { UI.toast(EF.T('{n} preset diimpor — lihat di Template', { n })); go('templates'); }
  }
  app.importPreset = importPreset;

  // .efek files go to Efek saya (editor → Efek → Efek saya).
  async function importEfek() {
    const files = await UI.pickFiles('.efek,application/json,application/octet-stream,*/*', true);
    let n = 0;
    for (const f of files) {
      try {
        if (!/\.efek$/i.test(f.name) && !/json/.test(f.type)) throw new Error(EF.T('Pilih file berakhiran .efek'));
        EF.myfx.add(await EF.myfx.parse(f));
        n++;
      } catch (e) { UI.dialog({ title: 'Gagal impor ' + f.name, text: e.message, cancel: null }); }
    }
    if (n) UI.toast(EF.T('{n} efek diimpor — ada di Efek saya', { n }), 2200);
    return n;
  }
  app.importEfek = importEfek;

  // ---------- Settings ----------
  async function settings(body) {
    const s = EF.settings();
    const el = h(`<div class="scroll page"><div class="largetitle" style="margin-top:14px">Pengaturan</div>
      <div class="group"><h3>Tampilan</h3>
        <button class="row" data-a="lang">${icon('type')}<div class="grow"><div>Bahasa</div><div class="sub" data-noi18n>${esc(s.lang && s.lang !== 'auto' ? EF.LANGS[s.lang] : EF.T('Otomatis (bahasa HP)') + ' · ' + EF.LANGS[EF.lang])}</div></div>${icon('chevron-right')}</button>
        <div style="padding:2px 18px 6px" class="look"></div>
        <button class="row" data-a="solid">${icon('layers')}<div class="grow"><div>Kurangi transparansi</div><div class="sub">Panel solid tanpa efek kaca</div></div><span class="switch ${s.solid ? 'on' : ''}"></span></button>
        <button class="row" data-a="motion">${icon('zap')}<div class="grow"><div>Kurangi animasi</div><div class="sub">Matikan transisi dan efek pegas</div></div><span class="switch ${s.lessMotion ? 'on' : ''}"></span></button></div>
      <div class="group"><h3>Preset</h3>
        <button class="row" data-a="import">${icon('file-up')}<div class="grow"><div>Impor file .preset</div><div class="sub">Preset muncul di tab Template</div></div>${icon('chevron-right')}</button>
        <div class="presets"></div></div>
      <div class="group"><h3>Efek</h3>
        <button class="row" data-a="importfx">${icon('sparkles')}<div class="grow"><div>Impor file .efek</div><div class="sub">Muncul di editor → Efek → Efek saya</div></div>${icon('chevron-right')}</button></div>
      <div class="group"><h3>Ekspor default</h3><div style="padding:4px 16px 12px" class="exp"></div></div>
      <div class="group"><h3>Bantuan</h3>
        <button class="row" data-a="tutorial">${icon('book-open')}<div class="grow"><div>Tutorial edit mulus</div><div class="sub">Keyframe, easing, velocity, template</div></div>${icon('chevron-right')}</button></div>
      <div class="group"><h3>Penyimpanan</h3>
        <button class="row" data-a="gc">${icon('trash-2')}<div class="grow"><div>Bersihkan media tak terpakai</div><div class="sub storage">Menghitung…</div></div></button></div>
      <div class="group"><h3>Tentang</h3>
        <div class="row">${icon('info')}<div class="grow"><div>EditFly 1.0.0</div><div class="sub">Open source (GPL-3.0). Gratis, tanpa premium, tanpa watermark.</div></div></div>
        <div class="row">${icon('star')}<div class="grow"><div>Kontributor</div><div class="sub" data-noi18n>RanPray · Claude (Anthropic)</div></div></div>
        <div class="row">${icon('star')}<div class="grow"><div>Komponen open source</div><div class="sub" data-noi18n>AndroidLiquidGlass (Kyant, Apache-2.0) · liquidglass (shayann07, Apache-2.0) · MediaPipe Tasks Vision + Selfie Segmenter + BlazeFace (Google, Apache-2.0) · mp4-muxer (Vanilagy, MIT) · mp4box.js (GPAC, BSD-3-Clause) · Lucide icons (ISC) · Fonts: Inter, Montserrat, Bebas Neue, Anton, Pacifico, Playfair Display, Permanent Marker, Space Grotesk (SIL OFL 1.1) · Ide fitur: LibreCuts (MIT)</div></div></div>
      </div></div>`);
    body.appendChild(el);
    const look = $(el, '.look');
    look.appendChild(UI.slider({ label: 'Liquid Glass', min: 0, max: 1, step: 0.01, value: EF.glassLevel(), fmt: (v) => (v < 0.2 ? 'Jelas' : v > 0.8 ? 'Buram' : Math.round(v * 100) + '%'),
      onInput: (v) => { s.glass = v; EF.saveSettings(s); EF.applyLook(); } }));
    const exp = $(el, '.exp');
    exp.appendChild(h(`<div class="lbl">Resolusi</div>`));
    const rr = h(`<div class="chips" style="padding:0"></div>`);
    for (const r in EF.RESOLUTIONS) {
      const c = h(`<button class="chip ${s.res === r ? 'on' : ''}">${r}</button>`);
      c.onclick = () => { s.res = r; EF.saveSettings(s); rr.querySelectorAll('.chip').forEach((x) => x.classList.toggle('on', x === c)); };
      rr.appendChild(c);
    }
    exp.appendChild(rr);
    exp.appendChild(h(`<div class="lbl">Frame rate</div>`));
    exp.appendChild(UI.seg([[24, '24'], [30, '30'], [60, '60']], s.fps, (v) => { s.fps = v; EF.saveSettings(s); }));
    exp.appendChild(h(`<div class="lbl">Kualitas</div>`));
    exp.appendChild(UI.seg([['standard', 'Standar'], ['high', 'Tinggi'], ['max', 'Maks']], s.quality, (v) => { s.quality = v; EF.saveSettings(s); }));
    el.onclick = async (e) => {
      const a = e.target.closest('[data-a]');
      if (!a) return;
      if (a.dataset.a === 'import') importPreset();
      if (a.dataset.a === 'importfx') importEfek();
      if (a.dataset.a === 'tutorial') app.tutorial();
      if (a.dataset.a === 'lang') {
        UI.sheet('Bahasa', (b, sh) => {
          const list = h(`<div class="group" style="margin:0"></div>`);
          for (const k in EF.LANGS) {
            const on = (s.lang || 'auto') === k;
            const r = h(`<button class="row"><div class="grow" data-noi18n>${esc(k === 'auto' ? EF.T('Otomatis (bahasa HP)') : EF.LANGS[k])}</div>${on ? icon('check') : ''}</button>`);
            r.onclick = () => { s.lang = k; EF.saveSettings(s); location.reload(); };
            list.appendChild(r);
          }
          b.appendChild(list);
        });
      }
      if (a.dataset.a === 'solid' || a.dataset.a === 'motion') {
        const k = a.dataset.a === 'solid' ? 'solid' : 'lessMotion';
        s[k] = !s[k]; EF.saveSettings(s); EF.applyLook();
        $(a, '.switch').classList.toggle('on', s[k]);
        UI.haptic(10);
      }
      if (a.dataset.a === 'gc') { await EF.store.gc(); UI.toast('Media tak terpakai dibersihkan'); go('settings'); }
    };
    const presets = (await EF.store.all('presets')).sort((a, b) => b.created - a.created);
    const box = $(el, '.presets');
    for (const t of presets) {
      const r = h(`<div class="row"><div class="th" style="${t.cover ? `background-image:url(${t.cover})` : ''}"></div><div class="grow"><div>${esc(t.name)}</div><div class="sub">${t.slots} slot · ${EF.fmtTime(EF.projectDuration(t.project))}</div></div>
        <button class="iconbtn" aria-label="Hapus">${icon('trash-2')}</button></div>`);
      $(r, 'button').onclick = async () => {
        if (!(await UI.confirm('Hapus preset?', `“${t.name}” akan dihapus.`, 'Hapus', true))) return;
        await EF.store.del('presets', t.id); EF.store.gc(); go('settings');
      };
      box.appendChild(r);
    }
    if (navigator.storage && navigator.storage.estimate) {
      const est = await navigator.storage.estimate();
      $(el, '.storage').textContent = EF.T('Terpakai {n} MB', { n: (est.usage / 1e6).toFixed(1) });
    }
  }

  // ---------- Tutorial ----------
  app.tutorial = function () {
    const steps = [
      ['Mulai proyek', 'Tekan <kbd>Proyek baru</kbd>, pilih beberapa foto/video. Semuanya masuk ke track utama berurutan. Tombol <kbd>+</kbd> di ujung track utama menambah klip lagi.'],
      ['Gerakkan timeline', 'Geser timeline kiri-kanan untuk memindah playhead. Cubit dua jari untuk zoom. Ketuk klip untuk memilih, tarik gagang putih di ujungnya untuk memotong durasi.'],
      ['Pindah & susun klip', 'Tahan klip ± ½ detik sampai bergetar, lalu geser ke waktu atau track lain. Track lebih atas tampil di depan. Di track utama, klip otomatis rapat (magnetik).'],
      ['Keyframe ◆', 'Pilih klip, taruh playhead, tekan <kbd>◆</kbd> di atas timeline. Pindah ke waktu lain lalu geser/cubit objek di preview — keyframe baru dibuat otomatis. Di <kbd>Transform</kbd> tiap properti punya ◆ sendiri.'],
      ['Easing biar mulus', 'Buka <kbd>Easing</kbd> dengan playhead di antara dua keyframe. Pilih <kbd>Smooth</kbd> untuk gerak halus, <kbd>Snap</kbd>/<kbd>Punch</kbd> untuk gaya velocity, <kbd>Overshoot</kbd> untuk efek memantul, atau tarik titik putih di grafik.'],
      ['Edit velocity', 'Kombinasi favorit: Animasi Masuk <kbd>Velocity</kbd> (zoom punch + motion blur), efek <kbd>Shake</kbd> kecil, dan <kbd>Flash</kbd> 0.15 detik di tiap ketukan lagu. Pakai <kbd>Beat Zoom</kbd> dan isi BPM lagumu.'],
      ['Template & .preset', 'Di editor, tekan <kbd>Preset</kbd> untuk menyimpan proyek jadi file <kbd>.preset</kbd>; klip foto jadi slot. Teman mengimpor lewat <kbd>Pengaturan → Impor .preset</kbd>, lalu presetnya ada di tab <kbd>Template</kbd>: pilih foto, pratinjau, ekspor.'],
      ['Speed & kurva', 'Pilih klip video → <kbd>Speed</kbd>. <kbd>Normal</kbd> untuk 0.1x–10x, <kbd>Kurva</kbd> untuk Montage, Hero, Bullet, Velocity. Audio ikut kecepatan klip.'],
      ['Transisi', 'Ketuk tombol kecil di antara dua klip di timeline. Pilih Fade, Zoom, Spin, Glitch, Wipe dan lainnya, atur durasinya, atau <kbd>Terapkan ke semua</kbd>.'],
      ['Mask', 'Pilih klip → <kbd>Mask</kbd>: Linear, Cermin, Lingkaran atau Kotak. Atur posisi, ukuran, rotasi, feather, dan balik mask untuk efek split-screen.'],
      ['Beat sync', 'Tambah lagu lewat <kbd>Audio</kbd>, pilih klip audionya → <kbd>Beat</kbd>. Beat terdeteksi otomatis, klip menempel ke beat, dan <kbd>Beat sync</kbd> memotong klip track utama tepat di ketukan.'],
      ['Ekspor 60 fps / 4K', 'Tekan <kbd>Ekspor</kbd>, pilih resolusi sampai 4K dan 24–60 fps. EditFly merender frame demi frame, jadi hasil 60 fps tetap mulus meski HP lebih lambat — hanya prosesnya lebih lama. Video masuk ke galeri (Movies/EditFly).'],
    ];
    const el = h(`<div class="screen" style="z-index:45;padding-top:var(--sat)"><div class="appbar"><button class="iconbtn glass" data-press data-a="back" aria-label="Kembali">${icon('chevron-left')}</button></div>
      <div class="scroll" style="padding-bottom:calc(var(--sab) + 24px)"><div class="largetitle">Tutorial</div><div class="tl-list">${steps.map(([t, d], i) => `<div class="tut"><div class="n">${i + 1}</div><div><b>${EF.T(t)}</b><p>${EF.T(d)}</p></div></div>`).join('')}</div></div></div>`);
    appEl.appendChild(el);
    UI.animate(el, 'anim-push');
    UI.stagger($(el, '.tl-list'));
    const entry = { close: () => { UI.stack.splice(UI.stack.indexOf(entry), 1); UI.animate(el, 'anim-popout').then(() => el.remove()); } };
    UI.stack.push(entry);
    $(el, '[data-a=back]').onclick = entry.close;
  };

  // ---------- Android back / lifecycle ----------
  window.EditFly = {
    onBack() {
      if (UI.closeTop()) return true;
      if (app.editor) return app.editor.back();
      if (app.sub) { app.sub.close(); return true; }
      if (app.tab !== 'home') { go('home'); return true; }
      return false;
    },
    onPause() { if (app.editor) app.editor.pause(); },
  };

  // Ask for persistent storage so projects are not evicted.
  if (navigator.storage && navigator.storage.persist) navigator.storage.persist().catch(() => {});
  EF.applyLook();
  renderShell();
})();
