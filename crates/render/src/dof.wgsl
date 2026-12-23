// Depth of field (Visualization ▸ Camera). Each pixel is averaged over a disc as wide as it is out of focus, at half size,
// leaving out what lies in front of it: something sharp never colours what's behind it, and only what is itself out of
// focus spreads past its outline. The sharp view then takes that where it's needed.

@group(0) @binding(0) var sharp: texture_2d<f32>;
@group(0) @binding(1) var blurred: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var depth: texture_2d<f32>;
// x: focus distance, y: the distance differences are measured against, z: strength, w: the widest disc's radius, pixels
@group(0) @binding(4) var<uniform> p: vec4<f32>;

const FAR: f32 = 1e30;
const TAPS: i32 = 28;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> Out {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var o: Out;
    o.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    o.uv = vec2<f32>(x, y);
    return o;
}

fn distance_at(px: vec2<i32>) -> f32 {
    let last = vec2<i32>(textureDimensions(depth)) - vec2<i32>(1);
    let z = textureLoad(depth, clamp(px, vec2<i32>(0), last), 0).r;
    return select(FAR, z, z > 0.0);
}

// Whether something nearer than `near` covers this pixel or, smoothed along its outline, some of it: the pixels beside
// such an outline hold a little of its colour.
fn behind(px: vec2<i32>, near: f32) -> bool {
    var least = distance_at(px);
    least = min(least, distance_at(px + vec2<i32>(1, 0)));
    least = min(least, distance_at(px - vec2<i32>(1, 0)));
    least = min(least, distance_at(px + vec2<i32>(0, 1)));
    least = min(least, distance_at(px - vec2<i32>(0, 1)));
    return least >= near;
}

// The radius of a point's disc, in pixels.
fn disc(z: f32) -> f32 {
    // The backdrop (nothing drawn) has no distance: as much as the aperture asks for, not all the way.
    var c = p.z * 0.1;
    if (z < FAR) {
        c = abs(z - p.x) / max(p.y, 1e-6) * p.z;
    }
    return clamp(c, 0.0, 1.0) * p.w;
}

// The k-th point of a spiral that fills a disc of radius 1 evenly, turned by `turn`.
fn spiral(k: i32, turn: f32) -> vec2<f32> {
    let a = f32(k) * 2.3999632 + turn;
    return vec2<f32>(cos(a), sin(a)) * sqrt((f32(k) + 0.5) / f32(TAPS));
}

@fragment
fn fs_gather(v: Out) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(depth));
    // The middle of a half-size pixel lies between four of the view's: this one, as fs_settle and fs_dof take it too.
    let px = vec2<i32>(v.pos.xy) * 2 + vec2<i32>(1);
    let at = vec2<f32>(px) + 0.5;
    let z = distance_at(px);
    let own = disc(z);
    let near = min(z, 1e20) - p.y * 0.02;
    // Sixteen turns of the spiral side by side, which fs_settle evens out: few samples would show as steps.
    let cell = vec2<i32>(v.pos.xy) & vec2<i32>(3);
    let turn = f32((cell.x * 5 + cell.y * 11) & 15) * 0.1499977;
    // Its own disc, over what's level with it or behind.
    var sum = textureSampleLevel(sharp, samp, at / size, 0.0).rgb;
    var n = 1.0;
    if (own > 0.75) {
        // Its own place counts only when nothing else does: beside an outline that holds some of what's in front.
        sum *= 1e-3;
        n = 1e-3;
        for (var k = 0; k < TAPS; k++) {
            let q = vec2<i32>(floor(at + spiral(k, turn) * own));
            if (behind(q, near)) {
                sum += textureLoad(sharp, clamp(q, vec2<i32>(0), vec2<i32>(size) - vec2<i32>(1)), 0).rgb;
                n += 1.0;
            }
        }
    }
    // What's in front and out of focus reaches over it, thinner the wider its disc.
    var over = vec3<f32>(0.0);
    var share = 0.0;
    for (var k = 0; k < TAPS; k++) {
        let s = spiral(k, turn) * p.w;
        let q = at + s;
        let zq = distance_at(vec2<i32>(floor(q)));
        if (zq < near) {
            let reach = disc(zq);
            let w = smoothstep(0.0, 1.0, (reach - length(s)) * 0.25 + 0.5) * p.w * p.w / max(reach * reach, 1.0) / f32(TAPS);
            if (reach > 0.75 && w > 0.0) {
                over += textureSampleLevel(sharp, samp, q / size, 0.0).rgb * w;
                share += w;
            }
        }
    }
    let covered = min(share, 1.0);
    let color = mix(sum / n, over / max(share, 1e-6), covered);
    return vec4<f32>(color, covered);
}

// Evens out the turned spirals: the 4 × 4 half-size pixels around, as far as they're of the same thing or blurred too.
@fragment
fn fs_settle(v: Out) -> @location(0) vec4<f32> {
    let px = vec2<i32>(v.pos.xy);
    let last = vec2<i32>(textureDimensions(blurred)) - vec2<i32>(1);
    let z = distance_at(px * 2 + vec2<i32>(1));
    let own = disc(z);
    var sum = textureLoad(blurred, px, 0) * 1e-3;
    var n = 1e-3;
    for (var k = 0; k < 16; k++) {
        let q = clamp(px + vec2<i32>(k & 3, k >> 2u) - vec2<i32>(2), vec2<i32>(0), last);
        let zq = distance_at(q * 2 + vec2<i32>(1));
        let level = (z >= FAR && zq >= FAR) || abs(zq - z) < p.y * 0.02;
        let w = select(smoothstep(3.0, 8.0, min(own, disc(zq))), 1.0, level);
        sum += textureLoad(blurred, q, 0) * w;
        n += w;
    }
    return sum / n;
}

fn needed(z: f32) -> f32 {
    return smoothstep(0.5, 2.5, disc(z));
}

@fragment
fn fs_dof(v: Out) -> @location(0) vec4<f32> {
    let px = vec2<i32>(v.pos.xy);
    let z = distance_at(px);
    let a = textureLoad(sharp, px, 0);
    // The four half-size pixels around, those that are of something else at another distance left out.
    let half_size = vec2<i32>(textureDimensions(blurred));
    let h = v.pos.xy * 0.5 - 0.5;
    let base = vec2<i32>(floor(h));
    let f = fract(h);
    var sum = vec4<f32>(0.0);
    var n = 0.0;
    for (var k = 0; k < 4; k++) {
        let o = vec2<i32>(k & 1, k >> 1u);
        let q = clamp(base + o, vec2<i32>(0), half_size - vec2<i32>(1));
        let zq = distance_at(q * 2 + vec2<i32>(1));
        let level = select(0.0, 1.0, (z >= FAR && zq >= FAR) || abs(zq - z) < p.y * 0.05);
        let w = (1.0 - abs(f.x - f32(o.x))) * (1.0 - abs(f.y - f32(o.y))) * (level + 1e-3);
        sum += textureLoad(blurred, q, 0) * w;
        n += w;
    }
    let b = sum / n;
    var amount = needed(z);
    // Beside the edge of something nearer and sharper the view has already smoothed that edge: keep it.
    for (var k = 0; k < 4; k++) {
        let side = vec2<i32>(select(0, select(-1, 1, k == 0), k < 2), select(0, select(-1, 1, k == 2), k > 1));
        let zq = distance_at(px + side);
        if (zq < z - p.y * 0.02) {
            amount = min(amount, needed(zq));
        }
    }
    return mix(a, vec4<f32>(b.rgb, 1.0), max(amount, b.a));
}
