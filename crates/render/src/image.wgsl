// Reference pictures (Insert ▸ Image): a textured quad on its plane, see-through by its opacity.

struct Globals {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    viewport: vec4<f32>,
    // w: 1 when Section View is on
    light: vec4<f32>,
    section: vec4<f32>,
    analysis: vec4<f32>,
    visual: vec4<f32>,
    tone: vec4<f32>,
    cam_right: vec4<f32>,
    cam_up: vec4<f32>,
    cam_back: vec4<f32>,
    envp: vec4<f32>,
    // While sketching, as in shader.wgsl: the sketch's plane, how solid what's in front of it is, the background
    sketch: vec4<f32>,
    sketch_look: vec4<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;

@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;
// x: opacity, y: 1 when picked, z: 1 under the pointer
@group(1) @binding(2) var<uniform> params: vec4<f32>;

struct ImageIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
};

struct ImageOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world: vec3<f32>,
};

@vertex
fn vs_image(v: ImageIn) -> ImageOut {
    var o: ImageOut;
    o.clip = g.view_proj * vec4<f32>(v.pos, 1.0);
    o.uv = v.uv;
    o.world = v.pos;
    return o;
}

// Between the linear values the blending works on and the values on screen.
fn on_screen(c: vec3<f32>) -> vec3<f32> {
    return select(1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3<f32>(0.0031308));
}

fn linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((max(c, vec3<f32>(0.0)) + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

@fragment
fn fs_image(v: ImageOut) -> @location(0) vec4<f32> {
    if g.light.w > 0.5 && dot(g.section.xyz, v.world) > g.section.w {
        discard;
    }
    let c = textureSample(tex, samp, v.uv);
    var color = c.rgb;
    if params.y > 0.5 {
        // A picked picture turns the colours of the selection (measured, on screen values).
        color = linear(on_screen(color) * vec3<f32>(0.02, 0.533, 0.654) + vec3<f32>(0.02, 0.169, 0.206));
    } else if params.z > 0.5 {
        // One under the pointer lights up (measured).
        color = min(color * 2.1 + 0.024, vec3<f32>(1.0));
    }
    // While sketching, a picture in front of the sketch's plane lets a little of the background through.
    let before = dot(g.sketch.xyz, v.world) - g.sketch.w;
    if g.sketch_look.x > 0.0 && before > 0.001 + 0.000002 * length(v.world) {
        color = linear(mix(g.sketch_look.yzw, on_screen(color), g.sketch_look.x));
    }
    let solid = c.a * params.x;
    if solid >= 0.999 || solid <= 0.001 {
        return vec4<f32>(color, solid);
    }
    // See-through mixes on screen values (measured): this colour and alpha come out so over the background.
    let behind = max(linear(g.sketch_look.yzw), vec3<f32>(0.0001));
    let wanted = linear(mix(g.sketch_look.yzw, on_screen(color), solid));
    let part = wanted / behind;
    let alpha = clamp(max(solid, 1.0 - min(part.x, min(part.y, part.z))), solid, 1.0);
    return vec4<f32>(clamp((wanted - behind * (1.0 - alpha)) / alpha, vec3<f32>(0.0), vec3<f32>(1.0)), alpha);
}
