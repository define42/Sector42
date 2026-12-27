use crate::scene::{Scene, TILE, Vertex};
use glam::Vec3;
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
    scene: Mesh,
    weapon: Option<Mesh>,
    actor: Option<Mesh>,
    collectibles: std::collections::BTreeMap<String, Mesh>,
    pickup_pipeline: gpu::RenderPipeline,
    positions: gpu::Buffer,
    layout: gpu::BindGroupLayout,
    world: gpu::RenderPipeline,
    sky: gpu::RenderPipeline,
    viewmodel: gpu::RenderPipeline,
    pub backend: String,
}

struct Mesh {
    geometry: gpu::Buffer,
    group: gpu::BindGroup,
    count: u32,
}

enum Source<'a> {
    World(&'a Scene),
    Weapon(&'a [Vertex], &'a [u8]),
    View(&'a [Vertex], &'a [u8]),
}

type Camera = [[f32; 4]; 21];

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
        let instanced = [
            buffers[0].clone(),
            gpu::VertexBufferLayout {
                array_stride: 12,
                step_mode: gpu::VertexStepMode::Instance,
                attributes: &gpu::vertex_attr_array![5=>Float32x3],
            },
        ];
        let pipeline = |vertex, fragment, sky: bool| {
            device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&pipeline_layout),
                vertex: gpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: if sky {
                        &[]
                    } else if vertex == "pickup_vertex" {
                        &instanced
                    } else {
                        &buffers
                    },
                },
                fragment: Some(gpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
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
        let world = pipeline("vertex", "pixel", false);
        let sky = pipeline("sky_vertex", "sky_pixel", true);
        let viewmodel = pipeline("weapon_vertex", "weapon_pixel", false);
        let pickup_pipeline = pipeline("pickup_vertex", "pixel", false);
        // Same cap as the IBSP entity reader. All copies of a model share a mesh.
        let positions = device.create_buffer(&gpu::BufferDescriptor {
            label: Some("Pickup instances"),
            size: 4096 * 12,
            usage: gpu::BufferUsages::VERTEX | gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let scene = upload(&device, &queue, &layout, &camera, Source::World(scene));
        Ok(Self {
            device,
            queue,
            surface,
            config,
            camera,
            depth,
            scene,
            weapon: None,
            actor: None,
            collectibles: Default::default(),
            pickup_pipeline,
            positions,
            layout,
            world,
            sky,
            viewmodel,
            backend,
        })
    }

    pub fn replace(&mut self, scene: &Scene) {
        self.scene = upload(
            &self.device,
            &self.queue,
            &self.layout,
            &self.camera,
            Source::World(scene),
        );
    }

    pub fn has_pickup(&self, name: &str) -> bool {
        self.collectibles.contains_key(name)
    }

    pub fn install_pickup(&mut self, name: String, mut vertices: Vec<Vertex>, tiles: &[u8]) {
        let mut low = Vec3::splat(f32::INFINITY);
        let mut high = -low;
        for v in &vertices {
            let p = Vec3::from(v.pos);
            low = low.min(p);
            high = high.max(p);
        }
        let center = (high + low) * 0.5;
        let (size, color) = match name.as_str() {
            "health/small_cross" => (0.50, [0.34, 1., 0.46]),
            "health/medium_cross" => (0.68, [1., 0.91, 0.3]),
            "health/large_cross" => (0.85, [1., 0.44, 0.16]),
            "health/mega_cross" => (1., [0.24, 0.6, 1.]),
            "armor/shard" => (0.55, [0.45, 1., 0.55]),
            "armor/armor_yel" => (1., [1., 0.86, 0.18]),
            "armor/armor_red" => (1., [1., 0.24, 0.18]),
            "instant/haste" => (1., [1., 0.82, 0.07]),
            "instant/quad" => (1., [0.23, 0.55, 1.]),
            "instant/regen" => (1., [1., 0.12, 0.26]),
            _ if name.starts_with("ammo/") => (0.72, [1.; 3]),
            _ => (1.26, [1.; 3]),
        };
        let scale = size / (high - low).max_element().max(0.001);
        for v in &mut vertices {
            let local = (Vec3::from(v.pos) - center) * scale;
            v.pos = [local.x, local.z, local.y];
            v.color = (Vec3::from(v.color) * Vec3::from(color)).to_array();
        }
        self.collectibles.insert(
            name,
            upload(
                &self.device,
                &self.queue,
                &self.layout,
                &self.camera,
                Source::Weapon(&vertices, tiles),
            ),
        );
    }
    pub fn clear_actor(&mut self) {
        self.actor = None;
        self.collectibles.clear();
    }
    pub fn install_actor(&mut self, vertices: &[Vertex], tiles: &[u8]) {
        self.actor = Some(upload(
            &self.device,
            &self.queue,
            &self.layout,
            &self.camera,
            Source::Weapon(vertices, tiles),
        ));
    }
    pub fn clear_weapon(&mut self) {
        self.weapon = None;
    }

    pub fn install_weapon(&mut self, mut vertices: Vec<Vertex>, tiles: &[u8]) {
        if vertices[0].surface[2] == 0. {
            // Fit the combined mesh and barrel once, independently of authoring
            // origin. The model's rear and top anchor the first-person projection.
            let mut low = Vec3::splat(f32::INFINITY);
            let mut high = Vec3::splat(f32::NEG_INFINITY);
            for vertex in &vertices {
                let p = Vec3::from_array(vertex.pos);
                low = low.min(p);
                high = high.max(p);
            }
            let size = high - low;
            let span = size.x.max(2.4 * size.y).max(1.45 * size.z).max(0.001);
            for vertex in &mut vertices {
                let [x, y, z] = vertex.pos;
                vertex.pos = [
                    ((high.y + low.y) * 0.5 - y) / span,
                    (z - high.z) / span,
                    (x - low.x) / span,
                ];
                vertex.surface[1] = (x - low.x) / size.x.max(0.001);
            }
        }
        self.weapon = Some(upload(
            &self.device,
            &self.queue,
            &self.layout,
            &self.camera,
            Source::View(&vertices, tiles),
        ));
    }

    pub fn draw(
        &mut self,
        width: u32,
        height: u32,
        mut data: Camera,
        playing: bool,
        items: &[crate::items::Item],
    ) -> Result<(), JsValue> {
        if width != self.config.width || height != self.config.height {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
            self.depth = depth_view(&self.device, &self.config);
        }
        let mut positions = Vec::with_capacity(items.len());
        let mut batches = Vec::new();
        let eye = Vec3::from_slice(&data[8]);
        for group in items.chunk_by(|a, b| a.model == b.model) {
            if let Some(mesh) = self.collectibles.get(group[0].model) {
                let first = positions.len() as u64;
                positions.extend(
                    group
                        .iter()
                        .filter(|i| i.remaining <= 0. && eye.distance_squared(i.pos) < 64. * 64.)
                        .map(|i| i.pos.to_array()),
                );
                let end = positions.len() as u64;
                if end > first {
                    batches.push((mesh, first * 12..end * 12, (end - first) as u32));
                }
            }
        }
        if !positions.is_empty() {
            self.queue
                .write_buffer(&self.positions, 0, bytemuck::cast_slice(&positions));
        }
        let actor = self
            .actor
            .as_ref()
            .filter(|_| data[12][2] == 2. && data[9][3] > 0.);
        if actor.is_some() {
            data[12][2] = 3.;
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
        // Keep the world's color but clear depth before the weapon pass, so
        // nearby walls cannot clip it and its own triangles still occlude.
        let mut render = |mesh: &Mesh, pipeline: &gpu::RenderPipeline, draw_sky: bool| {
            let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                color_attachments: &[Some(gpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: gpu::Operations {
                        load: if draw_sky {
                            gpu::LoadOp::Clear(gpu::Color::BLACK)
                        } else {
                            gpu::LoadOp::Load
                        },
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
            pass.set_bind_group(0, &mesh.group, &[]);
            pass.set_pipeline(pipeline);
            pass.set_vertex_buffer(0, mesh.geometry.slice(..));
            pass.draw(0..mesh.count, 0..1);
            if draw_sky {
                if let Some(bot) = actor {
                    let count = bot.count / crate::md3::POSES as u32;
                    let first = (data[10][0] / std::f32::consts::TAU * crate::md3::POSES as f32)
                        as u32
                        % crate::md3::POSES as u32
                        * count;
                    pass.set_bind_group(0, &bot.group, &[]);
                    pass.set_vertex_buffer(0, bot.geometry.slice(..));
                    pass.draw(first..first + count, 0..1);
                    pass.set_bind_group(0, &mesh.group, &[]);
                }
                if !batches.is_empty() {
                    pass.set_pipeline(&self.pickup_pipeline);
                    for (model, range, n) in &batches {
                        pass.set_bind_group(0, &model.group, &[]);
                        pass.set_vertex_buffer(0, model.geometry.slice(..));
                        pass.set_vertex_buffer(1, self.positions.slice(range.clone()));
                        pass.draw(0..model.count, 0..*n);
                    }
                    pass.set_bind_group(0, &mesh.group, &[]);
                }
                pass.set_pipeline(&self.sky);
                pass.draw(0..3, 0..1);
            }
        };
        render(&self.scene, &self.world, true);
        if let Some(weapon) = self.weapon.as_ref().filter(|_| playing && data[12][2] > 0.) {
            render(weapon, &self.viewmodel, false);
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
    source: Source<'_>,
) -> Mesh {
    // Share the material layout. A neutral row fills the unused lightmap
    // slot for a viewmodel, whose lighting is camera-relative.
    let side = if matches!(&source, Source::View(..)) {
        TILE * 4
    } else if matches!(&source, Source::Weapon(..)) {
        TILE * 2
    } else {
        TILE
    };
    let (vertices, pixels, lightmap, rgb, filter): (&[Vertex], &[u8], &[u8], bool, _) = match source
    {
        Source::World(s) => (
            &s.vertices,
            &s.pixels,
            &s.lightmap,
            s.ibsp,
            if s.ibsp {
                gpu::FilterMode::Linear
            } else {
                gpu::FilterMode::Nearest
            },
        ),
        Source::Weapon(v, p) | Source::View(v, p) => {
            (v, p, &[255; 2048], false, gpu::FilterMode::Linear)
        }
    };
    let geometry = device.create_buffer_init(&gpu::util::BufferInitDescriptor {
        label: Some("Scene"),
        contents: bytemuck::cast_slice(vertices),
        usage: gpu::BufferUsages::VERTEX,
    });
    let size = gpu::Extent3d {
        width: side as u32,
        height: side as u32,
        depth_or_array_layers: (pixels.len() / (4 * side * side)) as u32,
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
        pixels,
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
        min_filter: filter,
        mag_filter: filter,
        ..Default::default()
    });
    let channels = if rgb { 4 } else { 1 };
    let atlas = device
        .create_texture_with_data(
            queue,
            &gpu::TextureDescriptor {
                label: Some("Static lighting"),
                size: gpu::Extent3d {
                    width: 2048,
                    height: (lightmap.len() / (2048 * channels)) as u32,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format: if rgb {
                    gpu::TextureFormat::Rgba8Unorm
                } else {
                    gpu::TextureFormat::R8Unorm
                },
                usage: gpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            gpu::util::TextureDataOrder::LayerMajor,
            lightmap,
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
    Mesh {
        geometry,
        group,
        count: vertices.len() as u32,
    }
}
