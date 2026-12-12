use std::{io::Error as IoError, sync::Arc, time::Instant};

use blit::{LogicalRect, Paint, Rect};
use blit_gui::{
    image::{ImageData, ImageError, ImageHandle},
    style::BorderRadius,
    text::TextSystem,
};
use blit_profile::{FrameProfiler, StageId};
use blit_wgpu::Renderer;
use wgpu::{CurrentSurfaceTexture, SurfaceConfiguration};
use winit::{dpi::PhysicalSize, window::Window};

use crate::{GraphicsBackend, GraphicsError};

#[cfg(all(any(target_os = "linux", target_os = "android"), not(feature = "gles")))]
const BACKENDS: wgpu::Backends = wgpu::Backends::VULKAN;
#[cfg(all(any(target_os = "linux", target_os = "android"), feature = "gles"))]
const BACKENDS: wgpu::Backends = wgpu::Backends::VULKAN.union(wgpu::Backends::GL);
#[cfg(any(target_os = "macos", target_os = "ios"))]
const BACKENDS: wgpu::Backends = wgpu::Backends::METAL;
#[cfg(target_os = "windows")]
const BACKENDS: wgpu::Backends = wgpu::Backends::DX12;

pub use blit_wgpu::RendererConfig as Config;

pub struct Backend {
    instance: wgpu::Instance,
    renderer: Renderer,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: Option<wgpu::Surface<'static>>,
    config: SurfaceConfiguration,
    window: Arc<Window>,
    stages: Stages,
}

impl Backend {
    pub fn new(window: Arc<Window>, text: impl TextSystem, config: Config) -> Result<Self, GraphicsError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: BACKENDS,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);
        let surface = instance.create_surface(window.clone())?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))?;
        let mut surface_config = surface
            .get_default_config(&adapter, width, height)
            .ok_or_else(|| IoError::other("GPU surface is not supported by the adapter"))?;
        let formats = surface.get_capabilities(&adapter).formats;
        let linear_format = surface_config.format.remove_srgb_suffix();
        if formats.contains(&linear_format) {
            surface_config.format = linear_format;
        } else {
            surface_config.format = formats
                .into_iter()
                .find(|format| !format.is_srgb())
                .ok_or_else(|| IoError::other("GPU surface has no non-sRGB format"))?;
        }
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        }))?;
        let renderer = Renderer::new(device.clone(), queue.clone(), surface_config.format, crate::boxed_text(text), config);
        Ok(Self {
            instance,
            renderer,
            adapter,
            device,
            queue,
            surface: Some(surface),
            config: surface_config,
            window,
            stages: Stages::default(),
        })
    }
}

impl Backend {
    /// creates and configures a surface for the window, keeping the current format
    fn new_surface(
        instance: &wgpu::Instance,
        window: &Arc<Window>,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        current: &SurfaceConfiguration,
    ) -> Result<(wgpu::Surface<'static>, SurfaceConfiguration), GraphicsError> {
        let surface = instance.create_surface(window.clone())?;
        let mut config = surface
            .get_default_config(adapter, current.width, current.height)
            .ok_or_else(|| IoError::other("GPU surface is not supported by the adapter"))?;
        if !surface
            .get_capabilities(adapter)
            .formats
            .contains(&current.format)
        {
            return Err(IoError::other("GPU surface format changed").into());
        }
        config.format = current.format;
        surface.configure(device, &config);
        Ok((surface, config))
    }
}

impl blit::Context for Backend {
    type Scalar = f32;
}

impl blit::HasFrameStore for Backend {
    fn store(&self) -> &blit::FrameStore {
        self.renderer.store()
    }

    fn store_mut(&mut self) -> blit::FrameStoreMut<'_> {
        self.renderer.store_mut()
    }
}

impl<T> Paint<T> for Backend
where
    Renderer: Paint<T>,
{
    fn paint(&mut self, bounds: LogicalRect, command: &T) {
        self.renderer.paint(bounds, command);
    }
}

impl blit_gui::Context for Backend {
    fn text(&mut self) -> &mut dyn TextSystem {
        self.renderer.text()
    }
}

impl GraphicsBackend for Backend {
    fn create_image(&mut self, data: ImageData) -> ImageHandle {
        self.renderer.create_image(data)
    }

    fn update_image(&mut self, image: &ImageHandle, data: ImageData) -> Result<(), ImageError> {
        self.renderer.update_image(image, data)
    }

    fn update_image_region(
        &mut self,
        image: &ImageHandle,
        region: Rect<u32>,
        pixels: &[u8],
        stride_bytes: usize,
    ) -> Result<(), ImageError> {
        self.renderer.update_image_region(image, region, pixels, stride_bytes)
    }

    fn resize(&mut self, size: PhysicalSize<u32>) -> Result<(), GraphicsError> {
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        self.config.width = size.width;
        self.config.height = size.height;
        if let Some(surface) = &self.surface {
            surface.configure(&self.device, &self.config);
        }
        Ok(())
    }

    fn suspend(&mut self) {
        self.surface = None;
    }

    fn resume(&mut self) -> Result<(), GraphicsError> {
        let (surface, config) = Self::new_surface(&self.instance, &self.window, &self.adapter, &self.device, &self.config)?;
        self.surface = Some(surface);
        self.config = config;
        Ok(())
    }

    fn set_scale(&mut self, scale: f32) {
        self.renderer.set_scale(scale);
    }

    fn push_clip(&mut self, area: LogicalRect, radius: BorderRadius) {
        self.renderer.push_clip(area, radius);
    }

    fn pop_clip(&mut self) {
        self.renderer.pop_clip();
    }

    fn register_profiler(&mut self, profiler: &mut FrameProfiler) {
        self.stages = Stages {
            encode: profiler.register("encode"),
            present: profiler.register("present"),
            gpu: profiler.register("gpu"),
        };
    }

    fn reset_frame(&mut self) {
        self.renderer.reset_frame();
    }

    fn render(&mut self, profiler: &mut FrameProfiler, started_at: Instant) -> Result<bool, GraphicsError> {
        let presented = self.render_frame(profiler, started_at);
        if matches!(presented, Ok(false)) {
            // nothing was rendered, which would have ended the text frame
            self.renderer.discard_frame();
        }
        presented
    }
}

impl Backend {
    fn render_frame(&mut self, profiler: &mut FrameProfiler, started_at: Instant) -> Result<bool, GraphicsError> {
        let Some(surface) = &mut self.surface else {
            return Ok(false);
        };
        let mut retried = false;
        let (frame, suboptimal) = loop {
            match surface.get_current_texture() {
                CurrentSurfaceTexture::Success(frame) => break (frame, false),
                CurrentSurfaceTexture::Suboptimal(frame) => break (frame, true),
                CurrentSurfaceTexture::Timeout => {
                    self.window.request_redraw();
                    return Ok(false);
                }
                CurrentSurfaceTexture::Occluded => {
                    return Ok(false);
                }
                status @ (CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost) if !retried => {
                    retried = true;
                    if matches!(status, CurrentSurfaceTexture::Lost) {
                        let (fresh, config) = Self::new_surface(&self.instance, &self.window, &self.adapter, &self.device, &self.config)?;
                        *surface = fresh;
                        self.config = config;
                    } else {
                        surface.configure(&self.device, &self.config);
                    }
                }
                CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost => {
                    self.window.request_redraw();
                    return Ok(false);
                }
                CurrentSurfaceTexture::Validation => {
                    return Err(IoError::other("GPU surface validation failed").into());
                }
            }
        };

        profiler.mark(self.stages.present, || started_at.elapsed());
        self.renderer.render_profiled(&frame.texture, profiler, self.stages.gpu);
        profiler.mark(self.stages.encode, || started_at.elapsed());
        self.window.pre_present_notify();
        self.queue.present(frame);
        if suboptimal {
            surface.configure(&self.device, &self.config);
        }
        profiler.mark(self.stages.present, || started_at.elapsed());
        Ok(true)
    }
}

#[derive(Clone, Copy, Default)]
struct Stages {
    encode: StageId,
    gpu: StageId,
    present: StageId,
}
