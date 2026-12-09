//! a colourful page that runs on android, see `nix run .#test-android`

#![cfg(target_os = "android")]

use blit::Ui;
use blit_desktop::{
    Application, DesktopContext, cpu,
    winit::{platform::android::activity::AndroidApp, window::WindowAttributes},
};
use blit_gui::{
    color::Color,
    rectangle::Rectangle,
    style::BorderRadius,
    text::{Text, TextStyle},
};
use blit_gui_widget::layout::{Align, flex};

const BACKGROUND: Color = Color::rgb(24, 24, 30);
const TILES: [Color; 6] = [
    Color::rgb(70, 130, 245),
    Color::rgb(235, 90, 90),
    Color::rgb(90, 200, 120),
    Color::rgb(240, 190, 70),
    Color::rgb(170, 110, 230),
    Color::rgb(70, 200, 210),
];

struct App;

impl Application for App {
    type Input = ();
    type Graphics = cpu::Backend;
    type Context = DesktopContext<cpu::Backend>;

    fn input(&mut self, _: ()) {}

    fn build(&mut self, ui: Ui<'_, Self::Context>) {
        let mut root = ui.layout(flex::column().gap(16.0).align(Align::Stretch)).pad(24.0);
        root.insert(Rectangle::new().background(BACKGROUND));
        root.child()
            .insert(Text::new("blit on android").style(TextStyle::new().size(28.0).weight(700).color(Color::WHITE)));
        for color in TILES {
            let tile = root.child().item(flex::item().grow());
            tile.insert(Rectangle::new().background(color).radius(BorderRadius::all(12.0)));
        }
    }
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    blit_desktop::run_android::<App>(app, WindowAttributes::default(), |_, _, window| {
        let graphics = cpu::Backend::new(
            window.clone(),
            blit_text_parley::Backend::default(),
            cpu::Config::default(),
        )?;
        Ok((App, DesktopContext::new(window, graphics)))
    })
    .unwrap();
}
