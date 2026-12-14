//! Project model: clips on one main track plus text and sticker overlays, keyframes, animations,
//! filters, effects and AI settings; where each layer sits at a given time; and the JSON format that
//! saved projects and `.preset` templates share.
use crate::fx::Fx;
use crate::media::Item;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Filter { pub bright: f32, pub contrast: f32, pub sat: f32, pub warm: f32, pub vig: f32 }

pub const FILTERS: [(&str, Filter); 6] = [
    ("Asli", Filter { bright: 0.0, contrast: 0.0, sat: 0.0, warm: 0.0, vig: 0.0 }),
    ("Cerah", Filter { bright: 0.04, contrast: 0.12, sat: 0.35, warm: 0.1, vig: 0.0 }),
    ("Hangat", Filter { bright: 0.02, contrast: 0.06, sat: 0.1, warm: 0.6, vig: 0.25 }),
    ("Dingin", Filter { bright: 0.0, contrast: 0.08, sat: -0.05, warm: -0.6, vig: 0.2 }),
    ("Pudar", Filter { bright: 0.06, contrast: -0.25, sat: -0.3, warm: 0.15, vig: 0.0 }),
    ("Hitam putih", Filter { bright: 0.0, contrast: 0.2, sat: -1.0, warm: 0.0, vig: 0.35 }),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anim { None, ZoomIn, ZoomOut, PanLeft, PanRight, Shake, Pulse, Spin }

pub const ANIMS: [(Anim, &str); 8] = [
    (Anim::None, "Tanpa"), (Anim::ZoomIn, "Zoom masuk"), (Anim::ZoomOut, "Zoom keluar"), (Anim::PanLeft, "Geser kiri"),
    (Anim::PanRight, "Geser kanan"), (Anim::Shake, "Guncang"), (Anim::Pulse, "Denyut"), (Anim::Spin, "Putar"),
];

/// A keyframe at `t` seconds from the clip start (timeline time).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub t: f64, pub x: f32, pub y: f32, pub scale: f32, pub rot: f32,
    /// Opacity 0..1.
    pub op: f32,
    /// Easing from this key to the next (Alight Motion style), see EASES.
    pub ease: u8,
    /// Custom curve (ease 7): bezier handles x1, y1, x2, y2, like the After Effects graph editor.
    pub bz: [f32; 4],
    /// Wiggle (After Effects `wiggle()`): position amount (stage fraction), rotation in degrees, speed in Hz.
    pub wig: [f32; 3],
    /// Cyclic (Alight Motion): [repeats, 0 = off; mode, 0 = repeat (sawtooth), 1 = back and forth].
    pub cyc: [f32; 2],
    /// 3D (After Effects style): rotate X and Y in degrees, depth z as a fraction of the stage's
    /// short side (positive: away from the camera). On the camera: orbit X, orbit Y, dolly.
    pub d3: [f32; 3],
}

/// Default custom curve: ease in-out.
pub const BZ0: [f32; 4] = [0.42, 0.0, 0.58, 1.0];

/// Easing presets (Alight Motion / CapCut presets plus After Effects' hold). 3 (smooth) is the default
/// and what older projects used.
pub const EASES: [&str; 8] = ["Linear", "Masuk pelan", "Keluar pelan", "Halus", "Lewat", "Pantul", "Tahan", "Kustom"];

/// Progress through a segment starting at key `k`, including its custom curve.
pub fn key_curve(k: &Key, t: f32) -> f32 {
    let one = |u: f32| if k.ease == 7 { bezier(k.bz, u) } else { ease_curve(k.ease, u) };
    let n = k.cyc[0].round();
    if n < 2.0 { return one(t); }
    // Cyclic: the curve runs `n` times inside the segment, restarting or bouncing back each time.
    let s = t.clamp(0.0, 1.0) * n;
    let i = s.floor().min(n - 1.0);
    let f = s - i;
    if k.cyc[1] > 0.5 && i as i32 % 2 == 1 { 1.0 - one(f) } else { one(f) }
}

/// Cubic bezier from (0,0) to (1,1) with handles `b`; x is solved by bisection (handles keep x in 0..1).
pub fn bezier(b: [f32; 4], t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c = |p1: f32, p2: f32, s: f32| { let u = 1.0 - s; 3.0 * u * u * s * p1 + 3.0 * u * s * s * p2 + s * s * s };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 { let m = (lo + hi) / 2.0; if c(b[0], b[2], m) < t { lo = m } else { hi = m } }
    c(b[1], b[3], (lo + hi) / 2.0)
}

/// Progress 0..1 through a keyframe segment shaped by easing `k`.
pub fn ease_curve(k: u8, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match k {
        0 => t,
        1 => t * t * t,
        2 => 1.0 - (1.0 - t).powi(3),
        4 => { let (c, u) = (1.70158f32, t - 1.0); 1.0 + (c + 1.0) * u * u * u + c * u * u }
        5 => {
            let (n, d) = (7.5625f32, 2.75f32);
            if t < 1.0 / d { n * t * t }
            else if t < 2.0 / d { let u = t - 1.5 / d; n * u * u + 0.75 }
            else if t < 2.5 / d { let u = t - 2.25 / d; n * u * u + 0.9375 }
            else { let u = t - 2.625 / d; n * u * u + 0.984375 }
        }
        // Hold: keep this key's value until the next key, like After Effects.
        6 => if t < 1.0 { 0.0 } else { 1.0 },
        _ => ease(t),
    }
}

/// AI settings of a clip. `faces` is the tracked face box over source time (layer uv: cx, cy, w, h).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Ai { pub face: u8, pub face_amt: f32, pub cutout: bool, pub faces: Vec<(f32, [f32; 4])>, /// AI upscale (4x) when exporting.
    pub upscale: bool }

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub item: Item,
    /// Source range in seconds (videos).
    pub src_in: f64,
    pub src_out: f64,
    /// Length of a photo on the timeline.
    pub photo_dur: f64,
    pub speed: f64,
    pub anim: Anim,
    pub filter: Filter,
    pub keys: Vec<Key>,
    pub fade_in: bool,
    pub fade_out: bool,
    pub fx: Vec<Fx>,
    /// Template photo slot: the user's own photo replaces this clip.
    pub slot: bool,
    pub ai: Ai,
    /// Crop insets as fractions of the picture: left, top, right, bottom (CapCut's free crop).
    pub crop: [f32; 4],
    /// Mirror: bit 0 horizontal, bit 1 vertical.
    pub flip: u8,
    /// Video sound off (preview and export).
    pub mute: bool,
}

impl Clip {
    pub fn new(item: Item) -> Self {
        let out = if item.video { item.dur.max(0.1) } else { 0.0 };
        Clip {
            item, src_in: 0.0, src_out: out, photo_dur: 3.0, speed: 1.0, anim: Anim::None, filter: Filter::default(), keys: Vec::new(),
            fade_in: false, fade_out: false, fx: Vec::new(), slot: false, ai: Ai { face_amt: 0.6, ..Default::default() }, crop: [0.0; 4], flip: 0, mute: false,
        }
    }
    pub fn dur(&self) -> f64 { if self.item.video { (self.src_out - self.src_in) / self.speed } else { self.photo_dur } }
    /// Source time (seconds) for a local timeline time.
    /// Picture size after the crop.
    pub fn size(&self) -> (f32, f32) {
        let [l, t, r, b] = self.crop;
        (self.item.w as f32 * (1.0 - l - r).max(0.05), self.item.h as f32 * (1.0 - t - b).max(0.05))
    }
    /// Texture window for the compositor: x, y, w, h in picture uv; a negative size mirrors.
    pub fn uv_window(&self) -> [f32; 4] {
        let [l, t, r, b] = self.crop;
        let (w, h) = ((1.0 - l - r).max(0.05), (1.0 - t - b).max(0.05));
        let (x, w) = if self.flip & 1 != 0 { (l + w, -w) } else { (l, w) };
        let (y, h) = if self.flip & 2 != 0 { (t + h, -h) } else { (t, h) };
        [x, y, w, h]
    }
    pub fn src_time(&self, local: f64) -> f64 { (self.src_in + local * self.speed).min(self.src_out) }
    /// Tracked face box at source time `st`, if face censor is on.
    pub fn face_at(&self, st: f32) -> Option<[f32; 4]> {
        if self.ai.face == 0 || self.ai.faces.is_empty() { return None; }
        let f = &self.ai.faces;
        let i = f.iter().position(|q| q.0 > st).unwrap_or(f.len());
        let pick = if i == 0 { f[0] } else if i == f.len() { f[i - 1] } else {
            let (a, b) = (f[i - 1], f[i]);
            let k = ((st - a.0) / (b.0 - a.0).max(1e-4)).clamp(0.0, 1.0);
            (st, [0, 1, 2, 3].map(|j| a.1[j] + (b.1[j] - a.1[j]) * k))
        };
        (pick.1[2] > 0.0).then_some(pick.1)
    }
}

/// Text layer look. `size` is the text height as a fraction of the stage's short side.
#[derive(Clone, Debug, PartialEq)]
/// `font`: file name in the fonts folder (downloaded or imported); empty for the phone's own font.
pub struct TextStyle { pub text: String, pub size: f32, pub color: u32, pub style: u8, pub bold: bool, pub font: String }

pub const TEXT_STYLES: [&str; 7] = ["Polos", "Outline", "Kotak", "Stabilo", "Bayangan", "Neon", "Kaca"];
pub const TEXT_COLORS: [u32; 10] = [0xFFFFFF, 0x111114, 0xC8FF2E, 0xFF4D5E, 0xFF9F45, 0xFFD60A, 0x34C759, 0x4D9BFF, 0xAF52DE, 0xFF6FB5];

#[derive(Clone, Debug, PartialEq)]
/// `Model`: a `.glb` file name in the models folder.
pub enum OKind { Text(TextStyle), Sticker(String), Model(String) }

/// A layer above the main track: text or an emoji sticker, with its own time range.
#[derive(Clone, Debug, PartialEq)]
pub struct Overlay { pub kind: OKind, pub start: f64, pub dur: f64, pub keys: Vec<Key>, pub anim: Anim, pub fx: Vec<Fx>,
    /// In, Out, Loop animation (tanim list index + 1, 0 = none) and In/Out lengths in seconds.
    pub ta: [u16; 3], pub tad: [f32; 2] }

impl Overlay {
    pub fn text(start: f64) -> Overlay {
        Overlay { kind: OKind::Text(TextStyle { text: "Teks".into(), size: 0.08, color: 0xFFFFFF, style: 1, bold: true, font: String::new() }), start, dur: 3.0, keys: Vec::new(), anim: Anim::None, fx: Vec::new(), ta: [0; 3], tad: [0.5, 0.5] }
    }
    pub fn sticker(start: f64, emoji: &str) -> Overlay {
        Overlay { kind: OKind::Sticker(emoji.into()), start, dur: 3.0, keys: vec![Key { t: 0.0, x: 0.0, y: -0.2, scale: 1.0, rot: 0.0, op: 1.0, ease: 3, bz: BZ0, wig: [0.0, 0.0, 2.0], cyc: [0.0, 0.0], d3: [0.0, 0.0, 0.0] }], anim: Anim::Pulse, fx: Vec::new(), ta: [0; 3], tad: [0.5, 0.5] }
    }
    pub fn model(start: f64, file: &str) -> Overlay {
        Overlay { kind: OKind::Model(file.into()), start, dur: 5.0, keys: vec![Key { t: 0.0, x: 0.0, y: 0.0, scale: 1.0, rot: 0.0, op: 1.0, ease: 3, bz: BZ0, wig: [0.0, 0.0, 2.0], cyc: [0.0, 0.0], d3: [-12.0, 30.0, 0.0] }], anim: Anim::None, fx: Vec::new(), ta: [0; 3], tad: [0.5, 0.5] }
    }
    pub fn end(&self) -> f64 { self.start + self.dur }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Xform { pub rx: f32, pub ry: f32, pub z: f32, pub pin: f32, pub fill: f32, pub over: f32, pub x: f32, pub y: f32, pub scale: f32, pub sx: f32, pub sy: f32, pub rot: f32, pub opacity: f32, pub white: f32, pub punch: f32 }

pub const FADE: f64 = 0.4;

fn ease(t: f32) -> f32 { t * t * (3.0 - 2.0 * t) }

/// Keyframed position, scale and rotation at local time `lt`.
pub fn keyed_in(keys: &[Key], lt: f64) -> Key {
    let Some(first) = keys.first() else { return Key { t: lt, x: 0.0, y: 0.0, scale: 1.0, rot: 0.0, op: 1.0, ease: 3, bz: BZ0, wig: [0.0, 0.0, 2.0], cyc: [0.0, 0.0], d3: [0.0, 0.0, 0.0] } };
    match keys.iter().position(|q| q.t > lt) {
        Some(0) => Key { t: lt, ..*first },
        Some(i) => {
            let (a, b) = (keys[i - 1], keys[i]);
            let f = key_curve(&a, (((lt - a.t) / (b.t - a.t).max(1e-6)) as f32).clamp(0.0, 1.0));
            Key { t: lt, x: a.x + (b.x - a.x) * f, y: a.y + (b.y - a.y) * f, scale: (a.scale + (b.scale - a.scale) * f).max(0.01), rot: a.rot + (b.rot - a.rot) * f, op: (a.op + (b.op - a.op) * f).clamp(0.0, 1.0), ease: a.ease, bz: a.bz, wig: [0, 1, 2].map(|j| a.wig[j] + (b.wig[j] - a.wig[j]) * f), cyc: a.cyc, d3: [0, 1, 2].map(|j| a.d3[j] + (b.d3[j] - a.d3[j]) * f) }
        }
        None => Key { t: lt, ..*keys.last().unwrap() },
    }
}

pub fn keyed(c: &Clip, lt: f64) -> Key { keyed_in(&c.keys, lt) }

/// The 3D camera at timeline time `t`, or None when the project has no camera keys.
pub fn camera(p: &Project, t: f64) -> Option<Key> { (!p.cam.is_empty()).then(|| keyed_in(&p.cam, t)) }

/// Applies a transform edit made at `k.t`. With fewer than two keyframes the layer stays static (the
/// single key is its placement); once the user has added a second key with the diamond button,
/// edits at other times add keyframes, like Alight Motion's auto-key.
pub fn set_key_in(keys: &mut Vec<Key>, k: Key) {
    if let Some(q) = keys.iter_mut().find(|q| (q.t - k.t).abs() < 0.05) { *q = Key { t: q.t, ..k }; return; }
    match keys.len() {
        0 => keys.push(k),
        1 => keys[0] = Key { t: keys[0].t, ..k },
        _ => { keys.push(k); keys.sort_by(|a, b| a.t.total_cmp(&b.t)); }
    }
}
pub fn set_key(c: &mut Clip, k: Key) { set_key_in(&mut c.keys, k) }

/// Diamond button: removes the keyframe at `lt` if there is one, else adds one with the current values.
pub fn toggle_key_in(keys: &mut Vec<Key>, lt: f64) -> bool {
    if let Some(i) = keys.iter().position(|q| (q.t - lt).abs() < 0.05) { keys.remove(i); return false; }
    let k = keyed_in(keys, lt);
    if keys.is_empty() { keys.push(Key { t: 0.0, ..k }); }
    if (keys[0].t - lt).abs() >= 0.05 { keys.push(Key { t: lt, ..k }); }
    keys.sort_by(|a, b| a.t.total_cmp(&b.t));
    true
}
pub fn toggle_key(c: &mut Clip, lt: f64) -> bool { toggle_key_in(&mut c.keys, lt) }

/// Keys, animation preset, motion effects and fades combined, at local time `lt` of a layer lasting `d`.
/// `aspect` (stage w/h) turns effect offsets (reference pixels) into stage fractions.
fn xform(keys: &[Key], anim: Anim, fx: &[Fx], fades: (bool, bool), lt: f64, d: f64, aspect: f32) -> Xform {
    let k = keyed_in(keys, lt);
    let d = d.max(0.01);
    let p = (lt / d).clamp(0.0, 1.0) as f32;
    let tt = lt as f32;
    let (mut x, mut y, mut s, mut r) = (k.x, k.y, k.scale, k.rot);
    if k.wig[0] > 0.0 || k.wig[1] > 0.0 {
        // Smooth pseudo-random drift from three detuned sines per axis.
        let n = |ph: f32, sd: f32| ((ph + sd).sin() + 0.6 * (ph * 2.17 + sd * 1.3).sin() + 0.35 * (ph * 4.03 + sd * 2.1).sin()) / 1.95;
        let ph = tt * k.wig[2] * std::f32::consts::TAU / 2.0;
        x += k.wig[0] * n(ph, 1.7);
        y += k.wig[0] * n(ph, 4.2);
        r += k.wig[1].to_radians() * n(ph, 7.9);
    }
    match anim {
        Anim::None => {}
        Anim::ZoomIn => s *= 1.0 + 0.18 * ease(p),
        Anim::ZoomOut => s *= 1.18 - 0.18 * ease(p),
        Anim::PanLeft => { s *= 1.15; x += 0.06 - 0.12 * ease(p); }
        Anim::PanRight => { s *= 1.15; x += -0.06 + 0.12 * ease(p); }
        Anim::Shake => { s *= 1.06; x += 0.012 * (tt * 41.0).sin(); y += 0.012 * (tt * 37.0).cos(); r += 0.01 * (tt * 29.0).sin(); }
        Anim::Pulse => s *= 1.0 + 0.05 * (0.5 - 0.5 * (tt * std::f32::consts::TAU * 2.0).cos()),
        Anim::Spin => { r += std::f32::consts::TAU * ease(p); }
    }
    let m = crate::fx::motion(fx, tt, d as f32);
    // Reference pixels are 1/1080 of the short side.
    // short side / width and short side / height of the stage
    let (kw, kh) = if aspect < 1.0 { (1.0, aspect) } else { (1.0 / aspect, 1.0) };
    x += m.dx / 1080.0 * kw;
    y += m.dy / 1080.0 * kh;
    s *= m.scale;
    r += m.rot;
    let mut o = m.opacity * k.op;
    if fades.0 { o = o.min((lt / FADE) as f32); }
    if fades.1 { o = o.min(((d - lt) / FADE) as f32); }
    Xform { rx: k.d3[0].to_radians(), ry: k.d3[1].to_radians(), z: k.d3[2], pin: m.pin, fill: m.fill, over: m.over, x, y, scale: s, sx: m.sx, sy: m.sy, rot: r, opacity: o.clamp(0.0, 1.0), white: m.white, punch: m.punch }
}

pub fn transform(c: &Clip, lt: f64, aspect: f32) -> Xform { xform(&c.keys, c.anim, &c.fx, (c.fade_in, c.fade_out), lt, c.dur(), aspect) }

pub fn transform_overlay(o: &Overlay, lt: f64, aspect: f32) -> Xform {
    let mut x = xform(&o.keys, o.anim, &o.fx, (false, false), lt, o.dur, aspect);
    // No animation by default: the layer just appears and disappears, like CapCut.
    let m = crate::tanim::at(o.ta, o.tad, lt as f32, o.dur as f32);
    x.x += m.dx; x.y += m.dy; x.scale *= m.s; x.sx *= m.sx; x.sy *= m.sy; x.rot += m.r; x.rx += m.rx; x.ry += m.ry;
    x.opacity = (x.opacity * m.op).clamp(0.0, 1.0);
    x
}

/// Where an image of `iw` x `ih` lands on a stage of `sw` x `sh`: contain fit, then the transform.
/// Returns centre and size in stage pixels.
pub fn place(iw: f32, ih: f32, sw: f32, sh: f32, x: &Xform) -> (f32, f32, f32, f32) {
    let k = (sw / iw.max(1.0)).min(sh / ih.max(1.0));
    let (cx, cy, w, h) = (sw / 2.0 + x.x * sw, sh / 2.0 + x.y * sh, iw * k * x.scale * x.sx, ih * k * x.scale * x.sy);
    if x.fill == 0.0 { return (cx, cy, w, h); }
    // Gepeng: move the top edge to the frame top and the bottom edge to the frame bottom (pinned: bottom stays).
    let (t0, b0) = (cy - h / 2.0, cy + h / 2.0);
    // Already as tall as the frame: stretch past it by the effect's strength instead.
    let extra = if h >= sh - 1.0 { h * x.over } else { 0.0 };
    // Not pinned: grow to cover the whole frame, centred on the frame, wherever the clip sits.
    let tall = h.max(sh) + extra;
    let (tt, bt) = if x.pin > 0.5 { (t0.min(0.0) - extra, b0) } else { (sh / 2.0 - tall / 2.0, sh / 2.0 + tall / 2.0) };
    let (t, b) = (t0 + (tt - t0) * x.fill, b0 + (bt - b0) * x.fill);
    (cx, (t + b) / 2.0, w, b - t)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ratio { Original, R9x16, R16x9, R1x1, R4x5, R3x4 }

pub const RATIOS: [(Ratio, &str); 6] = [
    (Ratio::Original, "Asli"), (Ratio::R9x16, "9:16"), (Ratio::R16x9, "16:9"), (Ratio::R1x1, "1:1"), (Ratio::R4x5, "4:5"), (Ratio::R3x4, "3:4"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Project { pub id: u64, pub clips: Vec<Clip>, pub ratio: Ratio, pub overlays: Vec<Overlay>, pub bg_blur: f32, pub name: String, pub audios: Vec<Music>,
    /// 3D camera keyframes on the timeline: x, y pan; scale zoom; rot roll; d3 orbit X, orbit Y, dolly.
    pub cam: Vec<Key> }

/// One audio track: plays from timeline time `start`, beginning at `src_in` of the song, for `dur`
/// seconds (0: to the end of the song). With audio tracks the export uses them instead of the clips' own sound.
#[derive(Clone, Debug, PartialEq)]
pub struct Music { pub item: Item, pub src_in: f64, pub start: f64, pub dur: f64 }

impl Music {
    /// Seconds it sounds on a timeline `total` long.
    pub fn len(&self, total: f64) -> f64 {
        let song = (self.item.dur - self.src_in).max(0.0);
        let d = if self.dur > 0.0 { self.dur.min(song) } else { song };
        d.min((total - self.start).max(0.0))
    }
}

/// Where media unpacked from `.preset` files lives.
pub fn media_dir() -> std::path::PathBuf { crate::data_dir().join("media") }

fn item_json(it: &Item) -> Value {
    json!({ "id": it.id, "video": it.video, "audio": it.audio, "dur": it.dur, "w": it.w, "h": it.h, "path": it.path })
}

fn item_from(it: &Value) -> Option<Item> {
    let num = |k: &str, d: f64, lo: f64, hi: f64| it.get(k).and_then(Value::as_f64).filter(|x| x.is_finite()).unwrap_or(d).clamp(lo, hi);
    let flag = |k: &str| it.get(k).and_then(Value::as_bool).unwrap_or(false);
    // Only files inside our own media folder: a project or preset must never point at other files.
    let path = match it.get("path").and_then(Value::as_str) {
        Some(p) => {
            let dir = media_dir();
            let ok = std::path::Path::new(p).starts_with(&dir) && !p.contains("..");
            if !ok { return None; }
            Some(p.to_string())
        }
        None => None,
    };
    Some(Item { id: num("id", 0.0, -9e15, 9e15) as i64, video: flag("video"), audio: flag("audio"), dur: num("dur", 0.0, 0.0, 86400.0), w: num("w", 1080.0, 1.0, 16384.0) as u32, h: num("h", 1920.0, 1.0, 16384.0) as u32, path })
}

impl Project {
    pub fn new(id: u64, items: Vec<Item>) -> Self {
        Project { id, clips: items.into_iter().map(Clip::new).collect(), ratio: Ratio::Original, overlays: Vec::new(), bg_blur: 0.0, name: String::new(), audios: Vec::new(), cam: Vec::new() }
    }
    pub fn duration(&self) -> f64 { self.clips.iter().map(|c| c.dur()).sum() }
    /// Width / height of the stage.
    pub fn aspect(&self) -> f32 {
        match self.ratio {
            Ratio::Original => self.clips.first().filter(|c| !c.slot || c.item.id != 0).map(|c| c.size().0 / c.size().1.max(1.0)).unwrap_or(9.0 / 16.0).clamp(0.4, 2.5),
            Ratio::R9x16 => 9.0 / 16.0, Ratio::R16x9 => 16.0 / 9.0, Ratio::R1x1 => 1.0, Ratio::R4x5 => 0.8, Ratio::R3x4 => 0.75,
        }
    }
    /// Clip index and local time at timeline time `t`.
    pub fn at(&self, t: f64) -> Option<(usize, f64)> {
        let mut start = 0.0;
        for (i, c) in self.clips.iter().enumerate() {
            let d = c.dur();
            if t < start + d || i + 1 == self.clips.len() { return Some((i, (t - start).clamp(0.0, d))); }
            start += d;
        }
        None
    }
    pub fn start_of(&self, i: usize) -> f64 { self.clips[..i.min(self.clips.len())].iter().map(|c| c.dur()).sum() }

    /// Splits clip `i` at local time `lt`; false when too close to an edge.
    pub fn split(&mut self, i: usize, lt: f64) -> bool {
        let Some(c) = self.clips.get(i) else { return false };
        if lt < 0.1 || lt > c.dur() - 0.1 { return false; }
        let mut a = c.clone();
        let mut b = c.clone();
        if c.item.video {
            let s = c.src_time(lt);
            a.src_out = s;
            b.src_in = s;
        } else {
            a.photo_dur = lt;
            b.photo_dur = c.photo_dur - lt;
        }
        a.fade_out = false;
        b.fade_in = false;
        // Effects stay on the piece before the cut only; the user adds them to other pieces themselves.
        b.fx.clear();
        a.keys.retain(|k| k.t <= lt);
        b.keys = b.keys.iter().filter(|k| k.t >= lt).map(|k| Key { t: k.t - lt, ..*k }).collect();
        self.clips[i] = a;
        self.clips.insert(i + 1, b);
        true
    }

    pub fn to_json(&self) -> Value {
        let keys = |k: &[Key]| k.iter().map(|k| json!([k.t, k.x, k.y, k.scale, k.rot, k.op, k.ease, k.bz[0], k.bz[1], k.bz[2], k.bz[3], k.wig[0], k.wig[1], k.wig[2], k.cyc[0], k.cyc[1], k.d3[0], k.d3[1], k.d3[2]])).collect::<Vec<_>>();
        let fxs = |f: &[Fx]| f.iter().map(Fx::to_json).collect::<Vec<_>>();
        let anim = |a: Anim| ANIMS.iter().position(|x| x.0 == a).unwrap_or(0);
        json!({
            "format": "editfly.project", "version": 2, "id": self.id, "name": self.name,
            "ratio": RATIOS.iter().position(|r| r.0 == self.ratio).unwrap_or(0), "bg_blur": self.bg_blur,
            "cam": keys(&self.cam),
            "audios": self.audios.iter().map(|m| json!({ "item": item_json(&m.item), "src_in": m.src_in, "start": m.start, "dur": m.dur })).collect::<Vec<_>>(),
            "clips": self.clips.iter().map(|c| {
                let f = c.filter;
                json!({
                    "item": item_json(&c.item),
                    "src_in": c.src_in, "src_out": c.src_out, "photo_dur": c.photo_dur, "speed": c.speed, "anim": anim(c.anim),
                    "filter": [f.bright, f.contrast, f.sat, f.warm, f.vig], "fade_in": c.fade_in, "fade_out": c.fade_out,
                    "keys": keys(&c.keys), "fx": fxs(&c.fx), "slot": c.slot, "crop": c.crop, "flip": c.flip, "mute": c.mute,
                    "ai": { "face": c.ai.face, "face_amt": c.ai.face_amt, "cutout": c.ai.cutout, "upscale": c.ai.upscale, "faces": c.ai.faces.iter().map(|(t, b)| json!([t, b[0], b[1], b[2], b[3]])).collect::<Vec<_>>() },
                })
            }).collect::<Vec<_>>(),
            "overlays": self.overlays.iter().map(|o| {
                let mut v = json!({ "start": o.start, "dur": o.dur, "keys": keys(&o.keys), "anim": anim(o.anim), "fx": fxs(&o.fx), "ta": [o.ta[0], o.ta[1], o.ta[2], o.tad[0], o.tad[1]] });
                match &o.kind {
                    OKind::Text(t) => v["text"] = json!({ "text": t.text, "size": t.size, "color": crate::fx::hex(t.color), "style": t.style, "bold": t.bold, "font": t.font }),
                    OKind::Sticker(e) => v["sticker"] = json!(e),
                    OKind::Model(m) => v["model"] = json!(m),
                }
                v
            }).collect::<Vec<_>>(),
        })
    }

    /// Reads `to_json` output. Every number is range-checked and every list capped, so a damaged or
    /// hostile file (projects and `.preset` files share this format) cannot break the app.
    pub fn from_json(v: &Value) -> Option<Project> {
        if v.get("format")?.as_str()? != "editfly.project" { return None; }
        let num = |v: &Value, k: &str, d: f64, lo: f64, hi: f64| v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite()).unwrap_or(d).clamp(lo, hi);
        let flag = |v: &Value, k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
        let arr = |v: &Value, k: &str| v.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
        let keys = |v: &Value| -> Vec<Key> {
            let mut k: Vec<Key> = arr(v, "keys").iter().take(500).filter_map(|q| {
                let a = q.as_array()?;
                let g = |i: usize, lo: f64, hi: f64| a.get(i).and_then(Value::as_f64).filter(|x| x.is_finite()).map(|x| x.clamp(lo, hi));
                Some(Key { t: g(0, 0.0, 86400.0)?, x: g(1, -2.0, 2.0)? as f32, y: g(2, -2.0, 2.0)? as f32, scale: g(3, 0.05, 10.0)? as f32, rot: g(4, -100.0, 100.0)? as f32, op: g(5, 0.0, 1.0).unwrap_or(1.0) as f32, ease: g(6, 0.0, 7.0).unwrap_or(3.0) as u8, bz: match (g(7, 0.0, 1.0), g(8, -1.0, 2.0), g(9, 0.0, 1.0), g(10, -1.0, 2.0)) { (Some(a), Some(b), Some(c), Some(d)) => [a as f32, b as f32, c as f32, d as f32], _ => BZ0 }, wig: [g(11, 0.0, 0.3).unwrap_or(0.0) as f32, g(12, 0.0, 45.0).unwrap_or(0.0) as f32, g(13, 0.2, 12.0).unwrap_or(2.0) as f32], cyc: [g(14, 0.0, 12.0).unwrap_or(0.0).round() as f32, g(15, 0.0, 1.0).unwrap_or(0.0).round() as f32], d3: [g(16, -360.0, 360.0).unwrap_or(0.0) as f32, g(17, -360.0, 360.0).unwrap_or(0.0) as f32, g(18, -5.0, 5.0).unwrap_or(0.0) as f32] })
            }).collect();
            k.sort_by(|a, b| a.t.total_cmp(&b.t));
            k
        };
        let fxs = |v: &Value| arr(v, "fx").iter().take(crate::fx::MAX_FX).filter_map(Fx::from_json).collect::<Vec<_>>();
        let anim = |v: &Value| ANIMS[num(v, "anim", 0.0, 0.0, 7.0) as usize].0;
        let mut p = Project::new(num(v, "id", 0.0, 0.0, 1e15) as u64, Vec::new());
        p.name = v.get("name").and_then(Value::as_str).unwrap_or("").chars().take(60).collect();
        p.ratio = RATIOS[num(v, "ratio", 0.0, 0.0, 5.0) as usize].0;
        p.bg_blur = num(v, "bg_blur", 0.0, 0.0, 1.0) as f32;
        let music = |m: &Value| Some(Music { item: item_from(m.get("item")?)?, src_in: num(m, "src_in", 0.0, 0.0, 86400.0), start: num(m, "start", 0.0, 0.0, 86400.0), dur: num(m, "dur", 0.0, 0.0, 86400.0) });
        // Projects before multiple audio tracks had one "music" object.
        p.cam = keys(&json!({ "keys": v.get("cam").cloned().unwrap_or_default() }));
        p.audios = arr(v, "audios").iter().take(50).filter_map(music).chain(v.get("music").and_then(music)).collect();
        for c in arr(v, "clips").iter().take(500) {
            let Some(item) = c.get("item").and_then(item_from) else { continue };
            let src_out = num(c, "src_out", item.dur, 0.0, item.dur.max(0.1));
            let f = arr(c, "filter");
            let fv = |i: usize, lo: f64, hi: f64| f.get(i).and_then(Value::as_f64).filter(|x| x.is_finite()).unwrap_or(0.0).clamp(lo, hi) as f32;
            let ai = c.get("ai").cloned().unwrap_or(Value::Null);
            let faces = arr(&ai, "faces").iter().take(20000).filter_map(|q| {
                let a = q.as_array()?;
                let g = |i: usize| a.get(i).and_then(Value::as_f64).filter(|x| x.is_finite()).map(|x| x.clamp(-1.0, 86400.0) as f32);
                Some((g(0)?, [g(1)?.clamp(0.0, 1.0), g(2)?.clamp(0.0, 1.0), g(3)?.clamp(0.0, 1.0), g(4)?.clamp(0.0, 1.0)]))
            }).collect();
            p.clips.push(Clip {
                src_in: num(c, "src_in", 0.0, 0.0, (src_out - 0.05).max(0.0)), src_out, photo_dur: num(c, "photo_dur", 3.0, 0.2, 60.0), speed: num(c, "speed", 1.0, 0.25, 4.0),
                anim: anim(c), filter: Filter { bright: fv(0, -0.5, 0.5), contrast: fv(1, -0.8, 0.8), sat: fv(2, -1.0, 1.0), warm: fv(3, -1.0, 1.0), vig: fv(4, 0.0, 1.0) },
                keys: keys(c), fade_in: flag(c, "fade_in"), fade_out: flag(c, "fade_out"), fx: fxs(c), slot: flag(c, "slot"),
                crop: { let g = |i: usize| c.get("crop").and_then(|v| v.get(i)).and_then(Value::as_f64).filter(|x| x.is_finite()).map_or(0.0, |x| x.clamp(0.0, 0.9) as f32); let mut k = [g(0), g(1), g(2), g(3)]; if k[0] + k[2] > 0.95 { k[0] = 0.0; k[2] = 0.0; } if k[1] + k[3] > 0.95 { k[1] = 0.0; k[3] = 0.0; } k },
                flip: num(c, "flip", 0.0, 0.0, 3.0) as u8,
                mute: flag(c, "mute"),
                ai: Ai { face: num(&ai, "face", 0.0, 0.0, 2.0) as u8, face_amt: num(&ai, "face_amt", 0.6, 0.1, 1.0) as f32, cutout: flag(&ai, "cutout"), upscale: flag(&ai, "upscale"), faces },
                item,
            });
        }
        for o in arr(v, "overlays").iter().take(200) {
            let kind = if let Some(t) = o.get("text") {
                let text: String = t.get("text").and_then(Value::as_str).unwrap_or("").chars().take(500).collect();
                OKind::Text(TextStyle {
                    text, size: num(t, "size", 0.08, 0.02, 0.5) as f32, color: t.get("color").and_then(Value::as_str).and_then(crate::fx::parse_hex).unwrap_or(0xFFFFFF),
                    style: num(t, "style", 0.0, 0.0, 6.0) as u8, bold: flag(t, "bold"),
                    font: t.get("font").and_then(Value::as_str).map(crate::text::safe_font).unwrap_or_default(),
                })
            } else if let Some(m) = o.get("model").and_then(Value::as_str).filter(|m| m.ends_with(".glb") && !m.contains('/') && !m.contains("..")) {
                OKind::Model(m.chars().take(60).collect())
            } else if let Some(e) = o.get("sticker").and_then(Value::as_str) {
                OKind::Sticker(e.chars().take(8).collect())
            } else { continue };
            p.overlays.push(Overlay { kind, start: num(o, "start", 0.0, 0.0, 86400.0), dur: num(o, "dur", 3.0, 0.2, 3600.0), keys: keys(o), anim: anim(o), fx: fxs(o), ta: {
                let a = arr(o, "ta"); let g = |i: usize, hi: f64| a.get(i).and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, hi);
                [g(0, crate::tanim::list(&crate::tanim::FAMS).len() as f64) as u16, g(1, crate::tanim::list(&crate::tanim::FAMS).len() as f64) as u16, g(2, crate::tanim::list(&crate::tanim::LOOPS).len() as f64) as u16]
            }, tad: { let a = arr(o, "ta"); let g = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.5).clamp(0.1, 5.0) as f32; [g(3), g(4)] } });
        }
        Some(p)
    }
}

fn projects_dir() -> std::path::PathBuf { crate::data_dir().join("projects") }

/// Writes the project next to the others (temp file then rename, so a crash never leaves half a file).
pub fn save(p: &Project) {
    let dir = projects_dir();
    if std::fs::create_dir_all(&dir).is_err() { return; }
    let tmp = dir.join(format!("{}.tmp", p.id));
    if std::fs::write(&tmp, p.to_json().to_string()).is_ok() { let _ = std::fs::rename(&tmp, dir.join(format!("{}.json", p.id))); }
}

pub fn remove(id: u64) { let _ = std::fs::remove_file(projects_dir().join(format!("{id}.json"))); }

/// Every saved project, newest first.
pub fn load_all() -> Vec<Project> {
    let mut v: Vec<Project> = std::fs::read_dir(projects_dir()).into_iter().flatten().flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .filter_map(|t| serde_json::from_str::<Value>(&t).ok())
        .filter_map(|j| Project::from_json(&j))
        .filter(|p| !p.clips.is_empty())
        .collect();
    v.sort_by(|a, b| b.id.cmp(&a.id));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_curves_start_at_0_and_end_at_1() {
        for k in 0..EASES.len() as u8 {
            assert!(ease_curve(k, 0.0).abs() < 1e-4, "{k} start");
            assert!((ease_curve(k, 1.0) - 1.0).abs() < 1e-3, "{k} end");
        }
        assert!(ease_curve(4, 0.7) > 1.0, "overshoot goes past the target");
        assert_eq!(ease_curve(6, 0.99), 0.0);
        assert!(bezier(BZ0, 0.0).abs() < 1e-3 && (bezier(BZ0, 1.0) - 1.0).abs() < 1e-3);
        assert!((bezier([0.0, 0.0, 1.0, 1.0], 0.3) - 0.3).abs() < 1e-3, "straight handles are linear");
        assert!(bezier(BZ0, 0.25) < 0.25, "ease in-out starts slow");
        let mut c = Project::new(1, vec![photo(1)]);
        c.clips[0].keys.push(Key { t: 0.0, x: 0.0, y: 0.0, scale: 1.0, rot: 0.0, op: 1.0, ease: 7, bz: [0.1, 0.9, 0.2, 1.1], wig: [0.05, 10.0, 3.0], cyc: [0.0, 0.0], d3: [0.0, 0.0, 0.0] });
        let q = Project::from_json(&c.to_json()).expect("loads");
        assert_eq!((q.clips[0].keys[0].bz, q.clips[0].keys[0].wig), ([0.1, 0.9, 0.2, 1.1], [0.05, 10.0, 3.0]), "curve and wiggle survive save");
        let mut c = Project::new(1, vec![photo(1)]);
        c.clips[0].item.w = 1000; c.clips[0].item.h = 500;
        c.clips[0].crop = [0.1, 0.0, 0.3, 0.2];
        c.clips[0].flip = 1;
        let q = Project::from_json(&c.to_json()).expect("loads");
        assert_eq!((q.clips[0].crop, q.clips[0].flip), ([0.1, 0.0, 0.3, 0.2], 1), "crop and flip survive save");
        let (sw, sh) = q.clips[0].size();
        assert!((sw - 600.0).abs() < 0.01 && (sh - 400.0).abs() < 0.01, "cropped size");
        let w = q.clips[0].uv_window();
        assert!((w[0] - 0.7).abs() < 1e-5 && (w[2] + 0.6).abs() < 1e-5, "mirrored window starts at the right edge");
    }

    #[test]
    fn old_keys_load_with_smooth_ease_and_full_opacity() {
        let mut p = Project::new(1, vec![photo(1)]);
        p.clips[0].keys.push(Key { t: 0.5, x: 0.1, y: 0.0, scale: 1.0, rot: 0.0, op: 0.4, ease: 6, bz: BZ0, wig: [0.0, 0.0, 2.0], cyc: [0.0, 0.0], d3: [0.0, 0.0, 0.0] });
        let mut v = p.to_json();
        // Projects saved before easing and opacity had 5 numbers per key.
        v["clips"][0]["keys"][0].as_array_mut().unwrap().truncate(5);
        let q = Project::from_json(&v).unwrap();
        assert_eq!((q.clips[0].keys[0].op, q.clips[0].keys[0].ease), (1.0, 3));
    }

    fn photo(id: i64) -> Item { Item { id, video: false, dur: 0.0, w: 1080, h: 1920, audio: false, path: None } }
    fn video(id: i64, dur: f64) -> Item { Item { id, video: true, dur, w: 1920, h: 1080, audio: false, path: None } }

    #[test]
    fn timeline_maths() {
        let mut p = Project::new(1, vec![photo(1), video(2, 5.0)]);
        assert_eq!(p.duration(), 8.0);
        assert_eq!(p.at(4.0), Some((1, 1.0)));
        p.clips[1].speed = 2.0;
        assert_eq!(p.duration(), 5.5);
        p.clips[1].fx.push(crate::fx::Fx::new(crate::fx::find("squash").unwrap()));
        assert!(p.split(1, 1.0));
        assert_eq!(p.clips.len(), 3);
        assert!(p.clips[1].fx.len() == 1 && p.clips[2].fx.is_empty(), "effects stay on the first piece");
        assert_eq!(p.clips[1].src_out, 2.0);
        assert_eq!(p.clips[2].src_in, 2.0);
        assert!((p.duration() - 5.5).abs() < 1e-9);
        assert!(!p.split(0, 0.05));
    }

    #[test]
    fn keyframes_interpolate() {
        let mut c = Clip::new(photo(1));
        c.keys = vec![Key { t: 0.0, x: 0.0, y: 0.0, scale: 1.0, rot: 0.0, op: 1.0, ease: 3, bz: BZ0, wig: [0.0, 0.0, 2.0], cyc: [0.0, 0.0], d3: [0.0, 0.0, 0.0] }, Key { t: 2.0, x: 0.2, y: 0.0, scale: 2.0, rot: 0.0, op: 1.0, ease: 3, bz: BZ0, wig: [0.0, 0.0, 2.0], cyc: [0.0, 0.0], d3: [0.0, 0.0, 0.0] }];
        assert_eq!(transform(&c, 1.0, 0.56).scale, 1.5);
        assert_eq!(transform(&c, 5.0, 0.56).scale, 2.0);
        c.fade_out = true;
        assert!(transform(&c, 2.9, 0.56).opacity < 0.5);
    }

    #[test]
    fn auto_key() {
        let mut c = Clip::new(photo(1));
        set_key(&mut c, Key { t: 1.0, x: 0.1, y: 0.0, scale: 1.0, rot: 0.0, op: 1.0, ease: 3, bz: BZ0, wig: [0.0, 0.0, 2.0], cyc: [0.0, 0.0], d3: [0.0, 0.0, 0.0] });
        set_key(&mut c, Key { t: 2.0, x: 0.3, y: 0.0, scale: 1.0, rot: 0.0, op: 1.0, ease: 3, bz: BZ0, wig: [0.0, 0.0, 2.0], cyc: [0.0, 0.0], d3: [0.0, 0.0, 0.0] });
        assert_eq!(c.keys.len(), 1, "static until a second key is added");
        assert!(toggle_key(&mut c, 2.5));
        assert_eq!(c.keys.len(), 2);
        set_key(&mut c, Key { t: 1.5, x: 0.0, y: 0.0, scale: 2.0, rot: 0.0, op: 1.0, ease: 3, bz: BZ0, wig: [0.0, 0.0, 2.0], cyc: [0.0, 0.0], d3: [0.0, 0.0, 0.0] });
        assert_eq!(c.keys.len(), 3);
        assert!(!toggle_key(&mut c, 1.5));
        assert_eq!(c.keys.len(), 2);
    }

    #[test]
    fn save_and_load() {
        let mut p = Project::new(42, vec![photo(1), video(2, 5.0)]);
        p.ratio = Ratio::R4x5;
        p.clips[1].filter = FILTERS[2].1;
        p.clips[0].keys.push(Key { t: 1.0, x: 0.1, y: -0.1, scale: 1.2, rot: 0.3, op: 1.0, ease: 3, bz: BZ0, wig: [0.0, 0.0, 2.0], cyc: [0.0, 0.0], d3: [0.0, 0.0, 0.0] });
        p.clips[0].fx.push(Fx::new(crate::fx::find("glow").unwrap()));
        p.clips[1].ai.faces.push((0.5, [0.5, 0.4, 0.2, 0.3]));
        p.overlays.push(Overlay::text(1.0));
        p.overlays.push(Overlay::sticker(2.0, "🔥"));
        let q = Project::from_json(&serde_json::from_str(&p.to_json().to_string()).unwrap()).unwrap();
        assert_eq!(q, p);
        assert!(Project::from_json(&serde_json::json!({"format": "other"})).is_none());
        // Hostile numbers are clamped.
        let bad = serde_json::json!({"format": "editfly.project", "ratio": 99, "clips": [{"item": {"id": 1, "w": -5}, "speed": 1e9, "keys": [[0, 50, 0, 1, 0]]}]});
        let b = Project::from_json(&bad).unwrap();
        assert_eq!(b.clips[0].speed, 4.0);
        assert_eq!(b.clips[0].item.w, 1);
        assert_eq!(b.clips[0].keys[0].x, 2.0);
    }
}

#[cfg(test)]
mod place_tests {
    use super::*;
    fn xf(fill: f32, pin: f32) -> Xform { Xform { rx: 0.0, ry: 0.0, z: 0.0, pin, fill, over: 0.45, x: 0.0, y: 0.0, scale: 1.0, sx: 1.0, sy: 1.0, rot: 0.0, opacity: 1.0, white: 0.0, punch: 0.0 } }
    #[test]
    fn gepeng_fills_9x16() {
        // 1920x1080 clip in a 1080x1920 frame: 1080x607.5 centred at y=960.
        let (_, cy, w, h) = place(1920.0, 1080.0, 1080.0, 1920.0, &xf(1.0, 0.0));
        assert!((cy - 960.0).abs() < 0.01 && (w - 1080.0).abs() < 0.01 && (h - 1920.0).abs() < 0.01);
        // Ke atas: bottom edge stays at 960 + 303.75, top reaches the frame top.
        let (_, cy, _, h) = place(1920.0, 1080.0, 1080.0, 1920.0, &xf(1.0, 1.0));
        assert!((cy + h / 2.0 - 1263.75).abs() < 0.01 && (cy - h / 2.0).abs() < 0.01);
        let (_, cy, _, h) = place(1920.0, 1080.0, 1080.0, 1920.0, &xf(0.0, 1.0));
        assert!((cy - 960.0).abs() < 0.01 && (h - 607.5).abs() < 0.01);
        // A clip moved off-centre still ends up covering the frame top to bottom, centred.
        let (_, cy, _, h) = place(1920.0, 1080.0, 1080.0, 1920.0, &Xform { y: 0.3, ..xf(1.0, 0.0) });
        assert!((cy - 960.0).abs() < 0.01 && (h - 1920.0).abs() < 0.01);
        // A clip that already fills the frame still stretches, by the strength.
        let (_, _, _, h) = place(1080.0, 1920.0, 1080.0, 1920.0, &xf(1.0, 0.0));
        assert!((h - 1920.0 * 1.45).abs() < 0.5);
    }
}

#[cfg(test)]
mod cyclic_tests {
    use super::*;
    fn k(n: f32, mode: f32) -> Key { Key { t: 0.0, x: 0.0, y: 0.0, scale: 1.0, rot: 0.0, op: 1.0, ease: 0, bz: BZ0, wig: [0.0, 0.0, 2.0], cyc: [n, mode], d3: [0.0, 0.0, 0.0] } }
    #[test]
    fn cyclic_repeats_and_bounces() {
        // Repeat x4, linear: a sawtooth that ends at the target.
        assert!((key_curve(&k(4.0, 0.0), 0.125) - 0.5).abs() < 1e-5);
        assert!((key_curve(&k(4.0, 0.0), 0.3) - 0.2).abs() < 1e-4);
        assert_eq!(key_curve(&k(4.0, 0.0), 1.0), 1.0);
        // Back and forth x5: up, down, up, down, up.
        assert!((key_curve(&k(5.0, 1.0), 0.3) - 0.5).abs() < 1e-4);
        assert_eq!(key_curve(&k(5.0, 1.0), 1.0), 1.0);
        assert_eq!(key_curve(&k(0.0, 0.0), 0.5), 0.5);
        // Saved and read back.
        let mut p = Project::new(1, vec![]);
        let mut c = Clip::new(crate::media::Item { id: 1, video: false, dur: 0.0, w: 100, h: 100, audio: false, path: None });
        c.keys.push(k(6.0, 1.0));
        p.clips.push(c);
        let q = Project::from_json(&p.to_json()).unwrap();
        assert_eq!(q.clips[0].keys[0].cyc, [6.0, 1.0]);
    }
}
