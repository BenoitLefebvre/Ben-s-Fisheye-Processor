struct Params {
    right: vec4f,    // w: horizontal extent at unit distance
    up: vec4f,       // w: vertical extent at unit distance
    back: vec4f,
    position: vec4f,
    dome0: vec4f,
    dome1: vec4f,
    dome2: vec4f,
    circle: vec4f,   // centre (uv), radius (uv)
    spin: vec4f,     // cos, sin of the image rotation; output width, height
};

@group(0) @binding(0) var photo: texture_2d<f32>;
@group(0) @binding(1) var photo_sampler: sampler;
@group(1) @binding(0) var<uniform> params: Params;

@vertex
fn fullscreen(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

struct Hit { uv: vec2f, inside: bool };

fn trace(pixel: vec2f) -> Hit {
    let ndc = vec2f(2.0 * pixel.x / params.spin.z - 1.0, 1.0 - 2.0 * pixel.y / params.spin.w);
    let dir = normalize(params.right.xyz * ndc.x * params.right.w
        + params.up.xyz * ndc.y * params.up.w - params.back.xyz);
    // The camera is always inside the unit sphere: exactly one hit ahead.
    let o = params.position.xyz;
    let b = dot(dir, o);
    let hit = o + dir * (sqrt(max(b * b - dot(o, o) + 1.0, 0.0)) - b);
    let p = vec3f(dot(hit, params.dome0.xyz), dot(hit, params.dome1.xyz), dot(hit, params.dome2.xyz));

    let n = length(p.xz);
    let r = atan2(n, p.y) / 1.5707963267949;
    let q = p.zx / max(n, 1e-9) * r;
    let turned = vec2f(params.spin.x * q.x - params.spin.y * q.y, params.spin.y * q.x + params.spin.x * q.y);
    let uv = params.circle.xy + turned * params.circle.zw;
    return Hit(uv, r <= 1.0 && all(uv >= vec2f(0.0)) && all(uv <= vec2f(1.0)));
}

@fragment
fn view(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    // Analytic-enough gradients by tracing neighbours, then 4 rotated samples.
    let c = trace(pos.xy).uv;
    let dx = (trace(pos.xy + vec2f(1.0, 0.0)).uv - c) * 0.5;
    let dy = (trace(pos.xy + vec2f(0.0, 1.0)).uv - c) * 0.5;
    var offsets = array(vec2f(-0.125, -0.375), vec2f(0.375, -0.125), vec2f(0.125, 0.375), vec2f(-0.375, 0.125));
    var sum = vec3f(0.0);
    for (var i = 0; i < 4; i++) {
        let h = trace(pos.xy + offsets[i]);
        if h.inside {
            sum += textureSampleGrad(photo, photo_sampler, h.uv, dx, dy).rgb;
        }
    }
    return vec4f(sum / 4.0, 1.0);
}

@fragment
fn downsample(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(photo));
    let half_size = max(floor(size / 2.0), vec2f(1.0));
    return textureSampleLevel(photo, photo_sampler, pos.xy / half_size, 0.0);
}
