//! GPU renderer: turns the photo plus a `View` into an image.

use crate::geometry::{Circle, View};
use eframe::wgpu::{self, util::DeviceExt as _};
use image::RgbaImage;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    photo_layout: wgpu::BindGroupLayout,
    params_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    view_pipeline: wgpu::RenderPipeline,
    downsample_pipeline: wgpu::RenderPipeline,
}

/// A photo uploaded to the GPU.
pub struct Photo {
    bind_group: wgpu::BindGroup,
    /// Size of the original photo, which circles are expressed in.
    pub size: (u32, u32),
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params([[f32; 4]; 9]);

impl Renderer {
    pub fn new() -> Result<Self, String> {
        pollster::block_on(Self::create())
    }

    /// The renderer to use next to a window drawn with this device.
    ///
    /// Without a graphics card, Windows draws with WARP, which crashes when two
    /// devices compile shaders at the same moment. One shared device takes turns.
    pub fn beside(
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Self, String> {
        if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            Self::with_device(device.clone(), queue.clone())
        } else {
            Self::new()
        }
    }

    async fn create() -> Result<Self, String> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("No usable graphics card was found: {e}"))?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("fisheye"),
                required_limits: adapter.limits(),
                ..Default::default()
            })
            .await
            .map_err(|e| format!("The graphics card could not be opened: {e}"))?;
        Self::with_device(device, queue)
    }

    fn with_device(device: wgpu::Device, queue: wgpu::Queue) -> Result<Self, String> {

        let photo_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("photo"),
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
        let params_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("params"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let pipeline = |entry: &str, layouts: &[Option<&wgpu::BindGroupLayout>]| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(entry),
                bind_group_layouts: layouts,
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("fullscreen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(FORMAT.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let view_pipeline = pipeline("view", &[Some(&photo_layout), Some(&params_layout)]);
        let downsample_pipeline = pipeline("downsample", &[Some(&photo_layout)]);

        Ok(Self {
            device,
            queue,
            photo_layout,
            params_layout,
            sampler,
            view_pipeline,
            downsample_pipeline,
        })
    }

    /// Longest image side the graphics card can handle.
    pub fn max_size(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    pub fn upload(&self, photo: &RgbaImage) -> Photo {
        let size = photo.dimensions();
        let max = self.max_size();
        let shrunk = (size.0.max(size.1) > max).then(|| {
            let (w, h) = crate::geometry::fit(size.0 as f32 / size.1 as f32, max as f32, max as f32);
            image::imageops::thumbnail(photo, (w as u32).max(1), (h as u32).max(1))
        });
        let pixels = shrunk.as_ref().unwrap_or(photo);
        let extent = extent(pixels.width(), pixels.height());
        let levels = extent.max_mips(wgpu::TextureDimension::D2);
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("photo"),
            size: extent,
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        self.queue.write_texture(
            texture.as_image_copy(),
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(extent.width * 4),
                rows_per_image: None,
            },
            extent,
        );

        let mut encoder = self.device.create_command_encoder(&Default::default());
        let level = |i| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: i,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        for i in 1..levels {
            let source = self.bind_photo(&level(i - 1));
            draw(&mut encoder, &level(i), &self.downsample_pipeline, &[&source]);
        }
        self.queue.submit([encoder.finish()]);

        Photo {
            bind_group: self.bind_photo(&texture.create_view(&Default::default())),
            size,
        }
    }

    fn bind_photo(&self, view: &wgpu::TextureView) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("photo"),
            layout: &self.photo_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    /// Renders one view. `image_rotation` is in degrees.
    pub fn render(
        &self,
        photo: &Photo,
        circle: Circle,
        image_rotation: f32,
        view: &View,
        width: u32,
        height: u32,
    ) -> Result<RgbaImage, String> {
        let (width, height) = (width.max(1), height.max(1));
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("output"),
            size: extent(width, height),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });

        let t = (view.fov.to_radians() / 2.0).tan();
        let (sin, cos) = image_rotation.to_radians().sin_cos();
        let (pw, ph) = (photo.size.0 as f32, photo.size.1 as f32);
        let v4 = |v: [f32; 3], w: f32| [v[0], v[1], v[2], w];
        let params = Params([
            v4(view.right, t * width as f32 / height as f32),
            v4(view.up, t),
            v4(view.back, 0.0),
            v4(view.position, 0.0),
            v4(view.dome[0], 0.0),
            v4(view.dome[1], 0.0),
            v4(view.dome[2], 0.0),
            [
                circle.center[0] / pw,
                circle.center[1] / ph,
                circle.radius / pw,
                circle.radius / ph,
            ],
            [cos, sin, width as f32, height as f32],
        ]);
        let uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("params"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let params_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("params"),
            layout: &self.params_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });

        let row = width as usize * 4;
        let padded = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (padded * height as usize) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        draw(
            &mut encoder,
            &texture.create_view(&Default::default()),
            &self.view_pipeline,
            &[&photo.bind_group, &params_group],
        );
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded as u32),
                    rows_per_image: None,
                },
            },
            extent(width, height),
        );
        self.queue.submit([encoder.finish()]);

        let (tx, rx) = std::sync::mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("The graphics card stopped responding: {e}"))?;
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("Could not read the rendered image: {e}"))?;
        let mapped = buffer.get_mapped_range(..).map_err(|e| e.to_string())?;
        let mut pixels = Vec::with_capacity(row * height as usize);
        for line in mapped.chunks_exact(padded) {
            pixels.extend_from_slice(&line[..row]);
        }
        RgbaImage::from_raw(width, height, pixels).ok_or_else(|| "Incomplete image".to_owned())
    }
}

fn extent(width: u32, height: u32) -> wgpu::Extent3d {
    wgpu::Extent3d { width, height, depth_or_array_layers: 1 }
}

fn draw(
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    groups: &[&wgpu::BindGroup],
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    for (i, group) in groups.iter().enumerate() {
        pass.set_bind_group(i as u32, *group, &[]);
    }
    pass.draw(0..3, 0..1);
}
