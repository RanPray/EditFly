//! Screens, layout, touch input and spring animation. Everything is laid out in dp and scaled to pixels
//! when pushed into the frame.
use crate::atlas::{Atlas, FontW};
use crate::editor::{self, Editor, Gallery, Thumbs};
use crate::export;
use crate::gfx::{Frame, Glass, Quad, Upload};
use crate::media::{Req, Res};
use crate::project::Project;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;

pub const BG: u32 = 0x0F0F11;
pub const CARD: u32 = 0x1A1A1F;
pub const LIME: u32 = 0xC8FF2E;
pub const INK: u32 = 0x0F0F11;
pub const MUTED: u32 = 0x8B8B94;

pub fn rgba(hex: u32, a: f32) -> [f32; 4] {
    [((hex >> 16) & 255) as f32 / 255.0, ((hex >> 8) & 255) as f32 / 255.0, (hex & 255) as f32 / 255.0, a]
}

#[derive(Clone, Copy)]
pub enum Layer { Scene, Under, Over }

/// Frame builder in dp.
pub struct Draw<'a> {
    pub f: Frame,
    pub atlas: &'a mut Atlas,
    pub s: f32,
    /// Horizontal offset in dp (centres phone-width content on tablets).
    pub ox: f32,
    glyphs: Vec<(f32, f32, crate::atlas::Glyph)>,
}

impl<'a> Draw<'a> {
    pub fn new(atlas: &'a mut Atlas, s: f32) -> Self {
        Draw { f: Frame { clear: rgba(BG, 1.0), ..Default::default() }, atlas, s, ox: 0.0, glyphs: Vec::new() }
    }
    fn list(&mut self, l: Layer) -> &mut Vec<Quad> {
        match l { Layer::Scene => &mut self.f.scene, Layer::Under => &mut self.f.under, Layer::Over => &mut self.f.over }
    }
    fn px(&self, x: f32, y: f32, w: f32, h: f32) -> [f32; 4] { [(x + self.ox) * self.s, y * self.s, w * self.s, h * self.s] }

    pub fn rect(&mut self, l: Layer, x: f32, y: f32, w: f32, h: f32, r: f32, c: [f32; 4]) {
        let q = Quad { rect: self.px(x, y, w, h), color: c, params: [r * self.s, 0.0, 0.0, 0.0], ..Default::default() };
        self.list(l).push(q);
    }
    pub fn ring(&mut self, l: Layer, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, c: [f32; 4]) {
        let q = Quad { rect: self.px(x, y, w, h), color: c, params: [r * self.s, 0.0, 0.0, width * self.s], ..Default::default() };
        self.list(l).push(q);
    }
    pub fn grad(&mut self, l: Layer, x: f32, y: f32, w: f32, h: f32, r: f32, top: [f32; 4], bottom: [f32; 4]) {
        let q = Quad { rect: self.px(x, y, w, h), color: top, color2: bottom, params: [r * self.s, 2.0, 0.0, 0.0], ..Default::default() };
        self.list(l).push(q);
    }
    pub fn shadow(&mut self, l: Layer, x: f32, y: f32, w: f32, h: f32, r: f32, soft: f32, c: [f32; 4]) {
        let q = Quad { rect: self.px(x, y, w, h), color: c, params: [r * self.s, 3.0, soft * self.s, 0.0], ..Default::default() };
        self.list(l).push(q);
    }
    pub fn glass(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, g: GlassStyle) {
        self.f.glass.push(Glass {
            rect: self.px(x, y, w, h),
            tint: g.tint,
            params: [r * self.s, g.refract, g.frost, g.opacity],
            extra: [g.rim, g.dark, g.gloss, g.zoom],
        });
    }
    /// Text with its top-left at (x, y); returns the width in dp.
    pub fn text(&mut self, l: Layer, x: f32, y: f32, px: f32, f: FontW, c: [f32; 4], t: &str) -> f32 {
        let t = crate::i18n::tr(t);
        let s = self.s;
        let mut g = std::mem::take(&mut self.glyphs);
        g.clear();
        let w = self.atlas.layout(f, px * s, t, (x + self.ox) * s, y * s + self.atlas.ascent(f, px * s), &mut g);
        for (gx, gy, gl) in &g {
            let q = Quad { rect: [gx + gl.ox, gy + gl.oy, gl.w, gl.h], uv: gl.uv, color: c, params: [0.0, 1.0, 0.0, 0.0], ..Default::default() };
            self.list(l).push(q);
        }
        self.glyphs = g;
        w / s
    }
    pub fn measure(&mut self, px: f32, f: FontW, t: &str) -> f32 { let s = self.s; self.atlas.measure(f, px * s, crate::i18n::tr(t)) / s }
    /// Translates `t` and breaks it into lines no wider than `max`: at a space when there is one, else between characters (CJK, Thai).
    pub fn wrap(&mut self, px: f32, f: FontW, t: &str, max: f32) -> Vec<String> {
        let mut out = Vec::new();
        let mut line = String::new();
        for ch in crate::i18n::tr(t).chars() {
            line.push(ch);
            if self.measure(px, f, &line) > max && line.chars().count() > 1 {
                let cut = line.trim_end().rfind(' ').filter(|&i| i > 0).unwrap_or(line.len() - ch.len_utf8());
                out.push(line[..cut].trim_end().to_string());
                line = line[cut..].trim_start().to_string();
            }
        }
        if !line.trim().is_empty() { out.push(line); }
        out
    }
    /// A picture quad: kind 4 thumbnail texture, 5/6 stage slots (see shape.wgsl for `color`/`color2`).
    pub fn pic(&mut self, l: Layer, x: f32, y: f32, w: f32, h: f32, r: f32, uv: [f32; 4], kind: f32, color: [f32; 4], color2: [f32; 4]) {
        let q = Quad { rect: self.px(x, y, w, h), uv, color, color2, params: [r * self.s, kind, 0.0, 0.0] };
        self.list(l).push(q);
    }
    pub fn text_center(&mut self, l: Layer, cx: f32, y: f32, px: f32, f: FontW, c: [f32; 4], t: &str) {
        let w = self.measure(px, f, t);
        self.text(l, cx - w / 2.0, y, px, f, c, t);
    }
    pub fn icon(&mut self, l: Layer, name: &'static str, x: f32, y: f32, size: f32, c: [f32; 4]) {
        let g = self.atlas.icon(name, size * self.s);
        let q = Quad { rect: [((x + self.ox) * self.s).round(), (y * self.s).round(), g.w, g.h], uv: g.uv, color: c, params: [0.0, 1.0, 0.0, 0.0], ..Default::default() };
        self.list(l).push(q);
    }
}

#[derive(Clone, Copy)]
pub struct GlassStyle { pub tint: [f32; 4], pub refract: f32, pub frost: f32, pub opacity: f32, pub rim: f32, pub dark: f32, pub gloss: f32, pub zoom: f32 }

impl GlassStyle {
    /// Bars and buttons: clear but tinted enough to read (iOS 27 default, mid-way on its slider).
    pub fn bar() -> Self { GlassStyle { tint: rgba(0x18181D, 0.58), refract: 1.0, frost: 1.0, opacity: 1.0, rim: 0.32, dark: 0.55, gloss: 0.05, zoom: 1.0 } }
    /// The moving selection lens in the tab bar.
    pub fn lens(press: f32) -> Self {
        GlassStyle { tint: rgba(0x2A2A31, 0.38 - 0.18 * press), refract: 0.7 + 0.6 * press, frost: 0.85 - 0.6 * press, opacity: 1.0, rim: 0.45 + 0.25 * press, dark: 0.25, gloss: 0.08, zoom: 1.0 + 0.12 * press }
    }
}

// ---------- Animation ----------

#[derive(Clone, Copy)]
pub struct Spring { pub x: f32, pub v: f32, pub target: f32, k: f32, c: f32 }

impl Spring {
    pub fn new(x: f32, k: f32, c: f32) -> Self { Spring { x, v: 0.0, target: x, k, c } }
    pub fn step(&mut self, dt: f32) -> bool {
        // Semi-implicit Euler in small steps keeps stiff springs stable at any frame rate.
        let n = (dt / 0.004).ceil().max(1.0) as usize;
        let h = dt / n as f32;
        for _ in 0..n {
            let a = -self.k * (self.x - self.target) - self.c * self.v;
            self.v += a * h;
            self.x += self.v * h;
        }
        let moving = (self.x - self.target).abs() > 0.0005 || self.v.abs() > 0.002;
        if !moving { self.x = self.target; self.v = 0.0; }
        moving
    }
}

#[derive(Default, Clone, Copy)]
pub struct Scroll { pub y: f32, pub vel: f32, pub max: f32, dragging: bool }

impl Scroll {
    fn step(&mut self, dt: f32) -> bool {
        if self.dragging { return false; }
        let mut moving = false;
        if self.vel.abs() > 1.0 {
            self.y += self.vel * dt;
            self.vel *= (-dt * 2.2).exp(); // iOS-like deceleration
            moving = true;
        } else { self.vel = 0.0; }
        // Rubber band back inside the bounds.
        let lo = 0.0f32;
        let hi = self.max.max(0.0);
        if self.y < lo || self.y > hi {
            let t = self.y.clamp(lo, hi);
            self.y += (t - self.y) * (1.0 - (-dt * 14.0).exp());
            self.vel *= 0.6;
            if (self.y - t).abs() < 0.3 { self.y = t; } else { moving = true; }
        }
        moving
    }
}

// ---------- App state ----------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action { Tab(usize), NewProject, Soon, Open(usize), Delete(usize), Template(usize), Import, Lang, SetLang(usize), Update }

struct Hit { x: f32, y: f32, w: f32, h: f32, a: Action }

enum Drag { None, Content { start_y: f32, start_scroll: f32 }, Bar { offset: f32 } }

pub struct Ui {
    pub w: f32,
    pub h: f32,
    pub top: f32,
    pub bottom: f32,
    pub tab: usize,
    lens: Spring,
    press: Spring,
    compact: Spring,
    fade: Spring,
    pub scroll: [Scroll; 3],
    drag: Drag,
    down: Option<(f32, f32, f64)>,
    last_move: (f32, f64),
    pressed: Option<Action>,
    hits: Vec<Hit>,
    toast: Option<(String, f32)>,
    pub time: f64,
    pub screen: Screen,
    splash: f32,
    gallery: Option<Gallery>,
    pub editor: Option<Editor>,
    thumbs: Thumbs,
    uploads: Vec<Upload>,
    /// GPU handles for export (set from the renderer).
    pub gpu: Option<export::Gpu>,
    media: Option<(Sender<Req>, Receiver<Res>)>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
    exporting: Option<(Receiver<export::Msg>, Arc<AtomicBool>)>,
    pub projects: Vec<Project>,
    armed: Option<(usize, f64)>,
    ox: f32,
    primary: Option<u64>,
    /// Templates: built in, then imported `.preset` files (name, subtitle, project).
    pub tpls: Vec<(String, String, Project)>,
    pending_tpl: Option<Project>,
    lang_open: bool,
    /// Messages from background jobs (saving presets), shown as toasts.
    bg: (Sender<String>, Receiver<String>),
    /// Update check results: (asked by the user, outcome).
    upd: (Sender<(bool, Result<crate::update::Found, String>)>, Receiver<(bool, Result<crate::update::Found, String>)>),
    /// A newer release (version, page) and whether the editor already announced it.
    update: Option<(String, String)>,
    update_told: bool,
    checking: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Screen { Home, Gallery, Editor }

/// Length of the opening logo animation, seconds.
pub const SPLASH: f32 = 1.7;

const TABS: [(&str, &str); 3] = [("square-pen", "Edit"), ("layout-template", "Template"), ("settings", "Pengaturan")];

impl Ui {
    pub fn new() -> Self {
        Ui {
            w: 393.0, h: 852.0, top: 0.0, bottom: 0.0, tab: 0,
            lens: Spring::new(0.0, 420.0, 30.0),
            press: Spring::new(0.0, 500.0, 34.0),
            compact: Spring::new(0.0, 260.0, 28.0),
            fade: Spring::new(1.0, 200.0, 26.0),
            scroll: [Scroll::default(); 3],
            drag: Drag::None, down: None, last_move: (0.0, 0.0), pressed: None,
            hits: Vec::new(), toast: None, time: 0.0,
            screen: Screen::Home, splash: 0.0, gallery: None, editor: None, thumbs: Thumbs::new(), uploads: Vec::new(), gpu: None,
            media: None, wake: None, exporting: None, projects: crate::project::load_all(), armed: None, ox: 0.0, primary: None,
            tpls: all_templates(), pending_tpl: None, lang_open: false, bg: std::sync::mpsc::channel(), upd: std::sync::mpsc::channel(), update: None, update_told: false, checking: false,
        }
    }

    pub fn skip_splash(&mut self) { self.splash = SPLASH; }
    /// Screenshots: show the opening animation at `t` seconds.
    pub fn replay_splash(&mut self, t: f32) { self.splash = t.min(SPLASH - 0.001); }

    pub fn set_media(&mut self, tx: Sender<Req>, rx: Receiver<Res>, wake: Arc<dyn Fn() + Send + Sync>) {
        self.media = Some((tx, rx));
        self.wake = Some(wake);
    }

    fn tx(&self) -> Option<Sender<Req>> { self.media.as_ref().map(|m| m.0.clone()) }

    /// Called after each render: hands over GPU handles once and tells the editor what the compositor holds.
    pub fn sync_gpu(&mut self, r: &crate::gfx::Renderer) {
        if self.gpu.is_none() { self.gpu = Some((r.device.clone(), r.queue.clone())); }
        if let Some(e) = &mut self.editor { e.comp_keys = r.comp.keys(); }
    }

    /// A file EditFly was opened with: `.preset` (template), `.efek` (effect stack) or a song.
    pub fn import(&mut self, name: &str, bytes: Vec<u8>) {
        if bytes.starts_with(b"EDITFLY-PRESET2") {
            match crate::preset::unpack(&bytes).and_then(|(n, p)| crate::preset::store(&n, &p).map(|_| n)) {
                Ok(n) => { self.tpls = all_templates(); self.set_tab(1); self.toast(&format!("{} \u{201C}{n}\u{201D}", crate::i18n::tr("Template diimpor:"))); }
                Err(e) => self.toast(&e),
            }
        } else if let Some(st) = std::str::from_utf8(&bytes).ok().and_then(crate::fx::efek_parse) {
            let dir = crate::data_dir().join("effects");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join(format!("{}.efek", safe_name(&st.name))), &bytes);
            if let Some(e) = &mut self.editor { e.saved.push(st.clone()); }
            self.toast(&format!("{} \u{201C}{}\u{201D}", crate::i18n::tr("Efek diimpor:"), st.name));
        } else {
            let ext = crate::preset::sniff(&bytes, true);
            if !["m4a", "mp3", "wav", "ogg"].contains(&ext) { self.toast("File ini tidak dikenali"); return; }
            let stem = std::path::Path::new(name).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let label = if stem.chars().any(|c| c.is_alphabetic()) && !stem.contains(':') { safe_name(&stem) } else { crate::i18n::tr("Lagu impor").to_string() };
            let dir = crate::project::media_dir();
            let _ = std::fs::create_dir_all(&dir);
            let file = dir.join(format!("{}~{}.{}", now_id(), label, ext));
            match std::fs::write(&file, &bytes) {
                Ok(_) => { if let Some(e) = &mut self.editor { e.music_list = None; } self.toast("Lagu diimpor — pilih di Musik saat edit"); }
                Err(_) => self.toast("Tidak bisa menyimpan media"),
            }
        }
    }

    pub fn typing(&self) -> bool { self.screen == Screen::Editor && self.editor.as_ref().is_some_and(|e| e.typing) }
    pub fn type_text(&mut self, t: &str) { if let Some(e) = &mut self.editor { e.type_text(t); } }
    pub fn type_back(&mut self) { if let Some(e) = &mut self.editor { e.type_back(); } }
    pub fn type_done(&mut self) { if let Some(e) = &mut self.editor { e.type_done(); } }
    pub fn set_ime(&mut self, dp: f32) { if let Some(e) = &mut self.editor { e.ime = dp; } }

    pub fn toast(&mut self, msg: &str) { self.toast = Some((crate::i18n::tr(msg).to_string(), 2.4)); }

    /// Takes worker and export results; true when something changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        let mut res = Vec::new();
        if let Some((_, rx)) = &self.media { while let Ok(r) = rx.try_recv() { res.push(r); } }
        for r in res {
            changed = true;
            match r {
                Res::List(items) => if let Some(g) = &mut self.gallery { g.items = Some(items); g.no_perm = false; },
                Res::NoPermission => if let Some(g) = &mut self.gallery { g.no_perm = true; g.items = Some(Vec::new()); },
                Res::Thumb(id, img) => self.thumbs.put(id, img),
                Res::Audio(list) => if let Some(e) = &mut self.editor { e.music_list = Some(list); },
                Res::Still(id, img, m) => if let Some(e) = &mut self.editor { e.on_still(id, img, m); },
                Res::Frame { id, t, img, mask } => if let Some(e) = &mut self.editor { e.on_frame(id, t, img, mask); },
                Res::Ai(id, out) => if let Some(e) = &mut self.editor { e.on_ai(id, out); },
            }
        }
        while let Ok(m) = self.bg.1.try_recv() { changed = true; self.tpls = all_templates(); self.toast(&m); }
        while let Ok((asked, r)) = self.upd.1.try_recv() {
            changed = true;
            self.checking = false;
            match r {
                Ok(Some(found)) => { self.update = Some(found); if asked || self.screen == Screen::Editor { self.tell_update(); } }
                Ok(None) => if asked { self.toast("EditFly sudah versi terbaru"); },
                Err(e) => if asked { self.toast(&e); },
            }
        }
        let mut msgs = Vec::new();
        if let Some((rx, _)) = &self.exporting { while let Ok(m) = rx.try_recv() { msgs.push(m); } }
        for m in msgs {
            changed = true;
            match m {
                export::Msg::Progress(p) => if let Some(e) = &mut self.editor { e.export.progress = p; },
                export::Msg::Done(path) => {
                    self.exporting = None;
                    if let Some(e) = &mut self.editor { e.export.running = false; }
                    self.toast = Some((format!("{} {}", crate::i18n::tr("Tersimpan di"), path), 3.5));
                }
                export::Msg::Failed(err) => {
                    self.exporting = None;
                    if let Some(e) = &mut self.editor { e.export.running = false; }
                    self.toast = Some((format!("{}: {}", crate::i18n::tr("Ekspor gagal"), crate::i18n::tr(&err)), 3.5));
                }
            }
        }
        changed
    }

    /// The app came back to the front (for example after the permission dialog).
    pub fn focus(&mut self) {
        if let (Some(g), Some(tx)) = (&self.gallery, self.tx()) { if g.no_perm || g.items.is_none() { let _ = tx.send(Req::List); } }
    }

    /// Android back: closes the top screen; false when there is nothing to close.
    pub fn back(&mut self) -> bool {
        match self.screen {
            Screen::Home => if self.tab != 0 { self.set_tab(0); true } else { false },
            Screen::Gallery => { self.close_gallery(); true }
            Screen::Editor => { if !self.editor.as_ref().is_some_and(|e| e.export.running) { self.close_editor(); } true }
        }
    }

    /// Saves the open project (called when leaving the editor and when the app goes to the background).
    pub fn save(&mut self) {
        if let Some(e) = &mut self.editor {
            if e.dirty && !e.p.clips.is_empty() {
                crate::project::save(&e.p);
                e.dirty = false;
                let p = e.p.clone();
                self.projects.retain(|q| q.id != p.id);
                self.projects.insert(0, p);
            }
        }
    }

    fn go(&mut self, s: Screen) {
        self.screen = s;
        self.fade.x = 0.0;
        self.fade.v = 0.0;
        self.fade.target = 1.0;
        self.down = None;
        self.drag = Drag::None;
        self.pressed = None;
    }

    fn open_gallery(&mut self, append: bool) {
        self.gallery = Some(Gallery::new(append));
        if let Some(tx) = self.tx() { let _ = tx.send(Req::List); }
        self.go(Screen::Gallery);
    }

    fn close_gallery(&mut self) {
        self.gallery = None;
        self.pending_tpl = None;
        self.go(if self.editor.is_some() { Screen::Editor } else { Screen::Home });
    }

    fn close_editor(&mut self) {
        self.save();
        self.editor = None;
        self.go(Screen::Home);
    }

    fn open_editor(&mut self, p: Project) {
        let mut e = Editor::new(p);
        e.saved.extend(load_efek());
        self.editor = Some(e);
        self.go(Screen::Editor);
        if self.update.is_some() && !self.update_told { self.tell_update(); }
    }

    /// Asks GitHub for a newer release on a background thread; `asked` = the user tapped the row.
    pub fn check_update(&mut self, asked: bool) {
        if self.checking { return; }
        self.checking = true;
        if asked { self.toast("Memeriksa update…"); }
        let tx = self.upd.0.clone();
        std::thread::spawn(move || { let _ = tx.send((asked, crate::update::check())); });
    }

    fn tell_update(&mut self) {
        if let Some((v, _)) = &self.update {
            self.update_told = true;
            self.toast = Some((format!("{} {v} — {}", crate::i18n::tr("Update EditFly tersedia:"), crate::i18n::tr("buka Pengaturan untuk mengunduh")), 4.5));
        }
    }

    fn editor_outs(&mut self) {
        let outs = match &mut self.editor { Some(e) => std::mem::take(&mut e.out), None => return };
        for o in outs {
            match o {
                editor::Out::Back => self.close_editor(),
                editor::Out::AddMedia => self.open_gallery(true),
                editor::Out::Toast(m) => self.toast(&m),
                editor::Out::Cancel => if let Some((_, c)) = &self.exporting { c.store(true, Ordering::Relaxed); },
                editor::Out::ListMusic => if let Some(tx) = self.tx() { let _ = tx.send(Req::ListAudio); },
                editor::Out::Ai(item, job, from, to) => if let Some(tx) = self.tx() { let _ = tx.send(Req::Ai { item, job, from, to }); },
                editor::Out::SaveEfek(st) => {
                    let text = crate::fx::efek_json(&st);
                    let dir = crate::data_dir().join("effects");
                    let _ = std::fs::create_dir_all(&dir);
                    let file = format!("{}.efek", safe_name(&st.name));
                    let _ = std::fs::write(dir.join(&file), &text);
                    #[cfg(target_os = "android")]
                    let msg = match crate::android::save_file(&file, text.as_bytes(), crate::android::Dest::Download) { Ok(p) => format!("{} {p}", crate::i18n::tr("Disimpan ke")), Err(e) => e };
                    #[cfg(not(target_os = "android"))]
                    let msg = format!("{} {}", crate::i18n::tr("Disimpan ke"), dir.join(&file).display());
                    self.toast(&msg);
                }
                editor::Out::SavePreset => {
                    let Some(e) = &self.editor else { continue };
                    let p = e.p.clone();
                    let tx = self.bg.0.clone();
                    let wake = self.wake.clone();
                    self.toast("Menyimpan .preset…");
                    std::thread::spawn(move || {
                        let name = if p.name.is_empty() { format!("EditFly {}", p.id % 10000) } else { p.name.clone() };
                        let bytes = crate::preset::pack(&p, &name, crate::media::read_item);
                        let file = format!("{}.preset", safe_name(&name));
                        // Also keep it as a template here: unpacking copies the media into the app.
                        let _ = crate::preset::unpack(&bytes).and_then(|(n, q)| crate::preset::store(&n, &q));
                        #[cfg(target_os = "android")]
                        let msg = match crate::android::save_file(&file, &bytes, crate::android::Dest::Download) { Ok(path) => format!("{} {path}", crate::i18n::tr("Disimpan ke")), Err(e) => e };
                        #[cfg(not(target_os = "android"))]
                        let msg = { let dir = crate::data_dir().join("export"); let _ = std::fs::create_dir_all(&dir); let _ = std::fs::write(dir.join(&file), &bytes); format!("{} {}", crate::i18n::tr("Disimpan ke"), dir.join(&file).display()) };
                        let _ = tx.send(msg);
                        if let Some(w) = wake { w(); }
                    });
                }
                editor::Out::Export(o) => {
                    let (Some(e), Some(wake), Some(gpu)) = (&self.editor, self.wake.clone(), self.gpu.clone()) else { continue };
                    let (tx, rx) = std::sync::mpsc::channel();
                    let cancel = Arc::new(AtomicBool::new(false));
                    export::start(e.p.clone(), o, gpu, tx, wake, cancel.clone());
                    self.exporting = Some((rx, cancel));
                }
            }
        }
    }

    /// Touch input with pointer ids (mouse uses id 0).
    pub fn touch(&mut self, id: u64, phase: u8, x: f32, y: f32) {
        if self.splash < SPLASH { return; }
        let time = self.time;
        match self.screen {
            Screen::Editor => {
                if let Some(e) = &mut self.editor {
                    match phase { 0 => e.touch_down(id, x, y), 1 => e.touch_move(id, x, y), _ => e.touch_up(id, x, y) }
                }
                self.editor_outs();
            }
            Screen::Gallery => {
                if phase == 0 && self.primary.is_none() { self.primary = Some(id); }
                if self.primary != Some(id) { return; }
                if phase >= 2 { self.primary = None; }
                let Some(g) = &mut self.gallery else { return };
                match phase {
                    0 => g.down(x, y, time),
                    1 => g.moved(x, y, time),
                    _ => match g.up(x, y, time) {
                        editor::GOut::Close => self.close_gallery(),
                        editor::GOut::Allow => if let Some(tx) = self.tx() { let _ = tx.send(Req::AskPermission); },
                        editor::GOut::Add(items) => {
                            self.gallery = None;
                            if let Some(t) = self.pending_tpl.take() {
                                let p = crate::preset::fill(&t, &items, now_id());
                                self.open_editor(p);
                                if let Some(e) = &mut self.editor { e.dirty = true; e.playing = true; }
                            } else if let Some(e) = &mut self.editor {
                                e.add_items(items);
                                self.go(Screen::Editor);
                            } else {
                                let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(1);
                                let mut p = Project::new(id, items);
                                p.ratio = crate::project::Ratio::Original;
                                self.open_editor(p);
                                if let Some(e) = &mut self.editor { e.dirty = true; }
                            }
                        }
                        editor::GOut::None => {}
                    },
                }
            }
            Screen::Home => {
                if phase == 0 && self.primary.is_none() { self.primary = Some(id); }
                if self.primary != Some(id) { return; }
                match phase { 0 => self.pointer_down(x, y), 1 => self.pointer_move(x, y), _ => { self.primary = None; self.pointer_up(x, y); } }
            }
        }
    }

    /// Advances animations; returns true while anything still moves.
    pub fn update(&mut self, dt: f32) -> bool {
        self.time += dt as f64;
        let mut m = self.poll();
        if self.splash < SPLASH { self.splash += dt; m = true; }
        if let Some(g) = &mut self.gallery { m |= g.update(dt); }
        if let Some(e) = &mut self.editor { m |= e.update(dt); }
        m |= self.lens.step(dt) | self.press.step(dt) | self.compact.step(dt) | self.fade.step(dt);
        for s in &mut self.scroll { m |= s.step(dt); }
        if let Some((_, t)) = &mut self.toast { *t -= dt; m = true; if *t <= 0.0 { self.toast = None; } }
        m
    }

    fn bar_rect(&self) -> (f32, f32, f32, f32) {
        let c = self.compact.x;
        let full = (self.w - 40.0).min(340.0);
        let small = 3.0 * 58.0 + 12.0;
        let w = full + (small - full) * c;
        let h = 66.0 - 8.0 * c;
        ((self.w - w) / 2.0, self.h - self.bottom - 14.0 - h, w, h)
    }

    pub fn set_tab(&mut self, i: usize) {
        if i != self.tab { self.fade.x = 0.0; self.fade.v = 0.0; self.fade.target = 1.0; }
        self.tab = i;
        self.lens.target = i as f32;
        self.compact.target = 0.0;
    }

    fn hit(&self, x: f32, y: f32) -> Option<Action> {
        self.hits.iter().rev().find(|h| x >= h.x && x <= h.x + h.w && y >= h.y && y <= h.y + h.h).map(|h| h.a)
    }

    pub fn pointer_down(&mut self, x: f32, y: f32) {
        self.down = Some((x, y, self.time));
        self.last_move = (y, self.time);
        let (bx, by, bw, bh) = self.bar_rect();
        if x >= bx && x <= bx + bw && y >= by - 6.0 && y <= by + bh + 6.0 {
            let slot = bw / 3.0;
            let lens_x = bx + slot * self.lens.x;
            self.drag = Drag::Bar { offset: x - lens_x };
            self.press.target = 1.0;
        } else {
            let s = &mut self.scroll[self.tab];
            s.dragging = true;
            s.vel = 0.0;
            self.drag = Drag::Content { start_y: y, start_scroll: s.y };
            self.pressed = self.hit(x, y);
        }
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        let Some((dx0, dy0, _)) = self.down else { return };
        let moved = ((x - dx0).powi(2) + (y - dy0).powi(2)).sqrt() > 8.0;
        if moved { self.pressed = None; }
        match self.drag {
            Drag::Bar { offset } => {
                let (bx, _, bw, _) = self.bar_rect();
                let slot = bw / 3.0;
                self.lens.target = ((x - offset - bx) / slot).clamp(-0.15, 2.15);
                self.lens.x = self.lens.target;
                self.lens.v = 0.0;
            }
            Drag::Content { start_y, start_scroll } => {
                let s = &mut self.scroll[self.tab];
                let mut ny = start_scroll - (y - start_y);
                // Resist past the ends like iOS.
                if ny < 0.0 { ny *= 0.45; }
                if ny > s.max { ny = s.max + (ny - s.max) * 0.45; }
                let dt = (self.time - self.last_move.1).max(1e-3) as f32;
                let inst = -(y - self.last_move.0) / dt;
                s.vel = s.vel * 0.6 + inst * 0.4;
                let dy = ny - s.y;
                s.y = ny;
                self.last_move = (y, self.time);
                // Bar shrinks while scrolling down, comes back when scrolling up.
                if dy > 2.0 && s.y > 40.0 { self.compact.target = 1.0; }
                if dy < -2.0 { self.compact.target = 0.0; }
            }
            Drag::None => {}
        }
    }

    pub fn pointer_up(&mut self, x: f32, y: f32) {
        let Some((dx0, dy0, t0)) = self.down.take() else { return };
        let tap = ((x - dx0).powi(2) + (y - dy0).powi(2)).sqrt() < 10.0 && self.time - t0 < 0.5;
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Bar { .. } => {
                self.press.target = 0.0;
                let (bx, _, bw, _) = self.bar_rect();
                let i = if tap { ((x - bx) / (bw / 3.0)).floor() } else { self.lens.x.round() };
                self.set_tab(i.clamp(0.0, 2.0) as usize);
            }
            Drag::Content { .. } => {
                let s = &mut self.scroll[self.tab];
                s.dragging = false;
                if self.time - self.last_move.1 > 0.08 { s.vel = 0.0; }
                s.vel = s.vel.clamp(-6000.0, 6000.0);
                if tap {
                    if let Some(a) = self.hit(x, y) { self.act(a); }
                }
            }
            Drag::None => {}
        }
        self.pressed = None;
    }

    pub fn wheel(&mut self, dy: f32) {
        let s = &mut self.scroll[self.tab];
        s.y = (s.y + dy).clamp(0.0, s.max.max(0.0));
        self.compact.target = if dy > 0.0 && s.y > 40.0 { 1.0 } else if dy < 0.0 { 0.0 } else { self.compact.target };
    }

    fn act(&mut self, a: Action) {
        match a {
            Action::Tab(i) => self.set_tab(i),
            Action::NewProject => self.open_gallery(false),
            Action::Soon => self.toast("Segera hadir"),
            Action::Import => self.toast("Buka file .preset, .efek atau lagu dari file manager, lalu pilih EditFly (tutup EditFly dulu bila sedang terbuka)."),
            Action::Lang => self.lang_open = !self.lang_open,
            Action::Update => match &self.update {
                Some((_, url)) => { #[cfg(target_os = "android")] crate::android::open_url(url); #[cfg(not(target_os = "android"))] log::info!("open {url}"); }
                None => self.check_update(true),
            },
            Action::SetLang(i) => { crate::i18n::set(i); crate::i18n::save(); self.lang_open = false; }
            Action::Template(i) => if let Some((_, _, t)) = self.tpls.get(i).cloned() {
                let slots = t.clips.iter().filter(|c| c.slot).count();
                if slots == 0 { self.open_editor(crate::preset::instantiate(&t, now_id())); if let Some(e) = &mut self.editor { e.dirty = true; } }
                else { self.pending_tpl = Some(t); self.open_gallery(false); if let Some(g) = &mut self.gallery { g.need = slots; } }
            },
            Action::Open(i) => if let Some(p) = self.projects.get(i).cloned() { self.open_editor(p); },
            Action::Delete(i) => {
                if self.armed.is_some_and(|(j, t)| j == i && self.time - t < 3.0) {
                    if let Some(p) = self.projects.get(i) { crate::project::remove(p.id); }
                    if i < self.projects.len() { self.projects.remove(i); }
                    self.armed = None;
                    self.toast("Proyek dihapus");
                } else {
                    self.armed = Some((i, self.time));
                    self.toast("Ketuk lagi untuk menghapus");
                }
            }
        }
    }

    // ---------- Drawing ----------

    pub fn build(&mut self, d: &mut Draw) {
        self.hits.clear();
        self.thumbs.frame();
        match self.screen {
            Screen::Home => self.build_home(d),
            Screen::Gallery => if let (Some(g), Some(tx)) = (&mut self.gallery, self.media.as_ref().map(|m| m.0.clone())) {
                g.build(d, &mut self.thumbs, &tx, self.w, self.h, self.top, self.bottom);
            },
            Screen::Editor => if let (Some(e), Some(tx)) = (&mut self.editor, self.media.as_ref().map(|m| m.0.clone())) {
                e.request(&tx);
                e.build(d, &mut self.thumbs, &tx, self.w, self.h, self.top, self.bottom);
            },
        }
        self.draw_toast(d);
        if self.splash < SPLASH { self.draw_splash(d); }
        d.f.uploads.append(&mut self.thumbs.uploads);
        d.f.uploads.append(&mut self.uploads);
    }

    fn draw_toast(&mut self, d: &mut Draw) {
        if let Some((msg, t)) = &self.toast {
            let a = (t * 4.0).min(1.0);
            let msg = msg.clone();
            let w = (d.measure(13.5, FontW::Bold, &msg) + 36.0).min(self.w - 24.0);
            let lines = d.wrap(13.5, FontW::Bold, &msg, w - 36.0);
            let h = 22.0 + 18.0 * lines.len() as f32;
            let r = h.min(40.0) / 2.0;
            let x = (self.w - w) / 2.0;
            let y = self.top + 10.0 - (1.0 - a) * 16.0;
            d.shadow(Layer::Over, x, y + 4.0, w, h, r, 12.0, rgba(0x000000, 0.35 * a));
            d.rect(Layer::Over, x, y, w, h, r, rgba(0x232329, 0.97 * a));
            d.ring(Layer::Over, x, y, w, h, r, 1.0, rgba(0xFFFFFF, 0.1 * a));
            for (i, l) in lines.iter().enumerate() {
                d.text_center(Layer::Over, self.w / 2.0, y + 12.0 + 18.0 * i as f32, 13.5, FontW::Bold, rgba(0xFFFFFF, a), l);
            }
        }
    }

    /// Opening animation: the logo pops in with a spring, a ring ripples out, the name rises, then all fades.
    fn draw_splash(&mut self, d: &mut Draw) {
        let t = self.splash;
        let out = ((t - 1.3) / 0.4).clamp(0.0, 1.0);
        let a = 1.0 - out * out;
        d.ox = 0.0;
        d.rect(Layer::Over, 0.0, 0.0, self.w, self.h, 0.0, rgba(BG, a));
        let pop = spring_curve((t / 0.55).clamp(0.0, 1.0));
        let size = 96.0 * (0.55 + 0.45 * pop) * (1.0 + 0.08 * out);
        let (cx, cy) = (self.w / 2.0, self.h / 2.0 - 30.0);
        let ripple = ((t - 0.25) / 0.8).clamp(0.0, 1.0);
        if ripple > 0.0 && ripple < 1.0 {
            let rs = 96.0 + 120.0 * ripple;
            d.ring(Layer::Over, cx - rs / 2.0, cy - rs / 2.0, rs, rs, rs * 0.5, 2.0, rgba(LIME, 0.5 * (1.0 - ripple) * a));
        }
        d.shadow(Layer::Over, cx - size / 2.0, cy - size / 2.0 + 10.0, size, size, size * 0.28, 26.0, rgba(LIME, 0.3 * a * pop.min(1.0)));
        d.grad(Layer::Over, cx - size / 2.0, cy - size / 2.0, size, size, size * 0.28, rgba(0xD8FF5C, a), rgba(0xB4EE10, a));
        let mk = size * 0.62 * ((t - 0.12) / 0.3).clamp(0.0, 1.0).max(0.001);
        d.icon(Layer::Over, "mark", cx - mk / 2.0, cy - mk / 2.0, mk, rgba(INK, a * ((t - 0.12) / 0.2).clamp(0.0, 1.0)));
        let name = ((t - 0.35) / 0.35).clamp(0.0, 1.0);
        let e = 1.0 - (1.0 - name).powi(3);
        d.text_center(Layer::Over, cx, cy + 66.0 + 14.0 * (1.0 - e), 30.0, FontW::Black, rgba(0xFFFFFF, a * e), "EditFly");
        let sub = ((t - 0.55) / 0.35).clamp(0.0, 1.0);
        d.text_center(Layer::Over, cx, cy + 106.0 + 8.0 * (1.0 - sub), 13.0, FontW::Medium, rgba(MUTED, a * sub), "Editor video & motion open-source");
    }

    fn build_home(&mut self, d: &mut Draw) {
        // Tablets: keep the phone layout readable by centring it in a column.
        let full_w = self.w;
        let col = if full_w >= 700.0 { 680.0f32.min(full_w - 64.0) } else { full_w };
        self.ox = (full_w - col) / 2.0;
        d.ox = self.ox;
        self.w = col;
        let fade = self.fade.x.clamp(0.0, 1.0);
        let slide = (1.0 - fade) * 18.0;
        let sy = self.scroll[self.tab].y;
        let content_h = match self.tab {
            0 => self.home(d, self.top - sy + slide, fade),
            1 => self.templates(d, self.top - sy + slide, fade),
            _ => self.settings(d, self.top - sy + slide, fade),
        };
        let view = self.h - self.top - self.bottom;
        self.scroll[self.tab].max = (content_h - view + 110.0).max(0.0);

        self.w = full_w;
        d.ox = 0.0;
        self.ox = 0.0;
        // Status bar area: content fades out under it instead of colliding with the clock and battery.
        d.grad(Layer::Over, 0.0, 0.0, self.w, self.top + 18.0, 0.0, rgba(BG, 1.0), rgba(BG, 0.0));
        self.tab_bar(d);
    }

    fn push_hit(&mut self, x: f32, y: f32, w: f32, h: f32, a: Action) { self.hits.push(Hit { x: x + self.ox, y, w, h, a }); }

    fn press_scale(&self, a: Action) -> f32 { if self.pressed == Some(a) { 0.97 } else { 1.0 } }

    fn tab_bar(&mut self, d: &mut Draw) {
        let (x, y, w, h) = self.bar_rect();
        let r = h / 2.0;
        d.shadow(Layer::Under, x, y + 8.0, w, h, r, 18.0, rgba(0x000000, 0.45));
        d.glass(x, y, w, h, r, GlassStyle::bar());
        let slot = w / 3.0;
        let press = self.press.x.clamp(0.0, 1.0);
        let lw = slot - 8.0 + 10.0 * press;
        let lh = h - 10.0 + 8.0 * press;
        let lx = x + slot * self.lens.x + (slot - lw) / 2.0;
        let ly = y + (h - lh) / 2.0;
        d.glass(lx, ly, lw, lh, lh / 2.0, GlassStyle::lens(press));
        let c = self.compact.x;
        for (i, (ic, label)) in TABS.iter().enumerate() {
            let cx = x + slot * (i as f32 + 0.5);
            let near = 1.0 - (self.lens.x - i as f32).abs().min(1.0);
            let col = mix(rgba(0xFFFFFF, 0.72), rgba(LIME, 1.0), near);
            let isz = 22.0;
            let iy = y + h / 2.0 - isz / 2.0 - 8.0 * (1.0 - c);
            d.icon(Layer::Over, ic, cx - isz / 2.0, iy, isz, col);
            if c < 0.95 {
                d.text_center(Layer::Over, cx, iy + isz + 3.0, 11.0, FontW::Bold, [col[0], col[1], col[2], col[3] * (1.0 - c)], label);
            }
        }
    }

    fn home(&mut self, d: &mut Draw, y0: f32, a: f32) -> f32 {
        let w = self.w;
        let p = 16.0;
        let white = rgba(0xFFFFFF, a);
        // App bar.
        let ay = y0 + 12.0;
        d.rect(Layer::Scene, p, ay, 32.0, 32.0, 9.0, rgba(LIME, a));
        d.icon(Layer::Scene, "mark", p + 5.0, ay + 5.0, 22.0, rgba(INK, a));
        d.text(Layer::Scene, p + 42.0, ay + 5.0, 20.0, FontW::Black, white, "EditFly");
        for (i, ic) in ["settings", "book-open"].iter().enumerate() {
            let bx = w - p - 42.0 - i as f32 * 50.0;
            d.shadow(Layer::Under, bx, ay + 2.0, 42.0, 42.0, 21.0, 8.0, rgba(0x000000, 0.25 * a));
            d.glass(bx, ay - 4.0, 42.0, 42.0, 21.0, GlassStyle { opacity: a, ..GlassStyle::bar() });
            d.icon(Layer::Over, ic, bx + 11.0, ay + 7.0, 20.0, white);
            self.push_hit(bx, ay - 4.0, 42.0, 42.0, if i == 0 { Action::Tab(2) } else { Action::Soon });
        }
        // Headline.
        let hy = ay + 62.0;
        d.text(Layer::Scene, p, hy, 34.0, FontW::Black, white, "Buat sesuatu");
        d.text(Layer::Scene, p, hy + 40.0, 34.0, FontW::Black, white, "yang bergerak.");
        // New project card.
        let cy = hy + 100.0;
        let k = self.press_scale(Action::NewProject);
        let (cw, ch) = ((w - 2.0 * p) * k, 118.0 * k);
        let cx = (w - cw) / 2.0;
        d.shadow(Layer::Scene, cx, cy + 10.0, cw, ch, 26.0, 22.0, rgba(LIME, 0.18 * a));
        d.grad(Layer::Scene, cx, cy, cw, ch, 26.0, rgba(0xD4FF55, a), rgba(0xB4EE10, a));
        d.rect(Layer::Scene, cx + 20.0, cy + ch / 2.0 - 27.0, 54.0, 54.0, 16.0, rgba(INK, a));
        d.icon(Layer::Scene, "plus", cx + 34.0, cy + ch / 2.0 - 13.0, 26.0, rgba(LIME, a));
        d.text(Layer::Scene, cx + 90.0, cy + ch / 2.0 - 24.0, 21.0, FontW::Black, rgba(INK, a), "Proyek baru");
        d.text(Layer::Scene, cx + 90.0, cy + ch / 2.0 + 4.0, 13.5, FontW::Medium, rgba(INK, 0.72 * a), "Pilih foto & video untuk mulai edit");
        self.push_hit(cx, cy, cw, ch, Action::NewProject);
        // Quick actions.
        let ty = cy + 134.0;
        let tw = (w - 2.0 * p - 30.0) / 4.0;
        let tiles = [("layout-template", "Template", Action::Tab(1)), ("file-up", "Impor", Action::Import), ("rectangle-vertical", "Kanvas", Action::Soon), ("book-open", "Tutorial", Action::Soon)];
        for (i, (ic, label, act)) in tiles.iter().enumerate() {
            let tx = p + i as f32 * (tw + 10.0);
            let k = self.press_scale(*act);
            d.rect(Layer::Scene, tx + tw * (1.0 - k) / 2.0, ty, tw * k, 84.0 * k, 20.0, rgba(CARD, a));
            d.icon(Layer::Scene, ic, tx + tw / 2.0 - 12.0, ty + 18.0, 24.0, white);
            d.text_center(Layer::Scene, tx + tw / 2.0, ty + 52.0, 12.0, FontW::Bold, rgba(0xFFFFFF, 0.85 * a), label);
            self.push_hit(tx, ty, tw, 84.0, *act);
        }
        // Projects.
        let py = ty + 112.0;
        d.text(Layer::Scene, p, py, 22.0, FontW::Black, white, "Proyek");
        let ey = py + 40.0;
        let iy = if self.projects.is_empty() {
            d.rect(Layer::Scene, p, ey, w - 2.0 * p, 120.0, 22.0, rgba(CARD, a));
            d.text_center(Layer::Scene, w / 2.0, ey + 36.0, 16.0, FontW::Bold, white, "Belum ada proyek");
            d.text_center(Layer::Scene, w / 2.0, ey + 62.0, 13.0, FontW::Medium, rgba(MUTED, a), "Tekan \u{201C}Proyek baru\u{201D} atau coba template.");
            ey + 152.0
        } else {
            let cols = if w >= 560.0 { 3 } else { 2 };
            let cw = (w - 2.0 * p - 12.0 * (cols as f32 - 1.0)) / cols as f32;
            let chh = cw * 1.1;
            let tx = self.media.as_ref().map(|m| m.0.clone());
            let n = self.projects.len().min(12);
            for i in 0..n {
                let (x, y) = (p + (i % cols) as f32 * (cw + 12.0), ey + (i / cols) as f32 * (chh + 54.0));
                let pr = self.projects[i].clone();
                d.rect(Layer::Scene, x, y, cw, chh, 20.0, rgba(CARD, a));
                if let (Some(c), Some(tx)) = (pr.clips.first(), &tx) {
                    if let Some(t) = self.thumbs.get(&c.item, tx) {
                        editor::thumb_quad(d, Layer::Scene, editor::Rect::new(x, y, cw, chh), 20.0, t, a);
                    }
                }
                let dur = editor::fmt_time(pr.duration());
                let dw = d.measure(11.0, FontW::Bold, &dur) + 14.0;
                d.rect(Layer::Scene, x + 10.0, y + chh - 30.0, dw, 20.0, 10.0, rgba(0x000000, 0.55 * a));
                d.text(Layer::Scene, x + 17.0, y + chh - 27.0, 11.0, FontW::Bold, white, &dur);
                let armed = self.armed.is_some_and(|(j, t)| j == i && self.time - t < 3.0);
                d.rect(Layer::Scene, x + cw - 40.0, y + 8.0, 32.0, 32.0, 16.0, if armed { rgba(0xFF5A5A, a) } else { rgba(0x000000, 0.5 * a) });
                d.icon(Layer::Scene, "trash-2", x + cw - 33.0, y + 15.0, 18.0, white);
                let label = format!("{} {}", pr.clips.len(), crate::i18n::tr("klip"));
                d.text(Layer::Scene, x + 2.0, y + chh + 10.0, 14.0, FontW::Bold, white, &label);
                d.text(Layer::Scene, x + 2.0, y + chh + 30.0, 12.0, FontW::Medium, rgba(MUTED, a), &days_ago(pr.id));
                self.push_hit(x, y, cw, chh + 48.0, Action::Open(i));
                self.push_hit(x + cw - 46.0, y + 2.0, 44.0, 44.0, Action::Delete(i));
            }
            ey + n.div_ceil(cols) as f32 * (chh + 54.0) + 18.0
        };
        // Template picks (colour under the glass bar when scrolled).
        d.text(Layer::Scene, p, iy, 22.0, FontW::Black, white, "Coba template");
        let cw = (w - 2.0 * p - 12.0) / 2.0;
        for i in 0..self.tpls.len().min(4) {
            let x = p + (i % 2) as f32 * (cw + 12.0);
            let y = iy + 40.0 + (i / 2) as f32 * (cw * 1.25 + 52.0);
            self.template_card(d, x, y, cw, i, a);
        }
        iy + 40.0 + 2.0 * (cw * 1.25 + 52.0) - y0 + self.top
    }

    fn template_card(&mut self, d: &mut Draw, x: f32, y: f32, w: f32, i: usize, a: f32) {
        let h = w * 1.25;
        let Some((name, sub, p)) = self.tpls.get(i).cloned() else { return };
        let (c1, c2) = TPL_COLORS[name.bytes().fold(7usize, |h, b| h.wrapping_mul(31).wrapping_add(b as usize)) % TPL_COLORS.len()];
        let k = self.press_scale(Action::Template(i));
        let (x2, y2, w2, h2) = (x + w * (1.0 - k) / 2.0, y + h * (1.0 - k) / 2.0, w * k, h * k);
        d.grad(Layer::Scene, x2, y2, w2, h2, 20.0, rgba(c1, a), rgba(c2, a));
        // Slot frames: one card per photo the template asks for.
        let slots = p.clips.iter().filter(|c| c.slot).count().clamp(1, 3);
        for s in 0..slots {
            let o = s as f32 * 10.0;
            d.rect(Layer::Scene, x2 + w2 * 0.2 + o, y2 + h2 * 0.16 + o, w2 * 0.6, h2 * 0.5, 14.0, rgba(0xFFFFFF, (0.14 + 0.06 * s as f32) * a));
        }
        d.icon(Layer::Scene, if p.music.is_some() { "music" } else { "image" }, x2 + w2 / 2.0 - 12.0, y2 + h2 * 0.36, 24.0, rgba(0xFFFFFF, 0.9 * a));
        let len = fmt_len(p.duration());
        let lw = d.measure(11.0, FontW::Bold, &len) + 16.0;
        d.rect(Layer::Scene, x2 + 12.0, y2 + h2 - 30.0, lw, 20.0, 10.0, rgba(0x000000, 0.35 * a));
        d.text(Layer::Scene, x2 + 20.0, y2 + h2 - 27.0, 11.0, FontW::Bold, rgba(0xFFFFFF, a), &len);
        d.text(Layer::Scene, x + 2.0, y + h + 10.0, 14.5, FontW::Bold, rgba(0xFFFFFF, a), &name);
        d.text(Layer::Scene, x + 2.0, y + h + 30.0, 12.0, FontW::Medium, rgba(MUTED, a), &sub);
        self.push_hit(x, y, w, h + 46.0, Action::Template(i));
    }

    fn templates(&mut self, d: &mut Draw, y0: f32, a: f32) -> f32 {
        let (w, p) = (self.w, 16.0);
        let white = rgba(0xFFFFFF, a);
        d.text(Layer::Scene, p, y0 + 18.0, 34.0, FontW::Black, white, "Template");
        let cy = y0 + 72.0;
        for (i, l) in d.wrap(13.0, FontW::Medium, "Ketuk template, pilih fotomu, langsung jadi. Impor .preset lewat file manager.", w - 2.0 * p).iter().take(2).enumerate() {
            d.text(Layer::Scene, p, cy - 2.0 + 17.0 * i as f32, 13.0, FontW::Medium, rgba(MUTED, a), l);
        }
        let n = self.tpls.len();
        let cw = (w - 2.0 * p - 12.0) / 2.0;
        let gy = cy + 40.0;
        for i in 0..n {
            let x = p + (i % 2) as f32 * (cw + 12.0);
            let y = gy + (i / 2) as f32 * (cw * 1.25 + 60.0);
            self.template_card(d, x, y, cw, i, a);
        }
        gy + n.div_ceil(2) as f32 * (cw * 1.25 + 60.0) - y0 + self.top
    }

    fn settings(&mut self, d: &mut Draw, y0: f32, a: f32) -> f32 {
        let (w, p) = (self.w, 16.0);
        let white = rgba(0xFFFFFF, a);
        d.text(Layer::Scene, p, y0 + 18.0, 34.0, FontW::Black, white, "Pengaturan");
        let lang = crate::i18n::name().to_string();
        let groups: [(&str, Vec<(&'static str, &str, String, Action)>); 3] = [
            ("Tampilan", vec![("languages", "Bahasa", lang, Action::Lang)]),
            ("File", vec![("file-up", "Impor .preset / .efek / lagu", String::new(), Action::Import), ("layout-template", "Template tersimpan", format!("{}", self.tpls.len()), Action::Tab(1))]),
            ("Tentang", vec![("info", "EditFly", format!("{} · GPL-3.0", crate::update::VERSION), Action::Soon), ("star", "Kontributor", "RanPray · Claude".into(), Action::Soon), ("sparkles", "Dibuat dengan", "Rust + wgpu".into(), Action::Soon),
                ("rotate-cw", if self.update.is_some() { "Unduh update" } else { "Periksa update" }, match &self.update { Some((v, _)) => format!("{v} {}", crate::i18n::tr("tersedia")), None if self.checking => crate::i18n::tr("Memeriksa…").to_string(), None => crate::update::VERSION.to_string() }, Action::Update)]),
        ];
        let mut y = y0 + 76.0;
        for (title, rows) in groups.iter() {
            d.text(Layer::Scene, p + 4.0, y, 12.0, FontW::Bold, rgba(MUTED, a), &crate::i18n::tr(title).to_uppercase());
            y += 24.0;
            let gh = rows.len() as f32 * 56.0;
            d.rect(Layer::Scene, p, y, w - 2.0 * p, gh, 20.0, rgba(CARD, a));
            for (i, (ic, label, value, act)) in rows.iter().enumerate() {
                let ry = y + i as f32 * 56.0;
                if i > 0 { d.rect(Layer::Scene, p + 52.0, ry, w - 2.0 * p - 52.0, 1.0, 0.0, rgba(0xFFFFFF, 0.06 * a)); }
                d.icon(Layer::Scene, ic, p + 16.0, ry + 17.0, 22.0, rgba(LIME, a));
                d.text(Layer::Scene, p + 52.0, ry + 18.0, 15.0, FontW::Bold, white, label);
                let vw = d.measure(13.5, FontW::Medium, value);
                d.text(Layer::Scene, w - p - 36.0 - vw, ry + 19.0, 13.5, FontW::Medium, rgba(MUTED, a), value);
                d.icon(Layer::Scene, "chevron-right", w - p - 30.0, ry + 18.0, 18.0, rgba(MUTED, a));
                self.push_hit(p, ry, w - 2.0 * p, 56.0, *act);
            }
            y += gh + 26.0;
            if rows.iter().any(|r| r.3 == Action::Lang) && self.lang_open {
                let lh = crate::i18n::LANGS.len() as f32 * 48.0;
                d.rect(Layer::Scene, p, y - 16.0, w - 2.0 * p, lh, 20.0, rgba(CARD, a));
                for (k, (_, nm)) in crate::i18n::LANGS.iter().enumerate() {
                    let ry = y - 16.0 + k as f32 * 48.0;
                    let on = crate::i18n::current() == k;
                    d.text(Layer::Scene, p + 20.0, ry + 15.0, 15.0, FontW::Bold, if on { rgba(LIME, a) } else { white }, nm);
                    if on { d.icon(Layer::Scene, "check", w - p - 36.0, ry + 14.0, 20.0, rgba(LIME, a)); }
                    self.push_hit(p, ry, w - 2.0 * p, 48.0, Action::SetLang(k));
                }
                y += lh + 10.0;
            }
        }
        y - y0 + self.top
    }
}

/// 0..1 with a small spring overshoot near the end.
fn spring_curve(t: f32) -> f32 { 1.0 - (-6.0 * t).exp() * (9.0 * t).cos() }

/// "Hari ini", "Kemarin" or "N hari lalu" from a project id (its creation time in ms).
fn days_ago(id: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(id);
    match now.saturating_sub(id) / 86_400_000 {
        0 => crate::i18n::tr("Hari ini").to_string(),
        1 => crate::i18n::tr("Kemarin").to_string(),
        n => format!("{} {}", n, crate::i18n::tr("hari lalu")),
    }
}

fn mix(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, a[3] + (b[3] - a[3]) * t]
}

const TPL_COLORS: [(u32, u32); 8] = [(0xFF4D5E, 0x6A1B9A), (0x00C6FF, 0x0072FF), (0xF7971E, 0xFFD200), (0x8E2DE2, 0x4A00E0), (0x11998E, 0x38EF7D), (0xFC466B, 0x3F5EFB), (0xC94B4B, 0x4B134F), (0xC8FF2E, 0x2ED1B0)];

fn fmt_len(t: f64) -> String { format!("{}:{:02}", (t / 60.0) as u32, (t % 60.0).round() as u32) }

fn now_id() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(1) }

/// File name from user text: letters, digits, space, dash and underscore only.
fn safe_name(s: &str) -> String {
    let n: String = s.chars().filter(|c| c.is_alphanumeric() || " -_".contains(*c)).take(40).collect();
    if n.trim().is_empty() { "EditFly".into() } else { n.trim().to_string() }
}

/// The user's own effect stacks (`.efek` files saved or imported into the app).
fn load_efek() -> Vec<crate::fx::Saved> {
    let Ok(rd) = std::fs::read_dir(crate::data_dir().join("effects")) else { return Vec::new() };
    rd.flatten().filter_map(|e| crate::fx::efek_parse(&std::fs::read_to_string(e.path()).ok()?)).collect()
}

/// Built-in templates, then imported ones.
fn all_templates() -> Vec<(String, String, Project)> {
    let mut v: Vec<(String, String, Project)> = crate::preset::builtin_templates().into_iter().map(|(n, p)| (crate::i18n::tr(n).to_string(), crate::preset::describe(&p), p)).collect();
    v.extend(crate::preset::load_templates().into_iter().map(|(n, p)| { let d = crate::preset::describe(&p); (n, d, p) }));
    v
}

