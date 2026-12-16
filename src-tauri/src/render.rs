use std::sync::OnceLock;

use glyphon::{
    Cache, ColorMode, Resolution, SwashCache, TextArea, TextAtlas, TextRenderer, Viewport,
};
use sniptranslate_core::pixels::Pixels;
use tauri::Window;

use crate::text;

const SHADER: &str = r"
struct Screen {
    size: vec2<f32>,
};

@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var pick: sampler;

struct ImageOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn image_vs(@builtin(vertex_index) index: u32) -> ImageOut {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var out: ImageOut;
    out.position = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.uv = uv;
    return out;
}

@fragment
fn image_fs(in: ImageOut) -> @location(0) vec4<f32> {
    return textureSample(image, pick, in.uv);
}

struct QuadOut {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn quad_vs(
    @builtin(vertex_index) index: u32,
    @location(0) rect: vec4<f32>,
    @location(1) color: vec4<f32>,
) -> QuadOut {
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    let pixel = rect.xy + corner * rect.zw;
    var out: QuadOut;
    out.position = vec4<f32>(pixel / screen.size * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.color = color;
    return out;
}

@fragment
fn quad_fs(in: QuadOut) -> @location(0) vec4<f32> {
    return in.color;
}
";

/// A filled rectangle in window pixels, with an sRGB color and straight alpha.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Quad {
    pub rect: [f32; 4],
    pub color: [f32; 4],
}

impl Quad {
    pub fn new(x: f64, y: f64, width: f64, height: f64, color: [u8; 4]) -> Quad {
        Quad {
            rect: [x as f32, y as f32, width as f32, height as f32],
            color: color.map(|c| c as f32 / 255.0),
        }
    }
}

/// Rectangles and then text, drawn over everything in earlier layers.
#[derive(Default)]
pub struct Layer<'a> {
    pub quads: Vec<Quad>,
    pub texts: Vec<TextArea<'a>>,
}

/// The device every pin draws with.
struct Gpu {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    text: Cache,
}

static GPU: OnceLock<Result<Gpu, String>> = OnceLock::new();

fn gpu() -> Result<&'static Gpu, String> {
    GPU.get_or_init(|| {
        // The DX12 swap chain stretches its last frame when the window changes size; Metal layers do the same.
        let backends = if cfg!(windows) {
            wgpu::Backends::DX12
        } else {
            wgpu::Backends::METAL
        };
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .map_err(|e| e.to_string())?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: adapter.limits(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let text = Cache::new(&device);
        Ok(Gpu {
            instance,
            adapter,
            device,
            queue,
            text,
        })
    })
    .as_ref()
    .map_err(Clone::clone)
}

/// Creates the device ahead of the first pin.
pub fn warm_up() {
    let _ = gpu();
}

/// What a window draws with before it has an image.
pub struct PinSurface {
    canvas: Canvas,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
}

impl PinSurface {
    pub fn new(window: &Window) -> Result<PinSurface, String> {
        let gpu = gpu()?;
        let surface = gpu
            .instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        let mut config = surface
            .get_default_config(&gpu.adapter, 1, 1)
            .ok_or("the surface does not support the adapter")?;
        let caps = surface.get_capabilities(&gpu.adapter);
        config.format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(config.format);
        config.present_mode = wgpu::PresentMode::Fifo;
        config.desired_maximum_frame_latency = 1;
        surface.configure(&gpu.device, &config);
        Ok(PinSurface {
            canvas: Canvas::new(gpu, config.format),
            surface,
            config,
        })
    }

    /// Sizes the swap chain to the window's client area.
    pub fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = (width.max(1), height.max(1));
        if (width, height) != (self.config.width, self.config.height) {
            self.config.width = width;
            self.config.height = height;
            self.surface
                .configure(&self.canvas.gpu.device, &self.config);
        }
    }

    pub fn with_image(self, image: &Pixels) -> PinRenderer {
        PinRenderer {
            image: self.canvas.upload(image),
            target: self,
        }
    }
}

/// Draws a pin into its window: the image over the whole client area, then the overlay layers.
pub struct PinRenderer {
    target: PinSurface,
    image: wgpu::BindGroup,
}

impl PinRenderer {
    /// Draws the image and the layers at the window's client size.
    pub fn draw(&mut self, width: u32, height: u32, layers: Vec<Layer>) {
        self.target.resize(width, height);
        let PinSurface {
            canvas,
            surface,
            config,
        } = &mut self.target;
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            _ => return,
        };
        let view = frame.texture.create_view(&Default::default());
        canvas.render(&view, config.width, config.height, &self.image, layers);
        canvas.gpu.queue.present(frame);
    }
}

/// The pipelines and text atlas that draw one pin. Colors blend in sRGB space as in browsers, so text looks the same as
/// in other applications.
struct Canvas {
    gpu: &'static Gpu,
    image_pipeline: wgpu::RenderPipeline,
    quad_pipeline: wgpu::RenderPipeline,
    screen: wgpu::Buffer,
    screen_bindings: wgpu::BindGroup,
    image_layout: wgpu::BindGroupLayout,
    quads: wgpu::Buffer,
    atlas: TextAtlas,
    viewport: Viewport,
    glyphs: SwashCache,
    texts: Vec<TextRenderer>,
}

impl Canvas {
    fn new(gpu: &'static Gpu, format: wgpu::TextureFormat) -> Canvas {
        let device = &gpu.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let screen_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let image_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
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
            ],
        });
        let layout = |groups: &[Option<&wgpu::BindGroupLayout>]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: groups,
                immediate_size: 0,
            })
        };
        let image_layout_all = layout(&[Some(&screen_layout), Some(&image_layout)]);
        let quad_layout = layout(&[Some(&screen_layout)]);
        let pipeline = |layout: &wgpu::PipelineLayout,
                        vs: &str,
                        fs: &str,
                        buffers: &[Option<wgpu::VertexBufferLayout>],
                        strip: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: if strip {
                        wgpu::PrimitiveTopology::TriangleStrip
                    } else {
                        wgpu::PrimitiveTopology::TriangleList
                    },
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let image_pipeline = pipeline(&image_layout_all, "image_vs", "image_fs", &[], false);
        let quad_pipeline = pipeline(
            &quad_layout,
            "quad_vs",
            "quad_fs",
            &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Quad>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
            })],
            true,
        );

        let screen = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let screen_bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &screen_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: screen.as_entire_binding(),
            }],
        });
        let mut atlas =
            TextAtlas::with_color_mode(device, &gpu.queue, &gpu.text, format, ColorMode::Web);
        let viewport = Viewport::new(device, &gpu.text);
        // The first text renderer compiles the text pipeline, so it is created with the others.
        let text = TextRenderer::new(&mut atlas, device, Default::default(), None);
        Canvas {
            gpu,
            image_pipeline,
            quad_pipeline,
            screen,
            screen_bindings,
            image_layout,
            quads: quad_buffer(device, 64),
            atlas,
            viewport,
            glyphs: SwashCache::new(),
            texts: vec![text],
        }
    }

    /// Uploads the image for drawing.
    fn upload(&self, image: &Pixels) -> wgpu::BindGroup {
        let Gpu { device, queue, .. } = self.gpu;
        let extent = wgpu::Extent3d {
            width: image.width,
            height: image.height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &image.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * image.width),
                rows_per_image: Some(image.height),
            },
            extent,
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.image_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        })
    }

    fn render(
        &mut self,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
        image: &wgpu::BindGroup,
        layers: Vec<Layer>,
    ) {
        let Gpu { device, queue, .. } = self.gpu;
        let size = [width as f32, height as f32, 0.0, 0.0];
        queue.write_buffer(&self.screen, 0, &bytes(&size));
        self.viewport.update(queue, Resolution { width, height });

        let quads: Vec<Quad> = layers
            .iter()
            .flat_map(|l| l.quads.iter().copied())
            .collect();
        if (quads.len() * size_of::<Quad>()) as u64 > self.quads.size() {
            self.quads = quad_buffer(device, quads.len().next_power_of_two());
        }
        queue.write_buffer(&self.quads, 0, &bytes(&quads));
        while self.texts.len() < layers.len() {
            self.texts.push(TextRenderer::new(
                &mut self.atlas,
                device,
                Default::default(),
                None,
            ));
        }
        {
            let mut fonts = text::fonts();
            for (layer, renderer) in layers.iter().zip(&mut self.texts) {
                let _ = renderer.prepare(
                    device,
                    queue,
                    &mut fonts.system,
                    &mut self.atlas,
                    &self.viewport,
                    layer.texts.iter().cloned(),
                    &mut self.glyphs,
                );
            }
        }

        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_bind_group(0, &self.screen_bindings, &[]);
            pass.set_bind_group(1, image, &[]);
            pass.set_pipeline(&self.image_pipeline);
            pass.draw(0..3, 0..1);
            let mut first = 0;
            for (layer, renderer) in layers.iter().zip(&self.texts) {
                let count = layer.quads.len() as u32;
                if count > 0 {
                    // Text drawing changes the bindings, so each layer's rectangles set their own.
                    pass.set_pipeline(&self.quad_pipeline);
                    pass.set_bind_group(0, &self.screen_bindings, &[]);
                    pass.set_vertex_buffer(0, self.quads.slice(..));
                    pass.draw(0..4, first..first + count);
                    first += count;
                }
                let _ = renderer.render(&self.atlas, &self.viewport, &mut pass);
            }
        }
        queue.submit([encoder.finish()]);
        self.atlas.trim();
    }
}

/// Draws the image and the layers into an image of the size, as a pin window would show them.
#[cfg(test)]
pub fn render_image(
    image: &Pixels,
    width: u32,
    height: u32,
    layers: Vec<Layer>,
) -> Result<Pixels, String> {
    let gpu = gpu()?;
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let mut canvas = Canvas::new(gpu, format);
    let image = canvas.upload(image);
    canvas.render(
        &target.create_view(&Default::default()),
        width,
        height,
        &image,
        layers,
    );
    let row = (4 * width).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(height),
            },
        },
        target.size(),
    );
    gpu.queue.submit([encoder.finish()]);
    readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| e.to_string())?;
    let mapped = readback
        .slice(..)
        .get_mapped_range()
        .map_err(|e| e.to_string())?;
    let rgba = mapped
        .chunks(row as usize)
        .flat_map(|line| &line[..4 * width as usize])
        .copied()
        .collect();
    Ok(Pixels {
        width,
        height,
        rgba,
    })
}

fn quad_buffer(device: &wgpu::Device, count: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (count.max(1) * size_of::<Quad>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn bytes<T: Copy>(values: &[T]) -> Vec<u8> {
    let size = size_of_val(values);
    // SAFETY: T is plain old data made of f32 fields.
    unsafe { std::slice::from_raw_parts(values.as_ptr().cast::<u8>(), size) }.to_vec()
}
