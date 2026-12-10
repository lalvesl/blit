use blit::{KeyboardEvent, Paint, Sides, StrSource, Ui, input::InputMode};
use blit_widget::text_input::{Config, Map};
pub use blit_widget::text_input::{Edit, Response as TextInputResponse, default_keymap};
pub type TextInputState = blit_widget::text_input::State<i32>;

use crate::{
    TuiContext,
    cell::{Cell, CellStyle},
    color::Color,
    text::{FrameText, TextAttributes, TextOptions, TextRequest, TextWrap},
};

blit::builder! {
    /// single or multiline text editing with configurable keyboard bindings
    ///
    /// [`Self::keymap`] overrides [`default_keymap`] and receives [`Self::multiline`].
    /// return `None` to let an event bubble.
    /// the edited text lives in [`TextInputState`]
    /// only the text, selection, and caret are painted so callers draw any frame behind it
    pub struct TextInput<'a> {
        new(state: &'a mut TextInputState),
        multiline: bool = false,
        /// names the input to assistive technology
        #[into]
        label: StrSource<'a> = StrSource::default(),
        /// masks the text and disables copy and cut
        password: bool = false,
        input_mode: InputMode = InputMode::Text,
        keymap: fn(KeyboardEvent<'_>, bool) -> Option<Edit> = default_keymap,
        #[into]
        placeholder: StrSource<'a> = StrSource::default(),
        padding: Sides<i32> = Sides::all(0),
        color: Color = Color::Reset,
        placeholder_color: Color = Color::DARK_GRAY,
        selection_background: Color = Color::BLUE,
        cursor_background: Color = Color::DARK_GRAY,
        attributes: TextAttributes = TextAttributes::NONE,
    }
}

impl TextInput<'_> {
    pub fn build<C>(self, mut ui: Ui<'_, C>) -> TextInputResponse
    where
        C: blit_widget::Context<Scalar = i32>
            + blit_widget::Clipboard
            + blit::HasFrameStore
            + Paint<FrameText>
            + AsMut<TuiContext>,
    {
        let Self {
            state,
            multiline,
            label,
            password,
            input_mode,
            keymap,
            placeholder,
            padding,
            color,
            placeholder_color,
            selection_background,
            cursor_background,
            attributes,
        } = self;
        let options = if multiline {
            TextOptions::new().wrap(TextWrap::Word)
        } else {
            TextOptions::new().max_lines(1)
        };
        let (response, text) = blit_widget::text_input::drive(
            &mut ui,
            state,
            Config {
                multiline,
                password,
                mode: input_mode,
                padding,
            },
            label,
            keymap,
            |cx, text| cx.as_mut().renderer.text_run(text),
            |cx, run, area, offset, position| {
                let request = TextRequest::new(run).offset(offset).options(options);
                cx.as_mut().renderer.offset_at_position(area, &request, position)
            },
            |cx, run, area, offset, cursor, upstream| {
                let request = TextRequest::new(run).offset(offset).options(options);
                cx.as_mut().renderer.caret_rect(area, &request, cursor, upstream)
            },
        );
        let display = if state.value().is_empty() && state.preedit().is_none() {
            let placeholder = ui.scratch().str(placeholder);
            if placeholder.is_empty() {
                text
            } else {
                ui.context_mut().as_mut().renderer.text_run(&placeholder)
            }
        } else {
            text
        };
        let map = Map::new(state, password);
        let ((start, end), cursor, preedit) = (map.selection(state), map.caret(state), map.preedit_range(state));
        let (upstream, offset) = (state.upstream, state.offset);
        let pad = padding.size();
        ui.measure(move |cx, constraints| {
            let max_width =
                (multiline && constraints.max.width != i32::MAX).then_some((constraints.max.width - pad.width).max(0));
            let mut fit = cx.as_mut().renderer.measure(display, max_width, options);
            fit.min.width = 0;
            if multiline {
                fit.min.height = 0;
            }
            blit::Fit::new(fit.min + pad, fit.natural + pad)
        });
        ui.paint(move |cx, area| {
            let scratch = cx.scratch();
            let renderer = &mut cx.context_mut().as_mut().renderer;
            let area = area.inset(padding);
            let request = TextRequest::new(text).offset(offset).options(options);
            let selected = if start != end {
                Some(start..end)
            } else {
                preedit.clone()
            };
            if let Some(selected) = selected {
                let rects = renderer.range_rects(area, &request, selected, scratch);
                for rect in &*rects {
                    if let Some(selection) = rect.intersection(area) {
                        renderer
                            .cells(selection)
                            .clear(Cell::default().style(CellStyle::new().background(selection_background)));
                    }
                }
            }
            if response.focused
                && let Some(caret) = renderer.caret_rect(area, &request, cursor, upstream).intersection(area)
            {
                renderer
                    .cells(caret)
                    .clear(Cell::default().style(CellStyle::new().background(cursor_background)));
            }
            let color = if display != text { placeholder_color } else { color };
            let text = FrameText::new(display)
                .color(color)
                .attributes(attributes)
                .offset(offset)
                .options(options);
            cx.context_mut().paint(area, &text);
        });
        response
    }
}

#[cfg(test)]
mod tests {
    use core::time::Duration;

    use blit::{
        FrameInfo, Size, Tree,
        input::{Input, Key, KeyInput, Modifiers},
    };

    use super::*;
    use crate::{RendererConfig, TuiRenderer};

    fn copied(password: bool) -> Option<String> {
        let mut context = TuiContext::new(TuiRenderer::new(RendererConfig::new().columns(8).rows(1)));
        let mut tree = Tree::default();
        let mut state = TextInputState::default();
        state.set_value("secret");
        let mut copy = KeyInput::new(Key::Character('c'));
        copy.modifiers = Modifiers::CONTROL;
        let mut select_all = KeyInput::new(Key::Character('a'));
        select_all.modifiers = Modifiers::CONTROL;
        for input in [Input::None, Input::None, Input::Key(select_all), Input::Key(copy)] {
            tree.build(
                &mut context,
                FrameInfo::new(Size::new(8, 1)),
                Duration::ZERO,
                input,
                |mut ui: blit::Ui<'_, TuiContext>| {
                    ui.focus();
                    TextInput::new(&mut state).password(password).build(ui);
                },
            );
            tree.layout(&mut context);
        }
        context.pending_copy.take()
    }

    #[test]
    fn password_disables_copy() {
        assert_eq!(copied(false).as_deref(), Some("secret"));
        assert_eq!(copied(true), None);
    }
}
