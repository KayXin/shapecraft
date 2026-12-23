// What the bodies' and the decals' shaders share: the view, the environment and how a material is lit.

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
    // x: light intensity (Visualization)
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
@group(0) @binding(0) var<uniform> g: Globals;
// The custom environment, prefiltered (envmap.rs): radiance with blurrier mip levels, and diffuse irradiance.
@group(0) @binding(1) var env_radiance: texture_2d<f32>;
@group(0) @binding(2) var env_irradiance: texture_2d<f32>;
@group(0) @binding(3) var env_sampler: sampler;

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

// Visualization's look of a material: diffuse that fades out for metals, a highlight that tightens with gloss, and a soft
// studio reflection (bright above, dark below) tinted by the color for metals.
fn material_light(base: vec3<f32>, n: vec3<f32>, to_eye: vec3<f32>, metal: f32, gloss: f32, ior: f32) -> Lit {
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
        direct = sunlight(base, n, to_eye, metal, gloss, f0, sun);
    }
    let indoors = 1.0 / (1.0 + 0.6 * strength);
    if (g.envp.x > 0.5 && g.visual.w > 0.5) {
        // The user's panorama lights the body: its irradiance for the diffuse part, and its reflection, sharp on
        // glossy surfaces and blurred on rough ones (no separate sun highlight: the panorama's own sun is it).
        let irr = textureSampleLevel(env_irradiance, env_sampler, env_uv(n), 0.0).rgb;
        let refl = env_radiance_at(r, 1.0 + 8.0 * pow(1.0 - clamp(gloss, 0.0, 1.0), 0.7));
        let diffuse_ibl = base * irr * (1.0 - 0.85 * metal) * g.tone.rgb;
        let lit_ibl = diffuse_ibl + out.fresnel * refl * mix(0.3, 1.0, gloss) * (0.35 + 0.65 * metal);
        out.color = (lit_ibl * indoors + direct) * g.visual.x;
        return out;
    }
    let shade = studio_shade(n);
    let wrapped = max(0.55 + 0.45 * dot(n, l) / max(l.z, 0.1), 0.2);
    let there = mix(shade.x, 0.2, soft * 0.8);
    let lamp = mix(shade.y, wrapped - 0.2, soft * 0.8);
    let diffuse = base * (vec3<f32>(there) + g.tone.rgb * lamp) * (1.0 - 0.85 * metal);
    let mirrored = out.fresnel * ((room + g.tone.rgb * lamps) * mix(0.15, 0.9, gloss) * (0.35 + 0.65 * metal));
    out.color = ((diffuse + mirrored + f0 * spec * g.tone.rgb) * indoors + direct) * g.visual.x;
    return out;
}
