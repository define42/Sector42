use crate::scene::{LAYER_BYTES, Scene, TILE, Vertex};
use wasm_bindgen::JsValue;
use web_sys::HtmlCanvasElement;
use wgpu::{self as gpu, util::DeviceExt};

pub struct Renderer {
    device: gpu::Device,
    queue: gpu::Queue,
    surface: gpu::Surface<'static>,
    config: gpu::SurfaceConfiguration,
    camera: gpu::Buffer,
    depth: gpu::TextureView,
    geometry: gpu::Buffer,
    group: gpu::BindGroup,
    layout: gpu::BindGroupLayout,
    world: gpu::RenderPipeline,
    sky: gpu::RenderPipeline,
    count: u32,
    pub backend: String,
}

type Camera = [[f32; 4]; 13];

impl Renderer {
    pub async fn new(
        canvas: HtmlCanvasElement,
        scene: &Scene,
        webgl: bool,
    ) -> Result<Self, JsValue> {
        let instance = gpu::util::new_instance_with_webgpu_detection(&gpu::InstanceDescriptor {
            backends: if webgl {
                gpu::Backends::GL
            } else {
                gpu::Backends::BROWSER_WEBGPU | gpu::Backends::GL
            },
            ..Default::default()
        })
        .await;
        let surface = instance
            .create_surface(gpu::SurfaceTarget::Canvas(canvas))
            .map_err(|e| e.to_string())?;
        let adapter = instance
            .request_adapter(&gpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|e| e.to_string())?;
        let backend = if adapter.get_info().backend == gpu::Backend::Gl {
            "WebGL 2"
        } else {
            "WebGPU"
        }
        .to_owned();
        let (device, queue) = adapter
            .request_device(&gpu::DeviceDescriptor {
                required_limits: gpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await
            .map_err(|e| e.to_string())?;
        let mut config = surface
            .get_default_config(&adapter, 1, 1)
            .ok_or("Unsupported canvas format")?;
        if let Some(fmt) = surface
            .get_capabilities(&adapter)
            .formats
            .into_iter()
            .find(|f| !f.is_srgb())
        {
            config.format = fmt;
        }
        surface.configure(&device, &config);
        let depth = depth_view(&device, &config);
        let camera = device.create_buffer(&gpu::BufferDescriptor {
            label: Some("Camera"),
            size: size_of::<Camera>() as u64,
            usage: gpu::BufferUsages::UNIFORM | gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                gpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: gpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: gpu::BindingType::Buffer {
                        ty: gpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                gpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: gpu::ShaderStages::FRAGMENT,
                    ty: gpu::BindingType::Texture {
                        sample_type: gpu::TextureSampleType::Float { filterable: true },
                        view_dimension: gpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                gpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: gpu::ShaderStages::FRAGMENT,
                    ty: gpu::BindingType::Sampler(gpu::SamplerBindingType::Filtering),
                    count: None,
                },
                gpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: gpu::ShaderStages::FRAGMENT,
                    ty: gpu::BindingType::Texture {
                        sample_type: gpu::TextureSampleType::Float { filterable: true },
                        view_dimension: gpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                gpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: gpu::ShaderStages::FRAGMENT,
                    ty: gpu::BindingType::Sampler(gpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&gpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let shader = device.create_shader_module(gpu::include_wgsl!("world.wgsl"));
        let buffers = [gpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: gpu::VertexStepMode::Vertex,
            attributes: &gpu::vertex_attr_array![0=>Float32x3,1=>Float32x2,2=>Float32x3,3=>Float32x3,4=>Float32x2],
        }];
        let pipeline = |sky: bool| {
            device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&pipeline_layout),
                vertex: gpu::VertexState {
                    module: &shader,
                    entry_point: Some(if sky { "sky_vertex" } else { "vertex" }),
                    compilation_options: Default::default(),
                    buffers: if sky { &[] } else { &buffers },
                },
                fragment: Some(gpu::FragmentState {
                    module: &shader,
                    entry_point: Some(if sky { "sky_pixel" } else { "pixel" }),
                    compilation_options: Default::default(),
                    targets: &[Some(config.format.into())],
                }),
                primitive: Default::default(),
                depth_stencil: Some(gpu::DepthStencilState {
                    format: gpu::TextureFormat::Depth24Plus,
                    depth_write_enabled: !sky,
                    depth_compare: gpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        };
        let world = pipeline(false);
        let sky = pipeline(true);
        let (geometry, group) = upload(&device, &queue, &layout, &camera, scene);
        Ok(Self {
            device,
            queue,
            surface,
            config,
            camera,
            depth,
            geometry,
            group,
            layout,
            world,
            sky,
            count: scene.vertices.len() as u32,
            backend,
        })
    }

    pub fn replace(&mut self, scene: &Scene) {
        (self.geometry, self.group) =
            upload(&self.device, &self.queue, &self.layout, &self.camera, scene);
        self.count = scene.vertices.len() as u32;
    }

    pub fn draw(&mut self, width: u32, height: u32, mut data: Camera) -> Result<(), JsValue> {
        if width != self.config.width || height != self.config.height {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
            self.depth = depth_view(&self.device, &self.config);
        }
        data[12][1] = u8::from(self.config.format.is_srgb()) as f32;
        self.queue
            .write_buffer(&self.camera, 0, bytemuck::bytes_of(&data));
        let frame = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(gpu::SurfaceError::Lost | gpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.config);
                return Ok(());
            }
            Err(gpu::SurfaceError::Timeout) => return Ok(()),
            Err(err) => return Err(err.to_string().into()),
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                color_attachments: &[Some(gpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: gpu::Operations {
                        load: gpu::LoadOp::Clear(gpu::Color::BLACK),
                        store: gpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(gpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(gpu::Operations {
                        load: gpu::LoadOp::Clear(1.),
                        store: gpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.group, &[]);
            pass.set_pipeline(&self.world);
            pass.set_vertex_buffer(0, self.geometry.slice(..));
            pass.draw(0..self.count, 0..1);
            pass.set_pipeline(&self.sky);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        frame.present();
        Ok(())
    }
}

fn depth_view(device: &gpu::Device, config: &gpu::SurfaceConfiguration) -> gpu::TextureView {
    device
        .create_texture(&gpu::TextureDescriptor {
            label: Some("Depth"),
            size: gpu::Extent3d {
                width: config.width,
                height: config.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: gpu::TextureFormat::Depth24Plus,
            usage: gpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

fn upload(
    device: &gpu::Device,
    queue: &gpu::Queue,
    layout: &gpu::BindGroupLayout,
    camera: &gpu::Buffer,
    scene: &Scene,
) -> (gpu::Buffer, gpu::BindGroup) {
    let geometry = device.create_buffer_init(&gpu::util::BufferInitDescriptor {
        label: Some("Scene"),
        contents: bytemuck::cast_slice(&scene.vertices),
        usage: gpu::BufferUsages::VERTEX,
    });
    let size = gpu::Extent3d {
        width: TILE as u32,
        height: TILE as u32,
        depth_or_array_layers: (scene.pixels.len() / LAYER_BYTES) as u32,
    };
    // wgpu's GLES backend infers a cube target for square textures with
    // 6n layers and a plain 2D target for one. Keep the sampler a 2D array.
    let layers = size.depth_or_array_layers;
    let padding = u32::from(layers == 1 || layers.is_multiple_of(6));
    let texture = device.create_texture(&gpu::TextureDescriptor {
        label: Some("Materials"),
        size: gpu::Extent3d {
            depth_or_array_layers: layers + padding,
            ..size
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: gpu::TextureDimension::D2,
        format: gpu::TextureFormat::Rgba8Unorm,
        usage: gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        &scene.pixels,
        gpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * size.width),
            rows_per_image: Some(size.height),
        },
        size,
    );
    let view = texture.create_view(&gpu::TextureViewDescriptor {
        dimension: Some(gpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    let sampler = device.create_sampler(&gpu::SamplerDescriptor {
        address_mode_u: gpu::AddressMode::Repeat,
        address_mode_v: gpu::AddressMode::Repeat,
        ..Default::default()
    });
    let channels = if scene.ibsp { 4 } else { 1 };
    let atlas = device
        .create_texture_with_data(
            queue,
            &gpu::TextureDescriptor {
                label: Some("Static lighting"),
                size: gpu::Extent3d {
                    width: 2048,
                    height: (scene.lightmap.len() / (2048 * channels)) as u32,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format: if scene.ibsp {
                    gpu::TextureFormat::Rgba8Unorm
                } else {
                    gpu::TextureFormat::R8Unorm
                },
                usage: gpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            gpu::util::TextureDataOrder::LayerMajor,
            &scene.lightmap,
        )
        .create_view(&Default::default());
    let linear = device.create_sampler(&gpu::SamplerDescriptor {
        min_filter: gpu::FilterMode::Linear,
        mag_filter: gpu::FilterMode::Linear,
        ..Default::default()
    });
    let group = device.create_bind_group(&gpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            gpu::BindGroupEntry {
                binding: 0,
                resource: camera.as_entire_binding(),
            },
            gpu::BindGroupEntry {
                binding: 1,
                resource: gpu::BindingResource::TextureView(&view),
            },
            gpu::BindGroupEntry {
                binding: 2,
                resource: gpu::BindingResource::Sampler(&sampler),
            },
            gpu::BindGroupEntry {
                binding: 3,
                resource: gpu::BindingResource::TextureView(&atlas),
            },
            gpu::BindGroupEntry {
                binding: 4,
                resource: gpu::BindingResource::Sampler(&linear),
            },
        ],
    });
    (geometry, group)
}
