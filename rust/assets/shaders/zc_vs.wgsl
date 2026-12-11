// Zero-copy video: a full-frame triangle whose uv maps display pixels to the decoder buffer
// (rotation and crop folded into a 2x2 matrix plus offset). Compiled to zc_vs.spv with naga.
struct P { m: vec4<f32>, o: vec4<f32> }
var<immediate> p: P;
struct O { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> }
@vertex fn main(@builtin(vertex_index) i: u32) -> O {
    let q = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: O;
    // wgpu clip space (y up); naga flips y when it writes Vulkan SPIR-V, so row 0 lands on top.
    o.pos = vec4<f32>(q.x * 2.0 - 1.0, 1.0 - q.y * 2.0, 0.0, 1.0);
    o.uv = vec2<f32>(p.m.x * q.x + p.m.y * q.y, p.m.z * q.x + p.m.w * q.y) + p.o.xy;
    return o;
}
