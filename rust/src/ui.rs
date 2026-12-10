//! Screens, layout, touch input and spring animation. Everything is laid out in dp and scaled to pixels
//! when pushed into the frame.
use crate::atlas::{Atlas, FontW};
use crate::gfx::{Frame, Glass, Quad};

pub const BG: u32 = 0x0F0F11;
const CARD: u32 = 0x1A1A1F;
const LIME: u32 = 0xC8FF2E;
const INK: u32 = 0x0F0F11;
const MUTED: u32 = 0x8B8B94;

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
    glyphs: Vec<(f32, f32, crate::atlas::Glyph)>,
}

impl<'a> Draw<'a> {
    pub fn new(atlas: &'a mut Atlas, s: f32) -> Self {
        Draw { f: Frame { clear: rgba(BG, 1.0), ..Default::default() }, atlas, s, glyphs: Vec::new() }
    }
    fn list(&mut self, l: Layer) -> &mut Vec<Quad> {
        match l { Layer::Scene => &mut self.f.scene, Layer::Under => &mut self.f.under, Layer::Over => &mut self.f.over }
    }
    fn px(&self, x: f32, y: f32, w: f32, h: f32) -> [f32; 4] { [x * self.s, y * self.s, w * self.s, h * self.s] }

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
        let w = self.atlas.layout(f, px * s, t, x * s, y * s + self.atlas.ascent(f, px * s), &mut g);
        for (gx, gy, gl) in &g {
            let q = Quad { rect: [gx + gl.ox, gy + gl.oy, gl.w, gl.h], uv: gl.uv, color: c, params: [0.0, 1.0, 0.0, 0.0], ..Default::default() };
            self.list(l).push(q);
        }
        self.glyphs = g;
        w / s
    }
    pub fn measure(&self, px: f32, f: FontW, t: &str) -> f32 { self.atlas.measure(f, px * self.s, crate::i18n::tr(t)) / self.s }
    pub fn text_center(&mut self, l: Layer, cx: f32, y: f32, px: f32, f: FontW, c: [f32; 4], t: &str) {
        let w = self.measure(px, f, t);
        self.text(l, cx - w / 2.0, y, px, f, c, t);
    }
    pub fn icon(&mut self, l: Layer, name: &'static str, x: f32, y: f32, size: f32, c: [f32; 4]) {
        let g = self.atlas.icon(name, size * self.s);
        let q = Quad { rect: [(x * self.s).round(), (y * self.s).round(), g.w, g.h], uv: g.uv, color: c, params: [0.0, 1.0, 0.0, 0.0], ..Default::default() };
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
pub enum Action { Tab(usize), NewProject, Soon }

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
}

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
        }
    }

    /// Advances animations; returns true while anything still moves.
    pub fn update(&mut self, dt: f32) -> bool {
        self.time += dt as f64;
        let mut m = self.lens.step(dt) | self.press.step(dt) | self.compact.step(dt) | self.fade.step(dt);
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
            Action::NewProject | Action::Soon => self.toast = Some(("Editor sedang dipindah ke Rust — segera hadir".into(), 2.2)),
        }
    }

    // ---------- Drawing ----------

    pub fn build(&mut self, d: &mut Draw) {
        self.hits.clear();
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

        // Status bar area: content fades out under it instead of colliding with the clock and battery.
        d.grad(Layer::Over, 0.0, 0.0, self.w, self.top + 18.0, 0.0, rgba(BG, 1.0), rgba(BG, 0.0));

        self.tab_bar(d);
        if let Some((msg, t)) = &self.toast {
            let a = (t * 4.0).min(1.0);
            let w = d.measure(13.5, FontW::Bold, msg) + 36.0;
            let x = (self.w - w) / 2.0;
            let y = self.top + 10.0 - (1.0 - a) * 16.0;
            d.shadow(Layer::Under, x, y + 4.0, w, 40.0, 20.0, 12.0, rgba(0x000000, 0.35 * a));
            d.glass(x, y, w, 40.0, 20.0, GlassStyle { opacity: a, ..GlassStyle::bar() });
            let msg = msg.clone();
            d.text_center(Layer::Over, self.w / 2.0, y + 12.0, 13.5, FontW::Bold, rgba(0xFFFFFF, a), &msg);
        }
    }

    fn push_hit(&mut self, x: f32, y: f32, w: f32, h: f32, a: Action) { self.hits.push(Hit { x, y, w, h, a }); }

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
        let tiles = [("layout-template", "Template", Action::Tab(1)), ("file-up", "Impor", Action::Soon), ("rectangle-vertical", "Kanvas", Action::Soon), ("book-open", "Tutorial", Action::Soon)];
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
        d.rect(Layer::Scene, p, ey, w - 2.0 * p, 120.0, 22.0, rgba(CARD, a));
        d.text_center(Layer::Scene, w / 2.0, ey + 36.0, 16.0, FontW::Bold, white, "Belum ada proyek");
        d.text_center(Layer::Scene, w / 2.0, ey + 62.0, 13.0, FontW::Medium, rgba(MUTED, a), "Tekan \u{201C}Proyek baru\u{201D} atau coba template.");
        // Template picks (colour under the glass bar when scrolled).
        let iy = ey + 152.0;
        d.text(Layer::Scene, p, iy, 22.0, FontW::Black, white, "Coba template");
        let cards = templates();
        let cw = (w - 2.0 * p - 12.0) / 2.0;
        for (i, t) in cards.iter().take(4).enumerate() {
            let x = p + (i % 2) as f32 * (cw + 12.0);
            let y = iy + 40.0 + (i / 2) as f32 * (cw * 1.25 + 52.0);
            self.template_card(d, x, y, cw, t, a);
        }
        iy + 40.0 + 2.0 * (cw * 1.25 + 52.0) - y0 + self.top
    }

    fn template_card(&mut self, d: &mut Draw, x: f32, y: f32, w: f32, t: &Tpl, a: f32) {
        let h = w * 1.25;
        let k = self.press_scale(Action::Soon);
        let _ = k;
        d.grad(Layer::Scene, x, y, w, h, 20.0, rgba(t.c1, a), rgba(t.c2, a));
        // Simple motion marks so each thumbnail reads as an edit, not a flat swatch.
        d.rect(Layer::Scene, x + w * 0.18, y + h * 0.2, w * 0.64, h * 0.42, 14.0, rgba(0xFFFFFF, 0.16 * a));
        d.ring(Layer::Scene, x + w * 0.12, y + h * 0.15, w * 0.76, h * 0.52, 18.0, 2.0, rgba(0xFFFFFF, 0.28 * a));
        d.rect(Layer::Scene, x + 12.0, y + h - 30.0, 46.0, 20.0, 10.0, rgba(0x000000, 0.35 * a));
        d.text(Layer::Scene, x + 20.0, y + h - 27.0, 11.0, FontW::Bold, rgba(0xFFFFFF, a), t.len);
        d.text(Layer::Scene, x + 2.0, y + h + 10.0, 14.5, FontW::Bold, rgba(0xFFFFFF, a), t.name);
        d.text(Layer::Scene, x + 2.0, y + h + 30.0, 12.0, FontW::Medium, rgba(MUTED, a), t.sub);
        self.push_hit(x, y, w, h, Action::Soon);
    }

    fn templates(&mut self, d: &mut Draw, y0: f32, a: f32) -> f32 {
        let (w, p) = (self.w, 16.0);
        let white = rgba(0xFFFFFF, a);
        d.text(Layer::Scene, p, y0 + 18.0, 34.0, FontW::Black, white, "Template");
        let mut cx = p;
        let cy = y0 + 72.0;
        for (i, chip) in ["Semua", "Velocity", "Beat", "Slideshow", "Teks"].iter().enumerate() {
            let cw = d.measure(13.0, FontW::Bold, chip) + 28.0;
            if i == 0 {
                d.rect(Layer::Scene, cx, cy, cw, 34.0, 17.0, rgba(0xFFFFFF, a));
                d.text_center(Layer::Scene, cx + cw / 2.0, cy + 9.0, 13.0, FontW::Bold, rgba(INK, a), chip);
            } else {
                d.rect(Layer::Scene, cx, cy, cw, 34.0, 17.0, rgba(CARD, a));
                d.text_center(Layer::Scene, cx + cw / 2.0, cy + 9.0, 13.0, FontW::Bold, rgba(0xFFFFFF, 0.85 * a), chip);
            }
            cx += cw + 8.0;
        }
        let cards = templates();
        let cw = (w - 2.0 * p - 12.0) / 2.0;
        let gy = cy + 54.0;
        for (i, t) in cards.iter().enumerate() {
            let x = p + (i % 2) as f32 * (cw + 12.0);
            let y = gy + (i / 2) as f32 * (cw * 1.25 + 60.0);
            self.template_card(d, x, y, cw, t, a);
        }
        gy + cards.len().div_ceil(2) as f32 * (cw * 1.25 + 60.0) - y0 + self.top
    }

    fn settings(&mut self, d: &mut Draw, y0: f32, a: f32) -> f32 {
        let (w, p) = (self.w, 16.0);
        let white = rgba(0xFFFFFF, a);
        d.text(Layer::Scene, p, y0 + 18.0, 34.0, FontW::Black, white, "Pengaturan");
        let groups: [(&str, &[(&'static str, &str, &str)]); 3] = [
            ("Tampilan", &[("languages", "Bahasa", "Ikuti HP"), ("sparkles", "Kaca", "Sedang"), ("film", "Kurangi gerakan", "Mati")]),
            ("Ekspor", &[("film", "Resolusi default", "1080p"), ("scissors", "Frame rate", "30 fps")]),
            ("Tentang", &[("info", "EditFly 1.0.0", "GPL-3.0"), ("star", "Kontributor", "RanPray · Claude"), ("sparkles", "Dibuat dengan", "Rust + wgpu")]),
        ];
        let mut y = y0 + 76.0;
        for (title, rows) in groups.iter() {
            d.text(Layer::Scene, p + 4.0, y, 12.0, FontW::Bold, rgba(MUTED, a), &crate::i18n::tr(title).to_uppercase());
            y += 24.0;
            let gh = rows.len() as f32 * 56.0;
            d.rect(Layer::Scene, p, y, w - 2.0 * p, gh, 20.0, rgba(CARD, a));
            for (i, (ic, label, value)) in rows.iter().enumerate() {
                let ry = y + i as f32 * 56.0;
                if i > 0 { d.rect(Layer::Scene, p + 52.0, ry, w - 2.0 * p - 52.0, 1.0, 0.0, rgba(0xFFFFFF, 0.06 * a)); }
                d.icon(Layer::Scene, ic, p + 16.0, ry + 17.0, 22.0, rgba(LIME, a));
                d.text(Layer::Scene, p + 52.0, ry + 18.0, 15.0, FontW::Bold, white, label);
                let vw = d.measure(13.5, FontW::Medium, value);
                d.text(Layer::Scene, w - p - 36.0 - vw, ry + 19.0, 13.5, FontW::Medium, rgba(MUTED, a), value);
                d.icon(Layer::Scene, "chevron-right", w - p - 30.0, ry + 18.0, 18.0, rgba(MUTED, a));
                self.push_hit(p, ry, w - 2.0 * p, 56.0, Action::Soon);
            }
            y += gh + 26.0;
        }
        y - y0 + self.top
    }
}

fn mix(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, a[3] + (b[3] - a[3]) * t]
}

struct Tpl { name: &'static str, sub: &'static str, len: &'static str, c1: u32, c2: u32 }

fn templates() -> [Tpl; 8] {
    [
        Tpl { name: "Velocity Beat", sub: "3 foto · musik", len: "0:08", c1: 0xFF4D5E, c2: 0x6A1B9A },
        Tpl { name: "Neon Glow", sub: "1 video", len: "0:06", c1: 0x00C6FF, c2: 0x0072FF },
        Tpl { name: "Slideshow Halus", sub: "5 foto", len: "0:12", c1: 0xF7971E, c2: 0xFFD200 },
        Tpl { name: "Glitch Pop", sub: "2 foto", len: "0:05", c1: 0x8E2DE2, c2: 0x4A00E0 },
        Tpl { name: "Teks Kinetik", sub: "teks saja", len: "0:07", c1: 0x11998E, c2: 0x38EF7D },
        Tpl { name: "Zoom Wajah", sub: "1 foto · AI", len: "0:04", c1: 0xFC466B, c2: 0x3F5EFB },
        Tpl { name: "Retro VHS", sub: "1 video", len: "0:10", c1: 0xC94B4B, c2: 0x4B134F },
        Tpl { name: "Gepeng Pelan", sub: "1 foto", len: "0:03", c1: 0xC8FF2E, c2: 0x2ED1B0 },
    ]
}
