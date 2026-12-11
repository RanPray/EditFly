// Compositor: draws one layer (clip, text, sticker) onto the output frame with its transform, colour
// grade and up to 8 pixel effects. The same shader renders the editor preview and the exported video.

struct L {
    xf: vec4<f32>,     // centre x, y, width, height (output pixels)
    xf2: vec4<f32>,    // rotation, opacity, flash white, margin (pixels)
    outp: vec4<f32>,   // output width, height, reference scale (short side / 1080), time
    grade: vec4<f32>,  // brightness, contrast, saturation, warmth
    grade2: vec4<f32>, // vignette, effect count, motion blur vector (layer uv)
    mask: vec4<f32>,   // use mask (0/1), mask threshold, softness, 0
    face: vec4<f32>,   // face box in layer uv: cx, cy, w, h (w = 0: none)
    face2: vec4<f32>,  // mode (0 blur, 1 mosaic), amount, 0, 0
    fx: array<vec4<f32>, 32>,
    crop: vec4<f32>,   // texture window x, y, w, h (w = 0: whole); negative size mirrors
    p3: vec4<f32>,     // rotate x, rotate y (radians), depth z (pixels), focal length (0: flat)
    cam: vec4<f32>,    // camera orbit x, orbit y (radians), zoom (0: 1), roll
    cam2: vec4<f32>,   // camera pan x, y, dolly (pixels), extra depth along the layer normal
    side: vec4<f32>,   // tint towards rgb by w (extruded sides)
};

@group(0) @binding(0) var<uniform> u: L;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var mask_tex: texture_2d<f32>;

struct V { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };

fn rot_x(v: vec3<f32>, a: f32) -> vec3<f32> { let c = cos(a); let s = sin(a); return vec3(v.x, v.y * c - v.z * s, v.y * s + v.z * c); }
fn rot_y(v: vec3<f32>, a: f32) -> vec3<f32> { let c = cos(a); let s = sin(a); return vec3(v.x * c + v.z * s, v.y, -v.x * s + v.z * c); }

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> V {
    var corners = array<vec2<f32>, 6>(vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0));
    let c = corners[vi];
    let m = u.xf2.w;
    let size = u.xf.zw;
    // Local position in pixels from the layer centre, grown by the margin for glow, shadow and stroke.
    let lp = (c - 0.5) * (size + 2.0 * m);
    let cs = cos(u.xf2.x);
    let sn = sin(u.xf2.x);
    // Layer in 3D: z rotation, then X and Y tilt, then its depth. Pixels, y down, z away from the viewer.
    let v = rot_y(rot_x(vec3(lp.x * cs - lp.y * sn, lp.x * sn + lp.y * cs, u.cam2.w), u.p3.x), u.p3.y);
    let half = u.outp.xy * 0.5;
    var w = vec3(u.xf.xy - half, u.p3.z) + v - u.cam2.xyz;
    // Camera roll and orbit around the stage centre.
    let cr = cos(-u.cam.w);
    let sr = sin(-u.cam.w);
    w = rot_x(rot_y(vec3(w.x * cr - w.y * sr, w.x * sr + w.y * cr, w.z), -u.cam.y), -u.cam.x);
    // Perspective; with nothing 3D set this is the flat placement (z = 0, w = 1).
    let f = max(u.p3.w, 1.0);
    let zoom = select(u.cam.z, 1.0, u.cam.z <= 0.0);
    let zz = max(w.z + f, f * 0.02);
    let p = w.xy * (f * zoom / zz) + half;
    let ww = zz / f;
    var o: V;
    o.pos = vec4((p.x / u.outp.x * 2.0 - 1.0) * ww, (1.0 - p.y / u.outp.y * 2.0) * ww, 0.0, ww);
    o.uv = lp / max(size, vec2(1.0)) + 0.5;
    return o;
}

fn hash2(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.547); }
fn hash1(n: f32) -> f32 { return fract(sin(n * 127.1 + 311.7) * 43758.547); }

// One layer pixel (premultiplied), transparent outside the layer.
fn raw(uv: vec2<f32>) -> vec4<f32> {
    if (uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0) { return vec4(0.0); }
    var t = uv;
    if (u.crop.z != 0.0) { t = u.crop.xy + uv * u.crop.zw; }
    var c = textureSampleLevel(tex, samp, t, 0.0);
    if (u.mask.x > 0.5) {
        let m = textureSampleLevel(mask_tex, samp, t, 0.0).r;
        c.a = c.a * smoothstep(u.mask.y - u.mask.z * 0.5, u.mask.y + u.mask.z * 0.5, m);
    }
    return vec4(c.rgb * c.a, c.a);
}

fn px() -> vec2<f32> { return u.outp.z / max(u.xf.zw, vec2(1.0)); } // one reference pixel in layer uv

// Effects that move where the layer is read from (mirror, pixelate, glitch).
fn warp(uv0: vec2<f32>) -> vec2<f32> {
    var uv = uv0;
    let n = i32(u.grade2.y);
    for (var i = 0; i < n; i++) {
        let a = u.fx[i * 4];
        let code = i32(a.x);
        if (code == 16) {
            let mode = i32(a.y + 0.5);
            if (mode == 0 || mode == 2) { uv.x = 0.5 - abs(uv.x - 0.5); }
            if (mode == 1 || mode == 2) { uv.y = 0.5 - abs(uv.y - 0.5); }
        } else if (code == 13) {
            let cell = max(a.y * px(), vec2(1e-4));
            uv = (floor(uv / cell) + 0.5) * cell;
        } else if (code == 4) {
            let t = floor(u.outp.w * a.w);
            let row = floor(uv.y * a.z);
            let r = hash1(row * 13.7 + t * 3.1);
            if (r > 0.55) { uv.x = uv.x + (hash1(row + t * 7.3) - 0.5) * 2.0 * a.y * px().x; }
        }
    }
    return uv;
}

fn base(uv: vec2<f32>) -> vec4<f32> { return raw(warp(uv)); }

// Disc blur of radius `r` (layer uv), 24 taps on a golden-angle spiral, rotated per pixel to hide banding.
fn disc(uv: vec2<f32>, r: vec2<f32>, seed: f32) -> vec4<f32> {
    var acc = vec4(0.0);
    let rot = hash2(uv * 911.0 + seed) * 6.2831;
    for (var i = 0; i < 24; i++) {
        let fi = f32(i) + 0.5;
        let ang = fi * 2.39996 + rot;
        let d = sqrt(fi / 24.0);
        acc += base(uv + vec2(cos(ang), sin(ang)) * d * r);
    }
    return acc / 24.0;
}

fn line_blur(uv: vec2<f32>, dir: vec2<f32>, samples: i32) -> vec4<f32> {
    var acc = vec4(0.0);
    let n = max(samples, 2);
    for (var i = 0; i < n; i++) {
        let f = f32(i) / f32(n - 1) - 0.5;
        acc += base(uv + dir * f);
    }
    return acc / f32(n);
}

fn zoom_blur(uv: vec2<f32>, amount: f32, samples: i32) -> vec4<f32> {
    var acc = vec4(0.0);
    let n = max(samples, 2);
    for (var i = 0; i < n; i++) {
        let s = 1.0 - amount * f32(i) / f32(n - 1);
        acc += base(0.5 + (uv - 0.5) * s);
    }
    return acc / f32(n);
}

fn luma(c: vec3<f32>) -> f32 { return dot(c, vec3(0.299, 0.587, 0.114)); }

// Same maths as project::filter_px on the CPU side (and grade() in shape.wgsl).
fn grade(c0: vec3<f32>, uv: vec2<f32>) -> vec3<f32> {
    var c = (c0 - 0.5) * (1.0 + u.grade.y) + 0.5 + u.grade.x;
    let l = luma(c);
    c = l + (c - l) * (1.0 + u.grade.z);
    c = c + vec3(u.grade.w * 0.1, 0.0, -u.grade.w * 0.1);
    let d = length(uv - 0.5) * 1.41421;
    let e = clamp((d - 0.35) / 0.65, 0.0, 1.0);
    c = c * (1.0 - u.grade2.x * e * e * (3.0 - 2.0 * e));
    return clamp(c, vec3(0.0), vec3(1.0));
}

@fragment
fn fs(in: V) -> @location(0) vec4<f32> {
    let uv = in.uv;
    var c = base(uv);
    let mb = u.grade2.zw;
    if (dot(mb, mb) > 1e-8) { c = line_blur(uv, mb, 12); }
    let n = i32(u.grade2.y);
    let t = u.outp.w;
    for (var i = 0; i < n; i++) {
        let a = u.fx[i * 4];
        let b = u.fx[i * 4 + 1];
        let c1 = u.fx[i * 4 + 2].rgb;
        let c2 = u.fx[i * 4 + 3].rgb;
        let code = i32(a.x);
        switch code {
            case 2: { // glow
                let g = disc(uv, a.z * px(), 1.0);
                c = vec4(c.rgb + g.rgb * a.y * (1.0 - c.a * 0.5), max(c.a, g.a * min(a.y, 1.0)));
            }
            case 3: { // rgb split
                let amt = a.y * select(1.0, 0.6 + 0.4 * sin(t * 6.2831 * 2.0), a.w > 0.5);
                let ang = radians(a.z);
                let o = vec2(cos(ang), sin(ang)) * amt * px();
                let r = base(uv + o);
                let bl = base(uv - o);
                c = vec4(r.r, c.g, bl.b, max(c.a, max(r.a, bl.a)));
            }
            case 5: { // vignette
                let d = length(uv - 0.5) * 1.41421 / max(a.z, 0.05);
                let k = 1.0 - a.y * smoothstep(0.4, 1.0, d);
                c = vec4(c.rgb * k, c.a);
            }
            case 6: { // shadow, drawn under the layer
                let s = disc(uv - vec2(0.0, a.z) * px(), max(a.y, 0.5) * px(), 2.0).a * a.w;
                c = c + vec4(0.0, 0.0, 0.0, s) * (1.0 - c.a);
            }
            case 7: { // border around the layer box
                let w = a.y * px();
                let inside = uv.x >= 0.0 && uv.y >= 0.0 && uv.x <= 1.0 && uv.y <= 1.0;
                let edge = uv.x < w.x || uv.y < w.y || uv.x > 1.0 - w.x || uv.y > 1.0 - w.y;
                if (inside && edge) { c = vec4(c1, 1.0); }
            }
            case 8: { // gradient overlay
                let ang = radians(a.y);
                let k = clamp(dot(uv - 0.5, vec2(cos(ang), sin(ang))) + 0.5, 0.0, 1.0);
                let g = mix(c1, c2, k);
                let rgb = select(c.rgb / max(c.a, 1e-4), vec3(0.0), c.a <= 0.0);
                var m = g;
                let mode = i32(a.w + 0.5);
                if (mode == 1) { m = select(1.0 - 2.0 * (1.0 - rgb) * (1.0 - g), 2.0 * rgb * g, rgb < vec3(0.5)); }
                else if (mode == 2) { m = 1.0 - (1.0 - rgb) * (1.0 - g); }
                else if (mode == 3) { m = g * (luma(rgb) * 1.4); }
                c = vec4(mix(rgb, clamp(m, vec3(0.0), vec3(1.0)), a.z) * c.a, c.a);
            }
            case 9: { // soft skin: blur, kept away from edges
                let bl = disc(uv, a.z * px(), 3.0);
                let diff = length(bl.rgb - c.rgb);
                c = mix(c, bl, a.y * (1.0 - smoothstep(0.05, 0.25, diff)));
            }
            case 10: { // HD: unsharp mask plus local contrast
                let bl = disc(uv, 2.0 * px(), 4.0);
                let wide = disc(uv, 18.0 * px(), 5.0);
                var rgb = c.rgb + (c.rgb - bl.rgb) * a.y;
                rgb = rgb + (rgb - wide.rgb) * a.z;
                c = vec4(clamp(rgb, vec3(0.0), vec3(c.a)), c.a);
            }
            case 11: { // stroke around the layer's shape (alpha)
                let w = a.y * px();
                var m = 0.0;
                for (var k = 0; k < 16; k++) {
                    let ang = f32(k) * 0.3927;
                    m = max(m, base(uv + vec2(cos(ang), sin(ang)) * w).a);
                }
                c = c + vec4(c1, 1.0) * m * (1.0 - c.a);
            }
            case 12: { // invert
                c = vec4(mix(c.rgb, c.a - c.rgb, a.y), c.a);
            }
            case 14: { c = zoom_blur(uv, a.y, i32(a.z)); }
            case 15: {
                let ang = radians(a.z);
                c = line_blur(uv, vec2(cos(ang), sin(ang)) * a.y * px(), i32(a.w));
            }
            case 17: { // grain
                let g = (hash2(floor(uv * u.xf.zw) + fract(t * 23.0) * 100.0) - 0.5) * a.y * 0.5;
                c = vec4(clamp(c.rgb + g * c.a, vec3(0.0), vec3(c.a)), c.a);
            }
            case 18: { // VHS: scan lines plus a colour shift
                let o = vec2(a.w * px().x, 0.0);
                let r = base(uv + o).r;
                let line = step(0.5, fract(uv.y * u.xf.w / max(a.z * u.outp.z, 1.0)));
                c = vec4(r, c.g, c.b, c.a);
                c = vec4(c.rgb * (1.0 - a.y * 0.5 * line), c.a);
            }
            case 19: { // light leak: two soft colour blobs drifting across
                let p1 = vec2(0.5 + 0.6 * sin(t * a.z), 0.3 + 0.3 * cos(t * a.z * 0.7));
                let p2 = vec2(0.5 + 0.6 * cos(t * a.z * 0.8 + 1.0), 0.7 + 0.3 * sin(t * a.z * 0.6));
                let l = c1 * smoothstep(0.7, 0.0, length(uv - p1)) + c2 * smoothstep(0.6, 0.0, length(uv - p2));
                c = vec4(min(c.rgb + l * a.y * c.a, vec3(c.a)), c.a);
            }
            case 20: { // velocity punch: zoom blur while the punch is strong
                c = zoom_blur(uv, b.z * 0.004, 10);
            }
            case 21: { // blurred background canvas
                c = disc(uv, vec2(a.y * 0.06), 6.0);
                c = vec4(c.rgb * (1.0 - a.z), c.a);
            }
            default: {}
        }
    }
    // AI face censor.
    if (u.face.z > 0.0) {
        let d = (uv - u.face.xy) / (u.face.zw * 0.5);
        let k = 1.0 - smoothstep(0.85, 1.0, length(d));
        if (k > 0.0) {
            var f: vec4<f32>;
            if (u.face2.x > 0.5) {
                let cell = max(u.face.zw * (0.04 + 0.12 * u.face2.y), vec2(1e-4));
                f = raw((floor(uv / cell) + 0.5) * cell);
            } else {
                f = disc(uv, u.face.zw * 0.12 * u.face2.y, 7.0);
            }
            c = mix(c, f, k);
        }
    }
    if (c.a > 0.0) {
        let rgb = grade(c.rgb / c.a, uv);
        c = vec4(rgb * c.a, c.a);
    }
    c = vec4(mix(c.rgb, vec3(c.a), u.xf2.z), c.a);
    c = vec4(mix(c.rgb, u.side.rgb * c.a, u.side.w), c.a);
    return c * u.xf2.y;
}
