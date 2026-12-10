//! text, scrolling and text fields in a browser, see `web/build.sh`

#![cfg(target_arch = "wasm32")]

use blit::{Actions, Container, Layout, Role, Semantics, Sides, Ui};
use blit_gui::{
    Context as _,
    color::Color,
    rectangle::Rectangle,
    style::{Border, BorderRadius},
    text::{Text, TextOptions, TextRequest, TextStyle, VerticalAlign},
};
use blit_gui_widget::{
    interact,
    layout::{Align, flex},
    scroll::{Scroll, ScrollState},
    text_input::{TextInput, TextInputState},
};
use blit_web::{Accessibility, EnterKey, InputMode, TextField, WebConfig, WebContext};
use wasm_bindgen::{JsCast, prelude::*};

const BACKGROUND: Color = Color::rgb(24, 24, 30);
const SURFACE: Color = Color::rgb(36, 36, 46);
const TEXT: Color = Color::rgb(235, 235, 240);
const MUTED: Color = Color::rgb(150, 150, 165);
const ACCENT: Color = Color::rgb(70, 130, 245);

#[derive(Default)]
struct App {
    clicks: u32,
    scroll: ScrollState,
    name: TextInputState,
    amount: TextInputState,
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
        field(
            &mut root,
            &mut self.name,
            "your name",
            TextField::new(Default::default())
                .mode(InputMode::Text)
                .enter(EnterKey::Next),
        );
        field(
            &mut root,
            &mut self.amount,
            "an amount",
            TextField::new(Default::default())
                .mode(InputMode::Decimal)
                .enter(EnterKey::Done),
        );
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

/// a single line text input that tells the browser where it is while it holds focus
fn field<L: Layout<WebContext, Item = flex::Item<f32>>>(
    parent: &mut Container<'_, WebContext, L>,
    state: &mut TextInputState,
    placeholder: &str,
    hints: TextField,
) {
    let style = TextStyle::new().size(16.0).color(TEXT);
    let padding = Sides::xy(10.0, 8.0);
    let mut ui = parent.child().item(flex::item().height(38.0)).ui();
    let area = ui.area();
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
    let response = TextInput::new(state)
        .style(style)
        .padding(padding)
        .placeholder(placeholder)
        .placeholder_color(MUTED)
        .selection_background(Color::rgba(70, 130, 245, 110))
        .cursor_background(ACCENT)
        .build(ui);
    if let (true, Some(area)) = (response.focused, area) {
        let cx = parent.context_mut();
        let run = cx.text().text_run(state.value(), style);
        let options = TextOptions::new().max_lines(1).vertical_align(VerticalAlign::Center);
        let request = TextRequest::new(run).offset(state.offset).options(options);
        let caret = cx
            .text()
            .caret_rect(area.inset(padding), &request, state.cursor, state.upstream);
        cx.text_field(TextField {
            area,
            caret: Some(caret),
            ..hints
        });
    }
}
