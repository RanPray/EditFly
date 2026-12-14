//! Effects: the catalogue (same types and parameter names as the prototype, so `.efek` files work in
//! both), motion effects that change a layer's transform, and the packing of pixel effects for the
//! compositor shader. `.efek` reading and writing lives here too.
use serde_json::{json, Map, Value};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Group { Motion, Blur, Light, Style }

pub struct Spec {
    pub id: &'static str,
    pub name: &'static str,
    pub group: Group,
    pub icon: &'static str,
    /// key, default, min, max, label, option labels (empty unless the value picks one of a few choices)
    pub params: &'static [(&'static str, f32, f32, f32, &'static str, &'static [&'static str])],
    pub colors: &'static [u32],
    /// Shader code; 0 for effects handled entirely on the CPU (transform, opacity).
    pub gpu: u32,
}

const N: &[&str] = &[];
use Group::*;

pub const SPECS: &[Spec] = &[
    Spec { id: "shake", name: "Guncang", group: Motion, icon: "move", params: &[("amount", 40.0, 0.0, 200.0, "Kekuatan", N), ("freq", 14.0, 1.0, 40.0, "Kecepatan", N), ("rot", 3.0, 0.0, 30.0, "Rotasi", N), ("fade", 1.0, 0.0, 1.0, "Mereda", N)], colors: &[], gpu: 0 },
    Spec { id: "squash", name: "Gepeng", group: Motion, icon: "proportions", params: &[("amount", 0.45, 0.0, 0.9, "Kekuatan", N), ("dur", 3.0, 0.0, 10.0, "Durasi", N), ("delay", 0.0, 0.0, 10.0, "Mulai", N), ("dir", 0.0, 0.0, 2.0, "Arah", &["Melebar", "Meninggi", "Ke atas"]), ("mode", 0.0, 0.0, 2.0, "Gaya", &["Pelan", "Bolak-balik", "Kenyal"])], colors: &[], gpu: 0 },
    Spec { id: "velocity", name: "Velocity", group: Motion, icon: "gauge", params: &[("period", 0.8, 0.2, 3.0, "Interval", N), ("amount", 0.22, 0.0, 1.0, "Kekuatan", N), ("blur", 16.0, 0.0, 60.0, "Blur gerak", N)], colors: &[], gpu: 20 },
    Spec { id: "zoompulse", name: "Beat Zoom", group: Motion, icon: "proportions", params: &[("bpm", 120.0, 40.0, 220.0, "BPM", N), ("amount", 0.08, 0.0, 0.5, "Zoom", N)], colors: &[], gpu: 0 },
    Spec { id: "swing", name: "Ayun", group: Motion, icon: "rotate-cw", params: &[("angle", 8.0, 0.0, 45.0, "Sudut", N), ("freq", 1.2, 0.1, 6.0, "Kecepatan", N)], colors: &[], gpu: 0 },
    Spec { id: "bounce", name: "Pantul", group: Motion, icon: "move", params: &[("height", 60.0, 0.0, 400.0, "Tinggi", N), ("freq", 2.0, 0.2, 8.0, "Kecepatan", N)], colors: &[], gpu: 0 },
    Spec { id: "pulse", name: "Denyut", group: Motion, icon: "proportions", params: &[("amount", 0.06, 0.0, 0.4, "Zoom", N), ("freq", 2.0, 0.2, 8.0, "Kecepatan", N)], colors: &[], gpu: 0 },
    Spec { id: "spin", name: "Putar", group: Motion, icon: "rotate-cw", params: &[("speed", 90.0, -720.0, 720.0, "Derajat/detik", N)], colors: &[], gpu: 0 },
    Spec { id: "motionblur", name: "Motion Blur", group: Blur, icon: "gauge", params: &[("samples", 8.0, 2.0, 16.0, "Sampel", N), ("shutter", 0.6, 0.1, 1.5, "Shutter", N)], colors: &[], gpu: 1 },
    Spec { id: "zoomblur", name: "Zoom Blur", group: Blur, icon: "proportions", params: &[("amount", 0.15, 0.0, 0.6, "Kekuatan", N), ("samples", 8.0, 2.0, 16.0, "Sampel", N)], colors: &[], gpu: 14 },
    Spec { id: "dirblur", name: "Blur Arah", group: Blur, icon: "move", params: &[("amount", 30.0, 0.0, 200.0, "Jarak", N), ("angle", 0.0, 0.0, 360.0, "Sudut", N), ("samples", 8.0, 2.0, 16.0, "Sampel", N)], colors: &[], gpu: 15 },
    Spec { id: "smooth", name: "Halus kulit", group: Blur, icon: "sparkles", params: &[("amount", 0.5, 0.0, 1.0, "Kekuatan", N), ("radius", 6.0, 1.0, 20.0, "Radius", N)], colors: &[], gpu: 9 },
    Spec { id: "glow", name: "Glow", group: Light, icon: "sun", params: &[("amount", 0.6, 0.0, 1.5, "Intensitas", N), ("radius", 24.0, 2.0, 120.0, "Radius", N)], colors: &[], gpu: 2 },
    Spec { id: "flash", name: "Flash", group: Light, icon: "sun", params: &[("dur", 0.25, 0.05, 1.5, "Durasi", N), ("power", 1.0, 0.0, 1.0, "Kekuatan", N), ("end", 0.0, 0.0, 1.0, "Di akhir", &["Awal", "Akhir"])], colors: &[], gpu: 0 },
    Spec { id: "strobe", name: "Strobe", group: Light, icon: "sun", params: &[("freq", 8.0, 1.0, 30.0, "Kecepatan", N), ("min", 0.0, 0.0, 1.0, "Opasitas min", N)], colors: &[], gpu: 0 },
    Spec { id: "flicker", name: "Kedip", group: Light, icon: "sun", params: &[("amount", 0.5, 0.0, 1.0, "Kekuatan", N), ("freq", 12.0, 1.0, 40.0, "Kecepatan", N)], colors: &[], gpu: 0 },
    Spec { id: "lightleak", name: "Light Leak", group: Light, icon: "sun", params: &[("amount", 0.6, 0.0, 1.0, "Kekuatan", N), ("speed", 0.5, 0.05, 3.0, "Kecepatan", N)], colors: &[0xFF9F45, 0xFF4D5E], gpu: 19 },
    Spec { id: "vignette", name: "Vinyet", group: Light, icon: "circle", params: &[("amount", 0.55, 0.0, 1.0, "Kekuatan", N), ("size", 0.75, 0.2, 1.5, "Ukuran", N)], colors: &[], gpu: 5 },
    Spec { id: "rgbsplit", name: "RGB Split", group: Style, icon: "blend", params: &[("amount", 14.0, 0.0, 80.0, "Jarak", N), ("angle", 0.0, 0.0, 360.0, "Sudut", N), ("pulse", 1.0, 0.0, 1.0, "Berdenyut", N)], colors: &[], gpu: 3 },
    Spec { id: "glitch", name: "Glitch", group: Style, icon: "sparkles", params: &[("amount", 40.0, 0.0, 200.0, "Geser", N), ("slices", 8.0, 2.0, 24.0, "Irisan", N), ("freq", 10.0, 1.0, 30.0, "Frekuensi", N)], colors: &[], gpu: 4 },
    Spec { id: "vhs", name: "VHS", group: Style, icon: "film", params: &[("amount", 0.35, 0.0, 1.0, "Garis", N), ("lines", 3.0, 1.0, 10.0, "Jarak garis", N), ("shift", 4.0, 0.0, 30.0, "Geser warna", N)], colors: &[], gpu: 18 },
    Spec { id: "grain", name: "Grain", group: Style, icon: "sparkles", params: &[("amount", 0.25, 0.0, 1.0, "Kekuatan", N)], colors: &[], gpu: 17 },
    Spec { id: "hd", name: "HD", group: Style, icon: "sparkles", params: &[("amount", 0.6, 0.0, 2.0, "Ketajaman", N), ("clarity", 0.15, 0.0, 0.6, "Kejelasan", N)], colors: &[], gpu: 10 },
    Spec { id: "gradient", name: "Gradien", group: Style, icon: "palette", params: &[("angle", 90.0, 0.0, 360.0, "Sudut", N), ("opacity", 0.7, 0.0, 1.0, "Opasitas", N), ("mode", 0.0, 0.0, 3.0, "Mode", &["Normal", "Overlay", "Screen", "Warna"])], colors: &[0xFF4D5E, 0x4D9BFF], gpu: 8 },
    Spec { id: "mirror", name: "Cermin", group: Style, icon: "blend", params: &[("mode", 0.0, 0.0, 2.0, "Arah", &["Kiri-kanan", "Atas-bawah", "4 sisi"])], colors: &[], gpu: 16 },
    Spec { id: "pixelate", name: "Pixelate", group: Style, icon: "image", params: &[("size", 16.0, 2.0, 120.0, "Ukuran", N)], colors: &[], gpu: 13 },
    Spec { id: "invert", name: "Invert", group: Style, icon: "blend", params: &[("amount", 1.0, 0.0, 1.0, "Kekuatan", N)], colors: &[], gpu: 12 },
    Spec { id: "shadow", name: "Bayangan", group: Style, icon: "circle", params: &[("blur", 30.0, 0.0, 150.0, "Blur", N), ("dist", 16.0, 0.0, 120.0, "Jarak", N), ("alpha", 0.6, 0.0, 1.0, "Gelap", N)], colors: &[], gpu: 6 },
    Spec { id: "border", name: "Border", group: Style, icon: "proportions", params: &[("width", 18.0, 1.0, 80.0, "Tebal", N)], colors: &[0xFFFFFF], gpu: 7 },
    Spec { id: "extrude", name: "Teks 3D", group: Style, icon: "box", params: &[("depth", 40.0, 2.0, 200.0, "Ketebalan", N), ("shade", 0.75, 0.0, 1.0, "Warna sisi", N)], colors: &[0x5B3FD6], gpu: 0 },
    Spec { id: "stroke", name: "Stroke", group: Style, icon: "proportions", params: &[("width", 8.0, 1.0, 60.0, "Tebal", N)], colors: &[0xFFFFFF], gpu: 11 },
];

/// Internal shader codes that are not user effects.
pub const GPU_BGBLUR: u32 = 21;
pub const GPU_FACE: u32 = 22;
/// Most pixel effects one layer sends to the shader; extra ones are skipped.
pub const MAX_GPU: usize = 8;
/// Limits for `.efek` files (same as the prototype).
pub const MAX_FILE: usize = 256 * 1024;
pub const MAX_FX: usize = 24;

#[derive(Clone, Debug, PartialEq)]
pub struct Fx { pub kind: usize, pub p: [f32; 5], pub c: [u32; 2] }

pub fn find(id: &str) -> Option<usize> { SPECS.iter().position(|s| s.id == id) }

impl Fx {
    pub fn new(kind: usize) -> Fx {
        let s = &SPECS[kind];
        let mut p = [0.0; 5];
        for (i, q) in s.params.iter().enumerate() { p[i] = q.1; }
        Fx { kind, p, c: [s.colors.first().copied().unwrap_or(0xFFFFFF), s.colors.get(1).copied().unwrap_or(0xFFFFFF)] }
    }
    pub fn spec(&self) -> &'static Spec { &SPECS[self.kind] }
    pub fn get(&self, key: &str) -> f32 { self.spec().params.iter().position(|q| q.0 == key).map(|i| self.p[i]).unwrap_or(0.0) }

    pub fn to_json(&self) -> Value {
        let s = self.spec();
        let mut m = Map::new();
        m.insert("type".into(), json!(s.id));
        for (i, q) in s.params.iter().enumerate() { m.insert(q.0.into(), json!(self.p[i])); }
        if !s.colors.is_empty() { m.insert("color".into(), json!(hex(self.c[0]))); }
        if s.colors.len() > 1 { m.insert("color2".into(), json!(hex(self.c[1]))); }
        Value::Object(m)
    }

    /// Unknown types give None; missing or out-of-range numbers fall back to defaults or are clamped.
    pub fn from_json(v: &Value) -> Option<Fx> {
        let kind = find(v.get("type")?.as_str()?)?;
        let mut f = Fx::new(kind);
        for (i, q) in SPECS[kind].params.iter().enumerate() {
            if let Some(x) = v.get(q.0).and_then(Value::as_f64).filter(|x| x.is_finite()) { f.p[i] = (x as f32).clamp(q.2, q.3); }
        }
        if let Some(c) = v.get("color").and_then(Value::as_str).and_then(parse_hex) { f.c[0] = c; }
        if let Some(c) = v.get("color2").and_then(Value::as_str).and_then(parse_hex) { f.c[1] = c; }
        Some(f)
    }
}

pub fn hex(c: u32) -> String { format!("#{:06X}", c & 0xFFFFFF) }
pub fn parse_hex(s: &str) -> Option<u32> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 { return None; }
    u32::from_str_radix(h, 16).ok()
}
pub fn rgb(c: u32) -> [f32; 3] { [((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0] }

// Smooth deterministic noise, so shake looks the same in preview and export.
fn hash(n: f32) -> f32 { let s = (n * 127.1 + 311.7).sin() * 43758.547; s - s.floor() }
fn noise(x: f32, seed: f32) -> f32 {
    let (i, f) = (x.floor(), x - x.floor());
    let u = f * f * (3.0 - 2.0 * f);
    (hash(i + seed * 17.13) * (1.0 - u) + hash(i + 1.0 + seed * 17.13) * u) * 2.0 - 1.0
}

/// What motion and light effects do to a layer at local time `lt` (of `dur` seconds).
/// Offsets are in reference pixels (1080 on the short side), rotation in radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion { pub dx: f32, pub dy: f32, pub scale: f32, pub sx: f32, pub sy: f32, pub rot: f32, pub opacity: f32, pub white: f32, pub punch: f32, /// 1 = keep the bottom edge fixed while sy changes (stretch upward).
    pub pin: f32,
    /// 0..1: stretch the height toward filling the frame (Gepeng Meninggi / Ke atas).
    pub fill: f32,
    /// Extra stretch (fraction of the height) when the clip already fills the frame height.
    pub over: f32 }

pub fn motion(list: &[Fx], lt: f32, dur: f32) -> Motion {
    let mut m = Motion { dx: 0.0, dy: 0.0, scale: 1.0, sx: 1.0, sy: 1.0, rot: 0.0, opacity: 1.0, white: 0.0, punch: 0.0, pin: 0.0, fill: 0.0, over: 0.0 };
    for (n, e) in list.iter().enumerate() {
        let g = |k: &str| e.get(k);
        let seed = n as f32 + 1.0;
        match e.spec().id {
            "shake" => {
                let fade = if g("fade") > 0.5 { (1.0 - lt / dur.max(0.05)).clamp(0.0, 1.0) } else { 1.0 };
                let a = g("amount") * fade;
                m.dx += noise(lt * g("freq"), seed) * a;
                m.dy += noise(lt * g("freq"), seed + 5.0) * a;
                m.rot += noise(lt * g("freq"), seed + 9.0) * g("rot").to_radians() * fade;
            }
            "squash" => {
                let (d, tt) = (g("dur").max(0.05), (lt - g("delay")).max(0.0));
                let u = (tt / d).clamp(0.0, 1.0);
                // Duration 0 ("Tanpa animasi"): fully applied from the first frame, whatever the style.
                let k = if g("dur") < 0.05 { 1.0 } else { match g("mode").round() as i32 {
                    1 => 0.5 - 0.5 * (TAU * tt / d).cos(),
                    2 => if tt <= 0.0 { 0.0 } else { 1.0 - (-4.0 * u).exp() * (TAU * 1.5 * u).cos() },
                    _ => u * u * (3.0 - 2.0 * u),
                } };
                let a = g("amount") * k;
                match g("dir").round() as i32 {
                    0 => { m.sx *= 1.0 + a * 0.35; m.sy *= 1.0 - a; }
                    // Taller until it fills the frame: from the centre, or ("Ke atas") growing up from a fixed bottom edge.
                    d => { m.fill = k; m.over = g("amount"); if d == 2 { m.pin = 1.0; } }
                }
            }
            "velocity" => {
                // A zoom punch at the start of every period that eases out, like CapCut's velocity edits.
                let ph = (lt % g("period").max(0.05)) / g("period").max(0.05);
                let k = (1.0 - ph).powi(3);
                m.scale *= 1.0 + g("amount") * k;
                m.punch = m.punch.max(k * g("blur"));
            }
            "zoompulse" => {
                let ph = (lt * g("bpm") / 60.0).fract();
                m.scale *= 1.0 + g("amount") * (1.0 - ph).powi(2);
            }
            "swing" => m.rot += g("angle").to_radians() * (lt * g("freq") * TAU).sin(),
            "bounce" => m.dy -= g("height") * (lt * g("freq") * PI).sin().abs(),
            "pulse" => m.scale *= 1.0 + g("amount") * (0.5 - 0.5 * (lt * g("freq") * TAU).cos()),
            "spin" => m.rot += (g("speed") * lt).to_radians(),
            "flash" => {
                let at = if g("end") > 0.5 { dur - lt } else { lt };
                m.white = m.white.max(g("power") * (1.0 - at / g("dur").max(0.05)).clamp(0.0, 1.0));
            }
            "strobe" => if (lt * g("freq")).fract() >= 0.5 { m.opacity *= g("min") },
            "flicker" => m.opacity *= 1.0 - g("amount") * (0.5 + 0.5 * noise(lt * g("freq"), seed)).clamp(0.0, 1.0),
            _ => {}
        }
    }
    m
}

/// Packs the pixel effects of a layer for the shader: 4 vec4 each (code + params, more params, colour 1, colour 2).
pub fn pack(list: &[Fx], m: &Motion) -> (u32, [[f32; 4]; MAX_GPU * 4]) {
    let mut out = [[0.0; 4]; MAX_GPU * 4];
    let mut n = 0;
    for e in list {
        let code = e.spec().gpu;
        if code == 0 || n == MAX_GPU { continue; }
        if code == 20 && m.punch < 0.5 { continue; }
        let p = e.p;
        let (c0, c1) = (rgb(e.c[0]), rgb(e.c[1]));
        out[n * 4] = [code as f32, p[0], p[1], p[2]];
        out[n * 4 + 1] = [p[3], p[4], if code == 20 { m.punch } else { 0.0 }, 0.0];
        out[n * 4 + 2] = [c0[0], c0[1], c0[2], 1.0];
        out[n * 4 + 3] = [c1[0], c1[1], c1[2], 1.0];
        n += 1;
    }
    (n as u32, out)
}

/// A named stack of effects saved as a `.efek` file.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved { pub name: String, pub fx: Vec<Fx> }

pub fn efek_json(s: &Saved) -> String {
    serde_json::to_string_pretty(&json!({ "kind": "editfly-effect", "v": 1, "name": s.name, "effects": s.fx.iter().map(Fx::to_json).collect::<Vec<_>>() })).unwrap_or_default()
}

/// Reads a `.efek` file: size and count capped, unknown effects dropped, numbers clamped.
pub fn efek_parse(text: &str) -> Option<Saved> {
    if text.len() > MAX_FILE { return None; }
    let v: Value = serde_json::from_str(text).ok()?;
    if v.get("kind")?.as_str()? != "editfly-effect" { return None; }
    let name: String = v.get("name").and_then(Value::as_str).unwrap_or("Efek").chars().take(40).collect();
    let fx: Vec<Fx> = v.get("effects")?.as_array()?.iter().take(MAX_FX).filter_map(Fx::from_json).collect();
    if fx.is_empty() { return None; }
    Some(Saved { name: if name.trim().is_empty() { "Efek".into() } else { name }, fx })
}

/// Effect stacks that ship with the app.
pub fn builtin() -> Vec<Saved> {
    let mk = |name: &str, list: &[(&str, &[(&str, f32)])]| Saved {
        name: name.into(),
        fx: list.iter().filter_map(|(id, ps)| {
            let mut f = Fx::new(find(id)?);
            for (k, v) in ps.iter() { if let Some(i) = f.spec().params.iter().position(|q| q.0 == *k) { f.p[i] = *v; } }
            Some(f)
        }).collect(),
    };
    vec![
        mk("Velocity Edit", &[("velocity", &[]), ("hd", &[("amount", 0.5)])]),
        mk("Dreamy", &[("glow", &[("amount", 0.5), ("radius", 30.0)]), ("smooth", &[("amount", 0.4)]), ("vignette", &[("amount", 0.35)])]),
        mk("Glitch Hit", &[("glitch", &[]), ("rgbsplit", &[("amount", 10.0)]), ("shake", &[("amount", 20.0)])]),
        mk("Retro VHS", &[("vhs", &[]), ("grain", &[("amount", 0.3)]), ("vignette", &[("amount", 0.5)])]),
        mk("Beat Pop", &[("zoompulse", &[]), ("flash", &[("power", 0.6)])]),
        mk("Golden Hour", &[("lightleak", &[("amount", 0.5)]), ("glow", &[("amount", 0.3)])]),
        mk("Crisp HD", &[("hd", &[("amount", 1.0), ("clarity", 0.25)])]),
        mk("Squash Intro", &[("squash", &[("mode", 2.0)])]),
        mk("Neon Pulse", &[("glow", &[("amount", 0.9)]), ("pulse", &[]), ("rgbsplit", &[("amount", 6.0)])]),
        mk("Cinematic", &[("vignette", &[("amount", 0.6)]), ("grain", &[("amount", 0.15)]), ("gradient", &[("opacity", 0.25), ("mode", 1.0)])]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn efek_round_trip_and_limits() {
        let s = Saved { name: "Mine".into(), fx: vec![Fx::new(find("glow").unwrap()), Fx::new(find("gradient").unwrap())] };
        let back = efek_parse(&efek_json(&s)).unwrap();
        assert_eq!(back, s);
        // Prototype file: unknown type dropped, out-of-range clamped.
        let t = r#"{"kind":"editfly-effect","v":1,"name":"X","effects":[{"type":"glow","amount":99,"radius":18},{"type":"nope"}]}"#;
        let p = efek_parse(t).unwrap();
        assert_eq!(p.fx.len(), 1);
        assert_eq!(p.fx[0].p, [1.5, 18.0, 0.0, 0.0, 0.0]);
        assert!(efek_parse(r#"{"kind":"other"}"#).is_none());
        assert!(efek_parse(&"x".repeat(MAX_FILE + 1)).is_none());
    }

    #[test]
    fn motion_effects() {
        // No animation: full strength at 0.0 s.
        let mut f = Fx::new(find("squash").unwrap());
        f.p[1] = 0.0;
        let m0 = motion(&[f], 0.0, 5.0);
        assert!((m0.sy - (1.0 - 0.45)).abs() < 1e-4, "instant squash at t=0");
        let m = motion(&[Fx::new(find("squash").unwrap())], 3.0, 5.0);
        assert!((m.sy - 0.55).abs() < 1e-4);
        let m = motion(&[Fx::new(find("strobe").unwrap())], 0.1, 5.0);
        assert_eq!(m.opacity, 0.0);
        assert!(builtin().iter().all(|s| !s.fx.is_empty()));
    }
}
