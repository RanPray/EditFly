//! Export: renders every frame with the GPU compositor (the same one as the preview) and hands it to
//! the platform encoder, H.264 MP4 through MediaCodec on Android. Also writes Live Photos (Motion
//! Photo: a JPEG with the MP4 appended) and still photos. Runs on its own thread.
use crate::comp::Comp;
use crate::media::{self, Image};
use crate::project::Project;
use crate::scene::{self, Need};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind { Video, Live { cover: f64 }, Photo { t: f64 } }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opts { pub height: u32, pub fps: u32, pub watermark: bool, pub kind: Kind }

pub enum Msg { Progress(f32), Done(String), Failed(String) }

/// What the encoder needs for the audio pass: each video clip's source range and timeline start.
pub struct AudioPart { pub item: media::Item, pub src_in: f64, pub src_out: f64, pub start: f64 }

/// Export audio rate: everything is resampled to 48 kHz stereo and mixed.
pub const MIX_RATE: u32 = 48_000;

/// Adds decoded 16-bit PCM (`ch` channels at `sr` Hz) into the stereo `mix` starting at output frame
/// `at`, resampled linearly. Mono is copied to both sides; extra channels are ignored.
pub fn mix_into(mix: &mut Vec<f32>, at: usize, pcm: &[i16], ch: usize, sr: u32) {
    let ch = ch.max(1);
    let frames = pcm.len() / ch;
    if frames == 0 || sr == 0 { return; }
    let out_frames = (frames as u64 * MIX_RATE as u64 / sr as u64) as usize;
    if mix.len() < (at + out_frames) * 2 { mix.resize((at + out_frames) * 2, 0.0); }
    let get = |f: usize, c: usize| pcm[f.min(frames - 1) * ch + c.min(ch - 1)] as f32 / 32768.0;
    for j in 0..out_frames {
        let pos = j as f64 * sr as f64 / MIX_RATE as f64;
        let (f0, k) = (pos as usize, (pos.fract()) as f32);
        for c in 0..2 {
            let v = get(f0, c) * (1.0 - k) + get(f0 + 1, c) * k;
            mix[(at + j) * 2 + c] += v;
        }
    }
}

/// Mixed float samples to 16-bit little-endian PCM, with a soft limit so overlapping tracks do not crack.
pub fn pcm16(mix: &[f32]) -> Vec<u8> {
    mix.iter().flat_map(|v| {
        let s = if v.abs() > 0.9 { v.signum() * (0.9 + (v.abs() - 0.9).tanh() * 0.1) } else { *v };
        ((s * 32767.0) as i16).to_le_bytes()
    }).collect()
}

pub trait Encoder {
    /// `rgba` is `w` x `h`; `pts` in microseconds.
    fn push(&mut self, rgba: &[u8], pts: i64) -> Result<(), String>;
    /// Finishes the file (copying source audio where possible) and returns where it was saved.
    fn finish(self: Box<Self>) -> Result<String, String>;
}

/// Output size for a stage aspect (w/h) and a target short side, rounded to multiples of 8.
pub fn size(aspect: f32, short: u32) -> (u32, u32) {
    let r8 = |v: f32| ((v / 8.0).round() as u32 * 8).max(8);
    if aspect < 1.0 { (r8(short as f32), r8(short as f32 / aspect)) } else { (r8(short as f32 * aspect), r8(short as f32)) }
}

pub type Gpu = (wgpu::Device, wgpu::Queue);

pub fn start(p: Project, o: Opts, gpu: Gpu, tx: Sender<Msg>, wake: Arc<dyn Fn() + Send + Sync>, cancel: Arc<AtomicBool>) {
    std::thread::Builder::new().name("export".into()).spawn(move || {
        let mut r = Renderer::new(&p, o, &gpu);
        let res = match o.kind {
            Kind::Video => r.video(&tx, &wake, &cancel, false),
            Kind::Live { cover } => r.live(cover, &tx, &wake, &cancel),
            Kind::Photo { t } => r.photo(t),
        };
        let _ = tx.send(match res { Ok(path) => Msg::Done(path), Err(e) => Msg::Failed(e) });
        wake();
    }).expect("export thread");
}

/// Renders project frames at export size.
struct Renderer<'a> {
    p: &'a Project,
    o: Opts,
    w: u32,
    h: u32,
    comp: Comp,
    src: Box<dyn media::Source>,
    still: Option<(i64, Image)>,
}

impl<'a> Renderer<'a> {
    fn new(p: &'a Project, o: Opts, gpu: &Gpu) -> Self {
        let comp = Comp::new(&gpu.0, &gpu.1);
        // Never ask for more than the GPU can hold.
        let max = comp.max_side();
        let (mut w, mut h) = size(p.aspect(), o.height);
        if w.max(h) > max { let k = max as f32 / w.max(h) as f32; (w, h) = (((w as f32 * k) as u32 / 8 * 8).max(8), ((h as f32 * k) as u32 / 8 * 8).max(8)); }
        Renderer { p, o, w, h, comp, src: media::new_source(), still: None }
    }

    /// Renders the frame at timeline time `t`.
    fn frame(&mut self, t: f64) -> Result<Image, String> {
        let b = scene::build(self.p, t, self.w, self.h, self.o.watermark);
        if let Some((ci, st)) = b.clip {
            let c = &self.p.clips[ci];
            let max = self.w.max(self.h);
            let img = if c.item.video {
                self.src.frame(&c.item, st, max).map(|im| if c.ai.upscale { crate::ai::upscale(&im, max).unwrap_or(im) } else { im })
            } else {
                if self.still.as_ref().map(|s| s.0) != Some(c.item.id) {
                    // A photo is upscaled once, when it is first needed.
                    self.still = self.src.still(&c.item, max).map(|im| (c.item.id, if c.ai.upscale { crate::ai::upscale(&im, max).unwrap_or(im) } else { im }));
                }
                self.still.as_ref().filter(|s| s.0 == c.item.id).map(|s| s.1.clone())
            };
            // A video frame that cannot be read (end of file, decoder hiccup) keeps the clip's previous frame.
            let img = match img {
                Some(im) => im,
                None if c.item.video && self.comp.has(scene::clip_key(c.item.id)) => { log::warn!("export: frame {st:.2}s unreadable, holding previous"); return self.finish(b); }
                None => return Err("Media tidak bisa dibaca".into()),
            };
            if c.ai.cutout { if let Some(m) = crate::ai::person_mask(&img) { self.comp.put(scene::mask_key(c.item.id), &m); } }
            self.comp.put(scene::clip_key(c.item.id), &img);
        }
        self.finish(b)
    }

    /// Rasterizes text and watermark layers, then renders and reads back the frame.
    fn finish(&mut self, mut b: scene::Built) -> Result<Image, String> {
        for n in &b.needs {
            match n {
                Need::Text { key, kind, px } => if !self.comp.has(*key) { self.comp.put(*key, &crate::text::raster(kind, *px)); },
                Need::Mark { key, px } => if !self.comp.has(*key) { self.comp.put(*key, &watermark(*px)); },
                Need::Model { key, file, px, rx, ry } => if !self.comp.has(*key) { self.comp.put(*key, &crate::model::raster(file, *px, *rx, *ry)); },
            }
        }
        let comp = &self.comp;
        scene::size_layers(&mut b.layers, |k| comp.size(k));
        self.comp.render(self.w, self.h, &b.layers);
        self.comp.read().ok_or_else(|| "Encoder macet".to_string())
    }

    fn video(&mut self, tx: &Sender<Msg>, wake: &Arc<dyn Fn() + Send + Sync>, cancel: &AtomicBool, temp: bool) -> Result<String, String> {
        let total = self.p.duration();
        if self.p.clips.is_empty() || total <= 0.0 { return Err("Proyek kosong".into()); }
        let mut audio = Vec::new();
        let mut start = 0.0;
        // Audio tracks in time order; the writer drops samples that overlap the track before.
        let mut tracks: Vec<_> = self.p.audios.iter().filter(|m| m.start < total && m.len(total) > 0.0).collect();
        tracks.sort_by(|a, b| a.start.total_cmp(&b.start));
        for m in tracks { audio.push(AudioPart { item: m.item.clone(), src_in: m.src_in, src_out: m.src_in + m.len(total), start: m.start }); }
        // Clip sound and every audio track are mixed together (CapCut), unless the clip is muted.
        for c in self.p.clips.iter() {
            // Audio is copied as is, so only clips at normal speed keep their sound.
            if c.item.video && !c.mute && (c.speed - 1.0).abs() < 1e-6 { audio.push(AudioPart { item: c.item.clone(), src_in: c.src_in, src_out: c.src_out, start }); }
            start += c.dur();
        }
        let fps = self.o.fps;
        let mut enc = new_encoder(self.w, self.h, fps, audio, temp)?;
        let frames = (total * fps as f64).ceil().max(1.0) as u64;
        for i in 0..frames {
            if cancel.load(Ordering::Relaxed) { return Err("Dibatalkan".into()); }
            let t = i as f64 / fps as f64;
            let img = self.frame(t)?;
            enc.push(&img.rgba, (t * 1e6) as i64)?;
            if i % 5 == 0 {
                let _ = tx.send(Msg::Progress(i as f32 / frames as f32 * if temp { 0.95 } else { 1.0 }));
                wake();
            }
        }
        enc.finish()
    }

    fn photo(&mut self, t: f64) -> Result<String, String> {
        let img = self.frame(t.clamp(0.0, (self.p.duration() - 1e-3).max(0.0)))?;
        save_picture(&format!("EditFly_{}.jpg", millis()), &jpeg(&img)?)
    }

    fn live(&mut self, cover: f64, tx: &Sender<Msg>, wake: &Arc<dyn Fn() + Send + Sync>, cancel: &AtomicBool) -> Result<String, String> {
        let cover = cover.clamp(0.0, (self.p.duration() - 1e-3).max(0.0));
        let still = jpeg(&self.frame(cover)?)?;
        let path = self.video(tx, wake, cancel, true)?;
        let mp4 = std::fs::read(&path).map_err(|_| "Muxer gagal".to_string());
        let _ = std::fs::remove_file(&path);
        let bytes = motion_photo(&still, &mp4?, (cover * 1e6) as i64);
        save_picture(&format!("EditFly_{}_live.jpg", millis()), &bytes)
    }
}

fn millis() -> u128 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0) }

fn jpeg(img: &Image) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let enc = jpeg_encoder::Encoder::new(&mut out, 92);
    enc.encode(&img.rgba, img.w as u16, img.h as u16, jpeg_encoder::ColorType::Rgba).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Google Motion Photo v1: the cover JPEG with an XMP block (inserted after SOI and JFIF), then the MP4.
pub fn motion_photo(jpeg: &[u8], mp4: &[u8], cover_us: i64) -> Vec<u8> {
    let n = mp4.len();
    let xmp = format!(
        concat!(
            r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="EditFly"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">"#,
            r#"<rdf:Description rdf:about="" xmlns:GCamera="http://ns.google.com/photos/1.0/camera/" xmlns:Container="http://ns.google.com/photos/1.0/container/" xmlns:Item="http://ns.google.com/photos/1.0/container/item/""#,
            r#" GCamera:MotionPhoto="1" GCamera:MotionPhotoVersion="1" GCamera:MotionPhotoPresentationTimestampUs="{c}""#,
            r#" GCamera:MicroVideo="1" GCamera:MicroVideoVersion="1" GCamera:MicroVideoOffset="{n}" GCamera:MicroVideoPresentationTimestampUs="{c}">"#,
            r#"<Container:Directory><rdf:Seq>"#,
            r#"<rdf:li rdf:parseType="Resource"><Container:Item Item:Mime="image/jpeg" Item:Semantic="Primary" Item:Length="0" Item:Padding="0"/></rdf:li>"#,
            r#"<rdf:li rdf:parseType="Resource"><Container:Item Item:Mime="video/mp4" Item:Semantic="MotionPhoto" Item:Length="{n}" Item:Padding="0"/></rdf:li>"#,
            r#"</rdf:Seq></Container:Directory></rdf:Description></rdf:RDF></x:xmpmeta>"#
        ),
        c = cover_us, n = n
    );
    let mut body = b"http://ns.adobe.com/xap/1.0/\0".to_vec();
    body.extend_from_slice(xmp.as_bytes());
    let len = body.len() + 2;
    let mut at = 2;
    if jpeg.len() > 6 && jpeg[2] == 0xFF && jpeg[3] == 0xE0 { at = 4 + ((jpeg[4] as usize) << 8 | jpeg[5] as usize); }
    let mut out = Vec::with_capacity(jpeg.len() + body.len() + 4 + n);
    out.extend_from_slice(&jpeg[..at]);
    out.extend_from_slice(&[0xFF, 0xE1, (len >> 8) as u8, len as u8]);
    out.extend_from_slice(&body);
    out.extend_from_slice(&jpeg[at..]);
    out.extend_from_slice(mp4);
    out
}

fn save_picture(name: &str, bytes: &[u8]) -> Result<String, String> {
    #[cfg(target_os = "android")]
    { crate::android::save_picture(name, bytes) }
    #[cfg(not(target_os = "android"))]
    {
        let dir = crate::data_dir().join("export");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let p = dir.join(name);
        std::fs::write(&p, bytes).map_err(|e| e.to_string())?;
        Ok(p.display().to_string())
    }
}

fn new_encoder(w: u32, h: u32, fps: u32, audio: Vec<AudioPart>, temp: bool) -> Result<Box<dyn Encoder>, String> {
    #[cfg(target_os = "android")]
    {
        let dest = if temp { crate::android::Dest::Temp } else { crate::android::Dest::Video };
        crate::android::Mp4Encoder::new(w, h, fps, audio, dest).map(|e| Box::new(e) as Box<dyn Encoder>)
    }
    #[cfg(not(target_os = "android"))]
    { let _ = audio; Ok(Box::new(PngProbe { w, h, fps, n: 0, temp })) }
}

/// The optional mark: logo plus "EditFly", `unit` pixels tall (placed bottom right by `scene`).
pub fn watermark(unit: f32) -> Image {
    let mut atlas = crate::atlas::Atlas::new();
    let text = "EditFly";
    let tw = atlas.measure(crate::atlas::FontW::Black, unit, text);
    let (w, h) = ((unit * 1.25 + tw + unit * 0.4) as u32, (unit * 1.3) as u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let blend = |rgba: &mut Vec<u8>, x: i32, y: i32, a: f32, c: [u8; 3]| {
        if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 { return; }
        let o = ((y as u32 * w + x as u32) * 4) as usize;
        let old = rgba[o + 3] as f32 / 255.0;
        let na = a + old * (1.0 - a);
        for i in 0..3 { rgba[o + i] = ((c[i] as f32 * a + rgba[o + i] as f32 * old * (1.0 - a)) / na.max(1e-3)) as u8; }
        rgba[o + 3] = (na * 255.0) as u8;
    };
    let g = atlas.icon("mark", unit);
    let (au, av) = (g.uv[0], g.uv[1]); // normalised atlas coordinates
    let sz = crate::atlas::SIZE as f32;
    for y in 0..g.h as i32 {
        for x in 0..g.w as i32 {
            let a = atlas.data[((av * sz).round() as i32 + y) as usize * crate::atlas::SIZE as usize + ((au * sz).round() as i32 + x) as usize] as f32 / 255.0;
            if a > 0.0 { blend(&mut rgba, x, y + ((h as f32 - g.h) / 2.0) as i32, a * 0.85, [255, 255, 255]); }
        }
    }
    let base = h as f32 / 2.0 + atlas.ascent(crate::atlas::FontW::Black, unit) * 0.36;
    let mut glyphs = Vec::new();
    atlas.layout(crate::atlas::FontW::Black, unit, text, unit * 1.25, base, &mut glyphs);
    for (px, py, gl) in glyphs {
        let (u0, v0) = ((gl.uv[0] * sz).round() as i32, (gl.uv[1] * sz).round() as i32);
        let (gx, gy) = ((px + gl.ox).round() as i32, (py + gl.oy).round() as i32);
        for y in 0..gl.h as i32 {
            for x in 0..gl.w as i32 {
                let a = atlas.data[(v0 + y) as usize * crate::atlas::SIZE as usize + (u0 + x) as usize] as f32 / 255.0;
                if a > 0.0 { blend(&mut rgba, gx + x, gy + y, a * 0.85, [255, 255, 255]); }
            }
        }
    }
    Image { w, h, rgba }
}

/// Desktop stand-in: writes a few frames as PNG so the export path can be checked without a phone.
#[cfg(not(target_os = "android"))]
struct PngProbe { w: u32, h: u32, fps: u32, n: u64, temp: bool }

#[cfg(not(target_os = "android"))]
impl Encoder for PngProbe {
    fn push(&mut self, rgba: &[u8], _pts: i64) -> Result<(), String> {
        if self.n % (self.fps as u64) == 0 {
            let dir = crate::data_dir().join("export");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let f = std::fs::File::create(dir.join(format!("frame{:04}.png", self.n))).map_err(|e| e.to_string())?;
            let mut e = png::Encoder::new(std::io::BufWriter::new(f), self.w, self.h);
            e.set_color(png::ColorType::Rgba);
            e.write_header().and_then(|mut w| w.write_image_data(rgba)).map_err(|e| e.to_string())?;
        }
        self.n += 1;
        Ok(())
    }
    fn finish(self: Box<Self>) -> Result<String, String> {
        if self.temp {
            // Stand-in "video" for Live Photo checks: a tiny file starting like an MP4.
            let p = crate::data_dir().join("export").join("live.mp4");
            std::fs::write(&p, b"\0\0\0\x18ftypmp42").map_err(|e| e.to_string())?;
            return Ok(p.display().to_string());
        }
        Ok(crate::data_dir().join("export").display().to_string())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sizes() {
        assert_eq!(super::size(9.0 / 16.0, 1080), (1080, 1920));
        assert_eq!(super::size(16.0 / 9.0, 720), (1280, 720));
        assert_eq!(super::size(1.0, 2160), (2160, 2160));
    }

    #[test]
    fn motion_photo_layout() {
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46, 0xFF, 0xD9];
        let mp4 = b"\0\0\0\x18ftypmp42";
        let out = super::motion_photo(&jpeg, mp4, 1_500_000);
        assert_eq!(&out[..8], &jpeg[..8], "SOI and JFIF stay first");
        assert_eq!(&out[8..10], &[0xFF, 0xE1], "XMP right after JFIF");
        assert!(out.ends_with(mp4), "video appended at the end");
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains(&format!("MicroVideoOffset=\"{}\"", mp4.len())));
        assert!(text.contains("MotionPhotoPresentationTimestampUs=\"1500000\""));
    }
}

#[cfg(test)]
mod mix_tests {
    use super::*;
    #[test]
    fn mixes_resamples_and_limits() {
        let mut m = Vec::new();
        // 24 kHz mono half-scale: becomes 48 kHz stereo, twice as many frames, starting at frame 10.
        mix_into(&mut m, 10, &[16384i16; 240], 1, 24_000);
        assert_eq!(m.len(), (10 + 480) * 2);
        assert!(m[..20].iter().all(|v| *v == 0.0) && (m[100] - 0.5).abs() < 1e-3 && (m[101] - 0.5).abs() < 1e-3);
        // A second track on top adds up; the limiter keeps the sum below full scale.
        mix_into(&mut m, 10, &[30000i16, 30000].repeat(480), 2, 48_000);
        let b = pcm16(&m);
        let s = i16::from_le_bytes([b[200], b[201]]);
        assert!(s > 29000 && s < 32767, "{s}");
    }
}
