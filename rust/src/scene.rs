//! Turns a project at one moment into compositor layers. Preview and export both call `build`, so the
//! two can never drift apart.
use crate::comp::DrawLayer;
use crate::project::{self, Clip, OKind, Project};

pub const K_CLIP: u64 = 1 << 60;
pub const K_MASK: u64 = 2 << 60;
pub const K_TEXT: u64 = 3 << 60;
pub const K_MARK: u64 = 4 << 60;

pub fn clip_key(id: i64) -> u64 { K_CLIP | (id as u64 & 0x0FFF_FFFF_FFFF_FFFF) }
pub fn mask_key(id: i64) -> u64 { K_MASK | (id as u64 & 0x0FFF_FFFF_FFFF_FFFF) }

/// A picture the caller must give the compositor (if it does not have it yet) before rendering.
pub enum Need { Text { key: u64, kind: OKind, px: f32 }, Mark { key: u64, px: f32 }, Model { key: u64, file: String, px: f32, rx: f32, ry: f32 } }

pub struct Built {
    pub layers: Vec<DrawLayer>,
    pub needs: Vec<Need>,
    /// Main-track clip on screen and its source time.
    pub clip: Option<(usize, f64)>,
}

/// Extra room around a layer for effects that draw outside it, in output pixels.
fn margin(c_fx: &[crate::fx::Fx], refs: f32) -> f32 {
    let mut m: f32 = 0.0;
    for e in c_fx {
        let g = |k| e.get(k);
        m = m.max(match e.spec().id {
            "glow" => g("radius"),
            "shadow" => g("blur") + g("dist"),
            "stroke" => g("width"),
            _ => 0.0,
        });
    }
    m * refs
}

fn fill(l: &mut DrawLayer, xf: &project::Xform, cam: &[[f32; 4]; 2], cx: f32, cy: f32, fw: f32, fh: f32, fx: &[crate::fx::Fx], w: u32, h: u32, lt: f64) {
    let refs = w.min(h) as f32 / 1080.0;
    let short = w.min(h) as f32;
    l.u.p3 = [xf.rx, xf.ry, xf.z * short, 1.5 * w.max(h) as f32];
    l.u.cam = cam[0];
    l.u.cam2 = cam[1];
    let m = crate::fx::Motion { dx: 0.0, dy: 0.0, scale: 1.0, sx: 1.0, sy: 1.0, rot: 0.0, opacity: 1.0, white: xf.white, punch: xf.punch, pin: 0.0, fill: 0.0, over: 0.0 };
    let (n, packed) = crate::fx::pack(fx, &m);
    l.u.xf = [cx, cy, fw, fh];
    l.u.xf2 = [xf.rot, xf.opacity, xf.white, margin(fx, refs)];
    l.u.outp = [w as f32, h as f32, refs, lt as f32];
    l.u.grade2[1] = n as f32;
    l.u.fx = packed;
}

/// Motion-blur vector in layer uv: where the layer centre was `shutter / 30` s ago, if the effect is on.
fn motion_blur(c: &Clip, lt: f64, aspect: f32, xf: &project::Xform, iw: f32, ih: f32, sw: f32, sh: f32) -> [f32; 2] {
    let Some(e) = c.fx.iter().find(|e| e.spec().id == "motionblur") else { return [0.0; 2] };
    let prev = project::transform(c, (lt - e.get("shutter") as f64 / 30.0).max(0.0), aspect);
    let (cx0, cy0, _, _) = project::place(iw, ih, sw, sh, &prev);
    let (cx1, cy1, fw, fh) = project::place(iw, ih, sw, sh, xf);
    let (dx, dy) = (cx1 - cx0, cy1 - cy0);
    let (s, co) = (-xf.rot).sin_cos();
    [(dx * co - dy * s) / fw.max(1.0), (dx * s + dy * co) / fh.max(1.0)]
}

pub fn build(p: &Project, t: f64, w: u32, h: u32, watermark: bool) -> Built {
    let (sw, sh) = (w as f32, h as f32);
    let aspect = sw / sh.max(1.0);
    let short = w.min(h) as f32;
    let mut layers = Vec::new();
    let mut needs = Vec::new();
    let mut clip = None;
    // 3D camera uniforms shared by every clip and overlay layer.
    let cam = match project::camera(p, t) {
        Some(k) => [[k.d3[0].to_radians(), k.d3[1].to_radians(), k.scale, k.rot], [k.x * sw, k.y * sh, k.d3[2] * short, 0.0]],
        None => [[0.0; 4]; 2],
    };
    if let Some((ci, lt)) = p.at(t) {
        let c = &p.clips[ci];
        let st = c.src_time(lt);
        clip = Some((ci, st));
        let (iw, ih) = c.size();
        let key = clip_key(c.item.id);
        let win = c.uv_window();
        let xf = project::transform(c, lt, aspect);
        if p.bg_blur > 0.0 {
            // Blurred, darkened copy filling the frame behind the clip (CapCut's canvas blur).
            let k = (sw / iw.max(1.0)).max(sh / ih.max(1.0)) * 1.08;
            let mut b = DrawLayer::new(key);
            b.u.xf = [sw / 2.0, sh / 2.0, iw * k, ih * k];
            b.u.xf2 = [0.0, xf.opacity, 0.0, 0.0];
            b.u.crop = win;
            b.u.outp = [sw, sh, short / 1080.0, lt as f32];
            b.u.grade2[1] = 1.0;
            b.u.fx[0] = [crate::fx::GPU_BGBLUR as f32, p.bg_blur, 0.2, 0.0];
            layers.push(b);
        }
        let (cx, cy, fw, fh) = project::place(iw, ih, sw, sh, &xf);
        let mut l = DrawLayer::new(key);
        fill(&mut l, &xf, &cam, cx, cy, fw, fh, &c.fx, w, h, lt);
        l.u.crop = win;
        let f = c.filter;
        l.u.grade = [f.bright, f.contrast, f.sat, f.warm];
        l.u.grade2[0] = f.vig;
        let mb = motion_blur(c, lt, aspect, &xf, iw, ih, sw, sh);
        l.u.grade2[2] = mb[0];
        l.u.grade2[3] = mb[1];
        if c.ai.cutout {
            l.mask = Some((mask_key(c.item.id), 0.5, 0.3));
            l.u.mask = [1.0, 0.5, 0.3, 0.0];
        }
        if let Some(b) = c.face_at(st as f32) {
            l.u.face = b;
            l.u.face2 = [if c.ai.face == 2 { 1.0 } else { 0.0 }, c.ai.face_amt, 0.0, 0.0];
        }
        layers.push(l);
    }
    for o in &p.overlays {
        if t < o.start || t >= o.end() { continue; }
        let lt = t - o.start;
        let xf = project::transform_overlay(o, lt, aspect);
        let px = match &o.kind { OKind::Text(s) => s.size * short, OKind::Sticker(_) => 0.16 * short, OKind::Model(_) => 0.55 * short }.round().clamp(6.0, 768.0);
        // A 3D model turns inside its picture (layer tilt plus camera orbit, whole degrees so frames reuse it);
        // the picture itself then stays flat.
        let mut xf = xf;
        let key = if let OKind::Model(file) = &o.kind {
            let (rx, ry) = ((xf.rx.to_degrees() - cam[0][0].to_degrees()).round(), (xf.ry.to_degrees() - cam[0][1].to_degrees()).round());
            (xf.rx, xf.ry) = (0.0, 0.0);
            let key = crate::model::key(file, px as u32, rx as i32, ry as i32);
            needs.push(Need::Model { key, file: file.clone(), px, rx, ry });
            key
        } else {
            let key = crate::text::key(&o.kind, px as u32);
            needs.push(Need::Text { key, kind: o.kind.clone(), px });
            key
        };
        // Size is filled in by the caller once the picture exists (see `size_layers`).
        let mut l = DrawLayer::new(key);
        fill(&mut l, &xf, &cam, sw / 2.0 + xf.x * sw, sh / 2.0 + xf.y * sh, xf.scale * xf.sx, xf.scale * xf.sy, &o.fx, w, h, lt);
        // 3D text: copies stepping back along the layer's normal, tinted, form the extruded sides.
        if let Some(e) = o.fx.iter().find(|e| e.spec().id == "extrude") {
            let depth = e.get("depth") * short / 1080.0;
            let n = (depth / 1.5).ceil().clamp(2.0, 32.0) as usize;
            let c = crate::fx::rgb(e.c[0]);
            for i in (1..=n).rev() {
                let mut s = l.clone();
                s.u.cam2[3] = depth * i as f32 / n as f32;
                s.u.side = [c[0], c[1], c[2], e.get("shade")];
                s.u.grade2[1] = 0.0;
                layers.push(s);
            }
        }
        layers.push(l);
    }
    if watermark {
        let px = (short * 0.045).max(14.0).round();
        let key = K_MARK | px as u64;
        needs.push(Need::Mark { key, px });
        let mut l = DrawLayer::new(key);
        l.u.xf = [-1.0, -1.0, 1.0, 1.0]; // placed by `size_layers`
        l.u.xf2 = [0.0, 0.85, 0.0, 0.0];
        l.u.outp = [sw, sh, short / 1080.0, t as f32];
        layers.push(l);
    }
    Built { layers, needs, clip }
}

/// Text, sticker and watermark layers carry a scale in xf[2..4] until their picture size is known;
/// this turns it into pixels (and places the watermark bottom right).
pub fn size_layers(layers: &mut [DrawLayer], size_of: impl Fn(u64) -> Option<(u32, u32)>) {
    for l in layers.iter_mut() {
        let kind = l.tex & (0xF << 60);
        if kind != K_TEXT && kind != K_MARK { continue; }
        let Some((tw, th)) = size_of(l.tex) else { l.u.xf2[1] = 0.0; continue };
        if kind == K_MARK {
            let m = th as f32 * 0.6;
            l.u.xf = [l.u.outp[0] - m - tw as f32 / 2.0, l.u.outp[1] - m - th as f32 / 2.0, tw as f32, th as f32];
        } else {
            l.u.xf[2] *= tw as f32;
            l.u.xf[3] *= th as f32;
        }
    }
}
