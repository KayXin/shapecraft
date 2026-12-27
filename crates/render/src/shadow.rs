//! 2x2 Shadow Atlas (2048×2048 Depth32Float) and GPU LightsUniform packing for Visualization.
//! Tile 0 holds the directional Sun shadow map; Tiles 1..3 hold up to 3 shadow-casting Spot/Panel lights.

use bytemuck::{Pod, Zeroable};
use glam::{DMat4, DVec3, Mat4, Vec3};
use shapecraft_doc::{LightKind, MAX_GPU_LIGHTS, SceneLight};

use crate::gpu::DEPTH_FORMAT;

pub(crate) const ATLAS_SIZE: u32 = 2048;
pub(crate) const TILE_SIZE: u32 = ATLAS_SIZE / 2;
pub(crate) const MAX_SHADOW_TILES: usize = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct GpuLight {
    /// xyz: world position (mm), w: kind (0 Panel, 1 Spot, 2 Tube, 3 Bulb)
    pub pos_kind: [f32; 4],
    /// xyz: unit aim direction, w: cos(outer half-angle)
    pub dir_spread: [f32; 4],
    /// xyz: unit right axis, w: half_width (mm)
    pub right_w: [f32; 4],
    /// xyz: unit up axis, w: half_height (mm)
    pub up_h: [f32; 4],
    /// rgb: linear color × physical intensity scale, w: cos(inner half-angle)
    pub color_int: [f32; 4],
    /// x: softness (0..1), y: max_distance (mm), z: shadow tile (-1 none, 0..3), w: emitter radius (mm)
    pub params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct LightsUniform {
    /// x: active light count (0..16), y: 1 when sun shadow tile 0 is valid, z: scene radius (mm), w: shadow softness
    pub meta: [f32; 4],
    /// Per-tile normal-offset bias (mm) scaled to each tile's frustum.
    pub shadow_bias: [f32; 4],
    /// View-projection matrix for each of the 4 shadow atlas tiles.
    pub shadow_vp: [[[f32; 4]; 4]; MAX_SHADOW_TILES],
    pub items: [GpuLight; MAX_GPU_LIGHTS],
}

impl Default for LightsUniform {
    fn default() -> Self {
        Self::zeroed()
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ShadowPassUniform {
    view_proj: [[f32; 4]; 4],
    section: [f32; 4],
    flags: [f32; 4],
}

pub(crate) struct ShadowAtlas {
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    pub pipeline: wgpu::RenderPipeline,
    pass_bufs: [wgpu::Buffer; MAX_SHADOW_TILES],
    pass_binds: [wgpu::BindGroup; MAX_SHADOW_TILES],
}

impl ShadowAtlas {
    pub fn new(device: &wgpu::Device, body_layout: &wgpu::BindGroupLayout, mesh: wgpu::VertexBufferLayout) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow atlas"),
            size: wgpu::Extent3d { width: ATLAS_SIZE, height: ATLAS_SIZE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let pass_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow pass"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shadow.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow"),
            bind_group_layouts: &[Some(&pass_layout), Some(body_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow depth"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shadow_depth"),
                compilation_options: Default::default(),
                buffers: &[Some(mesh)],
            },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_shadow_depth"),
                compilation_options: Default::default(),
                targets: &[],
            }),
            multiview_mask: None,
            cache: None,
        });
        let make_buf = |i: usize| {
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("shadow pass uniform"),
                size: std::mem::size_of::<ShadowPassUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shadow pass"),
                layout: &pass_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() }],
            });
            let _ = i;
            (buf, bind)
        };
        let b0 = make_buf(0);
        let b1 = make_buf(1);
        let b2 = make_buf(2);
        let b3 = make_buf(3);
        Self { view, sampler, pipeline, pass_bufs: [b0.0, b1.0, b2.0, b3.0], pass_binds: [b0.1, b1.1, b2.1, b3.1] }
    }

    /// Uploads each active shadow tile's matrix and returns the list of `(tile_idx, viewport_xy)` to render.
    pub fn write_passes(
        &self,
        queue: &wgpu::Queue,
        tiles: &[Option<Mat4>; MAX_SHADOW_TILES],
        section: [f32; 4],
        section_on: f32,
    ) -> Vec<(usize, u32, u32)> {
        let mut out = Vec::new();
        for (i, vp) in tiles.iter().enumerate() {
            let Some(vp) = vp else { continue };
            let u = ShadowPassUniform { view_proj: vp.to_cols_array_2d(), section, flags: [section_on, 0.0, 0.0, 0.0] };
            queue.write_buffer(&self.pass_bufs[i], 0, bytemuck::bytes_of(&u));
            let tx = (i as u32 % 2) * TILE_SIZE;
            let ty = (i as u32 / 2) * TILE_SIZE;
            out.push((i, tx, ty));
        }
        out
    }

    pub fn bind(&self, tile: usize) -> &wgpu::BindGroup {
        &self.pass_binds[tile]
    }
}

/// Computes `LightsUniform` and the 4 shadow atlas matrices for the current frame.
pub(crate) fn pack_lights(
    presentation: bool,
    doc: &shapecraft_doc::Document,
    scene_bounds: Option<(DVec3, DVec3)>,
) -> (LightsUniform, [Option<Mat4>; MAX_SHADOW_TILES]) {
    let mut uniform = LightsUniform::default();
    let mut tiles: [Option<Mat4>; MAX_SHADOW_TILES] = [None; MAX_SHADOW_TILES];
    if !presentation {
        return (uniform, tiles);
    }
    let (center, radius) = match scene_bounds {
        Some((lo, hi)) => ((lo + hi) * 0.5, ((hi - lo).length() * 0.5).max(10.0)),
        None => (DVec3::ZERO, 50.0),
    };
    let v = &doc.visual;

    // Tile 0: Directional Sun shadow map when Object Shadow & Sunlight are active.
    let mut sun_shadow = 0.0f32;
    if v.object_shadow && v.sunlight > 1e-4 && scene_bounds.is_some() {
        let dir = v.light_dir().normalize_or(DVec3::Z);
        let pad = (radius * 1.35).max(15.0);
        let eye = center + dir * (pad * 2.5);
        let up = if dir.z.abs() > 0.98 { DVec3::Y } else { DVec3::Z };
        let view = DMat4::look_at_rh(eye, center, up);
        let proj = DMat4::orthographic_rh(-pad, pad, -pad, pad, 0.1, pad * 6.0);
        let vp = (proj * view).as_mat4();
        tiles[0] = Some(vp);
        uniform.shadow_vp[0] = vp.to_cols_array_2d();
        uniform.shadow_bias[0] = ((pad * 2.0 / TILE_SIZE as f64) * 1.8) as f32;
        sun_shadow = 1.0;
    }

    // Collect active visible lights (sorted brightest first so the most impactful lights get the GPU & shadow slots).
    let mut active: Vec<&SceneLight> = doc.lights.iter().filter(|l| doc.item_shown(l.id) && l.valid() && l.intensity > 0.0).collect();
    active.sort_by(|a, b| b.intensity.total_cmp(&a.intensity));
    active.truncate(MAX_GPU_LIGHTS);

    // Reference distance for physical inverse-square normalization: 1500 lumens at 1.5× scene radius gives ~1.0 radiance.
    let ref_dist = (radius * 2.2).max(30.0);
    let mut next_tile = 1usize;

    for (idx, light) in active.iter().enumerate() {
        let (right, up, fwd) = light.frame();
        let half_outer = (light.spread * 0.5).clamp(1.0, 90.0).to_radians();
        let soft = light.softness.clamp(0.0, 1.0);
        let half_inner = (half_outer * (1.0 - 0.72 * soft)).max(0.005);
        let cos_outer = half_outer.cos() as f32;
        let cos_inner = half_inner.cos().max(f64::from(cos_outer) + 1e-4) as f32;

        // Assign a shadow tile (1..3) to Spot/Panel lights that cast shadows when Object Shadow is enabled.
        let mut tile_idx = -1.0f32;
        if v.object_shadow
            && light.cast_shadows
            && matches!(light.kind, LightKind::Spot | LightKind::Panel)
            && next_tile < MAX_SHADOW_TILES
            && scene_bounds.is_some()
        {
            let fov = (light.spread + 12.0).clamp(18.0, 150.0).to_radians();
            let to_center = (center - light.position).length().max(radius);
            let max_reach = if light.max_distance > 1.0 { light.max_distance } else { (to_center + radius * 2.5).max(ref_dist * 3.0) };
            let max_near = ((to_center - radius) * 0.5).max(0.5);
            let near = (max_reach * 0.005).clamp(0.5, max_near);
            let far = max_reach.max(near + 10.0);
            let view = DMat4::look_at_rh(light.position, light.position + fwd, up);
            let proj = DMat4::perspective_rh(fov, 1.0, near, far);
            let vp = (proj * view).as_mat4();
            tiles[next_tile] = Some(vp);
            uniform.shadow_vp[next_tile] = vp.to_cols_array_2d();
            uniform.shadow_bias[next_tile] = ((far / TILE_SIZE as f64) * 0.45).clamp(0.05, (radius * 0.04).max(0.05)) as f32;
            tile_idx = next_tile as f32;
            next_tile += 1;
        }

        let max_dist = if light.max_distance > 1.0 { light.max_distance as f32 } else { (ref_dist * 5.0).clamp(200.0, 1e6) as f32 };
        // Inverse-square numerator scaled so studio lumens produce rich, sculptural exposure without clipping.
        let power = (light.intensity / 3400.0) * (ref_dist * ref_dist);
        let col = light.linear_color();
        let emitter_radius = match light.kind {
            LightKind::Panel => (light.width.min(light.height) * 0.5).max(1.0),
            LightKind::Spot | LightKind::Bulb => (light.width * 0.5).max(1.0),
            LightKind::Tube => (light.height * 0.5).max(0.5),
        };
        uniform.items[idx] = GpuLight {
            pos_kind: [light.position.x as f32, light.position.y as f32, light.position.z as f32, light.kind.gpu_code() as f32],
            dir_spread: [fwd.x as f32, fwd.y as f32, fwd.z as f32, cos_outer],
            right_w: [right.x as f32, right.y as f32, right.z as f32, (light.width * 0.5) as f32],
            up_h: [up.x as f32, up.y as f32, up.z as f32, (light.height * 0.5) as f32],
            color_int: [(col[0] as f64 * power) as f32, (col[1] as f64 * power) as f32, (col[2] as f64 * power) as f32, cos_inner],
            params: [soft as f32, max_dist, tile_idx, emitter_radius as f32],
        };
    }

    uniform.meta = [active.len() as f32, sun_shadow, radius as f32, v.light_softness as f32];
    let _ = Vec3::ZERO;
    (uniform, tiles)
}
