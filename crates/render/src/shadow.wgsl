// Depth-only shadow pass for the 2x2 shadow atlas (Sun + up to 3 shadow-casting scene lights).

struct ShadowPass {
    view_proj: mat4x4<f32>,
    // xyz: section normal, w: section offset (enabled when flags.x > 0.5)
    section: vec4<f32>,
    flags: vec4<f32>,
};
@group(0) @binding(0) var<uniform> sp: ShadowPass;

struct Body {
    color: vec4<f32>,
    sel_color: vec4<f32>,
    hover_color: vec4<f32>,
    material: vec4<f32>,
    flags: vec4<u32>,
    sel: array<vec4<u32>, 4>,
    wash: vec4<f32>,
    model: mat4x4<f32>,
};
@group(1) @binding(0) var<uniform> b: Body;

struct MeshIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) face: u32,
    @location(3) curv: f32,
    @location(4) paint: vec4<f32>,
};

struct ShadowOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
};

@vertex
fn vs_shadow_depth(v: MeshIn) -> ShadowOut {
    let w = (b.model * vec4<f32>(v.pos, 1.0)).xyz;
    var o: ShadowOut;
    o.clip = sp.view_proj * vec4<f32>(w, 1.0);
    o.world = w;
    return o;
}

@fragment
fn fs_shadow_depth(v: ShadowOut) {
    if (sp.flags.x > 0.5 && dot(sp.section.xyz, v.world) > sp.section.w) {
        discard;
    }
}
