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
    // rgb: the light's colour, w: how soft it is, 0..1 (Visualization)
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
    // x: how long a pixel is where the camera looks, in millimetres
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

// ---- the panorama backdrop ----

struct BackdropOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_backdrop(@builtin(vertex_index) i: u32) -> BackdropOut {
    let x = f32((i << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(i & 2u) * 2.0 - 1.0;
    var o: BackdropOut;
    o.clip = vec4<f32>(x, y, 1.0, 1.0);
    o.ndc = vec2<f32>(x, y);
    return o;
}

@fragment
fn fs_backdrop(v: BackdropOut) -> @location(0) vec4<f32> {
    let d = -g.cam_back.xyz + g.cam_right.xyz * (v.ndc.x * g.cam_right.w) + g.cam_up.xyz * (v.ndc.y * g.cam_up.w);
    let lod = clamp(g.cam_back.w, 0.0, g.envp.z);
    let c = textureSampleLevel(env_radiance, env_sampler, env_uv(d), lod).rgb;
    return vec4<f32>(c * g.visual.x * g.tone.rgb, 1.0);
}

fn cut_away(p: vec3<f32>) -> bool {
    return g.light.w > 0.5 && dot(g.section.xyz, p) > g.section.w;
}

// ---- bodies ----

struct Body {
    color: vec4<f32>,
    sel_color: vec4<f32>,
    hover_color: vec4<f32>,
    // x: metal, y: gloss, z: 1 when the body has an appearance, w: 1 in Visualization
    material: vec4<f32>,
    // x: whole body selected, y: hovered face + 1 (0 = none), z: number of selected faces, w: body hovered
    flags: vec4<u32>,
    sel: array<vec4<u32>, 4>,
    // z: how much light passes; w: how much it glows
    wash: vec4<f32>,
};
@group(1) @binding(0) var<uniform> b: Body;

struct MeshIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) face: u32,
    @location(3) curv: f32,
    // A face painted its own colour (sRGB; a = 1), else a = 0.
    @location(4) paint: vec4<f32>,
};

struct MeshOut {
    // Drawn again with an Equal depth test (the nearest surface of a faded or picked body): the same point has to come
    // out at the very same depth every time.
    @invariant @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) @interpolate(flat) face: u32,
    @location(2) world: vec3<f32>,
    @location(3) @interpolate(flat) curv: f32,
    @location(4) @interpolate(flat) paint: vec4<f32>,
};

@vertex
fn vs_mesh(v: MeshIn) -> MeshOut {
    var o: MeshOut;
    // Selected faces win over faces lying on them (coplanar bodies), as observed; lines still win over both.
    let lift = select(0.0, 0.0005, b.flags.x != 0u || face_selected(v.face));
    o.clip = g.view_proj * vec4<f32>(nudge(v.pos, lift), 1.0);
    o.normal = v.normal;
    o.face = v.face;
    o.world = v.pos;
    o.curv = v.curv;
    o.paint = v.paint;
    return o;
}

// Fixed indices only: a vector component picked by a variable, read from a uniform, came out as the first one on
// Windows' software renderer, so of several picked faces only the first lit up (#126).
fn face_selected(face: u32) -> bool {
    let n = vec4<u32>(min(b.flags.z, 16u));
    let f = vec4<u32>(face);
    let k = vec4<u32>(0u, 1u, 2u, 3u);
    let hit = ((b.sel[0] == f) & (k < n))
        | ((b.sel[1] == f) & (k + vec4<u32>(4u) < n))
        | ((b.sel[2] == f) & (k + vec4<u32>(8u) < n))
        | ((b.sel[3] == f) & (k + vec4<u32>(12u) < n));
    return any(hit);
}

// The part of a selection (picked faces, a picked body) or of a body hovered in the Items list that's hidden
// behind other faces: drawn faintly over them so it can be found, e.g. a pocket's floor or a body inside another.
@fragment
fn fs_through(v: MeshOut) -> @location(0) vec4<f32> {
    if (cut_away(v.world)) {
        discard;
    }
    if (face_selected(v.face) || b.flags.x != 0u) {
        return vec4<f32>(b.sel_color.rgb, 0.3);
    }
    if (b.flags.w == 1u) {
        return vec4<f32>(b.hover_color.rgb, 0.22);
    }
    discard;
    // Never reached, but Windows' older shader compiler (FXC: no graphics card, or the Sandbox) refuses a function
    // that can end without a value, and then every frame with something picked failed to draw (#126).
    return vec4<f32>(0.0);
}

// A glass body's reflections stay while the rest of it lets the view through.
fn through_glass(color: vec3<f32>, fresnel: vec3<f32>, passes: f32) -> vec4<f32> {
    let mirror = clamp(max(fresnel.r, max(fresnel.g, fresnel.b)) * 1.6, 0.0, 1.0) * passes;
    return vec4<f32>(color, max(b.color.a, mirror));
}

// How bodies are lit while modeling, whatever they're made of: a lamp by the viewer's right shoulder and one straight
// overhead on the body's colour, then a soft white highlight from each and a little light everywhere, so that dark and
// strong colours pale where they face a lamp. Fitted on balls of nine colours seen from six sides (within about 1 of
// 255).
// `dim` lowers the body's own colour (while sketching), never the highlights. `tone` is 1, or less for a flatter light.
fn modeling_light(base: vec3<f32>, n: vec3<f32>, to_eye: vec3<f32>, dim: f32, tone: f32) -> vec3<f32> {
    let right = g.cam_right.xyz;
    let up = g.cam_up.xyz;
    let back = g.cam_back.xyz;
    let over = vec3<f32>(0.0, 0.0, 1.0);
    let lamp = normalize(right * 0.4523 + up * 0.0679 + back);
    let lit = 0.076 + 0.552 * pow(max(dot(n, lamp), 0.0), 1.494) + 0.679 * pow(max(n.z, 0.0), 1.271);
    let half_lamp = normalize(normalize(right * 0.5548 + up * 0.1403 + back * 0.82) + to_eye);
    // Looking straight up there's no half way to the light overhead: the tiny part keeps it a number.
    let half_over = normalize(over + to_eye + back * 1e-4);
    var gleam = 0.0076 * dim + 0.19 * pow(max(dot(n, half_lamp), 0.0), 23.8);
    if (n.z > 0.0) {
        gleam = gleam + 0.114 * pow(max(dot(n, half_over), 0.0), 24.0);
    }
    return base * pow(lit, tone) * dim + vec3<f32>(gleam);
}

// What's picked, a face or a whole body, whatever colour it has: one cyan, its dark sides less dark (measured on nine
// colours, within about 3 of 255).
fn picked_light(n: vec3<f32>, to_eye: vec3<f32>, dim: f32) -> vec3<f32> {
    return modeling_light(b.sel_color.rgb * 1.057, n, to_eye, dim, 0.66);
}

// How far in front of the sketch plane a point is; 0 on it, whatever rounding its coordinates carry.
fn before_sketch(world: vec3<f32>) -> f32 {
    let d = dot(g.sketch.xyz, world) - g.sketch.w;
    return select(d, 0.0, abs(d) < 0.001 + 0.000002 * length(world));
}

// What's in front of the sketch plane lets a little of the background through, unless it's seen square on.
fn sketch_veil(color: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    if (g.sketch_look.x <= 0.0 || g.sketch_look.x >= 1.0 || before_sketch(world) <= 0.0) {
        return color;
    }
    let c = clamp(color, vec3<f32>(0.0), vec3<f32>(1.0));
    let shown = select(1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3<f32>(0.0031308));
    let mixed = mix(g.sketch_look.yzw, shown, g.sketch_look.x);
    return select(pow((mixed + 0.055) / 1.055, vec3<f32>(2.4)), mixed / 12.92, mixed <= vec3<f32>(0.04045));
}

@fragment
fn fs_mesh(v: MeshOut) -> @location(0) vec4<f32> {
    if (cut_away(v.world)) {
        discard;
    }
    var n = normalize(v.normal);
    let to_eye = normalize(g.eye.xyz - v.world * g.eye.w);
    if (dot(n, to_eye) < 0.0) {
        // Seeing the inside of a cut body: draw it as the solid cap, hatched lightly.
        if (g.light.w > 0.5) {
            let hatch = fract((v.clip.x + v.clip.y) * 0.08) < 0.5;
            let cap = select(vec3<f32>(0.30, 0.31, 0.34), vec3<f32>(0.26, 0.27, 0.30), hatch);
            return vec4<f32>(cap, 1.0);
        }
        n = -n;
    }
    // Light from above and slightly in front, tuned so tops show the body color as measured in the
    // reference and walls fall off to darker greys.
    let key = pow(max(dot(n, normalize(g.light.xyz)), 0.0), 1.5);
    let top = pow(1.0 / length(g.light.xyz) * g.light.z, 1.5);
    let shade = (0.08 + 0.92 * key) / (0.08 + 0.92 * top);
    let painted = select(pow((v.paint.rgb + 0.055) / 1.055, vec3<f32>(2.4)), v.paint.rgb / 12.92, v.paint.rgb <= vec3<f32>(0.04045));
    var base = select(b.color.rgb, painted, v.paint.a > 0.5);
    // Print: layer lines, `analysis.z` mm apart, faded out where they'd be finer than a couple of pixels.
    if (g.analysis.x > 2.5) {
        let k = v.world.z / max(g.analysis.z, 0.01);
        let f = fract(k);
        let fine = clamp(fwidth(k) * 2.5, 0.0, 1.0);
        let ridge = smoothstep(0.0, 0.3, f) * smoothstep(1.0, 0.7, f);
        base = base * mix(0.82 + 0.18 * ridge, 0.93, fine);
    }
    // Surface analysis replaces the colour (selection still shows).
    if (g.analysis.x > 0.5 && g.analysis.x < 2.5 && !face_selected(v.face) && b.flags.x == 0u) {
        if (g.analysis.x < 1.5) {
            let r = reflect(-to_eye, n);
            let a = select(asin(clamp(r.z, -1.0, 1.0)), atan2(r.y, r.x), g.analysis.y > 0.5);
            let band = fract(a * 8.0 / 3.14159265 * max(g.analysis.z, 0.05));
            let ink = select(0.0, 1.0, band < 0.5);
            return vec4<f32>(vec3<f32>(ink, ink, ink), b.color.a);
        }
        // Measured (L14): flat tops #1bff19, saddles #1c20db, walls darker by the usual shading (linear values).
        let t = clamp(v.curv * 6.0 * max(g.analysis.z, 0.05), -1.0, 1.0);
        var c = vec3<f32>(0.011, 1.0, 0.010);
        if (t < 0.0) {
            c = mix(c, vec3<f32>(0.012, 0.016, 1.0), -t);
        } else {
            c = mix(c, vec3<f32>(1.0, 0.012, 0.010), t);
        }
        return vec4<f32>(c * min(shade, 1.0), b.color.a);
    }
    if (face_selected(v.face)) {
        return vec4<f32>(sketch_veil(picked_light(n, to_eye, 1.0), v.world), max(b.color.a, 0.55));
    }
    if (b.flags.x != 0u) {
        // A whole selected body turns the selection cyan (shaded, so its shape still reads), as observed.
        base = b.sel_color.rgb;
    }
    // Under the pointer: a face, or the whole body from the Items list.
    let hovered = b.flags.y == v.face + 1u || b.flags.w == 1u;
    if (b.material.w < 0.5) {
        // While sketching, everything off the sketch's plane shows half its colour.
        let dim = select(1.0, 0.5, g.sketch_look.x > 0.0 && before_sketch(v.world) != 0.0);
        var color = mix(modeling_light(base, n, to_eye, dim, 1.0), base * 1.8 * dim, b.wash.w);
        if (b.flags.x != 0u) {
            color = picked_light(n, to_eye, dim);
        }
        if (hovered) {
            // A light grey top goes from 162 to 179 on screen, a dark side from 66 to 88.
            color = color * 1.15 + vec3<f32>(0.035);
        }
        return vec4<f32>(sketch_veil(color, v.world), b.color.a);
    }
    if (hovered) {
        base = base * 1.2;
    }
    // Materials: diffuse that fades out for metals, a highlight that tightens with gloss, and a soft
    // studio reflection (bright above, dark below) tinted by the color for metals.
    let metal = b.material.x;
    let gloss = select(0.35, b.material.y, b.material.z > 0.5);
    let l = normalize(g.light.xyz);
    let h = normalize(l + to_eye);
    // A softer light spreads its highlight, wraps further around the body and fades the edges of the soft boxes.
    let soft = g.tone.w;
    let spec = pow(max(dot(n, h), 0.0), mix(12.0, 220.0, gloss * gloss) * mix(1.0, 0.12, soft)) * mix(0.15, 1.2, gloss) * mix(1.0, 0.4, soft);
    // Glass: what isn't reflected passes through (tinted), more of it head on than at a glance.
    let passes = b.wash.z;
    let bends = (b.material.z - 1.0) / (b.material.z + 1.0);
    let r = reflect(-to_eye, n);
    var env = mix(vec3<f32>(0.10, 0.10, 0.11), vec3<f32>(0.95, 0.95, 0.97), smoothstep(-0.3, 0.6, r.z));
    if (g.visual.w > 0.5) {
        // Visualization's studio: the floor reflects the backdrop's brightness, and two soft boxes high on either
        // side turn with Light Rotation.
        let floor = mix(0.06, 0.45, g.visual.y);
        env = mix(vec3<f32>(floor, floor, floor * 1.02), vec3<f32>(0.95, 0.95, 0.97), smoothstep(-0.3, 0.6, r.z));
        // Tall soft boxes stand around the model: they show as bright upright stripes wherever the reflection
        // looks their way, from just below the horizon up.
        let a = g.visual.z;
        let flat = normalize(vec2<f32>(r.x, r.y) + vec2<f32>(1e-5, 0.0));
        let tall = smoothstep(-0.75, -0.35, r.z) * (1.0 - smoothstep(0.55, 0.85, r.z));
        let box1 = smoothstep(0.86 - 0.5 * soft, 0.96, dot(flat, vec2<f32>(cos(a + 0.8), sin(a + 0.8))));
        let box2 = smoothstep(0.90 - 0.5 * soft, 0.98, dot(flat, vec2<f32>(cos(a + 3.6), sin(a + 3.6))));
        env = env + vec3<f32>(1.3, 1.3, 1.3) * box1 * tall + vec3<f32>(0.6, 0.6, 0.6) * box2 * tall;
    }
    let f0 = mix(vec3<f32>(bends * bends), base, metal);
    let fresnel = f0 + (vec3<f32>(1.0, 1.0, 1.0) - f0) * pow(1.0 - max(dot(n, to_eye), 0.0), 5.0) * gloss * 0.6;
    if (g.envp.x > 0.5 && g.visual.w > 0.5) {
        // The user's panorama lights the body: its irradiance for the diffuse part, and its reflection, sharp on
        // glossy surfaces and blurred on rough ones (no separate sun highlight: the panorama's own sun is it).
        let irr = textureSampleLevel(env_irradiance, env_sampler, env_uv(n), 0.0).rgb;
        let refl = env_radiance_at(r, 1.0 + 8.0 * pow(1.0 - clamp(gloss, 0.0, 1.0), 0.7));
        let diffuse_ibl = base * irr * (1.0 - 0.85 * metal);
        let lit_ibl = diffuse_ibl + fresnel * refl * mix(0.3, 1.0, gloss) * (0.35 + 0.65 * metal);
        return through_glass(mix(lit_ibl * g.visual.x * g.tone.rgb, base * 1.8, b.wash.w), fresnel, passes);
    }
    let wrapped = 0.55 + 0.45 * dot(n, l) / max(l.z, 0.1);
    let diffuse = base * mix(shade, max(wrapped, 0.2), soft * 0.8) * (1.0 - 0.85 * metal);
    let lit = diffuse + fresnel * (env * mix(0.15, 0.9, gloss) * (0.35 + 0.65 * metal)) + f0 * spec;
    return through_glass(mix(lit * g.visual.x * g.tone.rgb, base * 1.8, b.wash.w), fresnel, passes);
}

// ---- screen-space lines ----

struct LineIn {
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
    @location(2) color: vec4<f32>,
    // x: width in pixels; y: 1 if the section plane cuts this line, or dashed, with p pixels of the curve before a:
    // -(1 + p) for dash and dot, -(1001 + p) for dashes
    @location(3) style: vec2<f32>,
};

struct ColorOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) local: vec2<f32>,
    // xyz world position, w: 1 if the section plane cuts this line
    @location(2) world: vec4<f32>,
    // x: how far along the line from a, in pixels where the camera looks; y: unused; z: LineIn's style.y
    @location(3) dash: vec3<f32>,
};

// Moves a point a little towards the eye, so lines and fills win the depth test against the faces they lie on.
fn nudge(p: vec3<f32>, amount: f32) -> vec3<f32> {
    let to_eye = g.eye.xyz - p * g.eye.w;
    return p + to_eye * amount;
}

// How far a line goes towards the eye, as a part of the way: 0.2%, or for a body's edges no farther than `lift` says (in
// millimetres, a power of two in quarters) while that's still most of a pixel, more than the faces they lie on ever go.
fn lift_of(p: vec3<f32>, lift: f32) -> f32 {
    if (lift < 0.5) {
        return 0.002;
    }
    let most = exp2(lift * 0.25 - 16.0) / max(length(g.eye.xyz - p * g.eye.w), 1e-6);
    return min(0.002, max(most, 0.45 / max(g.viewport.y, 1.0)));
}

// Whether a body's edge reaching this far (in millimetres) is left out, where w is this: with a millimetre under a point
// on screen, those under two points are (measured). Dense parts far off keep the colour of their faces that way.
fn tiny(reach: f32, w: f32) -> bool {
    let up = vec3<f32>(g.view_proj[0].y, g.view_proj[1].y, g.view_proj[2].y);
    let points = length(up) * g.viewport.y * 0.5 / (max(w, 1e-6) * max(g.envp.w, 1e-6));
    return points < 1.0 && reach * points < 2.0;
}

@vertex
fn vs_line(v: LineIn, @builtin(vertex_index) corner: u32) -> ColorOut {
    // Two triangles per line: x is 0 at a, 1 at b; y the side (-1/1).
    let x = select(0.0, 1.0, corner == 1u || corner == 2u || corner == 4u);
    let y = select(-1.0, 1.0, corner == 2u || corner == 4u || corner == 5u);
    // Above its 32s the width carries how far a body's edges may go towards the eye (gpu.rs, lines_of).
    let lift = floor(v.style.x / 32.0);
    // How far a body's edge reaches comes with its style, above 2 (gpu.rs, lines_of).
    let reach = max(floor(v.style.y * 0.5), 0.0);
    let params = vec4<f32>(x, y, v.style.x - lift * 32.0, v.style.y - reach * 2.0);
    var ca = g.view_proj * vec4<f32>(nudge(v.a, lift_of(v.a, lift)), 1.0);
    var cb = g.view_proj * vec4<f32>(nudge(v.b, lift_of(v.b, lift)), 1.0);
    // Clip against the near plane (z = 0 in clip space; w there is the near distance) so lines through the
    // camera don't flip. Clipping at a tiny w instead put the cut end ~1e9 px off screen, which some drivers drop:
    // the long origin axes flickered away as the view moved (#104).
    if ((ca.z < 0.0 && cb.z < 0.0) || (reach > 0.5 && tiny(exp2(reach / 16.0 - 16.0), ca.w))) {
        var o: ColorOut;
        o.clip = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        o.color = vec4<f32>(0.0);
        o.world = vec4<f32>(0.0);
        o.dash = vec3<f32>(0.0);
        return o;
    }
    // How far from a to b each end is after that.
    var from_a = 0.0;
    var to_b = 1.0;
    if (ca.z < 0.0) {
        from_a = (0.0 - ca.z) / (cb.z - ca.z);
        ca = mix(ca, cb, from_a);
    }
    if (cb.z < 0.0) {
        let cut = (0.0 - cb.z) / (ca.z - cb.z);
        to_b = mix(1.0, from_a, cut);
        cb = mix(cb, ca, cut);
    }
    let sa = ca.xy / ca.w * g.viewport.xy * 0.5;
    let sb = cb.xy / cb.w * g.viewport.xy * 0.5;
    var dir = sb - sa;
    if (length(dir) < 1e-6) {
        dir = vec2<f32>(1.0, 0.0);
    }
    dir = normalize(dir);
    let perp = vec2<f32>(-dir.y, dir.x);
    let t = params.x;
    let half_w = params.z * 0.5 + 0.5;
    var c = mix(ca, cb, t);
    let offset_px = perp * params.y * half_w + dir * (t * 2.0 - 1.0) * half_w;
    c = vec4<f32>(c.xy + offset_px * g.viewport.zw * 2.0 * c.w, c.z, c.w);
    var o: ColorOut;
    o.clip = c;
    o.color = v.color;
    o.local = vec2<f32>(params.y * half_w, params.z * 0.5);
    o.world = vec4<f32>(mix(v.a, v.b, t), params.w);
    let long = length(v.b - v.a) / max(g.measure.x, 1e-12);
    // The cap past each end carries on at the rate the line has there.
    let on_screen = max(length(sb - sa), 1e-3);
    let along = mix(from_a, to_b, t) * long + (t * 2.0 - 1.0) * half_w * (to_b - from_a) * long / on_screen;
    o.dash = vec3<f32>(along, 0.0, params.w);
    return o;
}

// How much of a pixel `p` pixels into the pattern is covered by the dash that goes `reach` either side of `mid`, a pixel
// on screen being `wide` of those.
fn dash_cover(p: f32, mid: f32, reach: f32, period: f32, wide: f32) -> f32 {
    let d = abs(p - mid);
    return clamp((reach - min(d, period - d)) / wide + 0.5, 0.0, 1.0);
}

// How much of a pixel a dashed line's pattern covers (scene.rs, Dash, has the same periods; gpu.rs, lines_of, the style).
fn dashes(dash: vec3<f32>, wide: f32) -> f32 {
    let s = g.envp.w;
    let dots = dash.z > -1000.5;
    let code = -dash.z - select(1001.0, 1.0, dots);
    let stretch = 0.5 + floor(code) / 998.0;
    let period = select(7.0, 19.1, dots) * s * stretch;
    let q = dash.x + fract(code) * period;
    let p = q - floor(q / period) * period;
    let w = max(wide, 1e-6);
    if (dots) {
        return max(dash_cover(p, 0.0, 5.9 * s, period, w), dash_cover(p, period * 0.5, 0.7 * s, period, w));
    }
    return dash_cover(p, 0.0, 2.0 * s, period, w);
}

@fragment
fn fs_line(v: ColorOut) -> @location(0) vec4<f32> {
    if (v.world.w > 0.5 && cut_away(v.world.xyz)) {
        discard;
    }
    let wide = fwidth(v.dash.x);
    // Antialias the long sides.
    let d = abs(v.local.x);
    var a = clamp(v.local.y + 0.5 - d, 0.0, 1.0);
    if (v.dash.z < -0.5) {
        a *= dashes(v.dash, wide);
    }
    return vec4<f32>(v.color.rgb, v.color.a * a);
}

// ---- dots ----

struct DotIn {
    @location(0) center: vec3<f32>,
    @location(1) color: vec4<f32>,
    // xy: corner (-1..1), z: diameter in pixels
    @location(2) params: vec4<f32>,
};

struct DotOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) radius: f32,
    // > 0: a hollow ring this many pixels thick.
    @location(3) ring: f32,
};

@vertex
fn vs_dot(v: DotIn) -> DotOut {
    let c = g.view_proj * vec4<f32>(nudge(v.center, 0.003), 1.0);
    let r = abs(v.params.z) * 0.5;
    let quad = r + 1.0;
    var o: DotOut;
    o.clip = vec4<f32>(c.xy + v.params.xy * quad * g.viewport.zw * 2.0 * c.w, c.z, c.w);
    let n = g.sketch.xyz;
    if (v.params.z < 0.0 && dot(n, n) > 0.5 && c.w > 0.0) {
        // Lying on the sketch's plane, as many pixels across there as it is facing the viewer.
        let u = normalize(cross(n, select(vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.z) > 0.9)));
        let w = cross(n, u);
        let up = vec3<f32>(g.view_proj[0].y, g.view_proj[1].y, g.view_proj[2].y);
        let one = 2.0 * g.viewport.w * c.w / max(length(up), 1e-12);
        let at = nudge(v.center, 0.003) + (u * v.params.x + w * v.params.y) * (r + 2.0) * one;
        let e = g.view_proj * vec4<f32>(at, 1.0);
        if (e.w > 0.0) {
            o.clip = vec4<f32>(e.xy / e.w * c.w, c.z, c.w);
            o.offset = v.params.xy * (r + 2.0);
            o.color = v.color;
            o.radius = r;
            o.ring = v.params.w;
            return o;
        }
    }
    o.color = v.color;
    o.offset = v.params.xy * quad;
    o.radius = r;
    o.ring = v.params.w;
    return o;
}

@fragment
fn fs_dot(v: DotOut) -> @location(0) vec4<f32> {
    let d = length(v.offset);
    let wide = max(fwidth(d), 1e-3);
    var a = clamp((v.radius - d) / wide + 0.5, 0.0, 1.0);
    if (v.ring > 0.0) {
        a = a * clamp((d - (v.radius - v.ring)) / wide + 0.5, 0.0, 1.0);
    }
    return vec4<f32>(v.color.rgb, v.color.a * a);
}

// ---- translucent fills ----

struct FillIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_fill(v: FillIn) -> ColorOut {
    var o: ColorOut;
    o.clip = g.view_proj * vec4<f32>(nudge(v.pos, 0.001), 1.0);
    o.color = v.color;
    o.local = vec2<f32>(0.0);
    o.world = vec4<f32>(v.pos, 0.0);
    o.dash = vec3<f32>(0.0);
    return o;
}

// A section's cut faces lie just behind the lines round them.
@vertex
fn vs_cap(v: FillIn) -> ColorOut {
    var o: ColorOut;
    o.clip = g.view_proj * vec4<f32>(v.pos, 1.0);
    o.color = v.color;
    o.local = vec2<f32>(0.0);
    o.world = vec4<f32>(v.pos, 0.0);
    o.dash = vec3<f32>(0.0);
    return o;
}

@fragment
fn fs_fill(v: ColorOut) -> @location(0) vec4<f32> {
    return v.color;
}

// ---- depth of field: each body pixel's distance from the eye (an orthographic view measures along the view) ----

@fragment
fn fs_depth(v: MeshOut) -> @location(0) vec4<f32> {
    if (cut_away(v.world)) {
        discard;
    }
    var d = length(v.world - g.eye.xyz);
    if (g.eye.w < 0.5) {
        d = 100000.0 - dot(v.world, normalize(g.eye.xyz));
    }
    return vec4<f32>(d, 0.0, 0.0, 1.0);
}
