//! feeds generated frames to a video widget at a fixed rate and controls them like a player
//!
//! blit does not decode video: a real player would call `update_image` with every decoded frame
//! in the same way

#[cfg(not(feature = "wgpu"))]
use blit_desktop::cpu;
#[cfg(feature = "wgpu")]
use blit_desktop::wgpu;
use std::time::Duration;

use blit::Sides;
use blit_desktop::{
    Application, GraphicsBackend,
    winit::{dpi::LogicalSize, window::WindowAttributes},
};
use blit_gui::{
    color::Color,
    image::{ImageData, ImageFormat, ImagePixels},
    rectangle::Rectangle,
    style::BorderRadius,
    text::{Text, TextStyle},
    video::{Video, VideoHandle, VideoMode},
};
use blit_gui_widget::{
    interact,
    layout::{Align, flex},
};
use blit_text_parley::parley::{FontFamilyName, fontique::Blob};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 180;
const FRAME_RATE: f64 = 30.0;
const LENGTH: f64 = 10.0;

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
            .with_title("blit / video")
            .with_inner_size(LogicalSize::new(640, 420)),
        |_, _, window| {
            #[cfg(not(feature = "wgpu"))]
            let graphics = cpu::Backend::new(window.clone(), text, cpu::Config::default())?;
            #[cfg(feature = "wgpu")]
            let graphics = wgpu::Backend::new(window.clone(), text, wgpu::Config::default())?;
            let mut context = DesktopContext::new(window, graphics);
            let image = context.graphics.create_image(ImageData::new(
                ImagePixels::Owned(vec![0; (WIDTH * HEIGHT * 4) as usize].into()),
                ImageFormat::Rgba8Premultiplied,
                WIDTH,
                HEIGHT,
            ));
            let video = VideoHandle::new(image);
            video.set_looping(true);
            video.play();
            Ok((
                App {
                    video,
                    pixels: vec![255; (WIDTH * HEIGHT * 4) as usize],
                    shown: None,
                    position: 0.0,
                    last: None,
                },
                context,
            ))
        },
    )
    .unwrap();
}

struct App {
    video: VideoHandle,
    pixels: Vec<u8>,
    /// the index of the frame in the image
    shown: Option<u64>,
    position: f64,
    last: Option<Duration>,
}

impl App {
    /// the decoder's job: advances the clock while playing and returns the frame due at it
    fn advance(&mut self, now: Duration) -> u64 {
        if let Some(seconds) = self.video.take_seek() {
            self.position = seconds;
        }
        if let Some(last) = self.last.replace(now)
            && self.video.is_playing()
        {
            self.position += (now - last).as_secs_f64();
        }
        if self.position >= LENGTH {
            self.position = if self.video.is_looping() {
                self.position % LENGTH
            } else {
                LENGTH
            };
        }
        self.video.report(self.position, Some(LENGTH), self.position >= LENGTH);
        (self.position * FRAME_RATE) as u64
    }

    fn draw(&mut self, frame: u64) {
        let time = frame as f32 / FRAME_RATE as f32;
        for (index, pixel) in self.pixels.chunks_exact_mut(4).enumerate() {
            let x = (index as u32 % WIDTH) as f32 / WIDTH as f32;
            let y = (index as u32 / WIDTH) as f32 / HEIGHT as f32;
            let wave = |phase: f32| ((time * 2.0 + (x * 6.0 + y * 3.0) + phase).sin() * 0.5 + 0.5) * 255.0;
            pixel.copy_from_slice(&[wave(0.0) as u8, wave(2.1) as u8, wave(4.2) as u8, 255]);
        }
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
        let frame = self.advance(ui.time());
        if self.shown != Some(frame) {
            self.draw(frame);
            let data = ImageData::new(
                ImagePixels::Owned(self.pixels.as_slice().into()),
                ImageFormat::Rgba8Premultiplied,
                WIDTH,
                HEIGHT,
            );
            ui.context_mut()
                .graphics
                .update_image(self.video.image(), data)
                .expect("the image keeps its size and format");
            self.shown = Some(frame);
        }
        let mut root = ui.layout(flex::column().gap(12.0).align(Align::Stretch)).pad(16.0);
        root.insert(Rectangle::new().background(Color::rgb(24, 24, 30)));
        root.child()
            .item(flex::item().grow())
            .insert(Video::new(&self.video).mode(VideoMode::Composited));
        let playing = self.video.is_playing();
        let mut bar = root.child().layout(flex::row().gap(12.0).align(Align::Center));
        {
            let mut button = bar.child().layout(flex::row()).pad(Sides::xy(16.0, 8.0));
            let press = button.interact(interact::press());
            button.insert(
                Rectangle::new()
                    .background(if press.active {
                        Color::rgb(40, 90, 200)
                    } else {
                        Color::rgb(70, 130, 245)
                    })
                    .radius(BorderRadius::all(6.0)),
            );
            button.child().insert(
                Text::new(if playing { "pause" } else { "play" })
                    .style(TextStyle::new().size(16.0).color(Color::WHITE)),
            );
            if press.clicked {
                if playing {
                    self.video.pause();
                } else {
                    self.video.play();
                }
            }
        }
        bar.child().insert(
            Text::new(format_args!("{:.1} / {LENGTH:.1} s", self.position))
                .style(TextStyle::new().size(16.0).color(Color::rgb(235, 235, 240))),
        );
        drop(bar);
        // the clock moves while playing, so the next frame is due after one video frame
        if playing {
            root.interval(Duration::from_secs_f64(1.0 / FRAME_RATE));
        }
    }
}
