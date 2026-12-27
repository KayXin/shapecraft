use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::DVec2;
use shapecraft_doc::Pick;
use shapecraft_kernel::Mesh;
use wgpu::util::DeviceExt;

use crate::blur::Blur;
use crate::scene::{Built, Chosen, Dash, Segment, build_with, edges_key, edges_of, edges_of_key};
use crate::{Camera, DisplayMode, SceneInput};

pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
pub(crate) const DISPLAY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub(crate) const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
pub(crate) const SAMPLES: u32 = 4;
const MAX_SELECTED_FACES: usize = 16;

const MESH_ATTRS: [wgpu::VertexAttribute; 5] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm16x4, 2 => Uint32, 3 => Float32, 4 => Unorm8x4];
const LINE_ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Unorm16x4, 3 => Float32x2];
const DOT_ATTRS: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4, 2 => Float32x4];
const FILL_ATTRS: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4];
const IMAGE_ATTRS: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ImageVertex {
    pos: [f32; 3],
    uv: [f32; 2],
}

/// A reference picture on the GPU: its texture (made once per picture), corners and opacity.
struct ImageGpu {
    pixels: Arc<(u32, u32, Vec<u8>)>,
    vertices: wgpu::Buffer,
    params: wgpu::Buffer,
    bind: wgpu::BindGroup,
    used: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("no graphics adapter: {0}")]
    NoAdapter(String),
    #[error("graphics device: {0}")]
    Device(String),
    #[error("nothing has been rendered yet")]
    NoFrame,
    #[error("reading pixels back failed: {0}")]
    Readback(String),
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    viewport: [f32; 4],
    light: [f32; 4],
    /// Section plane: normal and offset (n·p > w is cut away); `light.w` = 1 when on.
    section: [f32; 4],
    /// Surface analysis: mode (0 none, 1 zebra, 2 curvature), vertical, scale.
    analysis: [f32; 4],
    /// Visualization: x light intensity, y the backdrop's brightness, z the light rotation (radians), w 1 when on.
    visual: [f32; 4],
    /// Visualization's light: xyz its colour (white is 1), w how soft it is (0..1).
    tone: [f32; 4],
    /// The camera's screen-right, screen-up and backward directions; right.w and up.w are the tangents of half the
    /// field of view across and up (the panorama backdrop is seen through a perspective even in an orthographic
    /// view), back.w the backdrop's mip level.
    cam_right: [f32; 4],
    cam_up: [f32; 4],
    cam_back: [f32; 4],
    /// A custom environment: x 1 when one is selected, y log2 of its map's width, z its highest mip level. w: how many
    /// pixels a point of a dashed line's pattern is.
    envp: [f32; 4],
    /// While sketching: the sketch plane's normal, on the viewer's side, and its offset.
    sketch: [f32; 4],
    /// x: how solid what's in front of the sketch plane is drawn (0: not sketching); yzw: the background (sRGB).
    sketch_look: [f32; 4],
    /// x: how long a pixel is where the camera looks, in millimetres; yzw: towards the sun, as long as it is strong.
    measure: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BodyUniform {
    color: [f32; 4],
    sel_color: [f32; 4],
    hover_color: [f32; 4],
    /// metal, gloss, how much it bends light (0 without an appearance), 1 in Visualization
    material: [f32; 4],
    flags: [u32; 4],
    sel: [u32; MAX_SELECTED_FACES],
    /// z: how much light passes; w: how much it glows.
    wash: [f32; 4],
    /// Non-destructive animation model matrix (identity when resting).
    model: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MeshVertex {
    pos: [f32; 3],
    normal: [i16; 4],
    face: u32,
    /// The triangle's Gaussian curvature (while the Curvature Map shows, else 0: it keeps triangles from sharing corners).
    curv: f32,
    /// The face's own colour (sRGB bytes, a = 255) when it is painted, else zero: any number of faces, unlike a
    /// uniform, at four bytes a vertex.
    paint: [u8; 4],
}

/// One line segment; the shader makes its two triangles.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Line {
    a: [f32; 3],
    b: [f32; 3],
    color: [u16; 4],
    /// Width in pixels, style.
    params: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct DotVertex {
    center: [f32; 3],
    color: [f32; 4],
    params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FillVertex {
    pos: [f32; 3],
    color: [f32; 4],
}

struct BodyGpu {
    mesh: Arc<Mesh>,
    /// The painted faces (and whether the curvature) the vertices were made with.
    paint_key: u64,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    format: wgpu::IndexFormat,
    count: u32,
    uniform: wgpu::Buffer,
    /// What `uniform` holds, so an unchanged body writes nothing.
    written: Vec<u8>,
    bind: wgpu::BindGroup,
    used: bool,
    /// The triangles close up, each edge shared once each way, around a positive volume: its back faces never
    /// show (unless a section cuts it open), so they can be skipped (#24).
    closed_outward: bool,
}

/// Whether a mesh is a closed surface wound outwards: every edge (between points at the very same place) is used once
/// in each direction, and the enclosed volume is positive. Faces meshed apart share their edges' points exactly, so a
/// solid's mesh passes; a sheet, an open mesh or one with a flipped face doesn't, and keeps both sides drawn (#24).
pub fn closed_outward(mesh: &Mesh) -> bool {
    let key = |i: u32| mesh.positions.get(i as usize).map(|p| p.map(f32::to_bits));
    let mut edges: HashMap<([u32; 3], [u32; 3]), i32> = HashMap::with_capacity(mesh.indices.len());
    let mut volume = 0.0f64;
    for t in mesh.indices.as_chunks::<3>().0 {
        let (Some(a), Some(b), Some(c)) = (key(t[0]), key(t[1]), key(t[2])) else { return false };
        if a == b || b == c || c == a {
            continue;
        }
        for (u, v) in [(a, b), (b, c), (c, a)] {
            // +1 one way, -1 the other: a closed, consistently wound mesh sums every edge to 0.
            let (k, d) = if u < v { ((u, v), 1) } else { ((v, u), -1) };
            *edges.entry(k).or_insert(0) += d;
        }
        let p = |k: [u32; 3]| glam::DVec3::from_array(k.map(|b| f32::from_bits(b) as f64));
        volume += p(a).dot(p(b).cross(p(c)));
    }
    !edges.is_empty() && edges.values().all(|&n| n == 0) && volume > 0.0
}

/// Axis-aligned bounding box of `(lo, hi)` transformed by an animated model matrix.
fn transform_bounds(m: glam::Mat4, lo: [f32; 3], hi: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    if m == glam::Mat4::IDENTITY {
        return (lo, hi);
    }
    let mut nlo = glam::Vec3::splat(f32::INFINITY);
    let mut nhi = glam::Vec3::splat(f32::NEG_INFINITY);
    for i in 0..8 {
        let p = glam::Vec3::new(
            if i & 1 == 0 { lo[0] } else { hi[0] },
            if i & 2 == 0 { lo[1] } else { hi[1] },
            if i & 4 == 0 { lo[2] } else { hi[2] },
        );
        let q = m.transform_point3(p);
        nlo = nlo.min(q);
        nhi = nhi.max(q);
    }
    (nlo.to_array(), nhi.to_array())
}

/// Whether the box (corners low, high) lies wholly outside the view: all eight corners beyond one side of the clip
/// volume. Bodies off screen aren't drawn at all (#24).
pub(crate) fn off_screen(view_proj: &glam::Mat4, (lo, hi): ([f32; 3], [f32; 3])) -> bool {
    let corners: Vec<glam::Vec4> = (0..8)
        .map(|i| {
            let c = glam::Vec3::new(
                if i & 1 == 0 { lo[0] } else { hi[0] },
                if i & 2 == 0 { lo[1] } else { hi[1] },
                if i & 4 == 0 { lo[2] } else { hi[2] },
            );
            *view_proj * c.extend(1.0)
        })
        .collect();
    let all = |f: &dyn Fn(&glam::Vec4) -> bool| corners.iter().all(f);
    all(&|c| c.x < -c.w) || all(&|c| c.x > c.w) || all(&|c| c.y < -c.w) || all(&|c| c.y > c.w) || all(&|c| c.z < 0.0) || all(&|c| c.z > c.w)
}

/// How much of the world a pixel covers where a box (corners low, high) is nearest the eye.
fn pixel_at(camera: &Camera, (lo, hi): ([f32; 3], [f32; 3]), height: f64) -> f64 {
    if camera.is_ortho() {
        return camera.world_per_pixel(height);
    }
    let (eye, back) = (camera.eye(), camera.back());
    let depth = (0..8)
        .map(|i| {
            let at = |axis: usize| f64::from(if i >> axis & 1 == 0 { lo[axis] } else { hi[axis] });
            -(glam::DVec3::new(at(0), at(1), at(2)) - eye).dot(back)
        })
        .fold(f64::MAX, f64::min);
    // Around or behind the eye: as near as can be.
    2.0 * depth.max(0.0) * (camera.fov_y / 2.0).tan() / height.max(1.0)
}

/// How far lines of a body are drawn towards the eye at most: this part of its diagonal. Seen from far off, the 0.2% of
/// the way that lines go otherwise is more than a wall is thick, and the edges behind it came through.
const LIFT: f64 = 0.0015;
/// And this much (millimetres) on small parts, so the lines clear the triangles that stand for their round faces: a few
/// times what those stray from them.
const LIFT_LEAST: f64 = 0.1;

/// The segments as (the depth-tested ones, the ones on top). `lift` is how far they may be drawn towards the eye, in
/// millimetres, when that's limited.
fn lines_of(segments: &[Segment], lift: Option<f64>) -> (Vec<Line>, Vec<Line>) {
    // Carried in the width, above its 32s, as a power of two in quarters (shader.wgsl, vs_line): body edges are millions,
    // and stay as small as they are.
    let lift = lift.filter(|l| *l > 0.0).map_or(0.0, |l| (4.0 * (l.log2() + 16.0)).round().clamp(1.0, 250.0) as f32 * 32.0);
    let on_top = segments.iter().filter(|s| s.overlay).count();
    let mut lines = Vec::with_capacity(segments.len() - on_top);
    let mut overlays = Vec::with_capacity(on_top);
    for s in segments {
        let color = s.color.linear().map(|v| (v.clamp(0.0, 1.0) * 65535.0).round() as u16);
        // Dashed lines are never cut by the section plane, so one number says both and body edges stay as small as they
        // are: 1 for cut, and above it in twos how far a body's edge reaches, a power of two in sixteenths; from -1 down for dash and dot, from -1001 down for dashes; the thousandths of the stretch from 0.5
        // up to 1.5 count on from there, and how far into the pattern the line starts is the fraction.
        let stretched = |stretch: f32| ((stretch - 0.5) * 998.0).round().clamp(0.0, 998.0);
        let style = match s.dash {
            Some((Dash::DashDot, from, stretch)) => -(1.0 + stretched(stretch) + from.clamp(0.0, 0.999)),
            Some((Dash::Dashes, from, stretch)) => -(1001.0 + stretched(stretch) + from.clamp(0.0, 0.999)),
            None => {
                let reach = if s.extent > 0.0 { (16.0 * (s.extent.log2() + 16.0)).round().clamp(1.0, 1000.0) } else { 0.0 };
                reach * 2.0 + if s.clip { 1.0 } else { 0.0 }
            }
        };
        let line = Line {
            a: s.a.as_vec3().to_array(),
            b: s.b.as_vec3().to_array(),
            color,
            params: [crate::scene::line_px(s.width).min(31.9) + lift, style],
        };
        if s.overlay { &mut overlays } else { &mut lines }.push(line);
    }
    (lines, overlays)
}

/// One body's edges (those drawn, and those on top), with the key they were made for.
struct BodyLines {
    key: u64,
    drawn: Vec<Line>,
    on_top: Vec<Line>,
}

impl BodyLines {
    fn of(key: u64, scene: &SceneInput, body: &shapecraft_doc::Body, mesh: &Mesh, chosen: &Chosen, segments: &mut Vec<Segment>) -> Self {
        segments.clear();
        edges_of(scene, body, mesh, chosen, segments);
        let lift = mesh.bounds().map(|b| (diagonal(b) * LIFT).max(LIFT_LEAST));
        let (drawn, on_top) = lines_of(segments, lift);
        Self { key, drawn, on_top }
    }
}

fn diagonal((lo, hi): ([f32; 3], [f32; 3])) -> f64 {
    (0..3).map(|k| f64::from(hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt()
}

/// A body and how many lines its edges have in the two edge streams.
type BodySpan = (shapecraft_doc::ItemId, usize, usize);

/// A vertex buffer that grows as needed.
struct Stream {
    buf: Option<wgpu::Buffer>,
    cap: u64,
    len: u32,
    label: &'static str,
}

impl Stream {
    fn new(label: &'static str) -> Self {
        Self { buf: None, cap: 0, len: 0, label }
    }

    fn upload<T: Pod>(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[T]) {
        self.len = data.len() as u32;
        if data.is_empty() {
            return;
        }
        let bytes: &[u8] = bytemuck::cast_slice(data);
        let need = bytes.len() as u64;
        if self.buf.is_none() || need > self.cap {
            // Room to grow: double for small ones, a quarter for a big model's.
            let cap = if need < 1 << 24 { need.next_power_of_two().max(4096) } else { (need + need / 4).next_multiple_of(4096) };
            self.buf = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.cap = cap;
        }
        if let Some(buf) = &self.buf {
            queue.write_buffer(buf, 0, bytes);
        }
    }

    /// Writes over part of what was uploaded, from vertex `at` on: for a piece that changed without growing.
    fn patch<T: Pod>(&self, queue: &wgpu::Queue, at: usize, data: &[T]) {
        let bytes: &[u8] = bytemuck::cast_slice(data);
        let offset = (at * std::mem::size_of::<T>()) as u64;
        if let Some(buf) = self.buf.as_ref().filter(|_| !bytes.is_empty() && offset + bytes.len() as u64 <= self.cap) {
            queue.write_buffer(buf, offset, bytes);
        }
    }

    fn slice(&self) -> Option<wgpu::BufferSlice<'_>> {
        if self.len == 0 { None } else { self.buf.as_ref().map(|b| b.slice(..)) }
    }

    /// Draws these of its lines (the buffer bound from the first one on: not every driver can start at a later instance).
    fn draw_lines(&self, pass: &mut wgpu::RenderPass<'_>, part: std::ops::Range<u32>) {
        let at = |i: u32| u64::from(i) * std::mem::size_of::<Line>() as u64;
        if let Some(buf) = self.buf.as_ref().filter(|_| part.start < part.end && part.end <= self.len) {
            pass.set_vertex_buffer(0, buf.slice(at(part.start)..at(part.end)));
            pass.draw(0..6, 0..part.end - part.start);
        }
    }
}

struct Target {
    size: (u32, u32),
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
    resolve: wgpu::Texture,
    resolve_view: wgpu::TextureView,
    /// The same pixels viewed as plain UNORM: the bytes are already sRGB-encoded, which is what egui
    /// expects from a texture (it would otherwise linearize them a second time).
    display_view: wgpu::TextureView,
}

/// What the app needs to show the viewport.
pub struct Frame<'a> {
    pub view: &'a wgpu::TextureView,
    pub size: (u32, u32),
    /// Changes whenever the texture is recreated, so the UI knows to re-register it.
    pub generation: u64,
    /// The view blurred and 8× smaller, for the frosted sidebars, and its own generation.
    pub glass: Option<(&'a wgpu::TextureView, (u32, u32))>,
    pub glass_generation: u64,
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    mesh_pipeline: wgpu::RenderPipeline,
    mesh_cull_pipeline: wgpu::RenderPipeline,
    xray_pipeline: wgpu::RenderPipeline,
    /// Bodies with an opacity under 1 (Visualization's opacity bar): their far side, then their near side, blended
    /// over what's behind without hiding it, so several in a row show through one another.
    layer_back_pipeline: wgpu::RenderPipeline,
    layer_front_pipeline: wgpu::RenderPipeline,
    ghost_pipeline: wgpu::RenderPipeline,
    /// The hidden part of what's selected (or hovered in the Items list), faintly over what hides it.
    through_pipeline: wgpu::RenderPipeline,
    /// Sketching: bodies write depth only, then their nearest surface is blended over what's behind.
    depth_only_pipeline: wgpu::RenderPipeline,
    fade_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    line_overlay_pipeline: wgpu::RenderPipeline,
    dot_pipeline: wgpu::RenderPipeline,
    fill_pipeline: wgpu::RenderPipeline,
    fill_overlay_pipeline: wgpu::RenderPipeline,
    /// The floor's shadows: marked in the picture's alpha, then taken off the light once, however many lie there.
    shadow_pipelines: [wgpu::RenderPipeline; 2],
    shadows: Stream,
    /// Lit studio floor receiver in Visualization when placeable scene lights are active.
    floor_pipeline: wgpu::RenderPipeline,
    floor_quad: Stream,
    cap_pipeline: wgpu::RenderPipeline,
    caps: Stream,
    image_pipeline: wgpu::RenderPipeline,
    image_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    images: HashMap<u64, ImageGpu>,
    globals: wgpu::Buffer,
    lights_buf: wgpu::Buffer,
    shadow_atlas: crate::shadow::ShadowAtlas,
    post: crate::post::PostProcess,
    globals_bind: wgpu::BindGroup,
    globals_layout: wgpu::BindGroupLayout,
    /// Visualization's custom environment (see `envmap`), bound beside the globals.
    env: crate::envmap::EnvGpu,
    env_sampler: wgpu::Sampler,
    backdrop_pipeline: wgpu::RenderPipeline,
    body_layout: wgpu::BindGroupLayout,
    bodies: HashMap<usize, BodyGpu>,
    /// The bodies' edges, kept from frame to frame (see `scene::edges_key`).
    edges: Stream,
    edge_overlays: Stream,
    edges_key: Option<u64>,
    /// Each body's edges as vertices (drawn, and on top), with what they were made for (`scene::edges_of_key`).
    body_lines: HashMap<shapecraft_doc::ItemId, BodyLines>,
    /// The bodies in the order their edges were last uploaded whole, with how many vertices each has in the two
    /// streams: while that stays the same, a body whose edges change is written over in place.
    body_spans: Vec<BodySpan>,
    /// The grid and axes: under the edges, so an axis along an edge doesn't show over it.
    under: Stream,
    under_overlays: Stream,
    lines: Stream,
    line_overlays: Stream,
    dots: Stream,
    fills: Stream,
    fill_overlays: Stream,
    target: Option<Target>,
    generation: u64,
    blur: Blur,
    decals: crate::decal::Decals,
    /// None where the adapter can't draw the distance texture.
    dof: Option<crate::dof::Dof>,
    /// Set where textures can't be viewed in another format.
    display_copy: Option<crate::display_copy::DisplayCopy>,
    glass_generation: u64,
    /// Coarser copies of heavy bodies, and what to do with them this frame.
    lods: crate::lod::Lods,
    pub detail: Detail,
    /// Per-body non-destructive animation poses `(body_id, model_matrix, opacity_multiplier, visible)`.
    pub poses: Vec<(shapecraft_doc::ItemId, glam::Mat4, f32, bool)>,
    /// Whether to draw 3D helper gizmos for placeable lights (true in interactive view, false in captures/videos).
    pub show_lights: bool,
    /// Fast preview mode (skips shadow maps, fog, bloom and DoF for quick video timing previews).
    pub fast_preview: bool,
    prepared: Detail,
    /// The copies' edges, each body's in its own stretch, made when the view moves.
    coarse_edges: Stream,
    coarse_edge_overlays: Stream,
    coarse_key: Option<(u64, u64)>,
    coarse_lines: HashMap<(shapecraft_doc::ItemId, usize), BodyLines>,
    coarse_spans: HashMap<(shapecraft_doc::ItemId, usize), [std::ops::Range<u32>; 2]>,
    drawn: Drawn,
}

/// How much of the bodies to draw.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Detail {
    /// Make coarser copies of heavy bodies, for when they're wanted.
    pub prepare: bool,
    /// While the view moves: draw the coarsest copy that's within this many pixels of the body.
    pub within_px: Option<f32>,
}

/// What the last frame drew of the bodies.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drawn {
    pub triangles: usize,
    pub segments: usize,
    /// Bodies drawn as a coarser copy.
    pub coarse: usize,
}

/// Room for a body's full mesh and its copies among the uploaded ones.
const KEYS: usize = 4;

/// The globals uniform, custom environment maps, scene lights uniform, and 2x2 shadow atlas.
fn globals_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let tex = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("globals"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            },
            tex(1),
            tex(2),
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 6,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                count: None,
            },
        ],
    })
}

fn globals_bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    globals: &wgpu::Buffer,
    env: &crate::envmap::EnvGpu,
    sampler: &wgpu::Sampler,
    lights_buf: &wgpu::Buffer,
    shadow_atlas: &crate::shadow::ShadowAtlas,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("globals"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&env.radiance) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&env.irradiance) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(sampler) },
            wgpu::BindGroupEntry { binding: 4, resource: lights_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&shadow_atlas.view) },
            wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&shadow_atlas.sampler) },
        ],
    })
}

fn uniform_layout(device: &wgpu::Device, label: &str, vis: wgpu::ShaderStages) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: vis,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        }],
    })
}

struct PipelineSpec<'a> {
    label: &'a str,
    vs: &'a str,
    fs: &'a str,
    buffers: &'a [wgpu::VertexBufferLayout<'a>],
    topology: wgpu::PrimitiveTopology,
    depth_write: bool,
    depth_compare: wgpu::CompareFunction,
    blend: Option<wgpu::BlendState>,
}

impl Renderer {
    /// Uses a device the host (the app's window) already has.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, adapter: &wgpu::Adapter) -> Self {
        // wgpu panics on a validation error unless it has a handler; a bad effect must not take the app down.
        device.on_uncaptured_error(std::sync::Arc::new(|e| eprintln!("graphics error: {e}")));
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shapecraft shader"),
            source: wgpu::ShaderSource::Wgsl(concat!(include_str!("studio.wgsl"), include_str!("shader.wgsl")).into()),
        });
        let globals_layout = globals_layout(&device);
        let body_layout = uniform_layout(&device, "body", wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT);
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let lights_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("lights"),
            size: std::mem::size_of::<crate::shadow::LightsUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mesh_layout_v = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<MeshVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &MESH_ATTRS,
        };
        let shadow_atlas = crate::shadow::ShadowAtlas::new(&device, &body_layout, mesh_layout_v);
        let post = crate::post::PostProcess::new(&device, &globals_layout);
        let env = crate::envmap::EnvGpu::empty(&device, &queue);
        let env_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("environment"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let globals_bind = globals_bind(&device, &globals_layout, &globals, &env, &env_sampler, &lights_buf, &shadow_atlas);
        let mesh_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh"),
            bind_group_layouts: &[Some(&globals_layout), Some(&body_layout)],
            immediate_size: 0,
        });
        let flat_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("flat"),
            bind_group_layouts: &[Some(&globals_layout)],
            immediate_size: 0,
        });

        let make_culled = |layout: &wgpu::PipelineLayout, spec: PipelineSpec, cull_mode: Option<wgpu::Face>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(spec.label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(spec.vs),
                    compilation_options: Default::default(),
                    buffers: &spec.buffers.iter().cloned().map(Some).collect::<Vec<_>>(),
                },
                primitive: wgpu::PrimitiveState { topology: spec.topology, cull_mode, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(spec.depth_write),
                    depth_compare: Some(spec.depth_compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(spec.fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR_FORMAT,
                        blend: spec.blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let layout_of = |stride: usize, attrs: &'static [wgpu::VertexAttribute]| wgpu::VertexBufferLayout {
            array_stride: stride as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: attrs,
        };
        let mesh_buf = [layout_of(std::mem::size_of::<MeshVertex>(), &MESH_ATTRS)];
        let line_buf =
            [wgpu::VertexBufferLayout { step_mode: wgpu::VertexStepMode::Instance, ..layout_of(std::mem::size_of::<Line>(), &LINE_ATTRS) }];
        let dot_buf = [layout_of(std::mem::size_of::<DotVertex>(), &DOT_ATTRS)];
        let fill_buf = [layout_of(std::mem::size_of::<FillVertex>(), &FILL_ATTRS)];
        let make = |layout: &wgpu::PipelineLayout, spec: PipelineSpec| make_culled(layout, spec, None);
        let alpha = Some(wgpu::BlendState::ALPHA_BLENDING);
        let tri = wgpu::PrimitiveTopology::TriangleList;
        use wgpu::CompareFunction::{Always, LessEqual};

        let mesh_spec = || PipelineSpec {
            label: "mesh",
            vs: "vs_mesh",
            fs: "fs_mesh",
            buffers: &mesh_buf,
            topology: tri,
            depth_write: true,
            depth_compare: LessEqual,
            blend: None,
        };
        let mesh_pipeline = make(&mesh_layout, mesh_spec());
        // Closed bodies whose triangles all face outwards skip their back faces (#24).
        let mesh_cull_pipeline = make_culled(&mesh_layout, mesh_spec(), Some(wgpu::Face::Back));
        let xray_pipeline = make(
            &mesh_layout,
            PipelineSpec {
                label: "x-ray",
                vs: "vs_mesh",
                fs: "fs_mesh",
                buffers: &mesh_buf,
                topology: tri,
                depth_write: false,
                depth_compare: LessEqual,
                blend: alpha,
            },
        );
        let layer_spec = |label| PipelineSpec {
            label,
            vs: "vs_mesh",
            fs: "fs_mesh",
            buffers: &mesh_buf,
            topology: tri,
            depth_write: false,
            depth_compare: LessEqual,
            blend: alpha,
        };
        let layer_back_pipeline = make_culled(&mesh_layout, layer_spec("see-through far side"), Some(wgpu::Face::Front));
        let layer_front_pipeline = make_culled(&mesh_layout, layer_spec("see-through near side"), Some(wgpu::Face::Back));
        // A boolean's bodies: see-through and drawn over everything, so all of each shows.
        let ghost_pipeline = make(
            &mesh_layout,
            PipelineSpec {
                label: "ghost bodies",
                vs: "vs_mesh",
                fs: "fs_mesh",
                buffers: &mesh_buf,
                topology: tri,
                depth_write: false,
                depth_compare: Always,
                blend: alpha,
            },
        );
        let through_pipeline = make(
            &mesh_layout,
            PipelineSpec {
                label: "hidden selection",
                vs: "vs_mesh",
                fs: "fs_through",
                buffers: &mesh_buf,
                topology: tri,
                depth_write: false,
                depth_compare: wgpu::CompareFunction::Greater,
                blend: alpha,
            },
        );
        let keep = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let depth_only_pipeline = make(
            &mesh_layout,
            PipelineSpec {
                label: "depth only",
                vs: "vs_mesh",
                fs: "fs_mesh",
                buffers: &mesh_buf,
                topology: tri,
                depth_write: true,
                depth_compare: LessEqual,
                blend: Some(wgpu::BlendState { color: keep, alpha: keep }),
            },
        );
        let fade_pipeline = make(
            &mesh_layout,
            PipelineSpec {
                label: "faded bodies",
                vs: "vs_mesh",
                fs: "fs_mesh",
                buffers: &mesh_buf,
                topology: tri,
                depth_write: false,
                depth_compare: wgpu::CompareFunction::Equal,
                blend: alpha,
            },
        );
        let line_pipeline = make(
            &flat_layout,
            PipelineSpec {
                label: "lines",
                vs: "vs_line",
                fs: "fs_line",
                buffers: &line_buf,
                topology: tri,
                depth_write: false,
                depth_compare: LessEqual,
                blend: alpha,
            },
        );
        let line_overlay_pipeline = make(
            &flat_layout,
            PipelineSpec {
                label: "line overlays",
                vs: "vs_line",
                fs: "fs_line",
                buffers: &line_buf,
                topology: tri,
                depth_write: false,
                depth_compare: Always,
                blend: alpha,
            },
        );
        let dot_pipeline = make(
            &flat_layout,
            PipelineSpec {
                label: "dots",
                vs: "vs_dot",
                fs: "fs_dot",
                buffers: &dot_buf,
                topology: tri,
                depth_write: false,
                depth_compare: Always,
                blend: alpha,
            },
        );
        let fill_pipeline = make(
            &flat_layout,
            PipelineSpec {
                label: "fills",
                vs: "vs_fill",
                fs: "fs_fill",
                buffers: &fill_buf,
                topology: tri,
                depth_write: false,
                depth_compare: LessEqual,
                blend: alpha,
            },
        );
        let blend = |color: [wgpu::BlendFactor; 2], alpha: [wgpu::BlendFactor; 2]| {
            let part = |[src_factor, dst_factor]: [wgpu::BlendFactor; 2]| wgpu::BlendComponent {
                src_factor,
                dst_factor,
                operation: wgpu::BlendOperation::Add,
            };
            Some(wgpu::BlendState { color: part(color), alpha: part(alpha) })
        };
        use wgpu::BlendFactor::{DstAlpha, One, Zero};
        // Everything drawn leaves the picture's alpha at 1, so the second pass finds the share of light the first one put
        // there, and puts back 1.
        let marked = ("fs_fill", blend([Zero, One], [One, Zero]));
        let shadow_pipelines = [marked, ("fs_shaded", blend([Zero, DstAlpha], [One, Zero]))].map(|(fs, blend)| {
            make(
                &flat_layout,
                PipelineSpec {
                    label: "floor shadows",
                    vs: "vs_shadow",
                    fs,
                    buffers: &fill_buf,
                    topology: tri,
                    depth_write: false,
                    depth_compare: LessEqual,
                    blend,
                },
            )
        });
        let floor_pipeline = make(
            &flat_layout,
            PipelineSpec {
                label: "lit studio floor",
                vs: "vs_floor",
                fs: "fs_floor",
                buffers: &fill_buf,
                topology: tri,
                depth_write: false,
                depth_compare: LessEqual,
                blend: blend([One, One], [Zero, One]),
            },
        );
        // The panorama behind everything (Visualization with a custom environment): one triangle over the view.
        let backdrop_pipeline = make(
            &flat_layout,
            PipelineSpec {
                label: "panorama backdrop",
                vs: "vs_backdrop",
                fs: "fs_backdrop",
                buffers: &[],
                topology: tri,
                depth_write: false,
                depth_compare: Always,
                blend: None,
            },
        );
        let cap_pipeline = make(
            &flat_layout,
            PipelineSpec {
                label: "section caps",
                vs: "vs_cap",
                fs: "fs_fill",
                buffers: &fill_buf,
                topology: tri,
                depth_write: true,
                depth_compare: LessEqual,
                blend: None,
            },
        );
        let fill_overlay_pipeline = make(
            &flat_layout,
            PipelineSpec {
                label: "fill overlays",
                vs: "vs_fill",
                fs: "fs_fill",
                buffers: &fill_buf,
                topology: tri,
                depth_write: false,
                depth_compare: Always,
                blend: alpha,
            },
        );

        // Reference pictures have their own small shader: globals, then the texture, sampler and opacity.
        let image_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("image shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("image.wgsl").into()),
        });
        let image_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("image"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let image_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("image"),
            bind_group_layouts: &[Some(&globals_layout), Some(&image_layout)],
            immediate_size: 0,
        });
        let image_buf = [layout_of(std::mem::size_of::<ImageVertex>(), &IMAGE_ATTRS)];
        let image_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("images"),
            layout: Some(&image_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &image_shader,
                entry_point: Some("vs_image"),
                compilation_options: Default::default(),
                buffers: &image_buf.iter().cloned().map(Some).collect::<Vec<_>>(),
            },
            primitive: wgpu::PrimitiveState { topology: tri, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(LessEqual),
                stencil: Default::default(),
                // Pulled forward a little: a picture lying on a face shows, from whichever side it's seen.
                bias: wgpu::DepthBiasState { constant: -4, slope_scale: -1.0, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &image_shader,
                entry_point: Some("fs_image"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR_FORMAT, blend: alpha, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("image"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let blur = Blur::new(&device);
        let decals = crate::decal::Decals::new(&device, &globals_layout, mesh_buf[0].clone());
        let view_formats = adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::VIEW_FORMATS);
        let display_copy = (!view_formats).then(|| crate::display_copy::DisplayCopy::new(&device));
        let dof = crate::dof::supported(adapter).then(|| crate::dof::Dof::new(&device, &shader, &mesh_layout, mesh_buf[0].clone()));

        Self {
            device,
            queue,
            mesh_pipeline,
            mesh_cull_pipeline,
            xray_pipeline,
            layer_back_pipeline,
            layer_front_pipeline,
            through_pipeline,
            ghost_pipeline,
            depth_only_pipeline,
            fade_pipeline,
            line_pipeline,
            line_overlay_pipeline,
            dot_pipeline,
            fill_pipeline,
            fill_overlay_pipeline,
            shadow_pipelines,
            shadows: Stream::new("floor shadows"),
            floor_pipeline,
            floor_quad: Stream::new("lit studio floor"),
            cap_pipeline,
            caps: Stream::new("section caps"),
            image_pipeline,
            image_layout,
            sampler,
            images: HashMap::new(),
            globals,
            lights_buf,
            shadow_atlas,
            post,
            globals_bind,
            globals_layout,
            env,
            env_sampler,
            backdrop_pipeline,
            body_layout,
            bodies: HashMap::new(),
            edges: Stream::new("edges"),
            edge_overlays: Stream::new("edge overlays"),
            edges_key: None,
            body_lines: HashMap::new(),
            body_spans: Vec::new(),
            under: Stream::new("lines under edges"),
            under_overlays: Stream::new("overlays under edges"),
            lines: Stream::new("lines"),
            line_overlays: Stream::new("line overlays"),
            dots: Stream::new("dots"),
            fills: Stream::new("fills"),
            fill_overlays: Stream::new("fill overlays"),
            target: None,
            generation: 0,
            blur,
            decals,
            dof,
            display_copy,
            lods: Default::default(),
            detail: Detail::default(),
            poses: Vec::new(),
            show_lights: false,
            fast_preview: false,
            prepared: Detail::default(),
            coarse_edges: Stream::new("coarse edges"),
            coarse_edge_overlays: Stream::new("coarse edges on top"),
            coarse_key: None,
            coarse_lines: HashMap::new(),
            coarse_spans: HashMap::new(),
            drawn: Drawn::default(),
            glass_generation: 0,
        }
    }

    /// Creates its own device, for the CLI, MCP and thumbnails. OpenGL only gets a turn alone: merely loading it beside
    /// Vulkan crashes AMD's Windows driver, in native code that no error handling can catch.
    pub fn headless() -> Result<Self, RenderError> {
        Self::headless_on(wgpu::Backends::PRIMARY).or_else(|_| Self::headless_on(wgpu::Backends::GL))
    }

    fn headless_on(backends: wgpu::Backends) -> Result<Self, RenderError> {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = backends;
        let instance = wgpu::Instance::new(descriptor);
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: false,
            compatible_surface: None,
            ..Default::default()
        }))
        .map_err(|e| RenderError::NoAdapter(e.to_string()))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("shapecraft headless"),
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .map_err(|e| RenderError::Device(e.to_string()))?;
        Ok(Self::new(device, queue, &adapter))
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    fn ensure_target(&mut self, size: (u32, u32)) {
        let size = (size.0.clamp(1, 8192), size.1.clamp(1, 8192));
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let extent = wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 };
        let tex = |label, format, samples, usage, view_formats: &[wgpu::TextureFormat]| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent,
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats,
            })
        };
        let msaa = tex("viewport msaa", COLOR_FORMAT, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT, &[]);
        let depth = tex("viewport depth", DEPTH_FORMAT, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT, &[]);
        let resolve = tex(
            "viewport",
            COLOR_FORMAT,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            if self.display_copy.is_some() { &[] } else { &[DISPLAY_FORMAT] },
        );
        let display_view = if self.display_copy.is_some() {
            crate::display_copy::DisplayCopy::target(&self.device, "viewport display", extent)
        } else {
            resolve.create_view(&wgpu::TextureViewDescriptor { format: Some(DISPLAY_FORMAT), ..Default::default() })
        };
        self.target = Some(Target {
            size,
            msaa: msaa.create_view(&Default::default()),
            depth: depth.create_view(&Default::default()),
            resolve_view: resolve.create_view(&Default::default()),
            display_view,
            resolve,
        });
        self.generation += 1;
    }

    fn body_gpu(&mut self, id: usize, mesh: &Arc<Mesh>, face_colors: &[(u32, [f32; 3])], curved: bool) -> Option<&mut BodyGpu> {
        let paint_key = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            curved.hash(&mut h);
            for (face, c) in face_colors {
                (face, c.map(f32::to_bits)).hash(&mut h);
            }
            h.finish()
        };
        let stale = self.bodies.get(&id).is_none_or(|b| !Arc::ptr_eq(&b.mesh, mesh) || b.paint_key != paint_key);
        if stale {
            let gpu = self.upload_body(mesh, face_colors, paint_key, curved);
            self.bodies.insert(id, gpu);
        }
        let b = self.bodies.get_mut(&id)?;
        b.used = true;
        Some(b)
    }

    fn upload_body(&self, mesh: &Arc<Mesh>, face_colors: &[(u32, [f32; 3])], paint_key: u64, curved: bool) -> BodyGpu {
        let (verts, indices) = mesh_vertices(mesh, face_colors, curved);
        let count = indices.len() as u32;
        // Two bytes a corner where they are enough (a whole number of four bytes, as buffers want).
        let (format, indices) = if verts.len() <= 0xffff {
            let mut short: Vec<u16> = indices.iter().map(|i| *i as u16).collect();
            short.resize(short.len().next_multiple_of(2), 0);
            (wgpu::IndexFormat::Uint16, bytemuck::cast_slice(&short).to_vec())
        } else {
            (wgpu::IndexFormat::Uint32, bytemuck::cast_slice::<u32, u8>(&indices).to_vec())
        };
        let vertices = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("body vertices"),
            contents: bytemuck::cast_slice(&verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("body indices"),
            contents: &indices,
            usage: wgpu::BufferUsages::INDEX,
        });
        let uniform = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("body uniform"),
            size: std::mem::size_of::<BodyUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("body"),
            layout: &self.body_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        BodyGpu {
            mesh: mesh.clone(),
            paint_key,
            vertices,
            indices: index_buf,
            format,
            count,
            uniform,
            written: Vec::new(),
            bind,
            used: true,
            closed_outward: closed_outward(mesh),
        }
    }

    /// Draws the scene into the offscreen viewport texture.
    pub fn render(&mut self, scene: &SceneInput, camera: &Camera, size: (u32, u32)) -> Result<Frame<'_>, RenderError> {
        // Clip no nearer than the farthest body, however close the view has zoomed in (#186).
        let camera = &camera.reaching(scene.doc.bodies.iter().filter(|b| scene.doc.item_shown(b.id)).filter_map(|b| b.mesh.bounds()));
        self.ensure_target(size);
        let size = self.target.as_ref().map(|t| t.size).unwrap_or((1, 1));
        let px = DVec2::new(size.0 as f64, size.1 as f64);
        let c = scene.colors;

        // An orthographic view has no eye point: w = 0 makes `eye` the direction (times the distance) instead.
        let (eye, eye_w) =
            if camera.is_ortho() { ((camera.back() * camera.distance).as_vec3(), 0.0) } else { (camera.eye().as_vec3(), 1.0) };
        // Bodies are shaded from above and from the viewer's front right: the light turns with the camera (a face
        // turned to the viewer brightens, s20-055) while tops keep the body colour. Fitted to the reference's default
        // view (s20-030: walls 66 and 114 for the default grey). In Visualization the environment's sun only casts
        // the shadow: the reference's faces keep their tones as the sun turns, s13-021.
        let back = camera.back().as_vec3();
        let toward = glam::Vec2::new(back.x, back.y).try_normalize().unwrap_or(glam::Vec2::new(0.0, -1.0));
        let right = glam::Vec2::new(-toward.y, toward.x);
        let flat = right * 0.284 + toward * 0.508;
        let light = glam::Vec3::new(flat.x, flat.y, 1.0).normalize();
        let intensity = if scene.presentation { scene.doc.visual.light_intensity as f32 } else { 1.0 };
        let (section, on) = match scene.section {
            Some((o, n)) => {
                let n = n.normalize_or(glam::DVec3::Z);
                ([n.x as f32, n.y as f32, n.z as f32, n.dot(o) as f32], 1.0)
            }
            None => ([0.0; 4], 0.0),
        };
        // A custom environment: its maps made once per panorama, bound beside the globals.
        let panorama = scene.doc.visual.panorama().filter(|_| scene.presentation);
        if let Some(p) = panorama
            && self.env.key != Some((p.id.0, Arc::as_ptr(&p.pixels) as usize))
        {
            self.env = crate::envmap::EnvGpu::new(&self.device, &self.queue, p.id.0, &p.pixels);
            self.globals_bind = globals_bind(
                &self.device,
                &self.globals_layout,
                &self.globals,
                &self.env,
                &self.env_sampler,
                &self.lights_buf,
                &self.shadow_atlas,
            );
        }
        let (cam_r, cam_u) = camera.basis();
        let tan_y = (camera.fov_y.clamp(0.05, 3.0) / 2.0).tan() as f32;
        let aspect = (px.x / px.y.max(1.0)) as f32;
        // The backdrop's mip level: about one texel per pixel.
        let texel = std::f32::consts::TAU / self.env.log2_width.exp2().max(1.0);
        let pixel = 2.0 * tan_y / px.y.max(1.0) as f32;
        let backdrop_lod = (pixel / texel).log2().clamp(0.0, self.env.max_lod);
        let sun = if scene.presentation { (scene.doc.visual.light_dir() * scene.doc.visual.sunlight).as_vec3() } else { glam::Vec3::ZERO };
        let (sketch, sketch_look) = crate::scene::sketch_look(scene, camera);
        let globals = Globals {
            view_proj: camera.view_proj(px).to_cols_array_2d(),
            eye: [eye.x, eye.y, eye.z, eye_w],
            viewport: [px.x as f32, px.y as f32, 1.0 / px.x as f32, 1.0 / px.y as f32],
            light: [light.x, light.y, light.z, on],
            section,
            analysis: if scene.presentation { [0.0; 4] } else { scene.display.analysis() },
            visual: if scene.presentation {
                let bd = scene.backdrop.linear();
                [intensity, 0.2126 * bd[0] + 0.7152 * bd[1] + 0.0722 * bd[2], (scene.doc.visual.light_rotation as f32).to_radians(), 1.0]
            } else {
                [1.0, 0.0, 0.0, 0.0]
            },
            tone: if scene.presentation {
                let [r, g, b] = scene.doc.visual.light_tint();
                [r, g, b, scene.doc.visual.light_softness as f32]
            } else {
                [1.0, 1.0, 1.0, 0.0]
            },
            cam_right: [cam_r.x as f32, cam_r.y as f32, cam_r.z as f32, tan_y * aspect],
            cam_up: [cam_u.x as f32, cam_u.y as f32, cam_u.z as f32, tan_y],
            cam_back: [back.x, back.y, back.z, backdrop_lod],
            envp: [if panorama.is_some() { 1.0 } else { 0.0 }, self.env.log2_width, self.env.max_lod, crate::scene::dash_scale()],
            sketch,
            sketch_look,
            measure: [camera.world_per_pixel(f64::from(size.1)) as f32, sun.x, sun.y, sun.z],
        };
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));

        for b in self.bodies.values_mut() {
            b.used = false;
        }
        // Coarser copies (#25). Surface analysis colours follow the mesh itself, so it always shows the full one.
        let analysed = matches!(scene.display, DisplayMode::Zebra { .. } | DisplayMode::Curvature { .. });
        let within = self.detail.within_px.filter(|_| self.detail.prepare && !analysed);
        if self.detail.prepare {
            self.lods.begin();
        } else if self.detail != self.prepared {
            self.lods.forget();
            self.coarse_lines.clear();
            self.coarse_spans.clear();
            self.coarse_key = None;
        }
        self.prepared = self.detail;
        // The copy each body shows this frame (0 = the full mesh), those off screen left out.
        let mut level_of: HashMap<shapecraft_doc::ItemId, usize> = HashMap::new();
        let mut copies: Vec<(&shapecraft_doc::Body, Arc<[crate::lod::Level]>)> = Vec::new();
        self.drawn = Drawn::default();
        let sketching = scene.active_sketch.is_some() && !scene.presentation && scene.display.solid();
        let view_proj = camera.view_proj(px);
        let mut draws = Vec::new();
        let mut ghost_draws = Vec::new();
        let mut see_draws = Vec::new();
        let mut through_draws = Vec::new();
        let mut layer_draws: Vec<(f64, usize)> = Vec::new();
        let eye = camera.eye();
        let chosen = crate::scene::Chosen::of(scene.selection);
        let curved = matches!(scene.display, crate::scene::DisplayMode::Curvature { .. }) && !scene.presentation;
        let mut scene_lo = glam::DVec3::splat(f64::INFINITY);
        let mut scene_hi = glam::DVec3::splat(f64::NEG_INFINITY);
        let mut any_bounds = false;
        let poses_snapshot = self.poses.clone();
        for body in scene.doc.bodies.iter().filter(|b| scene.doc.item_shown(b.id)) {
            let pose = poses_snapshot.iter().find(|(id, ..)| *id == body.id).copied();
            let (model, opacity_mul, anim_vis) = match pose {
                Some((_, m, op, vis)) => (m, op, vis),
                None => (glam::Mat4::IDENTITY, 1.0, true),
            };
            if !anim_vis || opacity_mul <= 0.005 {
                continue;
            }
            let mut key = body.id.0 as usize * KEYS;
            // A body with no triangles (an import can arrive with one) has nothing to draw, and slicing its empty
            // vertex and index buffers panics: skip it before anything is uploaded or queued (#39).
            if body.mesh.indices.is_empty() {
                // It may have edges.
                level_of.insert(body.id, 0);
                continue;
            }
            let mut color = c.body.linear();
            let mut material = [0.0, 0.0, 0.0, if scene.presentation { 1.0 } else { 0.0 }];
            let mut wash = [0.0; 4];
            if let Some(a) = &body.appearance {
                let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
                color = [lin(a.color[0]), lin(a.color[1]), lin(a.color[2]), (a.opacity * opacity_mul).clamp(0.02, 1.0)];
                material = [a.metal, a.gloss, a.ior.max(1.0), material[3]];
                wash[3] = a.emission;
                // Glass lets the view through only in the Visualize look.
                if scene.presentation {
                    wash[2] = a.transmission;
                    color[3] *= 1.0 - 0.92 * a.transmission;
                }
            } else if opacity_mul < 0.999 {
                color[3] = opacity_mul.clamp(0.02, 1.0);
            }
            let ghost = scene.ghosts.iter().find(|(id, _)| *id == body.id).map(|(_, g)| g.linear());
            if let Some((_, t)) = scene.tints.iter().find(|(id, _)| *id == body.id) {
                color = t.linear();
            }
            // A selected body is solid cyan. A tint with alpha (a face growing out under Extrude) is see-through, only
            // its nearest surface, at its own alpha.
            let tinted_through = color[3] < 0.999;
            // The Visualize look keeps a picked body in its own look (outlined instead, see scene::edges_of).
            let tinted_pick = chosen.whole(body) && !scene.presentation;
            let see_through = ghost.is_none() && !sketching && scene.display.solid() && tinted_through;
            if let Some(g) = ghost {
                color = [g[0], g[1], g[2], 0.3];
            } else if see_through {
                color[3] = color[3].min(0.85);
            } else if scene.display == DisplayMode::XRay {
                color[3] = c.xray.clamp(0.02, 0.95);
            } else if sketching {
                // Solid; the shader dims what's off the sketch plane.
                color[3] = 1.0;
            }
            let mut uni = BodyUniform {
                color,
                sel_color: c.selected.linear(),
                hover_color: c.hover.linear(),
                material,
                flags: [0; 4],
                sel: [0; MAX_SELECTED_FACES],
                wash,
                model: model.to_cols_array_2d(),
            };
            let mut n = 0usize;
            for p in scene.selection {
                match *p {
                    Pick::Body { body: b } if b == body.id && !scene.presentation => uni.flags[0] = 1,
                    Pick::Face { body: b, face } if b == body.id && n < MAX_SELECTED_FACES => {
                        uni.sel[n] = face;
                        n += 1;
                    }
                    _ => {}
                }
            }
            // The Visualize look outlines picked faces instead of filling them.
            uni.flags[2] = if scene.presentation { 0 } else { n as u32 };
            if let Some(Pick::Face { body: b, face }) = scene.hover
                && b == body.id
            {
                uni.flags[1] = face + 1;
            }
            if scene.hover == Some(Pick::Body { body: body.id }) {
                uni.flags[3] = 1;
            }
            if self.body_gpu(key, &body.mesh, &body.face_colors, curved).is_none() {
                continue;
            }
            let copies_of = if self.detail.prepare { Some(self.lods.of(&body.mesh)) } else { None };
            let levels: &[crate::lod::Level] = copies_of.as_deref().unwrap_or_default();
            // Copies already on the graphics card stay there for the next time the view moves.
            for (i, l) in levels.iter().enumerate() {
                if let Some(b) = self.bodies.get_mut(&(key + i + 1))
                    && Arc::ptr_eq(&b.mesh, &l.mesh)
                {
                    b.used = true;
                }
            }
            let bounds = body.mesh.bounds().map(|(lo, hi)| transform_bounds(model, lo, hi));
            if let Some((lo, hi)) = bounds {
                scene_lo = scene_lo.min(glam::DVec3::from(lo.map(f64::from)));
                scene_hi = scene_hi.max(glam::DVec3::from(hi.map(f64::from)));
                any_bounds = true;
            }
            if bounds.is_some_and(|b| off_screen(&view_proj, b)) {
                continue;
            }
            let level = match (within, bounds) {
                (Some(px_error), Some(bounds)) => {
                    let pixel = pixel_at(camera, bounds, px.y);
                    levels.iter().take(KEYS - 1).rposition(|l| l.error <= f64::from(px_error) * pixel).map_or(0, |i| i + 1)
                }
                _ => 0,
            };
            level_of.insert(body.id, level);
            let mesh = level.checked_sub(1).and_then(|i| levels.get(i)).map_or(&body.mesh, |l| &l.mesh).clone();
            key += level;
            if within.is_some() && !levels.is_empty() {
                copies.extend(copies_of.clone().map(|l| (body, l)));
            }
            self.drawn.triangles += mesh.indices.len() / 3;
            self.drawn.coarse += usize::from(level > 0);
            let Some(gpu) = self.body_gpu(key, &mesh, &body.face_colors, curved) else { continue };
            let bytes = bytemuck::bytes_of(&uni);
            if gpu.written != bytes {
                gpu.written = bytes.to_vec();
                let uniform = gpu.uniform.clone();
                self.queue.write_buffer(&uniform, 0, bytes);
            }
            // Picked faces and a body hovered in the Items list also show where other faces hide them. A whole picked
            // body doesn't: it reads as one solid tinted body, its own back and inner faces staying hidden.
            if ghost.is_none() && !sketching && !scene.presentation && scene.display.solid() && (n > 0 || uni.flags[3] == 1) {
                through_draws.push(key);
            }
            // Its own opacity (not a pick or a tool's tint): layered, farthest body first.
            let own_opacity = !tinted_pick
                && scene.tints.iter().all(|(id, _)| *id != body.id)
                && (opacity_mul < 0.999
                    || body.appearance.as_ref().is_some_and(|a| a.opacity < 0.999 || scene.presentation && a.transmission > 0.0));
            if ghost.is_none() && see_through && own_opacity {
                let far = bounds.map_or(0.0, |(lo, hi)| {
                    let mid = glam::DVec3::new(f64::from(lo[0] + hi[0]), f64::from(lo[1] + hi[1]), f64::from(lo[2] + hi[2])) / 2.0;
                    (mid - eye).length()
                });
                layer_draws.push((far, key));
            } else if ghost.is_some() {
                ghost_draws.push(key);
            } else if see_through {
                see_draws.push(key);
            } else {
                draws.push(key);
            }
        }
        self.bodies.retain(|_, b| b.used);
        let image_draws = self.prepare_images(scene);
        // Decals show on shaded bodies (View ▸ Show Decals), not while sketching.
        let decal_draws: Vec<(u64, usize)> = if scene.display.solid() && !sketching && scene.show_decals {
            self.decals
                .prepare(&self.device, &self.queue, scene.doc, &poses_snapshot)
                .into_iter()
                .map(|(d, b)| (d, b as usize * KEYS + level_of.get(&shapecraft_doc::ItemId(b)).copied().unwrap_or(0)))
                .filter(|(d, b)| {
                    let material = d & crate::decal::MATERIAL != 0;
                    draws.contains(b) || (!material && see_draws.contains(b)) || (material && layer_draws.iter().any(|(_, k)| k == b))
                })
                .collect()
        } else {
            Vec::new()
        };

        let key = edges_key(scene);
        if self.edges_key != Some(key) {
            self.edges_key = Some(key);
            // Body by body: most keep the edges they had (only what's picked or under the pointer changes them).
            let chosen = Chosen::of(scene.selection);
            let mut kept = std::mem::take(&mut self.body_lines);
            let mut spans = Vec::with_capacity(self.body_spans.len());
            let mut remade = Vec::new();
            let mut segments = Vec::new();
            for body in scene.doc.bodies.iter().filter(|b| scene.doc.item_shown(b.id)) {
                let key = edges_of_key(scene, body, &body.mesh, &chosen);
                let made = match kept.remove(&body.id) {
                    Some(made) if made.key == key => made,
                    _ => {
                        remade.push(spans.len());
                        BodyLines::of(key, scene, body, &body.mesh, &chosen, &mut segments)
                    }
                };
                spans.push((body.id, made.drawn.len(), made.on_top.len()));
                self.body_lines.insert(body.id, made);
            }
            // With every body where it was and as long as it was, only the remade ones go to the graphics card: the
            // whole of a big model's edges is hundreds of megabytes to send again for one face under the pointer.
            for on_top in [false, true] {
                let len = |span: &BodySpan| if on_top { span.2 } else { span.1 };
                let stream = if on_top { &mut self.edge_overlays } else { &mut self.edges };
                let same =
                    spans.len() == self.body_spans.len() && spans.iter().zip(&self.body_spans).all(|(a, b)| a.0 == b.0 && len(a) == len(b));
                if same {
                    let mut at = 0;
                    let mut next = remade.iter().copied().peekable();
                    for (i, span) in spans.iter().enumerate() {
                        if next.peek() == Some(&i) {
                            next.next();
                            if let Some(made) = self.body_lines.get(&span.0) {
                                stream.patch(&self.queue, at, if on_top { &made.on_top } else { &made.drawn });
                            }
                        }
                        at += len(span);
                    }
                } else {
                    let mut all: Vec<Line> = Vec::new();
                    for span in &spans {
                        if let Some(made) = self.body_lines.get(&span.0) {
                            all.extend_from_slice(if on_top { &made.on_top } else { &made.drawn });
                        }
                    }
                    stream.upload(&self.device, &self.queue, &all);
                }
            }
            self.body_spans = spans;
        }
        if !copies.is_empty() {
            self.coarse_edges_for(scene, key, &copies);
        }
        // Which stretches of the edges to draw: all of them, or each body's own where copies are shown.
        let coarse = self.drawn.coarse > 0;
        let edge_parts = coarse.then(|| self.edge_parts(&level_of));
        self.drawn.segments = match &edge_parts {
            Some(p) => p.iter().flatten().flatten().map(std::iter::ExactSizeIterator::len).sum(),
            None => (self.edges.len + self.edge_overlays.len) as usize,
        };
        let built = build_with(scene, camera, px, &poses_snapshot, self.show_lights);
        self.upload(&built);

        let scene_bounds = any_bounds.then_some((scene_lo, scene_hi));
        let (lights_u, shadow_tiles) = crate::shadow::pack_lights(scene.presentation && !self.fast_preview, scene.doc, scene_bounds);
        self.queue.write_buffer(&self.lights_buf, 0, bytemuck::bytes_of(&lights_u));
        let shadow_passes = self.shadow_atlas.write_passes(&self.queue, &shadow_tiles, section, on);

        // Upload the lit studio floor receiver quad when placeable scene lights & ground plane are active.
        let mut has_lit_floor = false;
        if scene.presentation
            && !self.fast_preview
            && lights_u.meta[0] > 0.5
            && scene.doc.visual.ground != shapecraft_doc::Ground::Off
            && let Some(fz) = crate::scene::floor(scene, &poses_snapshot).filter(|z| crate::scene::above(camera, *z))
        {
            let (cx, cy, rad) = match scene_bounds {
                Some((lo, hi)) => {
                    (((lo.x + hi.x) * 0.5) as f32, ((lo.y + hi.y) * 0.5) as f32, ((hi - lo).length() * 3.5).max(160.0) as f32)
                }
                None => (0.0, 0.0, 200.0),
            };
            let z = fz as f32 - rad * 1e-4;
            let refl = 0.28f32;
            let col = [cx, cy, rad, refl];
            let q = [
                FillVertex { pos: [cx - rad, cy - rad, z], color: col },
                FillVertex { pos: [cx + rad, cy - rad, z], color: col },
                FillVertex { pos: [cx + rad, cy + rad, z], color: col },
                FillVertex { pos: [cx - rad, cy - rad, z], color: col },
                FillVertex { pos: [cx + rad, cy + rad, z], color: col },
                FillVertex { pos: [cx - rad, cy + rad, z], color: col },
            ];
            self.floor_quad.upload(&self.device, &self.queue, &q);
            has_lit_floor = true;
        }

        // Depth of field and/or Volumetric Fog + Bloom: draw sharp color + world distances first.
        let v = &scene.doc.visual;
        let need_post = !self.fast_preview
            && scene.presentation
            && scene.display.solid()
            && self.dof.is_some()
            && ((v.fog.enabled && v.fog.density > 1e-4) || v.bloom > 1e-4);
        let focus = v.focus.filter(|_| !self.fast_preview && scene.presentation && scene.display.solid() && self.dof.is_some());
        let offscreen = focus.is_some() || need_post;
        if offscreen && let Some(dof) = &mut self.dof {
            dof.ensure(&self.device, size);
        }
        if need_post {
            self.post.ensure(&self.device, size);
        }
        let sharp = offscreen.then(|| self.dof.as_ref().and_then(crate::dof::Dof::current)).flatten();
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("viewport") });

        // Render active tiles of the 2x2 shadow atlas (Sun + up to 3 Spot/Panel lights).
        if !shadow_passes.is_empty() && !draws.is_empty() {
            let mut spass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow atlas"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_atlas.view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            spass.set_pipeline(&self.shadow_atlas.pipeline);
            for (tile, tx, ty) in &shadow_passes {
                spass.set_viewport(*tx as f32, *ty as f32, crate::shadow::TILE_SIZE as f32, crate::shadow::TILE_SIZE as f32, 0.0, 1.0);
                spass.set_scissor_rect(*tx, *ty, crate::shadow::TILE_SIZE, crate::shadow::TILE_SIZE);
                spass.set_bind_group(0, self.shadow_atlas.bind(*tile), &[]);
                for key in &draws {
                    if let Some(b) = self.bodies.get(key) {
                        spass.set_bind_group(1, &b.bind, &[]);
                        spass.set_vertex_buffer(0, b.vertices.slice(..));
                        spass.set_index_buffer(b.indices.slice(..), b.format);
                        spass.draw_indexed(0..b.count, 0, 0..1);
                    }
                }
            }
        }
        if let Some(t) = &self.target {
            let bg = if scene.presentation { scene.backdrop.linear() } else { c.background.linear() };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewport"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.msaa,
                    depth_slice: None,
                    resolve_target: Some(sharp.map_or(&t.resolve_view, |d| &d.sharp)),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: bg[0] as f64, g: bg[1] as f64, b: bg[2] as f64, a: 1.0 }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.globals_bind, &[]);
            if panorama.is_some() {
                pass.set_pipeline(&self.backdrop_pipeline);
                pass.draw(0..3, 0..1);
            }
            if has_lit_floor && let Some(slice) = self.floor_quad.slice() {
                pass.set_pipeline(&self.floor_pipeline);
                pass.set_vertex_buffer(0, slice);
                pass.draw(0..self.floor_quad.len, 0..1);
            }
            let mesh_pipeline = match scene.display {
                DisplayMode::Shaded
                | DisplayMode::Zebra { .. }
                | DisplayMode::Curvature { .. }
                | DisplayMode::Visualized
                | DisplayMode::Print { .. } => Some(&self.mesh_pipeline),
                DisplayMode::XRay => Some(&self.xray_pipeline),
                DisplayMode::Wireframe => None,
            };
            let mesh_passes: Vec<&wgpu::RenderPipeline> = match mesh_pipeline {
                Some(mp) => vec![mp],
                None => Vec::new(),
            };
            // Shaded closed bodies skip their back faces, unless a section opens them up (#24).
            let cull = scene.section.is_none();
            for mp in mesh_passes {
                let culling = cull && std::ptr::eq(mp, &self.mesh_pipeline);
                for (pipeline, closed) in [(mp, false), (&self.mesh_cull_pipeline, true)] {
                    if closed && !culling {
                        continue;
                    }
                    pass.set_pipeline(pipeline);
                    for key in &draws {
                        if let Some(b) = self.bodies.get(key)
                            && (!culling || b.closed_outward == closed)
                        {
                            pass.set_bind_group(1, &b.bind, &[]);
                            pass.set_vertex_buffer(0, b.vertices.slice(..));
                            pass.set_index_buffer(b.indices.slice(..), b.format);
                            pass.draw_indexed(0..b.count, 0, 0..1);
                        }
                    }
                }
            }
            // What's picked but hidden, faintly over the solid bodies that hide it (before the see-through
            // selected bodies write their depth, so those only hide it where they're not themselves picked).
            if !through_draws.is_empty() {
                pass.set_pipeline(&self.through_pipeline);
                for key in &through_draws {
                    if let Some(b) = self.bodies.get(key) {
                        pass.set_bind_group(1, &b.bind, &[]);
                        pass.set_vertex_buffer(0, b.vertices.slice(..));
                        pass.set_index_buffer(b.indices.slice(..), b.format);
                        pass.draw_indexed(0..b.count, 0, 0..1);
                    }
                }
            }
            // Selected bodies: only their nearest surface, a little see-through (depth first, then blended).
            for mp in [&self.depth_only_pipeline, &self.fade_pipeline] {
                pass.set_pipeline(mp);
                for key in &see_draws {
                    if let Some(b) = self.bodies.get(key) {
                        pass.set_bind_group(1, &b.bind, &[]);
                        pass.set_vertex_buffer(0, b.vertices.slice(..));
                        pass.set_index_buffer(b.indices.slice(..), b.format);
                        pass.draw_indexed(0..b.count, 0, 0..1);
                    }
                }
            }
            let in_layers = |key: &usize| layer_draws.iter().any(|(_, k)| k == key);
            if !decal_draws.is_empty() {
                pass.set_pipeline(&self.decals.pipeline);
                for (decal, key) in decal_draws.iter().filter(|(_, k)| !in_layers(k)) {
                    if let (Some(b), Some(bind)) = (self.bodies.get(key), self.decals.bind(*decal)) {
                        pass.set_bind_group(1, bind, &[]);
                        pass.set_vertex_buffer(0, b.vertices.slice(..));
                        pass.set_index_buffer(b.indices.slice(..), b.format);
                        pass.draw_indexed(0..b.count, 0, 0..1);
                    }
                }
            }
            // See-through bodies after the solid ones, so those show behind them.
            if !ghost_draws.is_empty() && scene.display != DisplayMode::Wireframe {
                pass.set_pipeline(&self.ghost_pipeline);
                for key in &ghost_draws {
                    if let Some(b) = self.bodies.get(key) {
                        pass.set_bind_group(1, &b.bind, &[]);
                        pass.set_vertex_buffer(0, b.vertices.slice(..));
                        pass.set_index_buffer(b.indices.slice(..), b.format);
                        pass.draw_indexed(0..b.count, 0, 0..1);
                    }
                }
            }
            if !image_draws.is_empty() {
                pass.set_pipeline(&self.image_pipeline);
                for id in &image_draws {
                    if let Some(img) = self.images.get(id) {
                        pass.set_bind_group(1, &img.bind, &[]);
                        pass.set_vertex_buffer(0, img.vertices.slice(..));
                        pass.draw(0..6, 0..1);
                    }
                }
            }
            layer_draws.sort_by(|a, b| b.0.total_cmp(&a.0));
            // Bodies with their own opacity, farthest first: each one's far side, then its near side. Modeling
            // draws them before the edges (which stay crisp on top); the Visualize look after the floor's shadows
            // (fills), which lie under them there.
            macro_rules! layers {
                () => {
                    for (_, key) in &layer_draws {
                        let Some(b) = self.bodies.get(key) else { continue };
                        // One made of a picture shows that instead of a plain colour.
                        let picture = decal_draws.iter().find(|(_, k)| k == key).and_then(|(d, _)| self.decals.bind(*d));
                        if let Some(bind) = picture {
                            pass.set_bind_group(1, bind, &[]);
                            pass.set_vertex_buffer(0, b.vertices.slice(..));
                            pass.set_index_buffer(b.indices.slice(..), b.format);
                            for pl in &self.decals.layers {
                                pass.set_pipeline(pl);
                                pass.draw_indexed(0..b.count, 0, 0..1);
                            }
                            continue;
                        }
                        let passes: &[&wgpu::RenderPipeline] = if b.closed_outward && scene.section.is_none() {
                            &[&self.layer_back_pipeline, &self.layer_front_pipeline]
                        } else {
                            &[&self.xray_pipeline]
                        };
                        for pl in passes {
                            pass.set_pipeline(pl);
                            pass.set_bind_group(1, &b.bind, &[]);
                            pass.set_vertex_buffer(0, b.vertices.slice(..));
                            pass.set_index_buffer(b.indices.slice(..), b.format);
                            pass.draw_indexed(0..b.count, 0, 0..1);
                        }
                    }
                };
            }
            if !scene.presentation {
                layers!();
            }
            let streams: [(&wgpu::RenderPipeline, &Stream); 10] = [
                (&self.cap_pipeline, &self.caps),
                (&self.line_pipeline, &self.under),
                // What shows of edges through the faces in front lies under the edges that are in view.
                (&self.line_overlay_pipeline, &self.edge_overlays),
                (&self.line_pipeline, &self.edges),
                (&self.line_pipeline, &self.lines),
                (&self.fill_pipeline, &self.fills),
                (&self.fill_overlay_pipeline, &self.fill_overlays),
                (&self.line_overlay_pipeline, &self.under_overlays),
                (&self.line_overlay_pipeline, &self.line_overlays),
                (&self.dot_pipeline, &self.dots),
            ];
            for (pipeline, stream) in streams {
                if std::ptr::eq(stream, &self.fills)
                    && let Some(slice) = self.shadows.slice()
                {
                    pass.set_vertex_buffer(0, slice);
                    for pipeline in &self.shadow_pipelines {
                        pass.set_pipeline(pipeline);
                        pass.draw(0..self.shadows.len, 0..1);
                    }
                }
                if let Some([full, copied]) = &edge_parts
                    && let Some((which, coarse)) = if std::ptr::eq(stream, &self.edges) {
                        Some((0, &self.coarse_edges))
                    } else if std::ptr::eq(stream, &self.edge_overlays) {
                        Some((1, &self.coarse_edge_overlays))
                    } else {
                        None
                    }
                {
                    for (stream, parts) in [(stream, &full[which]), (coarse, &copied[which])] {
                        if !parts.is_empty() {
                            pass.set_pipeline(pipeline);
                        }
                        for part in parts {
                            stream.draw_lines(&mut pass, part.clone());
                        }
                    }
                    continue;
                }
                if let Some(slice) = stream.slice() {
                    pass.set_pipeline(pipeline);
                    if std::ptr::eq(pipeline, &self.line_pipeline) || std::ptr::eq(pipeline, &self.line_overlay_pipeline) {
                        stream.draw_lines(&mut pass, 0..stream.len);
                    } else {
                        pass.set_vertex_buffer(0, slice);
                        pass.draw(0..stream.len, 0..1);
                    }
                }
                if scene.presentation && std::ptr::eq(stream, &self.fills) {
                    layers!();
                }
            }
        }
        // Each body pixel's distance from the eye, for depth of field.
        if let Some(d) = sharp {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("distances"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &d.distance,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &d.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.globals_bind, &[]);
            if let Some(dof) = &self.dof {
                pass.set_pipeline(&dof.depth_pipeline);
            }
            for key in draws.iter().chain(&see_draws) {
                if let Some(b) = self.bodies.get(key) {
                    pass.set_bind_group(1, &b.bind, &[]);
                    pass.set_vertex_buffer(0, b.vertices.slice(..));
                    pass.set_index_buffer(b.indices.slice(..), b.format);
                    pass.draw_indexed(0..b.count, 0, 0..1);
                }
            }
        }
        // Post-process (Volumetric Fog + Bloom) and/or Depth of Field compositing into `t.resolve_view`.
        let post_out = if need_post && let (Some(d), Some(t)) = (sharp, self.target.as_ref()) {
            let direct_dest = if focus.is_none() { Some(&t.resolve_view) } else { None };
            self.post.run(
                &self.device,
                &self.queue,
                &mut encoder,
                &self.globals_bind,
                &d.sharp,
                &d.distance,
                direct_dest,
                camera,
                v,
                scene_bounds,
            );
            if focus.is_some() { self.post.out_view() } else { None }
        } else {
            None
        };
        if let (Some(f), Some(t), Some(dof)) = (focus, self.target.as_ref(), self.dof.as_ref()) {
            // Distances as fs_depth measures them; differences count against the focus distance (the camera's in an
            // orthographic view). A wider aperture (smaller ƒ) and more Blur Intensity blur more.
            let (fd, against) = if camera.is_ortho() {
                (100000.0 - f.dot(camera.back()), camera.distance)
            } else {
                ((f - camera.eye()).length(), (f - camera.eye()).length())
            };
            // Moving in or out to keep the size with another field of view leaves the blur as it was.
            let against = against * (camera.fov_y / 2.0).tan() / 15f64.to_radians().tan();
            let widest = (f64::from(t.size.1) * 0.03).clamp(12.0, 80.0);
            let strength = v.blur * 10.0 / v.aperture.max(0.1);
            dof.composite(
                &self.device,
                &self.queue,
                &mut encoder,
                post_out,
                &t.resolve_view,
                [fd as f32, against as f32, strength as f32, widest as f32],
            );
        }
        if let Some(t) = self.target.as_ref()
            && self.blur.run(&self.device, &mut encoder, self.display_copy.is_some(), &t.resolve_view, t.size)
        {
            self.glass_generation += 1;
        }
        if let Some(copy) = &self.display_copy {
            if let Some(t) = &self.target {
                copy.run(&self.device, &mut encoder, &t.resolve_view, &t.display_view);
            }
            if let (Some(from), Some((to, _))) = (self.blur.view(), self.blur.display()) {
                copy.run(&self.device, &mut encoder, from, to);
            }
        }
        self.queue.submit([encoder.finish()]);

        let t = self.target.as_ref().ok_or(RenderError::NoFrame)?;
        Ok(Frame {
            view: &t.display_view,
            size: t.size,
            generation: self.generation,
            glass: self.blur.display(),
            glass_generation: self.glass_generation,
        })
    }

    /// What the last frame drew of the bodies.
    pub fn drawn(&self) -> Drawn {
        self.drawn
    }

    /// Coarser copies are still being made.
    pub fn preparing(&self) -> bool {
        self.lods.busy()
    }

    /// The copies' edges, made again when what they depend on changes (or more copies arrived).
    fn coarse_edges_for(&mut self, scene: &SceneInput, key: u64, copies: &[(&shapecraft_doc::Body, Arc<[crate::lod::Level]>)]) {
        // Bodies come on screen as the view turns, so what's there counts too.
        let known = copies.iter().all(|(b, l)| (1..=l.len().min(KEYS - 1)).all(|i| self.coarse_spans.contains_key(&(b.id, i))));
        if known && self.coarse_key == Some((key, self.lods.arrived)) {
            return;
        }
        self.coarse_key = Some((key, self.lods.arrived));
        let chosen = Chosen::of(scene.selection);
        // Bodies out of sight for now keep theirs, unless they're gone.
        self.coarse_lines.retain(|(id, _), _| scene.doc.body(*id).is_some());
        let mut segments = Vec::new();
        for (body, levels) in copies {
            for (i, l) in levels.iter().enumerate().take(KEYS - 1) {
                let key = edges_of_key(scene, body, &l.mesh, &chosen);
                if self.coarse_lines.get(&(body.id, i + 1)).is_none_or(|made| made.key != key) {
                    let made = BodyLines::of(key, scene, body, &l.mesh, &chosen, &mut segments);
                    self.coarse_lines.insert((body.id, i + 1), made);
                }
            }
        }
        let mut all: [Vec<Line>; 2] = Default::default();
        self.coarse_spans.clear();
        for (id, made) in &self.coarse_lines {
            let mut spans = [0..0, 0..0];
            for ((all, lines), span) in all.iter_mut().zip([&made.drawn, &made.on_top]).zip(&mut spans) {
                let from = all.len() as u32;
                all.extend_from_slice(lines);
                *span = from..all.len() as u32;
            }
            self.coarse_spans.insert(*id, spans);
        }
        self.coarse_edges.upload(&self.device, &self.queue, &all[0]);
        self.coarse_edge_overlays.upload(&self.device, &self.queue, &all[1]);
    }

    /// The stretches of the full and of the copies' edges to draw, each as (tested against depth, on top).
    fn edge_parts(&self, level_of: &HashMap<shapecraft_doc::ItemId, usize>) -> [[Vec<std::ops::Range<u32>>; 2]; 2] {
        let mut out: [[Vec<std::ops::Range<u32>>; 2]; 2] = Default::default();
        let mut add = |from: usize, which: usize, part: std::ops::Range<u32>| {
            let parts = &mut out[from][which];
            match parts.last_mut() {
                Some(last) if last.end == part.start => last.end = part.end,
                _ if part.is_empty() => {}
                _ => parts.push(part),
            }
        };
        let mut at = [0u32; 2];
        for (id, drawn, on_top) in &self.body_spans {
            let full = [at[0]..at[0] + *drawn as u32, at[1]..at[1] + *on_top as u32];
            at = [full[0].end, full[1].end];
            let copy = match level_of.get(id) {
                // Out of sight.
                None => continue,
                Some(0) => None,
                Some(level) => self.coarse_spans.get(&(*id, *level)),
            };
            let (from, spans) = copy.map_or((0, &full), |c| (1, c));
            for (which, span) in spans.iter().enumerate() {
                add(from, which, span.clone());
            }
        }
        out
    }

    /// Keeps a texture per visible picture (made when the picture is new) and writes its corners and opacity.
    /// Returns the pictures to draw.
    fn prepare_images(&mut self, scene: &SceneInput) -> Vec<u64> {
        for img in self.images.values_mut() {
            img.used = false;
        }
        let mut draws = Vec::new();
        for im in scene.doc.images.iter().filter(|i| scene.doc.item_shown(i.id)) {
            let (w, h, ref px) = *im.pixels;
            if w == 0 || h == 0 || px.len() != (w * h * 4) as usize {
                continue;
            }
            let fresh = self.images.get(&im.id.0).is_none_or(|g| !Arc::ptr_eq(&g.pixels, &im.pixels));
            if fresh {
                let texture = self.device.create_texture_with_data(
                    &self.queue,
                    &wgpu::TextureDescriptor {
                        label: Some("image"),
                        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rgba8UnormSrgb,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    },
                    wgpu::util::TextureDataOrder::LayerMajor,
                    px,
                );
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                let params = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("image params"),
                    size: 16,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let vertices = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("image quad"),
                    size: (std::mem::size_of::<ImageVertex>() * 6) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("image"),
                    layout: &self.image_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                        wgpu::BindGroupEntry { binding: 2, resource: params.as_entire_binding() },
                    ],
                });
                self.images.insert(im.id.0, ImageGpu { pixels: im.pixels.clone(), vertices, params, bind, used: true });
            }
            let Some(gpu) = self.images.get_mut(&im.id.0) else { continue };
            gpu.used = true;
            let c = im.corners().map(|p| p.as_vec3().to_array());
            // Picture rows run top down; the plane's y runs up.
            let quad =
                [(c[0], [0.0, 1.0]), (c[1], [1.0, 1.0]), (c[2], [1.0, 0.0]), (c[0], [0.0, 1.0]), (c[2], [1.0, 0.0]), (c[3], [0.0, 0.0])];
            let verts: Vec<ImageVertex> = quad.iter().map(|(p, uv)| ImageVertex { pos: *p, uv: *uv }).collect();
            self.queue.write_buffer(&gpu.vertices, 0, bytemuck::cast_slice(&verts));
            self.queue.write_buffer(
                &gpu.params,
                0,
                bytemuck::cast_slice(&[
                    im.opacity,
                    if scene.selection.contains(&Pick::Image { image: im.id }) { 1.0 } else { 0.0 },
                    if scene.hover == Some(Pick::Image { image: im.id }) { 1.0 } else { 0.0 },
                    0.0,
                ]),
            );
            draws.push(im.id.0);
        }
        self.images.retain(|_, g| g.used);
        draws
    }

    fn upload(&mut self, built: &Built) {
        let (under, rest) = built.segments.split_at(built.under_edges.min(built.segments.len()));
        let (under, under_overlays) = lines_of(under, None);
        let (lines, line_overlays) = lines_of(rest, None);
        self.under.upload(&self.device, &self.queue, &under);
        self.under_overlays.upload(&self.device, &self.queue, &under_overlays);
        let mut dots = Vec::new();
        let scale = crate::scene::line_scale() * crate::scene::dot_scale() * crate::scene::pixel_scale();
        for d in &built.dots {
            let center = d.p.as_vec3().to_array();
            let color = d.color.linear();
            // A dot that lies on the sketch's plane has a negative size.
            let (size, ring) = (if d.flat { -d.size } else { d.size } * scale, d.ring * scale);
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                dots.push(DotVertex { center, color, params: [x, y, size, ring] });
            }
        }
        let mut fills = Vec::new();
        let mut fill_overlays = Vec::new();
        for (tri, col, overlay) in &built.fills {
            let color = col.linear();
            let dst = if *overlay { &mut fill_overlays } else { &mut fills };
            for p in tri {
                dst.push(FillVertex { pos: p.as_vec3().to_array(), color });
            }
        }
        self.lines.upload(&self.device, &self.queue, &lines);
        self.line_overlays.upload(&self.device, &self.queue, &line_overlays);
        self.dots.upload(&self.device, &self.queue, &dots);
        let mut caps = Vec::with_capacity(built.caps.len() * 3);
        for (tri, col) in &built.caps {
            let color = col.linear();
            caps.extend(tri.iter().map(|p| FillVertex { pos: p.as_vec3().to_array(), color }));
        }
        self.caps.upload(&self.device, &self.queue, &caps);
        self.fills.upload(&self.device, &self.queue, &fills);
        let color = [0.0, 0.0, 0.0, built.shade];
        let shadows: Vec<FillVertex> = built.shadows.iter().flatten().map(|p| FillVertex { pos: p.as_vec3().to_array(), color }).collect();
        self.shadows.upload(&self.device, &self.queue, &shadows);
        self.fill_overlays.upload(&self.device, &self.queue, &fill_overlays);
    }

    /// Reads the last rendered frame back as tightly packed RGBA8 (sRGB) pixels.
    pub fn read_pixels(&self) -> Result<(u32, u32, Vec<u8>), RenderError> {
        let t = self.target.as_ref().ok_or(RenderError::NoFrame)?;
        self.read_texture(&t.resolve, t.size)
    }

    /// Reads the blurred glass copy of the last frame (RGBA8, sRGB).
    pub fn read_glass(&self) -> Result<(u32, u32, Vec<u8>), RenderError> {
        match (self.blur.texture(), self.blur.display()) {
            (Some(tex), Some((_, size))) => self.read_texture(tex, size),
            _ => Err(RenderError::NoFrame),
        }
    }

    fn read_texture(&self, texture: &wgpu::Texture, (w, h): (u32, u32)) -> Result<(u32, u32, Vec<u8>), RenderError> {
        let row = w * 4;
        let padded = row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: padded as u64 * h as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("readback") });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        let slice = buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        rx.recv().map_err(|e| RenderError::Readback(e.to_string()))?.map_err(|e| RenderError::Readback(e.to_string()))?;
        let data = slice.get_mapped_range().map_err(|e| RenderError::Readback(e.to_string()))?;
        let mut out = Vec::with_capacity((row * h) as usize);
        for y in 0..h as usize {
            let start = y * padded as usize;
            out.extend_from_slice(data.get(start..start + row as usize).unwrap_or(&[]));
        }
        drop(data);
        buf.unmap();
        Ok((w, h, out))
    }
}

/// The mesh for the graphics card: corners shared by a face's triangles once (faces keep their own, for their number and
/// colour). With `curved` each triangle's corners carry its curvature, so hardly any are shared.
fn mesh_vertices(mesh: &Mesh, face_colors: &[(u32, [f32; 3])], curved: bool) -> (Vec<MeshVertex>, Vec<u32>) {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let painted: HashMap<u32, [u8; 4]> = face_colors.iter().map(|(f, c)| (*f, [byte(c[0]), byte(c[1]), byte(c[2]), 255])).collect();
    // Each mesh vertex's latest corner: the face and curvature it was made for, and where it is.
    let mut latest = vec![(0u32, 0u32, u32::MAX); mesh.positions.len()];
    let mut verts = Vec::with_capacity(if curved { mesh.indices.len() } else { mesh.positions.len() });
    let mut indices = Vec::with_capacity(mesh.indices.len());
    for (t, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        if tri.iter().any(|&i| i as usize >= mesh.positions.len()) {
            continue;
        }
        let face = mesh.triangle_faces.get(t).copied().unwrap_or(0);
        let curv = if curved { gaussian_curvature(mesh, tri) } else { 0.0 };
        for &i in tri {
            let (Some(p), Some(seen)) = (mesh.positions.get(i as usize), latest.get_mut(i as usize)) else { continue };
            if seen.2 == u32::MAX || (seen.0, seen.1) != (face, curv.to_bits()) {
                let n = glam::Vec3::from(mesh.normals.get(i as usize).copied().unwrap_or([0.0, 0.0, 1.0])).normalize_or_zero();
                let normal = [n.x, n.y, n.z, 0.0].map(|v| (v * 32767.0).round() as i16);
                *seen = (face, curv.to_bits(), verts.len() as u32);
                verts.push(MeshVertex { pos: *p, normal, face, curv, paint: painted.get(&face).copied().unwrap_or([0; 4]) });
            }
            indices.push(seen.2);
        }
    }
    if verts.is_empty() {
        // Nothing usable: one empty triangle, as an empty buffer can't be bound.
        verts.push(MeshVertex { pos: [0.0; 3], normal: [0; 4], face: 0, curv: 0.0, paint: [0; 4] });
        indices.extend([0; 3]);
    }
    (verts, indices)
}

/// A triangle's Gaussian curvature from its vertex normals: the area the normals sweep on the unit sphere over the
/// triangle's own area (signed, so saddles come out negative, flat faces and cylinders zero).
fn gaussian_curvature(mesh: &Mesh, tri: &[u32]) -> f32 {
    let v = |i: usize| -> Option<(glam::Vec3, glam::Vec3)> {
        let k = *tri.get(i)? as usize;
        Some((glam::Vec3::from(*mesh.positions.get(k)?), glam::Vec3::from(*mesh.normals.get(k)?)))
    };
    let (Some((p0, n0)), Some((p1, n1)), Some((p2, n2))) = (v(0), v(1), v(2)) else { return 0.0 };
    let area = (p1 - p0).cross(p2 - p0);
    let len2 = area.length_squared();
    if len2 < 1e-12 {
        return 0.0;
    }
    let k = (n1 - n0).cross(n2 - n0).dot(area) / len2;
    if k.is_finite() { k } else { 0.0 }
}

#[cfg(test)]
mod cull_tests {
    use super::*;

    /// Corners are shared within a face and never across two (each face has its own number and colour), and the
    /// triangles stay the ones they were.
    #[test]
    fn corners_are_shared_within_a_face_only() {
        let mesh = cube();
        let (verts, indices) = mesh_vertices(&mesh, &[(1, [1.0, 0.0, 0.0])], false);
        assert_eq!(indices.len(), mesh.indices.len());
        for (t, (tri, was)) in indices.chunks(3).zip(mesh.indices.chunks(3)).enumerate() {
            let face = mesh.triangle_faces.get(t).copied().unwrap_or(0);
            for (i, w) in tri.iter().zip(was) {
                let v = verts[*i as usize];
                assert_eq!((v.pos, v.face), (mesh.positions[*w as usize], face));
                assert_eq!(v.paint, if face == 1 { [255, 0, 0, 255] } else { [0; 4] });
            }
        }
        // Two triangles a side: four corners each, not six.
        assert!(verts.len() < indices.len(), "{} corners for {}", verts.len(), indices.len());
        assert_eq!(std::mem::size_of::<MeshVertex>(), 32);
        assert_eq!(std::mem::size_of::<Line>(), 40);
    }

    /// A unit cube, its triangles wound outwards (counter-clockwise seen from outside).
    fn cube() -> Mesh {
        let positions = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        let quads = [[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]];
        let indices = quads.iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]]).collect();
        Mesh { positions, indices, ..Default::default() }
    }

    #[test]
    fn only_a_closed_outward_mesh_skips_its_back_faces() {
        let m = cube();
        assert!(closed_outward(&m));
        let mut flipped = m.clone();
        flipped.indices.swap(0, 1);
        assert!(!closed_outward(&flipped), "one face wound the other way");
        let mut inside_out = m.clone();
        for t in inside_out.indices.chunks_mut(3) {
            t.swap(0, 1);
        }
        assert!(!closed_outward(&inside_out), "wound inwards: negative volume");
        let mut open = m;
        open.indices.truncate(30);
        assert!(!closed_outward(&open), "a missing face leaves edges used once");
        assert!(!closed_outward(&Mesh::default()));
    }

    #[test]
    fn a_box_beside_the_view_is_off_screen() {
        let mut cam = Camera::default();
        cam.fit(glam::DVec3::ZERO, glam::DVec3::splat(10.0));
        let vp = cam.view_proj(DVec2::new(800.0, 600.0));
        assert!(!off_screen(&vp, ([0.0; 3], [10.0; 3])));
        assert!(off_screen(&vp, ([1.0e5, 1.0e5, 1.0e5], [1.0e5 + 1.0; 3])));
        // A big box around the eye is never culled.
        assert!(!off_screen(&vp, ([-1.0e5; 3], [1.0e5; 3])));
    }

    /// An empty B-rep shape for the renderer to ignore: it only ever reads a body's mesh.
    struct NoShape;
    impl shapecraft_kernel::ShapeData for NoShape {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }

    /// While the view moves a heavy body is drawn from its coarser copy, which looks the same; the full mesh and every
    /// edge are back when it's still. A body with edges and no triangles keeps them all along (#25). Skipped without a
    /// graphics adapter.
    #[test]
    fn a_moving_view_draws_less_and_looks_the_same() {
        let Ok(mut r) = crate::Renderer::headless() else { return };
        let mut doc = shapecraft_doc::Document::new("t");
        let mut add = |mesh: Mesh| {
            let id = doc.alloc_id();
            doc.bodies.push(shapecraft_doc::Body {
                id,
                name: "b".into(),
                shape: shapecraft_kernel::Shape::new(NoShape),
                mesh: Arc::new(mesh),
                visible: true,
                appearance: None,
                face_colors: Vec::new(),
                facets: None,
            });
        };
        // A disc: a fan about its hub, its rim an edge.
        let n = 600u32;
        let mut disc = Mesh::default();
        disc.positions.push([0.0; 3]);
        for i in 0..n {
            let a = std::f32::consts::TAU * i as f32 / n as f32;
            disc.positions.push([20.0 * a.cos(), 0.0, 20.0 * a.sin()]);
            disc.indices.extend([0, 1 + i, 1 + (i + 1) % n]);
        }
        disc.normals = vec![[0.0, -1.0, 0.0]; disc.positions.len()];
        disc.triangle_faces = vec![0; n as usize];
        disc.edges.push((0..=n).map(|i| disc.positions[(1 + i % n) as usize]).collect());
        (disc.edge_ids, disc.edge_faces) = (vec![0], vec![[0, u32::MAX]]);
        add(disc);
        let wire = Mesh {
            edges: vec![vec![[-24.0, 0.0, -24.0], [24.0, 0.0, -24.0]]],
            edge_ids: vec![0],
            edge_faces: vec![[u32::MAX; 2]],
            ..Default::default()
        };
        add(wire);
        let scene = crate::SceneInput {
            doc: &doc,
            selection: &[],
            hover: None,
            active_sketch: None,
            plane_tiles: &[],
            overlays: &[],
            colors: crate::SceneColors::default(),
            show_axes: false,
            show_edges: true,
            show_hidden_edges: false,
            show_decals: false,
            grid: None,
            grid_step: None,
            display: Default::default(),
            section: None,
            presentation: false,
            backdrop: crate::Rgba::hex(0x101010),
            shadow: 0.0,
            ghosts: &[],
            tints: &[],
            drawn: &[],
            defined: &[],
            boxing: false,
            bare: false,
        };
        let camera = crate::Camera::standard(crate::StandardView::Front, glam::DVec3::ZERO, 120.0);
        let size = (300, 300);
        r.render(&scene, &camera, size).expect("still");
        let (_, _, still) = r.read_pixels().expect("pixels");
        let full = r.drawn();
        assert_eq!((full.coarse, full.triangles, full.segments), (0, 600, 601));
        r.detail = crate::Detail { prepare: true, within_px: Some(1.0) };
        for _ in 0..500 {
            r.render(&scene, &camera, size).expect("moving");
            if r.drawn().coarse > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let coarse = r.drawn();
        assert_eq!(coarse.coarse, 1, "its copy arrived");
        assert!(coarse.triangles * 2 < full.triangles && coarse.segments * 2 < full.segments, "{coarse:?}");
        let (_, _, moving) = r.read_pixels().expect("pixels");
        let off = still.as_chunks::<4>().0.iter().zip(moving.as_chunks::<4>().0).filter(|(a, b)| a[0].abs_diff(b[0]) > 60).count();
        assert!(off < 90, "{off} of 90000 pixels differ");
        // The wire's row is there both times.
        let drawn_rows = |px: &[u8]| (0..300usize).filter(|y| px[(y * 300 + 150) * 4] != px[(y * 300 + 2) * 4]).count();
        assert!(drawn_rows(&still).abs_diff(drawn_rows(&moving)) < 3);
        r.detail.within_px = None;
        r.render(&scene, &camera, size).expect("still again");
        assert_eq!(r.drawn(), full);
        let (_, _, again) = r.read_pixels().expect("pixels");
        assert_eq!(still, again);
    }

    /// A body whose mesh has no triangles (a STEP import can arrive with one) draws nothing instead of panicking on
    /// an empty buffer slice (#39; skipped where there's no graphics adapter).
    #[test]
    fn a_body_without_triangles_renders_as_nothing() {
        let Ok(mut r) = crate::Renderer::headless() else { return };
        let mut doc = shapecraft_doc::Document::new("t");
        let id = doc.alloc_id();
        doc.bodies.push(shapecraft_doc::Body {
            id,
            name: "empty".into(),
            shape: shapecraft_kernel::Shape::new(NoShape),
            mesh: Arc::new(Mesh::default()),
            visible: true,
            appearance: None,
            face_colors: Vec::new(),
            facets: None,
        });
        let scene = crate::SceneInput {
            doc: &doc,
            selection: &[],
            hover: None,
            active_sketch: None,
            plane_tiles: &[],
            overlays: &[],
            colors: crate::SceneColors::default(),
            show_axes: false,
            show_edges: false,
            show_hidden_edges: false,
            show_decals: false,
            grid: None,
            grid_step: None,
            display: Default::default(),
            section: None,
            presentation: false,
            backdrop: crate::Rgba::hex(0x101010),
            shadow: 0.0,
            ghosts: &[],
            tints: &[],
            drawn: &[],
            defined: &[],
            boxing: false,
            bare: false,
        };
        let camera = crate::Camera::standard(crate::StandardView::Front, glam::DVec3::ZERO, 50.0);
        r.render(&scene, &camera, (64, 48)).expect("an empty mesh body must not panic the renderer");
        let (w, h, px) = r.read_pixels().expect("pixels after an empty mesh body");
        // Nothing was drawn: the backdrop reads the same everywhere, with no body tint over any of it.
        let at = |x: u32, y: u32| {
            let i = ((y * w + x) * 4) as usize;
            (px[i], px[i + 1], px[i + 2])
        };
        assert_eq!(at(0, 0), at(w - 1, h - 1), "the backdrop is uniform where no body draws");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod empty_scene_tests {
    /// The Visualize look (shadow, contact shadow, environment) with no bodies at all, as after ⌘Z took the only body
    /// back in Visualization (#38), renders the backdrop instead of panicking. Skipped without a graphics adapter.
    #[test]
    fn visualize_with_no_bodies_renders() {
        let Ok(mut r) = crate::Renderer::headless() else { return };
        let doc = shapecraft_doc::Document::new("t");
        for (presentation, shadow) in [(true, 1.0), (true, 0.0), (false, 0.0)] {
            let scene = crate::SceneInput {
                doc: &doc,
                selection: &[],
                hover: None,
                active_sketch: None,
                plane_tiles: &[],
                overlays: &[],
                colors: crate::SceneColors::default(),
                show_axes: false,
                show_edges: true,
                show_hidden_edges: false,
                show_decals: true,
                grid: None,
                grid_step: None,
                display: crate::DisplayMode::Visualized,
                section: None,
                presentation,
                backdrop: crate::Rgba::hex(0x101010),
                shadow,
                ghosts: &[],
                tints: &[],
                drawn: &[],
                defined: &[],
                boxing: false,
                bare: false,
            };
            let camera = crate::Camera::standard(crate::StandardView::Front, glam::DVec3::ZERO, 50.0);
            r.render(&scene, &camera, (64, 48)).expect("an empty Visualize scene renders");
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod picked_face_tests {
    use super::*;

    struct NoShape;
    impl shapecraft_kernel::ShapeData for NoShape {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }

    /// Every graphics device this machine offers, the software one included (Windows' WARP, Mesa's llvmpipe).
    fn renderers() -> Vec<(String, crate::Renderer)> {
        let mut out = Vec::new();
        for backends in [wgpu::Backends::DX12, wgpu::Backends::VULKAN, wgpu::Backends::METAL, wgpu::Backends::GL] {
            for fallback in [false, true] {
                let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
                descriptor.backends = backends;
                let instance = wgpu::Instance::new(descriptor);
                let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    force_fallback_adapter: fallback,
                    compatible_surface: None,
                    ..Default::default()
                })) else {
                    continue;
                };
                let info = adapter.get_info();
                let name = format!("{:?} {} ({:?})", info.backend, info.name, info.device_type);
                if out.iter().any(|(n, _)| *n == name) {
                    continue;
                }
                let Ok((device, queue)) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                    label: Some("picked face test"),
                    required_limits: adapter.limits(),
                    ..Default::default()
                })) else {
                    continue;
                };
                out.push((name, crate::Renderer::new(device, queue, &adapter)));
            }
        }
        out
    }

    /// Picked faces fill with the selection colour, every one of them and only them, on every device here (#126: on
    /// Windows' software renderer two picked faces showed no colour at all). Runs on each CI machine.
    #[test]
    fn every_picked_face_is_filled_on_every_device() {
        let mut doc = shapecraft_doc::Document::new("t");
        // Three side-by-side squares facing the front camera, faces 0, 1 and 2.
        let mut mesh = Mesh::default();
        for f in 0..3u32 {
            let x0 = -30.0 + 20.0 * f as f32;
            let base = mesh.positions.len() as u32;
            mesh.positions.extend([[x0, 0.0, -10.0], [x0 + 18.0, 0.0, -10.0], [x0 + 18.0, 0.0, 10.0], [x0, 0.0, 10.0]]);
            mesh.indices.extend([base, base + 2, base + 1, base, base + 3, base + 2]);
            mesh.triangle_faces.extend([f, f]);
        }
        mesh.normals = vec![[0.0, -1.0, 0.0]; mesh.positions.len()];
        let id = doc.alloc_id();
        doc.bodies.push(shapecraft_doc::Body {
            id,
            name: "b".into(),
            shape: shapecraft_kernel::Shape::new(NoShape),
            mesh: Arc::new(mesh),
            visible: true,
            appearance: None,
            face_colors: Vec::new(),
            facets: None,
        });
        let camera = crate::Camera::standard(crate::StandardView::Front, glam::DVec3::ZERO, 120.0);
        let devices = renderers();
        eprintln!("devices: {:?}", devices.iter().map(|(n, _)| n).collect::<Vec<_>>());
        for (name, mut r) in devices {
            // The columns of the middle row that come out in the selection's blue.
            let mut blue_columns = |selection: &[Pick]| -> Vec<u32> {
                let scene = crate::SceneInput {
                    doc: &doc,
                    selection,
                    hover: None,
                    active_sketch: None,
                    plane_tiles: &[],
                    overlays: &[],
                    colors: crate::SceneColors::default(),
                    show_axes: false,
                    show_edges: false,
                    show_hidden_edges: false,
                    show_decals: false,
                    grid: None,
                    grid_step: None,
                    display: Default::default(),
                    section: None,
                    presentation: false,
                    backdrop: crate::Rgba::hex(0x101010),
                    shadow: 0.0,
                    ghosts: &[],
                    tints: &[],
                    drawn: &[],
                    defined: &[],
                    boxing: false,
                    bare: false,
                };
                r.render(&scene, &camera, (300, 300)).expect("render");
                let (w, h, px) = r.read_pixels().expect("pixels");
                let y = h / 2;
                (0..w)
                    .filter(|x| {
                        let i = ((y * w + x) * 4) as usize;
                        let (red, blue) = (i32::from(px[i]), i32::from(px[i + 2]));
                        blue > red + 60
                    })
                    .collect()
            };
            let face = |face| Pick::Face { body: id, face };
            let none = blue_columns(&[]);
            let middle = blue_columns(&[face(1)]);
            let sides = blue_columns(&[face(0), face(2)]);
            let all = blue_columns(&[face(2), face(1), face(0)]);
            eprintln!("{name}: blue columns none {} middle {} sides {} all {}", none.len(), middle.len(), sides.len(), all.len());
            assert!(none.is_empty(), "{name}: nothing picked, nothing blue");
            assert!(middle.len() > 10, "{name}: one picked face fills");
            assert!(sides.len() > middle.len() * 3 / 2, "{name}: both picked faces fill");
            assert!(sides.iter().all(|x| !middle.contains(x)), "{name}: only the picked faces fill");
            assert!(all.len() >= sides.len() + middle.len() - 2, "{name}: three picked faces fill");
        }
    }
}
