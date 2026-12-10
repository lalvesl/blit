//! loads png, jpeg and svg through the native loader and draws a build-time path icon

#[cfg(not(feature = "wgpu"))]
use blit_desktop::cpu;
#[cfg(feature = "wgpu")]
use blit_desktop::wgpu;
use blit_desktop::{
    Application, GraphicsSink,
    winit::{dpi::LogicalSize, window::WindowAttributes},
};
use blit_gui::{
    image::{Image, ImageFit, ImageSampling},
    loader::{ImageLoader, ImageSource, ImageTicket, SizeHint},
};
use blit_image_native::Loader;
use blit_text_parley::parley::{FontFamilyName, fontique::Blob};
use blit_widget::layout::{Align, flex};

#[cfg(not(feature = "wgpu"))]
mod heart {
    include!(concat!(env!("OUT_DIR"), "/heart.rs"));
}

const SVG: &str = include_str!("icons/heart.svg");

#[cfg(not(feature = "wgpu"))]
type DesktopContext = blit_desktop::DesktopContext<cpu::Backend>;
#[cfg(feature = "wgpu")]
type DesktopContext = blit_desktop::DesktopContext<wgpu::Backend>;

/// a 32x32 png with a soft-edged translucent disc, encoded at startup
fn sample_png() -> Vec<u8> {
    let mut pixels = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32i32 {
        for x in 0..32i32 {
            let distance = (((x - 16).pow(2) + (y - 16).pow(2)) as f32).sqrt();
            let alpha = ((16.0 - distance) * 32.0).clamp(0.0, 255.0) as u8;
            pixels.extend([x as u8 * 8, 255 - y as u8 * 8, 160, alpha]);
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 32, 32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
    out
}

/// a 64x64 jpeg gradient, encoded at startup
fn sample_jpeg() -> Vec<u8> {
    let mut pixels = Vec::with_capacity(64 * 64 * 3);
    for y in 0..64u32 {
        for x in 0..64u32 {
            pixels.extend([(x * 4) as u8, (y * 4) as u8, 255 - (x * 2 + y * 2) as u8]);
        }
    }
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 90)
        .encode(&pixels, 64, 64, jpeg_encoder::ColorType::Rgb)
        .unwrap();
    out
}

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
            .with_title("blit / loader")
            .with_inner_size(LogicalSize::new(720, 320)),
        |proxy, _, window| {
            #[cfg(not(feature = "wgpu"))]
            let graphics = cpu::Backend::new(window.clone(), text, cpu::Config::default())?;
            #[cfg(feature = "wgpu")]
            let graphics = wgpu::Backend::new(window.clone(), text, wgpu::Config::default())?;
            Ok((
                App {
                    loader: Loader::new(move || {
                        // wakes the idle event loop; `input` runs and a frame follows
                        let _ = proxy.send_event(());
                    }),
                    tickets: Vec::new(),
                    scale: 0.0,
                },
                DesktopContext::new(window, graphics),
            ))
        },
    )
    .unwrap();
}

struct Tile {
    ticket: ImageTicket,
    size: f32,
    sampling: ImageSampling,
}

struct App {
    loader: Loader,
    tickets: Vec<Tile>,
    scale: f32,
}

impl App {
    /// starts the loads again when the scale factor changes, so the svg is rasterised at the new physical size
    fn load(&mut self, scale: f32) {
        self.scale = scale;
        let mut svg = |size: f32| {
            let side = (size * scale).round() as u32;
            self.loader.load(
                ImageSource::Bytes(SVG.as_bytes().into()),
                SizeHint {
                    physical: Some(blit::Size::new(side, side)),
                },
            )
        };
        let small = svg(48.0);
        let large = svg(144.0);
        let png = self
            .loader
            .load(ImageSource::Bytes(sample_png().into()), SizeHint::default());
        let jpeg = self
            .loader
            .load(ImageSource::Bytes(sample_jpeg().into()), SizeHint::default());
        self.tickets = vec![
            Tile {
                ticket: png,
                size: 96.0,
                sampling: ImageSampling::Nearest,
            },
            Tile {
                ticket: jpeg,
                size: 96.0,
                sampling: ImageSampling::Bilinear,
            },
            Tile {
                ticket: small,
                size: 48.0,
                sampling: ImageSampling::Bilinear,
            },
            Tile {
                ticket: large,
                size: 144.0,
                sampling: ImageSampling::Bilinear,
            },
        ];
        self.loader.trim();
    }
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
        let scale = ui.context_mut().window.scale_factor() as f32;
        if scale != self.scale {
            self.load(scale);
        }
        let context = ui.context_mut();
        if self.loader.poll(&mut GraphicsSink(&mut context.graphics)) > 0 {
            ui.request_frame();
        }
        let mut row = ui.layout(flex::row().gap(16.0).align(Align::Center)).pad(16.0);
        for tile in &self.tickets {
            if let Some(handle) = tile.ticket.handle() {
                row.child()
                    .item(flex::item().width(tile.size).height(tile.size))
                    .insert(Image::new(&handle).fit(ImageFit::Contain).sampling(tile.sampling));
            }
        }
        #[cfg(not(feature = "wgpu"))]
        paint_icon(row.child().item(flex::item().width(96.0).height(96.0)).ui());
    }
}

/// paths are not drawn by the wgpu backend yet
#[cfg(not(feature = "wgpu"))]
fn paint_icon(mut ui: blit::Ui<'_, DesktopContext>) {
    use blit_gui::path::{FillRule, PathBuilder, Verb};
    ui.paint(|cx, area| {
        let mut builder = PathBuilder {
            verbs: cx.scratch().alloc(heart::HEART_VERBS.len()),
            points: cx.scratch().alloc(heart::HEART_POINTS.len()),
        };
        let [x, y, width, height] = heart::HEART_VIEW_BOX;
        let map = |p: blit::LogicalPoint| {
            (
                area.x + (p.x - x) / width * area.width,
                area.y + (p.y - y) / height * area.height,
            )
        };
        let mut points = heart::HEART_POINTS.iter().copied();
        for verb in heart::HEART_VERBS {
            match verb {
                Verb::Move => {
                    let (x, y) = map(points.next().unwrap());
                    builder.move_to(x, y);
                }
                Verb::Line => {
                    let (x, y) = map(points.next().unwrap());
                    builder.line_to(x, y);
                }
                Verb::Quad => {
                    let (cx, cy) = map(points.next().unwrap());
                    let (x, y) = map(points.next().unwrap());
                    builder.quad_to(cx, cy, x, y);
                }
                Verb::Cubic => {
                    let (ax, ay) = map(points.next().unwrap());
                    let (bx, by) = map(points.next().unwrap());
                    let (x, y) = map(points.next().unwrap());
                    builder.cubic_to(ax, ay, bx, by, x, y);
                }
                Verb::Close => {
                    builder.close();
                }
            }
        }
        builder
            .path()
            .fill(blit_gui::color::Color::rgb(220, 50, 80))
            .rule(FillRule::NonZero)
            .paint(cx.context_mut());
    });
}
