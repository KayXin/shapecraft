// Decals (Visualization): a picture projected onto a body, drawn over the body's own triangles.

struct Decal {
    // xyz centre, w opacity
    center: vec4<f32>,
    // the picture's right and up (unit) with half its width and height
    right: vec4<f32>,
    up: vec4<f32>,
    // xyz out of the surface; w 1 = wrapped around an axis; 2 = a custom material, xyz how far the picture is stretched
    // along its own three axes
    out: vec4<f32>,
    // cylindrical: a point on the axis (which runs along `up`) and the radius; a custom material's turns
    axis: vec4<f32>,
    // x, y: cos and sin of the rotation; z: the only face it shows on (-1: any facing it); w: how far it reaches.
    // A custom material's: metal, gloss, how much it bends light, how much it glows.
    misc: vec4<f32>,
    // Body's animated model matrix (identity when resting).
    model: mat4x4<f32>,
};
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;
@group(1) @binding(2) var<uniform> d: Decal;

struct MeshIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) face: u32,
    @location(3) curv: f32,
};

struct DecalOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) @interpolate(flat) face: u32,
    @location(2) world: vec3<f32>,
    @location(3) local_pos: vec3<f32>,
    @location(4) local_normal: vec3<f32>,
};

fn decal_normal_mat3(m: mat4x4<f32>) -> mat3x3<f32> {
    let c0 = m[0].xyz;
    let c1 = m[1].xyz;
    let c2 = m[2].xyz;
    return mat3x3<f32>(cross(c1, c2), cross(c2, c0), cross(c0, c1));
}

@vertex
fn vs_decal(v: MeshIn) -> DecalOut {
    var o: DecalOut;
    let world = (d.model * vec4<f32>(v.pos, 1.0)).xyz;
    // A little towards the eye, so the picture wins over the face it lies on.
    let to_eye = g.eye.xyz - world * g.eye.w;
    o.clip = g.view_proj * vec4<f32>(world + to_eye * 0.0008, 1.0);
    o.normal = normalize(decal_normal_mat3(d.model) * v.normal + vec3<f32>(1e-9, 0.0, 0.0));
    o.face = v.face;
    o.world = world;
    o.local_pos = v.pos;
    o.local_normal = v.normal;
    return o;
}

@fragment
fn fs_decal(v: DecalOut) -> @location(0) vec4<f32> {
    let n = normalize(v.normal);
    if (d.out.w > 1.5) {
        return material(v, n);
    }
    let ln = normalize(v.local_normal);
    let rel = v.local_pos - d.center.xyz;
    var s = dot(rel, d.right.xyz);
    var t = dot(rel, d.up.xyz);
    var facing = dot(ln, d.out.xyz);
    var reach = abs(dot(rel, d.out.xyz));
    if (d.out.w > 0.5) {
        // Wrapped: the arc length around the axis, and the height along it.
        let q = v.local_pos - d.axis.xyz;
        let r = q - d.up.xyz * dot(q, d.up.xyz);
        let len = max(length(r), 1e-6);
        s = atan2(dot(r, d.right.xyz), dot(r, d.out.xyz)) * d.axis.w;
        facing = dot(ln, r / len);
        reach = abs(len - d.axis.w);
    }
    // Turned by the rotation (the picture turns counter-clockwise, so it's sampled the other way).
    let rs = d.misc.x * s + d.misc.y * t;
    let rt = -d.misc.y * s + d.misc.x * t;
    let uv = vec2<f32>(rs / (2.0 * d.right.w) + 0.5, 0.5 - rt / (2.0 * d.up.w));
    let c = textureSampleLevel(tex, samp, uv, 0.0);
    let face_ok = d.misc.z < 0.0 || abs(f32(v.face) - d.misc.z) < 0.5;
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || facing < 0.2 || reach > d.misc.w || !face_ok) {
        discard;
    }
    if (cut_away(v.world)) {
        discard;
    }
    // Lit a little by the surface's light: printed pictures stay bright on the darker walls (s13-009).
    let shade = studio_shade(n);
    let most = max(shade.x + shade.y, 1.0);
    let light = mix(g.tone.rgb, (vec3<f32>(shade.x) + g.tone.rgb * shade.y) / most, 0.35);
    return vec4<f32>(c.rgb * light * g.visual.x, c.a * d.center.w);
}

// A custom material: the picture tiled over the body, each face taking the two axes it faces least (box projection),
// lit as the body's own material would be.
fn unturned(p: vec3<f32>) -> vec3<f32> {
    let c = cos(d.axis.xyz);
    let s = sin(d.axis.xyz);
    var q = vec3<f32>(p.x * c.z + p.y * s.z, -p.x * s.z + p.y * c.z, p.z);
    q = vec3<f32>(q.x * c.y - q.z * s.y, q.y, q.x * s.y + q.z * c.y);
    return vec3<f32>(q.x, q.y * c.x + q.z * s.x, -q.y * s.x + q.z * c.x);
}

fn material(v: DecalOut, n: vec3<f32>) -> vec4<f32> {
    if (cut_away(v.world)) {
        discard;
    }
    // The picture turns by the body's material turning the other way: the place and the normal it's looked up with.
    let q = unturned(v.local_pos - d.center.xyz) / max(d.out.xyz, vec3<f32>(1e-3));
    let a = abs(unturned(normalize(v.local_normal)));
    var st = vec2<f32>(q.x, q.y);
    if (a.x >= a.y && a.x >= a.z) {
        st = vec2<f32>(q.y, q.z);
    } else if (a.y >= a.z) {
        st = vec2<f32>(q.x, q.z);
    }
    let uv = vec2<f32>(fract(st.x / d.right.w), fract(-st.y / d.up.w));
    let c = textureSampleLevel(tex, samp, uv, 0.0);
    if (g.visual.w < 0.5) {
        let shade = studio_shade(n);
        return vec4<f32>(c.rgb * (shade.x + shade.y), d.center.w);
    }
    var facing = n;
    let to_eye = normalize(g.eye.xyz - v.world * g.eye.w);
    if (dot(n, to_eye) < 0.0) {
        facing = -n;
    }
    let lit = material_light(v.world, c.rgb, facing, to_eye, d.misc.x, d.misc.y, d.misc.z);
    return vec4<f32>(mix(lit.color, c.rgb * 1.8, d.misc.w), d.center.w);
}
