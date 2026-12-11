//! 3D models (`.glb`, glTF 2.0 binary): loaded once, drawn on the CPU into a picture for a layer.
//! A z-buffer rasterizer with 2x2 supersampling, base colour (factor, vertex colour, PNG texture) and
//! a soft key light. The picture is redrawn when the model's rotation changes.
use crate::media::Image;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Triangles in model space, centred and scaled to fit a unit sphere.
pub struct Mesh { pos: Vec<[f32; 3]>, nrm: Vec<[f32; 3]>, col: Vec<[f32; 4]>, uv: Vec<[f32; 2]>, tex: Vec<Option<usize>>, texs: Vec<Image> }

pub fn models_dir() -> std::path::PathBuf { crate::data_dir().join("models") }

/// File names of imported models.
pub fn installed() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(models_dir()).map(|d| d.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.ends_with(".glb")).collect()).unwrap_or_default();
    v.sort();
    v
}

pub fn is_glb(b: &[u8]) -> bool { b.starts_with(b"glTF") }

/// Checks and saves a `.glb`; returns its file name.
pub fn install(name: &str, bytes: &[u8]) -> Result<String, String> {
    let bad = || crate::i18n::tr("Model 3D tidak bisa dibaca").to_string();
    if bytes.len() > 60 << 20 || parse(bytes).is_none() { return Err(bad()); }
    let stem: String = std::path::Path::new(name).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default().chars().filter(|c| c.is_alphanumeric() || " _-".contains(*c)).take(50).collect();
    let file = format!("{}.glb", if stem.trim().is_empty() { "model".to_string() } else { stem });
    std::fs::create_dir_all(models_dir()).map_err(|e| e.to_string())?;
    std::fs::write(models_dir().join(&file), bytes).map_err(|e| e.to_string())?;
    Ok(file)
}

fn load(name: &str) -> Option<Arc<Mesh>> {
    if name.contains('/') || name.contains("..") { return None; }
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Mesh>>>> = OnceLock::new();
    let mut c = CACHE.get_or_init(Default::default).lock().ok()?;
    if let Some(m) = c.get(name) { return Some(m.clone()); }
    let m = Arc::new(parse(&std::fs::read(models_dir().join(name)).ok()?)?);
    c.insert(name.to_string(), m.clone());
    Some(m)
}

fn mul(m: &[[f32; 4]; 4], p: [f32; 3], w: f32) -> [f32; 3] {
    [0, 1, 2].map(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r] * w)
}
fn matmul(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut o = [[0.0; 4]; 4];
    for c in 0..4 { for r in 0..4 { o[c][r] = (0..4).map(|k| a[k][r] * b[c][k]).sum(); } }
    o
}
fn norm(v: [f32; 3]) -> [f32; 3] { let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9); [v[0] / l, v[1] / l, v[2] / l] }

pub fn parse(bytes: &[u8]) -> Option<Mesh> {
    let g = gltf::Gltf::from_slice(bytes).ok()?;
    let blob = g.blob.as_deref();
    let mut m = Mesh { pos: Vec::new(), nrm: Vec::new(), col: Vec::new(), uv: Vec::new(), tex: Vec::new(), texs: Vec::new() };
    let mut tex_ids: HashMap<usize, Option<usize>> = HashMap::new();
    let scene = g.default_scene().or_else(|| g.scenes().next())?;
    let mut stack: Vec<(gltf::Node, [[f32; 4]; 4])> = scene.nodes().map(|n| (n, [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]])).collect();
    while let Some((node, parent)) = stack.pop() {
        let world = matmul(&parent, &node.transform().matrix());
        for c in node.children() { stack.push((c, world)); }
        let Some(mesh) = node.mesh() else { continue };
        for prim in mesh.primitives() {
            if prim.mode() != gltf::mesh::Mode::Triangles { continue; }
            let r = prim.reader(|b| match b.source() { gltf::buffer::Source::Bin => blob, _ => None });
            let Some(p) = r.read_positions() else { continue };
            let p: Vec<[f32; 3]> = p.map(|v| mul(&world, v, 1.0)).collect();
            let n: Option<Vec<[f32; 3]>> = r.read_normals().map(|n| n.map(|v| norm(mul(&world, v, 0.0))).collect());
            let vc: Option<Vec<[f32; 4]>> = r.read_colors(0).map(|c| c.into_rgba_f32().collect());
            let uv: Option<Vec<[f32; 2]>> = r.read_tex_coords(0).map(|t| t.into_f32().collect());
            let idx: Vec<u32> = r.read_indices().map(|i| i.into_u32().collect()).unwrap_or_else(|| (0..p.len() as u32).collect());
            let pbr = prim.material().pbr_metallic_roughness();
            let f = pbr.base_color_factor();
            let tex = pbr.base_color_texture().and_then(|info| {
                let img = info.texture().source();
                *tex_ids.entry(img.index()).or_insert_with(|| match img.source() {
                    gltf::image::Source::View { view, .. } => {
                        let data = blob?.get(view.offset()..view.offset() + view.length())?;
                        let t = decode_png(data).or_else(|| decode_jpeg(data))?;
                        m.texs.push(t);
                        Some(m.texs.len() - 1)
                    }
                    // A .glb carries its textures inside; external files (plain .gltf) are not reachable here.
                    _ => None,
                })
            });
            for tri in idx.chunks_exact(3) {
                let ids = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
                if ids.iter().any(|&i| i >= p.len()) { continue; }
                let fnrm = { let (a, b, c) = (p[ids[0]], p[ids[1]], p[ids[2]]); let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]); norm([u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]) };
                for &i in &ids {
                    m.pos.push(p[i]);
                    m.nrm.push(n.as_ref().and_then(|n| n.get(i).copied()).unwrap_or(fnrm));
                    let c = vc.as_ref().and_then(|c| c.get(i).copied()).unwrap_or([1.0; 4]);
                    m.col.push([c[0] * f[0], c[1] * f[1], c[2] * f[2], c[3] * f[3]]);
                    m.uv.push(uv.as_ref().and_then(|u| u.get(i).copied()).unwrap_or([0.0; 2]));
                }
                m.tex.push(tex);
            }
            if m.pos.len() > 3_000_000 { break; }
        }
    }
    if m.pos.is_empty() { return None; }
    // Centre and fit into a unit sphere.
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &m.pos { for k in 0..3 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); } }
    let c = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
    let r = m.pos.iter().map(|p| ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)).sqrt()).fold(1e-6, f32::max);
    for p in &mut m.pos { for k in 0..3 { p[k] = (p[k] - c[k]) / r; } }
    Some(m)
}

fn decode_jpeg(data: &[u8]) -> Option<Image> {
    let mut d = jpeg_decoder::Decoder::new(std::io::Cursor::new(data));
    let px = d.decode().ok()?;
    let info = d.info()?;
    let rgba: Vec<u8> = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => px.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        jpeg_decoder::PixelFormat::L8 => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        jpeg_decoder::PixelFormat::CMYK32 => px.chunks_exact(4).flat_map(|p| { let k = 255 - p[3] as u32; [p[0], p[1], p[2]].map(|c| ((255 - c as u32) * k / 255) as u8).into_iter().chain([255]) }).collect(),
        _ => return None,
    };
    Some(Image { w: info.width as u32, h: info.height as u32, rgba })
}

fn decode_png(data: &[u8]) -> Option<Image> {
    if !data.starts_with(b"\x89PNG") { return None; }
    let mut d = png::Decoder::new(std::io::Cursor::new(data));
    d.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16);
    let mut r = d.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).ok()?;
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf[..(info.width * info.height * 4) as usize].to_vec(),
        png::ColorType::GrayscaleAlpha => buf.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        _ => return None,
    };
    Some(Image { w: info.width, h: info.height, rgba })
}

/// Texture key for a model drawn at `px` with rotation (degrees, rounded).
pub fn key(name: &str, px: u32, rx: i32, ry: i32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (name, px, rx, ry).hash(&mut h);
    (h.finish() & 0x0FFF_FFFF_FFFF_FFFF) | crate::scene::K_TEXT
}

/// Draws the model `px` pixels square, turned by `rx` (pitch) and `ry` (yaw) degrees. Straight RGBA.
pub fn raster(name: &str, px: f32, rx: f32, ry: f32) -> Image {
    let n = px.clamp(16.0, 768.0) as usize;
    let Some(m) = load(name) else { return Image { w: 2, h: 2, rgba: vec![0; 16] } };
    let s = n * 2; // supersampled
    let (cy, sy, cx, sx) = (ry.to_radians().cos(), ry.to_radians().sin(), rx.to_radians().cos(), rx.to_radians().sin());
    // Yaw about Y, then pitch about X; glTF is y up, the picture y down.
    let tf = |p: [f32; 3]| { let x = p[0] * cy + p[2] * sy; let z = -p[0] * sy + p[2] * cy; let y = p[1] * cx - z * sx; [x, y, p[1] * sx + z * cx] };
    let half = s as f32 / 2.0;
    let scale = half * 0.92;
    let light = norm([-0.4, 0.7, 0.8]);
    let mut zb = vec![f32::MIN; s * s];
    let mut px_ = vec![[0f32; 4]; s * s];
    for (t, tri) in m.pos.chunks_exact(3).enumerate() {
        let b = t * 3;
        let v: Vec<[f32; 3]> = tri.iter().map(|&p| tf(p)).collect();
        // Mild perspective, camera at z = +3 looking down -z.
        let sp: Vec<[f32; 3]> = v.iter().map(|q| { let k = 3.0 / (3.0 - q[2]).max(0.5); [half + q[0] * scale * k, half - q[1] * scale * k, q[2]] }).collect();
        let area = (sp[1][0] - sp[0][0]) * (sp[2][1] - sp[0][1]) - (sp[2][0] - sp[0][0]) * (sp[1][1] - sp[0][1]);
        if area.abs() < 1e-6 { continue; }
        let (x0, x1) = (sp.iter().map(|q| q[0]).fold(f32::MAX, f32::min).floor().max(0.0) as usize, sp.iter().map(|q| q[0]).fold(f32::MIN, f32::max).ceil().min(s as f32 - 1.0) as usize);
        let (y0, y1) = (sp.iter().map(|q| q[1]).fold(f32::MAX, f32::min).floor().max(0.0) as usize, sp.iter().map(|q| q[1]).fold(f32::MIN, f32::max).ceil().min(s as f32 - 1.0) as usize);
        if x0 > x1 || y0 > y1 { continue; }
        let nr: Vec<[f32; 3]> = (0..3).map(|i| tf(m.nrm[b + i])).collect();
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((sp[1][0] - fx) * (sp[2][1] - fy) - (sp[2][0] - fx) * (sp[1][1] - fy)) / area;
                let w1 = ((sp[2][0] - fx) * (sp[0][1] - fy) - (sp[0][0] - fx) * (sp[2][1] - fy)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 { continue; }
                let z = w0 * sp[0][2] + w1 * sp[1][2] + w2 * sp[2][2];
                let i = y * s + x;
                if z <= zb[i] { continue; }
                let mut c = [0, 1, 2, 3].map(|k| w0 * m.col[b][k] + w1 * m.col[b + 1][k] + w2 * m.col[b + 2][k]);
                if let Some(ti) = m.tex[t] {
                    let tx = &m.texs[ti];
                    let u = w0 * m.uv[b][0] + w1 * m.uv[b + 1][0] + w2 * m.uv[b + 2][0];
                    let vv = w0 * m.uv[b][1] + w1 * m.uv[b + 1][1] + w2 * m.uv[b + 2][1];
                    let (sx_, sy_) = ((u.rem_euclid(1.0) * tx.w as f32) as u32 % tx.w.max(1), (vv.rem_euclid(1.0) * tx.h as f32) as u32 % tx.h.max(1));
                    let o = ((sy_ * tx.w + sx_) * 4) as usize;
                    for k in 0..4 { c[k] *= tx.rgba[o + k] as f32 / 255.0; }
                }
                if c[3] < 0.05 { continue; }
                let nn = norm([0, 1, 2].map(|k| w0 * nr[0][k] + w1 * nr[1][k] + w2 * nr[2][k]));
                // Two-sided key light plus ambient.
                let d = (nn[0] * light[0] + nn[1] * light[1] + nn[2] * light[2]).abs();
                let l = 0.35 + 0.75 * d;
                zb[i] = z;
                px_[i] = [(c[0] * l).min(1.0), (c[1] * l).min(1.0), (c[2] * l).min(1.0), c[3].min(1.0)];
            }
        }
    }
    // 2x2 down-sample.
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let mut acc = [0f32; 4];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = px_[(y * 2 + dy) * s + x * 2 + dx];
                for k in 0..3 { acc[k] += p[k] * p[3]; }
                acc[3] += p[3];
            }
            let o = (y * n + x) * 4;
            if acc[3] > 0.0 { for k in 0..3 { rgba[o + k] = (acc[k] / acc[3] * 255.0) as u8; } }
            rgba[o + 3] = (acc[3] / 4.0 * 255.0) as u8;
        }
    }
    Image { w: n as u32, h: n as u32, rgba }
}

#[cfg(test)]
mod tests {
    /// A one-triangle .glb built by hand.
    fn tiny_glb() -> Vec<u8> {
        let pos: [f32; 9] = [-1.0, -1.0, 0.0, 1.0, -1.0, 0.0, 0.0, 1.0, 0.0];
        let bin: Vec<u8> = pos.iter().flat_map(|f| f.to_le_bytes()).collect();
        let json = format!(r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}}}}]}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[-1,-1,0],"max":[1,1,0]}}],"bufferViews":[{{"buffer":0,"byteLength":36}}],"buffers":[{{"byteLength":36}}],"materials":[]}}"#);
        let mut j = json.into_bytes();
        while j.len() % 4 != 0 { j.push(b' '); }
        let total = 12 + 8 + j.len() + 8 + bin.len();
        let mut out = Vec::new();
        out.extend(b"glTF"); out.extend(2u32.to_le_bytes()); out.extend((total as u32).to_le_bytes());
        out.extend((j.len() as u32).to_le_bytes()); out.extend(b"JSON"); out.extend(&j);
        out.extend((bin.len() as u32).to_le_bytes()); out.extend(b"BIN\0"); out.extend(&bin);
        out
    }

    #[test]
    fn draws_a_triangle() {
        let m = super::parse(&tiny_glb()).expect("parses");
        assert_eq!(m.pos.len(), 3);
        let dir = crate::data_dir().join("models");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("test-tri.glb"), tiny_glb()).unwrap();
        let img = super::raster("test-tri.glb", 64.0, 0.0, 0.0);
        assert_eq!(img.w, 64);
        let centre = ((32 * 64 + 32) * 4 + 3) as usize;
        assert!(img.rgba[centre] > 200, "triangle centre not drawn");
        assert!(img.rgba[3] == 0, "corner should be empty");
        let side = super::raster("test-tri.glb", 64.0, 0.0, 90.0);
        assert!(side.rgba.chunks(4).filter(|p| p[3] > 0).count() < img.rgba.chunks(4).filter(|p| p[3] > 0).count() / 4, "edge-on triangle should almost vanish");
    }
}

