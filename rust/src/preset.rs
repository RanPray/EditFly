//! `.preset` files: a project plus the photos, videos and music it uses, in one file, so a template
//! looks and sounds the same on any phone (like Alight Motion's project packages).
//!
//! Layout: `EDITFLY-PRESET2\n`, then a little-endian u32 with the JSON length, the JSON, then the
//! media files one after another. The JSON is `{"format":"editfly.preset","version":2,"name",
//! "project":{...},"media":[{"len":N}, ...]}`; an item inside the project that was packed carries
//! `"blob": i` (index into `media`) instead of a gallery id or path.
use crate::media::Item;
use crate::project::{self, Project};
use serde_json::{json, Value};

const MAGIC: &[u8] = b"EDITFLY-PRESET2\n";
/// Media bigger than this together stays a gallery reference (works on the same phone only).
pub const MAX_MEDIA: usize = 200 * 1024 * 1024;
const MAX_JSON: usize = 4 * 1024 * 1024;
const MAX_BLOBS: usize = 200;

/// File extension from the first bytes, so unpacked media opens with the right decoder.
pub fn sniff(b: &[u8], audio: bool) -> &'static str {
    if b.starts_with(&[0xFF, 0xD8]) { "jpg" }
    else if b.starts_with(b"\x89PNG") { "png" }
    else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" { "webp" }
    else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WAVE" { "wav" }
    else if b.len() > 8 && &b[4..8] == b"ftyp" { if audio { "m4a" } else { "mp4" } }
    else if b.starts_with(b"ID3") || (b.len() > 1 && b[0] == 0xFF && b[1] & 0xE0 == 0xE0) { "mp3" }
    else if b.starts_with(b"OggS") { "ogg" }
    else { "bin" }
}

/// Packs `p`. `read` returns the bytes of a gallery item (None: keep it as a reference).
pub fn pack(p: &Project, name: &str, read: impl Fn(&Item) -> Option<Vec<u8>>) -> Vec<u8> {
    let mut proj = p.to_json();
    let mut blobs: Vec<(i64, Vec<u8>)> = Vec::new();
    let mut total = 0usize;
    let mut fix = |it: &mut Value| {
        let Some(item) = item_of(it) else { return };
        let idx = match blobs.iter().position(|b| b.0 == item.id) {
            Some(i) => Some(i),
            None => match read(&item) {
                Some(b) if total + b.len() <= MAX_MEDIA && blobs.len() < MAX_BLOBS => { total += b.len(); blobs.push((item.id, b)); Some(blobs.len() - 1) }
                _ => None,
            },
        };
        if let Some(i) = idx {
            it["blob"] = json!(i);
            if let Some(o) = it.as_object_mut() { o.remove("path"); }
        }
    };
    each_item(&mut proj, &mut fix);
    // 3D models travel inside the preset too.
    if let Some(os) = proj.get_mut("overlays").and_then(Value::as_array_mut) {
        for o in os {
            let Some(m) = o.get("model").and_then(Value::as_str).map(String::from) else { continue };
            if let Ok(b) = std::fs::read(crate::model::models_dir().join(&m)) {
                if total + b.len() <= MAX_MEDIA && blobs.len() < MAX_BLOBS { total += b.len(); blobs.push((-1, b)); o["model_blob"] = json!(blobs.len() - 1); }
            }
        }
    }
    let head = json!({ "format": "editfly.preset", "version": 2, "name": name, "project": proj, "media": blobs.iter().map(|b| json!({ "len": b.1.len() })).collect::<Vec<_>>() });
    let js = serde_json::to_vec(&head).unwrap_or_default();
    let mut out = Vec::with_capacity(MAGIC.len() + 4 + js.len() + total);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(&js);
    for b in &blobs { out.extend_from_slice(&b.1); }
    out
}

/// Calls `f` on every media item of a project's JSON (clips, then music).
fn each_item(proj: &mut Value, f: &mut dyn FnMut(&mut Value)) {
    if let Some(cs) = proj.get_mut("clips").and_then(Value::as_array_mut) { for c in cs { if let Some(it) = c.get_mut("item") { f(it); } } }
    if let Some(m) = proj.get_mut("music").and_then(|m| m.get_mut("item")) { f(m); }
    if let Some(a) = proj.get_mut("audios").and_then(|a| a.as_array_mut()) { for m in a { if let Some(it) = m.get_mut("item") { f(it); } } }
}

fn item_of(v: &Value) -> Option<Item> {
    let f = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let b = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    Some(Item { id: v.get("id")?.as_i64()?, video: b("video"), audio: b("audio"), dur: f("dur"), w: f("w") as u32, h: f("h") as u32, path: v.get("path").and_then(Value::as_str).map(String::from) })
}

/// Reads a `.preset`, writes its media into `dir` and returns the template name and project.
/// Every length is checked against the file, so a cut or hostile file is refused, never trusted.
pub fn unpack(bytes: &[u8]) -> Result<(String, Project), String> {
    let dir = &project::media_dir();
    let bad = || "File .preset rusak".to_string();
    let rest = bytes.strip_prefix(MAGIC).ok_or_else(bad)?;
    if rest.len() < 4 { return Err(bad()); }
    let n = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
    if n > MAX_JSON || rest.len() < 4 + n { return Err(bad()); }
    let mut head: Value = serde_json::from_slice(&rest[4..4 + n]).map_err(|_| bad())?;
    if head.get("format").and_then(Value::as_str) != Some("editfly.preset") { return Err(bad()); }
    let name: String = head.get("name").and_then(Value::as_str).unwrap_or("Template").chars().take(60).collect();
    let lens: Vec<usize> = head.get("media").and_then(Value::as_array).map(|a| a.iter().take(MAX_BLOBS + 1).map(|m| m.get("len").and_then(Value::as_u64).unwrap_or(u64::MAX) as usize).collect()).unwrap_or_default();
    if lens.len() > MAX_BLOBS { return Err(bad()); }
    let mut off = 4 + n;
    let mut ranges = Vec::new();
    for l in &lens {
        let end = off.checked_add(*l).filter(|e| *e <= rest.len()).ok_or_else(bad)?;
        ranges.push((off, end));
        off = end;
    }
    let mut proj = head.get_mut("project").map(Value::take).ok_or_else(bad)?;
    let mut paths: Vec<Option<String>> = vec![None; ranges.len()];
    let mut err = None;
    let mut fix = |it: &mut Value| {
        if let Some(o) = it.as_object_mut() { o.remove("path"); }
        let Some(i) = it.get("blob").and_then(Value::as_u64).map(|i| i as usize).filter(|i| *i < ranges.len()) else { return };
        if paths[i].is_none() {
            let data = &rest[ranges[i].0..ranges[i].1];
            let audio = it.get("audio").and_then(Value::as_bool).unwrap_or(false);
            let mut h: u64 = 1469598103934665603;
            for b in data.iter().step_by(97).chain(data.iter().rev().take(64)) { h = (*b as u64 ^ h).wrapping_mul(1099511628211); }
            let path = dir.join(format!("{:016x}-{}.{}", h, data.len(), sniff(data, audio)));
            let ok = std::fs::create_dir_all(dir).is_ok() && (path.exists() || std::fs::write(&path, data).is_ok());
            if !ok { err = Some("Tidak bisa menyimpan media".to_string()); return; }
            paths[i] = Some(path.to_string_lossy().into_owned());
        }
        let p = paths[i].clone().unwrap();
        it["id"] = json!(Item::file(p.clone(), false, false, 0.0, 1, 1).id);
        it["path"] = json!(p);
    };
    each_item(&mut proj, &mut fix);
    if let Some(os) = proj.get_mut("overlays").and_then(Value::as_array_mut) {
        for o in os {
            let Some(i) = o.get("model_blob").and_then(Value::as_u64).map(|i| i as usize).filter(|i| *i < ranges.len()) else { continue };
            let name = o.get("model").and_then(Value::as_str).unwrap_or("model.glb").to_string();
            match crate::model::install(&name, &rest[ranges[i].0..ranges[i].1]) { Ok(f) => o["model"] = json!(f), Err(e) => err = Some(e) }
        }
    }
    if let Some(e) = err { return Err(e); }
    let p = Project::from_json(&proj).ok_or_else(bad)?;
    if p.clips.is_empty() { return Err(bad()); }
    Ok((name, p))
}

/// Folder for templates the user imported.
pub fn templates_dir() -> std::path::PathBuf { crate::data_dir().join("templates") }

/// Saves an imported template (its project JSON) so the Templates tab lists it.
pub fn store(name: &str, p: &Project) -> Result<(), String> {
    let dir = templates_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let v = json!({ "name": name, "project": p.to_json() });
    std::fs::write(dir.join(format!("{}.json", p.id)), v.to_string()).map_err(|e| e.to_string())
}

pub fn load_templates() -> Vec<(String, Project)> {
    let Ok(rd) = std::fs::read_dir(templates_dir()) else { return Vec::new() };
    let mut out: Vec<(String, Project)> = rd.flatten().filter_map(|e| {
        let v: Value = serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok()?;
        Some((v.get("name")?.as_str()?.to_string(), Project::from_json(v.get("project")?)?))
    }).collect();
    out.sort_by(|a, b| b.1.id.cmp(&a.1.id));
    out
}

/// Starts a new project from a template that has no slots.
pub fn instantiate(t: &Project, id: u64) -> Project {
    let mut p = t.clone();
    p.id = id;
    p
}

/// A template with the user's media in its slots (in order, repeating if fewer were picked). Each
/// slot keeps its timing, effects, animation and keyframes.
pub fn fill(t: &Project, items: &[Item], id: u64) -> Project {
    let mut p = instantiate(t, id);
    let mut k = 0;
    for c in p.clips.iter_mut().filter(|c| c.slot) {
        let Some(it) = items.get(k % items.len().max(1)).cloned() else { break };
        k += 1;
        let dur = c.dur();
        c.item = it;
        c.slot = false;
        c.ai.faces.clear();
        c.speed = 1.0;
        if c.item.video { c.src_in = 0.0; c.src_out = c.item.dur.min(dur).max(0.1); } else { c.photo_dur = dur; }
    }
    p
}

/// "3 foto · musik" style subtitle.
pub fn describe(p: &Project) -> String {
    let slots = p.clips.iter().filter(|c| c.slot).count();
    let mut s = if slots > 0 { format!("{} {}", slots, crate::i18n::tr(if slots == 1 { "foto/video (1)" } else { "foto/video" })) } else { crate::i18n::tr("siap pakai").to_string() };
    if !p.audios.is_empty() { s.push_str(" · "); s.push_str(crate::i18n::tr("musik")); }
    if !p.overlays.is_empty() { s.push_str(" · "); s.push_str(crate::i18n::tr("teks")); }
    s
}

/// Templates that ship with the app: slot photos with effect stacks, animation and text.
pub fn builtin_templates() -> Vec<(&'static str, Project)> {
    use crate::fx::{find, Fx};
    use crate::project::{Anim, Clip, Overlay, OKind, Ratio};
    let fx = |list: &[(&str, &[(&str, f32)])]| -> Vec<Fx> {
        list.iter().filter_map(|(id, ps)| {
            let mut f = Fx::new(find(id)?);
            for (k, v) in ps.iter() { if let Some(i) = f.spec().params.iter().position(|q| q.0 == *k) { f.p[i] = *v; } }
            Some(f)
        }).collect()
    };
    let slot = |n: i64, dur: f64, anim: Anim, f: Vec<Fx>, fade: bool| {
        let mut c = Clip::new(Item { id: -500 - n, video: false, audio: false, dur: 0.0, w: 1080, h: 1920, path: None });
        c.slot = true; c.photo_dur = dur; c.anim = anim; c.fx = f; c.fade_in = fade; c.fade_out = fade;
        c
    };
    let text = |s: &str, start: f64, dur: f64, style: u8, color: u32, y: f32| {
        let mut o = Overlay::text(start);
        if let OKind::Text(t) = &mut o.kind { t.text = s.into(); t.style = style; t.color = color; }
        o.dur = dur;
        o.anim = Anim::ZoomIn;
        o.keys = vec![crate::project::Key { t: 0.0, x: 0.0, y, scale: 1.0, rot: 0.0, op: 1.0, ease: 3, bz: project::BZ0, wig: [0.0, 0.0, 2.0], cyc: [0.0, 0.0], d3: [0.0, 0.0, 0.0] }];
        o
    };
    let mk = |clips: Vec<Clip>, overlays: Vec<Overlay>, blur: f32| {
        let mut p = Project::new(0, Vec::new());
        p.clips = clips; p.overlays = overlays; p.ratio = Ratio::R9x16; p.bg_blur = blur;
        p
    };
    vec![
        ("Velocity Beat", mk(vec![
            slot(1, 1.2, Anim::None, fx(&[("velocity", &[("period", 0.6)]), ("hd", &[])]), false),
            slot(2, 1.2, Anim::None, fx(&[("velocity", &[("period", 0.6)]), ("rgbsplit", &[("amount", 8.0)])]), false),
            slot(3, 1.6, Anim::None, fx(&[("velocity", &[("period", 0.8)]), ("flash", &[("power", 0.7)])]), false),
        ], vec![], 0.6)),
        ("Neon Glow", mk(vec![slot(1, 4.0, Anim::ZoomIn, fx(&[("glow", &[("amount", 0.9)]), ("pulse", &[]), ("vignette", &[])]), false)],
            vec![text("NEON", 0.4, 3.2, 5, 0x4D9BFF, 0.32)], 0.65)),
        ("Slideshow Halus", mk((1..=5).map(|i| slot(i, 2.4, if i % 2 == 0 { Anim::PanLeft } else { Anim::ZoomIn }, fx(&[("smooth", &[("amount", 0.3)])]), true)).collect(), vec![], 0.65)),
        ("Glitch Pop", mk(vec![
            slot(1, 2.0, Anim::None, fx(&[("glitch", &[]), ("shake", &[("amount", 25.0)])]), false),
            slot(2, 2.0, Anim::None, fx(&[("rgbsplit", &[]), ("zoompulse", &[])]), false),
        ], vec![text("GLITCH", 0.2, 3.6, 1, 0xFFFFFF, -0.3)], 0.35)),
        ("Teks Kinetik", mk(vec![slot(1, 5.0, Anim::ZoomOut, fx(&[("vignette", &[("amount", 0.7)])]), false)],
            vec![text("BUAT", 0.2, 1.4, 2, 0xC8FF2E, -0.1), text("SESUATU", 1.4, 1.6, 1, 0xFFFFFF, 0.0), text("BERGERAK", 2.8, 2.0, 3, 0xFF4D5E, 0.1)], 0.0)),
        ("Zoom Wajah", mk(vec![slot(1, 3.5, Anim::None, fx(&[("squash", &[("amount", 0.0)]), ("hd", &[])]), false)], vec![], 0.65)),
        ("Retro VHS", mk(vec![slot(1, 3.0, Anim::PanRight, fx(&[("vhs", &[]), ("grain", &[]), ("vignette", &[])]), true), slot(2, 3.0, Anim::PanLeft, fx(&[("vhs", &[]), ("grain", &[])]), true)], vec![], 0.35)),
        ("Gepeng Pelan", mk(vec![slot(1, 3.5, Anim::None, fx(&[("squash", &[("amount", 0.45), ("dur", 3.0)])]), false)], vec![], 0.65)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Clip, Music};

    #[test]
    fn pack_unpack_carries_media_and_music() {
        let photo = Item { id: 5, video: false, audio: false, dur: 0.0, w: 10, h: 10, path: None };
        let song = Item { id: 9, video: false, audio: true, dur: 30.0, w: 1, h: 1, path: None };
        let mut p = Project::new(1, vec![photo.clone(), photo.clone()]);
        p.clips[1] = Clip { slot: true, ..p.clips[1].clone() };
        p.audios = vec![Music { item: song.clone(), src_in: 2.0, start: 0.5, dur: 0.0 }, Music { item: song, src_in: 0.0, start: 4.0, dur: 3.0 }];
        let bytes = pack(&p, "Beat", |it| Some(if it.audio { b"ID3song".to_vec() } else { vec![0xFF, 0xD8, 1, 2, 3] }));
        // Two clips share one photo: packed once.
        assert_eq!(bytes.len(), MAGIC.len() + 4 + u32::from_le_bytes(bytes[16..20].try_into().unwrap()) as usize + 5 + 7);
        let (name, q) = unpack(&bytes).expect("unpacks");
        assert_eq!(name, "Beat");
        let pa = q.clips[0].item.path.clone().unwrap();
        assert!(pa.ends_with(".jpg") && std::fs::read(&pa).unwrap() == vec![0xFF, 0xD8, 1, 2, 3]);
        assert!(q.clips[1].slot && q.clips[1].item.path == q.clips[0].item.path);
        let m = q.audios[0].clone();
        assert!(m.item.path.unwrap().ends_with(".mp3") && m.src_in == 2.0 && m.start == 0.5);
        assert_eq!((q.audios.len(), q.audios[1].start, q.audios[1].dur), (2, 4.0, 3.0));
        // Cut files and lies about lengths are refused.
        assert!(unpack(&bytes[..bytes.len() - 1]).is_err());
        assert!(unpack(b"EDITFLY-PRESET2\n\xff\xff\xff\x7f").is_err());
    }
}
