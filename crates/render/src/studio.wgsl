// What the bodies', decals' and post-process shaders share: the view, the environment,
// real-time shadow atlas, placeable scene lights and how a material is lit.

struct Globals {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    // width, height, 1/width, 1/height (pixels)
    viewport: vec4<f32>,
    // w: 1 when Section View is on
    light: vec4<f32>,
    // section plane normal (xyz) and offset (w); n·p > w is cut away
    section: vec4<f32>,
    // surface analysis: x mode (0 none, 1 zebra, 2 curvature, 3 print layers), y 1 = vertical stripes, z scale (layer mm)
    analysis: vec4<f32>,
    // x: light intensity (Visualization), y: backdrop brightness, z: light rotation rad, w: 1 in Visualization
    visual: vec4<f32>,
    // rgb: the lamps' and the sun's colour (their surroundings keep their own), w: how soft they are, 0..1 (Visualization)
    tone: vec4<f32>,
    // The camera's right, up and back directions; right.w / up.w: tan of half the field of view across / up,
    // back.w: the backdrop's mip level
    cam_right: vec4<f32>,
    cam_up: vec4<f32>,
    cam_back: vec4<f32>,
    // A custom environment (the user's panorama): x 1 when selected, y log2 of its width, z its highest mip level.
    // w: how much thicker than usual lines are drawn (dashes grow with them)
    envp: vec4<f32>,
    // While sketching: the sketch plane's normal, on the viewer's side, and its offset
    sketch: vec4<f32>,
    // x: how solid what's in front of the sketch plane is drawn (0: not sketching); yzw: the background (sRGB)
    sketch_look: vec4<f32>,
    // x: how long a pixel is where the camera looks, in millimetres; yzw: towards the sun, as long as it is strong
    // (Visualization's Sunlight)
    measure: vec4<f32>,
};

struct GpuLight {
    // xyz: position (mm), w: kind (0 Panel, 1 Spot, 2 Tube, 3 Bulb)
    pos_kind: vec4<f32>,
    // xyz: unit aim direction, w: cos(outer half-angle)
    dir_spread: vec4<f32>,
    // xyz: unit right axis, w: half_width (mm)
    right_w: vec4<f32>,
    // xyz: unit up axis, w: half_height (mm)
    up_h: vec4<f32>,
    // rgb: linear color * physical power, w: cos(inner half-angle)
    color_int: vec4<f32>,
    // x: softness (0..1), y: max_distance (mm), z: shadow atlas tile (-1 none, 0..3), w: emitter radius (mm)
    params: vec4<f32>,
};

struct LightsUniform {
    // x: active light count, y: 1 when sun shadow tile 0 is valid, z: scene radius (mm), w: global softness
    info: vec4<f32>,
    // Per-tile normal-offset bias (mm)
    shadow_bias: vec4<f32>,
    shadow_vp: array<mat4x4<f32>, 4>,
    items: array<GpuLight, 16>,
};

@group(0) @binding(0) var<uniform> g: Globals;
// The custom environment, prefiltered (envmap.rs): radiance with blurrier mip levels, and diffuse irradiance.
@group(0) @binding(1) var env_radiance: texture_2d<f32>;
@group(0) @binding(2) var env_irradiance: texture_2d<f32>;
@group(0) @binding(3) var env_sampler: sampler;
@group(0) @binding(4) var<uniform> lights: LightsUniform;
@group(0) @binding(5) var shadow_map: texture_depth_2d;
@group(0) @binding(6) var shadow_sampler: sampler_comparison;

// Where a direction falls in the equirectangular panorama (as envmap.rs maps it), turned by Light Rotation.
fn env_uv(d: vec3<f32>) -> vec2<f32> {
    let phi = atan2(d.y, d.x) - g.visual.z;
    let u = fract(0.75 - phi / 6.28318531);
    let v = acos(clamp(d.z / max(length(d), 1e-6), -1.0, 1.0)) / 3.14159265;
    return vec2<f32>(u, v);
}

// The panorama's light along a direction, blurred as a surface this rough would see it: lod is counted for a
// 2048-wide map (0 sharp .. 9 a 4×2 blur), whatever size the panorama is.
fn env_radiance_at(d: vec3<f32>, lod2048: f32) -> vec3<f32> {
    let lod = clamp(lod2048 - (11.0 - g.envp.y), 0.0, g.envp.z);
    return textureSampleLevel(env_radiance, env_sampler, env_uv(d), lod).rgb;
}

fn cut_away(p: vec3<f32>) -> bool {
    return g.light.w > 0.5 && dot(g.section.xyz, p) > g.section.w;
}

// ---- 2x2 soft shadow atlas ----

fn tile_vp(tile: u32) -> mat4x4<f32> {
    if (tile == 0u) {
        return lights.shadow_vp[0];
    }
    if (tile == 1u) {
        return lights.shadow_vp[1];
    }
    if (tile == 2u) {
        return lights.shadow_vp[2];
    }
    return lights.shadow_vp[3];
}

fn tile_bias(tile: u32) -> f32 {
    if (tile == 0u) {
        return lights.shadow_bias.x;
    }
    if (tile == 1u) {
        return lights.shadow_bias.y;
    }
    if (tile == 2u) {
        return lights.shadow_bias.z;
    }
    return lights.shadow_bias.w;
}

fn tile_origin(tile: u32) -> vec2<f32> {
    return vec2<f32>(f32(tile & 1u) * 0.5, f32((tile >> 1u) & 1u) * 0.5);
}

// Single shadow sample for volumetric raymarching (fast, works in non-uniform loops).
fn shadow_point(tile: u32, world: vec3<f32>) -> f32 {
    let clip = tile_vp(tile) * vec4<f32>(world, 1.0);
    if (clip.w <= 1e-5) {
        return 1.0;
    }
    let ndc = clip.xyz / clip.w;
    if (ndc.x < -0.99 || ndc.x > 0.99 || ndc.y < -0.99 || ndc.y > 0.99 || ndc.z <= 0.0 || ndc.z >= 1.0) {
        return 1.0;
    }
    let local_uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let atlas_uv = tile_origin(tile) + clamp(local_uv, vec2<f32>(0.002), vec2<f32>(0.998)) * 0.5;
    return textureSampleCompareLevel(shadow_map, shadow_sampler, atlas_uv, ndc.z - 0.0015);
}

// 12-tap Vogel-disc PCF soft shadow sampling for surfaces.
fn shadow_factor(tile: u32, world: vec3<f32>, n: vec3<f32>, softness: f32) -> f32 {
    let bias = tile_bias(tile);
    let clip = tile_vp(tile) * vec4<f32>(world + n * bias, 1.0);
    if (clip.w <= 1e-5) {
        return 1.0;
    }
    let ndc = clip.xyz / clip.w;
    if (ndc.x < -0.995 || ndc.x > 0.995 || ndc.y < -0.995 || ndc.y > 0.995 || ndc.z <= 0.0 || ndc.z >= 1.0) {
        return 1.0;
    }
    let local_uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let origin = tile_origin(tile);
    // Filter radius in atlas UV space: crisp at softness 0, wide silky penumbra at softness 1.
    let radius = mix(0.8, 5.5, clamp(softness, 0.0, 1.0)) / 2048.0;
    let z = ndc.z - 0.0008;
    // Slight screen-space rotation reduces banding without temporal shimmer.
    let phase = fract(sin(dot(floor(world.xy * 13.7 + world.z * 7.3), vec2<f32>(12.9898, 78.233))) * 43758.5453) * 6.2831853;
    var acc = 0.0;
    for (var k = 0; k < 12; k++) {
        let r = sqrt((f32(k) + 0.5) / 12.0) * radius;
        let a = f32(k) * 2.3999632 + phase;
        let uv = origin + clamp(local_uv + vec2<f32>(cos(a), sin(a)) * r * 2.0, vec2<f32>(0.002), vec2<f32>(0.998)) * 0.5;
        acc += textureSampleCompareLevel(shadow_map, shadow_sampler, uv, z);
    }
    return acc / 12.0;
}

// ---- materials ----

struct Lit {
    color: vec3<f32>,
    fresnel: vec3<f32>,
};

// How much of a face the light from above reaches (the top: 1): what's there everywhere (x) and the lamp's own (y).
fn studio_shade(n: vec3<f32>) -> vec2<f32> {
    let l = normalize(g.light.xyz);
    let key = pow(max(dot(n, l), 0.0), 1.5);
    let top = pow(max(l.z, 0.0), 1.5);
    return vec2<f32>(0.08, 0.92 * key) / (0.08 + 0.92 * top);
}

// GGX direct BRDF for a point/area light sample with area roughness boost.
fn ggx_direct(
    base: vec3<f32>,
    n: vec3<f32>,
    to_eye: vec3<f32>,
    ldir: vec3<f32>,
    metal: f32,
    gloss: f32,
    f0: vec3<f32>,
    rough_boost: f32,
    spec_norm: f32,
) -> vec3<f32> {
    let nl = max(dot(n, ldir), 0.0);
    if (nl <= 1e-5) {
        return vec3<f32>(0.0);
    }
    let nv = max(dot(n, to_eye), 1e-3);
    let h = normalize(ldir + to_eye + n * 1e-4);
    let nh = max(dot(n, h), 0.0);
    let rough = clamp(1.0 - gloss, 0.04, 1.0);
    let a = clamp(rough * rough + rough_boost, 0.02, 1.0);
    let a2 = a * a;
    let d = nh * nh * (a2 - 1.0) + 1.0;
    let k = a * 0.5;
    let shadowing = 0.25 / ((nl * (1.0 - k) + k) * (nv * (1.0 - k) + k));
    let fresnel = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - max(dot(h, to_eye), 0.0), 5.0);
    let gleam = fresnel * min((a2 / max(d * d, 1e-5)) * shadowing * spec_norm, 60.0);
    return (base * (1.0 - metal) / 3.14159265 + gleam) * nl;
}

// Evaluates all active placeable scene lights (Panel, Spot, Tube, Bulb) with inverse-square falloff,
// representative-point area specular, spread angle shaping, and real soft shadow maps.
fn eval_scene_lights(
    world: vec3<f32>,
    base: vec3<f32>,
    n: vec3<f32>,
    to_eye: vec3<f32>,
    metal: f32,
    gloss: f32,
    f0: vec3<f32>,
) -> vec3<f32> {
    let count = min(u32(lights.info.x + 0.5), 16u);
    if (count == 0u) {
        return vec3<f32>(0.0);
    }
    let r = reflect(-to_eye, n);
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < count; i++) {
        let lt = lights.items[i];
        let kind = u32(lt.pos_kind.w + 0.5);
        let lpos = lt.pos_kind.xyz;
        let lfwd = lt.dir_spread.xyz;
        let lright = lt.right_w.xyz;
        let lup = lt.up_h.xyz;
        let hw = lt.right_w.w;
        let hh = lt.up_h.w;
        let soft = lt.params.x;
        let max_d = lt.params.y;
        let radius = lt.params.w;

        // Diffuse reference point & specular representative point per light shape.
        var diff_pt = lpos;
        var spec_pt = lpos;
        if (kind == 0u) {
            // Panel (Rectangle): clamp surface projection for diffuse, intersect reflection ray with panel plane for glossy rect highlight.
            let rel = world - lpos;
            let dx = clamp(dot(rel, lright), -hw, hw);
            let dy = clamp(dot(rel, lup), -hh, hh);
            diff_pt = lpos + lright * dx + lup * dy;
            let denom = dot(r, lfwd);
            if (abs(denom) > 1e-4) {
                let hit_t = dot(lpos - world, lfwd) / denom;
                if (hit_t > 0.0) {
                    let hit = world + r * hit_t - lpos;
                    let sx = clamp(dot(hit, lright), -hw, hw);
                    let sy = clamp(dot(hit, lup), -hh, hh);
                    spec_pt = lpos + lright * sx + lup * sy;
                } else {
                    spec_pt = diff_pt;
                }
            } else {
                spec_pt = diff_pt;
            }
        } else if (kind == 2u) {
            // Tube (Capsule): closest point on axis segment for diffuse & reflection-closest point for elongated tube highlight.
            let p0 = lpos - lright * hw;
            let p1 = lpos + lright * hw;
            let seg = p1 - p0;
            let l0 = p0 - world;
            let proj_d = clamp(dot(world - lpos, lright), -hw, hw);
            diff_pt = lpos + lright * proj_d;
            let r_dot_seg = dot(r, seg);
            let r_dot_l0 = dot(r, l0);
            let seg_len2 = max(dot(seg, seg), 1e-4);
            let num = r_dot_seg * r_dot_l0 - dot(l0, seg);
            let den = max(seg_len2 - r_dot_seg * r_dot_seg, 1e-4);
            let t_s = clamp(num / den, 0.0, 1.0);
            spec_pt = p0 + seg * t_s;
        } else {
            // Spot (Disc) or Bulb (Sphere): Karis closest point on sphere to reflection ray.
            let to_c = lpos - world;
            let c_to_ray = dot(to_c, r) * r - to_c;
            let len_c = max(length(c_to_ray), 1e-4);
            spec_pt = lpos + c_to_ray * clamp(radius / len_c, 0.0, 1.0);
        }

        let to_diff = diff_pt - world;
        let dist2 = dot(to_diff, to_diff);
        let dist = sqrt(max(dist2, 1e-4));
        if (dist > max_d) {
            continue;
        }
        let ldir_d = to_diff / dist;
        let win = clamp(1.0 - pow(dist / max(max_d, 1.0), 4.0), 0.0, 1.0);
        // Inverse-square attenuation softened slightly by emitter radius so close surfaces never blow out to infinity.
        let atten = (win * win) / (dist2 + radius * radius * 0.5 + 16.0);

        // Spread angle & emitter-side cone shaping.
        var cone = 1.0;
        let from_center = normalize(world - lpos + vec3<f32>(1e-5, 0.0, 0.0));
        if (kind == 0u || kind == 1u) {
            let cos_a = dot(from_center, lfwd);
            cone = smoothstep(lt.dir_spread.w, lt.color_int.w, cos_a);
        } else if (kind == 2u && lt.dir_spread.w > 0.02) {
            let cos_a = dot(normalize(world - diff_pt + vec3<f32>(1e-5, 0.0, 0.0)), lfwd);
            cone = smoothstep(lt.dir_spread.w, lt.color_int.w, cos_a);
        }
        if (cone <= 1e-4) {
            continue;
        }

        var vis = 1.0;
        if (lt.params.z >= 0.0) {
            vis = shadow_factor(u32(lt.params.z + 0.5), world, n, soft);
        }

        // Diffuse term from `ldir_d` (with gentle soft wrap) + area-normalized specular from `spec_pt`.
        let nl_raw = dot(n, ldir_d);
        let wrap = soft * 0.25;
        let nl = clamp((nl_raw + wrap) / (1.0 + wrap), 0.0, 1.0);
        let diffuse = base * (1.0 - metal) * nl;

        let to_spec = spec_pt - world;
        let s_dist = max(length(to_spec), 1e-3);
        let ldir_s = to_spec / s_dist;
        let rough = clamp(1.0 - gloss, 0.04, 1.0);
        let a = rough * rough;
        let a_prime = clamp(a + (radius / (2.0 * s_dist)) + soft * 0.12, 0.02, 1.0);
        let norm = (a / a_prime) * (a / a_prime);
        let spec_col = ggx_direct(vec3<f32>(0.0), n, to_eye, ldir_s, metal, gloss, f0, a_prime - a, norm);

        sum += (diffuse + spec_col * 3.14159265) * lt.color_int.rgb * (atten * cone * vis);
    }
    return sum;
}

// The sun on a surface: a matte part, and a highlight that is small and blinding on polished surfaces and wide and faint
// on rough ones.
fn sunlight(base: vec3<f32>, n: vec3<f32>, to_eye: vec3<f32>, metal: f32, gloss: f32, f0: vec3<f32>, sun: vec3<f32>) -> vec3<f32> {
    let strength = length(sun);
    let s = sun / strength;
    let nl = max(dot(n, s), 0.0);
    let nv = max(dot(n, to_eye), 1e-3);
    let h = normalize(s + to_eye + n * 1e-4);
    let nh = max(dot(n, h), 0.0);
    // Never a perfect mirror: the sun is a disc, and a softer one a bigger disc.
    let a = max((1.0 - gloss) * (1.0 - gloss), mix(0.02, 0.3, g.tone.w));
    let a2 = a * a;
    let d = nh * nh * (a2 - 1.0) + 1.0;
    let k = a * 0.5;
    let shadowing = 0.25 / ((nl * (1.0 - k) + k) * (nv * (1.0 - k) + k));
    let fresnel = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - max(dot(h, to_eye), 0.0), 5.0);
    let gleam = fresnel * min(a2 / (d * d) * shadowing, 60.0);
    return (base * (1.0 - metal) + gleam) * nl * strength * g.tone.rgb;
}

// Visualization's look of a material: diffuse that fades out for metals, a highlight that tightens with gloss,
// studio/panorama reflection, real shadowed sunlight, and all active placeable scene lights.
fn material_light(world: vec3<f32>, base: vec3<f32>, n: vec3<f32>, to_eye: vec3<f32>, metal: f32, gloss: f32, ior: f32) -> Lit {
    let l = normalize(g.light.xyz);
    let h = normalize(l + to_eye);
    // A softer light spreads its highlight, wraps further around the body and fades the edges of the soft boxes.
    let soft = g.tone.w;
    let spec = pow(max(dot(n, h), 0.0), mix(12.0, 220.0, gloss * gloss) * mix(1.0, 0.12, soft)) * mix(0.15, 1.2, gloss) * mix(1.0, 0.4, soft);
    let bends = (ior - 1.0) / (ior + 1.0);
    let r = reflect(-to_eye, n);
    // What the surface mirrors: the room in its own colours, and the lamps in theirs.
    var room = mix(vec3<f32>(0.10, 0.10, 0.11), vec3<f32>(0.95, 0.95, 0.97), smoothstep(-0.3, 0.6, r.z));
    var lamps = 0.0;
    if (g.visual.w > 0.5) {
        // Visualization's studio: the floor reflects the backdrop's brightness, and two soft boxes high on either
        // side turn with Light Rotation.
        let floor = mix(0.06, 0.45, g.visual.y);
        room = mix(vec3<f32>(floor, floor, floor * 1.02), vec3<f32>(0.95, 0.95, 0.97), smoothstep(-0.3, 0.6, r.z));
        // Tall soft boxes stand around the model: they show as bright upright stripes wherever the reflection
        // looks their way, from just below the horizon up.
        let a = g.visual.z;
        let flat = normalize(vec2<f32>(r.x, r.y) + vec2<f32>(1e-5, 0.0));
        let tall = smoothstep(-0.75, -0.35, r.z) * (1.0 - smoothstep(0.55, 0.85, r.z));
        let box1 = smoothstep(0.86 - 0.5 * soft, 0.96, dot(flat, vec2<f32>(cos(a + 0.8), sin(a + 0.8))));
        let box2 = smoothstep(0.90 - 0.5 * soft, 0.98, dot(flat, vec2<f32>(cos(a + 3.6), sin(a + 3.6))));
        lamps = 1.3 * box1 * tall + 0.6 * box2 * tall;
    }
    let f0 = mix(vec3<f32>(bends * bends), base, metal);
    var out: Lit;
    out.fresnel = f0 + (vec3<f32>(1.0, 1.0, 1.0) - f0) * pow(1.0 - max(dot(n, to_eye), 0.0), 5.0) * gloss * 0.6;
    // The sun takes over from the studio as it gets stronger, so its shadows stay dark and colours don't wash out.
    let sun = g.measure.yzw;
    let strength = length(sun);
    var direct = vec3<f32>(0.0);
    if (strength > 1e-4) {
        var sun_vis = 1.0;
        if (lights.info.y > 0.5) {
            sun_vis = shadow_factor(0u, world, n, g.tone.w);
        }
        direct = sunlight(base, n, to_eye, metal, gloss, f0, sun) * sun_vis;
    }
    let scene_lit = eval_scene_lights(world, base, n, to_eye, metal, gloss, f0);
    let indoors = 1.0 / (1.0 + 0.6 * strength);
    if (g.envp.x > 0.5 && g.visual.w > 0.5) {
        // The user's panorama lights the body: its irradiance for the diffuse part, and its reflection, sharp on
        // glossy surfaces and blurred on rough ones (no separate sun highlight: the panorama's own sun is it).
        let irr = textureSampleLevel(env_irradiance, env_sampler, env_uv(n), 0.0).rgb;
        let refl = env_radiance_at(r, 1.0 + 8.0 * pow(1.0 - clamp(gloss, 0.0, 1.0), 0.7));
        let diffuse_ibl = base * irr * (1.0 - 0.85 * metal) * g.tone.rgb;
        let lit_ibl = diffuse_ibl + out.fresnel * refl * mix(0.3, 1.0, gloss) * (0.35 + 0.65 * metal);
        out.color = (lit_ibl * indoors + direct) * g.visual.x + scene_lit;
        return out;
    }
    let shade = studio_shade(n);
    let wrapped = max(0.55 + 0.45 * dot(n, l) / max(l.z, 0.1), 0.2);
    let there = mix(shade.x, 0.2, soft * 0.8);
    let lamp = mix(shade.y, wrapped - 0.2, soft * 0.8);
    let diffuse = base * (vec3<f32>(there) + g.tone.rgb * lamp) * (1.0 - 0.85 * metal);
    let mirrored = out.fresnel * ((room + g.tone.rgb * lamps) * mix(0.15, 0.9, gloss) * (0.35 + 0.65 * metal));
    out.color = ((diffuse + mirrored + f0 * spec * g.tone.rgb) * indoors + direct) * g.visual.x + scene_lit;
    return out;
}
