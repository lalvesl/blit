#![cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]

use std::{sync::mpsc, time::Duration};

use blit::{LogicalRect, Paint, Rect};
use blit_gui::image::{Image, ImageData, ImageError, ImageFormat, ImagePixels};
use blit_text_parley::parley::{
    FontContext,
    fontique::{Collection, CollectionOptions, SourceCache},
};
use blit_wgpu::{Renderer, RendererConfig};

const SIZE: u32 = 4;
const ROW_BYTES: u32 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;

struct Target {
    device: wgpu::Device,
    queue: wgpu::Queue,
    texture: wgpu::Texture,
}

impl Target {
    fn new() -> Option<Self> {
        #[cfg(target_os = "linux")]
        let backends = wgpu::Backends::VULKAN;
        #[cfg(target_os = "macos")]
        let backends = wgpu::Backends::METAL;
        #[cfg(target_os = "windows")]
        let backends = wgpu::Backends::DX12;
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            eprintln!("skipping native GPU test because no adapter is available");
            return None;
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("blit gpu image update target"),
            size: wgpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        Some(Self { device, queue, texture })
    }

    fn renderer(&self) -> Renderer {
        let text = blit_text_parley::Backend::new(FontContext {
            collection: Collection::new(CollectionOptions {
                shared: false,
                system_fonts: false,
            }),
            source_cache: SourceCache::default(),
        });
        Renderer::new(
            self.device.clone(),
            self.queue.clone(),
            wgpu::TextureFormat::Rgba8Unorm,
            Box::new(text),
            RendererConfig::default(),
        )
    }

    /// renders `images` filling the target and returns the pixels
    fn render(&self, renderer: &mut Renderer, images: &[&Image]) -> Vec<[u8; 4]> {
        renderer.reset_frame();
        for image in images {
            renderer.paint(LogicalRect::new(0.0, 0.0, SIZE as f32, SIZE as f32), *image);
        }
        renderer.render(&self.texture);
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("blit gpu image update readback"),
            size: u64::from(ROW_BYTES * SIZE),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(ROW_BYTES),
                    rows_per_image: None,
                },
            },
            self.texture.size(),
        );
        let submission = self.queue.submit([encoder.finish()]);
        let (sender, receiver) = mpsc::channel();
        readback.map_async(wgpu::MapMode::Read, .., move |result| sender.send(result).unwrap());
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        receiver.recv().unwrap().unwrap();
        let bytes = readback.get_mapped_range(..).unwrap();
        (0..SIZE as usize * SIZE as usize)
            .map(|index| {
                let start = (index / SIZE as usize) * ROW_BYTES as usize + (index % SIZE as usize) * 4;
                <[u8; 4]>::try_from(&bytes[start..start + 4]).unwrap()
            })
            .collect()
    }
}

#[test]
fn updates_images_in_place() {
    let Some(target) = Target::new() else {
        return;
    };
    let mut renderer = target.renderer();
    let red = [255, 0, 0, 255].repeat(4);
    let image = renderer.create_image(ImageData::new(
        ImagePixels::Owned(red.into()),
        ImageFormat::Rgba8Premultiplied,
        2,
        2,
    ));
    let id = image.id();
    let request = Image::new(&image);
    let at = |pixels: &[[u8; 4]], x: usize, y: usize| pixels[y * SIZE as usize + x];
    assert_eq!(at(&target.render(&mut renderer, &[&request]), 0, 0), [255, 0, 0, 255]);

    let green = [0, 255, 0, 255].repeat(4);
    renderer
        .update_image(
            &image,
            ImageData::new(ImagePixels::Owned(green.into()), ImageFormat::Rgba8Premultiplied, 2, 2),
        )
        .unwrap();
    assert_eq!(image.id(), id);
    assert_eq!(image.generation(), 1);
    let pixels = target.render(&mut renderer, &[&request]);
    assert!(pixels.iter().all(|pixel| *pixel == [0, 255, 0, 255]));

    let region = Rect {
        x: 1,
        y: 1,
        width: 1,
        height: 1,
    };
    renderer
        .update_image_region(&image, region, &[0, 0, 255, 255], 4)
        .unwrap();
    assert_eq!(image.generation(), 2);
    let pixels = target.render(&mut renderer, &[&request]);
    assert_eq!(at(&pixels, 3, 3), [0, 0, 255, 255]);
    assert_eq!(at(&pixels, 2, 2), [0, 0, 255, 255]);
    assert_eq!(at(&pixels, 1, 1), [0, 255, 0, 255]);
    assert_eq!(at(&pixels, 3, 0), [0, 255, 0, 255]);

    let rgb = renderer.create_image(ImageData::new(ImagePixels::Static(&[9; 12]), ImageFormat::Rgb8, 2, 2));
    renderer
        .update_image_region(
            &rgb,
            Rect {
                x: 0,
                y: 1,
                width: 2,
                height: 1,
            },
            &[10, 20, 30, 40, 50, 60],
            6,
        )
        .unwrap();
    let pixels = target.render(&mut renderer, &[&Image::new(&rgb)]);
    assert_eq!(at(&pixels, 0, 0), [9, 9, 9, 255]);
    assert_eq!(at(&pixels, 0, 3), [10, 20, 30, 255]);
    assert_eq!(at(&pixels, 3, 3), [40, 50, 60, 255]);

    let wrong_size = ImageData::new(ImagePixels::Static(&[0; 4]), ImageFormat::Rgba8Premultiplied, 1, 1);
    assert_eq!(renderer.update_image(&image, wrong_size), Err(ImageError::Mismatch));
    assert_eq!(image.generation(), 2);
}

#[test]
fn region_updates_respect_the_texture_rect_origin() {
    let Some(target) = Target::new() else {
        return;
    };
    let mut renderer = target.renderer();
    let mut data = ImageData::new(ImagePixels::Owned([10; 8].into()), ImageFormat::Luma8, SIZE, SIZE);
    data.texture_rect = Rect {
        x: 2,
        y: 2,
        width: 2,
        height: 2,
    };
    let image = renderer.create_image(data);
    let region = |x, y| Rect {
        x,
        y,
        width: 1,
        height: 1,
    };
    renderer.update_image_region(&image, region(3, 3), &[200], 1).unwrap();
    renderer.update_image_region(&image, region(2, 3), &[100], 1).unwrap();
    assert_eq!(
        renderer.update_image_region(&image, region(1, 2), &[1], 1),
        Err(ImageError::OutOfBounds)
    );
    let pixels = target.render(&mut renderer, &[&Image::new(&image)]);
    let at = |x: usize, y: usize| pixels[y * SIZE as usize + x];
    assert_eq!(at(3, 3), [200, 200, 200, 255]);
    assert_eq!(at(2, 3), [100, 100, 100, 255]);
    assert_eq!(at(2, 2), [10, 10, 10, 255]);
    assert_eq!(at(3, 2), [10, 10, 10, 255]);
}
