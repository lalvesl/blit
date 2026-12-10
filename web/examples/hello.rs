//! text, scrolling and text fields in a browser, see `web/build.sh`

#![cfg(target_arch = "wasm32")]

use blit::{Actions, Container, Layout, Role, Semantics, Sides, Ui, input::InputMode};
use blit_gui::{
    color::Color,
    loader::{ImageSource, ImageTicket, LoadState, SizeHint},
    rectangle::Rectangle,
    style::{Border, BorderRadius},
    text::{Text, TextStyle},
};
use blit_gui_widget::{
    interact,
    layout::{Align, flex},
    scroll::{Scroll, ScrollState},
    text_input::{TextInput, TextInputState},
};
use blit_web::{Accessibility, WebConfig, WebContext};
use wasm_bindgen::{JsCast, prelude::*};

const BACKGROUND: Color = Color::rgb(24, 24, 30);
const SURFACE: Color = Color::rgb(36, 36, 46);
const TEXT: Color = Color::rgb(235, 235, 240);
const MUTED: Color = Color::rgb(150, 150, 165);
const ACCENT: Color = Color::rgb(70, 130, 245);
const IMAGE: &str = "data:image/bmp;base64,Qk1GAAAAAAAAADYAAAAoAAAAAgAAAAIAAAABABgAAAAAABAAAAATCwAAEwsAAAAAAAAAAAAAAAD/AP8AAAD/AAD///8AAA==";

#[derive(Default)]
struct App {
    clicks: u32,
    scroll: ScrollState,
    name: TextInputState,
    amount: TextInputState,
    image: Option<ImageTicket>,
}

#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    let canvas = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("canvas"))
        .ok_or("no canvas")?
        .dyn_into()?;
    let mut app = App::default();
    blit_web::run(
        canvas,
        WebConfig {
            background: BACKGROUND,
            accessibility: Accessibility::On,
            ..WebConfig::default()
        },
        move |ui| app.build(ui),
    )
}

impl App {
    fn build(&mut self, ui: Ui<'_, WebContext>) {
        let mut root = ui.layout(flex::column().gap(12.0).align(Align::Stretch)).pad(20.0);
        root.insert(Rectangle::new().background(BACKGROUND));
        {
            let mut title = root.child().ui();
            title.semantics(Semantics::new(Role::Heading).label("blit on the web"));
            title.insert(Text::new("blit on the web").style(TextStyle::new().size(28.0).weight(700).color(TEXT)));
        }
        root.child().insert(
            Text::new("text is drawn by the browser, layout and input by blit")
                .style(TextStyle::new().size(14.0).color(MUTED)),
        );
        {
            let mut button = root.child().layout(flex::row()).pad(Sides::xy(16.0, 10.0));
            let press = button.interact(interact::press());
            button.semantics(
                Semantics::new(Role::Button)
                    .label("click me")
                    .actions(Actions::CLICK | Actions::FOCUS)
                    .focusable(true),
            );
            let background = if press.active { Color::rgb(40, 90, 200) } else { ACCENT };
            button.insert(Rectangle::new().background(background).radius(BorderRadius::all(6.0)));
            button
                .child()
                .insert(Text::new("click me").style(TextStyle::new().size(16.0).color(Color::WHITE)));
            if press.clicked {
                self.clicks += 1;
            }
        }
        {
            let mut status = root.child().ui();
            status.semantics(Semantics::new(Role::Label).label(format_args!("clicked {} times", self.clicks)));
            status.insert(
                Text::new(format_args!("clicked {} times", self.clicks)).style(TextStyle::new().size(16.0).color(TEXT)),
            );
        }
        // a 2x2 bmp the browser decodes, drawn as its size once it is ready
        let image = self
            .image
            .get_or_insert_with(|| {
                root.context_mut()
                    .load_image(ImageSource::Url(IMAGE.into()), SizeHint::default())
            })
            .state();
        let image = match image {
            LoadState::Pending => "loading an image".to_owned(),
            LoadState::Ready(handle) => format!("loaded a {}x{} image", handle.size().width, handle.size().height),
            LoadState::Failed(error) => {
                web_sys::console::error_1(&format!("the image failed to load: {error:?}").into());
                format!("the image failed: {error:?}")
            }
        };
        root.child()
            .insert(Text::new(image.as_str()).style(TextStyle::new().size(14.0).color(MUTED)));
        field(&mut root, &mut self.name, "your name", InputMode::Text);
        field(&mut root, &mut self.amount, "an amount", InputMode::Decimal);
        let mut list = root.child().item(flex::item().grow()).layout(flex::column());
        list.insert(Rectangle::new().background(SURFACE).radius(BorderRadius::all(8.0)));
        Scroll::new(&mut self.scroll)
            .scroll_speed(2.0)
            .floating(true)
            .begin(list.child().item(flex::item().grow()).ui())
            .content(|ui| {
                let mut rows = ui.layout(flex::column().gap(6.0)).pad(12.0);
                for index in 0..60 {
                    let mut row = rows.child().ui();
                    row.semantics(Semantics::new(Role::ListItem).label(format_args!("row {index}")));
                    row.insert(
                        Text::new(format_args!("row {index}: the quick brown fox jumps over the lazy dog"))
                            .style(TextStyle::new().size(15.0).color(TEXT)),
                    );
                }
            })
            .scrollbar(
                |mut ui| {
                    ui.constrain(blit::Constraints {
                        min: blit::Size::uniform(10.0),
                        max: blit::Size::uniform(f32::INFINITY),
                    });
                },
                |ui, active| {
                    let mut thumb = ui.layout(()).pad(2.0);
                    thumb.child().insert(
                        Rectangle::new()
                            .background(if active { MUTED } else { Color::rgb(80, 80, 95) })
                            .radius(BorderRadius::all(3.0)),
                    );
                },
            );
    }
}

/// a single line text input, which tells the browser where it is while it holds focus
fn field<L: Layout<WebContext, Item = flex::Item<f32>>>(
    parent: &mut Container<'_, WebContext, L>,
    state: &mut TextInputState,
    placeholder: &str,
    mode: InputMode,
) {
    let style = TextStyle::new().size(16.0).color(TEXT);
    let padding = Sides::xy(10.0, 8.0);
    let mut ui = parent.child().item(flex::item().height(38.0)).ui();
    let hovered = ui.interact(interact::press()).hovered;
    let focused = ui.focused();
    let border = if focused {
        ACCENT
    } else if hovered {
        MUTED
    } else {
        Color::rgb(70, 70, 85)
    };
    ui.insert(
        Rectangle::new()
            .background(SURFACE)
            .border(Border::solid(1.0, border))
            .radius(BorderRadius::all(6.0)),
    );
    TextInput::new(state)
        .style(style)
        .padding(padding)
        .placeholder(placeholder)
        .input_mode(mode)
        .placeholder_color(MUTED)
        .selection_background(Color::rgba(70, 130, 245, 110))
        .cursor_background(ACCENT)
        .build(ui);
}
