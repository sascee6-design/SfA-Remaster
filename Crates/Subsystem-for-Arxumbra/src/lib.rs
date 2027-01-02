#![allow(non_snake_case)]

use std::ffi::{CStr, c_char, c_void};
use std::future::Future;
use std::os::fd::{AsRawFd, IntoRawFd, RawFd};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
use std::thread;
use std::time::{Duration, Instant};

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
use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowAttributes, WindowId};

#[cold]
fn halt() -> ! {
    std::process::exit(1);
}

pub fn run(entry_path: &str) {
    let bytes = match std::fs::read(entry_path) {
        Ok(bytes) => bytes,
        Err(_) => halt(),
    };
    let spec = parse(&bytes);
    match spec.kind {
        0 | 1 => {}
        2 => {
            spawn_compositor();
            run_window(&spec.sprites);
        }
        _ => halt(),
    }
}

const POW10: [f64; 10] = [1.0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Sprite {
    id: u32,
    rect: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
struct EntrySpec {
    kind: u8,
    sprites: Vec<Sprite>,
}

fn parse(bytes: &[u8]) -> EntrySpec {
    let mut kind = 2u8;
    let mut sprites = Vec::new();
    let mut cur_id = u32::MAX;
    let mut vals = [0.0f32; 4];
    let mut vi = 0usize;
    for raw in bytes.split(|&c| c == b'\n') {
        let mut indent = 0usize;
        while indent < raw.len() && raw[indent] == b' ' {
            indent += 1;
        }
        let body = trim(raw.get(indent..).unwrap_or(&[]));
        if body.is_empty() {
            continue;
        }
        if indent == 0 {
            if let Some(c) = body.first() {
                if c.is_ascii_digit() {
                    kind = c - b'0';
                }
            }
            cur_id = u32::MAX;
            vi = 0;
        } else if kind == 2 && indent == 2 {
            let key = body.strip_suffix(b":").unwrap_or(body);
            cur_id = parse_u32(key);
            vi = 0;
        } else if kind == 2 && indent == 4 && cur_id != u32::MAX {
            if let Some(slot) = vals.get_mut(vi) {
                *slot = parse_f32(body);
                vi += 1;
                if vi == 4 {
                    sprites.push(Sprite {
                        id: cur_id,
                        rect: vals,
                    });
                    vi = 0;
                }
            }
        }
    }
    EntrySpec { kind, sprites }
}

fn trim(b: &[u8]) -> &[u8] {
    let mut s = 0usize;
    let mut e = b.len();
    while s < e && (b[s] == b'\r' || b[s] == b' ' || b[s] == b'\t') {
        s += 1;
    }
    while e > s && (b[e - 1] == b'\r' || b[e - 1] == b' ' || b[e - 1] == b'\t') {
        e -= 1;
    }
    b.get(s..e).unwrap_or(&[])
}

fn parse_u32(b: &[u8]) -> u32 {
    let mut v = 0u32;
    for &c in b {
        if c.is_ascii_digit() {
            v = v.wrapping_mul(10).wrapping_add(u32::from(c - b'0'));
        }
    }
    v
}

fn parse_f32(b: &[u8]) -> f32 {
    let t = trim(b);
    let mut neg = false;
    let mut i = 0usize;
    if i < t.len() && t[i] == b'-' {
        neg = true;
        i += 1;
    }
    let mut mant = 0u64;
    let mut frac = 0usize;
    while i < t.len() && t[i].is_ascii_digit() {
        mant = mant.wrapping_mul(10).wrapping_add(u64::from(t[i] - b'0'));
        i += 1;
    }
    if i < t.len() && t[i] == b'.' {
        i += 1;
        while i < t.len() && t[i].is_ascii_digit() && frac < 9 {
            mant = mant.wrapping_mul(10).wrapping_add(u64::from(t[i] - b'0'));
            frac += 1;
            i += 1;
        }
    }
    let scale = match POW10.get(frac) {
        Some(v) => *v,
        None => 1.0,
    };
    let v = (mant as f64) / scale;
    (if neg { -v } else { v }) as f32
}

struct Image<'a> {
    vk_format: u32,
    width: u32,
    height: u32,
    levels: Vec<&'a [u8]>,
}

fn decode(bytes: &[u8]) -> Option<Image<'_>> {
    if bytes.len() < 80 || bytes.get(..12) != Some(KTX2_IDENT.as_slice()) {
        return None;
    }
    let vk_format = u32_at(bytes, 12)?;
    let width = u32_at(bytes, 20)?;
    let height = u32_at(bytes, 24)?;
    if width == 0 || height == 0 {
        return None;
    }
    let declared = u32_at(bytes, 40)?;
    let level_count = declared.max(1) as usize;
    if level_count > 32 {
        return None;
    }
    let index_bytes = level_count.checked_mul(24)?;
    let index_end = 80usize.checked_add(index_bytes)?;
    if index_end > bytes.len() {
        return None;
    }
    let mut levels = Vec::with_capacity(level_count);
    let mut p = 80usize;
    while p < index_end {
        let off = u64_at(bytes, p)? as usize;
        let len = u64_at(bytes, p + 8)? as usize;
        let end = off.checked_add(len)?;
        if end > bytes.len() {
            return None;
        }
        let level = p.saturating_sub(80) / 24;
        let mw = (width >> level).max(1);
        let mh = (height >> level).max(1);
        let need = (mw as usize).checked_mul(4)?.checked_mul(mh as usize)?;
        if len < need {
            return None;
        }
        levels.push(bytes.get(off..end)?);
        p += 24;
    }
    if levels.len() != level_count {
        return None;
    }
    Some(Image {
        vk_format,
        width,
        height,
        levels,
    })
}

const KTX2_IDENT: [u8; 12] = [
    0xAB, b'K', b'T', b'X', b' ', b'2', b'0', 0xBB, b'\r', b'\n', 0x1A, b'\n',
];

fn u32_at(bytes: &[u8], off: usize) -> Option<u32> {
    let s = bytes.get(off..off.checked_add(4)?)?;
    let mut a = [0u8; 4];
    a.copy_from_slice(s);
    Some(u32::from_le_bytes(a))
}

#[allow(unsafe_code)]
fn u64_at(bytes: &[u8], off: usize) -> Option<u64> {
    let s = bytes.get(off..off.checked_add(8)?)?;
    let mut a = [0u8; 8];
    a.copy_from_slice(s);
    Some(u64::from_le_bytes(a))
}


#[allow(unsafe_code)]
fn block_on<F: Future>(fut: F) -> F::Output {
    static VT: RawWakerVTable = RawWakerVTable::new(
        |_| RawWaker::new(std::ptr::null(), &VT),
        |_| {},
        |_| {},
        |_| {},
    );
    let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VT)) };
    let mut cx = Context::from_waker(&waker);
    let mut fut = pin!(fut);
    loop {
        if let Poll::Ready(value) = fut.as_mut().poll(&mut cx) {
            return value;
        }
        thread::yield_now();
    }
}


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

struct Gpu {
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
    fn new(window: Arc<Window>, entries: &[Sprite]) -> Option<Self> {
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
                let path = format!("Projects/Subsystem-for-Arxumbra/Resources/{}.ktx2", entry.id);
                let raw = std::fs::read(&path).ok()?;
                let image = decode(&raw)?;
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

    fn resize(&mut self, w: u32, h: u32) {
        if w != 0 && h != 0 && (w != self.cfg.width || h != self.cfg.height) {
            self.cfg.width = w;
            self.cfg.height = h;
            self.vp = letterbox(w, h);
            self.surface.configure(&self.device, &self.cfg);
        }
    }

    fn render(&mut self) {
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



const TITLE: &str = "Linux-Subsystem-for-Arxumbra";
const EXIT_HOLD: Duration = Duration::from_secs(7);
const HOLD_TICK: Duration = Duration::from_millis(250);

struct App {
    entries: Vec<Sprite>,
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    esc_since: Option<Instant>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = WindowAttributes::default()
            .with_title(TITLE)
            .with_decorations(false)
            .with_fullscreen(Some(Fullscreen::Borderless(el.primary_monitor())));
        let window = match el.create_window(attrs) {
            Ok(window) => Arc::new(window),
            Err(_) => halt(),
        };
        let mut gpu = match Gpu::new(Arc::clone(&window), &self.entries) {
            Some(gpu) => gpu,
            None => halt(),
        };
        gpu.render();
        window.request_redraw();
        self.window = Some(window);
        self.gpu = Some(gpu);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::Resized(sz) => {
                if let Some(gpu) = &mut self.gpu {
                    gpu.resize(sz.width, sz.height);
                    gpu.render();
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(gpu) = &mut self.gpu {
                    gpu.render();
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::Escape),
                        state,
                        ..
                    },
                ..
            } => {
                let now = Instant::now();
                match state {
                    ElementState::Pressed => {
                        let since = *self.esc_since.get_or_insert(now);
                        if now.saturating_duration_since(since) >= EXIT_HOLD {
                            std::process::exit(0);
                        }
                        el.set_control_flow(ControlFlow::WaitUntil(now + HOLD_TICK));
                    }
                    ElementState::Released => {
                        self.esc_since = None;
                        el.set_control_flow(ControlFlow::Wait);
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        match self.esc_since {
            Some(since) => {
                let now = Instant::now();
                if now.saturating_duration_since(since) >= EXIT_HOLD {
                    std::process::exit(0);
                }
                el.set_control_flow(ControlFlow::WaitUntil(now + HOLD_TICK));
            }
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }
}

fn run_window(entries: &[Sprite]) {
    let el = match EventLoop::new() {
        Ok(el) => el,
        Err(_) => halt(),
    };
    el.set_control_flow(ControlFlow::Wait);
    let mut app = App {
        entries: entries.to_vec(),
        window: None,
        gpu: None,
        esc_since: None,
    };
    match el.run_app(&mut app) {
        Ok(()) | Err(_) => {}
    }
}


#[repr(C)]
struct WlDisplay {
    _private: [u8; 0],
}

#[repr(C)]
struct WlEventLoop {
    _private: [u8; 0],
}

#[repr(C)]
struct WlClient {
    _private: [u8; 0],
}

#[repr(C)]
struct WlResource {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WlMessage {
    name: *const c_char,
    signature: *const c_char,
    types: *const *const WlInterface,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WlInterface {
    name: *const c_char,
    version: i32,
    method_count: i32,
    methods: *const WlMessage,
    event_count: i32,
    events: *const WlMessage,
}

#[repr(C)]
struct WlArray {
    size: usize,
    alloc: usize,
    data: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
union WlArgument {
    i: i32,
    u: u32,
    s: *const c_char,
    o: *mut c_void,
    n: u32,
    a: *mut WlArray,
    h: i32,
}

impl WlArgument {
    const fn from_u(v: u32) -> Self {
        Self { u: v }
    }
}

impl WlInterface {
    const fn blank() -> Self {
        Self {
            name: std::ptr::null(),
            version: 0,
            method_count: 0,
            methods: std::ptr::null(),
            event_count: 0,
            events: std::ptr::null(),
        }
    }
}

impl WlMessage {
    const fn blank() -> Self {
        Self {
            name: std::ptr::null(),
            signature: std::ptr::null(),
            types: std::ptr::null(),
        }
    }
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

#[allow(unsafe_code)]
unsafe extern "C" {
    fn wl_display_create() -> *mut WlDisplay;
    fn wl_display_get_event_loop(display: *mut WlDisplay) -> *mut WlEventLoop;
    fn wl_display_flush_clients(display: *mut WlDisplay);
    #[allow(unsafe_code)]
    fn wl_global_create(
        display: *mut WlDisplay,
        interface: *const WlInterface,
        version: i32,
        data: *mut c_void,
        bind: unsafe extern "C" fn(*mut WlClient, *mut c_void, u32, u32),
    ) -> *mut c_void;
    fn wl_client_create(display: *mut WlDisplay, fd: RawFd) -> *mut WlClient;
    fn wl_event_loop_dispatch(loop_: *mut WlEventLoop, timeout: i32) -> i32;
    fn wl_event_loop_get_fd(loop_: *mut WlEventLoop) -> i32;
    fn wl_resource_create(
        client: *mut WlClient,
        interface: *const WlInterface,
        version: i32,
        id: u32,
    ) -> *mut WlResource;
    #[allow(unsafe_code)]
    fn wl_resource_set_dispatcher(
        resource: *mut WlResource,
        dispatcher: unsafe extern "C" fn(
            *const c_void,
            *mut WlResource,
            u32,
            *const WlMessage,
            *mut WlArgument,
        ) -> i32,
        implementation: *const c_void,
        data: *mut c_void,
        destroy: unsafe extern "C" fn(*mut WlResource),
    );
    fn wl_resource_destroy(resource: *mut WlResource);
    fn wl_resource_post_event_array(resource: *mut WlResource, opcode: u32, args: *mut WlArgument);
    fn wl_resource_get_user_data(resource: *mut WlResource) -> *mut c_void;
    fn wl_resource_get_client(resource: *mut WlResource) -> *mut WlClient;
    fn poll(fds: *mut PollFd, count: usize, timeout: i32) -> i32;
    fn signal(signum: i32, handler: usize) -> usize;
}

const POLLIN: i16 = 1;
const SIG_IGN: usize = 1;

#[derive(Clone, Copy)]
struct Display(*mut WlDisplay);

#[derive(Clone, Copy)]
struct Client(*mut WlClient);

#[derive(Clone, Copy)]
struct Resource(*mut WlResource);

impl Resource {
    fn null() -> Self {
        Self(std::ptr::null_mut())
    }

    fn is_null(self) -> bool {
        self.0.is_null()
    }

    #[allow(unsafe_code)]
    fn client(self) -> Client {
        if self.0.is_null() {
            return Client(std::ptr::null_mut());
        }
        Client(unsafe { wl_resource_get_client(self.0) })
    }

    #[allow(unsafe_code)]
    fn destroy(self) {
        if self.0.is_null() {
            return;
        }
        unsafe { wl_resource_destroy(self.0) }
    }

    #[allow(unsafe_code)]
    fn post(self, opcode: u32, args: &[EvArg]) {
        if self.0.is_null() || args.len() > 8 {
            return;
        }
        let mut raw = [WlArgument::from_u(0); 8];
        let mut array = WlArray {
            size: 0,
            alloc: 0,
            data: std::ptr::null_mut(),
        };
        for (i, arg) in args.iter().enumerate() {
            raw[i] = match *arg {
                EvArg::I(v) => WlArgument { i: v },
                EvArg::U(v) => WlArgument { u: v },
                EvArg::S(text) => WlArgument { s: text.as_ptr() },
                EvArg::EmptyArray => WlArgument { a: &mut array },
            };
        }
        unsafe { wl_resource_post_event_array(self.0, opcode, raw.as_mut_ptr()) }
    }
}

#[derive(Clone, Copy)]
enum EvArg {
    I(i32),
    U(u32),
    S(&'static CStr),
    EmptyArray,
}

#[allow(unsafe_code)]
fn ignore_signals() {
    unsafe {
        for sig in [1, 2, 3, 15, 20] {
            signal(sig, SIG_IGN);
        }
    }
}

#[allow(unsafe_code)]
fn display_create() -> Option<Display> {
    let ptr = unsafe { wl_display_create() };
    if ptr.is_null() {
        None
    } else {
        Some(Display(ptr))
    }
}

#[allow(unsafe_code)]
fn event_loop_fd(display: Display) -> Option<(i32, *mut WlEventLoop)> {
    if display.0.is_null() {
        return None;
    }
    let eloop = unsafe { wl_display_get_event_loop(display.0) };
    if eloop.is_null() {
        return None;
    }
    let fd = unsafe { wl_event_loop_get_fd(eloop) };
    if fd < 0 { None } else { Some((fd, eloop)) }
}

#[allow(unsafe_code)]
fn dispatch_loop(eloop: *mut WlEventLoop) {
    if eloop.is_null() {
        return;
    }
    unsafe {
        wl_event_loop_dispatch(eloop, 0);
    }
}

#[allow(unsafe_code)]
fn flush_clients(display: Display) {
    if display.0.is_null() {
        return;
    }
    unsafe { wl_display_flush_clients(display.0) }
}

#[allow(unsafe_code)]
fn add_global(
    display: Display,
    interface: *const WlInterface,
    version: i32,
    state: *mut c_void,
    which: GlobalSlot,
) -> bool {
    if display.0.is_null() || interface.is_null() || version <= 0 {
        return false;
    }
    let bind = match which {
        GlobalSlot::Compositor => bind_compositor,
        GlobalSlot::Shm => bind_shm,
        GlobalSlot::Output => bind_output,
        GlobalSlot::Seat => bind_seat,
        GlobalSlot::WmBase => bind_wm_base,
    };
    let global = unsafe { wl_global_create(display.0, interface, version, state, bind) };
    !global.is_null()
}

#[allow(unsafe_code)]
fn adopt_client(display: Display, fd: RawFd) {
    if display.0.is_null() || fd < 0 {
        return;
    }
    unsafe {
        wl_client_create(display.0, fd);
    }
}

#[allow(unsafe_code)]
fn create_resource(
    client: Client,
    interface: *const WlInterface,
    version: i32,
    id: u32,
) -> Resource {
    if client.0.is_null() || interface.is_null() || id == 0 {
        return Resource(std::ptr::null_mut());
    }
    Resource(unsafe { wl_resource_create(client.0, interface, version, id) })
}

#[allow(unsafe_code)]
fn arm(resource: Resource, tag: *mut Tag) {
    if resource.0.is_null() || tag.is_null() {
        return;
    }
    unsafe {
        wl_resource_set_dispatcher(
            resource.0,
            trampoline,
            std::ptr::null(),
            tag.cast(),
            destroy_tag,
        );
    }
}

#[allow(unsafe_code)]
fn poll_pair(listener: i32, display_fd: i32) {
    if listener < 0 || display_fd < 0 {
        return;
    }
    let mut fds = [
        PollFd {
            fd: listener,
            events: POLLIN,
            revents: 0,
        },
        PollFd {
            fd: display_fd,
            events: POLLIN,
            revents: 0,
        },
    ];
    unsafe {
        poll(fds.as_mut_ptr(), fds.len(), -1);
    }
}

#[derive(Clone, Copy)]
enum GlobalSlot {
    Compositor,
    Shm,
    Output,
    Seat,
    WmBase,
}

#[allow(unsafe_code)]
unsafe extern "C" fn destroy_tag(resource: *mut WlResource) {
    if resource.is_null() {
        return;
    }
    let ptr = unsafe { wl_resource_get_user_data(resource) } as *mut Tag;
    if !ptr.is_null() {
        drop(unsafe { Box::from_raw(ptr) });
    }
}

#[allow(unsafe_code)]
unsafe extern "C" fn trampoline(
    _implementation: *const c_void,
    target: *mut WlResource,
    opcode: u32,
    message: *const WlMessage,
    args: *mut WlArgument,
) -> i32 {
    if target.is_null() {
        return 0;
    }
    let tag_ptr = unsafe { wl_resource_get_user_data(target) } as *mut Tag;
    if tag_ptr.is_null() {
        return 0;
    }
    let tag = unsafe { &*tag_ptr };
    if tag.state.is_null() {
        return 0;
    }
    let state = tag.state;
    let kind = tag.kind;
    let mut incoming = Incoming {
        resource: Resource(target),
        kind,
        opcode: opcode as u16,
        has_object: false,
        object: Resource(std::ptr::null_mut()),
        has_new_id: false,
        new_id: 0,
    };
    if !message.is_null() && !args.is_null() {
        let sig_ptr = unsafe { (*message).signature };
        if !sig_ptr.is_null() {
            let sig = unsafe { CStr::from_ptr(sig_ptr) };
            match first_code(sig.to_bytes()) {
                b'o' => {
                    let obj = unsafe { (*args).o } as *mut WlResource;
                    incoming.has_object = true;
                    incoming.object = Resource(obj);
                }
                b'n' => {
                    incoming.has_new_id = true;
                    incoming.new_id = unsafe { (*args).n };
                }
                _ => {}
            }
        }
    }
    handle_request(unsafe { &mut *state }, incoming);
    0
}

fn first_code(sig: &[u8]) -> u8 {
    for &b in sig {
        if b.is_ascii_digit() || b == b'?' {
            continue;
        }
        return b;
    }
    0
}

#[allow(unsafe_code)]
unsafe extern "C" fn bind_compositor(
    client: *mut WlClient,
    data: *mut c_void,
    version: u32,
    id: u32,
) {
    bind(client, data, version, id, Kind::Compositor);
}
#[allow(unsafe_code)]
unsafe extern "C" fn bind_shm(client: *mut WlClient, data: *mut c_void, version: u32, id: u32) {
    bind(client, data, version, id, Kind::Shm);
}
#[allow(unsafe_code)]
unsafe extern "C" fn bind_output(client: *mut WlClient, data: *mut c_void, version: u32, id: u32) {
    bind(client, data, version, id, Kind::Output);
}
#[allow(unsafe_code)]
unsafe extern "C" fn bind_seat(client: *mut WlClient, data: *mut c_void, version: u32, id: u32) {
    bind(client, data, version, id, Kind::Seat);
}
#[allow(unsafe_code)]
unsafe extern "C" fn bind_wm_base(client: *mut WlClient, data: *mut c_void, version: u32, id: u32) {
    bind(client, data, version, id, Kind::WmBase);
}

#[allow(unsafe_code)]
fn bind(client: *mut WlClient, data: *mut c_void, version: u32, id: u32, kind: Kind) {
    if client.is_null() || data.is_null() || id == 0 {
        return;
    }
    handle_bind(
        unsafe { &mut *(data as *mut State) },
        Client(client),
        version,
        id,
        kind,
    );
}


struct Tables {
    callback: WlInterface,
    buffer: WlInterface,
    region: WlInterface,
    surface: WlInterface,
    compositor: WlInterface,
    shm_pool: WlInterface,
    shm: WlInterface,
    output: WlInterface,
    pointer: WlInterface,
    keyboard: WlInterface,
    touch: WlInterface,
    seat: WlInterface,
    positioner: WlInterface,
    toplevel: WlInterface,
    xdg_surface: WlInterface,
    wm_base: WlInterface,

    callback_events: [WlMessage; 1],
    buffer_methods: [WlMessage; 1],
    buffer_events: [WlMessage; 1],
    region_methods: [WlMessage; 3],
    surface_methods: [WlMessage; 7],
    compositor_methods: [WlMessage; 2],
    shm_pool_methods: [WlMessage; 3],
    shm_methods: [WlMessage; 1],
    shm_events: [WlMessage; 1],
    output_methods: [WlMessage; 1],
    output_events: [WlMessage; 6],
    pointer_methods: [WlMessage; 2],
    keyboard_methods: [WlMessage; 1],
    touch_methods: [WlMessage; 1],
    seat_methods: [WlMessage; 4],
    seat_events: [WlMessage; 2],
    positioner_methods: [WlMessage; 1],
    toplevel_methods: [WlMessage; 1],
    toplevel_events: [WlMessage; 1],
    xdg_surface_methods: [WlMessage; 2],
    xdg_surface_events: [WlMessage; 1],
    wm_methods: [WlMessage; 4],
    wm_events: [WlMessage; 1],

    attach_types: [*const WlInterface; 3],
    frame_types: [*const WlInterface; 1],
    region_types: [*const WlInterface; 1],
    comp_surface_types: [*const WlInterface; 1],
    comp_region_types: [*const WlInterface; 1],
    pool_buffer_types: [*const WlInterface; 6],
    pool_types: [*const WlInterface; 3],
    cursor_types: [*const WlInterface; 4],
    pointer_types: [*const WlInterface; 1],
    keyboard_types: [*const WlInterface; 1],
    touch_types: [*const WlInterface; 1],
    positioner_types: [*const WlInterface; 1],
    xdg_types: [*const WlInterface; 2],
    toplevel_types: [*const WlInterface; 1],
}

fn msg(name: &'static CStr, signature: &'static CStr) -> WlMessage {
    WlMessage {
        name: name.as_ptr(),
        signature: signature.as_ptr(),
        types: std::ptr::null(),
    }
}

fn face(
    slot: &mut WlInterface,
    name: &'static CStr,
    version: i32,
    methods: *const WlMessage,
    method_count: i32,
    events: *const WlMessage,
    event_count: i32,
) {
    slot.name = name.as_ptr();
    slot.version = version;
    slot.methods = methods;
    slot.method_count = method_count;
    slot.events = events;
    slot.event_count = event_count;
}

impl Tables {
    fn new() -> Self {
        Self {
            callback: WlInterface::blank(),
            buffer: WlInterface::blank(),
            region: WlInterface::blank(),
            surface: WlInterface::blank(),
            compositor: WlInterface::blank(),
            shm_pool: WlInterface::blank(),
            shm: WlInterface::blank(),
            output: WlInterface::blank(),
            pointer: WlInterface::blank(),
            keyboard: WlInterface::blank(),
            touch: WlInterface::blank(),
            seat: WlInterface::blank(),
            positioner: WlInterface::blank(),
            toplevel: WlInterface::blank(),
            xdg_surface: WlInterface::blank(),
            wm_base: WlInterface::blank(),
            callback_events: [WlMessage::blank()],
            buffer_methods: [WlMessage::blank()],
            buffer_events: [WlMessage::blank()],
            region_methods: [WlMessage::blank(); 3],
            surface_methods: [WlMessage::blank(); 7],
            compositor_methods: [WlMessage::blank(); 2],
            shm_pool_methods: [WlMessage::blank(); 3],
            shm_methods: [WlMessage::blank()],
            shm_events: [WlMessage::blank()],
            output_methods: [WlMessage::blank()],
            output_events: [WlMessage::blank(); 6],
            pointer_methods: [WlMessage::blank(); 2],
            keyboard_methods: [WlMessage::blank()],
            touch_methods: [WlMessage::blank()],
            seat_methods: [WlMessage::blank(); 4],
            seat_events: [WlMessage::blank(); 2],
            positioner_methods: [WlMessage::blank()],
            toplevel_methods: [WlMessage::blank()],
            toplevel_events: [WlMessage::blank()],
            xdg_surface_methods: [WlMessage::blank(); 2],
            xdg_surface_events: [WlMessage::blank()],
            wm_methods: [WlMessage::blank(); 4],
            wm_events: [WlMessage::blank()],
            attach_types: [std::ptr::null(); 3],
            frame_types: [std::ptr::null()],
            region_types: [std::ptr::null()],
            comp_surface_types: [std::ptr::null()],
            comp_region_types: [std::ptr::null()],
            pool_buffer_types: [std::ptr::null(); 6],
            pool_types: [std::ptr::null(); 3],
            cursor_types: [std::ptr::null(); 4],
            pointer_types: [std::ptr::null()],
            keyboard_types: [std::ptr::null()],
            touch_types: [std::ptr::null()],
            positioner_types: [std::ptr::null()],
            xdg_types: [std::ptr::null(); 2],
            toplevel_types: [std::ptr::null()],
        }
    }

    fn ptr(&self, kind: Kind) -> *const WlInterface {
        match kind {
            Kind::Callback => &self.callback,
            Kind::Buffer => &self.buffer,
            Kind::Region => &self.region,
            Kind::Surface => &self.surface,
            Kind::Compositor => &self.compositor,
            Kind::ShmPool => &self.shm_pool,
            Kind::Shm => &self.shm,
            Kind::Output => &self.output,
            Kind::Pointer => &self.pointer,
            Kind::Keyboard => &self.keyboard,
            Kind::Touch => &self.touch,
            Kind::Seat => &self.seat,
            Kind::Positioner => &self.positioner,
            Kind::Toplevel => &self.toplevel,
            Kind::XdgSurface => &self.xdg_surface,
            Kind::WmBase => &self.wm_base,
            Kind::Inert => std::ptr::null(),
        }
    }

    fn version(kind: Kind) -> i32 {
        match kind {
            Kind::Callback | Kind::Buffer | Kind::Region | Kind::ShmPool | Kind::Shm => 1,
            Kind::Surface | Kind::Compositor => 5,
            Kind::Output | Kind::Positioner | Kind::Toplevel | Kind::XdgSurface | Kind::WmBase => 4,
            Kind::Pointer | Kind::Keyboard | Kind::Touch | Kind::Seat => 7,
            Kind::Inert => 0,
        }
    }
}

fn wire(t: &mut Tables) {
    t.callback_events[0] = msg(c"done", c"u");
    t.buffer_methods[0] = msg(c"destroy", c"");
    t.buffer_events[0] = msg(c"release", c"");
    t.region_methods[0] = msg(c"destroy", c"");
    t.region_methods[1] = msg(c"add", c"iiii");
    t.region_methods[2] = msg(c"subtract", c"iiii");
    t.surface_methods[0] = msg(c"destroy", c"");
    t.surface_methods[1] = msg(c"attach", c"?oii");
    t.surface_methods[2] = msg(c"damage", c"iiii");
    t.surface_methods[3] = msg(c"frame", c"n");
    t.surface_methods[4] = msg(c"set_opaque_region", c"?o");
    t.surface_methods[5] = msg(c"set_input_region", c"?o");
    t.surface_methods[6] = msg(c"commit", c"");
    t.compositor_methods[0] = msg(c"create_surface", c"n");
    t.compositor_methods[1] = msg(c"create_region", c"n");
    t.shm_pool_methods[0] = msg(c"create_buffer", c"niiiiu");
    t.shm_pool_methods[1] = msg(c"destroy", c"");
    t.shm_pool_methods[2] = msg(c"resize", c"i");
    t.shm_methods[0] = msg(c"create_pool", c"nhi");
    t.shm_events[0] = msg(c"format", c"u");
    t.output_methods[0] = msg(c"release", c"3");
    t.output_events[0] = msg(c"geometry", c"iiiiissi");
    t.output_events[1] = msg(c"mode", c"uiii");
    t.output_events[2] = msg(c"done", c"2");
    t.output_events[3] = msg(c"scale", c"2i");
    t.output_events[4] = msg(c"name", c"4s");
    t.output_events[5] = msg(c"description", c"4s");
    t.pointer_methods[0] = msg(c"set_cursor", c"u?oii");
    t.pointer_methods[1] = msg(c"release", c"3");
    t.keyboard_methods[0] = msg(c"release", c"3");
    t.touch_methods[0] = msg(c"release", c"3");
    t.seat_methods[0] = msg(c"get_pointer", c"n");
    t.seat_methods[1] = msg(c"get_keyboard", c"n");
    t.seat_methods[2] = msg(c"get_touch", c"n");
    t.seat_methods[3] = msg(c"release", c"5");
    t.seat_events[0] = msg(c"capabilities", c"u");
    t.seat_events[1] = msg(c"name", c"2s");
    t.positioner_methods[0] = msg(c"destroy", c"");
    t.toplevel_methods[0] = msg(c"destroy", c"");
    t.toplevel_events[0] = msg(c"configure", c"iia");
    t.xdg_surface_methods[0] = msg(c"destroy", c"");
    t.xdg_surface_methods[1] = msg(c"get_toplevel", c"n");
    t.xdg_surface_events[0] = msg(c"configure", c"u");
    t.wm_methods[0] = msg(c"destroy", c"");
    t.wm_methods[1] = msg(c"create_positioner", c"n");
    t.wm_methods[2] = msg(c"get_xdg_surface", c"no");
    t.wm_methods[3] = msg(c"pong", c"u");
    t.wm_events[0] = msg(c"ping", c"u");

    face(
        &mut t.callback,
        c"wl_callback",
        1,
        std::ptr::null(),
        0,
        t.callback_events.as_ptr(),
        1,
    );
    face(
        &mut t.buffer,
        c"wl_buffer",
        1,
        t.buffer_methods.as_ptr(),
        1,
        t.buffer_events.as_ptr(),
        1,
    );
    face(
        &mut t.region,
        c"wl_region",
        1,
        t.region_methods.as_ptr(),
        3,
        std::ptr::null(),
        0,
    );
    face(
        &mut t.surface,
        c"wl_surface",
        5,
        t.surface_methods.as_ptr(),
        7,
        std::ptr::null(),
        0,
    );
    face(
        &mut t.compositor,
        c"wl_compositor",
        5,
        t.compositor_methods.as_ptr(),
        2,
        std::ptr::null(),
        0,
    );
    face(
        &mut t.shm_pool,
        c"wl_shm_pool",
        1,
        t.shm_pool_methods.as_ptr(),
        3,
        std::ptr::null(),
        0,
    );
    face(
        &mut t.shm,
        c"wl_shm",
        1,
        t.shm_methods.as_ptr(),
        1,
        t.shm_events.as_ptr(),
        1,
    );
    face(
        &mut t.output,
        c"wl_output",
        4,
        t.output_methods.as_ptr(),
        1,
        t.output_events.as_ptr(),
        6,
    );
    face(
        &mut t.pointer,
        c"wl_pointer",
        7,
        t.pointer_methods.as_ptr(),
        2,
        std::ptr::null(),
        0,
    );
    face(
        &mut t.keyboard,
        c"wl_keyboard",
        7,
        t.keyboard_methods.as_ptr(),
        1,
        std::ptr::null(),
        0,
    );
    face(
        &mut t.touch,
        c"wl_touch",
        7,
        t.touch_methods.as_ptr(),
        1,
        std::ptr::null(),
        0,
    );
    face(
        &mut t.seat,
        c"wl_seat",
        7,
        t.seat_methods.as_ptr(),
        4,
        t.seat_events.as_ptr(),
        2,
    );
    face(
        &mut t.positioner,
        c"xdg_positioner",
        4,
        t.positioner_methods.as_ptr(),
        1,
        std::ptr::null(),
        0,
    );
    face(
        &mut t.toplevel,
        c"xdg_toplevel",
        4,
        t.toplevel_methods.as_ptr(),
        1,
        t.toplevel_events.as_ptr(),
        1,
    );
    face(
        &mut t.xdg_surface,
        c"xdg_surface",
        4,
        t.xdg_surface_methods.as_ptr(),
        2,
        t.xdg_surface_events.as_ptr(),
        1,
    );
    face(
        &mut t.wm_base,
        c"xdg_wm_base",
        4,
        t.wm_methods.as_ptr(),
        4,
        t.wm_events.as_ptr(),
        1,
    );

    t.attach_types[0] = &t.buffer;
    t.attach_types[1] = std::ptr::null();
    t.attach_types[2] = std::ptr::null();
    t.frame_types[0] = &t.callback;
    t.region_types[0] = &t.region;
    t.comp_surface_types[0] = &t.surface;
    t.comp_region_types[0] = &t.region;
    t.pool_buffer_types[0] = &t.buffer;
    t.pool_types[0] = &t.shm_pool;
    t.cursor_types[1] = &t.surface;
    t.pointer_types[0] = &t.pointer;
    t.keyboard_types[0] = &t.keyboard;
    t.touch_types[0] = &t.touch;
    t.positioner_types[0] = &t.positioner;
    t.xdg_types[0] = &t.xdg_surface;
    t.xdg_types[1] = &t.surface;
    t.toplevel_types[0] = &t.toplevel;

    t.surface_methods[1].types = t.attach_types.as_ptr();
    t.surface_methods[3].types = t.frame_types.as_ptr();
    t.surface_methods[4].types = t.region_types.as_ptr();
    t.surface_methods[5].types = t.region_types.as_ptr();
    t.compositor_methods[0].types = t.comp_surface_types.as_ptr();
    t.compositor_methods[1].types = t.comp_region_types.as_ptr();
    t.shm_pool_methods[0].types = t.pool_buffer_types.as_ptr();
    t.shm_methods[0].types = t.pool_types.as_ptr();
    t.pointer_methods[0].types = t.cursor_types.as_ptr();
    t.seat_methods[0].types = t.pointer_types.as_ptr();
    t.seat_methods[1].types = t.keyboard_types.as_ptr();
    t.seat_methods[2].types = t.touch_types.as_ptr();
    t.wm_methods[1].types = t.positioner_types.as_ptr();
    t.wm_methods[2].types = t.xdg_types.as_ptr();
    t.xdg_surface_methods[1].types = t.toplevel_types.as_ptr();
}


const COMP_W: i32 = 1920;
const COMP_H: i32 = 1080;
const COMP_HZ: i32 = 60_000;
const NAME: &str = "Linux-Subsystem-for-Arxumbra";
const KIND_N: usize = 17;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Kind {
    Inert = 0,
    Compositor = 1,
    Surface = 2,
    Shm = 3,
    ShmPool = 4,
    Seat = 5,
    WmBase = 6,
    XdgSurface = 7,
    Region = 8,
    Buffer = 9,
    Callback = 10,
    Output = 11,
    Pointer = 12,
    Keyboard = 13,
    Touch = 14,
    Positioner = 15,
    Toplevel = 16,
}

const KINDS: [Kind; KIND_N] = [
    Kind::Inert,
    Kind::Compositor,
    Kind::Surface,
    Kind::Shm,
    Kind::ShmPool,
    Kind::Seat,
    Kind::WmBase,
    Kind::XdgSurface,
    Kind::Region,
    Kind::Buffer,
    Kind::Callback,
    Kind::Output,
    Kind::Pointer,
    Kind::Keyboard,
    Kind::Touch,
    Kind::Positioner,
    Kind::Toplevel,
];

#[derive(Clone, Copy)]
struct IfaceInfo {
    ptr: *const WlInterface,
    version: i32,
}

struct State {
    serial: u32,
    bufs: Vec<Resource>,
    cbs: Vec<Resource>,
    ifaces: [IfaceInfo; KIND_N],
}

struct Tag {
    state: *mut State,
    kind: Kind,
}

struct Incoming {
    resource: Resource,
    kind: Kind,
    opcode: u16,
    has_object: bool,
    object: Resource,
    has_new_id: bool,
    new_id: u32,
}

impl State {
    fn from_tables(tables: &Tables) -> Self {
        let mut ifaces = [IfaceInfo {
            ptr: std::ptr::null(),
            version: 0,
        }; KIND_N];
        for kind in KINDS {
            if let Some(slot) = ifaces.get_mut(kind as usize) {
                slot.ptr = tables.ptr(kind);
                slot.version = Tables::version(kind);
            }
        }
        Self {
            serial: 1,
            bufs: Vec::with_capacity(4),
            cbs: Vec::with_capacity(4),
            ifaces,
        }
    }

    fn next_serial(&mut self) -> u32 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }

    fn flush_frame(&mut self) {
        for buffer in self.bufs.drain(..) {
            buffer.post(0, &[]);
        }
        if !self.cbs.is_empty() {
            let serial = self.next_serial();
            for callback in self.cbs.drain(..) {
                callback.post(0, &[EvArg::U(serial)]);
                callback.destroy();
            }
        }
    }

    fn make_resource(&mut self, client: Client, kind: Kind, id: u32) -> Resource {
        let Some(info) = self.ifaces.get(kind as usize).copied() else {
            return Resource::null();
        };
        if info.ptr.is_null() || id == 0 {
            return Resource::null();
        }
        let resource = create_resource(client, info.ptr, info.version, id);
        if resource.is_null() {
            return resource;
        }
        let tag = Box::into_raw(Box::new(Tag { state: self, kind }));
        arm(resource, tag);
        resource
    }
}

fn child_kind(parent: Kind, opcode: u16) -> Option<Kind> {
    Some(match (parent, opcode) {
        (Kind::Compositor, 0) => Kind::Surface,
        (Kind::Compositor, 1) => Kind::Region,
        (Kind::Shm, 0) => Kind::ShmPool,
        (Kind::ShmPool, 0) => Kind::Buffer,
        (Kind::Surface, 3) => Kind::Callback,
        (Kind::Seat, 0) => Kind::Pointer,
        (Kind::Seat, 1) => Kind::Keyboard,
        (Kind::Seat, 2) => Kind::Touch,
        (Kind::WmBase, 1) => Kind::Positioner,
        (Kind::WmBase, 2) => Kind::XdgSurface,
        (Kind::XdgSurface, 1) => Kind::Toplevel,
        _ => return None,
    })
}

fn is_destructor(kind: Kind, opcode: u16) -> bool {
    matches!(
        (kind, opcode),
        (Kind::Buffer, 0)
            | (Kind::Region, 0)
            | (Kind::Surface, 0)
            | (Kind::ShmPool, 1)
            | (Kind::Output, 0)
            | (Kind::Pointer, 1)
            | (Kind::Keyboard, 0)
            | (Kind::Touch, 0)
            | (Kind::Seat, 3)
            | (Kind::Positioner, 0)
            | (Kind::Toplevel, 0)
            | (Kind::XdgSurface, 0)
            | (Kind::WmBase, 0)
    )
}

fn handle_bind(state: &mut State, client: Client, version: u32, id: u32, kind: Kind) {
    let Some(info) = state.ifaces.get(kind as usize).copied() else {
        return;
    };
    let mut ver = version.min(i32::MAX as u32) as i32;
    if ver <= 0 || ver > info.version {
        ver = info.version;
    }
    let resource = create_resource(client, info.ptr, ver, id);
    if resource.is_null() {
        return;
    }
    let tag = Box::into_raw(Box::new(Tag { state, kind }));
    arm(resource, tag);
    match kind {
        Kind::Shm => {
            resource.post(0, &[EvArg::U(0)]);
            resource.post(0, &[EvArg::U(1)]);
        }
        Kind::Output => {
            resource.post(
                0,
                &[
                    EvArg::I(0),
                    EvArg::I(0),
                    EvArg::I(600),
                    EvArg::I(340),
                    EvArg::I(0),
                    EvArg::S(c"Linux-Subsystem-for-Arxumbra"),
                    EvArg::S(c"Virtual-0"),
                    EvArg::I(0),
                ],
            );
            resource.post(
                1,
                &[
                    EvArg::U(3),
                    EvArg::I(COMP_W),
                    EvArg::I(COMP_H),
                    EvArg::I(COMP_HZ),
                ],
            );
            resource.post(3, &[EvArg::I(1)]);
            resource.post(2, &[]);
        }
        Kind::Seat => {
            resource.post(0, &[EvArg::U(3)]);
            resource.post(1, &[EvArg::S(c"seat0")]);
        }
        _ => {}
    }
}

fn handle_request(state: &mut State, incoming: Incoming) {
    let child = if incoming.has_new_id {
        match child_kind(incoming.kind, incoming.opcode) {
            Some(kind) => state.make_resource(incoming.resource.client(), kind, incoming.new_id),
            None => Resource::null(),
        }
    } else {
        Resource::null()
    };
    match (incoming.kind, incoming.opcode) {
        (Kind::Surface, 1) => {
            if incoming.has_object && !incoming.object.is_null() {
                state.bufs.push(incoming.object);
            }
        }
        (Kind::Surface, 3) => {
            if !child.is_null() {
                state.cbs.push(child);
            }
        }
        (Kind::Surface, 6) => state.flush_frame(),
        (Kind::XdgSurface, 1) => {
            if !child.is_null() {
                child.post(0, &[EvArg::I(COMP_W), EvArg::I(COMP_H), EvArg::EmptyArray]);
                let serial = state.next_serial();
                incoming.resource.post(0, &[EvArg::U(serial)]);
            }
        }
        _ => {}
    }
    if is_destructor(incoming.kind, incoming.opcode) {
        incoming.resource.destroy();
    }
}

fn spawn_compositor() {
    ignore_signals();
    let base = match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from("/run"),
    };
    let path = base.join(NAME);
    match std::fs::remove_file(&path) {
        Ok(()) | Err(_) => {}
    }
    let listener = match UnixListener::bind(&path) {
        Ok(listener) => listener,
        Err(_) => halt(),
    };
    match listener.set_nonblocking(true) {
        Ok(()) | Err(_) => {}
    }
    match thread::Builder::new()
        .name(NAME.to_owned())
        .spawn(move || compositor_loop(listener))
    {
        Ok(_) | Err(_) => {}
    }
}

fn compositor_loop(listener: UnixListener) {
    let Some(display) = display_create() else {
        halt()
    };
    let mut tables = Tables::new();
    wire(&mut tables);
    let mut state = State::from_tables(&tables);
    let state_ptr: *mut State = &mut state;
    let globals = [
        (Kind::Compositor, GlobalSlot::Compositor),
        (Kind::Shm, GlobalSlot::Shm),
        (Kind::Output, GlobalSlot::Output),
        (Kind::Seat, GlobalSlot::Seat),
        (Kind::WmBase, GlobalSlot::WmBase),
    ];
    for (kind, slot) in globals {
        if !add_global(
            display,
            tables.ptr(kind),
            Tables::version(kind),
            state_ptr.cast(),
            slot,
        ) {
            halt();
        }
    }
    let Some((display_fd, eloop)) = event_loop_fd(display) else {
        halt()
    };
    let listen_fd = listener.as_raw_fd();
    loop {
        while let Ok((stream, _)) = listener.accept() {
            match stream.set_nonblocking(true) {
                Ok(()) | Err(_) => {}
            }
            adopt_client(display, stream.into_raw_fd());
        }
        dispatch_loop(eloop);
        state.flush_frame();
        flush_clients(display);
        poll_pair(listen_fd, display_fd);
    }
}

#[cfg(test)]
#[allow(unsafe_code, clippy::panic, clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn shipped_scene_matches_archive_parser() {
        let spec = parse(include_bytes!("../../../Projects/Subsystem-for-Arxumbra/Src/Entry-point"));
        assert_eq!(spec.kind, 2);
        assert_eq!(spec.sprites.len(), 154);
        assert_eq!(
            spec.sprites
                .iter()
                .map(|s| s.id)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            39
        );
        let first = spec.sprites.first().copied();
        assert_eq!(first.map(|s| s.id), Some(0));
        assert_eq!(
            first.map(|s| s.rect.map(f32::to_bits)),
            Some([0, 0, 0x3f80_0000, 0x3f80_0000])
        );
        let second = spec.sprites.get(1).copied();
        assert_eq!(second.map(|s| s.id), Some(1));
        assert_eq!(
            second.map(|s| s.rect.map(f32::to_bits)),
            Some([0x3b19_9dcb, 0x3ab6_0f1b, 0x3f7e_ccd5, 0x3ef9_999a])
        );
        let last = spec.sprites.last().copied();
        assert_eq!(
            last.map(|s| (s.id, s.rect.map(f32::to_bits))),
            Some((46, [0x3f64_7c52, 0x3ec5_45c8, 0x3c91_3405, 0x3d1a_bc0e]))
        );
    }

    #[test]
    fn crlf_blank_and_lenient_forms() {
        let raw = include_bytes!("../../../Projects/Subsystem-for-Arxumbra/Src/Entry-point");
        let mut crlf = Vec::with_capacity(raw.len() * 2);
        for &b in raw {
            if b == b'\n' {
                crlf.push(b'\r');
            }
            crlf.push(b);
        }
        assert_eq!(parse(raw), parse(&crlf));

        let spec = parse(b"0\n\n  ignored\n");
        assert_eq!(spec.kind, 0);
        assert!(spec.sprites.is_empty());

        let spec = parse(b"1:\n");
        assert_eq!(spec.kind, 1);
        assert!(spec.sprites.is_empty());

        let spec = parse(b"9\n  1:\n    0\n");
        assert_eq!(spec.kind, 9);
        assert!(spec.sprites.is_empty());

        let spec = parse(b"2\n  ab7x:\n    1.5\n    -2\n    3\n    4\n    5\n");
        assert_eq!(spec.kind, 2);
        assert_eq!(spec.sprites.len(), 1);
        assert_eq!(spec.sprites[0].id, 7);
        assert_eq!(spec.sprites[0].rect[0].to_bits(), 1.5f32.to_bits());
        assert_eq!(spec.sprites[0].rect[1].to_bits(), (-2.0f32).to_bits());
        assert_eq!(spec.sprites[0].rect[2].to_bits(), 3.0f32.to_bits());
        assert_eq!(spec.sprites[0].rect[3].to_bits(), 4.0f32.to_bits());

        let spec = parse(b"2\n  3:\n    1\n    2\n    3\n");
        assert!(spec.sprites.is_empty());

        let spec = parse(b"\t2:\n  4:\n    8\n    8\n    8\n    8\n");
        assert_eq!(spec.kind, 2);
        assert_eq!(spec.sprites.len(), 1);
        assert_eq!(spec.sprites[0].id, 4);

        let spec = parse(b"");
        assert_eq!(spec.kind, 2);
        assert!(spec.sprites.is_empty());
    }

    #[test]
    fn shipped_tiny_texture() {
        let bytes = include_bytes!("../../../Projects/Subsystem-for-Arxumbra/Resources/0.ktx2");
        let Some(image) = decode(bytes) else {
            panic!("0.ktx2");
        };
        assert_eq!(image.vk_format, 43);
        assert_eq!((image.width, image.height), (2, 2));
        assert_eq!(image.levels.len(), 2);
        assert_eq!(image.levels[0].len(), 16);
    }

    #[test]
    fn rejects_truncated_and_overflow() {
        assert!(decode(&[]).is_none());
        assert!(decode(&[0; 79]).is_none());
        let mut bad = include_bytes!("../../../Projects/Subsystem-for-Arxumbra/Resources/0.ktx2").to_vec();
        bad.truncate(100);
        assert!(decode(&bad).is_none());
        let mut zero = include_bytes!("../../../Projects/Subsystem-for-Arxumbra/Resources/0.ktx2").to_vec();
        zero[20..24].copy_from_slice(&0u32.to_le_bytes());
        assert!(decode(&zero).is_none());
    }

    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    #[test]
    fn protocol_matches_archive_globals_and_configure() {
        let dir = "/tmp/sfa-rt";
        let _ = std::fs::create_dir_all(dir);
        unsafe { std::env::set_var("XDG_RUNTIME_DIR", dir) };
        spawn_compositor();
        let path = std::path::Path::new(dir).join(NAME);
        let mut stream = None;
        for _ in 0..50 {
            if let Ok(sock) = UnixStream::connect(&path) {
                stream = Some(sock);
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let mut stream = stream.expect("compositor socket");
        stream
            .set_read_timeout(Some(Duration::from_millis(200)))
            .expect("timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(1)))
            .expect("write timeout");

        write_msg(&mut stream, 1, 1, &2u32.to_ne_bytes());
        let globals = wait_msgs(&mut stream, |msgs| {
            msgs.iter().filter(|(id, _, _)| *id == 2).count() >= 5
        });
        let mut found = Vec::new();
        for (id, op, payload) in &globals {
            if *id == 2 && *op == 0 {
                let mut p = payload.as_slice();
                let name = take_u32(&mut p).expect("name");
                let iface = take_str(&mut p).expect("iface");
                let version = take_u32(&mut p).expect("ver");
                found.push((name, iface, version));
            }
        }
        let expect = [
            ("wl_compositor", 5u32),
            ("wl_shm", 1),
            ("wl_output", 4),
            ("wl_seat", 7),
            ("xdg_wm_base", 4),
        ];
        assert_eq!(found.len(), 5, "{found:?}");
        for (i, (iface, ver)) in expect.iter().enumerate() {
            assert_eq!(found[i].1, *iface, "{found:?}");
            assert_eq!(found[i].2, *ver, "{found:?}");
        }

        let mut next_id = 3u32;
        let mut ids = std::collections::HashMap::new();
        for (name, iface, version) in &found {
            let mut payload = Vec::new();
            payload.extend(name.to_ne_bytes());
            push_str(&mut payload, iface);
            payload.extend(version.to_ne_bytes());
            payload.extend(next_id.to_ne_bytes());
            write_msg(&mut stream, 2, 0, &payload);
            ids.insert(iface.clone(), next_id);
            next_id += 1;
        }
        let bound = wait_msgs(&mut stream, |msgs| {
            msgs.iter()
                .any(|(id, op, _)| *id == ids["wl_shm"] && *op == 0)
                && msgs
                    .iter()
                    .any(|(id, op, _)| *id == ids["wl_output"] && *op == 2)
                && msgs
                    .iter()
                    .any(|(id, op, _)| *id == ids["wl_seat"] && *op == 1)
        });
        let shm: Vec<_> = bound
            .iter()
            .filter(|(id, _, _)| *id == ids["wl_shm"])
            .collect();
        assert!(shm.len() >= 2, "{shm:?}");
        assert_eq!(shm[0].1, 0);
        assert_eq!(take_u32(&mut shm[0].2.as_slice()), Some(0));
        assert_eq!(shm[1].1, 0);
        assert_eq!(take_u32(&mut shm[1].2.as_slice()), Some(1));

        let output: Vec<_> = bound
            .iter()
            .filter(|(id, _, _)| *id == ids["wl_output"])
            .map(|m| (m.1, m.2.clone()))
            .collect();
        assert!(output.len() >= 4, "{output:?}");
        assert_eq!(output[0].0, 0, "geometry first");
        let mut geo = output[0].1.as_slice();
        assert_eq!(take_i32(&mut geo), Some(0));
        assert_eq!(take_i32(&mut geo), Some(0));
        assert_eq!(take_i32(&mut geo), Some(600));
        assert_eq!(take_i32(&mut geo), Some(340));
        assert_eq!(take_i32(&mut geo), Some(0));
        assert_eq!(
            take_str(&mut geo).as_deref(),
            Some("Linux-Subsystem-for-Arxumbra")
        );
        assert_eq!(take_str(&mut geo).as_deref(), Some("Virtual-0"));
        assert_eq!(take_i32(&mut geo), Some(0));
        assert_eq!(output[1].0, 1, "mode");
        let mut mode = output[1].1.as_slice();
        assert_eq!(take_u32(&mut mode), Some(3));
        assert_eq!(take_i32(&mut mode), Some(1920));
        assert_eq!(take_i32(&mut mode), Some(1080));
        assert_eq!(take_i32(&mut mode), Some(60_000));
        assert_eq!(output[2].0, 3, "scale before done");
        assert_eq!(take_i32(&mut output[2].1.as_slice()), Some(1));
        assert_eq!(output[3].0, 2, "done last");

        let seat: Vec<_> = bound
            .iter()
            .filter(|(id, _, _)| *id == ids["wl_seat"])
            .collect();
        assert!(seat.len() >= 2, "{seat:?}");
        assert_eq!(seat[0].1, 0);
        assert_eq!(take_u32(&mut seat[0].2.as_slice()), Some(3));
        assert_eq!(seat[1].1, 1);
        assert_eq!(
            take_str(&mut seat[1].2.as_slice()).as_deref(),
            Some("seat0")
        );

        let surface_id = next_id;
        next_id += 1;
        write_msg(
            &mut stream,
            ids["wl_compositor"],
            0,
            &surface_id.to_ne_bytes(),
        );
        let xdg_id = next_id;
        next_id += 1;
        let mut payload = Vec::new();
        payload.extend(xdg_id.to_ne_bytes());
        payload.extend(surface_id.to_ne_bytes());
        write_msg(&mut stream, ids["xdg_wm_base"], 2, &payload);
        let top_id = next_id;
        write_msg(&mut stream, xdg_id, 1, &top_id.to_ne_bytes());
        let conf = wait_msgs(&mut stream, |msgs| {
            msgs.iter().any(|(id, op, _)| *id == top_id && *op == 0)
                && msgs.iter().any(|(id, op, _)| *id == xdg_id && *op == 0)
        });
        let top = conf
            .iter()
            .find(|(id, op, _)| *id == top_id && *op == 0)
            .expect("toplevel configure");
        let xdg = conf
            .iter()
            .find(|(id, op, _)| *id == xdg_id && *op == 0)
            .expect("xdg configure");
        let top_pos = conf.iter().position(|m| m.0 == top_id).expect("pos");
        let xdg_pos = conf.iter().position(|m| m.0 == xdg_id).expect("pos");
        assert!(
            top_pos < xdg_pos,
            "toplevel configure precedes xdg_surface configure"
        );
        let mut body = top.2.as_slice();
        assert_eq!(take_i32(&mut body), Some(1920));
        assert_eq!(take_i32(&mut body), Some(1080));
        assert_eq!(take_u32(&mut body), Some(0), "empty states array");
        assert_eq!(
            take_u32(&mut xdg.2.as_slice()),
            Some(2),
            "first serial is 2"
        );

        let cb_id = top_id + 1;
        write_msg(&mut stream, surface_id, 3, &cb_id.to_ne_bytes());
        write_msg(&mut stream, surface_id, 6, &[]);
        let done = wait_msgs(&mut stream, |msgs| {
            msgs.iter().any(|(id, op, _)| *id == cb_id && *op == 0)
        });
        let cb = done
            .iter()
            .find(|(id, op, _)| *id == cb_id && *op == 0)
            .expect("callback done");
        assert_eq!(
            take_u32(&mut cb.2.as_slice()),
            Some(3),
            "commit consumes the next serial"
        );
    }

    fn write_msg(stream: &mut UnixStream, object: u32, opcode: u16, payload: &[u8]) {
        let size = (8 + payload.len()) as u32;
        let word = (size << 16) | u32::from(opcode);
        stream.write_all(&object.to_ne_bytes()).expect("write");
        stream.write_all(&word.to_ne_bytes()).expect("write");
        stream.write_all(payload).expect("write");
        stream.flush().expect("flush");
    }

    fn push_str(buf: &mut Vec<u8>, text: &str) {
        let mut raw = text.as_bytes().to_vec();
        raw.push(0);
        let len = raw.len() as u32;
        buf.extend(len.to_ne_bytes());
        let pad = (4 - (raw.len() % 4)) % 4;
        buf.extend(raw);
        buf.extend(std::iter::repeat_n(0u8, pad));
    }

    fn take_u32(p: &mut &[u8]) -> Option<u32> {
        let bytes: [u8; 4] = p.get(..4)?.try_into().ok()?;
        *p = p.get(4..)?;
        Some(u32::from_ne_bytes(bytes))
    }

    fn take_i32(p: &mut &[u8]) -> Option<i32> {
        take_u32(p).map(|v| v as i32)
    }

    fn take_str(p: &mut &[u8]) -> Option<String> {
        let len = take_u32(p)? as usize;
        if len == 0 {
            return Some(String::new());
        }
        let raw = p.get(..len)?;
        let pad = (4 - (len % 4)) % 4;
        let total = len + pad;
        if p.len() < total {
            return None;
        }
        *p = p.get(total..)?;
        let text = raw.get(..len - 1)?;
        Some(String::from_utf8_lossy(text).into_owned())
    }

    fn wait_msgs(
        stream: &mut UnixStream,
        ready: impl Fn(&[(u32, u16, Vec<u8>)]) -> bool,
    ) -> Vec<(u32, u16, Vec<u8>)> {
        let mut acc = Vec::new();
        for _ in 0..30 {
            let mut tmp = [0u8; 4096];
            match stream.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => acc.extend_from_slice(&tmp[..n]),
                Err(err)
                    if err.kind() == std::io::ErrorKind::WouldBlock
                        || err.kind() == std::io::ErrorKind::TimedOut => {}
                Err(_) => break,
            }
            let msgs = parse_msgs(&acc);
            if ready(&msgs) {
                return msgs;
            }
            thread::sleep(Duration::from_millis(30));
        }
        let msgs = parse_msgs(&acc);
        panic!("timed out waiting for wayland events: {msgs:?}");
    }

    fn parse_msgs(buf: &[u8]) -> Vec<(u32, u16, Vec<u8>)> {
        let mut out = Vec::new();
        let mut i = 0usize;
        while i + 8 <= buf.len() {
            let Some(id_bytes) = buf.get(i..i + 4) else {
                break;
            };
            let Some(word_bytes) = buf.get(i + 4..i + 8) else {
                break;
            };
            let Ok(id_bytes) = <[u8; 4]>::try_from(id_bytes) else {
                break;
            };
            let Ok(word_bytes) = <[u8; 4]>::try_from(word_bytes) else {
                break;
            };
            let id = u32::from_ne_bytes(id_bytes);
            let word = u32::from_ne_bytes(word_bytes);
            let size = (word >> 16) as usize;
            let op = (word & 0xffff) as u16;
            if size < 8 || i + size > buf.len() {
                break;
            }
            let Some(payload) = buf.get(i + 8..i + size) else {
                break;
            };
            out.push((id, op, payload.to_vec()));
            i += size;
        }
        out
    }
}
