//! Text and sticker layers as pictures. The glyphs come from the phone (Android draws them, so every
//! script and the phone's own colour emoji work); on desktop from the bundled Inter font. The looks
//! (outline, box, highlight, shadow, neon) are added here, the same way on both.
use crate::media::Image;
use crate::project::{OKind, TextStyle};
use std::hash::{Hash, Hasher};

/// Texture key for a layer drawn at `px` pixels of text height.
pub fn key(kind: &OKind, px: u32) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{kind:?}").hash(&mut h);
    px.hash(&mut h);
    (h.finish() & 0x0FFF_FFFF_FFFF_FFFF) | crate::scene::K_TEXT
}

/// Draws `kind` with a text height of `px` pixels. Straight (not premultiplied) RGBA.
pub fn raster(kind: &OKind, px: f32) -> Image {
    let px = px.clamp(6.0, 600.0);
    match kind {
        OKind::Sticker(e) => pad(glyphs(e, px, false, 0xFFFFFF), (px * 0.1) as u32),
        OKind::Text(t) => style(t, px),
        OKind::Model(m) => crate::model::raster(m, px, 0.0, 0.0),
    }
}

fn style(t: &TextStyle, px: f32) -> Image {
    let text = if t.text.trim().is_empty() { " " } else { &t.text };
    let dark = 0x111114;
    let (fg, boxc) = match t.style {
        2 => (if lum(t.color) > 0.6 { dark } else { 0xFFFFFF }, Some(t.color)), // box in the chosen colour
        3 => (dark, Some(t.color)),                                             // highlighter
        _ => (t.color, None),
    };
    let g = match font_bytes(&t.font) {
        Some(f) => ab_glyph::FontRef::try_from_slice(&f).map(|font| draw_lines(&font, text, px, t.bold, fg)).unwrap_or_else(|_| glyphs(text, px, t.bold, fg)),
        None => glyphs(text, px, t.bold, fg),
    };
    let m = (px * 0.35) as u32;
    let mut out = pad(g, m);
    match t.style {
        1 => {
            // Outline in black or white, whichever stands out against the text colour.
            let oc = if lum(t.color) > 0.5 { 0x000000 } else { 0xFFFFFF };
            let edge = dilate(&out, (px * 0.09).max(1.5));
            under(&mut out, &edge, oc, 1.0);
        }
        2 | 3 => {
            let c = boxc.unwrap();
            let r = if t.style == 2 { px * 0.3 } else { px * 0.12 };
            let (bx, by) = (m as f32 - px * 0.25, m as f32 - px * 0.12);
            let (bw, bh) = (out.w as f32 - 2.0 * bx, out.h as f32 - 2.0 * by);
            let mut bg = Image { w: out.w, h: out.h, rgba: vec![0; out.rgba.len()] };
            for y in 0..out.h {
                for x in 0..out.w {
                    let a = rounded(x as f32 + 0.5 - bx, y as f32 + 0.5 - by, bw, bh, r);
                    bg.rgba[((y * out.w + x) * 4 + 3) as usize] = (a * 255.0) as u8;
                }
            }
            under(&mut out, &bg, c, if t.style == 3 { 0.95 } else { 1.0 });
        }
        4 => {
            let sh = shift(&blur(&out, px * 0.08), (px * 0.06) as i32);
            under(&mut out, &sh, 0x000000, 0.75);
        }
        5 => {
            let glow = blur(&dilate(&out, px * 0.04), px * 0.18);
            under(&mut out, &glow, t.color, 1.0);
            // White-hot core.
            for p in out.rgba.chunks_mut(4) { for i in 0..3 { p[i] = (p[i] as f32 * 0.55 + 255.0 * 0.45) as u8; } }
        }
        6 => {
            // Glass (HyperOS lock-screen clock): see-through tinted body, bright rim, sheen from the top.
            let mut inv = out.clone();
            for p in inv.rgba.chunks_mut(4) { p[3] = 255 - p[3]; }
            let outer = dilate(&inv, (px * 0.045).max(1.0));
            let c = crate::fx::rgb(t.color);
            let h = out.h as f32;
            for (i, p) in out.rgba.chunks_mut(4).enumerate() {
                let a = p[3] as f32 / 255.0;
                if a <= 0.0 { continue; }
                let rim = (a - (1.0 - outer.rgba[i * 4 + 3] as f32 / 255.0)).clamp(0.0, 1.0);
                let g = 1.0 - (i as u32 / out.w) as f32 / h;
                let w = (rim * 0.7 + 0.3 * g * g).min(1.0);
                for k in 0..3 { p[k] = ((c[k] + (1.0 - c[k]) * w) * 255.0) as u8; }
                p[3] = ((a * (0.3 + 0.15 * g) + rim * 0.65).min(1.0) * 255.0) as u8;
            }
        }
        _ => {}
    }
    out
}

fn lum(c: u32) -> f32 { let [r, g, b] = crate::fx::rgb(c); 0.299 * r + 0.587 * g + 0.114 * b }

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let qx = (x - w / 2.0).abs() - (w / 2.0 - r);
    let qy = (y - h / 2.0).abs() - (h / 2.0 - r);
    let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
    (0.5 - d).clamp(0.0, 1.0)
}

fn pad(img: Image, m: u32) -> Image {
    let (w, h) = (img.w + 2 * m, img.h + 2 * m);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..img.h {
        let s = (y * img.w * 4) as usize;
        let d = (((y + m) * w + m) * 4) as usize;
        rgba[d..d + (img.w * 4) as usize].copy_from_slice(&img.rgba[s..s + (img.w * 4) as usize]);
    }
    Image { w, h, rgba }
}

/// Alpha-only copy grown by `r` pixels.
fn dilate(img: &Image, r: f32) -> Image {
    let ri = r.ceil() as i32;
    let (w, h) = (img.w as i32, img.h as i32);
    let a = |x: i32, y: i32| if x < 0 || y < 0 || x >= w || y >= h { 0 } else { img.rgba[((y * w + x) * 4 + 3) as usize] };
    // Horizontal then vertical max: a square kernel, close enough for text outlines.
    let mut tmp = vec![0u8; (w * h) as usize];
    for y in 0..h { for x in 0..w { tmp[(y * w + x) as usize] = (-ri..=ri).map(|d| a(x + d, y)).max().unwrap_or(0); } }
    let mut out = Image { w: img.w, h: img.h, rgba: vec![0; img.rgba.len()] };
    for y in 0..h {
        for x in 0..w {
            let m = (-ri..=ri).filter(|d| y + d >= 0 && y + d < h).map(|d| tmp[((y + d) * w + x) as usize]).max().unwrap_or(0);
            out.rgba[((y * w + x) * 4 + 3) as usize] = m;
        }
    }
    out
}

/// Alpha-only box blur (three passes, close to a Gaussian).
fn blur(img: &Image, r: f32) -> Image {
    let (w, h) = (img.w as usize, img.h as usize);
    let mut a: Vec<f32> = img.rgba.chunks(4).map(|p| p[3] as f32).collect();
    let ri = (r / 1.7).ceil().max(1.0) as usize;
    let mut tmp = vec![0f32; a.len()];
    for _ in 0..3 {
        for y in 0..h {
            for x in 0..w {
                let (x0, x1) = (x.saturating_sub(ri), (x + ri).min(w - 1));
                tmp[y * w + x] = a[y * w + x0..=y * w + x1].iter().sum::<f32>() / (2 * ri + 1) as f32;
            }
        }
        for y in 0..h {
            for x in 0..w {
                let (y0, y1) = (y.saturating_sub(ri), (y + ri).min(h - 1));
                a[y * w + x] = (y0..=y1).map(|yy| tmp[yy * w + x]).sum::<f32>() / (2 * ri + 1) as f32;
            }
        }
    }
    let mut out = Image { w: img.w, h: img.h, rgba: vec![0; img.rgba.len()] };
    for (i, v) in a.iter().enumerate() { out.rgba[i * 4 + 3] = v.round().clamp(0.0, 255.0) as u8; }
    out
}

fn shift(img: &Image, d: i32) -> Image {
    let (w, h) = (img.w as i32, img.h as i32);
    let mut out = Image { w: img.w, h: img.h, rgba: vec![0; img.rgba.len()] };
    for y in 0..h { for x in 0..w {
        let (sx, sy) = (x - d, y - d);
        if sx >= 0 && sy >= 0 { out.rgba[((y * w + x) * 4 + 3) as usize] = img.rgba[((sy * w + sx) * 4 + 3) as usize]; }
    } }
    out
}

/// Puts `layer`'s alpha, filled with `color`, underneath `top` (straight alpha "over").
fn under(top: &mut Image, layer: &Image, color: u32, opacity: f32) {
    let c = crate::fx::rgb(color);
    for (t, l) in top.rgba.chunks_mut(4).zip(layer.rgba.chunks(4)) {
        let (ta, la) = (t[3] as f32 / 255.0, l[3] as f32 / 255.0 * opacity);
        let a = ta + la * (1.0 - ta);
        if a <= 0.0 { continue; }
        for i in 0..3 { t[i] = ((t[i] as f32 / 255.0 * ta + c[i] * la * (1.0 - ta)) / a * 255.0).round() as u8; }
        t[3] = (a * 255.0).round() as u8;
    }
}

/// Text lines centred, coloured `color`, straight RGBA, tight to the text box.
#[cfg(target_os = "android")]
fn glyphs(text: &str, px: f32, bold: bool, color: u32) -> Image {
    crate::android::draw_text(text, px, bold, color).unwrap_or_else(|| glyphs_inter(text, px, bold, color))
}
#[cfg(not(target_os = "android"))]
fn glyphs(text: &str, px: f32, bold: bool, color: u32) -> Image { emoji_desktop(text, px).unwrap_or_else(|| glyphs_inter(text, px, bold, color)) }

/// Desktop screenshots: draws a lone emoji from Noto Color Emoji when it is installed (Android uses the phone's own emoji).
/// shortcut: first codepoint only, so ZWJ sequences and flags show their first part; fine for previews.
#[cfg(not(target_os = "android"))]
fn emoji_desktop(text: &str, px: f32) -> Option<Image> {
    use ab_glyph::{Font, FontRef};
    static F: std::sync::OnceLock<Option<Vec<u8>>> = std::sync::OnceLock::new();
    let bytes = F.get_or_init(|| std::fs::read("/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf").ok()).as_ref()?;
    let ch = text.trim().chars().next()?;
    if text.trim().chars().any(|c| c.is_alphanumeric() && c.is_ascii()) { return None; }
    let font = FontRef::try_from_slice(bytes).ok()?;
    let g = font.glyph_raster_image2(font.glyph_id(ch), 128)?;
    let mut dec = png::Decoder::new(std::io::Cursor::new(g.data));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16);
    let mut r = dec.read_info().ok()?;
    let mut src = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut src).ok()?;
    let (sw, sh) = (info.width, info.height);
    let n = (px * 1.15).ceil().max(1.0) as u32;
    let (w, h) = (n, (n * sh / sw.max(1)).max(1));
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h { for x in 0..w {
        let so = (((y * sh / h) * sw + x * sw / w) * 4) as usize;
        let o = ((y * w + x) * 4) as usize;
        rgba[o..o + 4].copy_from_slice(&src[so..so + 4]);
    } }
    Some(Image { w, h, rgba })
}

fn glyphs_inter(text: &str, px: f32, bold: bool, color: u32) -> Image {
    let font = ab_glyph::FontRef::try_from_slice(if bold { crate::atlas::INTER_BLACK } else { crate::atlas::INTER_BOLD }).expect("bundled font");
    draw_lines(&font, text, px, bold, color)
}

/// Lines in `font`; characters it lacks come from the bundled Inter.
fn draw_lines<F: ab_glyph::Font>(font: &F, text: &str, px: f32, bold: bool, color: u32) -> Image {
    use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
    let fb = FontRef::try_from_slice(if bold { crate::atlas::INTER_BLACK } else { crate::atlas::INTER_BOLD }).expect("bundled font");
    let (sf, sb) = (font.as_scaled(PxScale::from(px)), fb.as_scaled(PxScale::from(px)));
    let own = |ch: char| ch.is_whitespace() || font.glyph_id(ch).0 != 0;
    let adv = |ch: char| if own(ch) { sf.h_advance(sf.glyph_id(ch)) } else { sb.h_advance(sb.glyph_id(ch)) };
    let lines: Vec<&str> = text.split('\n').collect();
    let line_h = (sf.ascent() - sf.descent()) * 1.1;
    let widths: Vec<f32> = lines.iter().map(|l| l.chars().map(adv).sum()).collect();
    let w = widths.iter().cloned().fold(1.0, f32::max).ceil() as u32 + 2;
    let h = (line_h * lines.len() as f32).ceil() as u32 + 2;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let c = crate::fx::rgb(color);
    let mut plot = |o: ab_glyph::OutlinedGlyph| {
        let b = o.px_bounds();
        o.draw(|gx, gy, cov| {
            let (x, y) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
            if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 { return; }
            let i = ((y as u32 * w + x as u32) * 4) as usize;
            let a = (rgba[i + 3] as f32 / 255.0).max(cov);
            for k in 0..3 { rgba[i + k] = (c[k] * 255.0) as u8; }
            rgba[i + 3] = (a * 255.0) as u8;
        });
    };
    for (li, line) in lines.iter().enumerate() {
        let mut pen = (w as f32 - widths[li]) / 2.0;
        let base = 1.0 + li as f32 * line_h + sf.ascent();
        for ch in line.chars() {
            let pos = ab_glyph::point(pen, base);
            let o = if own(ch) { font.outline_glyph(font.glyph_id(ch).with_scale_and_position(px, pos)) } else { fb.outline_glyph(fb.glyph_id(ch).with_scale_and_position(px, pos)) };
            if let Some(o) = o { plot(o); }
            pen += adv(ch);
        }
    }
    Image { w, h, rgba }
}

/// Free fonts (Google Fonts, SIL OFL / Apache) offered for download, like CapCut's font list:
/// display name, path in github.com/google/fonts.
pub const CATALOG: [(&str, &str); 20] = [
    ("Anton", "ofl/anton/Anton-Regular.ttf"), ("Bebas Neue", "ofl/bebasneue/BebasNeue-Regular.ttf"),
    ("Montserrat", "ofl/montserrat/Montserrat%5Bwght%5D.ttf"), ("Poppins Black", "ofl/poppins/Poppins-Black.ttf"),
    ("Oswald", "ofl/oswald/Oswald%5Bwght%5D.ttf"), ("Archivo Black", "ofl/archivoblack/ArchivoBlack-Regular.ttf"),
    ("Bangers", "ofl/bangers/Bangers-Regular.ttf"), ("Luckiest Guy", "apache/luckiestguy/LuckiestGuy-Regular.ttf"),
    ("Bungee", "ofl/bungee/Bungee-Regular.ttf"), ("Righteous", "ofl/righteous/Righteous-Regular.ttf"),
    ("Pacifico", "ofl/pacifico/Pacifico-Regular.ttf"), ("Lobster", "ofl/lobster/Lobster-Regular.ttf"),
    ("Dancing Script", "ofl/dancingscript/DancingScript%5Bwght%5D.ttf"), ("Great Vibes", "ofl/greatvibes/GreatVibes-Regular.ttf"),
    ("Caveat", "ofl/caveat/Caveat%5Bwght%5D.ttf"), ("Permanent Marker", "apache/permanentmarker/PermanentMarker-Regular.ttf"),
    ("Playfair Display", "ofl/playfairdisplay/PlayfairDisplay%5Bwght%5D.ttf"), ("Shrikhand", "ofl/shrikhand/Shrikhand-Regular.ttf"),
    ("Monoton", "ofl/monoton/Monoton-Regular.ttf"), ("Press Start 2P", "ofl/pressstart2p/PressStart2P-Regular.ttf"),
];

pub fn fonts_dir() -> std::path::PathBuf { crate::data_dir().join("fonts") }

/// A font file name safe to join to the fonts folder: no path parts, `.ttf` or `.otf`.
pub fn safe_font(s: &str) -> String {
    let n: String = s.chars().filter(|c| c.is_alphanumeric() || " _-.".contains(*c)).take(60).collect();
    let n = n.trim_start_matches('.').to_string();
    if n.to_lowercase().ends_with(".ttf") || n.to_lowercase().ends_with(".otf") { n } else { String::new() }
}

/// Font files in the fonts folder, sorted.
pub fn installed() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(fonts_dir()).map(|d| d.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| !safe_font(n).is_empty()).collect()).unwrap_or_default();
    v.sort();
    v
}

/// The font's bytes, loaded once.
fn font_bytes(name: &str) -> Option<std::sync::Arc<Vec<u8>>> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    if name.is_empty() || safe_font(name) != name { return None; }
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Vec<u8>>>>> = OnceLock::new();
    let mut c = CACHE.get_or_init(Default::default).lock().ok()?;
    if let Some(b) = c.get(name) { return Some(b.clone()); }
    let b = Arc::new(std::fs::read(fonts_dir().join(name)).ok()?);
    c.insert(name.to_string(), b.clone());
    Some(b)
}

pub fn is_font(bytes: &[u8]) -> bool { bytes.starts_with(&[0, 1, 0, 0]) || bytes.starts_with(b"OTTO") || bytes.starts_with(b"true") }

/// Saves a font after checking it parses; returns its file name.
pub fn install(name: &str, bytes: &[u8]) -> Result<String, String> {
    if bytes.len() > 20 << 20 || !is_font(bytes) || ab_glyph::FontRef::try_from_slice(bytes).is_err() { return Err(crate::i18n::tr("Font tidak bisa dibaca").into()); }
    let stem = std::path::Path::new(name).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = if bytes.starts_with(b"OTTO") { "otf" } else { "ttf" };
    let file = safe_font(&format!("{stem}.{ext}"));
    if file.len() < 5 { return Err(crate::i18n::tr("Font tidak bisa dibaca").into()); }
    std::fs::create_dir_all(fonts_dir()).map_err(|e| e.to_string())?;
    std::fs::write(fonts_dir().join(&file), bytes).map_err(|e| e.to_string())?;
    Ok(file)
}

/// Downloads catalog font `i` (blocking: call off the UI thread).
pub fn download(i: usize) -> Result<String, String> {
    let (name, path) = CATALOG.get(i).ok_or("?")?;
    let url = format!("https://raw.githubusercontent.com/google/fonts/main/{path}");
    #[cfg(target_os = "android")]
    let bytes = crate::android::http_bytes(&url);
    #[cfg(not(target_os = "android"))]
    let bytes = std::process::Command::new("curl").args(["-sfL", "--max-time", "30", &url]).output().ok().filter(|o| o.status.success()).map(|o| o.stdout);
    let bytes = bytes.ok_or_else(|| crate::i18n::tr("Gagal mengunduh font — cek internet").to_string())?;
    install(name, &bytes)
}

/// The catalog entry's file name once downloaded.
pub fn catalog_file(i: usize) -> String { safe_font(&format!("{}.ttf", CATALOG[i].0)) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_render() {
        for style in 0..7 {
            let t = TextStyle { text: "Hi\nEditFly".into(), size: 0.1, color: 0xC8FF2E, style, bold: true, font: String::new() };
            let img = raster(&OKind::Text(t), 40.0);
            assert!(img.w > 40 && img.h > 60);
            assert!(img.rgba.chunks(4).any(|p| p[3] > 200), "style {style} drew nothing");
        }
        assert_eq!(safe_font("../x.ttf"), "x.ttf");
        assert_eq!(safe_font("a/b.exe"), "");
        let a = key(&OKind::Sticker("🔥".into()), 64);
        assert_ne!(a, key(&OKind::Sticker("🔥".into()), 65));
    }
}
