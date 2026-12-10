use blit::{LogicalRect, Paint, StrSource};
use blit_gui::{
    Context,
    color::Color,
    rectangle::{self, Rectangle},
    text::{self, FrameText, TextOptions, TextRequest, TextStyle},
};
pub use blit_widget::selectable::State as SelectableTextState;

blit::builder! {
    /// static text the user can select by dragging or double and triple clicking, and copy
    ///
    /// the selection lives in [`SelectableTextState`] and is cleared when the text loses focus
    pub struct SelectableText<'a> {
        new(state: &'a mut SelectableTextState, #[into] text: StrSource<'a>),
        style: TextStyle<'a> = TextStyle::new(),
        options: TextOptions = TextOptions::new(),
        selection_background: Color = Color::rgba(64, 128, 255, 128),
    }
}

impl SelectableText<'_> {
    pub fn build<C>(self, mut ui: blit::Ui<'_, C>)
    where
        C: Context + blit_widget::Context + blit_widget::Clipboard,
        C: Paint<rectangle::FrameRectangle> + Paint<text::FrameText>,
    {
        let Self {
            state,
            text,
            style,
            options,
            selection_background,
        } = self;
        let text = ui.scratch().str(text);
        let run = ui.context_mut().text().text_run(&text, style);
        blit_widget::selectable::drive(&mut ui, state, &text, |cx, area, position| {
            cx.text()
                .offset_at_position(area, &TextRequest::new(run).options(options), position)
        });
        let (start, end) = state.range();
        ui.measure(move |cx, constraints| {
            let max_width = (options.wrap != text::TextWrap::None && constraints.max.width.is_finite())
                .then_some(constraints.max.width);
            cx.text().measure(run, max_width, options)
        });
        ui.paint(move |cx, area| {
            let scratch = cx.scratch();
            let context = cx.context_mut();
            let request = TextRequest::new(run).options(options);
            if start != end {
                for rect in &*context.text().range_rects(area, &request, start..end, scratch) {
                    if let Some(selection) = LogicalRect::intersection(*rect, area) {
                        Rectangle::new()
                            .background(selection_background)
                            .paint(selection, context);
                    }
                }
            }
            let colors = context.store_mut().slice_from(&[style.color]);
            context.paint(area, &FrameText::new(run, colors).options(options));
        });
    }
}
