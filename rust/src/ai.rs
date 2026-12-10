//! On-device AI, fully offline: face detection (YuNet), person segmentation (PP-HumanSeg), auto
//! enhance and scene-cut detection. Models run on the CPU with tract; see `assets/models/README.md`.
use crate::media::Image;
use crate::project::Filter;
use std::sync::{Arc, OnceLock};
use tract_onnx::prelude::*;

type Plan = Arc<TypedSimplePlan>;

static FACE: &[u8] = include_bytes!("../assets/models/face_yunet.onnx");
static PERSON: &[u8] = include_bytes!("../assets/models/person_pphumanseg.onnx");
static UPSCALE: &[u8] = include_bytes!("../assets/models/upscale_quicksrnet_x4.onnx");
/// QuickSRNet takes fixed 128 px tiles and returns them 4x larger.
const SR_IN: usize = 128;
const SR_PAD: usize = 8;
const FACE_IN: usize = 640;
const SEG_IN: usize = 192;

fn load(bytes: &[u8], shape: [usize; 4]) -> Option<Plan> {
    let r = (|| -> TractResult<Plan> {
        let mut m = tract_onnx::onnx().model_for_read(&mut &bytes[..])?;
        m.set_input_fact(0, f32::fact(shape).into())?;
        m.into_optimized()?.into_runnable()
    })();
    r.map_err(|e| log::warn!("ai model: {e:?}")).ok()
}

fn face_plan() -> Option<&'static Plan> {
    static P: OnceLock<Option<Plan>> = OnceLock::new();
    P.get_or_init(|| load(FACE, [1, 3, FACE_IN, FACE_IN])).as_ref()
}
fn seg_plan() -> Option<&'static Plan> {
    static P: OnceLock<Option<Plan>> = OnceLock::new();
    P.get_or_init(|| load(PERSON, [1, 3, SEG_IN, SEG_IN])).as_ref()
}

fn sr_plan() -> Option<&'static Plan> {
    static P: OnceLock<Option<Plan>> = OnceLock::new();
    P.get_or_init(|| load(UPSCALE, [1, 3, SR_IN, SR_IN])).as_ref()
}

/// AI upscale (QuickSRNet, 4x) towards `target` px on the long side, e.g. 960x540 to 3840x2160.
/// Larger inputs are first shrunk to target/4 so the result lands near the target. Runs in overlapping
/// tiles; returns None when the picture is already big enough or the model is missing.
pub fn upscale(img: &Image, target: u32) -> Option<Image> {
    let long = img.w.max(img.h);
    if long == 0 || long as f32 >= target as f32 * 0.9 { return None; }
    let plan = sr_plan()?;
    let k = ((target as f32 / 4.0) / long as f32).min(1.0);
    let (iw, ih) = (((img.w as f32 * k) as usize).max(1), ((img.h as f32 * k) as usize).max(1));
    let src: Vec<[f32; 3]> = (0..iw * ih).map(|i| {
        let (x, y) = (i % iw, i / iw);
        let p = sample(img, (x as f32 + 0.5) / iw as f32, (y as f32 + 0.5) / ih as f32);
        [p[0] / 255.0, p[1] / 255.0, p[2] / 255.0]
    }).collect();
    let (ow, oh) = (iw * 4, ih * 4);
    let mut rgba = vec![255u8; ow * oh * 4];
    let step = SR_IN - 2 * SR_PAD;
    let mut ty = 0;
    loop {
        let mut tx = 0;
        loop {
            // Tile origin, padded so every tile sees its neighbours (no seams); edges repeat pixels.
            let (x0, y0) = (tx as isize - SR_PAD as isize, ty as isize - SR_PAD as isize);
            let input = tract_ndarray::Array4::from_shape_fn((1, 3, SR_IN, SR_IN), |(_, c, y, x)| {
                let sx = (x0 + x as isize).clamp(0, iw as isize - 1) as usize;
                let sy = (y0 + y as isize).clamp(0, ih as isize - 1) as usize;
                src[sy * iw + sx][c]
            });
            let out = plan.run(tvec!(Tensor::from(input).into())).ok()?;
            let o = out[0].to_plain_array_view::<f32>().ok()?;
            for y in SR_PAD * 4..(SR_PAD + step) * 4 {
                let gy = ty * 4 + y - SR_PAD * 4;
                if gy >= oh { break; }
                for x in SR_PAD * 4..(SR_PAD + step) * 4 {
                    let gx = tx * 4 + x - SR_PAD * 4;
                    if gx >= ow { break; }
                    let d = (gy * ow + gx) * 4;
                    for c in 0..3 { rgba[d + c] = (o[[0, c, y, x]].clamp(0.0, 1.0) * 255.0 + 0.5) as u8; }
                }
            }
            tx += step;
            if tx >= iw { break; }
        }
        ty += step;
        if ty >= ih { break; }
    }
    Some(Image { w: ow as u32, h: oh as u32, rgba })
}

/// Bilinear sample of `img` at normalised (u, v), RGB 0..255.
fn sample(img: &Image, u: f32, v: f32) -> [f32; 3] {
    let x = (u * img.w as f32 - 0.5).clamp(0.0, (img.w - 1) as f32);
    let y = (v * img.h as f32 - 0.5).clamp(0.0, (img.h - 1) as f32);
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(img.w as usize - 1), (y0 + 1).min(img.h as usize - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let w = img.w as usize;
    let p = |x: usize, y: usize, c: usize| img.rgba[(y * w + x) * 4 + c] as f32;
    [0, 1, 2].map(|c| (p(x0, y0, c) * (1.0 - fx) + p(x1, y0, c) * fx) * (1.0 - fy) + (p(x0, y1, c) * (1.0 - fx) + p(x1, y1, c) * fx) * fy)
}

/// Faces in `img`, best first: (score, cx, cy, w, h) in normalised image coordinates.
pub fn faces(img: &Image) -> Vec<[f32; 5]> {
    let Some(plan) = face_plan() else { return Vec::new() };
    if img.w == 0 || img.h == 0 { return Vec::new(); }
    // Letterbox into the square input so faces keep their shape.
    let k = FACE_IN as f32 / img.w.max(img.h) as f32;
    let (sw, sh) = (img.w as f32 * k, img.h as f32 * k);
    let input = tract_ndarray::Array4::from_shape_fn((1, 3, FACE_IN, FACE_IN), |(_, c, y, x)| {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        if fx > sw || fy > sh { return 0.0; }
        sample(img, fx / sw, fy / sh)[2 - c] // the model wants BGR, 0..255
    });
    let Ok(out) = plan.run(tvec!(Tensor::from(input).into())) else { return Vec::new() };
    let mut found = Vec::new();
    for (si, stride) in [8usize, 16, 32].into_iter().enumerate() {
        let n = FACE_IN / stride;
        let (Ok(cls), Ok(obj), Ok(bbox)) = (out[si].to_plain_array_view::<f32>(), out[3 + si].to_plain_array_view::<f32>(), out[6 + si].to_plain_array_view::<f32>()) else { continue };
        for i in 0..n * n {
            let score = (cls[[0, i, 0]].clamp(0.0, 1.0) * obj[[0, i, 0]].clamp(0.0, 1.0)).sqrt();
            if score < 0.6 { continue; }
            let (col, row) = ((i % n) as f32, (i / n) as f32);
            let s = stride as f32;
            let cx = (col + bbox[[0, i, 0]]) * s;
            let cy = (row + bbox[[0, i, 1]]) * s;
            let (w, h) = (bbox[[0, i, 2]].exp() * s, bbox[[0, i, 3]].exp() * s);
            found.push([score, cx / sw, cy / sh, w / sw, h / sh]);
        }
    }
    found.sort_by(|a, b| b[0].total_cmp(&a[0]));
    // Non-maximum suppression.
    let mut keep: Vec<[f32; 5]> = Vec::new();
    for f in found {
        if keep.iter().all(|k| iou(k, &f) < 0.3) { keep.push(f); }
        if keep.len() == 8 { break; }
    }
    keep
}

fn iou(a: &[f32; 5], b: &[f32; 5]) -> f32 {
    let ix = ((a[1] + a[3] / 2.0).min(b[1] + b[3] / 2.0) - (a[1] - a[3] / 2.0).max(b[1] - b[3] / 2.0)).max(0.0);
    let iy = ((a[2] + a[4] / 2.0).min(b[2] + b[4] / 2.0) - (a[2] - a[4] / 2.0).max(b[2] - b[4] / 2.0)).max(0.0);
    let i = ix * iy;
    i / (a[3] * a[4] + b[3] * b[4] - i).max(1e-6)
}

/// One box covering every face found (for censoring a group), padded a little.
pub fn face_box(img: &Image) -> Option<[f32; 4]> {
    let f = faces(img);
    if f.is_empty() { return None; }
    let (mut x0, mut y0, mut x1, mut y1) = (1f32, 1f32, 0f32, 0f32);
    for q in &f {
        x0 = x0.min(q[1] - q[3] / 2.0); x1 = x1.max(q[1] + q[3] / 2.0);
        y0 = y0.min(q[2] - q[4] / 2.0); y1 = y1.max(q[2] + q[4] / 2.0);
    }
    let (w, h) = ((x1 - x0) * 1.35, (y1 - y0) * 1.45);
    Some([((x0 + x1) / 2.0).clamp(0.0, 1.0), ((y0 + y1) / 2.0).clamp(0.0, 1.0), w.clamp(0.02, 1.0), h.clamp(0.02, 1.0)])
}

/// Person mask (192 x 192, red channel = how sure the pixel is a person), stretched over the image.
pub fn person_mask(img: &Image) -> Option<Image> {
    let plan = seg_plan()?;
    let input = tract_ndarray::Array4::from_shape_fn((1, 3, SEG_IN, SEG_IN), |(_, c, y, x)| {
        let v = sample(img, (x as f32 + 0.5) / SEG_IN as f32, (y as f32 + 0.5) / SEG_IN as f32)[c];
        (v / 255.0 - 0.5) / 0.5
    });
    let out = plan.run(tvec!(Tensor::from(input).into())).ok()?;
    let o = out[0].to_plain_array_view::<f32>().ok()?;
    let mut rgba = vec![255u8; SEG_IN * SEG_IN * 4];
    for y in 0..SEG_IN {
        for x in 0..SEG_IN {
            let (bg, fg) = (o[[0, 0, y, x]], o[[0, 1, y, x]]);
            let p = 1.0 / (1.0 + (bg - fg).exp()); // softmax of two logits
            rgba[(y * SEG_IN + x) * 4] = (p * 255.0) as u8;
        }
    }
    Some(Image { w: SEG_IN as u32, h: SEG_IN as u32, rgba })
}

/// Colour settings that stretch the picture's levels and add a little life, like a one-tap enhance.
pub fn enhance(img: &Image) -> Filter {
    let mut hist = [0u32; 256];
    let (mut sat, mut warm, mut n) = (0f32, 0f32, 0f32);
    for p in img.rgba.chunks(4).step_by(7) {
        let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
        let l = 0.299 * r + 0.587 * g + 0.114 * b;
        hist[l as usize] += 1;
        sat += r.max(g).max(b) - r.min(g).min(b);
        warm += (r - b) / 255.0;
        n += 1.0;
    }
    if n == 0.0 { return Filter::default(); }
    let pct = |q: f32| { let target = (n * q) as u32; let mut acc = 0; for (i, c) in hist.iter().enumerate() { acc += c; if acc >= target { return i as f32 / 255.0; } } 1.0 };
    let (lo, hi, mid) = (pct(0.02), pct(0.98), pct(0.5));
    let contrast = ((1.0 / (hi - lo).max(0.2)) - 1.0).clamp(0.0, 0.5);
    let bright = (0.5 - mid).clamp(-0.15, 0.15) * 0.6;
    let sat = (0.35 - sat / n / 255.0).clamp(0.0, 0.35);
    let warm = (-warm / n * 0.8).clamp(-0.3, 0.3) + 0.08;
    Filter { bright, contrast, sat, warm, vig: 0.15 }
}

/// Small grey-level histogram used to spot scene cuts.
pub fn signature(img: &Image) -> [f32; 32] {
    let mut h = [0f32; 32];
    let mut n = 0f32;
    for p in img.rgba.chunks(4).step_by(3) {
        let l = (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) as usize;
        h[l / 8] += 1.0;
        n += 1.0;
    }
    for v in &mut h { *v /= n.max(1.0); }
    h
}

/// Times (seconds) where consecutive signatures differ enough to be a new shot.
pub fn cuts(sigs: &[(f64, [f32; 32])]) -> Vec<f64> {
    let mut out = Vec::new();
    for w in sigs.windows(2) {
        let d: f32 = w[0].1.iter().zip(w[1].1.iter()).map(|(a, b)| (a - b).abs()).sum();
        if d > 0.55 && out.last().is_none_or(|&t: &f64| w[1].0 - t > 0.8) { out.push(w[1].0); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_load_and_run() {
        let img = Image { w: 64, h: 96, rgba: vec![128; 64 * 96 * 4] };
        assert!(faces(&img).is_empty(), "flat grey has no face");
        let m = person_mask(&img).expect("segmentation model runs");
        assert_eq!((m.w, m.h), (192, 192));
    }

    #[test]
    fn scene_cuts() {
        let dark = [1.0 / 32.0; 32];
        let mut bright = [0.0; 32];
        bright[31] = 1.0;
        let sigs = vec![(0.0, dark), (0.5, dark), (1.0, bright), (1.5, bright), (2.0, dark)];
        assert_eq!(cuts(&sigs), vec![1.0, 2.0]);
        let f = enhance(&Image { w: 4, h: 4, rgba: vec![60; 64] });
        assert!(f.bright > 0.0 && f.contrast > 0.0);
    }
}

#[cfg(test)]
mod upscale_tests {
    use super::*;
    #[test]
    fn upscale_is_4x_and_keeps_colour() {
        let (w, h) = (150u32, 90u32);
        let rgba = (0..w * h).flat_map(|_| [200u8, 120, 40, 255]).collect();
        let out = upscale(&Image { w, h, rgba }, 600).expect("model runs");
        assert_eq!((out.w, out.h), (600, 360));
        let mid = ((180 * 600 + 300) * 4) as usize;
        for (c, want) in [200i32, 120, 40].iter().enumerate() { assert!((out.rgba[mid + c] as i32 - want).abs() < 16, "channel {c}: {}", out.rgba[mid + c]); }
        assert!(upscale(&out, 600).is_none(), "already big enough");
    }
}
