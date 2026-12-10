// "Efek saya": effect stacks saved as reusable effects, shared as .efek files (JSON).
// { kind: 'editfly-effect', v: 1, name, effects: [{ type, ...params }], filter?, adjust? }
(function () {
  const EF = (window.EF = window.EF || {});
  const KEY = 'editfly.myfx';
  const HEX = /^#[0-9a-f]{6}$/i;

  // Ready-made stacks in the style of popular motion-edit "CC" presets.
  const BUILTIN = [
    ['Velocity Shake', [['velocity', { period: 0.6, amount: 0.25, blur: 18 }], ['shake', { amount: 18, freq: 18, rot: 2, fade: 0 }], ['motionblur', {}]]],
    ['HD CC', [['hd', { amount: 0.8, clarity: 0.3 }]], { name: 'none', amount: 1 }, { bri: 0.05, con: 0.15, sat: 0.2, hue: 0, temp: 0.1 }],
    ['Glitch Pop', [['glitch', { amount: 50, slices: 10, freq: 12 }], ['rgbsplit', { amount: 16, angle: 0, pulse: 1 }], ['pulse', { amount: 0.05, freq: 4 }]]],
    ['Dreamy', [['glow', { amount: 0.7, radius: 40 }], ['lightleak', { amount: 0.5, speed: 0.4 }]], null, { bri: 0.08, con: -0.1, sat: 0.1, hue: 0, temp: 0.25 }],
    ['VHS Retro', [['vhs', { amount: 0.3, lines: 3, shift: 6 }], ['grain', { amount: 0.35 }], ['vignette', { amount: 0.5, size: 0.8 }]], null, { bri: 0, con: 0.1, sat: -0.25, hue: 0, temp: 0.3 }],
    ['Neon Edge', [['stroke', { width: 10, color: '#C8FF2E' }], ['glow', { amount: 0.9, radius: 30 }]]],
    ['Sunset Grade', [['gradient', { angle: 90, opacity: 0.45, mode: 1, color: '#FF9F45', color2: '#B983FF' }]]],
    ['Beat Punch', [['zoompulse', { bpm: 120, amount: 0.12 }], ['flash', { dur: 0.15, power: 0.6, end: 0 }], ['zoomblur', { amount: 0.12, samples: 8 }]]],
    ['Swing Bounce', [['swing', { angle: 6, freq: 1 }], ['bounce', { height: 40, freq: 2 }]]],
    ['Mirror Trip', [['mirror', { mode: 0 }], ['spin', { speed: 30 }]]],
  ].map(([name, fx, filter, adjust]) => ({ kind: 'editfly-effect', v: 1, name, builtin: true, effects: fx.map(([type, o]) => Object.assign({ type }, o)), filter: filter || null, adjust: adjust || null }));

  const num = (v, d, lo, hi) => (typeof v === 'number' && isFinite(v) ? Math.min(hi, Math.max(lo, v)) : d);

  // Everything from a file is checked here: unknown effects are dropped, numbers are clamped.
  function clean(o) {
    if (!o || typeof o !== 'object' || o.kind !== 'editfly-effect') throw new Error(EF.T ? EF.T('Bukan file .efek EditFly') : 'Bukan file .efek EditFly');
    const effects = (Array.isArray(o.effects) ? o.effects : []).slice(0, 24).map((e) => {
      const def = e && EF.EFFECTS[e.type];
      if (!def) return null;
      const out = { type: e.type };
      for (const k in def.params) { const [d, lo, hi] = def.params[k]; out[k] = num(e[k], d, lo, hi); }
      if (def.color) out.color = HEX.test(e.color) ? e.color : def.color;
      if (def.colors) { out.color = HEX.test(e.color) ? e.color : def.colors[0]; out.color2 = HEX.test(e.color2) ? e.color2 : def.colors[1]; }
      return out;
    }).filter(Boolean);
    const seen = new Set(), uniq = effects.filter((e) => !seen.has(e.type) && seen.add(e.type));
    if (!uniq.length) throw new Error(EF.T ? EF.T('File ini tidak berisi efek') : 'File ini tidak berisi efek');
    const r = { kind: 'editfly-effect', v: 1, name: String(o.name || 'Efek').slice(0, 60), effects: uniq, filter: null, adjust: null };
    if (o.filter && EF.FILTERS[o.filter.name]) r.filter = { name: o.filter.name, amount: num(o.filter.amount, 1, 0, 1) };
    if (o.adjust && typeof o.adjust === 'object') { r.adjust = {}; for (const k of ['bri', 'con', 'sat', 'hue', 'temp']) r.adjust[k] = num(o.adjust[k], 0, -1, 1); }
    return r;
  }

  function load() { try { return JSON.parse(localStorage.getItem(KEY) || '[]').map(clean); } catch (e) { return []; } }
  function store(list) { localStorage.setItem(KEY, JSON.stringify(list)); }

  EF.myfx = {
    builtin: () => BUILTIN,
    list: load,
    add(o) { const list = load(); list.unshift(clean(o)); store(list.slice(0, 200)); return list[0]; },
    remove(i) { const list = load(); list.splice(i, 1); store(list); },
    fromLayer(L, name, withLook) {
      const o = { kind: 'editfly-effect', v: 1, name, effects: L.effects.map(({ id, ...e }) => e) };
      if (withLook) { o.filter = L.filter; o.adjust = L.adjust; }
      return clean(o);
    },
    async parse(file) {
      if (file.size > 256 * 1024) throw new Error('File terlalu besar');
      let o;
      try { o = JSON.parse(await file.text()); } catch (e) { throw new Error(EF.T ? EF.T('Bukan file .efek EditFly') : 'Bukan file .efek EditFly'); }
      return clean(o);
    },
    toBytes: (o) => new TextEncoder().encode(JSON.stringify({ kind: o.kind, v: 1, name: o.name, effects: o.effects, filter: o.filter, adjust: o.adjust }, null, 1)),
    fileName: (o) => (o.name || 'efek').replace(/[^\w\- ]+/g, '').trim().replace(/\s+/g, '_') + '.efek',
    // Adds the stack to a layer; an effect type the layer already has is replaced.
    apply(L, o) {
      const types = new Set(o.effects.map((e) => e.type));
      L.effects = L.effects.filter((e) => !types.has(e.type)).concat(o.effects.map((e) => Object.assign({ id: EF.uid() }, EF.clone(e))));
      if (o.filter) L.filter = EF.clone(o.filter);
      if (o.adjust) L.adjust = EF.clone(o.adjust);
    },
    clean,
  };
})();
