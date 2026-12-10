// Liquid Glass: frosted backdrop, lens refraction near the rim, chromatic edge, rim light and the
// darker inner edge iOS 27 added so glass never looks see-through. Rim band, colour split, inner glow
// and vibrancy follow nikdelvin/liquid-glass (MIT): strong bending in a narrow band, calm middle.
struct Globals { size: vec2<f32>, srgb: f32, scale: f32 };
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var blurred: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var sharp: texture_2d<f32>;

struct Inst {
  @location(0) rect: vec4<f32>,    // x, y, w, h in pixels
  @location(1) tint: vec4<f32>,    // colour mixed over the backdrop, alpha = amount
  @location(2) params: vec4<f32>,  // radius, refraction (0..1), frost (0 sharp .. 1 blurred), opacity
  @location(3) extra: vec4<f32>,   // rim light, dark edge, gloss, lens zoom
};

struct VOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) local: vec2<f32>,
  @location(1) half: vec2<f32>,
  @location(2) tint: vec4<f32>,
  @location(3) params: vec4<f32>,
  @location(4) extra: vec4<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, i: Inst) -> VOut {
  var corners = array<vec2<f32>, 6>(vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0));
  let p = i.rect.xy + corners[vi] * i.rect.zw;
  var o: VOut;
  o.pos = vec4(p.x / g.size.x * 2.0 - 1.0, 1.0 - p.y / g.size.y * 2.0, 0.0, 1.0);
  o.half = i.rect.zw * 0.5;
  o.local = p - (i.rect.xy + o.half);
  o.tint = i.tint;
  o.params = i.params;
  o.extra = i.extra;
  return o;
}

fn sdbox(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
  let q = abs(p) - b + vec2(r);
  return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Outward normal of the rounded box at p.
fn sdnormal(p: vec2<f32>, b: vec2<f32>, r: f32) -> vec2<f32> {
  let q = abs(p) - b + vec2(r);
  var n: vec2<f32>;
  if (q.x > 0.0 && q.y > 0.0) { n = normalize(q); }
  else if (q.x > q.y) { n = vec2(1.0, 0.0); }
  else { n = vec2(0.0, 1.0); }
  let s = select(vec2(-1.0), vec2(1.0), p >= vec2(0.0));
  return n * s;
}

fn backdrop(uv: vec2<f32>, frost: f32) -> vec3<f32> {
  let b = textureSampleLevel(blurred, samp, uv, 0.0).rgb;
  let s = textureSampleLevel(sharp, samp, uv, 0.0).rgb;
  return mix(s, b, frost);
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
  let r = min(v.params.x, min(v.half.x, v.half.y));
  let d = sdbox(v.local, v.half, r);
  let aa = clamp(0.5 - d, 0.0, 1.0);
  if (aa <= 0.0) { discard; }
  let n = sdnormal(v.local, v.half, r);
  let inside = -d;

  // Lens: the rim bends the backdrop inward; the zoom factor magnifies the middle (pressed lens).
  let edge = clamp(min(v.half.x, v.half.y) * 0.9, 4.0, 24.0 * g.scale);
  let k = 1.0 - clamp(inside / edge, 0.0, 1.0);
  let bend = k * k;
  let shift = -n * bend * 26.0 * g.scale * v.params.y;
  let zoomed = v.local / max(v.extra.w, 0.01) - v.local;
  let base = v.pos.xy + shift + zoomed;
  let px = 1.0 / g.size;
  // Slight colour fringing on the rim, like real glass.
  let ca = n * bend * 4.0 * g.scale * v.params.y;
  let rr = backdrop((base + ca) * px, v.params.z).r;
  let gg = backdrop(base * px, v.params.z).g;
  let bb = backdrop((base - ca) * px, v.params.z).b;
  var col = vec3(rr, gg, bb);

  // Vibrancy: a little brighter and more saturated than what is behind.
  let l = dot(col, vec3(0.2126, 0.7152, 0.0722));
  col = mix(vec3(l), col, 1.5) * 1.1 + 0.01;
  col = mix(col, v.tint.rgb, v.tint.a);

  // Gloss on the upper half.
  let gloss = (1.0 - smoothstep(-v.half.y, v.half.y * 0.3, v.local.y)) * v.extra.z;
  col = col + vec3(gloss);

  // Inner dark edge (iOS 27) and a thin rim light that is brightest towards the top-left.
  let dark = (1.0 - smoothstep(0.0, 5.0 * g.scale, inside)) * v.extra.y;
  col = col * (1.0 - dark * 0.45);
  let rim = 1.0 - smoothstep(0.0, 1.2 * g.scale, inside);
  let light = 0.35 + 0.65 * max(0.0, dot(n, normalize(vec2(-0.55, -0.85))));
  let light2 = 0.25 * max(0.0, dot(n, normalize(vec2(0.55, 0.85))));
  col = col + vec3(rim * (light + light2) * v.extra.x);
  // Inset white glow, about 4 dp deep.
  let glow = exp(-inside / (2.0 * g.scale));
  col = mix(col, vec3(1.0), glow * 0.5 * v.extra.x);

  let a = aa * v.params.w;
  return vec4(clamp(col, vec3(0.0), vec3(1.0)) * a, a);
}
