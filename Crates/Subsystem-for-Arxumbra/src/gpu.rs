//! Vulkan sprite path. Same initializer, instanced rects, mip upload, and
//! 16:9 letterbox as the archive `Gpu`.

use std::sync::Arc;

use wgpu::{
    AddressMode, BackendOptions, Backends, BindGroup, BindGroupDescriptor, BindGroupEntry,
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingResource, BindingType, BlendState,
    Buffer, BufferDescriptor, BufferUsages, Color, ColorTargetState, ColorWrites,
    CommandEncoderDescriptor, ComponentSwizzle, CompositeAlphaMode, CurrentSurfaceTexture, Device,
    DeviceDescriptor, Dx12BackendOptions, Dx12Compiler, Dx12SwapchainKind,
    Dx12UseFrameLatencyWaitableObject, Extent3d, FilterMode, ForceShaderModelToken, FragmentState,
    FrontFace, GlBackendOptions, GlDebugFns, GlFenceBehavior, Gles3MinorVersion, Instance,
    InstanceDescriptor, InstanceFlags, Limits, LoadOp, MemoryBudgetThresholds, MemoryHints,
    MipmapFilterMode, MultisampleState, NoopBackendOptions, Operations, Origin3d,
    PipelineCompilationOptions, PipelineLayoutDescriptor, PolygonMode, PowerPreference,
    PresentMode, PrimitiveState, PrimitiveTopology, Queue, QueueDescriptor,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline, RenderPipelineDescriptor,
    RequestAdapterOptions, SamplerBindingType, SamplerDescriptor, ShaderModuleDescriptor,
    ShaderSource, ShaderStages, StoreOp, Surface, SurfaceColorSpace, SurfaceConfiguration,
    TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect, TextureComponentSwizzle,
    TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType, TextureUsages,
    TextureViewDescriptor, TextureViewDimension, Trace, VertexAttribute, VertexBufferLayout,
    VertexFormat, VertexState, VertexStepMode, VulkanBackendOptions,
};
use winit::window::Window;

use crate::block::block_on;
use crate::entry::Sprite;
use crate::ktx2;

const ATTRS: [VertexAttribute; 1] = [VertexAttribute {
    format: VertexFormat::Float32x4,
    offset: 0,
    shader_location: 0,
}];

const VIEW_DESC: TextureViewDescriptor<'static> = TextureViewDescriptor {
    label: None,
    format: None,
    dimension: None,
    usage: None,
    aspect: TextureAspect::All,
    base_mip_level: 0,
    mip_level_count: None,
    base_array_layer: 0,
    array_layer_count: None,
    swizzle: TextureComponentSwizzle {
        r: ComponentSwizzle::R,
        g: ComponentSwizzle::G,
        b: ComponentSwizzle::B,
        a: ComponentSwizzle::A,
    },
};

const SPRITE_WGSL: &str = "
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
struct V { @builtin(position) p: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32, @location(0) r: vec4<f32>) -> V {
    var c = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0)
    );
    let q = c[i];
    let p = r.xy + q * r.zw;
    return V(vec4<f32>(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0), q);
}
@fragment fn fs(v: V) -> @location(0) vec4<f32> {
    return textureSample(tex, smp, v.uv);
}
";

struct Draw {
    slot: u32,
    start: u32,
    end: u32,
}

pub struct Gpu {
    surface: Surface<'static>,
    device: Device,
    queue: Queue,
    cfg: SurfaceConfiguration,
    vp: [f32; 4],
    pipeline: RenderPipeline,
    groups: Vec<BindGroup>,
    draws: Vec<Draw>,
    instances: Buffer,
}

impl Gpu {
    pub fn new(window: Arc<Window>, entries: &[Sprite]) -> Option<Self> {
        let size = window.inner_size();
        let instance = Instance::new(InstanceDescriptor {
            backends: Backends::VULKAN,
            flags: InstanceFlags::empty(),
            memory_budget_thresholds: MemoryBudgetThresholds {
                for_resource_creation: None,
                for_device_loss: None,
            },
            backend_options: BackendOptions {
                gl: GlBackendOptions {
                    gles_minor_version: Gles3MinorVersion::Automatic,
                    fence_behavior: GlFenceBehavior::Normal,
                    debug_fns: GlDebugFns::Auto,
                },
                dx12: Dx12BackendOptions {
                    shader_compiler: Dx12Compiler::Fxc,
                    presentation_system: Dx12SwapchainKind::DxgiFromHwnd,
                    latency_waitable_object: Dx12UseFrameLatencyWaitableObject::DontWait,
                    force_shader_model: ForceShaderModelToken::default(),
                    agility_sdk: None,
                },
                vulkan: VulkanBackendOptions::default(),
                noop: NoopBackendOptions {
                    enable: false,
                    limits: None,
                    features: None,
                    device_type: None,
                    subgroup_min_size: None,
                    subgroup_max_size: None,
                },
            },
            display: None,
        });
        let surface = match instance.create_surface(window) {
            Ok(surface) => surface,
            Err(_) => return None,
        };
        let adapter = match block_on(instance.request_adapter(&RequestAdapterOptions {
            power_preference: PowerPreference::LowPower,
            force_fallback_adapter: false,
            compatible_surface: Some(&surface),
            apply_limit_buckets: false,
        })) {
            Ok(adapter) => adapter,
            Err(_) => return None,
        };
        let (device, queue) = match block_on(adapter.request_device(&DeviceDescriptor {
            label: None,
            required_features: wgpu::Features::empty(),
            required_limits: Limits {
                max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d,
                ..Limits::downlevel_defaults()
            },
            default_queue: QueueDescriptor { label: None },
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: MemoryHints::MemoryUsage,
            trace: Trace::Off,
        })) {
            Ok(pair) => pair,
            Err(_) => return None,
        };
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| {
                matches!(
                    f,
                    TextureFormat::Bgra8UnormSrgb | TextureFormat::Rgba8UnormSrgb
                )
            })
            .or_else(|| caps.formats.first().copied())?;
        let present_mode = if caps.present_modes.contains(&PresentMode::Fifo) {
            PresentMode::Fifo
        } else {
            *caps.present_modes.first()?
        };
        let alpha = match caps.alpha_modes.first() {
            Some(mode) => *mode,
            None => CompositeAlphaMode::Opaque,
        };
        let cfg = SurfaceConfiguration {
            usage: TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: SurfaceColorSpace::Auto,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            desired_maximum_frame_latency: 1,
            alpha_mode: alpha,
            view_formats: Vec::new(),
        };
        surface.configure(&device, &cfg);

        let bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: None,
            source: ShaderSource::Wgsl(SPRITE_WGSL.into()),
        });
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: None,
            layout: Some(&layout),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: PipelineCompilationOptions::default(),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: 16,
                    step_mode: VertexStepMode::Instance,
                    attributes: &ATTRS,
                })],
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: PipelineCompilationOptions::default(),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: None,
            multisample: MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&SamplerDescriptor {
            label: None,
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            address_mode_w: AddressMode::ClampToEdge,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            lod_min_clamp: 0.0,
            lod_max_clamp: 32.0,
            compare: None,
            anisotropy_clamp: 16,
            border_color: None,
        });

        let mut map: Vec<(u32, u32)> = Vec::new();
        let mut groups = Vec::new();
        let mut inst = Vec::with_capacity(entries.len());
        let mut draws: Vec<Draw> = Vec::new();
        for (i, entry) in entries.iter().enumerate() {
            let slot = if let Some((_, slot)) = map.iter().find(|(id, _)| *id == entry.id) {
                *slot
            } else {
                let slot = groups.len() as u32;
                let path = format!("Resources/{}.ktx2", entry.id);
                let raw = std::fs::read(&path).ok()?;
                let image = ktx2::decode(&raw)?;
                let tex = device.create_texture(&TextureDescriptor {
                    label: None,
                    size: Extent3d {
                        width: image.width,
                        height: image.height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: image.levels.len() as u32,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format: vk_format(image.vk_format),
                    usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                });
                for (level, pixels) in image.levels.iter().enumerate() {
                    let mw = (image.width >> level).max(1);
                    let mh = (image.height >> level).max(1);
                    let bytes_per_row = mw.checked_mul(4)?;
                    queue.write_texture(
                        TexelCopyTextureInfo {
                            texture: &tex,
                            mip_level: level as u32,
                            origin: Origin3d::ZERO,
                            aspect: TextureAspect::All,
                        },
                        pixels,
                        TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(bytes_per_row),
                            rows_per_image: Some(mh),
                        },
                        Extent3d {
                            width: mw,
                            height: mh,
                            depth_or_array_layers: 1,
                        },
                    );
                }
                let view = tex.create_view(&VIEW_DESC);
                groups.push(device.create_bind_group(&BindGroupDescriptor {
                    label: None,
                    layout: &bgl,
                    entries: &[
                        BindGroupEntry {
                            binding: 0,
                            resource: BindingResource::TextureView(&view),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: BindingResource::Sampler(&sampler),
                        },
                    ],
                }));
                map.push((entry.id, slot));
                slot
            };
            inst.push(entry.rect);
            let idx = i as u32;
            match draws.last_mut() {
                Some(last) if last.slot == slot => last.end = idx + 1,
                _ => draws.push(Draw {
                    slot,
                    start: idx,
                    end: idx + 1,
                }),
            }
        }

        let byte_len = inst.len().saturating_mul(16);
        let instances = device.create_buffer(&BufferDescriptor {
            label: None,
            size: (byte_len as u64).max(16),
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if byte_len > 0 {
            let mut bytes = Vec::with_capacity(byte_len);
            for rect in &inst {
                for value in rect {
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
            }
            queue.write_buffer(&instances, 0, &bytes);
        }
        Some(Self {
            vp: letterbox(cfg.width, cfg.height),
            surface,
            device,
            queue,
            cfg,
            pipeline,
            groups,
            draws,
            instances,
        })
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        if w != 0 && h != 0 && (w != self.cfg.width || h != self.cfg.height) {
            self.cfg.width = w;
            self.cfg.height = h;
            self.vp = letterbox(w, h);
            self.surface.configure(&self.device, &self.cfg);
        }
    }

    pub fn render(&mut self) {
        let frame = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(tex) | CurrentSurfaceTexture::Suboptimal(tex) => tex,
            CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.cfg);
                return;
            }
            _ => return,
        };
        let view = frame.texture.create_view(&VIEW_DESC);
        let mut enc = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor { label: None });
        {
            let mut pass = enc.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::BLACK),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_viewport(self.vp[0], self.vp[1], self.vp[2], self.vp[3], 0.0, 1.0);
            pass.set_pipeline(&self.pipeline);
            pass.set_vertex_buffer(0, self.instances.slice(..));
            let mut current = u32::MAX;
            for draw in &self.draws {
                if draw.slot != current {
                    if let Some(group) = self.groups.get(draw.slot as usize) {
                        pass.set_bind_group(0, group, &[]);
                        current = draw.slot;
                    }
                }
                pass.draw(0..6, draw.start..draw.end);
            }
        }
        self.queue.submit([enc.finish()]);
        self.queue.present(frame);
    }
}

fn vk_format(vk: u32) -> TextureFormat {
    match vk {
        37 => TextureFormat::Rgba8Unorm,
        _ => TextureFormat::Rgba8UnormSrgb,
    }
}

fn letterbox(w: u32, h: u32) -> [f32; 4] {
    let (sw, sh, t) = (w as f32, h as f32, 16.0f32 / 9.0f32);
    if sw / sh > t {
        let vw = sh * t;
        [(sw - vw) * 0.5, 0.0, vw, sh]
    } else {
        let vh = sw / t;
        [0.0, (sh - vh) * 0.5, sw, vh]
    }
}
