//! Phone media: listing the gallery, thumbnails, photos and video frames, served by one worker thread.
//! The Android source reads MediaStore and decodes with MediaCodec (see `android.rs`); the desktop
//! source draws synthetic media so the editor can be developed and screenshotted without a phone.
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: i64,
    pub video: bool,
    /// Seconds (0 for photos).
    pub dur: f64,
    /// Display size, rotation already applied.
    pub w: u32,
    pub h: u32,
    /// Sound only (music track).
    pub audio: bool,
    /// A file inside the app (media unpacked from a `.preset`) instead of a gallery item.
    pub path: Option<String>,
}

impl Item {
    /// Item for a file the app owns; the id is derived from the path so it never meets a gallery id.
    pub fn file(path: String, video: bool, audio: bool, dur: f64, w: u32, h: u32) -> Item {
        let mut hsh: i64 = 1469598103934665603;
        for b in path.bytes() { hsh = (hsh ^ b as i64).wrapping_mul(1099511628211); }
        Item { id: -(hsh & 0x0FFF_FFFF_FFFF_FFFF).max(1), video, dur, w, h, audio, path: Some(path) }
    }
}

#[derive(Clone)]
pub struct Image { pub w: u32, pub h: u32, pub rgba: Vec<u8> }

/// Preview video frames go straight from the decoder to the GPU (see `zerocopy.rs`) while this is set.
pub static ZERO_COPY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "android")]
pub use crate::zerocopy::HwFrame;
/// Never made off Android.
#[cfg(not(target_os = "android"))]
pub struct HwFrame { pub w: u32, pub h: u32 }

/// Maps display uv to buffer uv, [m00, m01, m10, m11, ox, oy], for a `bw` x `bh` buffer whose `crop`
/// (l, t, r, b) is shown rotated clockwise by `rot` (the same turn as `yuv_to_rgba`).
pub fn uv_map(bw: u32, bh: u32, crop: (i32, i32, i32, i32), rot: i32) -> [f32; 6] {
    let (m, c) = match rot.rem_euclid(360) {
        90 => ([0.0, 1.0, -1.0, 0.0], [0.0, 1.0]),
        180 => ([-1.0, 0.0, 0.0, -1.0], [1.0, 1.0]),
        270 => ([0.0, -1.0, 1.0, 0.0], [1.0, 0.0]),
        _ => ([1.0, 0.0, 0.0, 1.0], [0.0, 0.0]),
    };
    let (sx, sy) = ((crop.2 - crop.0) as f32 / bw.max(1) as f32, (crop.3 - crop.1) as f32 / bh.max(1) as f32);
    let (ox, oy) = (crop.0 as f32 / bw.max(1) as f32, crop.1 as f32 / bh.max(1) as f32);
    [m[0] * sx, m[1] * sx, m[2] * sy, m[3] * sy, ox + c[0] * sx, oy + c[1] * sy]
}

pub enum Req {
    List,
    AskPermission,
    Thumb(Item),
    /// A photo (or a video's first frame) scaled to fit `max` pixels.
    Still { item: Item, max: u32, mask: bool },
    /// The video frame at `t` seconds; only the newest request is served. `mask`: also cut out the person.
    Frame { item: Item, t: f64, max: u32, mask: bool },
    /// Playback: decode on from source time `from` at `speed` (wall clock), each frame sent when due,
    /// until `until`. Any Frame, Play or Stop request ends it.
    Play { item: Item, from: f64, speed: f64, until: f64, max: u32, lead: f64 },
    Stop,
    /// Songs on the phone (and ones imported into the app).
    ListAudio,
    /// On-device AI over a clip's source range.
    Ai { item: Item, job: AiJob, from: f64, to: f64 },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum AiJob { Faces, Scenes, Enhance }

pub enum AiOut { Faces(Vec<(f32, [f32; 4])>), Scenes(Vec<f64>), Enhance(crate::project::Filter) }

pub enum Res {
    List(Vec<Item>),
    NoPermission,
    Thumb(i64, Image),
    Still(i64, Image, Option<Image>),
    Frame { id: i64, t: f64, img: Image, mask: Option<Image> },
    HwFrame { id: i64, t: f64, f: HwFrame },
    Ai(i64, AiOut),
    Audio(Vec<(Item, String)>),
}

pub trait Source {
    fn has_permission(&mut self) -> bool;
    fn ask_permission(&mut self);
    fn list(&mut self) -> Vec<Item>;
    fn thumb(&mut self, item: &Item, size: u32) -> Option<Image>;
    fn still(&mut self, item: &Item, max: u32) -> Option<Image>;
    fn frame(&mut self, item: &Item, t: f64, max: u32) -> Option<Image>;
    /// A preview frame that stays on the GPU; None = use `frame`.
    fn frame_hw(&mut self, _item: &Item, _t: f64, _max: u32) -> Option<HwFrame> { None }
    fn list_audio(&mut self) -> Vec<(Item, String)> { Vec::new() }
    /// Source time (seconds) of the frame the last `frame` / `frame_hw` call returned.
    fn last_pts(&self, _hw: bool) -> Option<f64> { None }
}

/// A running Req::Play.
struct Play { item: Item, from: f64, speed: f64, until: f64, max: u32, start: std::time::Instant, next: f64, held: Option<(f64, Res)>, first: bool }

/// Songs imported into the app (shared to EditFly or unpacked from a `.preset`), newest first.
pub fn imported_audio(dur: impl Fn(&std::path::Path) -> f64) -> Vec<(Item, String)> {
    let Ok(rd) = std::fs::read_dir(crate::project::media_dir()) else { return Vec::new() };
    let mut v: Vec<(std::time::SystemTime, Item, String)> = rd.flatten().filter_map(|e| {
        let p = e.path();
        let ext = p.extension()?.to_str()?.to_ascii_lowercase();
        if !["m4a", "mp3", "aac", "wav", "ogg"].contains(&ext.as_str()) { return None; }
        let name = p.file_stem()?.to_string_lossy().split_once('~').map(|x| x.1.to_string()).unwrap_or_else(|| crate::i18n::tr("Lagu impor").to_string());
        let t = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        let d = dur(&p);
        Some((t, Item::file(p.to_string_lossy().into_owned(), false, true, d, 1, 1), name))
    }).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| (x.1, x.2)).collect()
}

/// Bytes of an item: files we own directly, gallery items through the phone.
pub fn read_item(it: &Item) -> Option<Vec<u8>> {
    if let Some(p) = &it.path { return std::fs::read(p).ok(); }
    #[cfg(target_os = "android")]
    { crate::android::read_item(it) }
    #[cfg(not(target_os = "android"))]
    { None }
}

pub fn new_source() -> Box<dyn Source> {
    #[cfg(target_os = "android")]
    { Box::new(crate::android::PhoneSource::new()) }
    #[cfg(not(target_os = "android"))]
    { Box::new(FakeSource) }
}

/// Starts the worker. `wake` is called after each result so the UI thread redraws.
pub fn spawn(wake: Arc<dyn Fn() + Send + Sync>) -> (Sender<Req>, Receiver<Res>) {
    let (tx, rx) = channel::<Req>();
    let (otx, orx) = channel::<Res>();
    std::thread::Builder::new().name("media".into()).spawn(move || {
        let mut src = new_source();
        let mut play: Option<Play> = None;
        loop {
            let first = if play.is_some() {
                match rx.recv_timeout(std::time::Duration::from_millis(2)) {
                    Ok(r) => Some(r),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                    Err(_) => return,
                }
            } else {
                match rx.recv() { Ok(r) => Some(r), Err(_) => return }
            };
            if let Some(first) = first {
            // Take everything queued; serve the newest frame request only, so scrubbing never lags behind.
            let mut batch = vec![first];
            while let Ok(r) = rx.try_recv() { batch.push(r); }
            let last_frame = batch.iter().rposition(|r| matches!(r, Req::Frame { .. }));
            for (i, r) in batch.into_iter().enumerate() {
                if matches!(r, Req::Frame { .. } | Req::Play { .. } | Req::Stop) { play = None; }
                let out = match r {
                    Req::Play { item, from, speed, until, max, lead } => { play = Some(Play { item, from, speed: speed.max(0.05), until, max, start: std::time::Instant::now() + std::time::Duration::from_secs_f64(lead.clamp(0.0, 2.0)), next: from, held: None, first: true }); None }
                    Req::Stop => None,
                    Req::List => Some(if src.has_permission() { Res::List(src.list()) } else { Res::NoPermission }),
                    Req::AskPermission => { src.ask_permission(); None }
                    Req::Thumb(it) => src.thumb(&it, crate::gfx::THUMB).map(|img| Res::Thumb(it.id, img)),
                    Req::Still { item, max, mask } => src.still(&item, max).map(|img| { let m = mask.then(|| crate::ai::person_mask(&img)).flatten(); Res::Still(item.id, img, m) }),
                    Req::Frame { item, t, max, mask } => {
                        if Some(i) != last_frame { None }
                        else if let Some(f) = (!mask && ZERO_COPY.load(std::sync::atomic::Ordering::Relaxed)).then(|| src.frame_hw(&item, t, max)).flatten() { Some(Res::HwFrame { id: item.id, t, f }) }
                        else { src.frame(&item, t, max).map(|img| { let m = mask.then(|| crate::ai::person_mask(&img)).flatten(); Res::Frame { id: item.id, t, img, mask: m } }) }
                    }
                    Req::ListAudio => Some(Res::Audio(src.list_audio())),
                    Req::Ai { item, job, from, to } => Some(Res::Ai(item.id, analyze(src.as_mut(), &item, job, from, to))),
                };
                if let Some(o) = out {
                    if otx.send(o).is_err() { return; }
                    wake();
                }
            }
            }
            // Playback: keep one decoded frame in hand and send it when the clock reaches it, like a
            // video player; frames already too late are skipped so playback never falls behind.
            if let Some(pl) = &mut play {
                let now = pl.from + pl.start.elapsed().as_secs_f64() * pl.speed;
                if pl.held.is_none() {
                    if now - pl.next > 0.5 { pl.next = now; }
                    if pl.next > pl.until { play = None; continue; }
                    let zero = ZERO_COPY.load(std::sync::atomic::Ordering::Relaxed);
                    let got = if zero {
                        src.frame_hw(&pl.item, pl.next, pl.max).map(|f| Res::HwFrame { id: pl.item.id, t: pl.next, f })
                    } else {
                        src.frame(&pl.item, pl.next, pl.max).map(|img| Res::Frame { id: pl.item.id, t: pl.next, img, mask: None })
                    };
                    let Some(res) = got else { play = None; continue };
                    let pts = src.last_pts(zero).filter(|p| *p >= pl.next - 0.5).unwrap_or(pl.next);
                    pl.next = pts + 0.010; // past the CPU decoder's 8 ms same-frame cache
                    if pts >= now - 0.06 { pl.held = Some((pts, res)); }
                }
                // The first frame goes out at once, so a clip started early is ready when the playhead reaches it.
                if pl.held.as_ref().is_some_and(|h| pl.first || now + 0.012 >= h.0) {
                    pl.first = false;
                    let (_, res) = pl.held.take().unwrap();
                    if otx.send(res).is_err() { return; }
                    wake();
                }
            }
        }
    }).expect("media thread");
    (tx, orx)
}

/// Samples the clip and runs the model the job needs.
fn analyze(src: &mut dyn Source, item: &Item, job: AiJob, from: f64, to: f64) -> AiOut {
    let grab = |src: &mut dyn Source, t: f64, max| if item.video { src.frame(item, t, max) } else { src.still(item, max) };
    let times = |step: f64| -> Vec<f64> {
        if !item.video { return vec![0.0]; }
        let n = (((to - from) / step).ceil() as usize).clamp(1, 600);
        (0..=n).map(|i| (from + i as f64 * step).min(to)).collect()
    };
    match job {
        AiJob::Faces => AiOut::Faces(times(0.2).into_iter().filter_map(|t| {
            let img = grab(src, t, 480)?;
            Some((t as f32, crate::ai::face_box(&img).unwrap_or([0.5, 0.5, 0.0, 0.0])))
        }).collect()),
        AiJob::Scenes => AiOut::Scenes(crate::ai::cuts(&times(0.25).into_iter().filter_map(|t| grab(src, t, 64).map(|img| (t, crate::ai::signature(&img)))).collect::<Vec<_>>())),
        AiJob::Enhance => AiOut::Enhance(grab(src, (from + to) / 2.0, 256).map(|img| crate::ai::enhance(&img)).unwrap_or_default()),
    }
}

/// Scales RGBA down (box filter) so neither side exceeds `max`.
pub fn fit(img: Image, max: u32) -> Image {
    if img.w <= max && img.h <= max { return img; }
    let k = max as f32 / img.w.max(img.h) as f32;
    let (nw, nh) = (((img.w as f32 * k).round() as u32).max(1), ((img.h as f32 * k).round() as u32).max(1));
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let y0 = y * img.h / nh;
        let y1 = ((y + 1) * img.h / nh).max(y0 + 1);
        for x in 0..nw {
            let x0 = x * img.w / nw;
            let x1 = ((x + 1) * img.w / nw).max(x0 + 1);
            let mut acc = [0u32; 4];
            for sy in y0..y1 {
                let row = (sy * img.w) as usize * 4;
                for sx in x0..x1 {
                    let p = row + sx as usize * 4;
                    for c in 0..4 { acc[c] += img.rgba[p + c] as u32; }
                }
            }
            let n = (y1 - y0) * (x1 - x0);
            let o = ((y * nw + x) * 4) as usize;
            for c in 0..4 { out[o + c] = (acc[c] / n) as u8; }
        }
    }
    Image { w: nw, h: nh, rgba: out }
}

/// Converts a YUV 4:2:0 image (any plane strides) to RGBA, rotated by `rot` degrees (0/90/180/270)
/// and scaled down so the longer side is at most `max`.
pub fn yuv_to_rgba(y: (&[u8], usize), u: (&[u8], usize, usize), v: (&[u8], usize, usize), w: u32, h: u32, rot: i32, max: u32) -> Image {
    let (dw, dh) = if rot % 180 == 0 { (w, h) } else { (h, w) };
    let k = (max as f32 / dw.max(dh) as f32).min(1.0);
    let (ow, oh) = (((dw as f32 * k) as u32).max(1), ((dh as f32 * k) as u32).max(1));
    let mut out = vec![255u8; (ow * oh * 4) as usize];
    // Source column/row of every output pixel, computed once.
    let xs: Vec<u32> = (0..ow).map(|ox| ox * dw / ow).collect();
    let ys: Vec<u32> = (0..oh).map(|oy| oy * dh / oh).collect();
    let rot = rot.rem_euclid(360);
    let row = |oy: usize, line: &mut [u8]| {
        let dy = ys[oy];
        for (ox, px) in line.chunks_exact_mut(4).enumerate() {
            let dx = xs[ox];
            // Display pixel, then back to the coded (unrotated) pixel.
            let (sx, sy) = match rot {
                90 => (dy, h - 1 - dx),
                180 => (w - 1 - dx, h - 1 - dy),
                270 => (w - 1 - dy, dx),
                _ => (dx, dy),
            };
            let (sx, sy) = (sx.min(w - 1) as usize, sy.min(h - 1) as usize);
            let c = *y.0.get(sy * y.1 + sx).unwrap_or(&16) as i32 - 16;
            let d = *u.0.get((sy / 2) * u.1 + (sx / 2) * u.2).unwrap_or(&128) as i32 - 128;
            let e = *v.0.get((sy / 2) * v.1 + (sx / 2) * v.2).unwrap_or(&128) as i32 - 128;
            // BT.601 limited range in 8.8 fixed point, what phone cameras and most H.264 files use.
            let l = 298 * c + 128;
            px[0] = ((l + 409 * e) >> 8).clamp(0, 255) as u8;
            px[1] = ((l - 100 * d - 208 * e) >> 8).clamp(0, 255) as u8;
            px[2] = ((l + 516 * d) >> 8).clamp(0, 255) as u8;
        }
    };
    // Rows split over the CPU cores: this runs for every preview and export frame.
    let n = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 4);
    let per = (oh as usize).div_ceil(n);
    let stride = ow as usize * 4;
    std::thread::scope(|sc| {
        for (ci, chunk) in out.chunks_mut(per * stride).enumerate() {
            let row = &row;
            sc.spawn(move || for (j, line) in chunk.chunks_exact_mut(stride).enumerate() { row(ci * per + j, line) });
        }
    });
    Image { w: ow, h: oh, rgba: out }
}

/// RGBA to NV12 (`uv_swap` false) or NV21 / I420 layouts for the encoder, BT.601 limited range.
pub fn rgba_to_yuv(rgba: &[u8], w: usize, h: usize, stride: usize, slice: usize, planar: bool, out: &mut [u8]) {
    for y in 0..h {
        for x in 0..w {
            let p = (y * w + x) * 4;
            let (r, g, b) = (rgba[p] as f32, rgba[p + 1] as f32, rgba[p + 2] as f32);
            if let Some(o) = out.get_mut(y * stride + x) { *o = (16.0 + 0.257 * r + 0.504 * g + 0.098 * b) as u8; }
        }
    }
    let base = stride * slice;
    for y in 0..h / 2 {
        for x in 0..w / 2 {
            let mut acc = [0f32; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = ((y * 2 + dy) * w + x * 2 + dx) * 4;
                for c in 0..3 { acc[c] += rgba[p + c] as f32 / 4.0; }
            }
            let (r, g, b) = (acc[0], acc[1], acc[2]);
            let u = (128.0 - 0.148 * r - 0.291 * g + 0.439 * b).clamp(0.0, 255.0) as u8;
            let v = (128.0 + 0.439 * r - 0.368 * g - 0.071 * b).clamp(0.0, 255.0) as u8;
            if planar {
                let cs = stride / 2;
                if let Some(o) = out.get_mut(base + y * cs + x) { *o = u; }
                if let Some(o) = out.get_mut(base + cs * (slice / 2) + y * cs + x) { *o = v; }
            } else {
                let i = base + y * stride + x * 2;
                if let Some(o) = out.get_mut(i) { *o = u; }
                if let Some(o) = out.get_mut(i + 1) { *o = v; }
            }
        }
    }
}

/// Desktop stand-in for the phone gallery: gradients for photos, animated scenes for videos.
#[cfg(not(target_os = "android"))]
pub struct FakeSource;

#[cfg(not(target_os = "android"))]
impl FakeSource {
    /// Desktop screenshots only: `EDITFLY_SHOT_PHOTO=face.png` makes gallery item 1 that photo.
    fn photo() -> Option<&'static Image> {
        static P: std::sync::OnceLock<Option<Image>> = std::sync::OnceLock::new();
        P.get_or_init(|| {
            let f = std::fs::File::open(std::env::var("EDITFLY_SHOT_PHOTO").ok()?).ok()?;
            let mut dec = png::Decoder::new(std::io::BufReader::new(f));
            dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16 | png::Transformations::ALPHA);
            let mut r = dec.read_info().ok()?;
            let mut buf = vec![0; r.output_buffer_size()];
            let info = r.next_frame(&mut buf).ok()?;
            (info.color_type == png::ColorType::Rgba).then(|| Image { w: info.width, h: info.height, rgba: buf[..info.buffer_size()].to_vec() })
        }).as_ref()
    }
    fn draw(item: &Item, t: f64, max: u32) -> Image {
        if let (1, Some(p)) = (item.id, Self::photo()) {
            let k = (max as f32 / p.w.max(p.h) as f32).min(1.0);
            let (w, h) = (((p.w as f32 * k) as u32).max(1), ((p.h as f32 * k) as u32).max(1));
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in 0..h { for x in 0..w {
                let (sx, sy) = ((x * p.w / w) as usize, (y * p.h / h) as usize);
                let (o, so) = (((y * w + x) * 4) as usize, (sy * p.w as usize + sx) * 4);
                rgba[o..o + 4].copy_from_slice(&p.rgba[so..so + 4]);
            } }
            return Image { w, h, rgba };
        }
        let k = (max as f32 / item.w.max(item.h) as f32).min(1.0);
        let (w, h) = (((item.w as f32 * k) as u32).max(1), ((item.h as f32 * k) as u32).max(1));
        let hue = (item.id as f32 * 0.137).fract();
        let (a, b) = (hsv(hue, 0.7, 0.95), hsv((hue + 0.18).fract(), 0.8, 0.45));
        let (cx, cy) = (0.5 + 0.3 * (t as f32 * 1.7).sin(), 0.55 + 0.2 * (t as f32 * 1.3).cos());
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
                let m = (u * 0.4 + v * 0.6).clamp(0.0, 1.0);
                let mut c = [a[0] * (1.0 - m) + b[0] * m, a[1] * (1.0 - m) + b[1] * m, a[2] * (1.0 - m) + b[2] * m];
                // A soft sun (moving in videos) and a horizon line make frames easy to tell apart.
                let d = (((u - cx) * w as f32 / h as f32).powi(2) + (v - cy).powi(2)).sqrt();
                let sun = (1.0 - (d / 0.16)).clamp(0.0, 1.0).powf(0.6);
                for i in 0..3 { c[i] = c[i] * (1.0 - sun) + sun; }
                if v > 0.72 { for i in 0..3 { c[i] *= 0.55; } }
                let o = ((y * w + x) * 4) as usize;
                for i in 0..3 { rgba[o + i] = (c[i] * 255.0) as u8; }
            }
        }
        Image { w, h, rgba }
    }
}

#[cfg(not(target_os = "android"))]
fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let i = (h * 6.0).floor();
    let f = h * 6.0 - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - f * s), v * (1.0 - (1.0 - f) * s));
    match i as i32 % 6 { 0 => [v, t, p], 1 => [q, v, p], 2 => [p, v, t], 3 => [p, q, v], 4 => [t, p, v], _ => [v, p, q] }
}

#[cfg(not(target_os = "android"))]
impl Source for FakeSource {
    fn list_audio(&mut self) -> Vec<(Item, String)> {
        let mut v = imported_audio(|_| 30.0);
        for (i, n) in ["Night Drive", "Summer Beat", "Lo-fi Rain"].iter().enumerate() {
            v.push((Item { id: 900 + i as i64, video: false, dur: 150.0 + i as f64 * 25.0, w: 1, h: 1, audio: true, path: None }, n.to_string()));
        }
        v
    }
    fn has_permission(&mut self) -> bool { true }
    fn ask_permission(&mut self) {}
    fn list(&mut self) -> Vec<Item> {
        (0..30).map(|i| {
            let video = i % 3 == 0;
            let (w, h) = match i % 4 { 0 => (1080, 1920), 1 => (1920, 1080), 2 => (1080, 1350), _ => (1080, 1080) };
            if let (0, Some(p)) = (i, Self::photo()) { return Item { id: 1, video: false, dur: 0.0, w: p.w, h: p.h, audio: false, path: None }; }
            Item { id: i + 1, video, dur: if video { 4.0 + (i % 5) as f64 * 2.5 } else { 0.0 }, w, h, audio: false, path: None }
        }).collect()
    }
    fn thumb(&mut self, item: &Item, size: u32) -> Option<Image> { Some(Self::draw(item, 0.0, size)) }
    fn still(&mut self, item: &Item, max: u32) -> Option<Image> { Some(Self::draw(item, 0.0, max)) }
    fn frame(&mut self, item: &Item, t: f64, max: u32) -> Option<Image> { Some(Self::draw(item, t, max)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuv_round_trip_keeps_colour() {
        let (w, h) = (4usize, 4usize);
        let rgba: Vec<u8> = (0..w * h).flat_map(|_| [200u8, 60, 30, 255]).collect();
        let mut yuv = vec![0u8; w * h * 3 / 2];
        rgba_to_yuv(&rgba, w, h, w, h, false, &mut yuv);
        let (yp, uv) = yuv.split_at(w * h);
        let img = yuv_to_rgba((yp, w), (uv, w, 2), (&uv[1..], w, 2), w as u32, h as u32, 0, 64);
        for c in 0..3 { assert!((img.rgba[c] as i32 - rgba[c] as i32).abs() < 6, "{:?}", &img.rgba[..4]); }
    }

    #[test]
    fn rotation_swaps_size() {
        let y = vec![16u8; 8 * 4];
        let c = vec![128u8; 4 * 2];
        let img = yuv_to_rgba((&y, 8), (&c, 4, 1), (&c, 4, 1), 8, 4, 90, 64);
        assert_eq!((img.w, img.h), (4, 8));
    }

    #[test]
    fn fit_caps_longest_side() {
        let img = fit(Image { w: 400, h: 200, rgba: vec![9; 400 * 200 * 4] }, 100);
        assert_eq!((img.w, img.h), (100, 50));
        assert_eq!(img.rgba[0], 9);
    }
}

#[cfg(test)]
mod yuv_tests {
    #[test]
    fn grey_and_red_convert_and_rotate() {
        // 4x2 picture: Y=126 grey, then a red-ish chroma; NV12-style interleaved UV.
        let yp = [126u8; 8];
        let uv = [128u8, 128, 128, 128];
        let img = super::yuv_to_rgba((&yp, 4), (&uv, 4, 2), (&uv[1..], 4, 2), 4, 2, 0, 4096);
        assert_eq!((img.w, img.h), (4, 2));
        assert!(img.rgba.chunks(4).all(|p| (p[0] as i32 - 128).abs() <= 1 && p[0] == p[1] && p[1] == p[2]), "{:?}", &img.rgba[..8]);
        let r = super::yuv_to_rgba((&yp, 4), (&uv, 4, 2), (&uv[1..], 4, 2), 4, 2, 90, 4096);
        assert_eq!((r.w, r.h), (2, 4), "rotated 90");
        let red = super::yuv_to_rgba((&[81u8; 8], 4), (&[90u8, 240, 90, 240], 4, 2), (&[240u8, 90, 240, 90][..], 4, 2), 4, 2, 0, 4096);
        assert!(red.rgba[0] > 200 && red.rgba[1] < 40 && red.rgba[2] < 40, "red {:?}", &red.rgba[..4]);
    }
}

#[cfg(test)]
mod uv_tests {
    #[test]
    fn uv_map_rotates_and_crops() {
        // 100x200 buffer, crop 0..100 x 0..180, shown rotated 90: display top-left samples buffer (0, 0.9).
        let m = super::uv_map(100, 200, (0, 0, 100, 180), 90);
        let at = |x: f32, y: f32| (m[0] * x + m[1] * y + m[4], m[2] * x + m[3] * y + m[5]);
        assert_eq!(at(0.0, 0.0), (0.0, 0.9));
        assert_eq!(at(1.0, 0.0), (0.0, 0.0));
        assert_eq!(at(0.0, 1.0), (1.0, 0.9));
        assert_eq!(super::uv_map(10, 10, (0, 0, 10, 10), 0), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    }
}
