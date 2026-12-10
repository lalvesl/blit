//! the two ways to show video in a browser side by side, see `web/build.sh video`
//!
//! the page provides the source: a generated stream by default, a file or a url when it has one
//! (`window.blitVideos` holds the elements). the left video is a `<video>` element over the
//! canvas, the right one is copied into an image and has a label painted over it

#![cfg(target_arch = "wasm32")]

use blit::{Sides, Size, Ui};
use blit_gui::{
    color::Color,
    image::ImageFit,
    rectangle::Rectangle,
    style::BorderRadius,
    text::{Text, TextStyle},
    video::{Video, VideoHandle, VideoMode},
};
use blit_gui_widget::{
    interact,
    layout::{Align, flex},
};
use blit_web::{WebConfig, WebContext};
use wasm_bindgen::{JsCast, prelude::*};
use web_sys::HtmlVideoElement;

const BACKGROUND: Color = Color::rgb(24, 24, 30);
const SURFACE: Color = Color::rgb(36, 36, 46);
const TEXT: Color = Color::rgb(235, 235, 240);
const MUTED: Color = Color::rgb(150, 150, 165);
const ACCENT: Color = Color::rgb(70, 130, 245);

struct App {
    elements: [HtmlVideoElement; 2],
    /// the frame size of the composited video, `window.blitCompositedSize` or 640 by 360
    frame: Size<u32>,
    videos: Option<[VideoHandle; 2]>,
}

#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let document = window.document().ok_or("no document")?;
    let canvas = document.get_element_by_id("canvas").ok_or("no canvas")?.dyn_into()?;
    let elements = [(); 2].map(|_| {
        let element: HtmlVideoElement = document.create_element("video").unwrap().unchecked_into();
        element.set_cross_origin(Some("anonymous"));
        element.set_loop(true);
        element
    });
    let array = js_sys::Array::new();
    elements.iter().for_each(|element| {
        array.push(element);
    });
    js_sys::Reflect::set(&window, &"blitVideos".into(), &array)?;
    let size = js_sys::Reflect::get(&window, &"blitCompositedSize".into())
        .ok()
        .filter(|value| value.is_object())
        .map(|value| js_sys::Array::from(&value))
        .map(|size| {
            Size::new(
                size.get(0).as_f64().unwrap_or(640.0) as u32,
                size.get(1).as_f64().unwrap_or(360.0) as u32,
            )
        })
        .unwrap_or(Size::new(640, 360));
    let mut app = App {
        elements,
        frame: size,
        videos: None,
    };
    blit_web::run(
        canvas,
        WebConfig {
            background: BACKGROUND,
            ..WebConfig::default()
        },
        move |ui| app.build(ui),
    )
}

impl App {
    fn build(&mut self, mut ui: Ui<'_, WebContext>) {
        let videos = self.videos.get_or_insert_with(|| {
            let context = ui.context_mut();
            let [first, second] = self.elements.clone();
            let videos = [
                context.create_video(first, Size::new(16 * 20, 9 * 20)),
                context.create_video(second, self.frame),
            ];
            for video in &videos {
                video.set_muted(true);
                video.play();
            }
            videos
        });
        let mut root = ui.layout(flex::column().gap(12.0).align(Align::Stretch)).pad(20.0);
        root.insert(Rectangle::new().background(BACKGROUND));
        root.child()
            .insert(Text::new("video in blit").style(TextStyle::new().size(28.0).weight(700).color(TEXT)));
        let mut row = root
            .child()
            .item(flex::item().grow())
            .layout(flex::row().gap(16.0).align(Align::Stretch));
        for (video, mode) in videos.iter().zip([VideoMode::Overlay, VideoMode::Composited]) {
            let mut panel = row
                .child()
                .item(flex::item().grow())
                .layout(flex::column().gap(8.0).align(Align::Stretch));
            panel.child().insert(
                Text::new(match mode {
                    VideoMode::Overlay => "overlay: a video element over the canvas",
                    VideoMode::Composited => "composited: frames copied into an image",
                })
                .style(TextStyle::new().size(14.0).color(MUTED)),
            );
            let mut stage = panel.child().item(flex::item().grow()).layout(());
            stage.clip_rounded(12.0);
            stage.insert(Rectangle::new().background(SURFACE));
            stage.child().insert(Video::new(video).fit(ImageFit::Cover).mode(mode));
            if mode == VideoMode::Composited {
                let mut corner = stage.child().layout(flex::column().align(Align::Start)).pad(10.0);
                let mut label = corner.child().layout(flex::row()).pad(Sides::xy(10.0, 6.0));
                label.insert(
                    Rectangle::new()
                        .background(Color::rgba(0, 0, 0, 160))
                        .radius(BorderRadius::all(6.0)),
                );
                label.child().insert(
                    Text::new("painted by blit over the video").style(TextStyle::new().size(14.0).color(Color::WHITE)),
                );
            }
            drop(stage);
            let mut bar = panel.child().layout(flex::row().gap(8.0).align(Align::Center));
            let playing = video.is_playing();
            if button(&mut bar, if playing { "pause" } else { "play" }) {
                video.set_playing(!playing);
            }
            if button(&mut bar, if video.is_muted() { "unmute" } else { "mute" }) {
                video.set_muted(!video.is_muted());
            }
            if button(&mut bar, "restart") {
                video.seek(0.0);
            }
            let time = video.position();
            match video.duration() {
                Some(duration) => bar.child().insert(
                    Text::new(format_args!("{time:.1} / {duration:.1} s"))
                        .style(TextStyle::new().size(14.0).color(TEXT)),
                ),
                None => bar
                    .child()
                    .insert(Text::new(format_args!("{time:.1} s")).style(TextStyle::new().size(14.0).color(TEXT))),
            };
        }
    }
}

fn button<L: blit::Layout<WebContext, Item = flex::Item<f32>>>(
    parent: &mut blit::Container<'_, WebContext, L>,
    label: &str,
) -> bool {
    let mut button = parent.child().layout(flex::row()).pad(Sides::xy(12.0, 7.0));
    let press = button.interact(interact::press());
    let background = if press.active { Color::rgb(40, 90, 200) } else { ACCENT };
    button.insert(Rectangle::new().background(background).radius(BorderRadius::all(6.0)));
    button
        .child()
        .insert(Text::new(label).style(TextStyle::new().size(14.0).color(Color::WHITE)));
    press.clicked
}
