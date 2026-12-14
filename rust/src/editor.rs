//! Editor and gallery screens: preview stage, CapCut-style timeline with a fixed centre playhead,
//! tool bar, edit sheets and export. Phones get a stacked layout; tablets (900 dp and wider) put the
//! preview beside a tool panel.
use crate::atlas::FontW;
use crate::export::{self, Opts};
use crate::gfx::{CompJob, PicTarget, Upload, PICS, THUMB};
use crate::media::{Image, Item, Req};
use crate::project::{self, Anim, Filter, Key, Project, ANIMS, FILTERS, RATIOS};
use crate::ui::{rgba, Draw, GlassStyle, Layer, Spring, BG, CARD, INK, LIME, MUTED};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self { Rect { x, y, w, h } }
    pub fn has(&self, x: f32, y: f32) -> bool { x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h }
}

// ---------- Thumbnails ----------

/// Gallery and timeline thumbnails, kept in cells of the GPU thumbnail texture (least recently used out).
pub struct Thumbs {
    cells: HashMap<i64, (u32, u64, u32, u32)>,
    free: Vec<u32>,
    asked: HashSet<i64>,
    tick: u64,
    pub uploads: Vec<Upload>,
}

const CELLS_PER_ROW: u32 = PICS / THUMB;

impl Thumbs {
    pub fn new() -> Self {
        Thumbs { cells: HashMap::new(), free: (0..CELLS_PER_ROW * CELLS_PER_ROW).rev().collect(), asked: HashSet::new(), tick: 0, uploads: Vec::new() }
    }
    pub fn frame(&mut self) { self.tick += 1; }
    /// Texture rectangle (uv) and pixel size of a thumbnail, asking the worker for it the first time.
    pub fn get(&mut self, it: &Item, tx: &Sender<Req>) -> Option<([f32; 4], f32, f32)> {
        if let Some(c) = self.cells.get_mut(&it.id) {
            c.1 = self.tick;
            let (cx, cy) = ((c.0 % CELLS_PER_ROW) * THUMB, (c.0 / CELLS_PER_ROW) * THUMB);
            let s = PICS as f32;
            return Some(([cx as f32 / s, cy as f32 / s, (cx + c.2) as f32 / s, (cy + c.3) as f32 / s], c.2 as f32, c.3 as f32));
        }
        if self.asked.insert(it.id) { let _ = tx.send(Req::Thumb(it.clone())); }
        None
    }
    /// A rendered emoji as a thumbnail cell (drawn once with the phone's emoji font).
    pub fn emoji(&mut self, i: usize) -> Option<([f32; 4], f32, f32)> {
        let id = emoji_id(i);
        if !self.cells.contains_key(&id) { self.put(id, crate::text::raster(&project::OKind::Sticker(EMOJI[i].into()), 72.0)); }
        let c = self.cells.get_mut(&id)?;
        c.1 = self.tick;
        let (cx, cy) = ((c.0 % CELLS_PER_ROW) * THUMB, (c.0 / CELLS_PER_ROW) * THUMB);
        let s = PICS as f32;
        Some(([cx as f32 / s, cy as f32 / s, (cx + c.2) as f32 / s, (cy + c.3) as f32 / s], c.2 as f32, c.3 as f32))
    }
    pub fn put(&mut self, id: i64, img: Image) {
        let img = crate::media::fit(img, THUMB);
        let cell = match self.free.pop() {
            Some(c) => c,
            None => {
                let Some((&old, _)) = self.cells.iter().min_by_key(|(_, v)| v.1) else { return };
                let c = self.cells.remove(&old).unwrap().0;
                self.asked.remove(&old);
                c
            }
        };
        let (cx, cy) = ((cell % CELLS_PER_ROW) * THUMB, (cell / CELLS_PER_ROW) * THUMB);
        self.cells.insert(id, (cell, self.tick, img.w, img.h));
        self.uploads.push(Upload { target: PicTarget::Thumbs, x: cx, y: cy, w: img.w, h: img.h, rgba: img.rgba });
    }
}

/// Crops `uv` (an image of `iw` x `ih`) so it covers a `w` x `h` box without stretching.
pub fn cover(uv: [f32; 4], iw: f32, ih: f32, w: f32, h: f32) -> [f32; 4] {
    let (ia, ba) = (iw / ih.max(1.0), w / h.max(1.0));
    let (du, dv) = (uv[2] - uv[0], uv[3] - uv[1]);
    if ia > ba {
        let k = ba / ia;
        let m = du * (1.0 - k) / 2.0;
        [uv[0] + m, uv[1], uv[2] - m, uv[3]]
    } else {
        let k = ia / ba;
        let m = dv * (1.0 - k) / 2.0;
        [uv[0], uv[1] + m, uv[2], uv[3] - m]
    }
}

pub fn thumb_quad(d: &mut Draw, l: Layer, r: Rect, radius: f32, tex: ([f32; 4], f32, f32), alpha: f32) {
    d.pic(l, r.x, r.y, r.w, r.h, radius, cover(tex.0, tex.1, tex.2, r.w, r.h), 4.0, [0.0, 0.0, 0.0, alpha], [0.0; 4]);
}

pub fn fmt_time(t: f64) -> String {
    let t = t.max(0.0);
    format!("{:02}:{:02}", (t / 60.0) as u32, (t % 60.0) as u32)
}

// ---------- Small widgets ----------

fn chip(d: &mut Draw, x: f32, y: f32, label: &str, on: bool, a: f32) -> f32 {
    let w = d.measure(13.0, FontW::Bold, label) + 26.0;
    if on {
        d.rect(Layer::Over, x, y, w, 34.0, 17.0, rgba(LIME, a));
        d.text_center(Layer::Over, x + w / 2.0, y + 9.0, 13.0, FontW::Bold, rgba(INK, a), label);
    } else {
        d.rect(Layer::Over, x, y, w, 34.0, 17.0, rgba(0xFFFFFF, 0.1 * a));
        d.text_center(Layer::Over, x + w / 2.0, y + 9.0, 13.0, FontW::Bold, rgba(0xFFFFFF, 0.88 * a), label);
    }
    w
}

/// Slider row: label, value text, track. `v` and the range are in the slider's own units.
fn slider(d: &mut Draw, r: Rect, label: &str, value: &str, v: f32, lo: f32, hi: f32, mid: Option<f32>, a: f32) {
    d.text(Layer::Over, r.x, r.y, 13.0, FontW::Bold, rgba(0xFFFFFF, 0.9 * a), label);
    let vw = d.measure(12.5, FontW::Medium, value);
    d.text(Layer::Over, r.x + r.w - vw, r.y + 1.0, 12.5, FontW::Medium, rgba(MUTED, a), value);
    let ty = r.y + 28.0;
    d.rect(Layer::Over, r.x, ty, r.w, 4.0, 2.0, rgba(0xFFFFFF, 0.14 * a));
    let f = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
    let m = ((mid.unwrap_or(lo) - lo) / (hi - lo)).clamp(0.0, 1.0);
    let (a0, a1) = (f.min(m), f.max(m));
    d.rect(Layer::Over, r.x + r.w * a0, ty, r.w * (a1 - a0), 4.0, 2.0, rgba(LIME, a));
    let kx = r.x + r.w * f;
    d.shadow(Layer::Over, kx - 10.0, ty - 6.0, 20.0, 20.0, 10.0, 5.0, rgba(0x000000, 0.4 * a));
    d.rect(Layer::Over, kx - 10.0, ty - 8.0, 20.0, 20.0, 10.0, rgba(0xFFFFFF, a));
}

fn slider_value(r: Rect, x: f32, lo: f32, hi: f32) -> f32 { lo + (hi - lo) * ((x - r.x) / r.w).clamp(0.0, 1.0) }

// ---------- Gallery ----------

pub struct Gallery {
    pub items: Option<Vec<Item>>,
    pub no_perm: bool,
    pub sel: Vec<Item>,
    pub append: bool,
    /// Template: how many photos/videos its slots need (0: free pick).
    pub need: usize,
    filter: usize,
    scroll: f32,
    vel: f32,
    max: f32,
    drag: Option<(f32, f32, f32)>,
    last: (f32, f64),
    hits: Vec<(Rect, GHit)>,
}

#[derive(Clone, Copy, PartialEq)]
enum GHit { Close, Filter(usize), Item(usize), Add, Allow }

pub enum GOut { None, Close, Add(Vec<Item>), Allow }

impl Gallery {
    pub fn new(append: bool) -> Self {
        Gallery { items: None, no_perm: false, sel: Vec::new(), append, need: 0, filter: 0, scroll: 0.0, vel: 0.0, max: 0.0, drag: None, last: (0.0, 0.0), hits: Vec::new() }
    }

    fn shown(&self) -> Vec<(usize, &Item)> {
        self.items.as_deref().unwrap_or(&[]).iter().enumerate().filter(|(_, it)| match self.filter { 1 => it.video, 2 => !it.video, _ => true }).collect()
    }

    pub fn update(&mut self, dt: f32) -> bool {
        if self.drag.is_some() || self.vel.abs() < 5.0 {
            self.vel = if self.drag.is_some() { self.vel } else { 0.0 };
            let target = self.scroll.clamp(0.0, self.max.max(0.0));
            if self.drag.is_none() && (self.scroll - target).abs() > 0.5 { self.scroll += (target - self.scroll) * (1.0 - (-dt * 14.0).exp()); return true; }
            return false;
        }
        self.scroll += self.vel * dt;
        self.vel *= (-dt * 2.4).exp();
        if self.scroll < 0.0 || self.scroll > self.max.max(0.0) { self.vel *= 0.6; }
        true
    }

    pub fn down(&mut self, x: f32, y: f32, time: f64) { self.drag = Some((x, y, self.scroll)); self.vel = 0.0; self.last = (y, time); }
    pub fn moved(&mut self, _x: f32, y: f32, time: f64) {
        if let Some((_, y0, s0)) = self.drag {
            let mut ny = s0 - (y - y0);
            if ny < 0.0 { ny *= 0.45; }
            if ny > self.max.max(0.0) { ny = self.max.max(0.0) + (ny - self.max.max(0.0)) * 0.45; }
            let dt = (time - self.last.1).max(1e-3) as f32;
            self.vel = self.vel * 0.6 + (-(y - self.last.0) / dt) * 0.4;
            self.scroll = ny;
            self.last = (y, time);
        }
    }
    pub fn up(&mut self, x: f32, y: f32, time: f64) -> GOut {
        let Some((x0, y0, _)) = self.drag.take() else { return GOut::None };
        if time - self.last.1 > 0.08 { self.vel = 0.0; }
        if ((x - x0).powi(2) + (y - y0).powi(2)).sqrt() > 10.0 { return GOut::None; }
        self.vel = 0.0;
        let Some(&(_, h)) = self.hits.iter().rev().find(|(r, _)| r.has(x, y)) else { return GOut::None };
        match h {
            GHit::Close => GOut::Close,
            GHit::Allow => GOut::Allow,
            GHit::Filter(i) => { self.filter = i; self.scroll = 0.0; GOut::None }
            GHit::Add => if self.sel.is_empty() { GOut::None } else { GOut::Add(std::mem::take(&mut self.sel)) },
            GHit::Item(i) => {
                if let Some(it) = self.items.as_ref().and_then(|v| v.get(i)).cloned() {
                    if let Some(p) = self.sel.iter().position(|s| s.id == it.id) { self.sel.remove(p); } else { self.sel.push(it); }
                }
                GOut::None
            }
        }
    }

    pub fn build(&mut self, d: &mut Draw, th: &mut Thumbs, tx: &Sender<Req>, w: f32, h: f32, top: f32, bottom: f32) {
        self.hits.clear();
        let white = rgba(0xFFFFFF, 1.0);
        let head = top + 108.0;
        let shown: Vec<(usize, Item)> = self.shown().into_iter().map(|(i, it)| (i, it.clone())).collect();
        let cols = ((w / 118.0).floor() as usize).clamp(3, 8);
        let gap = 3.0;
        let cell = (w - gap * (cols as f32 - 1.0)) / cols as f32;
        let rows = shown.len().div_ceil(cols);
        let bar_h = 74.0 + bottom;
        self.max = (rows as f32 * (cell + gap) - (h - head - bar_h) + 16.0).max(0.0);
        let y0 = head - self.scroll;
        let (first, last) = (((self.scroll - cell) / (cell + gap)).floor().max(0.0) as usize, (((self.scroll + h) / (cell + gap)).ceil() as usize + 1).min(rows));
        for row in first..last {
            for col in 0..cols {
                let Some((idx, it)) = shown.get(row * cols + col) else { break };
                let r = Rect::new(col as f32 * (cell + gap), y0 + row as f32 * (cell + gap), cell, cell);
                if let Some(t) = th.get(it, tx) { thumb_quad(d, Layer::Scene, r, 0.0, t, 1.0); } else { d.rect(Layer::Scene, r.x, r.y, r.w, r.h, 0.0, rgba(CARD, 1.0)); }
                if it.video {
                    let s = fmt_time(it.dur);
                    let tw = d.measure(11.0, FontW::Bold, &s);
                    d.rect(Layer::Scene, r.x + r.w - tw - 14.0, r.y + r.h - 24.0, tw + 10.0, 18.0, 9.0, rgba(0x000000, 0.55));
                    d.text(Layer::Scene, r.x + r.w - tw - 9.0, r.y + r.h - 22.0, 11.0, FontW::Bold, white, &s);
                }
                if let Some(n) = self.sel.iter().position(|s| s.id == it.id) {
                    d.ring(Layer::Scene, r.x + 1.5, r.y + 1.5, r.w - 3.0, r.h - 3.0, 0.0, 3.0, rgba(LIME, 1.0));
                    d.rect(Layer::Scene, r.x + r.w - 30.0, r.y + 6.0, 24.0, 24.0, 12.0, rgba(LIME, 1.0));
                    d.text_center(Layer::Scene, r.x + r.w - 18.0, r.y + 10.0, 12.0, FontW::Black, rgba(INK, 1.0), &(n + 1).to_string());
                } else {
                    d.ring(Layer::Scene, r.x + r.w - 30.0, r.y + 6.0, 24.0, 24.0, 12.0, 2.0, rgba(0xFFFFFF, 0.85));
                }
                self.hits.push((r, GHit::Item(*idx)));
            }
        }
        // Header (opaque so the grid scrolls under it).
        d.rect(Layer::Scene, 0.0, 0.0, w, head, 0.0, rgba(BG, 1.0));
        d.glass(16.0, top + 8.0, 42.0, 42.0, 21.0, GlassStyle::bar());
        d.icon(Layer::Over, "x", 27.0, top + 19.0, 20.0, white);
        self.hits.push((Rect::new(10.0, top + 2.0, 56.0, 56.0), GHit::Close));
        d.text_center(Layer::Over, w / 2.0, top + 19.0, 17.0, FontW::Black, white, &if self.need > 0 { format!("{} {} {}", crate::i18n::tr("Pilih"), self.need, crate::i18n::tr("foto/video")) } else { crate::i18n::tr(if self.append { "Tambah media" } else { "Pilih media" }).to_string() });
        let mut cx = 16.0;
        for (i, l) in ["Semua", "Video", "Foto"].iter().enumerate() {
            let cw = chip(d, cx, top + 62.0, l, self.filter == i, 1.0);
            self.hits.push((Rect::new(cx, top + 58.0, cw, 42.0), GHit::Filter(i)));
            cx += cw + 8.0;
        }
        if self.no_perm || self.items.as_ref().is_some_and(|v| v.is_empty()) {
            let cw = (w - 48.0).min(360.0);
            let r = Rect::new((w - cw) / 2.0, h * 0.32, cw, 196.0);
            d.rect(Layer::Over, r.x, r.y, r.w, r.h, 26.0, rgba(CARD, 1.0));
            d.icon(Layer::Over, "folder-open", w / 2.0 - 16.0, r.y + 24.0, 32.0, rgba(LIME, 1.0));
            if self.no_perm {
                d.text_center(Layer::Over, w / 2.0, r.y + 70.0, 16.0, FontW::Black, white, "Izinkan akses galeri");
                d.text_center(Layer::Over, w / 2.0, r.y + 96.0, 12.5, FontW::Medium, rgba(MUTED, 1.0), "EditFly perlu membuka foto & video kamu.");
                let bw = 160.0;
                d.rect(Layer::Over, (w - bw) / 2.0, r.y + 132.0, bw, 44.0, 22.0, rgba(LIME, 1.0));
                d.text_center(Layer::Over, w / 2.0, r.y + 145.0, 14.0, FontW::Black, rgba(INK, 1.0), "Izinkan");
                self.hits.push((Rect::new((w - bw) / 2.0, r.y + 128.0, bw, 52.0), GHit::Allow));
            } else {
                d.text_center(Layer::Over, w / 2.0, r.y + 80.0, 16.0, FontW::Black, white, "Belum ada foto atau video");
                d.text_center(Layer::Over, w / 2.0, r.y + 106.0, 12.5, FontW::Medium, rgba(MUTED, 1.0), "Rekam atau unduh dulu, lalu buka lagi.");
            }
        } else if self.items.is_none() {
            d.text_center(Layer::Over, w / 2.0, h * 0.4, 14.0, FontW::Bold, rgba(MUTED, 1.0), "Memuat galeri…");
        }
        // Bottom glass bar.
        let by = h - bar_h;
        d.shadow(Layer::Under, 12.0, by + 6.0, w - 24.0, 62.0, 31.0, 16.0, rgba(0x000000, 0.45));
        d.glass(12.0, by, w - 24.0, 62.0, 31.0, GlassStyle::bar());
        let n = self.sel.len();
        let info = if n == 0 { crate::i18n::tr("Ketuk untuk memilih").to_string() } else { format!("{} {}", n, crate::i18n::tr("dipilih")) };
        d.text(Layer::Over, 32.0, by + 21.0, 14.0, FontW::Bold, white, &info);
        let bw = 128.0;
        let bx = w - 12.0 - bw - 8.0;
        d.rect(Layer::Over, bx, by + 9.0, bw, 44.0, 22.0, if n > 0 { rgba(LIME, 1.0) } else { rgba(0xFFFFFF, 0.12) });
        d.text_center(Layer::Over, bx + bw / 2.0, by + 22.0, 14.0, FontW::Black, if n > 0 { rgba(INK, 1.0) } else { rgba(0xFFFFFF, 0.4) }, if self.need > 0 { "Pakai template" } else if self.append { "Tambah" } else { "Mulai edit" });
        self.hits.push((Rect::new(bx, by, bw, 62.0), GHit::Add));
    }
}

// ---------- Editor ----------

/// Crop presets: label and ratio (0 = free, whole picture).
const CROP_RATIOS: [(&str, f32, f32); 7] = [("Bebas", 0.0, 0.0), ("9:16", 9.0, 16.0), ("16:9", 16.0, 9.0), ("1:1", 1.0, 1.0), ("4:5", 4.0, 5.0), ("3:4", 3.0, 4.0), ("4:3", 4.0, 3.0)];
#[derive(Clone, Copy, PartialEq, Debug)]
enum Sheet { Speed, Anim, Filter, Ratio, Export, Effects, FxEdit, Text, Sticker, Ai, Canvas, Music, Key, Crop, Font }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Back, Export, Play, Undo, Redo, Tool(Tool), Deselect, KeyToggle, KeyPrev, KeyNext, KeyProp(usize), Ease(u8), Cyc(u8), KeyCopy, KeyPaste, CropRatio(usize), Flip(u8), Clip(usize), Fade(usize), Add, CloseSheet,
    Speed(f32), Dur(f32), Anim(usize), TaTab(u8), TaPick(u16), TaPage(i32), TaDur(f32), FxInstant, Filter(usize), Ratio(usize), Res(usize), Fps(usize), Mark, StartExport, Cancel, Blank,
    Overlay(usize), FxGroup(usize), FxAdd(usize), FxStack(usize), FxEdit(usize), FxOpt(usize, usize), FxColor(usize, usize), FxRemove, FxSave, FxImport,
    TextType, TextStyle(usize), TextColor(usize), TextBold, Emoji(usize), Sticker(usize), FontSheet, FontDefault, FontImport, FontUse(usize), FontGet(usize),
    AiFace(u8), AiCutout, AiUpscale, AiEnhance, AiScenes, AiReframe, AiZoom, Canvas(usize), Kind(usize), Music(usize), MusicOff, Audio(usize),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tool { EditClip, Add, Ratio, Split, Crop, Mute, Delete, Copy, Speed, Anim, Filter, Key, Fade, Reset, Effects, Text, EditText, Sticker, Ai, Canvas, Music, Preset, Slot, Camera, Model }

#[derive(Clone, Copy, PartialEq, Debug)]
enum SliderId { Speed, Dur, Bright, Contrast, Sat, Warm, Vig, Fx(usize), TextSize, FaceAmt, Cover, MusicIn, MusicStart, MusicLen, Key(usize), Bez(usize), Crop(usize) }

enum Gesture {
    None,
    Tap { act: Option<Act> },
    Timeline { last_x: f32, moved: bool, start: (f32, f32), act: Option<Act> },
    Trim { clip: usize, left: bool, last_x: f32 },
    OTrim { ov: usize, left: bool, last_x: f32 },
    Pinch { d0: f32, pps0: f32 },
    Stage { start: (f32, f32), key0: Key, moved: bool },
    StagePinch { d0: f32, a0: f32, mid0: (f32, f32), key0: Key },
    Slider { id: SliderId, r: Rect },
    Tools { last_x: f32, moved: bool, act: Option<Act> },
    /// Long-press drag on the timeline: 0 clip (reorder), 1 layer, 2 audio (move in time).
    Move { what: u8, idx: usize, last_x: f32 },
}

pub enum Out { Back, AddMedia, Import, Toast(String), Export(Opts), Cancel, SavePreset, SaveEfek(crate::fx::Saved), ListMusic, Ai(Item, crate::media::AiJob, f64, f64) }

pub struct ExportState { pub progress: f32, pub running: bool }

const RES: [(u32, &str); 4] = [(720, "720p"), (1080, "1080p"), (1440, "2K"), (2160, "4K")];
const FPS: [u32; 3] = [24, 30, 60];
const KINDS: [&str; 3] = ["Video", "Live Photo", "Foto"];
const CANVAS: [(f32, &str); 4] = [(0.0, "Hitam"), (0.35, "Blur ringan"), (0.65, "Blur"), (1.0, "Blur kuat")];
/// Sticker and text emoji; drawn with the phone's own emoji font.
pub const EMOJI: [&str; 48] = [
    "😀", "😂", "🥹", "😍", "😎", "🤩", "😭", "😡", "🥳", "🤯", "😴", "🤔", "👍", "👏", "🙏", "💪", "✌️", "🤙", "👀", "💀", "🔥", "✨", "💯", "💥",
    "❤️", "🧡", "💛", "💚", "💙", "💜", "🖤", "🤍", "⭐", "🌙", "☀️", "⚡", "🌈", "🌸", "🍀", "🎉", "🎵", "🎬", "📸", "🚀", "🏆", "👑", "💎", "🎯",
];
/// Thumbnail-cell ids for rendered emoji (negative, so they never meet gallery ids).
pub fn emoji_id(i: usize) -> i64 { -1_000 - i as i64 }
const FX_GROUPS: [(crate::fx::Group, &str); 4] = [(crate::fx::Group::Motion, "Gerak"), (crate::fx::Group::Blur, "Blur"), (crate::fx::Group::Light, "Cahaya"), (crate::fx::Group::Style, "Gaya")];

pub struct Editor {
    pub p: Project,
    pub t: f64,
    pub playing: bool,
    sel: Option<usize>,
    pps: f32,
    tl_vel: f32,
    undo: Vec<Project>,
    redo: Vec<Project>,
    sheet: Option<Sheet>,
    sheet_open: Spring,
    /// Tool row entrance after the selection changes (0 hidden, 1 in place); `tools_mode` 0 project, 1 clip, 2 layer.
    tools_k: Spring,
    tools_mode: u8,
    /// Keyframe sheet tab: 0 position, 1 scale, 2 rotation, 3 opacity.
    key_prop: usize,
    /// Selected audio track.
    asel: Option<usize>,
    /// Seconds the finger has rested on a timeline item (long press starts a move).
    hold: f32,
    /// Graph editor box of the custom curve (handles map into it).
    bz_box: Rect,
    /// Cycles drawn in the graph editor (1 = cyclic off), so handle drags map to the first cycle.
    bz_n: f32,
    /// Tool that opened the current sheet (lit in the dock).
    last_tool: Option<Tool>,
    /// Copied keyframes (paste onto any clip or layer).
    key_copy: Vec<Key>,
    stage_img: Option<(i64, f64, u32, u32)>,
    stills: Vec<(i64, Image, Option<Image>)>,
    /// Textures the compositor holds (from the renderer, last frame) and pictures to give it next frame.
    pub comp_keys: HashSet<u64>,
    puts: Vec<(u64, Image)>,
    /// Preview video frames still on the GPU, waiting for the compositor.
    hw_puts: Vec<(u64, crate::media::HwFrame)>,
    frame_req: Option<(i64, f64, f64)>,
    /// Smoothed time from frame request to picture (s).
    frame_lat: f64,
    still_req: Option<(i64, f64)>,
    touches: Vec<(u64, f32, f32)>,
    gesture: Gesture,
    tools_scroll: f32,
    stage: Rect,
    tl: Rect,
    tools: Rect,
    sheet_r: Rect,
    hits: Vec<(Rect, Act)>,
    sliders: Vec<(Rect, SliderId)>,
    pressed: Option<Act>,
    scale: f32,
    clock: f64,
    res: usize,
    fps: usize,
    mark: bool,
    pub export: ExportState,
    pub out: Vec<Out>,
    pub dirty: bool,
    osel: Option<usize>,
    pub fx_group: usize,
    fx_edit: usize,
    /// Effect stacks: built in, then the user's own (`.efek`).
    pub saved: Vec<crate::fx::Saved>,
    pub typing: bool,
    kind: usize,
    cover: f64,
    pub music_list: Option<Vec<(Item, String)>>,
    ai_wait: Option<(i64, Act)>,
    /// Soft keyboard height (dp), set by the app while typing.
    pub ime: f32,
    /// Fonts in the fonts folder, and a catalog download in progress.
    pub fonts: Vec<String>,
    font_job: Option<(usize, std::sync::mpsc::Receiver<Result<String, String>>)>,
    /// The keyframe sheet edits the 3D camera instead of the selected layer.
    cam_mode: bool,
    /// Layer animation picker: tab (In, Out, Loop) and page.
    ta_tab: u8, ta_page: usize,
    /// Playback stream running in the media worker: (clip index, item id).
    play_sent: Option<(usize, i64)>,
}

impl Editor {
    pub fn new(p: Project) -> Self {
        Editor {
            p, t: 0.0, playing: false, sel: None, pps: 64.0, tl_vel: 0.0, undo: Vec::new(), redo: Vec::new(),
            sheet: None, sheet_open: Spring::new(0.0, 420.0, 30.0), tools_k: Spring::new(1.0, 260.0, 24.0), tools_mode: 0, key_prop: 0, asel: None, hold: 0.0, bz_box: Rect::default(), bz_n: 1.0, last_tool: None, key_copy: Vec::new(), stage_img: None, stills: Vec::new(), comp_keys: HashSet::new(), puts: Vec::new(), hw_puts: Vec::new(), frame_req: None, frame_lat: 0.05, still_req: None,
            touches: Vec::new(), gesture: Gesture::None, tools_scroll: 0.0, stage: Rect::default(), tl: Rect::default(), tools: Rect::default(), sheet_r: Rect::default(),
            hits: Vec::new(), sliders: Vec::new(), pressed: None, scale: 1.0, clock: 0.0, res: 1, fps: 1, mark: false,
            export: ExportState { progress: 0.0, running: false }, out: Vec::new(), dirty: false,
            osel: None, fx_group: 0, fx_edit: 0, saved: crate::fx::builtin(), typing: false, kind: 0, cover: 0.0, music_list: None, ai_wait: None, ime: 0.0, fonts: crate::text::installed(), font_job: None, cam_mode: false, ta_tab: 0, ta_page: 0, play_sent: None,
        }
    }

    fn snap(&mut self) {
        self.undo.push(self.p.clone());
        if self.undo.len() > 60 { self.undo.remove(0); }
        self.redo.clear();
        self.dirty = true;
    }

    fn sel_clip(&self) -> Option<usize> { if self.osel.is_some() { return None; } self.sel.filter(|&i| i < self.p.clips.len()) }
    fn sel_ov(&self) -> Option<usize> { self.osel.filter(|&i| i < self.p.overlays.len()) }

    /// Local time of the selected layer (clip or overlay) at the playhead.
    fn tgt_lt(&self) -> Option<f64> {
        if self.cam_mode { return Some(self.t); }
        if let Some(o) = self.sel_ov() { return Some(self.t - self.p.overlays[o].start); }
        self.sel_clip().map(|ci| self.t - self.p.start_of(ci))
    }
    fn tgt_keys(&self) -> Option<&Vec<Key>> {
        if self.cam_mode { return Some(&self.p.cam); }
        if let Some(o) = self.sel_ov() { return Some(&self.p.overlays[o].keys); }
        self.sel_clip().map(|ci| &self.p.clips[ci].keys)
    }
    fn tgt_keys_mut(&mut self) -> Option<&mut Vec<Key>> {
        if self.cam_mode { return Some(&mut self.p.cam); }
        if let Some(o) = self.sel_ov() { return Some(&mut self.p.overlays[o].keys); }
        let ci = self.sel_clip()?;
        Some(&mut self.p.clips[ci].keys)
    }
    /// Timeline start of the selected layer.
    fn tgt_start(&self) -> Option<f64> {
        if self.cam_mode { return Some(0.0); }
        if let Some(o) = self.sel_ov() { return Some(self.p.overlays[o].start); }
        self.sel_clip().map(|ci| self.p.start_of(ci))
    }
    /// Index of the keyframe under the playhead, if any.
    fn key_here(&self) -> Option<usize> {
        let (keys, lt) = (self.tgt_keys()?, self.tgt_lt()?);
        keys.iter().position(|q| (q.t - lt).abs() < 0.05)
    }
    fn tgt_fx(&mut self) -> Option<&mut Vec<crate::fx::Fx>> {
        if let Some(o) = self.sel_ov() { return Some(&mut self.p.overlays[o].fx); }
        let ci = self.sel_clip()?;
        Some(&mut self.p.clips[ci].fx)
    }
    /// A `.glb` was imported: add it as a layer at the playhead, turned a little so it reads as 3D.
    pub fn add_model(&mut self, file: &str) {
        self.snap();
        let start = self.t.min((self.p.duration() - 0.5).max(0.0));
        self.p.overlays.push(project::Overlay::model(start, file));
        self.osel = Some(self.p.overlays.len() - 1);
        self.sel = None;
        self.dirty = true;
    }

    /// A font file was imported: list it and use it on the selected text.
    pub fn font_added(&mut self, f: &str) {
        self.fonts = crate::text::installed();
        if let Some(i) = self.fonts.iter().position(|x| x == f) { self.act(Act::FontUse(i)); }
    }

    fn tgt_text(&mut self) -> Option<&mut project::TextStyle> {
        let o = self.sel_ov()?;
        match &mut self.p.overlays[o].kind { project::OKind::Text(t) => Some(t), _ => None }
    }

    fn clamp_t(&mut self) { self.t = self.t.clamp(0.0, self.p.duration().max(0.0)); }

    // ----- media -----

    /// Preview picture size; while playing, 720 px is plenty and decodes much faster.
    fn stage_px(&self) -> u32 { ((self.stage.w.max(self.stage.h) * self.scale) as u32).clamp(256, if self.playing { 720 } else { 1280 }) }

    /// Asks the worker for the picture the stage needs now (newest request wins).
    pub fn request(&mut self, tx: &Sender<Req>) {
        let Some((ci, lt)) = self.p.at(self.t) else { return };
        let c = &self.p.clips[ci];
        // Playing a video: one stream in the worker delivers frames on time (like a video player)
        // instead of one request per frame.
        // A photo coming next is decoded ahead, so the cut shows it at once.
        if self.playing && c.dur() - lt < 0.8 && self.still_req.is_none() {
            if let Some(n) = self.p.clips.get(ci + 1).filter(|n| !n.item.video && !self.stills.iter().any(|s| s.0 == n.item.id)) {
                self.still_req = Some((n.item.id, self.clock));
                let _ = tx.send(Req::Still { item: n.item.clone(), max: self.stage_px(), mask: n.ai.cutout });
            }
        }
        if self.playing && c.item.video && !c.ai.cutout {
            let left = c.dur() - lt;
            // Near the end of a clip, start the next video early so its first frame is ready at the cut.
            let next = self.p.clips.get(ci + 1).filter(|n| left < 0.3 && n.item.video && !n.ai.cutout && n.item.id != c.item.id);
            let (ni, n, from, lead) = match next { Some(n) => (ci + 1, n, n.src_in, left), None => (ci, c, c.src_time(lt), 0.0) };
            if self.play_sent != Some((ni, n.item.id)) && !(ni == ci && self.play_sent.is_some_and(|p| p.0 == ci + 1)) {
                self.play_sent = Some((ni, n.item.id));
                self.frame_req = None;
                let _ = tx.send(Req::Play { item: n.item.clone(), from, speed: n.speed, until: n.src_out, max: self.stage_px(), lead });
            }
            return;
        }
        if self.play_sent.take().is_some() { let _ = tx.send(Req::Stop); }
        let max = self.stage_px();
        let mask = c.ai.cutout;
        let key = crate::scene::clip_key(c.item.id);
        let held = self.comp_keys.contains(&key) || self.puts.iter().any(|p| p.0 == key);
        let mask_ok = !mask || self.comp_keys.contains(&crate::scene::mask_key(c.item.id)) || self.puts.iter().any(|p| p.0 == crate::scene::mask_key(c.item.id));
        if c.item.video {
            // While playing, ask slightly ahead by the measured decode time so the frame lands on time.
            let mut src = if self.playing { c.src_time(lt + self.frame_lat.min(0.25)).min(c.src_out) } else { c.src_time(lt) };
            // While playing, never ask for an earlier frame than last time: the decoder only moves forward.
            if self.playing { if let Some((id, t, _, _)) = self.stage_img { if id == c.item.id && src < t && t - src < 0.15 { src = t; } } }
            if let Some((id, t, _, _)) = self.stage_img { if held && mask_ok && id == c.item.id && (t - src).abs() < 0.5 / 30.0 { return; } }
            let busy = self.frame_req.is_some_and(|(id, t, at)| self.clock - at < 0.5 && (id != c.item.id || (t - src).abs() < 1.0 / 60.0));
            if busy { return; }
            self.frame_req = Some((c.item.id, src, self.clock));
            let _ = tx.send(Req::Frame { item: c.item.clone(), t: src, max, mask });
        } else {
            if held && mask_ok { return; }
            if let Some(i) = self.stills.iter().position(|s| s.0 == c.item.id && (!mask || s.2.is_some())) {
                let (id, img, m) = self.stills[i].clone();
                self.show(id, 0.0, img, m);
                return;
            }
            if self.still_req.is_some_and(|(id, at)| id == c.item.id && self.clock - at < 3.0) { return; }
            self.still_req = Some((c.item.id, self.clock));
            let _ = tx.send(Req::Still { item: c.item.clone(), max, mask });
        }
    }

    fn show(&mut self, id: i64, t: f64, img: Image, mask: Option<Image>) {
        self.stage_img = Some((id, t, img.w, img.h));
        let key = crate::scene::clip_key(id);
        self.puts.retain(|p| p.0 != key);
        self.hw_puts.retain(|p| p.0 != key);
        self.puts.push((key, img));
        if let Some(m) = mask { self.puts.push((crate::scene::mask_key(id), m)); }
    }

    pub fn on_still(&mut self, id: i64, img: Image, mask: Option<Image>) {
        self.still_req = None;
        self.stills.retain(|s| s.0 != id);
        self.stills.push((id, img.clone(), mask.clone()));
        if self.stills.len() > 6 { self.stills.remove(0); }
        let cur = self.p.at(self.t).map(|(ci, _)| self.p.clips[ci].item.id);
        if cur == Some(id) { self.show(id, 0.0, img, mask); }
    }

    pub fn on_frame(&mut self, id: i64, t: f64, img: Image, mask: Option<Image>) {
        if let Some((_, _, at)) = self.frame_req { self.frame_lat = self.frame_lat * 0.8 + (self.clock - at) * 0.2; }
        self.frame_req = None;
        self.show(id, t, img, mask);
    }

    pub fn on_hw_frame(&mut self, id: i64, t: f64, f: crate::media::HwFrame) {
        if let Some((_, _, at)) = self.frame_req { self.frame_lat = self.frame_lat * 0.8 + (self.clock - at) * 0.2; }
        self.frame_req = None;
        self.stage_img = Some((id, t, f.w, f.h));
        let key = crate::scene::clip_key(id);
        self.puts.retain(|p| p.0 != key);
        self.hw_puts.retain(|p| p.0 != key);
        self.hw_puts.push((key, f));
    }

    /// Compositor job for this frame: the project at the playhead, at the stage's pixel size.
    fn comp_job(&mut self) -> Option<CompJob> {
        if self.p.clips.is_empty() { return None; }
        let (w, h) = (((self.stage.w * self.scale) as u32 / 2 * 2).max(2), ((self.stage.h * self.scale) as u32 / 2 * 2).max(2));
        // Until the clip under the playhead has a picture, keep showing the end of the clip before it
        // (no black flash at a cut).
        let mut t = self.t;
        if let Some((ci, lt)) = self.p.at(t) {
            let have = |id: i64| { let k = crate::scene::clip_key(id); self.comp_keys.contains(&k) || self.puts.iter().any(|p| p.0 == k) || self.hw_puts.iter().any(|p| p.0 == k) };
            if ci > 0 && !have(self.p.clips[ci].item.id) && have(self.p.clips[ci - 1].item.id) { t = t - lt - 1e-4; }
        }
        let b = crate::scene::build(&self.p, t, w, h, false);
        let mut puts = std::mem::take(&mut self.puts);
        let hw = std::mem::take(&mut self.hw_puts);
        for n in b.needs {
            match n {
                crate::scene::Need::Text { key, kind, px } => if !self.comp_keys.contains(&key) && !puts.iter().any(|p| p.0 == key) { puts.push((key, crate::text::raster(&kind, px))); },
                // shortcut: drawn on the UI thread; a heavy model while its rotation animates can drop preview frames, move to the worker if that shows.
                crate::scene::Need::Model { key, file, px, rx, ry } => if !self.comp_keys.contains(&key) && !puts.iter().any(|p| p.0 == key) { puts.push((key, crate::model::raster(&file, px, rx, ry))); },
                _ => {}
            }
        }
        Some(CompJob { w, h, layers: b.layers, puts, hw })
    }

    // ----- time -----

    /// What the preview should sound like now, the same as export: the music track when there is one,
    /// else the clip under the playhead if it is a video at normal speed. [clip, music], source seconds.
    pub fn voices(&self) -> Vec<Option<(crate::media::Item, f64)>> {
        let total = self.p.duration();
        let clip = self.p.at(self.t).and_then(|(i, local)| {
            let c = &self.p.clips[i];
            (c.item.video && !c.mute && (c.speed - 1.0).abs() < 1e-6).then(|| (c.item.clone(), c.src_time(local)))
        });
        let mut v = vec![clip];
        for m in &self.p.audios {
            let on = self.t >= m.start && self.t < m.start + m.len(total);
            v.push(on.then(|| (m.item.clone(), m.src_in + self.t - m.start)));
        }
        v
    }

    pub fn update(&mut self, dt: f32) -> bool {
        self.clock += dt as f64;
        let mut m = self.sheet_open.step(dt) | self.tools_k.step(dt);
        if let Some((i, rx)) = &self.font_job {
            let i = *i;
            if let Ok(r) = rx.try_recv() {
                self.font_job = None;
                match r {
                    Ok(f) => { self.fonts = crate::text::installed(); self.act(Act::FontUse(self.fonts.iter().position(|x| *x == f).unwrap_or(0))); let _ = i; }
                    Err(e) => self.out.push(Out::Toast(e)),
                }
            }
            m = true;
        }
        if self.playing {
            self.t += dt as f64;
            let d = self.p.duration();
            if self.t >= d { self.t = d; self.playing = false; }
            m = true;
        }
        // Long press on a clip, layer or audio bar picks it up, like CapCut.
        if let Gesture::Timeline { moved: false, act: Some(a), last_x, .. } = self.gesture {
            self.hold += dt;
            m = true;
            let pick = match a { Act::Clip(i) => Some((0u8, i)), Act::Overlay(i) => Some((1, i)), Act::Audio(i) => Some((2, i)), _ => None };
            if let Some((what, idx)) = pick.filter(|_| self.hold >= 0.35) {
                self.snap();
                self.playing = false;
                self.pressed = None;
                match what { 0 => { self.sel = Some(idx); self.osel = None; self.asel = None; } 1 => { self.osel = Some(idx); self.sel = None; self.asel = None; } _ => { self.asel = Some(idx); self.sel = None; self.osel = None; } }
                self.gesture = Gesture::Move { what, idx, last_x };
            }
        }
        // While moving, holding near a timeline edge scrolls it.
        if let Gesture::Move { last_x, .. } = self.gesture {
            let edge = if last_x > self.tl.x + self.tl.w - 48.0 { 1.0 } else if last_x < self.tl.x + 48.0 { -1.0 } else { 0.0 };
            if edge != 0.0 {
                let ds = (edge * dt * 320.0 / self.pps) as f64;
                self.t = (self.t + ds).clamp(0.0, self.p.duration());
                self.drag_move(last_x, ds as f32 * self.pps);
                m = true;
            }
        }
        if self.tl_vel.abs() > 1.0 && matches!(self.gesture, Gesture::None) {
            self.t = (self.t + (self.tl_vel * dt / self.pps) as f64).clamp(0.0, self.p.duration());
            self.tl_vel *= (-dt * 2.8).exp();
            m = true;
        } else if !matches!(self.gesture, Gesture::Timeline { .. }) {
            self.tl_vel = 0.0;
        }
        if self.frame_req.is_some() || self.still_req.is_some() || self.export.running { m = true; }
        m
    }

    // ----- input -----

    fn hit(&self, x: f32, y: f32) -> Option<Act> { self.hits.iter().rev().find(|(r, _)| r.has(x, y)).map(|h| h.1) }

    /// Moves the picked-up item: `dx` timeline pixels since the last call, finger at `x`.
    fn drag_move(&mut self, x: f32, dx: f32) {
        let Gesture::Move { what, idx, .. } = self.gesture else { return };
        let total = self.p.duration();
        let d = (dx / self.pps) as f64;
        match what {
            0 => {
                // Reorder: swap with a neighbour once the finger passes its middle.
                let tp = self.t + ((x - (self.tl.x + self.tl.w / 2.0)) / self.pps) as f64;
                let mut i = idx;
                while i + 1 < self.p.clips.len() && tp > self.p.start_of(i + 1) + self.p.clips[i + 1].dur() / 2.0 { self.p.clips.swap(i, i + 1); i += 1; }
                while i > 0 && tp < self.p.start_of(i - 1) + self.p.clips[i - 1].dur() / 2.0 { self.p.clips.swap(i, i - 1); i -= 1; }
                self.sel = Some(i);
                self.gesture = Gesture::Move { what, idx: i, last_x: x };
            }
            1 => if let Some(o) = self.p.overlays.get_mut(idx) { o.start = (o.start + d).clamp(0.0, (total - 0.1).max(0.0)); },
            _ => if let Some(a) = self.p.audios.get_mut(idx) { a.start = (a.start + d).clamp(0.0, (total - 0.1).max(0.0)); },
        }
        self.dirty = true;
    }

    pub fn touch_down(&mut self, id: u64, x: f32, y: f32) {
        self.hold = 0.0;
        self.touches.retain(|t| t.0 != id);
        self.touches.push((id, x, y));
        if self.export.running {
            self.gesture = Gesture::Tap { act: self.hit(x, y).filter(|a| *a == Act::Cancel) };
            return;
        }
        if self.touches.len() == 2 {
            let (a, b) = ((self.touches[0].1, self.touches[0].2), (self.touches[1].1, self.touches[1].2));
            let d0 = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt().max(1.0);
            if self.tl.has(a.0, a.1) {
                self.gesture = Gesture::Pinch { d0, pps0: self.pps };
            } else if let (true, Some(lt), Some(keys)) = (self.stage.has(a.0, a.1), self.tgt_lt(), self.tgt_keys()) {
                let key0 = project::keyed_in(keys, lt);
                self.snap();
                self.gesture = Gesture::StagePinch { d0, a0: (b.1 - a.1).atan2(b.0 - a.0), mid0: ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), key0 };
            }
            return;
        }
        if self.touches.len() > 1 { return; }
        let act = self.hit(x, y);
        self.pressed = act;
        if let Some(s) = self.sliders.iter().find(|s| s.0.has(x, y)).copied() {
            self.snap();
            self.gesture = Gesture::Slider { id: s.1, r: s.0 };
            self.slide(s.1, s.0, x, y);
            return;
        }
        if self.sheet.is_some() && self.sheet_r.has(x, y) { self.gesture = Gesture::Tap { act }; return; }
        if self.sheet.is_some() && act != Some(Act::CloseSheet) && !matches!(act, Some(Act::Play | Act::Undo | Act::Redo)) {
            // A tap outside an open sheet closes it.
            self.gesture = Gesture::Tap { act: Some(Act::CloseSheet) };
            return;
        }
        if let Some(ci) = self.sel_clip() {
            if self.tl.has(x, y) {
                let (cx0, cw) = self.clip_span(ci);
                let sy = self.tl.y + 34.0;
                if y >= sy - 8.0 && y <= sy + 64.0 {
                    if (x - cx0).abs() < 18.0 { self.snap(); self.gesture = Gesture::Trim { clip: ci, left: true, last_x: x }; return; }
                    if (x - (cx0 + cw)).abs() < 18.0 { self.snap(); self.gesture = Gesture::Trim { clip: ci, left: false, last_x: x }; return; }
                }
            }
        }
        if let Some(o) = self.sel_ov() {
            if self.tl.has(x, y) {
                let (ox, ow) = self.ov_span(o);
                let oy = self.tl.y + 34.0 + 56.0 + 10.0;
                if y >= oy - 8.0 && y <= oy + 34.0 {
                    if (x - ox).abs() < 16.0 { self.snap(); self.gesture = Gesture::OTrim { ov: o, left: true, last_x: x }; return; }
                    if (x - (ox + ow)).abs() < 16.0 { self.snap(); self.gesture = Gesture::OTrim { ov: o, left: false, last_x: x }; return; }
                }
            }
        }
        if self.tl.has(x, y) {
            self.playing = false;
            self.tl_vel = 0.0;
            self.gesture = Gesture::Timeline { last_x: x, moved: false, start: (x, y), act };
        } else if self.tools.has(x, y) && self.sheet.is_none() {
            self.gesture = Gesture::Tools { last_x: x, moved: false, act };
        } else if self.stage.has(x, y) && act.is_none() {
            if let (Some(lt), Some(keys)) = (self.tgt_lt(), self.tgt_keys()) {
                self.gesture = Gesture::Stage { start: (x, y), key0: project::keyed_in(keys, lt), moved: false };
            } else {
                self.gesture = Gesture::Tap { act: Some(Act::Play) };
            }
        } else {
            self.gesture = Gesture::Tap { act };
        }
    }

    pub fn touch_move(&mut self, id: u64, x: f32, y: f32) {
        if let Some(t) = self.touches.iter_mut().find(|t| t.0 == id) { t.1 = x; t.2 = y; }
        if let Gesture::Move { last_x, .. } = &mut self.gesture {
            let dx = x - *last_x;
            *last_x = x;
            self.drag_move(x, dx);
            return;
        }
        let two = (self.touches.len() >= 2).then(|| ((self.touches[0].1, self.touches[0].2), (self.touches[1].1, self.touches[1].2)));
        match &mut self.gesture {
            Gesture::Timeline { last_x, moved, start, .. } => {
                let dx = x - *last_x;
                if (x - start.0).abs() > 8.0 { *moved = true; self.pressed = None; }
                if *moved {
                    self.t = (self.t - (dx / self.pps) as f64).clamp(0.0, self.p.duration());
                    self.tl_vel = self.tl_vel * 0.5 + (-dx / (1.0 / 60.0)) * 0.5;
                }
                *last_x = x;
            }
            Gesture::Tools { last_x, moved, .. } => {
                let dx = x - *last_x;
                if dx.abs() > 2.0 || *moved { *moved = true; self.pressed = None; self.tools_scroll -= dx; }
                *last_x = x;
            }
            Gesture::Trim { clip, left, last_x } => {
                let (ci, left, dx) = (*clip, *left, x - *last_x);
                *last_x = x;
                let dsec = (dx / self.pps) as f64;
                let c = &mut self.p.clips[ci];
                if c.item.video {
                    if left { c.src_in = (c.src_in + dsec * c.speed).clamp(0.0, c.src_out - 0.2); }
                    else { c.src_out = (c.src_out + dsec * c.speed).clamp(c.src_in + 0.2, c.item.dur.max(0.2)); }
                } else {
                    c.photo_dur = (c.photo_dur + if left { -dsec } else { dsec }).clamp(0.3, 60.0);
                }
                if left { self.t = self.p.start_of(ci); }
                self.clamp_t();
            }
            Gesture::OTrim { ov, left, last_x } => {
                let (o, left, dx) = (*ov, *left, x - *last_x);
                *last_x = x;
                let d = (dx / self.pps) as f64;
                let total = self.p.duration();
                let ov = &mut self.p.overlays[o];
                if left { let ns = (ov.start + d).clamp(0.0, ov.end() - 0.3); ov.dur = ov.end() - ns; ov.start = ns; }
                else { ov.dur = (ov.dur + d).clamp(0.3, (total - ov.start).max(0.3)); }
                self.dirty = true;
            }
            Gesture::Pinch { d0, pps0 } => {
                if let Some((a, b)) = two {
                    let d = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
                    self.pps = (*pps0 * d / *d0).clamp(12.0, 480.0);
                }
            }
            Gesture::Stage { start, key0, moved } => {
                let (dx, dy) = (x - start.0, y - start.1);
                if dx.abs() + dy.abs() > 6.0 && !*moved { *moved = true; self.undo.push(self.p.clone()); self.redo.clear(); }
                if *moved {
                    let k = Key { x: key0.x + dx / self.stage.w, y: key0.y + dy / self.stage.h, ..*key0 };
                    self.apply_key(k);
                }
            }
            Gesture::StagePinch { d0, a0, mid0, key0 } => {
                if let Some((a, b)) = two {
                    let d = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
                    let ang = (b.1 - a.1).atan2(b.0 - a.0);
                    let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                    let k = Key {
                        scale: (key0.scale * d / *d0).clamp(0.1, 8.0),
                        rot: key0.rot + (ang - *a0),
                        x: key0.x + (mid.0 - mid0.0) / self.stage.w,
                        y: key0.y + (mid.1 - mid0.1) / self.stage.h,
                        ..*key0
                    };
                    self.apply_key(k);
                }
            }
            Gesture::Slider { id, r } => { let (id, r) = (*id, *r); self.slide(id, r, x, y); }
            _ => {}
        }
    }

    fn apply_key(&mut self, mut k: Key) {
        let Some(lt) = self.tgt_lt() else { return };
        k.t = lt.max(0.0);
        if let Some(keys) = self.tgt_keys_mut() { project::set_key_in(keys, k); }
        self.dirty = true;
    }

    pub fn touch_up(&mut self, id: u64, x: f32, y: f32) {
        self.touches.retain(|t| t.0 != id);
        if !self.touches.is_empty() {
            // Lifting one finger of a pinch ends it; the other finger does nothing until lifted.
            if matches!(self.gesture, Gesture::Pinch { .. } | Gesture::StagePinch { .. }) { self.gesture = Gesture::None; }
            return;
        }
        let g = std::mem::replace(&mut self.gesture, Gesture::None);
        self.pressed = None;
        match g {
            Gesture::Tap { act: Some(a) } => if self.hit(x, y) == Some(a) || matches!(a, Act::Play | Act::CloseSheet) { self.act(a) },
            Gesture::Timeline { moved: false, act, start, .. } => {
                if let Some(a) = act.filter(|_| ((x - start.0).abs() + (y - start.1).abs()) < 12.0) { self.act(a); }
                else { self.sel = None; }
            }
            Gesture::Timeline { moved: true, .. } => {}
            Gesture::Tools { moved: false, act: Some(a), .. } => self.act(a),
            Gesture::Stage { moved: false, .. } => self.act(Act::Play),
            _ => {}
        }
    }

    fn slide(&mut self, id: SliderId, r: Rect, x: f32, y: f32) {
        match id {
            SliderId::Crop(side) => {
                // One inset; the opposite side is limited so at least 5% of the picture stays.
                if let Some(ci) = self.sel_clip() {
                    let c = &mut self.p.clips[ci];
                    let other = c.crop[(side + 2) % 4];
                    c.crop[side] = (slider_value(r, x, 0.0, 0.9).min(0.95 - other) * 100.0).round() / 100.0;
                }
                self.dirty = true;
                return;
            }
            SliderId::Bez(h) => {
                // Graph editor: drag a handle; time stays 0..1, value may overshoot like After Effects.
                let b = self.bz_box;
                let (u, v) = (((x - b.x) / (b.w / self.bz_n.max(1.0))).clamp(0.0, 1.0), (1.5 - (y - b.y) / b.h * 2.0).clamp(-0.5, 1.5));
                let Some(lt) = self.tgt_lt() else { return };
                if let Some(keys) = self.tgt_keys_mut() {
                    if let Some(i) = keys.iter().rposition(|k| k.t <= lt + 0.05).or(if keys.is_empty() { None } else { Some(0) }) {
                        keys[i].ease = 7;
                        keys[i].bz[h * 2] = (u * 100.0).round() / 100.0;
                        keys[i].bz[h * 2 + 1] = (v * 100.0).round() / 100.0;
                    }
                }
                self.dirty = true;
                return;
            }
            SliderId::Fx(k) => {
                let e = self.fx_edit;
                if let Some(f) = self.tgt_fx().and_then(|l| l.get_mut(e)) {
                    let q = f.spec().params[k];
                    f.p[k] = slider_value(r, x, q.2, q.3);
                    if q.3 - q.2 >= 10.0 { f.p[k] = f.p[k].round(); }
                }
                self.dirty = true;
                return;
            }
            SliderId::Key(prop) => {
                let (Some(keys), Some(lt)) = (self.tgt_keys(), self.tgt_lt()) else { return };
                let mut k = project::keyed_in(keys, lt);
                match prop {
                    0 => k.x = slider_value(r, x, -1.0, 1.0),
                    1 => k.y = slider_value(r, x, -1.0, 1.0),
                    2 => k.scale = (slider_value(r, x, 0.1, 4.0) * 100.0).round() / 100.0,
                    3 => k.rot = slider_value(r, x, -180.0, 180.0).round().to_radians(),
                    4 => k.op = (slider_value(r, x, 0.0, 1.0) * 100.0).round() / 100.0,
                    5 => k.wig[0] = (slider_value(r, x, 0.0, 0.3) * 1000.0).round() / 1000.0,
                    6 => k.wig[1] = slider_value(r, x, 0.0, 45.0).round(),
                    8 => k.d3[0] = slider_value(r, x, if self.cam_mode { -90.0 } else { -180.0 }, if self.cam_mode { 90.0 } else { 180.0 }).round(),
                    9 => k.d3[1] = slider_value(r, x, -180.0, 180.0).round(),
                    10 if self.cam_mode => k.d3[2] = -(slider_value(r, x, -1.0, 1.0) * 100.0).round() / 100.0,
                    10 => k.d3[2] = (slider_value(r, x, -1.0, 2.0) * 100.0).round() / 100.0,
                    _ => k.wig[2] = (slider_value(r, x, 0.2, 12.0) * 10.0).round() / 10.0,
                }
                self.apply_key(k);
                return;
            }
            SliderId::TextSize => { if let Some(t) = self.tgt_text() { t.size = slider_value(r, x, 0.03, 0.3); } self.dirty = true; return; }
            SliderId::Cover => { self.cover = slider_value(r, x, 0.0, self.p.duration() as f32) as f64; self.t = self.cover; return; }
            SliderId::MusicIn => {
                if let Some(m) = self.asel.and_then(|i| self.p.audios.get_mut(i)) { m.src_in = slider_value(r, x, 0.0, (m.item.dur as f32 - 1.0).max(0.0)) as f64; }
                self.dirty = true;
                return;
            }
            SliderId::MusicStart => {
                let total = self.p.duration();
                if let Some(m) = self.asel.and_then(|i| self.p.audios.get_mut(i)) { m.start = (slider_value(r, x, 0.0, (total as f32 - 0.1).max(0.0)) as f64 * 10.0).round() / 10.0; self.t = m.start; }
                self.dirty = true;
                return;
            }
            SliderId::MusicLen => {
                if let Some(m) = self.asel.and_then(|i| self.p.audios.get_mut(i)) { m.dur = (slider_value(r, x, 0.5, (m.item.dur - m.src_in).max(0.6) as f32) as f64 * 10.0).round() / 10.0; }
                self.dirty = true;
                return;
            }
            _ => {}
        }
        let Some(ci) = self.sel_clip() else { return };
        let c = &mut self.p.clips[ci];
        match id {
            SliderId::Speed => {
                // Log scale: 0.25x .. 4x with 1x in the middle.
                let v = slider_value(r, x, -2.0, 2.0);
                let s = (2f32.powf(v) * 20.0).round() / 20.0;
                let lt = self.t - self.p.start_of(ci);
                let src = self.p.clips[ci].src_time(lt.max(0.0));
                let c = &mut self.p.clips[ci];
                c.speed = s.clamp(0.25, 4.0) as f64;
                self.t = self.p.start_of(ci) + (src - self.p.clips[ci].src_in) / self.p.clips[ci].speed;
            }
            SliderId::Dur => c.photo_dur = ((slider_value(r, x, 0.5, 10.0) * 10.0).round() / 10.0) as f64,
            SliderId::Bright => c.filter.bright = slider_value(r, x, -0.5, 0.5),
            SliderId::Contrast => c.filter.contrast = slider_value(r, x, -0.8, 0.8),
            SliderId::Sat => c.filter.sat = slider_value(r, x, -1.0, 1.0),
            SliderId::Warm => c.filter.warm = slider_value(r, x, -1.0, 1.0),
            SliderId::Vig => c.filter.vig = slider_value(r, x, 0.0, 1.0),
            SliderId::FaceAmt => c.ai.face_amt = slider_value(r, x, 0.1, 1.0),
            _ => {}
        }
        self.clamp_t();
        self.dirty = true;
    }

    fn open_sheet(&mut self, s: Sheet) {
        // Layer tools opened from the main bar act on the clip under the playhead (CapCut does the same);
        // with nothing selected they used to do nothing.
        if matches!(s, Sheet::Effects | Sheet::FxEdit | Sheet::Key | Sheet::Filter | Sheet::Crop | Sheet::Speed | Sheet::Anim | Sheet::Ai) && self.sel_clip().is_none() && self.sel_ov().is_none() {
            self.sel = self.p.at(self.t).map(|x| x.0);
        }
        self.sheet = Some(s);
        self.sheet_open.target = 1.0;
        self.playing = false;
        self.cam_mode = false;
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Back => { self.playing = false; self.out.push(Out::Back); }
            Act::Export => self.open_sheet(Sheet::Export),
            Act::Play => {
                if self.p.clips.is_empty() { return; }
                if !self.playing && self.t >= self.p.duration() - 0.05 { self.t = 0.0; }
                self.playing = !self.playing;
            }
            Act::Undo => if let Some(p) = self.undo.pop() { self.redo.push(std::mem::replace(&mut self.p, p)); self.clamp_t(); self.dirty = true; },
            Act::Redo => if let Some(p) = self.redo.pop() { self.undo.push(std::mem::replace(&mut self.p, p)); self.clamp_t(); self.dirty = true; },
            Act::Clip(i) => { self.osel = None; self.sel = if self.sel == Some(i) { None } else { Some(i) }; }
            Act::Overlay(i) => { self.osel = if self.osel == Some(i) { None } else { Some(i) }; if self.osel.is_some() { self.t = self.t.clamp(self.p.overlays[i].start, self.p.overlays[i].end() - 0.01); } }
            Act::FxGroup(g) => self.fx_group = g,
            Act::FxAdd(k) => {
                let n = self.tgt_fx().map(|l| l.len()).unwrap_or(crate::fx::MAX_FX);
                if n >= crate::fx::MAX_FX { self.out.push(Out::Toast("Efek sudah penuh".into())); return; }
                self.snap();
                if let Some(l) = self.tgt_fx() { l.push(crate::fx::Fx::new(k)); }
                self.fx_edit = n;
                self.open_sheet(Sheet::FxEdit);
            }
            Act::FxStack(i) => if let Some(st) = self.saved.get(i).cloned() {
                self.snap();
                if let Some(l) = self.tgt_fx() { *l = st.fx; }
                self.playing = true;
                self.out.push(Out::Toast(format!("{} dipasang", st.name)));
            },
            Act::FxEdit(i) => { self.fx_edit = i; self.open_sheet(Sheet::FxEdit); }
            Act::FxOpt(k, v) => { let e = self.fx_edit; self.snap(); if let Some(f) = self.tgt_fx().and_then(|l| l.get_mut(e)) { f.p[k] = v as f32; } }
            Act::FxColor(slot, c) => { let e = self.fx_edit; self.snap(); if let Some(f) = self.tgt_fx().and_then(|l| l.get_mut(e)) { f.c[slot] = project::TEXT_COLORS[c]; } }
            Act::FxInstant => {
                let e = self.fx_edit;
                self.snap();
                if let Some(f) = self.tgt_fx().and_then(|l| l.get_mut(e)) {
                    let sp = f.spec();
                    if let (Some(di), Some(dl)) = (sp.params.iter().position(|q| q.0 == "dur"), sp.params.iter().position(|q| q.0 == "delay")) {
                        // Toggle: off brings back the default ramp.
                        if f.p[di] < 0.05 { f.p[di] = sp.params[di].1; } else { f.p[di] = 0.0; f.p[dl] = 0.0; }
                    }
                }
            }
            Act::FxRemove => {
                let e = self.fx_edit;
                self.snap();
                if let Some(l) = self.tgt_fx() { if e < l.len() { l.remove(e); } }
                self.open_sheet(Sheet::Effects);
            }
            Act::FxImport => self.out.push(Out::Import),
            Act::FxSave => {
                let fx = self.tgt_fx().cloned().unwrap_or_default();
                if fx.is_empty() { self.out.push(Out::Toast("Pasang efek dulu".into())); return; }
                let n = self.saved.len() - crate::fx::builtin().len() + 1;
                let st = crate::fx::Saved { name: format!("Efek saya {n}"), fx };
                self.saved.push(st.clone());
                self.out.push(Out::SaveEfek(st));
            }
            Act::TextType => if self.typing { self.type_done() } else { self.typing = true },
            Act::TextStyle(i) => { self.snap(); if let Some(t) = self.tgt_text() { t.style = i as u8; } }
            Act::TextColor(i) => { self.snap(); if let Some(t) = self.tgt_text() { t.color = project::TEXT_COLORS[i]; } }
            Act::FontSheet => { self.fonts = crate::text::installed(); self.open_sheet(Sheet::Font); }
            Act::FontDefault => { self.snap(); if let Some(t) = self.tgt_text() { t.font.clear(); } self.dirty = true; }
            Act::FontImport => self.out.push(Out::Import),
            Act::FontUse(i) => if let Some(f) = self.fonts.get(i).cloned() { self.snap(); if let Some(t) = self.tgt_text() { t.font = f; } self.dirty = true; },
            Act::FontGet(i) => if self.font_job.is_none() {
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || { let _ = tx.send(crate::text::download(i)); });
                self.font_job = Some((i, rx));
            },
            Act::TextBold => { self.snap(); if let Some(t) = self.tgt_text() { t.bold = !t.bold; } }
            Act::Emoji(i) => { if let Some(t) = self.tgt_text() { if t.text.chars().count() < 200 { t.text.push_str(EMOJI[i]); } } self.dirty = true; }
            Act::Sticker(i) => {
                self.snap();
                let start = self.t.min((self.p.duration() - 0.5).max(0.0));
                let mut o = project::Overlay::sticker(start, EMOJI[i]);
                o.dur = o.dur.min((self.p.duration() - start).max(0.5));
                self.p.overlays.push(o);
                self.osel = Some(self.p.overlays.len() - 1);
                self.sheet_open.target = 0.0;
            }
            Act::AiFace(m) => if let Some(ci) = self.sel_clip() {
                self.snap();
                self.p.clips[ci].ai.face = m;
                if m > 0 && self.p.clips[ci].ai.faces.is_empty() { self.ai_job(ci, crate::media::AiJob::Faces, Act::AiFace(m)); }
            },
            Act::AiCutout => if let Some(ci) = self.sel_clip() {
                self.snap();
                let c = &mut self.p.clips[ci];
                c.ai.cutout = !c.ai.cutout;
                if c.ai.cutout && self.p.bg_blur == 0.0 { self.out.push(Out::Toast("Latar dihapus — pilih Kanvas untuk latar blur".into())); }
            },
            Act::AiEnhance => if let Some(ci) = self.sel_clip() { self.ai_job(ci, crate::media::AiJob::Enhance, a); },
            Act::AiUpscale => if let Some(ci) = self.sel_clip() {
                self.snap();
                let c = &mut self.p.clips[ci];
                c.ai.upscale = !c.ai.upscale;
                if c.ai.upscale {
                    self.out.push(Out::Toast(if c.item.video { "AI Upscale aktif saat ekspor — video jadi jauh lebih lama" } else { "AI Upscale aktif saat ekspor — pilih 4K di Ekspor" }.into()));
                }
            },
            Act::AiScenes => if let Some(ci) = self.sel_clip() {
                if !self.p.clips[ci].item.video { self.out.push(Out::Toast("Pisah adegan hanya untuk video".into())); return; }
                self.ai_job(ci, crate::media::AiJob::Scenes, a);
            },
            Act::AiReframe | Act::AiZoom => if let Some(ci) = self.sel_clip() {
                if self.p.clips[ci].ai.faces.is_empty() { self.ai_job(ci, crate::media::AiJob::Faces, a); } else { self.face_keys(ci, a == Act::AiZoom); }
            },
            Act::Canvas(i) => { self.snap(); self.p.bg_blur = CANVAS[i].0; }
            Act::Kind(i) => self.kind = i,
            Act::Music(i) => if let Some((it, _)) = self.music_list.as_ref().and_then(|l| l.get(i)).cloned() {
                self.snap();
                // CapCut: a new audio track starts at the playhead; several can play together.
                let start = if self.t < self.p.duration() - 0.1 { (self.t * 10.0).round() / 10.0 } else { 0.0 };
                self.p.audios.push(project::Music { item: it, src_in: 0.0, start, dur: 0.0 });
                self.asel = Some(self.p.audios.len() - 1);
                self.out.push(Out::Toast("Audio ditambah".into()));
            },
            Act::MusicOff => if let Some(i) = self.asel.filter(|&i| i < self.p.audios.len()) { self.snap(); self.p.audios.remove(i); self.asel = None; },
            Act::Audio(i) => { self.asel = Some(i); self.sel = None; self.osel = None; self.open_sheet(Sheet::Music); }
            Act::Fade(i) => {
                if i + 1 < self.p.clips.len() {
                    self.snap();
                    let on = !(self.p.clips[i].fade_out && self.p.clips[i + 1].fade_in);
                    self.p.clips[i].fade_out = on;
                    self.p.clips[i + 1].fade_in = on;
                    self.out.push(Out::Toast(if on { "Transisi fade dipasang".into() } else { "Transisi dilepas".into() }));
                }
            }
            Act::Add => self.out.push(Out::AddMedia),
            Act::CloseSheet => self.sheet_open.target = 0.0,
            Act::Tool(t) => self.tool(t),
            Act::Speed(v) => if let Some(ci) = self.sel_clip() {
                self.snap();
                let lt = (self.t - self.p.start_of(ci)).max(0.0);
                let src = self.p.clips[ci].src_time(lt);
                self.p.clips[ci].speed = v as f64;
                self.t = self.p.start_of(ci) + (src - self.p.clips[ci].src_in) / v as f64;
                self.clamp_t();
            },
            Act::Dur(v) => if let Some(ci) = self.sel_clip() { self.snap(); self.p.clips[ci].photo_dur = v as f64; self.clamp_t(); },
            Act::Anim(i) => if let Some(o) = self.sel_ov() {
                self.snap(); self.p.overlays[o].anim = ANIMS[i].0; self.playing = true; self.t = self.p.overlays[o].start; self.sheet_open.target = 0.0;
            } else if let Some(ci) = self.sel_clip() { self.snap(); self.p.clips[ci].anim = ANIMS[i].0; self.playing = true; self.t = self.p.start_of(ci); self.sheet_open.target = 0.0; },
            Act::TaTab(k) => { self.ta_tab = k; self.ta_page = 0; }
            Act::TaPage(dp) => self.ta_page = (self.ta_page as i32 + dp).max(0) as usize,
            Act::TaPick(i) => if let Some(o) = self.sel_ov() {
                self.snap();
                let k = self.ta_tab.min(2) as usize;
                let ov = &mut self.p.overlays[o];
                ov.ta[k] = i;
                // Preview the pick: In and Loop from the layer start, Out just before its end.
                self.t = if k == 1 { ov.start + (ov.dur - ov.tad[1] as f64 - 0.4).max(0.0) } else { ov.start };
                self.playing = i > 0;
            },
            Act::TaDur(v) => if let Some(o) = self.sel_ov() { self.snap(); let k = self.ta_tab.min(1) as usize; self.p.overlays[o].tad[k] = v; },
            Act::Filter(i) => if let Some(ci) = self.sel_clip() { self.snap(); self.p.clips[ci].filter = FILTERS[i].1; },
            Act::Ratio(i) => { self.snap(); self.p.ratio = RATIOS[i].0; }
            Act::Res(i) => self.res = i,
            Act::Fps(i) => self.fps = i,
            Act::Mark => self.mark = !self.mark,
            Act::StartExport => {
                self.sheet_open.target = 0.0;
                self.export = ExportState { progress: 0.0, running: true };
                let kind = match self.kind { 1 => export::Kind::Live { cover: self.cover }, 2 => export::Kind::Photo { t: self.cover }, _ => export::Kind::Video };
                self.out.push(Out::Export(Opts { height: RES[self.res].0, fps: FPS[self.fps], watermark: self.mark, kind }));
            }
            Act::Cancel => self.out.push(Out::Cancel),
            Act::Blank => {}
            Act::Deselect => { self.sel = None; self.osel = None; }
            Act::KeyToggle => {
                let lt = self.tgt_lt();
                if let (Some(lt), Some(_)) = (lt, self.tgt_keys()) {
                    self.snap();
                    let added = self.tgt_keys_mut().map(|k| project::toggle_key_in(k, lt.max(0.0))).unwrap_or(false);
                    self.dirty = true;
                    self.out.push(Out::Toast(if added { "Keyframe ditambah — geser/cubit preview untuk menganimasikan".into() } else { "Keyframe dihapus".into() }));
                }
            }
            Act::KeyPrev | Act::KeyNext => {
                if let (Some(keys), Some(lt), Some(st)) = (self.tgt_keys(), self.tgt_lt(), self.tgt_start()) {
                    let next = a == Act::KeyNext;
                    let t = if next { keys.iter().map(|k| k.t).find(|&t| t > lt + 0.02) } else { keys.iter().rev().map(|k| k.t).find(|&t| t < lt - 0.02) };
                    if let Some(t) = t { self.playing = false; self.t = st + t; self.clamp_t(); }
                }
            }
            Act::KeyProp(i) => self.key_prop = i,
            Act::CropRatio(k) => if let Some(ci) = self.sel_clip() {
                self.snap();
                let c = &mut self.p.clips[ci];
                c.crop = [0.0; 4];
                // Free = whole picture; otherwise the largest centred window of that ratio.
                if let Some(&(_, rw, rh)) = CROP_RATIOS.get(k).filter(|q| q.1 > 0.0) {
                    let (iw, ih) = (c.item.w.max(1) as f32, c.item.h.max(1) as f32);
                    let want = rw / rh;
                    if iw / ih > want { let e = (1.0 - want * ih / iw) / 2.0; c.crop[0] = e; c.crop[2] = e; }
                    else { let e = (1.0 - iw / (want * ih)) / 2.0; c.crop[1] = e; c.crop[3] = e; }
                }
                self.dirty = true;
            },
            Act::Flip(b) => if let Some(ci) = self.sel_clip() { self.snap(); self.p.clips[ci].flip ^= b; self.dirty = true; },
            Act::KeyCopy => match self.tgt_keys() {
                Some(k) if !k.is_empty() => { self.key_copy = k.clone(); self.out.push(Out::Toast("Keyframe disalin".into())); }
                _ => self.out.push(Out::Toast("Tambah keyframe dulu".into())),
            },
            Act::KeyPaste => {
                let (Some(lt), Some(base)) = (self.tgt_lt(), self.key_copy.first().map(|k| k.t)) else { return };
                let copy = self.key_copy.clone();
                self.snap();
                // Pasted keys keep their spacing and start at the playhead, like After Effects.
                if let Some(keys) = self.tgt_keys_mut() { *keys = copy.iter().map(|k| Key { t: (lt + k.t - base).max(0.0), ..*k }).collect(); }
                self.dirty = true;
                self.out.push(Out::Toast("Keyframe ditempel".into()));
            }
            Act::Ease(e) => {
                let Some(lt) = self.tgt_lt() else { return };
                self.snap();
                if let Some(keys) = self.tgt_keys_mut() {
                    // The segment under the playhead: from the last key at or before it.
                    match keys.iter().rposition(|k| k.t <= lt + 0.05) {
                        Some(i) => keys[i].ease = e,
                        None => if let Some(k) = keys.first_mut() { k.ease = e },
                    }
                    if keys.is_empty() { self.out.push(Out::Toast("Tambah keyframe dulu".into())); }
                }
                self.dirty = true;
            }
            // Cyclic easing of the segment under the playhead: 0 off, 1 repeat, 2 back and forth, 3 more repeats.
            Act::Cyc(m) => {
                let Some(lt) = self.tgt_lt() else { return };
                self.snap();
                if let Some(keys) = self.tgt_keys_mut() {
                    let i = keys.iter().rposition(|k| k.t <= lt + 0.05).unwrap_or(0);
                    if let Some(k) = keys.get_mut(i) {
                        let c = &mut k.cyc;
                        match m {
                            0 => c[0] = 0.0,
                            1 | 2 => { if c[0] < 2.0 { c[0] = 4.0; } c[1] = if m == 2 { 1.0 } else { 0.0 }; }
                            _ => c[0] = if c[0] < 2.0 { 4.0 } else if c[0] >= 12.0 { 2.0 } else { c[0] + 1.0 },
                        }
                    } else { self.out.push(Out::Toast("Tambah keyframe dulu".into())); }
                }
                self.dirty = true;
            }
        }
    }

    fn tool(&mut self, t: Tool) {
        self.last_tool = Some(t);
        let mut ci = self.sel_clip();
        // CapCut: clip tools from the main bar work on the clip under the playhead.
        if ci.is_none() && self.sel_ov().is_none() && matches!(t, Tool::EditClip | Tool::Effects | Tool::Filter | Tool::Anim | Tool::Speed | Tool::Key) {
            if let Some((i, _)) = self.p.at(self.t) { self.sel = Some(i); ci = Some(i); }
        }
        if t == Tool::EditClip { return; }
        let need = |s: &mut Self| { s.out.push(Out::Toast("Pilih klip di timeline dulu".into())); };
        if let Some(o) = self.sel_ov() {
            match t {
                Tool::Delete => { self.snap(); self.p.overlays.remove(o); self.osel = None; }
                Tool::Copy => { self.snap(); let mut c = self.p.overlays[o].clone(); c.keys.iter_mut().for_each(|k| k.y += 0.08); if c.keys.is_empty() { c.keys.push(Key { t: 0.0, x: 0.0, y: 0.08, scale: 1.0, rot: 0.0, op: 1.0, ease: 3, bz: project::BZ0, wig: [0.0, 0.0, 2.0], cyc: [0.0, 0.0], d3: [0.0, 0.0, 0.0] }); } self.p.overlays.push(c); self.osel = Some(self.p.overlays.len() - 1); }
                Tool::Key => { let _ = o; self.open_sheet(Sheet::Key); }
                Tool::Effects => self.open_sheet(Sheet::Effects),
                Tool::Anim => self.open_sheet(Sheet::Anim),
                Tool::EditText => { self.open_sheet(Sheet::Text); }
                _ => {}
            }
            return;
        }
        match t {
            Tool::EditClip => {}
            Tool::Effects => if ci.is_some() { self.open_sheet(Sheet::Effects) } else { need(self) },
            Tool::Ai => if ci.is_some() { self.open_sheet(Sheet::Ai) } else { need(self) },
            Tool::Text | Tool::EditText => {
                if self.p.clips.is_empty() { return; }
                self.snap();
                let start = self.t.min((self.p.duration() - 0.5).max(0.0));
                let mut o = project::Overlay::text(start);
                if let project::OKind::Text(t) = &mut o.kind { t.text.clear(); }
                o.dur = o.dur.min((self.p.duration() - start).max(0.5));
                self.p.overlays.push(o);
                self.osel = Some(self.p.overlays.len() - 1);
                self.open_sheet(Sheet::Text);
                self.typing = true;
            }
            Tool::Sticker => self.open_sheet(Sheet::Sticker),
            Tool::Canvas => self.open_sheet(Sheet::Canvas),
            Tool::Music => { if self.music_list.is_none() { self.out.push(Out::ListMusic); } self.open_sheet(Sheet::Music); }
            Tool::Preset => self.out.push(Out::SavePreset),
            Tool::Model => { self.out.push(Out::Toast(crate::i18n::tr("Pilih file .glb").into())); self.out.push(Out::Import); }
            Tool::Camera => { self.sheet = Some(Sheet::Key); self.sheet_open.target = 1.0; self.playing = false; self.cam_mode = true; }
            Tool::Slot => match ci {
                Some(i) => {
                    self.snap();
                    let c = &mut self.p.clips[i];
                    c.slot = !c.slot;
                    self.out.push(Out::Toast(if c.slot { "Jadi slot template — orang lain mengganti klip ini dengan fotonya".into() } else { "Slot dilepas".into() }));
                }
                None => need(self),
            },
            Tool::Add => self.out.push(Out::AddMedia),
            Tool::Ratio => self.open_sheet(Sheet::Ratio),
            Tool::Split => match ci {
                Some(i) => {
                    let lt = self.t - self.p.start_of(i);
                    let before = self.p.clone();
                    if self.p.split(i, lt) { self.undo.push(before); self.redo.clear(); self.dirty = true; self.sel = Some(i + 1); }
                    else { self.out.push(Out::Toast("Geser playhead ke tengah klip".into())); }
                }
                None => need(self),
            },
            Tool::Delete => match ci {
                Some(i) if self.p.clips.len() > 1 => { self.snap(); self.p.clips.remove(i); self.sel = None; self.clamp_t(); }
                Some(_) => self.out.push(Out::Toast("Proyek perlu minimal satu klip".into())),
                None => need(self),
            },
            Tool::Copy => match ci {
                Some(i) => { self.snap(); let c = self.p.clips[i].clone(); self.p.clips.insert(i + 1, c); self.sel = Some(i + 1); }
                None => need(self),
            },
            Tool::Speed => if ci.is_some() { self.open_sheet(Sheet::Speed) } else { need(self) },
            Tool::Anim => if ci.is_some() { self.open_sheet(Sheet::Anim) } else { need(self) },
            Tool::Crop => if ci.is_some() { self.open_sheet(Sheet::Crop) } else { need(self) },
            Tool::Mute => match ci {
                Some(i) if self.p.clips[i].item.video => {
                    self.snap();
                    let c = &mut self.p.clips[i];
                    c.mute = !c.mute;
                    self.dirty = true;
                    self.out.push(Out::Toast(if c.mute { "Suara klip dimatikan" } else { "Suara klip dinyalakan" }.into()));
                }
                Some(_) => self.out.push(Out::Toast("Foto tidak punya suara".into())),
                None => need(self),
            },
            Tool::Filter => if ci.is_some() { self.open_sheet(Sheet::Filter) } else { need(self) },
            Tool::Key => if ci.is_some() { self.open_sheet(Sheet::Key) } else { need(self) },
            Tool::Fade => match ci {
                Some(i) => {
                    self.snap();
                    let c = &mut self.p.clips[i];
                    let on = !(c.fade_in && c.fade_out);
                    c.fade_in = on;
                    c.fade_out = on;
                }
                None => need(self),
            },
            Tool::Reset => match ci {
                Some(i) => { self.snap(); let c = &mut self.p.clips[i]; c.keys.clear(); c.anim = Anim::None; c.filter = Filter::default(); c.fx.clear(); c.ai = project::Ai { face_amt: 0.6, ..Default::default() }; }
                None => need(self),
            },
        }
    }

    fn ai_job(&mut self, ci: usize, job: crate::media::AiJob, then: Act) {
        let c = &self.p.clips[ci];
        self.ai_wait = Some((c.item.id, then));
        self.out.push(Out::Ai(c.item.clone(), job, c.src_in, c.src_out));
        self.out.push(Out::Toast("AI sedang bekerja di HP…".into()));
    }

    /// Result of an on-device AI job.
    pub fn on_ai(&mut self, id: i64, out: crate::media::AiOut) {
        let then = self.ai_wait.take().filter(|w| w.0 == id).map(|w| w.1);
        self.snap();
        match out {
            crate::media::AiOut::Faces(f) => {
                let found = f.iter().any(|q| q.1[2] > 0.0);
                for c in self.p.clips.iter_mut().filter(|c| c.item.id == id) { c.ai.faces = f.clone(); }
                if !found { self.out.push(Out::Toast("Tidak ada wajah terdeteksi".into())); return; }
                if let (Some(a @ (Act::AiReframe | Act::AiZoom)), Some(ci)) = (then, self.p.clips.iter().position(|c| c.item.id == id)) { self.face_keys(ci, a == Act::AiZoom); }
                else { self.out.push(Out::Toast("Wajah dilacak".into())); }
            }
            crate::media::AiOut::Enhance(f) => {
                if let Some(c) = self.p.clips.iter_mut().find(|c| c.item.id == id) { c.filter = f; }
                self.out.push(Out::Toast("Warna diperbaiki otomatis".into()));
            }
            crate::media::AiOut::Scenes(cuts) => {
                let Some(ci) = self.p.clips.iter().position(|c| c.item.id == id) else { return };
                let (src_in, speed) = (self.p.clips[ci].src_in, self.p.clips[ci].speed);
                let mut n = 0;
                // Split from the last cut backwards so earlier positions stay valid.
                for st in cuts.iter().rev() { if self.p.split(ci, (st - src_in) / speed) { n += 1; } }
                self.out.push(Out::Toast(if n > 0 { format!("Dipisah jadi {} klip", n + 1) } else { "Tidak ada pergantian adegan".into() }));
            }
        }
    }

    /// Keyframes from the tracked face: `zoom` slowly pushes in on it, otherwise the frame fills the
    /// stage and pans to keep the face centred (auto reframe).
    fn face_keys(&mut self, ci: usize, zoom: bool) {
        let aspect = self.p.aspect();
        let c = &mut self.p.clips[ci];
        let (iw, ih) = c.size();
        let (sw, sh) = (aspect, 1.0f32);
        let k = (sw / iw).min(sh / ih);
        let cover = (sw / iw).max(sh / ih) / k;
        let at = |c: &project::Clip, lt: f64| c.face_at(c.src_time(lt) as f32);
        let key = |lt: f64, scale: f32, f: [f32; 4]| {
            let (fw, fh) = (iw * k * scale, ih * k * scale);
            let mx = ((fw - sw) / 2.0).max(0.0) / sw;
            let my = ((fh - sh) / 2.0).max(0.0) / sh;
            Key { t: lt, x: (-(f[0] - 0.5) * fw / sw).clamp(-mx, mx), y: (-(f[1] - 0.5) * fh / sh).clamp(-my, my), scale, rot: 0.0, op: 1.0, ease: 3, bz: project::BZ0, wig: [0.0, 0.0, 2.0], cyc: [0.0, 0.0], d3: [0.0, 0.0, 0.0] }
        };
        let face_on = c.ai.face;
        c.ai.face = 1; // face_at needs it on; restored below
        c.keys.clear();
        let d = c.dur();
        if zoom {
            let end = d.min(3.0);
            c.keys.push(Key { t: 0.0, x: 0.0, y: 0.0, scale: 1.0, rot: 0.0, op: 1.0, ease: 3, bz: project::BZ0, wig: [0.0, 0.0, 2.0], cyc: [0.0, 0.0], d3: [0.0, 0.0, 0.0] });
            if let Some(f) = at(c, end) { c.keys.push(key(end, cover.max(1.0) * 1.6, f)); }
        } else {
            let mut t = 0.0;
            while t <= d + 1e-6 && c.keys.len() < 400 {
                if let Some(f) = at(c, t) { c.keys.push(key(t, cover, f)); }
                t += 0.5;
            }
        }
        c.ai.face = face_on;
        if c.keys.is_empty() { self.out.push(Out::Toast("Tidak ada wajah terdeteksi".into())); }
        else { self.out.push(Out::Toast(if zoom { "Zoom ke wajah dipasang".into() } else { "Reframe otomatis dipasang".into() })); self.playing = true; self.t = self.p.start_of(ci); }
    }

    // ----- keyboard (text layers) -----
    pub fn type_text(&mut self, s: &str) {
        if let Some(t) = self.tgt_text() {
            for ch in s.chars().filter(|c| !c.is_control()) { if t.text.chars().count() < 200 { t.text.push(ch); } }
            self.dirty = true;
        }
    }
    pub fn type_back(&mut self) { if let Some(t) = self.tgt_text() { t.text.pop(); self.dirty = true; } }
    /// Android back inside the editor: closes the keyboard, then a sheet, then the selection. False when nothing was open.
    pub fn back(&mut self) -> bool {
        if self.export.running { return true; }
        if self.typing { self.type_done(); return true; }
        if self.sheet.is_some() && self.sheet_open.target > 0.0 { self.sheet_open.target = 0.0; return true; }
        if self.sel.is_some() || self.osel.is_some() { self.sel = None; self.osel = None; return true; }
        false
    }

    pub fn type_done(&mut self) {
        self.typing = false;
        if let Some(o) = self.sel_ov() {
            if matches!(&self.p.overlays[o].kind, project::OKind::Text(t) if t.text.trim().is_empty()) { self.p.overlays.remove(o); self.osel = None; self.sheet_open.target = 0.0; }
        }
    }

    fn ov_span(&self, i: usize) -> (f32, f32) {
        let cx = self.tl.x + self.tl.w / 2.0;
        let o = &self.p.overlays[i];
        (cx + ((o.start - self.t) as f32) * self.pps, o.dur as f32 * self.pps)
    }

    pub fn add_items(&mut self, items: Vec<Item>) {
        self.snap();
        let at = self.sel_clip().map(|i| i + 1).unwrap_or(self.p.clips.len());
        for (k, it) in items.into_iter().enumerate() { self.p.clips.insert(at + k, project::Clip::new(it)); }
        self.t = self.p.start_of(at);
    }

    // ----- drawing -----

    /// Timeline rows for text/sticker layers and for audio, like CapCut: a layer that overlaps one
    /// already in a row goes to the row below. Returns (row per overlay, overlay rows, row per audio, audio rows).
    fn lanes(&self) -> (Vec<usize>, usize, Vec<usize>, usize) {
        let total = self.p.duration();
        let (o, on) = pack_rows(self.p.overlays.iter().map(|o| (o.start, o.end())));
        let (a, an) = pack_rows(self.p.audios.iter().map(|m| (m.start, m.start + m.len(total))));
        (o, on, a, an)
    }

    fn clip_span(&self, i: usize) -> (f32, f32) {
        let cx = self.tl.x + self.tl.w / 2.0;
        (cx + ((self.p.start_of(i) - self.t) as f32) * self.pps, self.p.clips[i].dur() as f32 * self.pps)
    }

    pub fn build(&mut self, d: &mut Draw, th: &mut Thumbs, tx: &Sender<Req>, w: f32, h: f32, top: f32, bottom: f32) {
        self.hits.clear();
        self.sliders.clear();
        self.scale = d.s;
        let white = rgba(0xFFFFFF, 1.0);
        // Landscape tablets (many are only 720-900 dp wide) get the side panel.
        // Tablets in either orientation; phones stay under 720 dp wide even in landscape.
        let tablet = w >= 720.0 && (w > h || w.min(h) >= 600.0);
        let panel_w = if tablet { 340.0 } else { 0.0 };
        let tools_h = if tablet { 0.0 } else { 78.0 };
        // shortcut: the timeline grows by up to 4 extra rows; more rows than that are cut off, add vertical scrolling if people stack that many.
        let (_, on, _, an) = self.lanes();
        let tl_h = 164.0 + ((on.max(1) + an.max(1)).saturating_sub(2).min(4)) as f32 * 30.0;
        let ctl_h = 48.0;
        let head = top + 58.0;
        let bottom_y = h - bottom - tools_h - 8.0;
        self.tl = Rect::new(0.0, bottom_y - tl_h, w - panel_w, tl_h);
        // Phones: an open sheet pushes the preview up (CapCut style) instead of covering it.
        let open = if tablet || self.sheet.is_none() { 0.0 } else { self.sheet_open.x.clamp(0.0, 1.0) };
        // The keyframe sheet holds the graph editor, so it gets more room.
        let sheet_h = if matches!(self.sheet, Some(Sheet::Key | Sheet::Font)) { (h * 0.76).clamp(300.0, 720.0) } else if matches!(self.sheet, Some(Sheet::Crop | Sheet::Effects | Sheet::FxEdit | Sheet::Anim)) { (h * 0.6).clamp(300.0, 580.0) } else { (h * 0.44).clamp(300.0, 400.0) };
        let sheet_top = h - bottom - 8.0 - sheet_h;
        let area_bottom = (self.tl.y - ctl_h - 4.0) * (1.0 - open) + (sheet_top - 10.0) * open;
        let area = Rect::new(16.0, head, w - panel_w - 32.0, area_bottom - head);
        let a = self.p.aspect();
        let sw = area.w.min(area.h * a);
        let sh = sw / a;
        self.stage = Rect::new(area.x + (area.w - sw) / 2.0, area.y + (area.h - sh) / 2.0, sw, sh);
        self.tools = if tablet { Rect::new(w - panel_w, head, panel_w - 16.0, h - head - bottom - 16.0) } else { Rect::new(0.0, h - bottom - tools_h, w, tools_h) };
        self.sheet_r = if tablet { self.tools } else { Rect::new(8.0, sheet_top, w - 16.0, sheet_h) };

        // Stage.
        let s = self.stage;
        d.rect(Layer::Scene, s.x, s.y, s.w, s.h, 0.0, rgba(0x000000, 1.0));
        d.f.comp = self.comp_job();
        if d.f.comp.is_some() { d.pic(Layer::Scene, s.x, s.y, s.w, s.h, 0.0, [0.0, 0.0, 1.0, 1.0], 5.0, [0.0, 0.0, 0.0, 1.0], [0.0; 4]); }
        // Everything outside the stage is painted over, so zoomed clips never spill onto the controls.
        // The preview sits in a black band like CapCut; the app background frames it.
        let black = rgba(0x000000, 1.0);
        d.rect(Layer::Scene, 0.0, 0.0, w, s.y, 0.0, black);
        d.rect(Layer::Scene, 0.0, s.y + s.h, w, h - s.y - s.h, 0.0, black);
        d.rect(Layer::Scene, 0.0, s.y, s.x, s.h, 0.0, black);
        d.rect(Layer::Scene, s.x + s.w, s.y, w - s.x - s.w, s.h, 0.0, black);
        d.rect(Layer::Scene, 0.0, 0.0, w, head - 6.0, 0.0, rgba(BG, 1.0));
        let band_end = (area.y + area.h + 6.0).max(s.y + s.h + 6.0);
        d.rect(Layer::Scene, 0.0, band_end, w, h - band_end, 0.0, rgba(BG, 1.0));
        if let Some(ci) = self.sel_clip() {
            if let Some((cj, lt)) = self.p.at(self.t) {
                if cj == ci {
                    let (iw, ih) = self.p.clips[ci].size();
                    let xf = project::transform(&self.p.clips[ci], lt, self.p.aspect());
                    if xf.rot.abs() < 0.02 {
                        let (cx, cy, fw, fh) = project::place(iw as f32, ih as f32, s.w, s.h, &xf);
                        let (x0, y0) = ((s.x + cx - fw / 2.0).max(s.x), (s.y + cy - fh / 2.0).max(s.y));
                        let (x1, y1) = ((s.x + cx + fw / 2.0).min(s.x + s.w), (s.y + cy + fh / 2.0).min(s.y + s.h));
                        if x1 > x0 && y1 > y0 { d.ring(Layer::Scene, x0, y0, x1 - x0, y1 - y0, 0.0, 1.5, rgba(LIME, 0.9)); }
                    }
                }
            }
        }

        // Top bar.
        d.glass(16.0, top + 8.0, 42.0, 42.0, 21.0, GlassStyle::bar());
        d.icon(Layer::Over, "chevron-left", 27.0, top + 19.0, 20.0, white);
        self.hits.push((Rect::new(10.0, top + 2.0, 56.0, 56.0), Act::Back));
        let rl = RATIOS.iter().find(|r| r.0 == self.p.ratio).map(|r| r.1).unwrap_or("Asli");
        let label = crate::i18n::tr(rl).to_string();
        let rw = d.measure(13.0, FontW::Bold, &label) + 44.0;
        let rx = (w - panel_w) / 2.0 - rw / 2.0;
        d.glass(rx, top + 11.0, rw, 36.0, 18.0, GlassStyle::bar());
        d.icon(Layer::Over, "proportions", rx + 12.0, top + 20.0, 18.0, white);
        d.text(Layer::Over, rx + 34.0, top + 20.0, 13.0, FontW::Bold, white, &label);
        self.hits.push((Rect::new(rx, top + 6.0, rw, 46.0), Act::Tool(Tool::Ratio)));
        let ew = 104.0;
        let ex = w - 16.0 - ew;
        let k = if self.pressed == Some(Act::Export) { 0.96 } else { 1.0 };
        d.shadow(Layer::Over, ex, top + 14.0, ew, 38.0, 19.0, 10.0, rgba(LIME, 0.25));
        d.rect(Layer::Over, ex + ew * (1.0 - k) / 2.0, top + 10.0, ew * k, 38.0, 19.0, rgba(LIME, 1.0));
        d.icon(Layer::Over, "upload", ex + 14.0, top + 19.0, 18.0, rgba(INK, 1.0));
        d.text(Layer::Over, ex + 38.0, top + 20.0, 14.0, FontW::Black, rgba(INK, 1.0), "Ekspor");
        self.hits.push((Rect::new(ex, top + 4.0, ew, 50.0), Act::Export));

        if open > 0.02 {
            self.timeline_hits_off();
            self.sheet_ui(d, th, tablet);
            if self.typing { self.typing_bar(d, w, h); }
            if self.export.running { self.export_overlay(d, w, h); }
            return;
        }
        // Controls row.
        let cy = self.tl.y - ctl_h;
        let total = self.p.duration();
        let time = format!("{} / {}", fmt_time(self.t), fmt_time(total));
        d.text(Layer::Over, 18.0, cy + 15.0, 13.0, FontW::Bold, white, &time);
        let pcx = (w - panel_w) / 2.0;
        let pk = if self.pressed == Some(Act::Play) { 1.08 } else { 1.0 };
        d.glass(pcx - 22.0 * pk, cy + 24.0 - 22.0 * pk, 44.0 * pk, 44.0 * pk, 22.0 * pk, GlassStyle::bar());
        d.icon(Layer::Over, if self.playing { "pause" } else { "play" }, pcx - 10.0, cy + 14.0, 20.0, white);
        self.hits.push((Rect::new(pcx - 28.0, cy - 2.0, 56.0, 52.0), Act::Play));
        // CapCut: keyframe diamond beside play while a clip or layer is selected; lime when on a keyframe.
        if self.tgt_keys().is_some() {
            let on = self.key_here().is_some();
            let kx = pcx + 40.0;
            if on { d.rect(Layer::Over, kx, cy + 8.0, 32.0, 32.0, 16.0, rgba(LIME, 0.2)); }
            d.icon(Layer::Over, "diamond", kx + 6.0, cy + 14.0, 20.0, if on { rgba(LIME, 1.0) } else { white });
            self.hits.push((Rect::new(kx - 4.0, cy, 40.0, 48.0), Act::KeyToggle));
        }
        for (i, (ic, act, on)) in [("redo-2", Act::Redo, !self.redo.is_empty()), ("undo-2", Act::Undo, !self.undo.is_empty())].iter().enumerate() {
            let bx = w - panel_w - 16.0 - 40.0 - i as f32 * 46.0;
            d.icon(Layer::Over, ic, bx + 9.0, cy + 13.0, 22.0, rgba(0xFFFFFF, if *on { 0.95 } else { 0.3 }));
            if *on { self.hits.push((Rect::new(bx, cy, 40.0, 48.0), *act)); }
        }

        self.timeline(d, th, tx);
        if tablet { self.panel(d); } else { self.tool_row(d, w); }
        self.sheet_ui(d, th, tablet);
        if self.typing { self.typing_bar(d, w, h); }
        if self.export.running { self.export_overlay(d, w, h); }
    }

    /// While a phone sheet is open the timeline and tools sit behind it and take no taps.
    fn timeline_hits_off(&mut self) { self.tl = Rect::default(); self.tools = Rect::default(); }

    fn timeline(&mut self, d: &mut Draw, th: &mut Thumbs, tx: &Sender<Req>) {
        let r = self.tl;
        let cx = r.x + r.w / 2.0;
        let white = rgba(0xFFFFFF, 1.0);
        // Ruler.
        let step = [0.5f32, 1.0, 2.0, 5.0, 10.0, 30.0].into_iter().find(|s| s * self.pps >= 56.0).unwrap_or(60.0);
        let t0 = ((self.t as f32 - cx / self.pps) / step).floor() * step;
        let mut tt = t0.max(0.0);
        while tt <= self.t as f32 + (r.w - cx) / self.pps + step {
            let x = cx + (tt - self.t as f32) * self.pps;
            if tt <= self.p.duration() as f32 + 0.001 {
                d.rect(Layer::Scene, x, r.y + 18.0, 1.0, 6.0, 0.0, rgba(0xFFFFFF, 0.35));
                let lbl = if step < 1.0 { format!("{:.1}s", tt) } else { fmt_time(tt as f64) };
                d.text_center(Layer::Scene, x, r.y + 2.0, 10.0, FontW::Medium, rgba(MUTED, 1.0), &lbl);
            }
            tt += step;
        }
        // Clips.
        let sy = r.y + 34.0;
        let shh = 56.0;
        let n = self.p.clips.len();
        for i in 0..n {
            let (x, cw) = self.clip_span(i);
            if x > r.x + r.w || x + cw < r.x { continue; }
            let c = self.p.clips[i].clone();
            let tile = (shh * c.item.w as f32 / c.item.h.max(1) as f32).clamp(36.0, 90.0);
            let tex = th.get(&c.item, tx);
            let mut tx0 = x;
            while tx0 < x + cw - 0.5 {
                let tw = tile.min(x + cw - tx0);
                if tx0 + tw >= r.x && tx0 <= r.x + r.w {
                    match tex {
                        Some(t) => {
                            let full = cover(t.0, t.1, t.2, tile, shh);
                            let uv = [full[0], full[1], full[0] + (full[2] - full[0]) * tw / tile, full[3]];
                            d.pic(Layer::Scene, tx0, sy, tw, shh, 0.0, uv, 4.0, [0.0, 0.0, 0.0, 1.0], [0.0; 4]);
                        }
                        None => d.rect(Layer::Scene, tx0, sy, tw, shh, 0.0, rgba(0x2A2A31, 1.0)),
                    }
                }
                tx0 += tile;
            }
            // Clip edges: small gap so neighbours read as separate clips.
            d.rect(Layer::Scene, x + cw - 1.0, sy, 2.0, shh, 0.0, rgba(BG, 1.0));
            let label = if c.item.video {
                if (c.speed - 1.0).abs() > 1e-3 { format!("{:.1}s · {}x", c.dur(), (c.speed * 100.0).round() / 100.0) } else { format!("{:.1}s", c.dur()) }
            } else { format!("{:.1}s", c.dur()) };
            let lw = d.measure(10.0, FontW::Bold, &label) + 10.0;
            if lw + 8.0 < cw {
                d.rect(Layer::Scene, x + 4.0, sy + shh - 19.0, lw, 15.0, 7.5, rgba(0x000000, 0.55));
                d.text(Layer::Scene, x + 9.0, sy + shh - 18.0, 10.0, FontW::Bold, white, &label);
            }
            if c.anim != Anim::None || c.filter != Filter::default() {
                d.icon(Layer::Scene, "sparkles", x + cw - 18.0, sy + 4.0, 13.0, rgba(LIME, 1.0));
            }
            if c.mute && cw > 30.0 {
                d.rect(Layer::Scene, x + 4.0, sy + 4.0, 19.0, 17.0, 6.0, rgba(0x000000, 0.6));
                d.icon(Layer::Scene, "volume-x", x + 6.5, sy + 5.5, 14.0, white);
            }
            if self.sel == Some(i) {
                d.ring(Layer::Scene, x - 1.0, sy - 1.0, cw + 2.0, shh + 2.0, 6.0, 2.5, rgba(LIME, 1.0));
                for hx in [x - 10.0, x + cw - 2.0] {
                    d.rect(Layer::Scene, hx, sy - 1.0, 12.0, shh + 2.0, 4.0, rgba(LIME, 1.0));
                    d.rect(Layer::Scene, hx + 5.0, sy + shh / 2.0 - 8.0, 2.0, 16.0, 1.0, rgba(INK, 1.0));
                }
            }
            // Keyframes stay visible on every clip (Alight Motion), bright on the selected one.
            for k in &c.keys {
                let kx = x + k.t as f32 * self.pps;
                d.icon(Layer::Scene, "diamond", kx - 7.0, sy - 16.0, 14.0, rgba(LIME, if self.sel == Some(i) { 1.0 } else { 0.5 }));
            }
            self.hits.push((Rect::new(x, sy, cw, shh), Act::Clip(i)));
            if i + 1 < n {
                let on = c.fade_out && self.p.clips[i + 1].fade_in;
                let bx = x + cw;
                d.rect(Layer::Scene, bx - 11.0, sy + shh / 2.0 - 11.0, 22.0, 22.0, 6.0, if on { rgba(LIME, 1.0) } else { rgba(0xFFFFFF, 0.92) });
                d.icon(Layer::Scene, "blend", bx - 7.0, sy + shh / 2.0 - 7.0, 14.0, rgba(INK, 1.0));
                self.hits.push((Rect::new(bx - 16.0, sy + shh / 2.0 - 16.0, 32.0, 32.0), Act::Fade(i)));
            }
        }
        // Text and sticker layers, under the clips.
        let oy = sy + shh + 10.0;
        let (olane, on, alane, _) = self.lanes();
        let ay = oy + on.max(1) as f32 * 30.0 + 2.0;
        let mut order: Vec<usize> = (0..self.p.overlays.len()).collect();
        if let Some(o) = self.sel_ov() { order.retain(|&i| i != o); order.push(o); }
        for i in order {
            let (ox, ow) = self.ov_span(i);
            if ox > r.x + r.w || ox + ow < r.x { continue; }
            let (col, label) = match &self.p.overlays[i].kind {
                project::OKind::Text(t) => (0x4D9BFF, if t.text.is_empty() { "Teks".to_string() } else { t.text.chars().take(24).collect() }),
                project::OKind::Sticker(_) => (0xAF52DE, crate::i18n::tr("Stiker").to_string()),
                project::OKind::Model(m) => (0xFF9F45, m.trim_end_matches(".glb").chars().take(24).collect()),
            };
            let oy = oy + olane[i] as f32 * 30.0;
            d.rect(Layer::Scene, ox, oy, ow, 26.0, 7.0, rgba(col, 0.9));
            d.icon(Layer::Scene, if col == 0x4D9BFF { "type" } else { "smile" }, ox + 6.0, oy + 6.0, 14.0, white);
            if ow > 40.0 { d.text(Layer::Scene, ox + 24.0, oy + 6.0, 11.0, FontW::Bold, white, &label); }
            if self.osel == Some(i) {
                d.ring(Layer::Scene, ox - 1.0, oy - 1.0, ow + 2.0, 28.0, 8.0, 2.0, rgba(LIME, 1.0));
                for hx in [ox - 8.0, ox + ow - 2.0] { d.rect(Layer::Scene, hx, oy - 1.0, 10.0, 28.0, 4.0, rgba(LIME, 1.0)); }
            }
            self.hits.push((Rect::new(ox, oy, ow, 26.0), Act::Overlay(i)));
        }
        let total = self.p.duration();
        for (ai, m) in self.p.audios.iter().enumerate() {
            let mx = cx + ((m.start - self.t) as f32) * self.pps;
            let mw = (m.len(total) as f32 * self.pps).max(6.0);
            let on = self.asel == Some(ai);
            let my = ay + alane[ai] as f32 * 30.0;
            d.rect(Layer::Scene, mx, my, mw, 24.0, 7.0, rgba(0x2ED1B0, if on { 0.95 } else { 0.7 }));
            if on { d.ring(Layer::Scene, mx - 1.0, my - 1.0, mw + 2.0, 26.0, 8.0, 2.0, rgba(LIME, 1.0)); }
            d.icon(Layer::Scene, "music", mx + 6.0, my + 5.0, 14.0, rgba(INK, 1.0));
            self.hits.push((Rect::new(mx, my - 2.0, mw, 28.0), Act::Audio(ai)));
        }
        // Add button after the last clip.
        let end = cx + ((self.p.duration() - self.t) as f32) * self.pps + 12.0;
        if end < r.x + r.w {
            d.rect(Layer::Scene, end, sy, shh, shh, 12.0, rgba(0xFFFFFF, 0.92));
            d.icon(Layer::Scene, "plus", end + shh / 2.0 - 12.0, sy + shh / 2.0 - 12.0, 24.0, rgba(INK, 1.0));
            self.hits.push((Rect::new(end, sy, shh, shh), Act::Add));
        }
        // Playhead.
        d.shadow(Layer::Scene, cx - 1.0, r.y + 14.0, 2.0, shh + 34.0, 1.0, 4.0, rgba(0x000000, 0.6));
        d.rect(Layer::Scene, cx - 1.0, r.y + 14.0, 2.0, shh + 34.0, 1.0, white);
        d.rect(Layer::Scene, cx - 5.0, r.y + 12.0, 10.0, 6.0, 3.0, white);
        // Empty lanes under the video, like CapCut: tap to add text or a song.
        let lx = (cx - self.t as f32 * self.pps).max(r.x + 8.0);
        let lanes = [(self.p.overlays.is_empty(), oy, "type", "Tambah teks", Tool::Text), (self.p.audios.is_empty(), ay, "music", "Tambah audio", Tool::Music)];
        for (show, ly, ic, label, tool) in lanes {
            if !show || n == 0 { continue; }
            let label = crate::i18n::tr(label);
            let lw = d.measure(11.0, FontW::Bold, label) + 46.0;
            let a = if self.pressed == Some(Act::Tool(tool)) { 0.14 } else { 0.07 };
            d.rect(Layer::Scene, lx, ly, lw, 26.0, 7.0, rgba(0xFFFFFF, a));
            d.icon(Layer::Scene, "plus", lx + 7.0, ly + 6.0, 14.0, rgba(0xFFFFFF, 0.8));
            d.icon(Layer::Scene, ic, lx + 23.0, ly + 6.0, 14.0, rgba(MUTED, 1.0));
            d.text(Layer::Scene, lx + 41.0, ly + 6.0, 11.0, FontW::Bold, rgba(MUTED, 1.0), label);
            self.hits.push((Rect::new(lx, ly, lw, 26.0), Act::Tool(tool)));
        }
    }

    fn tools(&self) -> Vec<(&'static str, &'static str, Tool)> {
        if let Some(o) = self.sel_ov() {
            let mut v = vec![];
            if matches!(self.p.overlays[o].kind, project::OKind::Text(_)) { v.push(("type", "Edit teks", Tool::EditText)); }
            v.extend([("diamond", "Keyframe", Tool::Key), ("zap", "Animasi", Tool::Anim), ("wand-sparkles", "Efek", Tool::Effects), ("copy", "Duplikat", Tool::Copy), ("trash-2", "Hapus", Tool::Delete)]);
            return v;
        }
        if let Some(ci) = self.sel_clip() {
            let photo = !self.p.clips[ci].item.video;
            vec![
                ("scissors", "Potong", Tool::Split), ("crop", "Pangkas", Tool::Crop), (if self.p.clips[ci].mute { "volume-x" } else { "volume-2" }, if self.p.clips[ci].mute { "Bunyikan" } else { "Bisukan" }, Tool::Mute), ("gauge", if photo { "Durasi" } else { "Kecepatan" }, Tool::Speed), ("zap", "Animasi", Tool::Anim), ("diamond", "Keyframe", Tool::Key),
                ("wand-sparkles", "Efek", Tool::Effects), ("palette", "Filter", Tool::Filter), ("scan-face", "AI", Tool::Ai), ("blend", "Fade", Tool::Fade),
                ("copy", "Duplikat", Tool::Copy), ("layout-template", "Slot", Tool::Slot), ("rotate-cw", "Reset", Tool::Reset), ("trash-2", "Hapus", Tool::Delete),
            ]
        } else {
            vec![
                ("scissors", "Edit", Tool::EditClip), ("music", "Audio", Tool::Music), ("type", "Teks", Tool::Text), ("smile", "Stiker", Tool::Sticker),
                ("wand-sparkles", "Efek", Tool::Effects), ("palette", "Filter", Tool::Filter), ("proportions", "Rasio", Tool::Ratio), ("layers", "Kanvas", Tool::Canvas),
                ("video", "Kamera 3D", Tool::Camera), ("box", "Model 3D", Tool::Model), ("plus", "Tambah", Tool::Add), ("save", "Simpan .preset", Tool::Preset),
            ]
        }
    }

    fn tool_row(&mut self, d: &mut Draw, w: f32) {
        let r = self.tools;
        // CapCut: a flat dock across the full width down to the screen edge, hairline on top.
        d.glass(0.0, r.y - 6.0, w, r.h + 120.0, 24.0, GlassStyle { tint: rgba(0x0E0E12, 0.86), ..GlassStyle::bar() });
        d.rect(Layer::Over, 24.0, r.y - 6.0, w - 48.0, 1.0, 0.0, rgba(0xFFFFFF, 0.08));
        let mode = if self.sel_ov().is_some() { 2 } else if self.sel_clip().is_some() { 1 } else { 0 };
        if mode != self.tools_mode {
            self.tools_mode = mode;
            self.tools_k.x = 0.0;
            self.tools_k.v = 0.0;
            self.tools_k.target = 1.0;
            self.tools_scroll = 0.0;
        }
        let k = self.tools_k.x;
        // CapCut: a selected clip or layer gets its own tool set with a fixed back button on the left.
        let lead = if mode != 0 {
            let a = k.clamp(0.0, 1.0);
            let pa = if self.pressed == Some(Act::Deselect) { 0.6 } else { 1.0 };
            d.rect(Layer::Over, 12.0, r.y + 6.0, 40.0, 40.0, 20.0, rgba(0xFFFFFF, 0.1 * a * pa));
            d.icon(Layer::Over, "chevron-left", 21.0 - (1.0 - a) * 10.0, r.y + 15.0, 22.0, rgba(0xFFFFFF, a * pa));
            d.text_center(Layer::Over, 32.0, r.y + 50.0, 10.0, FontW::Bold, rgba(MUTED, a), crate::i18n::tr(if mode == 1 { "Klip" } else { "Lapisan" }));
            d.rect(Layer::Over, 62.0, r.y + 10.0, 1.0, r.h - 28.0, 0.0, rgba(0xFFFFFF, 0.12 * a));
            self.hits.push((Rect::new(4.0, r.y, 58.0, r.h - 8.0), Act::Deselect));
            58.0
        } else { 0.0 };
        let tools = self.tools();
        let bw = 64.0;
        let content = tools.len() as f32 * bw;
        let max = (content - (w - 32.0 - lead)).max(0.0);
        self.tools_scroll = self.tools_scroll.clamp(0.0, max);
        let x0 = if max == 0.0 { lead + (w - lead - content) / 2.0 } else { 16.0 + lead - self.tools_scroll };
        for (i, (ic, label, t)) in tools.iter().enumerate() {
            let x = x0 + i as f32 * bw;
            if x + bw < 8.0 + lead || x > w - 8.0 { continue; }
            // Staggered entrance: each tool rises a little later than the one before.
            let ki = ((k - i.min(8) as f32 * 0.05) / 0.6).clamp(0.0, 1.0);
            let e = 1.0 - (1.0 - ki) * (1.0 - ki);
            let lift = (1.0 - e) * 14.0;
            let pressed = self.pressed == Some(Act::Tool(*t));
            let a = e * if pressed { 0.55 } else { 1.0 };
            let dip = if pressed { 1.5 } else { 0.0 };
            // Each tool is an icon tile with its name under it; the tool whose sheet is open glows lime.
            let open = self.sheet.is_some() && self.sheet_open.target > 0.5 && self.last_tool == Some(*t);
            let (bg, col) = if open { (rgba(LIME, a), rgba(INK, a)) }
                else if *t == Tool::Delete { (rgba(0xFF6B6B, 0.14 * a), rgba(0xFF6B6B, a)) }
                else { (rgba(0xFFFFFF, if pressed { 0.16 } else { 0.07 } * a), rgba(0xFFFFFF, a)) };
            d.rect(Layer::Over, x + bw / 2.0 - 21.0, r.y + 6.0 + lift + dip, 42.0, 36.0, 12.0, bg);
            d.icon(Layer::Over, ic, x + bw / 2.0 - 10.0, r.y + 14.0 + lift + dip, 20.0, col);
            d.text_center(Layer::Over, x + bw / 2.0, r.y + 48.0 + lift, 10.5, FontW::Bold, rgba(0xFFFFFF, if open { 1.0 } else { 0.72 } * a), label);
            self.hits.push((Rect::new(x, r.y, bw, r.h - 8.0), Act::Tool(*t)));
        }
    }

    /// Tablet: tools as a grid in a glass side panel (sheets open in the same panel).
    fn panel(&mut self, d: &mut Draw) {
        let r = self.tools;
        d.shadow(Layer::Under, r.x, r.y + 6.0, r.w, r.h, 28.0, 16.0, rgba(0x000000, 0.4));
        d.glass(r.x, r.y, r.w, r.h, 28.0, GlassStyle::bar());
        if self.sheet.is_some() && self.sheet_open.x > 0.05 { return; }
        let title = if self.sel_clip().is_some() { "Edit klip" } else { "Alat proyek" };
        d.text(Layer::Over, r.x + 20.0, r.y + 18.0, 18.0, FontW::Black, rgba(0xFFFFFF, 1.0), title);
        let tools = self.tools();
        let cols = 3;
        let cw = (r.w - 40.0) / cols as f32;
        for (i, (ic, label, t)) in tools.iter().enumerate() {
            let (cx, cy) = (r.x + 20.0 + (i % cols) as f32 * cw, r.y + 58.0 + (i / cols) as f32 * 86.0);
            let a = if self.pressed == Some(Act::Tool(*t)) { 0.6 } else { 1.0 };
            d.rect(Layer::Over, cx + 4.0, cy, cw - 8.0, 76.0, 18.0, rgba(0xFFFFFF, 0.07 * a));
            let col = if *t == Tool::Delete { rgba(0xFF6B6B, a) } else { rgba(0xFFFFFF, a) };
            d.icon(Layer::Over, ic, cx + cw / 2.0 - 12.0, cy + 14.0, 24.0, col);
            d.text_center(Layer::Over, cx + cw / 2.0, cy + 46.0, 12.0, FontW::Bold, rgba(0xFFFFFF, 0.85 * a), label);
            self.hits.push((Rect::new(cx + 4.0, cy, cw - 8.0, 76.0), Act::Tool(*t)));
        }
    }

    fn sheet_ui(&mut self, d: &mut Draw, th: &mut Thumbs, tablet: bool) {
        let open = self.sheet_open.x.clamp(0.0, 1.2);
        if open < 0.01 {
            if self.sheet_open.target == 0.0 { self.sheet = None; self.cam_mode = false; }
            return;
        }
        let Some(sheet) = self.sheet else { return };
        let mut r = self.sheet_r;
        let a = open.min(1.0);
        if !tablet { r.y += (1.0 - open.min(1.0)) * (r.h + 40.0); }
        if !tablet {
            d.shadow(Layer::Under, r.x, r.y + 8.0, r.w, r.h, 28.0, 20.0, rgba(0x000000, 0.5 * a));
            d.glass(r.x, r.y, r.w, r.h, 28.0, GlassStyle { tint: rgba(0x16161B, 0.78), opacity: a, ..GlassStyle::bar() });
        }
        self.sheet_r = r;
        let white = rgba(0xFFFFFF, a);
        let fe = self.fx_edit;
        let fx_name = self.tgt_fx().and_then(|l| l.get(fe).map(|f| f.spec().name)).unwrap_or("Efek");
        let title = match sheet {
            Sheet::Speed => "Kecepatan", Sheet::Anim => "Animasi", Sheet::Filter => "Filter", Sheet::Ratio => "Rasio", Sheet::Export => "Ekspor",
            Sheet::Effects => "Efek", Sheet::FxEdit => fx_name, Sheet::Text => "Teks", Sheet::Sticker => "Stiker", Sheet::Ai => "AI di HP", Sheet::Canvas => "Kanvas", Sheet::Music => "Musik", Sheet::Key => if self.cam_mode { "Kamera 3D" } else { "Keyframe" }, Sheet::Crop => "Pangkas", Sheet::Font => "Font",
        };
        let title = crate::i18n::tr(title);
        let photo = self.sel_clip().map(|i| !self.p.clips[i].item.video).unwrap_or(false);
        let title = if sheet == Sheet::Speed && photo { "Durasi" } else { title };
        d.text(Layer::Over, r.x + 20.0, r.y + 18.0, 18.0, FontW::Black, white, title);
        d.rect(Layer::Over, r.x + r.w - 54.0, r.y + 12.0, 38.0, 38.0, 19.0, rgba(0xFFFFFF, 0.12 * a));
        d.icon(Layer::Over, "check", r.x + r.w - 45.0, r.y + 21.0, 20.0, rgba(LIME, a));
        self.hits.push((Rect::new(r.x + r.w - 60.0, r.y + 6.0, 54.0, 50.0), Act::CloseSheet));
        let (x0, mut y) = (r.x + 20.0, r.y + 66.0);
        let iw = r.w - 40.0;
        let chips = |d: &mut Draw, hits: &mut Vec<(Rect, Act)>, y: f32, items: Vec<(String, bool, Act)>| -> f32 {
            let (mut cx, mut cy) = (x0, y);
            for (l, on, act) in items {
                let cw = d.measure(13.0, FontW::Bold, &l) + 26.0;
                if cx + cw > x0 + iw { cx = x0; cy += 44.0; }
                chip(d, cx, cy, &l, on, a);
                hits.push((Rect::new(cx, cy - 4.0, cw, 42.0), act));
                cx += cw + 8.0;
            }
            cy + 44.0
        };
        let ci = self.sel_clip();
        match sheet {
            Sheet::Speed => if let Some(i) = ci {
                let c = self.p.clips[i].clone();
                if photo {
                    let sr = Rect::new(x0, y, iw, 40.0);
                    slider(d, sr, "Lama tampil", &format!("{:.1}s", c.photo_dur), c.photo_dur as f32, 0.5, 10.0, None, a);
                    self.sliders.push((Rect::new(sr.x, sr.y + 10.0, sr.w, 36.0), SliderId::Dur));
                    y += 64.0;
                    let items = [1.0f32, 2.0, 3.0, 5.0].iter().map(|v| (format!("{v}s"), (c.photo_dur as f32 - v).abs() < 0.01, Act::Dur(*v))).collect();
                    chips(d, &mut self.hits, y, items);
                } else {
                    let sr = Rect::new(x0, y, iw, 40.0);
                    slider(d, sr, "Kecepatan", &format!("{:.2}x", c.speed), (c.speed as f32).log2(), -2.0, 2.0, Some(0.0), a);
                    self.sliders.push((Rect::new(sr.x, sr.y + 10.0, sr.w, 36.0), SliderId::Speed));
                    y += 64.0;
                    let items = [0.5f32, 1.0, 1.5, 2.0, 3.0].iter().map(|v| (format!("{v}x"), (c.speed as f32 - v).abs() < 0.01, Act::Speed(*v))).collect();
                    y = chips(d, &mut self.hits, y, items);
                    d.text(Layer::Over, x0, y + 4.0, 11.5, FontW::Medium, rgba(MUTED, a), "Suara hanya ikut diekspor pada kecepatan 1x.");
                }
            },
            Sheet::Anim if self.sel_ov().is_some() => {
                let o = self.sel_ov().unwrap_or(0);
                let (ta, tad) = (self.p.overlays[o].ta, self.p.overlays[o].tad);
                let tab = self.ta_tab.min(2);
                let tabs = ["Masuk", "Keluar", "Loop"].iter().enumerate().map(|(k, l)| (crate::i18n::tr(l).to_string(), k as u8 == tab, Act::TaTab(k as u8))).collect();
                y = chips(d, &mut self.hits, y, tabs);
                if tab < 2 {
                    let cur = tad[tab as usize];
                    let items = [0.3f32, 0.5, 0.8, 1.2, 2.0].iter().map(|v| (format!("{v}s"), (cur - v).abs() < 0.01, Act::TaDur(*v))).collect();
                    y = chips(d, &mut self.hits, y, items);
                }
                let looped = tab == 2;
                let fams: &[(&str, u8)] = if looped { &crate::tanim::LOOPS } else { &crate::tanim::FAMS };
                let mut tiles: Vec<(String, u16)> = vec![(crate::i18n::tr("Tanpa").to_string(), 0)];
                for (i, (f, v)) in crate::tanim::list(fams).into_iter().enumerate() {
                    let vl = crate::tanim::variant(looped, f, v);
                    let nm = crate::i18n::tr(fams[f as usize].0);
                    tiles.push((if vl.is_empty() { nm.to_string() } else { format!("{nm} {vl}") }, i as u16 + 1));
                }
                let cur = ta[tab as usize];
                let cols = ((iw + 8.0) / 150.0).floor().clamp(2.0, 6.0) as usize;
                let cw = (iw - 8.0 * (cols - 1) as f32) / cols as f32;
                let rows = (((r.y + r.h - 8.0 - 46.0 - y) / 44.0).floor() as usize).max(1);
                let per = rows * cols;
                let pages = (tiles.len() + per - 1) / per;
                let page = self.ta_page.min(pages - 1);
                for (k, (name, id)) in tiles.iter().skip(page * per).take(per).enumerate() {
                    let (cx, cy) = (x0 + (k % cols) as f32 * (cw + 8.0), y + (k / cols) as f32 * 44.0);
                    let on = *id == cur;
                    d.rect(Layer::Over, cx, cy, cw, 38.0, 12.0, if on { rgba(LIME, 0.22 * a) } else { rgba(0xFFFFFF, 0.07 * a) });
                    let nm: String = name.chars().take(18).collect();
                    d.text(Layer::Over, cx + 12.0, cy + 11.0, 13.0, FontW::Bold, if on { rgba(LIME, a) } else { white }, &nm);
                    self.hits.push((Rect::new(cx, cy, cw, 38.0), Act::TaPick(*id)));
                }
                if pages > 1 {
                    let py = y + rows as f32 * 44.0 + 4.0;
                    let label = format!("{} / {}", page + 1, pages);
                    let lw = d.measure(13.0, FontW::Bold, &label);
                    let cx = x0 + iw / 2.0;
                    d.text(Layer::Over, cx - lw / 2.0, py + 11.0, 13.0, FontW::Bold, rgba(MUTED, a), &label);
                    if page > 0 { chip(d, cx - lw / 2.0 - 60.0, py, "‹", false, a); self.hits.push((Rect::new(cx - lw / 2.0 - 64.0, py - 4.0, 52.0, 42.0), Act::TaPage(-1))); }
                    if page + 1 < pages { chip(d, cx + lw / 2.0 + 16.0, py, "›", false, a); self.hits.push((Rect::new(cx + lw / 2.0 + 12.0, py - 4.0, 52.0, 42.0), Act::TaPage(1))); }
                }
            }
            Sheet::Anim => if let Some(i) = ci {
                let cur = self.p.clips[i].anim;
                let items = ANIMS.iter().enumerate().map(|(k, (an, l))| (crate::i18n::tr(l).to_string(), *an == cur, Act::Anim(k))).collect();
                chips(d, &mut self.hits, y, items);
            },
            Sheet::Filter => if let Some(i) = ci {
                let f = self.p.clips[i].filter;
                let items = FILTERS.iter().enumerate().map(|(k, (l, pf))| (crate::i18n::tr(l).to_string(), *pf == f, Act::Filter(k))).collect();
                y = chips(d, &mut self.hits, y, items);
                let rows: [(&str, f32, f32, f32, Option<f32>, SliderId); 5] = [
                    ("Kecerahan", f.bright, -0.5, 0.5, Some(0.0), SliderId::Bright), ("Kontras", f.contrast, -0.8, 0.8, Some(0.0), SliderId::Contrast),
                    ("Saturasi", f.sat, -1.0, 1.0, Some(0.0), SliderId::Sat), ("Hangat", f.warm, -1.0, 1.0, Some(0.0), SliderId::Warm), ("Vinyet", f.vig, 0.0, 1.0, None, SliderId::Vig),
                ];
                let avail = r.y + r.h - y - 8.0;
                let rh = (avail / rows.len() as f32).min(52.0);
                for (k, (l, v, lo, hi, mid, id)) in rows.iter().enumerate() {
                    let sr = Rect::new(x0, y + k as f32 * rh, iw, rh);
                    if rh < 40.0 && k >= 3 && !tablet { break; }
                    slider(d, sr, l, &format!("{:+.0}", v * 100.0), *v, *lo, *hi, *mid, a);
                    self.sliders.push((Rect::new(sr.x, sr.y + 12.0, sr.w, 32.0), *id));
                }
            },
            Sheet::Ratio => {
                let items = RATIOS.iter().enumerate().map(|(k, (ra, l))| (crate::i18n::tr(l).to_string(), *ra == self.p.ratio, Act::Ratio(k))).collect();
                chips(d, &mut self.hits, y, items);
            }
            Sheet::Export => {
                let items = KINDS.iter().enumerate().map(|(k, l)| (crate::i18n::tr(l).to_string(), k == self.kind, Act::Kind(k))).collect();
                y = chips(d, &mut self.hits, y, items);
                if self.kind > 0 {
                    let sr = Rect::new(x0, y, iw, 40.0);
                    let total = self.p.duration() as f32;
                    slider(d, sr, crate::i18n::tr("Foto sampul"), &fmt_time(self.cover), self.cover as f32, 0.0, total.max(0.01), None, a);
                    self.sliders.push((Rect::new(sr.x, sr.y + 10.0, sr.w, 36.0), SliderId::Cover));
                    y += 58.0;
                }
                d.text(Layer::Over, x0, y, 12.0, FontW::Bold, rgba(MUTED, a), "RESOLUSI");
                let items = RES.iter().enumerate().map(|(k, (_, l))| (l.to_string(), k == self.res, Act::Res(k))).collect();
                y = chips(d, &mut self.hits, y + 22.0, items);
                if self.kind != 2 {
                    d.text(Layer::Over, x0, y, 12.0, FontW::Bold, rgba(MUTED, a), "FRAME RATE");
                    let items = FPS.iter().enumerate().map(|(k, f)| (format!("{f} fps"), k == self.fps, Act::Fps(k))).collect();
                    y = chips(d, &mut self.hits, y + 22.0, items);
                }
                let (ow, oh) = export::size(self.p.aspect(), RES[self.res].0);
                let fmt = match self.kind { 1 => "JPG + MP4 (Motion Photo)", 2 => "JPG", _ => "MP4 H.264" };
                d.text(Layer::Over, x0, y + 2.0, 12.5, FontW::Medium, rgba(MUTED, a), &format!("{ow} × {oh} · {fmt}"));
                // Watermark switch.
                let ty = y + 26.0;
                d.text(Layer::Over, x0, ty + 6.0, 14.0, FontW::Bold, white, "Watermark EditFly");
                let sx = x0 + iw - 52.0;
                d.rect(Layer::Over, sx, ty, 52.0, 30.0, 15.0, if self.mark { rgba(LIME, a) } else { rgba(0xFFFFFF, 0.18 * a) });
                d.rect(Layer::Over, if self.mark { sx + 25.0 } else { sx + 3.0 }, ty + 3.0, 24.0, 24.0, 12.0, white);
                self.hits.push((Rect::new(x0, ty - 6.0, iw, 42.0), Act::Mark));
                let by = (ty + 44.0).min(r.y + r.h - 60.0);
                d.rect(Layer::Over, x0, by, iw, 48.0, 24.0, rgba(LIME, a));
                let lbl = match self.kind { 1 => "Ekspor Live Photo", 2 => "Ekspor foto", _ => "Ekspor video" };
                d.text_center(Layer::Over, x0 + iw / 2.0, by + 15.0, 15.0, FontW::Black, rgba(INK, a), crate::i18n::tr(lbl));
                self.hits.push((Rect::new(x0, by, iw, 48.0), Act::StartExport));
            }
            Sheet::Effects => {
                let applied: Vec<(usize, &'static str)> = self.tgt_fx().map(|l| l.iter().enumerate().map(|(i, f)| (i, f.spec().name)).collect()).unwrap_or_default();
                if !applied.is_empty() {
                    let items = applied.iter().map(|(i, nm)| (format!("{} ›", crate::i18n::tr(nm)), true, Act::FxEdit(*i))).collect();
                    y = chips(d, &mut self.hits, y, items);
                }
                let mut items: Vec<(String, bool, Act)> = FX_GROUPS.iter().enumerate().map(|(k, g)| (crate::i18n::tr(g.1).to_string(), k == self.fx_group, Act::FxGroup(k))).collect();
                items.push((crate::i18n::tr("Preset efek").to_string(), self.fx_group == 4, Act::FxGroup(4)));
                y = chips(d, &mut self.hits, y, items);
                d.rect(Layer::Over, x0, y - 4.0, iw, 1.0, 0.0, rgba(0xFFFFFF, 0.08 * a));
                y += 6.0;
                // CapCut-style grid: icon tile + name; an effect already on the clip is lit and opens its settings.
                let applied_ids: Vec<(usize, &str)> = self.tgt_fx().map(|l| l.iter().enumerate().map(|(i, f)| (i, f.spec().id)).collect()).unwrap_or_default();
                let tiles: Vec<(&str, String, bool, Act)> = if self.fx_group == 4 {
                    self.saved.iter().enumerate().map(|(i, st)| ("layers", st.name.clone(), false, Act::FxStack(i))).collect()
                } else {
                    let g = FX_GROUPS[self.fx_group].0;
                    crate::fx::SPECS.iter().enumerate().filter(|(_, sp)| sp.group == g).map(|(i, sp)| {
                        let on = applied_ids.iter().find(|(_, id)| *id == sp.id).map(|(k, _)| *k);
                        (sp.icon, crate::i18n::tr(sp.name).to_string(), on.is_some(), on.map_or(Act::FxAdd(i), Act::FxEdit))
                    }).collect()
                };
                let (cols, gap) = (4usize, 8.0);
                let tw = (iw - gap * (cols - 1) as f32) / cols as f32;
                let bottom = r.y + r.h - 60.0;
                for (k, (ic, name, on, act)) in tiles.iter().enumerate() {
                    let (tx, ty) = (x0 + (k % cols) as f32 * (tw + gap), y + (k / cols) as f32 * 70.0);
                    if ty + 62.0 > bottom { break; }
                    let pa = if self.pressed == Some(*act) { 0.6 } else { 1.0 };
                    d.rect(Layer::Over, tx, ty, tw, 62.0, 14.0, if *on { rgba(LIME, 0.16 * a) } else { rgba(0xFFFFFF, 0.07 * a * pa) });
                    if *on { d.ring(Layer::Over, tx, ty, tw, 62.0, 14.0, 1.5, rgba(LIME, a)); }
                    d.icon(Layer::Over, ic, tx + tw / 2.0 - 11.0, ty + 10.0, 22.0, if *on { rgba(LIME, a) } else { rgba(0xFFFFFF, a * pa) });
                    let mut label = name.clone();
                    while label.chars().count() > 3 && d.measure(10.5, FontW::Bold, &label) > tw - 6.0 { label.pop(); }
                    d.text_center(Layer::Over, tx + tw / 2.0, ty + 40.0, 10.5, FontW::Bold, rgba(0xFFFFFF, 0.85 * a), &label);
                    self.hits.push((Rect::new(tx, ty, tw, 62.0), *act));
                }
                // Import and save .efek side by side.
                let bw = (iw - 10.0) / 2.0;
                for (j, (ic, label, act)) in [("file-up", "Impor .efek", Act::FxImport), ("download", "Simpan .efek", Act::FxSave)].into_iter().enumerate() {
                    let bx = x0 + j as f32 * (bw + 10.0);
                    let pa = if self.pressed == Some(act) { 0.6 } else { 1.0 };
                    d.rect(Layer::Over, bx, bottom + 8.0, bw, 42.0, 21.0, rgba(0xFFFFFF, 0.12 * a * pa));
                    let label = crate::i18n::tr(label);
                    let lw = d.measure(13.0, FontW::Bold, label) + 26.0;
                    d.icon(Layer::Over, ic, bx + (bw - lw) / 2.0, bottom + 19.0, 18.0, white);
                    d.text(Layer::Over, bx + (bw - lw) / 2.0 + 26.0, bottom + 20.0, 13.0, FontW::Bold, white, label);
                    self.hits.push((Rect::new(bx, bottom + 8.0, bw, 42.0), act));
                }
            }
            Sheet::FxEdit => {
                let e = self.fx_edit;
                let Some(f) = self.tgt_fx().and_then(|l| l.get(e)).cloned() else { self.sheet = Some(Sheet::Effects); return };
                let sp = f.spec();
                // Effects that ramp in get a "no animation" switch: on at full strength from 0.0 s.
                if let Some(di) = sp.params.iter().position(|q| q.0 == "dur").filter(|_| sp.params.iter().any(|q| q.0 == "delay")) {
                    y = chips(d, &mut self.hits, y, vec![(crate::i18n::tr("Tanpa animasi").to_string(), f.p[di] < 0.05, Act::FxInstant)]);
                }
                for (k, q) in sp.params.iter().enumerate() {
                    if !q.5.is_empty() {
                        d.text(Layer::Over, x0, y, 13.0, FontW::Bold, rgba(0xFFFFFF, 0.9 * a), crate::i18n::tr(q.4));
                        let items = q.5.iter().enumerate().map(|(v, l)| (crate::i18n::tr(l).to_string(), f.p[k].round() as usize == v, Act::FxOpt(k, v))).collect();
                        y = chips(d, &mut self.hits, y + 22.0, items);
                    } else {
                        let sr = Rect::new(x0, y, iw, 40.0);
                        let v = f.p[k];
                        let val = if q.3 - q.2 >= 10.0 { format!("{v:.0}") } else { format!("{v:.2}") };
                        slider(d, sr, crate::i18n::tr(q.4), &val, v, q.2, q.3, None, a);
                        self.sliders.push((Rect::new(sr.x, sr.y + 10.0, sr.w, 36.0), SliderId::Fx(k)));
                        y += 52.0;
                    }
                }
                for (slot, cur) in f.c.iter().enumerate().take(sp.colors.len()) {
                    for (ci, col) in project::TEXT_COLORS.iter().enumerate() {
                        let cx = x0 + ci as f32 * 34.0;
                        if cx + 28.0 > x0 + iw { break; }
                        d.rect(Layer::Over, cx, y, 28.0, 28.0, 14.0, rgba(*col, a));
                        if col == cur { d.ring(Layer::Over, cx - 3.0, y - 3.0, 34.0, 34.0, 17.0, 2.0, rgba(LIME, a)); }
                        self.hits.push((Rect::new(cx - 3.0, y - 4.0, 34.0, 36.0), Act::FxColor(slot, ci)));
                    }
                    y += 40.0;
                }
                let by = (y + 4.0).min(r.y + r.h - 54.0);
                d.rect(Layer::Over, x0, by, iw, 42.0, 21.0, rgba(0xFF6B6B, 0.18 * a));
                d.text_center(Layer::Over, x0 + iw / 2.0, by + 12.0, 14.0, FontW::Bold, rgba(0xFF8A8A, a), crate::i18n::tr("Hapus efek"));
                self.hits.push((Rect::new(x0, by, iw, 42.0), Act::FxRemove));
            }
            Sheet::Text => {
                let Some(o) = self.sel_ov() else { return };
                let project::OKind::Text(t) = self.p.overlays[o].kind.clone() else { return };
                // Text field: tap to type.
                d.rect(Layer::Over, x0, y, iw, 44.0, 14.0, rgba(0xFFFFFF, 0.1 * a));
                let shown = if t.text.is_empty() { crate::i18n::tr("Ketuk untuk mengetik").to_string() } else { t.text.clone() };
                d.icon(Layer::Over, "type", x0 + 12.0, y + 12.0, 20.0, white);
                d.text(Layer::Over, x0 + 42.0, y + 13.0, 15.0, FontW::Bold, if t.text.is_empty() { rgba(MUTED, a) } else { white }, &shown);
                self.hits.push((Rect::new(x0, y, iw, 44.0), Act::TextType));
                y += 56.0;
                let mut items: Vec<(String, bool, Act)> = project::TEXT_STYLES.iter().enumerate().map(|(k, l)| (crate::i18n::tr(l).to_string(), t.style as usize == k, Act::TextStyle(k))).collect();
                items.push(("B".into(), t.bold, Act::TextBold));
                y = chips(d, &mut self.hits, y, items);
                for (ci, col) in project::TEXT_COLORS.iter().enumerate() {
                    let cx = x0 + ci as f32 * 34.0;
                    if cx + 28.0 > x0 + iw { break; }
                    d.rect(Layer::Over, cx, y, 28.0, 28.0, 14.0, rgba(*col, a));
                    d.ring(Layer::Over, cx, y, 28.0, 28.0, 14.0, 1.0, rgba(0xFFFFFF, 0.25 * a));
                    if *col == t.color { d.ring(Layer::Over, cx - 3.0, y - 3.0, 34.0, 34.0, 17.0, 2.0, rgba(LIME, a)); }
                    self.hits.push((Rect::new(cx - 3.0, y - 4.0, 34.0, 36.0), Act::TextColor(ci)));
                }
                y += 40.0;
                let sr = Rect::new(x0, y, iw, 40.0);
                slider(d, sr, crate::i18n::tr("Ukuran"), &format!("{:.0}", t.size * 100.0), t.size, 0.03, 0.3, None, a);
                self.sliders.push((Rect::new(sr.x, sr.y + 10.0, sr.w, 36.0), SliderId::TextSize));
                y += 54.0;
                // Font row: opens the font list (downloads and imports, like CapCut).
                let fname = if t.font.is_empty() { crate::i18n::tr("Bawaan HP").to_string() } else { t.font.rsplit_once('.').map(|x| x.0).unwrap_or(&t.font).to_string() };
                d.rect(Layer::Over, x0, y, iw, 40.0, 12.0, rgba(0xFFFFFF, 0.08 * a));
                d.icon(Layer::Over, "type", x0 + 10.0, y + 10.0, 20.0, white);
                d.text(Layer::Over, x0 + 40.0, y + 12.0, 13.5, FontW::Bold, white, &format!("{}: {fname}", crate::i18n::tr("Font")));
                d.icon(Layer::Over, "chevron-right", x0 + iw - 30.0, y + 10.0, 20.0, rgba(MUTED, a));
                self.hits.push((Rect::new(x0, y, iw, 40.0), Act::FontSheet));
                y += 50.0;
                self.emoji_grid(d, th, x0, y, iw, r.y + r.h - 8.0, a, true);
            }
            Sheet::Font => {
                let cur = self.sel_ov().and_then(|o| match &self.p.overlays[o].kind { project::OKind::Text(t) => Some(t.font.clone()), _ => None }).unwrap_or_default();
                let items = vec![(crate::i18n::tr("Bawaan HP").to_string(), cur.is_empty(), Act::FontDefault), (crate::i18n::tr("Impor font (.ttf/.otf)").to_string(), false, Act::FontImport)];
                y = chips(d, &mut self.hits, y, items) + 4.0;
                // Installed fonts first, then the catalog ones still to download; two columns.
                let mut tiles: Vec<(String, bool, bool, Act)> = self.fonts.iter().enumerate().map(|(i, f)| (f.rsplit_once('.').map(|x| x.0).unwrap_or(f).to_string(), *f == cur, true, Act::FontUse(i))).collect();
                for (i, (name, _)) in crate::text::CATALOG.iter().enumerate() {
                    if !self.fonts.contains(&crate::text::catalog_file(i)) { tiles.push((name.to_string(), false, false, Act::FontGet(i))); }
                }
                let busy = self.font_job.as_ref().map(|j| j.0);
                let cw = (iw - 8.0) / 2.0;
                for (k, (name, on, have, act)) in tiles.iter().enumerate() {
                    let (cx, cy) = (x0 + (k % 2) as f32 * (cw + 8.0), y + (k / 2) as f32 * 44.0);
                    if cy + 38.0 > r.y + r.h - 6.0 { break; }
                    d.rect(Layer::Over, cx, cy, cw, 38.0, 12.0, if *on { rgba(LIME, 0.22 * a) } else { rgba(0xFFFFFF, 0.07 * a) });
                    let nm: String = name.chars().take(18).collect();
                    d.text(Layer::Over, cx + 12.0, cy + 11.0, 13.0, FontW::Bold, if *on { rgba(LIME, a) } else if *have { white } else { rgba(0xFFFFFF, 0.7 * a) }, &nm);
                    let ic = if *have { if *on { "check" } else { "" } } else if busy == Some(match act { Act::FontGet(i) => *i, _ => usize::MAX }) { "" } else { "download" };
                    if !ic.is_empty() { d.icon(Layer::Over, ic, cx + cw - 28.0, cy + 10.0, 18.0, rgba(if *on { LIME } else { MUTED }, a)); }
                    if !*have && busy == Some(match act { Act::FontGet(i) => *i, _ => usize::MAX }) { d.text(Layer::Over, cx + cw - 30.0, cy + 10.0, 14.0, FontW::Bold, rgba(LIME, a), "…"); }
                    self.hits.push((Rect::new(cx, cy, cw, 38.0), *act));
                }
            }
            Sheet::Sticker => self.emoji_grid(d, th, x0, y, iw, r.y + r.h - 8.0, a, false),
            Sheet::Ai => if let Some(ci) = ci {
                let c = self.p.clips[ci].clone();
                d.text(Layer::Over, x0, y, 12.0, FontW::Bold, rgba(MUTED, a), crate::i18n::tr("SENSOR WAJAH (DILACAK OTOMATIS)"));
                let items = [("Mati", 0u8), ("Blur", 1), ("Mosaik", 2)].iter().map(|(l, m)| (crate::i18n::tr(l).to_string(), c.ai.face == *m, Act::AiFace(*m))).collect();
                y = chips(d, &mut self.hits, y + 22.0, items);
                if c.ai.face > 0 {
                    let sr = Rect::new(x0, y, iw, 40.0);
                    slider(d, sr, crate::i18n::tr("Kekuatan"), &format!("{:.0}", c.ai.face_amt * 100.0), c.ai.face_amt, 0.1, 1.0, None, a);
                    self.sliders.push((Rect::new(sr.x, sr.y + 10.0, sr.w, 36.0), SliderId::FaceAmt));
                    y += 54.0;
                }
                let rows: [(&str, &str, Act, bool); 6] = [
                    ("scan-face", "Hapus latar (tanpa green screen)", Act::AiCutout, c.ai.cutout),
                    ("image", "AI Upscale 4K (saat ekspor)", Act::AiUpscale, c.ai.upscale),
                    ("sparkles", "Perbaiki warna otomatis", Act::AiEnhance, false),
                    ("proportions", "Reframe ikuti wajah", Act::AiReframe, false),
                    ("move", "Zoom pelan ke wajah", Act::AiZoom, false),
                    ("scissors", "Pisah per adegan", Act::AiScenes, false),
                ];
                let rh = ((r.y + r.h - 8.0 - y) / rows.len() as f32).clamp(34.0, 46.0);
                for (k, (ic, l, act, on)) in rows.iter().enumerate() {
                    let ry = y + k as f32 * rh;
                    d.rect(Layer::Over, x0, ry, iw, rh - 6.0, 12.0, if *on { rgba(LIME, 0.2 * a) } else { rgba(0xFFFFFF, 0.07 * a) });
                    d.icon(Layer::Over, ic, x0 + 12.0, ry + (rh - 6.0) / 2.0 - 10.0, 20.0, if *on { rgba(LIME, a) } else { white });
                    d.text(Layer::Over, x0 + 42.0, ry + (rh - 6.0) / 2.0 - 8.0, 13.5, FontW::Bold, white, crate::i18n::tr(l));
                    self.hits.push((Rect::new(x0, ry, iw, rh - 6.0), *act));
                }
            },
            Sheet::Canvas => {
                let items = CANVAS.iter().enumerate().map(|(k, (v, l))| (crate::i18n::tr(l).to_string(), (self.p.bg_blur - v).abs() < 0.01, Act::Canvas(k))).collect();
                y = chips(d, &mut self.hits, y, items);
                d.text(Layer::Over, x0, y + 4.0, 11.5, FontW::Medium, rgba(MUTED, a), crate::i18n::tr("Mengisi ruang kosong di sekitar klip dengan versi blur-nya."));
            }
            Sheet::Crop => if let Some(ci) = self.sel_clip() {
                let c = self.p.clips[ci].clone();
                let items = CROP_RATIOS.iter().enumerate().map(|(k, (l, _, _))| (crate::i18n::tr(l).to_string(), false, Act::CropRatio(k))).collect();
                y = chips(d, &mut self.hits, y, items) + 2.0;
                for (side, label) in ["Kiri", "Atas", "Kanan", "Bawah"].iter().enumerate() {
                    let sr = Rect::new(x0, y, iw, 40.0);
                    let v = c.crop[side];
                    slider(d, sr, crate::i18n::tr(label), &format!("{:.0}%", v * 100.0), v, 0.0, 0.9, None, a);
                    self.sliders.push((Rect::new(sr.x, sr.y + 10.0, sr.w, 36.0), SliderId::Crop(side)));
                    y += 50.0;
                }
                let items = vec![
                    (crate::i18n::tr("Balik horizontal").to_string(), c.flip & 1 != 0, Act::Flip(1)),
                    (crate::i18n::tr("Balik vertikal").to_string(), c.flip & 2 != 0, Act::Flip(2)),
                ];
                chips(d, &mut self.hits, y, items);
            },
            Sheet::Key => {
                let (keys, lt) = (self.tgt_keys().cloned().unwrap_or_default(), self.tgt_lt().unwrap_or(0.0));
                let k = project::keyed_in(&keys, lt);
                let here = self.key_here();
                // Navigation: previous, add/remove here, next (Alight Motion / After Effects).
                let nav = [("chevron-left", Act::KeyPrev), ("diamond", Act::KeyToggle), ("chevron-right", Act::KeyNext)];
                for (j, (ic, act)) in nav.into_iter().enumerate() {
                    let bx = x0 + j as f32 * 50.0;
                    let on = j == 1 && here.is_some();
                    let pa = if self.pressed == Some(act) { 0.6 } else { 1.0 };
                    d.rect(Layer::Over, bx, y - 6.0, 42.0, 42.0, 21.0, if on { rgba(LIME, a) } else { rgba(0xFFFFFF, 0.1 * a * pa) });
                    d.icon(Layer::Over, ic, bx + 11.0, y + 5.0, 20.0, if on { rgba(INK, a) } else { rgba(0xFFFFFF, a * pa) });
                    self.hits.push((Rect::new(bx, y - 8.0, 46.0, 46.0), act));
                }
                let info = match here {
                    Some(i) => format!("{} {}/{} · {:.2}s", crate::i18n::tr("Keyframe"), i + 1, keys.len(), lt),
                    None if keys.is_empty() => crate::i18n::tr("Belum ada keyframe").to_string(),
                    None => format!("{} · {:.2}s", keys.len(), lt),
                };
                // Copy / paste all keyframes (After Effects style), right of the navigation.
                let mut bx = x0 + iw;
                for (label, act) in [("Tempel", Act::KeyPaste), ("Salin", Act::KeyCopy)] {
                    let label = crate::i18n::tr(label);
                    let bw = d.measure(12.5, FontW::Bold, label) + 26.0;
                    bx -= bw;
                    let off = act == Act::KeyPaste && self.key_copy.is_empty();
                    let pa = if self.pressed == Some(act) { 0.6 } else if off { 0.4 } else { 1.0 };
                    d.rect(Layer::Over, bx, y - 2.0, bw, 34.0, 17.0, rgba(0xFFFFFF, 0.1 * a * pa));
                    d.text_center(Layer::Over, bx + bw / 2.0, y + 7.0, 12.5, FontW::Bold, rgba(0xFFFFFF, a * pa), label);
                    self.hits.push((Rect::new(bx, y - 4.0, bw, 38.0), act));
                    bx -= 8.0;
                }
                d.text(Layer::Over, x0, y + 44.0, 11.5, FontW::Bold, rgba(MUTED, a), &info);
                y += 70.0;
                // The camera has no opacity or wiggle; its 3D tab orbits instead of tilting a layer.
                let props: &[(&str, usize)] = if self.cam_mode { &[("Geser", 0), ("Zoom", 1), ("Putar", 2), ("Orbit", 5)] } else { &[("Posisi", 0), ("Skala", 1), ("Rotasi", 2), ("Opasitas", 3), ("Wiggle", 4), ("3D", 5)] };
                if !props.iter().any(|p| p.1 == self.key_prop) { self.key_prop = 0; }
                let items = props.iter().map(|(l, i)| (crate::i18n::tr(l).to_string(), self.key_prop == *i, Act::KeyProp(*i))).collect();
                y = chips(d, &mut self.hits, y, items) + 2.0;
                let rows: Vec<(&str, String, f32, f32, f32, Option<f32>, usize)> = match self.key_prop {
                    0 => vec![("Posisi X", format!("{:+.2}", k.x), k.x, -1.0, 1.0, Some(0.0), 0), ("Posisi Y", format!("{:+.2}", k.y), k.y, -1.0, 1.0, Some(0.0), 1)],
                    1 => vec![("Skala", format!("{:.2}x", k.scale), k.scale, 0.1, 4.0, Some(1.0), 2)],
                    2 => vec![("Rotasi", format!("{:.0}°", k.rot.to_degrees()), k.rot.to_degrees(), -180.0, 180.0, Some(0.0), 3)],
                    3 => vec![("Opasitas", format!("{:.0}%", k.op * 100.0), k.op, 0.0, 1.0, None, 4)],
                    5 if self.cam_mode => vec![
                        ("Orbit X", format!("{:.0}°", k.d3[0]), k.d3[0], -90.0, 90.0, Some(0.0), 8),
                        ("Orbit Y", format!("{:.0}°", k.d3[1]), k.d3[1], -180.0, 180.0, Some(0.0), 9),
                        ("Maju / mundur", format!("{:+.2}", -k.d3[2]), -k.d3[2], -1.0, 1.0, Some(0.0), 10),
                    ],
                    5 => vec![
                        ("Putar X", format!("{:.0}°", k.d3[0]), k.d3[0], -180.0, 180.0, Some(0.0), 8),
                        ("Putar Y", format!("{:.0}°", k.d3[1]), k.d3[1], -180.0, 180.0, Some(0.0), 9),
                        ("Kedalaman", format!("{:+.2}", k.d3[2]), k.d3[2], -1.0, 2.0, Some(0.0), 10),
                    ],
                    _ => vec![
                        ("Goyang posisi", format!("{:.0}%", k.wig[0] * 100.0), k.wig[0], 0.0, 0.3, None, 5),
                        ("Goyang rotasi", format!("{:.0}°", k.wig[1]), k.wig[1], 0.0, 45.0, None, 6),
                        ("Kecepatan goyang", format!("{:.1} Hz", k.wig[2]), k.wig[2], 0.2, 12.0, None, 7),
                    ],
                };
                for (label, val, v, lo, hi, mid, id) in rows {
                    let sr = Rect::new(x0, y, iw, 40.0);
                    slider(d, sr, crate::i18n::tr(label), &val, v, lo, hi, mid, a);
                    self.sliders.push((Rect::new(sr.x, sr.y + 10.0, sr.w, 36.0), SliderId::Key(id)));
                    y += 56.0;
                }
                if matches!(self.key_prop, 1..=3) { y += 56.0; }
                // Easing of the segment under the playhead, each preset drawn as its curve.
                let seg = keys.iter().rposition(|q| q.t <= lt + 0.05).or(if keys.is_empty() { None } else { Some(0) });
                let cur = seg.map(|i| keys[i].ease).unwrap_or(3);
                let cur_bz = seg.map(|i| keys[i].bz).unwrap_or(project::BZ0);
                d.text(Layer::Over, x0, y, 12.0, FontW::Bold, rgba(MUTED, a), crate::i18n::tr("Easing ke keyframe berikutnya"));
                let nm = crate::i18n::tr(project::EASES[cur as usize % project::EASES.len()]).to_string();
                let nw = d.measure(12.0, FontW::Bold, &nm);
                d.text(Layer::Over, x0 + iw - nw, y, 12.0, FontW::Bold, rgba(LIME, a), &nm);
                y += 22.0;
                let n = project::EASES.len();
                let tw = (iw - (n - 1) as f32 * 6.0) / n as f32;
                for e in 0..n {
                    let tx0 = x0 + e as f32 * (tw + 6.0);
                    let on = cur as usize == e;
                    d.rect(Layer::Over, tx0, y, tw, 44.0, 12.0, if on { rgba(LIME, 0.18 * a) } else { rgba(0xFFFFFF, 0.07 * a) });
                    if on { d.ring(Layer::Over, tx0, y, tw, 44.0, 12.0, 1.5, rgba(LIME, a)); }
                    let (gx, gy, gw, gh) = (tx0 + 7.0, y + 9.0, tw - 14.0, 26.0);
                    for q in 0..=18 {
                        let u = q as f32 / 18.0;
                        let v = if e == 7 { project::bezier(cur_bz, u) } else { project::ease_curve(e as u8, u) }.clamp(-0.25, 1.25);
                        d.rect(Layer::Over, gx + u * gw - 1.25, gy + gh * (1.0 - v) - 1.25, 2.5, 2.5, 1.25, if on { rgba(LIME, a) } else { rgba(0xFFFFFF, 0.75 * a) });
                    }
                    self.hits.push((Rect::new(tx0, y - 2.0, tw, 48.0), Act::Ease(e as u8)));
                }
                y += 56.0;
                // Cyclic (Alight Motion): the curve repeats inside the segment, restarting or bouncing back.
                let cyc = seg.map(|i| keys[i].cyc).unwrap_or([0.0, 0.0]);
                let on = cyc[0] >= 2.0;
                let items = vec![
                    (crate::i18n::tr("Siklik mati").to_string(), !on, Act::Cyc(0)),
                    (crate::i18n::tr("Ulang").to_string(), on && cyc[1] < 0.5, Act::Cyc(1)),
                    (crate::i18n::tr("Bolak-balik").to_string(), on && cyc[1] >= 0.5, Act::Cyc(2)),
                    (format!("\u{00D7}{}", if on { cyc[0] as i32 } else { 4 }), on, Act::Cyc(3)),
                ];
                y = chips(d, &mut self.hits, y, items);
                if (cur == 7 || on) && seg.is_some() {
                    // Graph editor (After Effects / Alight Motion): the segment's real curve, cycles included;
                    // with Custom easing, drag the two handles on the first cycle to shape it.
                    let kq = keys[seg.unwrap_or(0)];
                    let ncyc = if on { cyc[0].round().max(1.0) } else { 1.0 };
                    self.bz_n = ncyc;
                    let b = Rect::new(x0, y, iw, 130.0);
                    self.bz_box = b;
                    d.rect(Layer::Over, b.x, b.y, b.w, b.h, 14.0, rgba(0xFFFFFF, 0.05 * a));
                    let py = |v: f32| b.y + (1.5 - v) / 2.0 * b.h;
                    for g in [0.0f32, 1.0] { d.rect(Layer::Over, b.x, py(g), b.w, 1.0, 0.0, rgba(0xFFFFFF, 0.14 * a)); }
                    for q in 1..4 { d.rect(Layer::Over, b.x + b.w * q as f32 / 4.0, b.y, 1.0, b.h, 0.0, rgba(0xFFFFFF, 0.06 * a)); }
                    let pts = [(0.0, 0.0), (cur_bz[0], cur_bz[1]), (cur_bz[2], cur_bz[3]), (1.0, 1.0)];
                    let px = |u: f32| b.x + u * b.w;
                    let hx = |u: f32| b.x + u * b.w / ncyc;
                    for q in 0..=(90.0 * ncyc) as i32 {
                        let u = q as f32 / (90.0 * ncyc);
                        d.rect(Layer::Over, px(u) - 1.5, py(project::key_curve(&kq, u)) - 1.5, 3.0, 3.0, 1.5, rgba(LIME, a));
                    }
                    if cur == 7 {
                    for (s, h) in [(0usize, 1usize), (3, 2)] {
                        let (sx, sy, hx, hy) = (hx(pts[s].0), py(pts[s].1), hx(pts[h].0), py(pts[h].1));
                        for q in 0..=24 { let f = q as f32 / 24.0; d.rect(Layer::Over, sx + (hx - sx) * f - 0.75, sy + (hy - sy) * f - 0.75, 1.5, 1.5, 0.75, rgba(0xFFFFFF, 0.5 * a)); }
                    }
                    for h in 0..2 {
                        let (hx, hy) = (hx(pts[h + 1].0), py(pts[h + 1].1));
                        d.rect(Layer::Over, hx - 9.0, hy - 9.0, 18.0, 18.0, 9.0, rgba(0xFFFFFF, a));
                        d.rect(Layer::Over, hx - 5.0, hy - 5.0, 10.0, 10.0, 5.0, rgba(LIME, a));
                        self.sliders.push((Rect::new(hx - 22.0, hy - 22.0, 44.0, 44.0), SliderId::Bez(h)));
                    }
                    }
                }
            }
            Sheet::Music => {
                if let Some(m) = self.asel.and_then(|i| self.p.audios.get(i)).cloned() {
                    let total = self.p.duration();
                    let rows = [
                        ("Mulai di video", m.start, 0.0, (total - 0.1).max(0.01), SliderId::MusicStart),
                        ("Mulai dari lagu", m.src_in, 0.0, (m.item.dur - 1.0).max(0.01), SliderId::MusicIn),
                        ("Panjang", m.len(total), 0.5, (m.item.dur - m.src_in).max(0.6), SliderId::MusicLen),
                    ];
                    for (label, v, lo, hi, id) in rows {
                        let sr = Rect::new(x0, y, iw, 40.0);
                        slider(d, sr, crate::i18n::tr(label), &fmt_time(v), v as f32, lo as f32, hi as f32, None, a);
                        self.sliders.push((Rect::new(sr.x, sr.y + 10.0, sr.w, 36.0), id));
                        y += 50.0;
                    }
                    let items = vec![(crate::i18n::tr("Hapus audio").to_string(), false, Act::MusicOff)];
                    y = chips(d, &mut self.hits, y, items);
                    d.text(Layer::Over, x0, y, 12.0, FontW::Bold, rgba(MUTED, a), crate::i18n::tr("Tambah audio lain"));
                    y += 22.0;
                }
                match &self.music_list {
                    None => { d.text(Layer::Over, x0, y, 13.0, FontW::Medium, rgba(MUTED, a), crate::i18n::tr("Memuat lagu…")); }
                    Some(l) if l.is_empty() => { d.text(Layer::Over, x0, y, 13.0, FontW::Medium, rgba(MUTED, a), crate::i18n::tr("Tidak ada lagu di HP")); }
                    Some(l) => {
                        let cur = self.asel.and_then(|i| self.p.audios.get(i)).map(|m| m.item.id);
                        for (i, (it, name)) in l.iter().enumerate() {
                            let ry = y + i as f32 * 44.0;
                            if ry + 40.0 > r.y + r.h - 6.0 { break; }
                            let on = cur == Some(it.id);
                            d.rect(Layer::Over, x0, ry, iw, 38.0, 12.0, if on { rgba(LIME, 0.2 * a) } else { rgba(0xFFFFFF, 0.07 * a) });
                            d.icon(Layer::Over, "music", x0 + 10.0, ry + 9.0, 20.0, if on { rgba(LIME, a) } else { white });
                            let nm: String = name.chars().take(34).collect();
                            d.text(Layer::Over, x0 + 40.0, ry + 11.0, 13.0, FontW::Bold, white, &nm);
                            let dur = fmt_time(it.dur);
                            let dw = d.measure(11.5, FontW::Medium, &dur);
                            d.text(Layer::Over, x0 + iw - dw - 12.0, ry + 12.0, 11.5, FontW::Medium, rgba(MUTED, a), &dur);
                            self.hits.push((Rect::new(x0, ry, iw, 38.0), Act::Music(i)));
                        }
                    }
                }
            }
        }
        // Taps inside the sheet must not fall through to what is behind it.
        self.hits.insert(0, (r, Act::Blank));
    }

    /// Emoji buttons: add a sticker, or (`into_text`) type the emoji into the selected text.
    fn emoji_grid(&mut self, d: &mut Draw, th: &mut Thumbs, x0: f32, y0: f32, iw: f32, bottom: f32, a: f32, into_text: bool) {
        let cell = 44.0;
        let cols = (iw / cell).floor().max(1.0) as usize;
        let cw = iw / cols as f32;
        for i in 0..EMOJI.len() {
            let (cx, cy) = (x0 + (i % cols) as f32 * cw, y0 + (i / cols) as f32 * cell);
            if cy + cell > bottom { break; }
            if let Some(t) = th.emoji(i) {
                let sz = 32.0;
                d.pic(Layer::Over, cx + (cw - sz) / 2.0, cy + 6.0, sz, sz, 0.0, t.0, 4.0, [0.0, 0.0, 0.0, a], [0.0; 4]);
            }
            self.hits.push((Rect::new(cx, cy, cw, cell), if into_text { Act::Emoji(i) } else { Act::Sticker(i) }));
        }
    }

    /// While typing: the text and a Done button just above the keyboard.
    fn typing_bar(&mut self, d: &mut Draw, w: f32, h: f32) {
        let Some(o) = self.sel_ov() else { self.typing = false; return };
        let project::OKind::Text(t) = &self.p.overlays[o].kind else { self.typing = false; return };
        let y = h - self.ime - 64.0;
        d.shadow(Layer::Over, 8.0, y + 4.0, w - 16.0, 56.0, 20.0, 12.0, rgba(0x000000, 0.5));
        d.rect(Layer::Over, 8.0, y, w - 16.0, 56.0, 20.0, rgba(0x1C1C22, 0.98));
        let caret = if (self.clock * 2.0) as i64 % 2 == 0 { "|" } else { " " };
        let shown: String = t.text.chars().rev().take(28).collect::<Vec<_>>().into_iter().rev().collect();
        d.text(Layer::Over, 24.0, y + 18.0, 16.0, FontW::Bold, rgba(0xFFFFFF, 1.0), &format!("{shown}{caret}"));
        let bw = 92.0;
        d.rect(Layer::Over, w - 16.0 - bw, y + 9.0, bw, 38.0, 19.0, rgba(LIME, 1.0));
        d.text_center(Layer::Over, w - 16.0 - bw / 2.0, y + 19.0, 14.0, FontW::Black, rgba(INK, 1.0), crate::i18n::tr("Selesai"));
        self.hits.push((Rect::new(w - 16.0 - bw, y + 4.0, bw, 48.0), Act::TextType));
    }

    fn export_overlay(&mut self, d: &mut Draw, w: f32, h: f32) {
        self.hits.clear();
        self.sliders.clear();
        d.rect(Layer::Over, 0.0, 0.0, w, h, 0.0, rgba(0x000000, 0.55));
        let cw = (w - 48.0).min(340.0);
        let r = Rect::new((w - cw) / 2.0, h / 2.0 - 100.0, cw, 200.0);
        d.rect(Layer::Over, r.x, r.y, r.w, r.h, 28.0, rgba(0x1C1C22, 0.98));
        d.ring(Layer::Over, r.x, r.y, r.w, r.h, 28.0, 1.0, rgba(0xFFFFFF, 0.08));
        d.text_center(Layer::Over, w / 2.0, r.y + 26.0, 17.0, FontW::Black, rgba(0xFFFFFF, 1.0), "Mengekspor video");
        let pct = format!("{}%", (self.export.progress * 100.0).round() as i32);
        d.text_center(Layer::Over, w / 2.0, r.y + 58.0, 30.0, FontW::Black, rgba(LIME, 1.0), &pct);
        d.rect(Layer::Over, r.x + 24.0, r.y + 110.0, r.w - 48.0, 6.0, 3.0, rgba(0xFFFFFF, 0.12));
        d.rect(Layer::Over, r.x + 24.0, r.y + 110.0, (r.w - 48.0) * self.export.progress.clamp(0.0, 1.0), 6.0, 3.0, rgba(LIME, 1.0));
        let bw = 120.0;
        d.rect(Layer::Over, (w - bw) / 2.0, r.y + 138.0, bw, 40.0, 20.0, rgba(0xFFFFFF, 0.12));
        d.text_center(Layer::Over, w / 2.0, r.y + 149.0, 14.0, FontW::Bold, rgba(0xFFFFFF, 1.0), "Batal");
        self.hits.push((Rect::new((w - bw) / 2.0, r.y + 132.0, bw, 52.0), Act::Cancel));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_crops_the_long_side() {
        let uv = cover([0.0, 0.0, 1.0, 1.0], 200.0, 100.0, 50.0, 50.0);
        assert!((uv[0] - 0.25).abs() < 1e-6 && (uv[2] - 0.75).abs() < 1e-6 && uv[1] == 0.0);
    }

    #[test]
    fn thumbs_evict_oldest() {
        let mut t = Thumbs::new();
        let n = (CELLS_PER_ROW * CELLS_PER_ROW) as i64;
        for i in 0..n + 3 { t.frame(); t.put(i, Image { w: 4, h: 4, rgba: vec![0; 64] }); }
        assert_eq!(t.cells.len() as i64, n);
        assert!(!t.cells.contains_key(&0) && t.cells.contains_key(&(n + 2)));
    }
}

/// Puts each time span in the first row where it overlaps nothing; returns (row per span, row count).
fn pack_rows(spans: impl Iterator<Item = (f64, f64)>) -> (Vec<usize>, usize) {
    let mut rows: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut out = Vec::new();
    for (s, e) in spans {
        let r = rows.iter().position(|row| row.iter().all(|&(a, b)| e <= a + 1e-6 || s >= b - 1e-6)).unwrap_or_else(|| { rows.push(Vec::new()); rows.len() - 1 });
        rows[r].push((s, e));
        out.push(r);
    }
    (out, rows.len())
}

#[cfg(test)]
mod lane_tests {
    #[test]
    fn overlapping_layers_stack_below() {
        // second overlaps first: row below; third fits after first: back on top; fourth overlaps both rows.
        let (r, n) = super::pack_rows([(0.0, 3.0), (1.0, 4.0), (3.0, 5.0), (3.5, 6.0)].into_iter());
        assert_eq!(r, vec![0, 1, 0, 2]);
        assert_eq!(n, 3);
    }
}
