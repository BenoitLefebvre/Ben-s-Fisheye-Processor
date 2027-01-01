struct Params {
    right: vec4f,    // w: horizontal extent at unit distance
    up: vec4f,       // w: vertical extent at unit distance
    back: vec4f,
    position: vec4f, // w: lens, numbered as in `geometry::Lens`
    dome0: vec4f,    // w: half of what the lens covers, in radians
    dome1: vec4f,    // w: the lens's spread there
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

// The same as `geometry::Lens::spread`.
fn lens_spread(angle: f32) -> f32 {
    switch u32(params.position.w) {
        case 1u: { return sin(angle / 2.0); }
        case 2u: { return tan(angle / 2.0); }
        case 3u: { return sin(angle); }
        default: { return angle; }
    }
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
    let angle = atan2(n, p.y);
    let q = p.zx / max(n, 1e-9) * lens_spread(angle) / params.dome1.w;
    let turned = vec2f(params.spin.x * q.x - params.spin.y * q.y, params.spin.y * q.x + params.spin.x * q.y);
    let uv = params.circle.xy + turned * params.circle.zw;
    return Hit(uv, angle <= params.dome0.w && all(uv >= vec2f(0.0)) && all(uv <= vec2f(1.0)));
}

// Weight of a pixel at distance `x` when enlarging: a cubic curve between sharp
// (SOFT = 0, Catmull-Rom) and smooth (SOFT = 1, B-spline). Sharp curves turn
// slanted lines into steps, smooth ones lose detail.
const SOFT: f32 = 0.6;
fn near(x: vec2f) -> vec2f {
    return ((9.0 - 6.0 * SOFT) * x * x * x + (-15.0 + 9.0 * SOFT) * x * x + 6.0 - 2.0 * SOFT) / 6.0;
}
fn far(x: vec2f) -> vec2f {
    let c = (1.0 - SOFT) / 2.0;
    return ((-SOFT - 6.0 * c) * x * x * x + (6.0 * SOFT + 30.0 * c) * x * x
        + (-12.0 * SOFT - 48.0 * c) * x + 8.0 * SOFT + 24.0 * c) / 6.0;
}

// Enlarges using the 4 x 4 pixels around a place, in 9 blended reads.
fn enlarge(uv: vec2f, size: vec2f) -> vec3f {
    let p = uv * size;
    let middle = floor(p - 0.5) + 0.5;
    let f = p - middle;
    let w0 = far(1.0 + f);
    let w1 = near(f);
    let w2 = near(1.0 - f);
    let w3 = far(2.0 - f);
    let w = array(w0, w1 + w2, w3);
    let at = array((middle - 1.0) / size, (middle + w2 / (w1 + w2)) / size, (middle + 2.0) / size);
    var sum = vec3f(0.0);
    for (var y = 0; y < 3; y++) {
        for (var x = 0; x < 3; x++) {
            let place = vec2f(at[x].x, at[y].y);
            sum += textureSampleLevel(photo, photo_sampler, place, 0.0).rgb * w[x].x * w[y].y;
        }
    }
    return clamp(sum, vec3f(0.0), vec3f(1.0));
}

@fragment
fn view(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    // Analytic-enough gradients by tracing neighbours, then 4 rotated samples.
    let c = trace(pos.xy).uv;
    let dx = (trace(pos.xy + vec2f(1.0, 0.0)).uv - c) * 0.5;
    let dy = (trace(pos.xy + vec2f(0.0, 1.0)).uv - c) * 0.5;
    // Smooth enlarging where several samples share one pixel of the photo.
    let size = vec2f(textureDimensions(photo));
    let smoothness = 1.0 - smoothstep(0.5, 1.0, max(length(dx * size), length(dy * size)));
    var offsets = array(vec2f(-0.125, -0.375), vec2f(0.375, -0.125), vec2f(0.125, 0.375), vec2f(-0.375, 0.125));
    var sum = vec3f(0.0);
    for (var i = 0; i < 4; i++) {
        let h = trace(pos.xy + offsets[i]);
        if h.inside {
            var colour = vec3f(0.0);
            if smoothness < 1.0 {
                colour += textureSampleGrad(photo, photo_sampler, h.uv, dx, dy).rgb * (1.0 - smoothness);
            }
            if smoothness > 0.0 {
                colour += enlarge(h.uv, size) * smoothness;
            }
            sum += colour;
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
