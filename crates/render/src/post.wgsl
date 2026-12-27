// Visualization Post-Process: Volumetric Fog (Global & Zone with shadow-mapped light shafts) + Soft Bloom.
// Uses the shared studio.wgsl header (Globals + LightsUniform + shadow_map + shadow_sampler).

@group(1) @binding(0) var src_tex: texture_2d<f32>;
@group(1) @binding(1) var bloom_tex: texture_2d<f32>;
@group(1) @binding(2) var post_samp: sampler;
@group(1) @binding(3) var depth_tex: texture_2d<f32>;

struct PostParams {
    // x: fog enabled (0/1), y: fog density (0..1), z: fog mode (0 global, 1 zone), w: anisotropy (0..0.9)
    fog: vec4<f32>,
    // rgb: fog linear color, w: bloom intensity (0..1)
    tint_bloom: vec4<f32>,
    // xyz: zone AABB min (mm), w: max fog march distance (mm)
    zone_min: vec4<f32>,
    // xyz: zone AABB max (mm), w: soft edge width (mm)
    zone_max: vec4<f32>,
    // xyz: camera eye (mm), w: ortho half-height in mm (0 when perspective)
    cam_eye: vec4<f32>,
};
@group(1) @binding(4) var<uniform> pp: PostParams;

struct PostOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_post(@builtin(vertex_index) i: u32) -> PostOut {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var o: PostOut;
    o.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    o.uv = vec2<f32>(x, y);
    return o;
}

// Extracts bright highlights and emissive glows for the bloom blur pyramid.
@fragment
fn fs_bloom_extract(v: PostOut) -> @location(0) vec4<f32> {
    let c = textureSampleLevel(src_tex, post_samp, v.uv, 0.0).rgb;
    let lum = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    let knee = 0.25;
    let thresh = 0.72;
    let soft = clamp(lum - thresh + knee, 0.0, 2.0 * knee);
    let contrib = max(lum - thresh, soft * soft / (4.0 * knee + 1e-5)) / max(lum, 1e-4);
    return vec4<f32>(c * clamp(contrib, 0.0, 3.0), 1.0);
}

@fragment
fn fs_bloom_h(v: PostOut) -> @location(0) vec4<f32> {
    let step = vec2<f32>(1.0 / max(f32(textureDimensions(src_tex).x), 1.0), 0.0);
    let w = array<f32, 5>(0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);
    var sum = textureSampleLevel(src_tex, post_samp, v.uv, 0.0).rgb * w[0];
    for (var i = 1; i < 5; i++) {
        let off = step * f32(i) * 1.6;
        sum += (textureSampleLevel(src_tex, post_samp, v.uv + off, 0.0).rgb
              + textureSampleLevel(src_tex, post_samp, v.uv - off, 0.0).rgb) * w[i];
    }
    return vec4<f32>(sum, 1.0);
}

@fragment
fn fs_bloom_v(v: PostOut) -> @location(0) vec4<f32> {
    let step = vec2<f32>(0.0, 1.0 / max(f32(textureDimensions(src_tex).y), 1.0));
    let w = array<f32, 5>(0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);
    var sum = textureSampleLevel(src_tex, post_samp, v.uv, 0.0).rgb * w[0];
    for (var i = 1; i < 5; i++) {
        let off = step * f32(i) * 1.6;
        sum += (textureSampleLevel(src_tex, post_samp, v.uv + off, 0.0).rgb
              + textureSampleLevel(src_tex, post_samp, v.uv - off, 0.0).rgb) * w[i];
    }
    return vec4<f32>(sum, 1.0);
}

// Henyey-Greenstein phase function (normalized so g=0 gives 1.0).
fn hg_phase(cos_theta: f32, g_aniso: f32) -> f32 {
    let g2 = g_aniso * g_aniso;
    let denom = max(1.0 + g2 - 2.0 * g_aniso * cos_theta, 0.05);
    return (1.0 - g2) / (denom * sqrt(denom));
}

fn bayer4(px: vec2<i32>) -> f32 {
    let x = px.x & 3;
    let y = px.y & 3;
    let idx = y * 4 + x;
    let m = array<f32, 16>(
        0.0, 8.0, 2.0, 10.0,
        12.0, 4.0, 14.0, 6.0,
        3.0, 11.0, 1.0, 9.0,
        15.0, 7.0, 13.0, 5.0
    );
    return (m[idx] + 0.5) / 16.0;
}

// Ray-AABB intersection returning (t_enter, t_exit). Miss when t_enter > t_exit.
fn ray_box(ro: vec3<f32>, rd: vec3<f32>, bmin: vec3<f32>, bmax: vec3<f32>) -> vec2<f32> {
    let inv = 1.0 / select(rd, vec3<f32>(1e-6), abs(rd) < vec3<f32>(1e-6));
    let t0 = (bmin - ro) * inv;
    let t1 = (bmax - ro) * inv;
    let tmin = min(t0, t1);
    let tmax = max(t0, t1);
    let enter = max(max(tmin.x, tmin.y), tmin.z);
    let exit = min(min(tmax.x, tmax.y), tmax.z);
    return vec2<f32>(max(enter, 0.0), exit);
}

// Evaluates volumetric in-scattering at world point `p` along view direction `rd`.
fn scatter_at(p: vec3<f32>, rd: vec3<f32>, g_aniso: f32) -> vec3<f32> {
    var accum = pp.tint_bloom.rgb * (0.14 * g.visual.x);
    // Directional Sun shaft (with shadow map check for real god rays).
    let sun = g.measure.yzw;
    let sun_str = length(sun);
    if (sun_str > 1e-4) {
        let sdir = sun / sun_str;
        var vis = 1.0;
        if (lights.info.y > 0.5) {
            vis = shadow_point(0u, p);
        }
        let ph = hg_phase(dot(rd, sdir), g_aniso);
        accum += g.tone.rgb * sun_str * ph * vis * 0.45 * g.visual.x;
    }
    // Placed scene lights volumetric cones & halos.
    let count = min(u32(lights.info.x + 0.5), 16u);
    for (var i = 0u; i < count; i++) {
        let lt = lights.items[i];
        let kind = u32(lt.pos_kind.w + 0.5);
        var src_p = lt.pos_kind.xyz;
        if (kind == 2u) {
            // Tube: closest point on axis segment.
            let proj = clamp(dot(p - src_p, lt.right_w.xyz), -lt.right_w.w, lt.right_w.w);
            src_p = src_p + lt.right_w.xyz * proj;
        } else if (kind == 0u) {
            // Panel: closest point on rectangle.
            let rel = p - src_p;
            let sx = clamp(dot(rel, lt.right_w.xyz), -lt.right_w.w, lt.right_w.w);
            let sy = clamp(dot(rel, lt.up_h.xyz), -lt.up_h.w, lt.up_h.w);
            src_p = src_p + lt.right_w.xyz * sx + lt.up_h.xyz * sy;
        }
        let to_l = src_p - p;
        let dist2 = dot(to_l, to_l);
        let dist = sqrt(max(dist2, 1e-4));
        if (dist > lt.params.y) {
            continue;
        }
        let ldir = to_l / dist;
        let win = clamp(1.0 - pow(dist / max(lt.params.y, 1.0), 4.0), 0.0, 1.0);
        let atten = (win * win) / (dist2 + lt.params.w * lt.params.w + 4.0);
        var cone = 1.0;
        if (kind == 0u || kind == 1u) {
            let cos_a = dot(-ldir, lt.dir_spread.xyz);
            cone = smoothstep(lt.dir_spread.w, lt.color_int.w, cos_a);
        } else if (kind == 2u && lt.dir_spread.w > 0.02) {
            let cos_a = dot(-ldir, lt.dir_spread.xyz);
            cone = smoothstep(lt.dir_spread.w, lt.color_int.w, cos_a);
        }
        if (cone <= 1e-4) {
            continue;
        }
        var vis = 1.0;
        if (lt.params.z >= 0.0) {
            vis = shadow_point(u32(lt.params.z + 0.5), p);
        }
        let ph = hg_phase(dot(rd, ldir), g_aniso);
        accum += lt.color_int.rgb * atten * cone * vis * ph * 0.55;
    }
    return accum;
}

@fragment
fn fs_post_composite(v: PostOut) -> @location(0) vec4<f32> {
    var color = textureSampleLevel(src_tex, post_samp, v.uv, 0.0).rgb;

    // 1. Volumetric Fog (Global or Zone AABB, works in both perspective and orthographic views).
    if (pp.fog.x > 0.5 && pp.fog.y > 1e-4) {
        let px = vec2<i32>(v.pos.xy);
        let last = vec2<i32>(textureDimensions(depth_tex)) - vec2<i32>(1);
        let z_raw = textureLoad(depth_tex, clamp(px, vec2<i32>(0), last), 0).r;
        let ndc = vec2<f32>(v.uv.x * 2.0 - 1.0, 1.0 - v.uv.y * 2.0);
        let max_d = pp.zone_min.w;
        var ro: vec3<f32>;
        var rd: vec3<f32>;
        var surf_d: f32;
        if (pp.cam_eye.w > 0.0) {
            let aspect = g.viewport.x / max(g.viewport.y, 1.0);
            ro = pp.cam_eye.xyz + g.cam_right.xyz * (ndc.x * pp.cam_eye.w * aspect) + g.cam_up.xyz * (ndc.y * pp.cam_eye.w);
            rd = -g.cam_back.xyz;
            let eye_depth = 100000.0 - dot(ro, g.cam_back.xyz);
            let ortho_d = max(z_raw - eye_depth, 0.0);
            surf_d = select(max_d, min(ortho_d, max_d), z_raw > 0.0);
        } else {
            ro = pp.cam_eye.xyz;
            rd = normalize(-g.cam_back.xyz + g.cam_right.xyz * (ndc.x * g.cam_right.w) + g.cam_up.xyz * (ndc.y * g.cam_up.w));
            surf_d = select(max_d, min(z_raw, max_d), z_raw > 0.0);
        }

        var t0 = 0.0;
        var t1 = surf_d;
        if (pp.fog.z > 0.5) {
            let hit = ray_box(ro, rd, pp.zone_min.xyz, pp.zone_max.xyz);
            t0 = hit.x;
            t1 = min(hit.y, surf_d);
        }
        if (t1 > t0 + 1e-3) {
            let steps = 24;
            let span = t1 - t0;
            let ds = span / f32(steps);
            let jitter = bayer4(px);
            // Scale density relative to scene radius so fog looks balanced on both 20 mm parts and 10 m rooms.
            let sigma = (pp.fog.y * pp.fog.y * 1.4) / max(lights.info.z * 2.5, 25.0);
            var trans = 1.0;
            var inscatter = vec3<f32>(0.0);
            for (var s = 0; s < steps; s++) {
                let tm = t0 + (f32(s) + jitter) * ds;
                let p = ro + rd * tm;
                var local_d = sigma;
                if (pp.fog.z > 0.5) {
                    // Smooth fade near the Zone box faces so there's never a harsh box edge.
                    let d_edge = min(p - pp.zone_min.xyz, pp.zone_max.xyz - p);
                    let edge_m = min(min(d_edge.x, d_edge.y), d_edge.z);
                    let fade = smoothstep(0.0, max(pp.zone_max.w, 1.0), edge_m);
                    local_d *= fade;
                }
                if (local_d > 1e-7) {
                    let step_t = exp(-local_d * ds);
                    let lit = scatter_at(p, rd, pp.fog.w);
                    let lit_soft = lit / (vec3<f32>(1.0) + lit * 0.45);
                    inscatter += trans * lit_soft * (1.0 - step_t);
                    trans *= step_t;
                }
            }
            color = color * trans + inscatter;
        }
    }

    // 2. Soft Bloom + gentle highlight rolloff.
    let bloom_amt = pp.tint_bloom.w;
    if (bloom_amt > 1e-4) {
        let glow = textureSampleLevel(bloom_tex, post_samp, v.uv, 0.0).rgb;
        color = color + glow * (bloom_amt * 0.85);
        // Soft Reinhard shoulder only above 1.0 so midtones stay untouched.
        color = color / (vec3<f32>(1.0) + max(color - vec3<f32>(1.0), vec3<f32>(0.0)) * 0.5);
    }

    return vec4<f32>(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
