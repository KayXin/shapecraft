//! Visualization Post-Process: Volumetric Fog (Global & Zone with shadow-mapped light shafts) + Soft Bloom.

use bytemuck::{Pod, Zeroable};
use glam::DVec3;
use shapecraft_doc::{FogMode, VisualSettings};

use crate::gpu::COLOR_FORMAT;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PostParams {
    fog: [f32; 4],
    tint_bloom: [f32; 4],
    zone_min: [f32; 4],
    zone_max: [f32; 4],
    cam_eye: [f32; 4],
}

struct Targets {
    size: (u32, u32),
    out: wgpu::TextureView,
    bloom_a: wgpu::TextureView,
    bloom_b: wgpu::TextureView,
}

pub(crate) struct PostProcess {
    extract: wgpu::RenderPipeline,
    blur_h: wgpu::RenderPipeline,
    blur_v: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    params: wgpu::Buffer,
    target: Option<Targets>,
}

impl PostProcess {
    pub fn new(device: &wgpu::Device, globals_layout: &wgpu::BindGroupLayout) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post shader"),
            source: wgpu::ShaderSource::Wgsl(concat!(include_str!("studio.wgsl"), include_str!("post.wgsl")).into()),
        });
        let tex = |binding, filterable| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post"),
            entries: &[
                tex(0, true),
                tex(1, true),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                tex(3, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post"),
            bind_group_layouts: &[Some(globals_layout), Some(&layout)],
            immediate_size: 0,
        });
        let make = |fs: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_post"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: COLOR_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("post"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("post params"),
            size: std::mem::size_of::<PostParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            extract: make("fs_bloom_extract"),
            blur_h: make("fs_bloom_h"),
            blur_v: make("fs_bloom_v"),
            composite: make("fs_post_composite"),
            layout,
            sampler,
            params,
            target: None,
        }
    }

    pub fn ensure(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.target.as_ref().is_none_or(|t| t.size != size) {
            let quarter = (size.0.div_ceil(4).max(1), size.1.div_ceil(4).max(1));
            let mk = |label, sz: (u32, u32)| {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some(label),
                        size: wgpu::Extent3d { width: sz.0, height: sz.1, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: COLOR_FORMAT,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            };
            self.target =
                Some(Targets { size, out: mk("post out", size), bloom_a: mk("bloom a", quarter), bloom_b: mk("bloom b", quarter) });
        }
    }

    /// Runs volumetric fog and/or bloom from `src` into `dest` (or `self.target.out` if `dest` is `None`).
    #[allow(clippy::too_many_arguments)]
    pub fn run(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        globals_bind: &wgpu::BindGroup,
        src: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        dest: Option<&wgpu::TextureView>,
        camera: &crate::Camera,
        visual: &VisualSettings,
        scene_bounds: Option<(DVec3, DVec3)>,
    ) {
        let Some(t) = &self.target else { return };
        let (bmin, bmax, radius) = match scene_bounds {
            Some((lo, hi)) => {
                let c = (lo + hi) * 0.5;
                let half = ((hi - lo) * 0.5).max(DVec3::splat(10.0)) * visual.fog.box_size.clamp(0.5, 5.0);
                (c - half, c + half, (hi - lo).length().max(20.0) * 0.5)
            }
            None => (DVec3::splat(-60.0), DVec3::splat(60.0), 50.0),
        };
        let fc = visual.fog.linear_color();
        let eye = camera.eye().as_vec3();
        let ortho_half_h = if camera.is_ortho() {
            (camera.world_per_pixel(f64::from(t.size.1)) * f64::from(t.size.1) * 0.5).max(1e-3) as f32
        } else {
            0.0
        };
        let params = PostParams {
            fog: [
                if visual.fog.enabled { 1.0 } else { 0.0 },
                visual.fog.density as f32,
                if visual.fog.mode == FogMode::Zone { 1.0 } else { 0.0 },
                visual.fog.anisotropy as f32,
            ],
            tint_bloom: [fc[0], fc[1], fc[2], visual.bloom as f32],
            zone_min: [bmin.x as f32, bmin.y as f32, bmin.z as f32, (radius * 7.0).max(250.0) as f32],
            zone_max: [bmax.x as f32, bmax.y as f32, bmax.z as f32, ((bmax - bmin).min_element() * 0.18).max(2.0) as f32],
            cam_eye: [eye.x, eye.y, eye.z, ortho_half_h],
        };
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&params));

        let make_bind = |s: &wgpu::TextureView, bl: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("post"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(s) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(bl) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(depth) },
                    wgpu::BindGroupEntry { binding: 4, resource: self.params.as_entire_binding() },
                ],
            })
        };
        let mut draw_pass = |pipeline: &wgpu::RenderPipeline, bind: &wgpu::BindGroup, out: &wgpu::TextureView| {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("post"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: out,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, globals_bind, &[]);
            pass.set_bind_group(1, bind, &[]);
            pass.draw(0..3, 0..1);
        };

        let bloom_view = if visual.bloom > 1e-4 {
            let b0 = make_bind(src, src);
            draw_pass(&self.extract, &b0, &t.bloom_a);
            for _ in 0..2 {
                let bh = make_bind(&t.bloom_a, &t.bloom_a);
                draw_pass(&self.blur_h, &bh, &t.bloom_b);
                let bv = make_bind(&t.bloom_b, &t.bloom_b);
                draw_pass(&self.blur_v, &bv, &t.bloom_a);
            }
            &t.bloom_a
        } else {
            src
        };

        let bc = make_bind(src, bloom_view);
        draw_pass(&self.composite, &bc, dest.unwrap_or(&t.out));
    }

    pub fn out_view(&self) -> Option<&wgpu::TextureView> {
        self.target.as_ref().map(|t| &t.out)
    }
}
