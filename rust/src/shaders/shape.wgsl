// Rounded rectangles, gradients, soft shadows and atlas glyphs (text and icons), one instanced quad each.
struct Globals { size: vec2<f32>, srgb: f32, scale: f32 };
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var pics: texture_2d<f32>;
@group(0) @binding(4) var stage0: texture_2d<f32>;
@group(0) @binding(5) var stage1: texture_2d<f32>;

struct Inst {
  @location(0) rect: vec4<f32>,    // x, y, w, h in pixels
  @location(1) uv: vec4<f32>,      // atlas u0, v0, u1, v1
  @location(2) color: vec4<f32>,   // straight alpha
  @location(3) color2: vec4<f32>,  // gradient end colour
  @location(4) params: vec4<f32>,  // radius, kind, softness, border width
};
// Pictures (kind 4 thumbnail, 5/6 stage slot): color = (brightness, contrast, saturation, opacity),
// color2 = (rotation in radians, warmth, vignette, unused). Must match `project::filter_px` on the CPU.

struct VOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) local: vec2<f32>,
  @location(1) half: vec2<f32>,
  @location(2) uv: vec2<f32>,
  @location(3) color: vec4<f32>,
  @location(4) color2: vec4<f32>,
  @location(5) params: vec4<f32>,
  @location(6) t: f32,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, i: Inst) -> VOut {
  var corners = array<vec2<f32>, 6>(vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0));
  let c = corners[vi];
  // Shadows grow past their rectangle by their softness.
  var pad = 0.0;
  if (i.params.y > 2.5) { pad = i.params.z * 2.0; }
  let p = i.rect.xy - vec2(pad) + c * (i.rect.zw + vec2(2.0 * pad));
  var o: VOut;
  var q = p;
  if (i.params.y > 4.5) {
    let ctr = i.rect.xy + i.rect.zw * 0.5;
    let a = i.color2.x;
    let d = p - ctr;
    q = ctr + vec2(d.x * cos(a) - d.y * sin(a), d.x * sin(a) + d.y * cos(a));
  }
  o.pos = vec4(q.x / g.size.x * 2.0 - 1.0, 1.0 - q.y / g.size.y * 2.0, 0.0, 1.0);
  o.half = i.rect.zw * 0.5;
  o.local = p - (i.rect.xy + o.half);
  o.uv = mix(i.uv.xy, i.uv.zw, c);
  o.color = i.color;
  o.color2 = i.color2;
  o.params = i.params;
  o.t = (p.y - i.rect.y) / max(i.rect.w, 1.0);
  return o;
}

fn sdbox(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
  let q = abs(p) - b + vec2(r);
  return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn grade(c0: vec3<f32>, f: vec4<f32>, f2: vec4<f32>, uv: vec2<f32>) -> vec3<f32> {
  var c = (c0 - vec3(0.5)) * (1.0 + f.y) + vec3(0.5) + vec3(f.x);
  let l = dot(c, vec3(0.299, 0.587, 0.114));
  c = mix(vec3(l), c, 1.0 + f.z);
  c = c + vec3(f2.y * 0.1, 0.0, -f2.y * 0.1);
  let d = length(uv - vec2(0.5)) * 1.4142;
  c = c * (1.0 - f2.z * smoothstep(0.35, 1.0, d));
  return clamp(c, vec3(0.0), vec3(1.0));
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
  let kind = v.params.y;
  var col: vec4<f32>;
  if (kind > 3.5) {
    var t: vec4<f32>;
    var luv = (v.local + v.half) / max(v.half * 2.0, vec2(1.0));
    if (kind < 4.5) { t = textureSampleLevel(pics, samp, v.uv, 0.0); }
    else if (kind < 5.5) { t = textureSampleLevel(stage0, samp, v.uv, 0.0); }
    else { t = textureSampleLevel(stage1, samp, v.uv, 0.0); }
    let r = min(v.params.x, min(v.half.x, v.half.y));
    var a = clamp(0.5 - sdbox(v.local, v.half, r), 0.0, 1.0) * v.color.w;
    if (kind < 4.5) { a = a * t.a; } // thumbnails keep their transparency (emoji, stickers)
    col = vec4(grade(t.rgb, v.color, v.color2, luv), a);
    return vec4(col.rgb * col.a, col.a);
  }
  if (kind > 0.5 && kind < 1.5) {
    let a = textureSampleLevel(atlas, samp, v.uv, 0.0).r;
    col = vec4(v.color.rgb, v.color.a * a);
  } else {
    let r = min(v.params.x, min(v.half.x, v.half.y));
    let d = sdbox(v.local, v.half, r);
    var a: f32;
    if (kind > 2.5) {
      a = 1.0 - smoothstep(-v.params.z, v.params.z, d);
    } else {
      a = clamp(0.5 - d, 0.0, 1.0);
    }
    var c = v.color;
    if (kind > 1.5 && kind < 2.5) { c = mix(v.color, v.color2, clamp(v.t, 0.0, 1.0)); }
    if (v.params.w > 0.0) { a = a * clamp(0.5 + d + v.params.w, 0.0, 1.0); }
    col = vec4(c.rgb, c.a * a);
  }
  return vec4(col.rgb * col.a, col.a);
}
