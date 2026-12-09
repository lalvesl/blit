//! animates an image by updating its pixels every frame

#[cfg(not(feature = "wgpu"))]
use blit_desktop::cpu;
#[cfg(feature = "wgpu")]
use blit_desktop::wgpu;
use blit_desktop::{
    Application, GraphicsBackend,
    winit::{dpi::LogicalSize, window::WindowAttributes},
};
use blit_gui::image::{Image, ImageData, ImageFit, ImageFormat, ImageHandle, ImagePixels};
use blit_text_parley::parley::{FontFamilyName, fontique::Blob};

const SIZE: u32 = 128;

#[cfg(not(feature = "wgpu"))]
type DesktopContext = blit_desktop::DesktopContext<cpu::Backend>;
#[cfg(feature = "wgpu")]
type DesktopContext = blit_desktop::DesktopContext<wgpu::Backend>;

fn main() {
    let mut text = blit_text_parley::Backend::default();
    let mut families = Vec::new();
    for entry in std::fs::read_dir(std::path::Path::new(env!("BLIT_TEST_FONT")).with_file_name("")).unwrap() {
        let Ok(data) = std::fs::read(entry.unwrap().path()) else {
            continue;
        };
        for (id, _) in text
            .fonts
            .collection
            .register_fonts(Blob::new(std::sync::Arc::new(data)), None)
        {
            if let Some(name) = text.fonts.collection.family_name(id) {
                families.push(FontFamilyName::Named(name.to_owned().into()));
            }
        }
    }
    let text = text.font(blit_gui::text::FontId::default(), families);
    blit_desktop::run(
        WindowAttributes::default()
            .with_title("blit / image")
            .with_inner_size(LogicalSize::new(512, 512)),
        |_, _, window| {
            #[cfg(not(feature = "wgpu"))]
            let graphics = cpu::Backend::new(window.clone(), text, cpu::Config::default())?;
            #[cfg(feature = "wgpu")]
            let graphics = wgpu::Backend::new(window.clone(), text, wgpu::Config::default())?;
            let mut context = DesktopContext::new(window, graphics);
            let image = context.graphics.create_image(ImageData::new(
                ImagePixels::Owned(vec![0; (SIZE * SIZE * 4) as usize].into()),
                ImageFormat::Rgba8Premultiplied,
                SIZE,
                SIZE,
            ));
            Ok((
                App {
                    image,
                    pixels: vec![255; (SIZE * SIZE * 4) as usize],
                },
                context,
            ))
        },
    )
    .unwrap();
}

struct App {
    image: ImageHandle,
    pixels: Vec<u8>,
}

impl Application for App {
    type Input = ();
    #[cfg(not(feature = "wgpu"))]
    type Graphics = cpu::Backend;
    #[cfg(feature = "wgpu")]
    type Graphics = wgpu::Backend;
    type Context = DesktopContext;

    fn input(&mut self, _: Self::Input) {}

    fn build(&mut self, mut ui: blit::Ui<'_, Self::Context>) {
        let time = ui.time().as_secs_f32();
        for (index, pixel) in self.pixels.chunks_exact_mut(4).enumerate() {
            let x = (index as u32 % SIZE) as f32 / SIZE as f32;
            let y = (index as u32 / SIZE) as f32 / SIZE as f32;
            let wave = |phase: f32| ((time * 2.0 + (x + y) * 8.0 + phase).sin() * 0.5 + 0.5) * 255.0;
            pixel.copy_from_slice(&[wave(0.0) as u8, wave(2.1) as u8, wave(4.2) as u8, 255]);
        }
        let data = ImageData::new(
            ImagePixels::Owned(self.pixels.as_slice().into()),
            ImageFormat::Rgba8Premultiplied,
            SIZE,
            SIZE,
        );
        ui.context_mut()
            .graphics
            .update_image(&self.image, data)
            .expect("the image keeps its size and format");
        ui.insert(Image::new(&self.image).fit(ImageFit::Contain));
        ui.request_frame();
    }
}
