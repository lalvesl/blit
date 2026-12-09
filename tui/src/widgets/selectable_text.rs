use blit::{Paint, StrSource, Ui};
pub use blit_widget::selectable::State as SelectableTextState;

use crate::{
    TuiContext,
    cell::{Cell, CellStyle},
    color::Color,
    text::{FrameText, TextAttributes, TextOptions, TextRequest, TextWrap},
};

blit::builder! {
    /// static text the user can select by dragging or double and triple clicking, and copy
    ///
    /// the selection lives in [`SelectableTextState`] and is cleared when the text loses focus
    pub struct SelectableText<'a> {
        new(state: &'a mut SelectableTextState, #[into] text: StrSource<'a>),
        color: Color = Color::Reset,
        attributes: TextAttributes = TextAttributes::NONE,
        selection_background: Color = Color::BLUE,
        options: TextOptions = TextOptions::new(),
    }
}

impl SelectableText<'_> {
    pub fn build<C>(self, mut ui: Ui<'_, C>)
    where
        C: blit_widget::Context<Scalar = i32>
            + blit_widget::Clipboard
            + blit::HasFrameStore
            + Paint<FrameText>
            + AsMut<TuiContext>,
    {
        let Self {
            state,
            text,
            color,
            attributes,
            selection_background,
            options,
        } = self;
        let text = ui.scratch().str(text);
        let run = ui.context_mut().as_mut().renderer.text_run(&text);
        blit_widget::selectable::drive(&mut ui, state, &text, |cx, area, position| {
            let request = TextRequest::new(run).options(options);
            cx.as_mut().renderer.offset_at_position(area, &request, position)
        });
        let (start, end) = state.range();
        ui.measure(move |cx, constraints| {
            let max_width =
                (options.wrap != TextWrap::None && constraints.max.width != i32::MAX).then_some(constraints.max.width);
            cx.as_mut().renderer.measure(run, max_width, options)
        });
        ui.paint(move |cx, area| {
            let scratch = cx.scratch();
            let renderer = &mut cx.context_mut().as_mut().renderer;
            if start != end {
                let request = TextRequest::new(run).options(options);
                for rect in &*renderer.range_rects(area, &request, start..end, scratch) {
                    if let Some(selection) = rect.intersection(area) {
                        renderer
                            .cells(selection)
                            .clear(Cell::default().style(CellStyle::new().background(selection_background)));
                    }
                }
            }
            let text = FrameText::new(run).color(color).attributes(attributes).options(options);
            cx.context_mut().paint(area, &text);
        });
    }
}

#[cfg(test)]
mod tests {
    use core::time::Duration;

    use blit::{
        FrameInfo, Point, Size, Tree,
        input::{Input, Key, KeyInput, Modifiers, MouseButton},
    };

    use super::*;
    use crate::{RendererConfig, TuiRenderer};

    #[test]
    fn copy_sends_the_selection_to_the_clipboard() {
        let mut context = TuiContext::new(TuiRenderer::new(RendererConfig::new().columns(8).rows(1)));
        let mut tree = Tree::default();
        let mut state = SelectableTextState::default();
        let mut control = |character| {
            let mut key = KeyInput::new(Key::Character(character));
            key.modifiers = Modifiers::CONTROL;
            Input::Key(key)
        };
        let down = Input::MouseDown {
            position: Point::new(0, 0),
            button: MouseButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let mut copied = Vec::new();
        for input in [Input::None, Input::None, down, control('a'), control('c')] {
            tree.build(
                &mut context,
                FrameInfo::new(Size::new(8, 1)),
                Duration::ZERO,
                input,
                |ui: blit::Ui<'_, TuiContext>| SelectableText::new(&mut state, "copy me").build(ui),
            );
            tree.layout(&mut context);
            copied.push(context.pending_copy.take());
        }
        assert_eq!(copied.last(), Some(&Some("copy me".to_string())));
        assert!(copied[..4].iter().all(Option::is_none));
    }
}
