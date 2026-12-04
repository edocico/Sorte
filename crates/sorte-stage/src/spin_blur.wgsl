//! WGSL shader for centered rotational motion blur (`tex_a` -> linear average) and sharp
//! overlay compositing (`tex_c`) onto the final output target (`tex_b`).

struct BlurParams {
    center: vec2<f32>,
    dtheta: f32,
    step_px: f32,
    inv_size: vec2<f32>,
    r_max: f32,
    n_max: f32,
    overlay_premul: u32,
    use_ign_jitter: u32,
    _pad0: u32,
    _pad1: u32,
};

@group(0) @binding(0) var motion: texture_2d<f32>;
@group(0) @binding(1) var overlay: texture_2d<f32>;
@group(0) @binding(2) var lin: sampler;
@group(0) @binding(3) var<uniform> u: BlurParams;

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(idx & 1u) * 4 - 1);
    let y = f32(i32(idx >> 1u) * 4 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

fn encode_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = saturate(c);
    let lo = 12.92 * x;
    let hi = 1.055 * pow(x, vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055);
    return select(hi, lo, x <= vec3<f32>(0.0031308));
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(textureDimensions(overlay));
    let coord = clamp(vec2<i32>(pos.xy), vec2<i32>(0), max(dims - vec2<i32>(1), vec2<i32>(0)));
    let o = textureLoad(overlay, coord, 0);
    let o_pre = select(vec4<f32>(o.rgb * o.a, o.a), o, u.overlay_premul != 0u);

    let d = pos.xy - u.center;
    let r = length(d);
    if (r > u.r_max || abs(u.dtheta) <= 1e-6) {
        let s = textureLoad(motion, coord, 0);
        let a_lin_inv = 1.0 / max(s.a, 1e-6);
        var c = vec4<f32>(encode_srgb(s.rgb * a_lin_inv) * s.a, s.a);
        c = o_pre + c * (1.0 - o_pre.a);
        let a_out_inv = 1.0 / max(c.a, 1e-6);
        return vec4<f32>(c.rgb * a_out_inv, c.a);
    }

    let n = u32(clamp(ceil(r * abs(u.dtheta) / max(u.step_px, 0.25)), 1.0, u.n_max));
    let da = u.dtheta / f32(n);
    var jitter = 0.0;
    if (n > 1u && u.use_ign_jitter != 0u) {
        let ign = fract(52.9829189 * fract(dot(pos.xy, vec2<f32>(0.06711056, 0.00583715))));
        jitter = (ign - 0.5) * da;
    }
    let a0 = 0.5 * (da - u.dtheta) + jitter;
    let c0 = cos(a0);
    let s0 = sin(a0);
    var v = vec2<f32>(d.x * c0 - d.y * s0, d.x * s0 + d.y * c0);
    let rc = cos(da);
    let rs = sin(da);

    var acc = vec4<f32>(0.0);
    for (var k: u32 = 0u; k < n; k = k + 1u) {
        let uv = (u.center + v) * u.inv_size;
        let s = textureSampleLevel(motion, lin, uv, 0.0);
        acc = acc + vec4<f32>(s.rgb * s.a, s.a);
        v = vec2<f32>(v.x * rc - v.y * rs, v.x * rs + v.y * rc);
    }
    acc = acc / f32(n);

    let a_lin_inv = 1.0 / max(acc.a, 1e-6);
    var c = vec4<f32>(encode_srgb(acc.rgb * a_lin_inv) * acc.a, acc.a);
    c = o_pre + c * (1.0 - o_pre.a);

    let a_out_inv = 1.0 / max(c.a, 1e-6);
    return vec4<f32>(c.rgb * a_out_inv, c.a);
}
