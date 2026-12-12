//! a [`TextSystem`] over the browser's canvas 2d text
//!
//! the browser measures and rasterizes, blit lays the words out. the unit of rasterization is a
//! word: [`GlyphKey::glyph`] is a word id and [`GlyphKey::size`] the physical size, so a word is
//! drawn once per size and every later frame composites its cached coverage
//!
//! the text scale (`TextSystem::set_text_scale`) multiplies sizes and absolute line heights when a run is registered
//!
//! limits: rich text spans only recolor, per-span font attributes and settings are ignored, text
//! does not shape across words, and overflow ellipsis clips
//!
//! carets and selections come from prefix measurements at the logical size while words rasterize at
//! the physical size, so at a fractional scale they can drift by about a pixel

use std::{
    borrow::Cow,
    cell::Cell,
    collections::HashMap,
    hash::{Hash, Hasher},
    ops::Range,
    rc::Rc,
};

use blit::{Fit, LogicalPoint, LogicalRect, LogicalSize, PhysicalPoint, Scratch, ScratchBuffer};
use blit_gui::text::{
    FontStyle, GlyphFormat, GlyphImage, GlyphKey, GlyphMetrics, HorizontalAlign, LineHeight, PositionedGlyph, Span,
    TextOptions, TextOverflow, TextRequest, TextRun, TextStyle, TextSystem, TextWrap, VerticalAlign,
};
use wasm_bindgen::prelude::*;

use crate::layout::{self, Kind, Layout, Metrics};

#[wasm_bindgen(module = "/src/text.js")]
extern "C" {
    fn text_width(font: &str, text: &str) -> f64;
    fn font_ascent(font: &str) -> f64;
    fn font_descent(font: &str) -> f64;
    fn text_raster(font: &str, text: &str) -> Vec<u8>;
}

const FALLBACK: &str = "system-ui, sans-serif";
/// distinct measured words kept before the cache starts over
const WIDTH_LIMIT: usize = 1 << 15;
/// interned words kept before unused ones are dropped
const WORD_LIMIT: usize = 1 << 13;

/// invalidates measured text when a font finishes loading, and knows which families are still hidden
#[derive(Clone, Default)]
pub struct Epoch {
    count: Rc<Cell<u32>>,
    /// bit `i` set: the family at index `i` is not loaded and must draw nothing yet
    hidden: Rc<Cell<u64>>,
}

impl Epoch {
    pub(crate) fn advance(&self) {
        self.count.set(self.count.get().wrapping_add(1));
    }

    fn get(&self) -> u32 {
        self.count.get()
    }

    /// draws nothing in the family at `index` until [`Epoch::reveal`], the browser's fallback font has
    /// no glyphs for an icon font's private use codepoints
    pub(crate) fn hide(&self, index: usize) {
        if index < 64 {
            self.hidden.set(self.hidden.get() | 1 << index);
        }
    }

    pub(crate) fn reveal(&self, index: usize) {
        if index < 64 {
            self.hidden.set(self.hidden.get() & !(1 << index));
        }
    }

    fn is_hidden(&self, index: usize) -> bool {
        index < 64 && self.hidden.get() & (1 << index) != 0
    }
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct Face {
    weight: u16,
    italic: bool,
    family: usize,
    epoch: u32,
}

struct Run {
    text: Rc<str>,
    size: f32,
    line_height: LineHeight,
    face: Face,
    spans: Vec<Range<usize>>,
    used: bool,
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct LayoutKey {
    run: u64,
    wrap: TextWrap,
    limit: Option<u32>,
    max_lines: Option<u16>,
}

struct Word {
    text: Rc<str>,
    frame: u64,
}

pub struct CanvasText {
    families: Vec<String>,
    epoch: Epoch,
    runs: HashMap<u64, Run>,
    layouts: HashMap<LayoutKey, Rc<Layout>>,
    faces: HashMap<u64, Face>,
    widths: HashMap<(Face, u32), HashMap<String, f32>>,
    metrics: HashMap<(Face, u32), (f32, f32, f32)>,
    word_ids: HashMap<Rc<str>, u32>,
    words: HashMap<u32, Word>,
    next_word: u32,
    frame: u64,
    text_scale: f32,
}

impl CanvasText {
    /// `families` back [`FontId`](blit_gui::text::FontId)s by index, anything else uses the system font
    pub fn new(families: Vec<String>, epoch: Epoch) -> Self {
        Self {
            families,
            epoch,
            runs: HashMap::new(),
            layouts: HashMap::new(),
            faces: HashMap::new(),
            widths: HashMap::new(),
            metrics: HashMap::new(),
            word_ids: HashMap::new(),
            words: HashMap::new(),
            next_word: 0,
            frame: 0,
            text_scale: 1.0,
        }
    }

    fn css(&self, face: Face, size: f32) -> String {
        let family = self.families.get(face.family).map_or_else(String::new, |family| {
            format!("\"{}\", ", family.replace(['"', '\\'], ""))
        });
        format!(
            "{}{} {size}px {family}{FALLBACK}",
            if face.italic { "italic " } else { "" },
            face.weight
        )
    }

    fn face_key(face: Face) -> u64 {
        let mut hasher = std::hash::DefaultHasher::new();
        face.hash(&mut hasher);
        hasher.finish()
    }

    fn vertical_metrics(&mut self, face: Face, size: f32, line_height: LineHeight) -> Metrics {
        let key = (face, size.to_bits());
        let (ascent, descent, space) = match self.metrics.get(&key) {
            Some(metrics) => *metrics,
            None => {
                let css = self.css(face, size);
                let metrics = (
                    font_ascent(&css) as f32,
                    font_descent(&css) as f32,
                    text_width(&css, " ") as f32,
                );
                self.metrics.insert(key, metrics);
                metrics
            }
        };
        let natural = ascent + descent;
        Metrics {
            ascent,
            descent,
            space,
            line_height: match line_height {
                LineHeight::Metrics(multiple) => natural * multiple,
                LineHeight::Absolute(height) => height,
            },
        }
    }

    fn layout(
        &mut self,
        run: TextRun,
        wrap: TextWrap,
        max_width: Option<f32>,
        max_lines: Option<u16>,
    ) -> Option<Rc<Layout>> {
        let limit = (wrap != TextWrap::None)
            .then_some(max_width)
            .flatten()
            .filter(|width| width.is_finite());
        let key = LayoutKey {
            run: run.0,
            wrap,
            limit: limit.map(f32::to_bits),
            max_lines,
        };
        if let Some(layout) = self.layouts.get(&key) {
            #[cfg(feature = "frame-stats")]
            blit::stats::add_text(blit::stats::TEXT_HIT, 0);
            return Some(layout.clone());
        }
        #[cfg(feature = "frame-stats")]
        blit::stats::add_text(blit::stats::TEXT_MISS, 0);
        let source = self.runs.get_mut(&run.0)?;
        source.used = true;
        let (text, size, face, line_height) = (source.text.clone(), source.size, source.face, source.line_height);
        let metrics = self.vertical_metrics(face, size, line_height);
        let css = self.css(face, size);
        let table = self.widths.entry((face, size.to_bits())).or_default();
        let layout = Rc::new(layout::build(&text, wrap, limit, max_lines, metrics, &mut |word| {
            if let Some(width) = table.get(word) {
                return *width;
            }
            let width = text_width(&css, word) as f32;
            table.insert(word.to_owned(), width);
            width
        }));
        self.layouts.insert(key, layout.clone());
        Some(layout)
    }

    /// the width of `text` in a face and size, measured once
    fn width(&mut self, face: Face, size: f32, text: &str) -> f32 {
        let key = (face, size.to_bits());
        if let Some(width) = self.widths.get(&key).and_then(|table| table.get(text)) {
            return *width;
        }
        let width = text_width(&self.css(face, size), text) as f32;
        self.widths.entry(key).or_default().insert(text.to_owned(), width);
        width
    }

    fn intern(&mut self, word: &str) -> u32 {
        let id = match self.word_ids.get(word) {
            Some(id) => *id,
            None => {
                let id = self.next_word;
                self.next_word = self.next_word.wrapping_add(1);
                let text: Rc<str> = word.into();
                self.word_ids.insert(text.clone(), id);
                self.words.insert(
                    id,
                    Word {
                        text,
                        frame: self.frame,
                    },
                );
                id
            }
        };
        if let Some(word) = self.words.get_mut(&id) {
            word.frame = self.frame;
        }
        id
    }
}

fn align_x(align: HorizontalAlign, area: f32, line: f32) -> f32 {
    match align {
        HorizontalAlign::Left => 0.0,
        HorizontalAlign::Center => (area - line) * 0.5,
        HorizontalAlign::Right => area - line,
    }
}

fn align_y(align: VerticalAlign, area: f32, content: f32) -> f32 {
    match align {
        VerticalAlign::Top => 0.0,
        VerticalAlign::Center => (area - content) * 0.5,
        VerticalAlign::Bottom => area - content,
    }
}

fn wrap_width(request: &TextRequest, area: &LogicalRect) -> Option<f32> {
    (request.options.wrap != TextWrap::None).then_some(area.width.max(0.0))
}

impl TextSystem for CanvasText {
    fn rich_text(&mut self, text: &str, spans: &[Span<'_>], style: TextStyle) -> TextRun {
        if !style.size.is_finite() || style.size <= 0.0 {
            return TextRun(0);
        }
        // the scale is part of the run, so a change never serves a layout measured at the old size
        let size = style.size * self.text_scale;
        let line_height = match style.line_height {
            LineHeight::Absolute(height) => LineHeight::Absolute(height * self.text_scale),
            relative => relative,
        };
        let face = Face {
            weight: style.weight,
            italic: style.style != FontStyle::Normal,
            family: usize::from(style.font.0),
            epoch: self.epoch.get(),
        };
        if self.faces.values().any(|known| known.epoch != face.epoch) {
            self.faces.clear();
            self.widths.clear();
            self.metrics.clear();
            self.layouts.clear();
        }
        self.faces.insert(Self::face_key(face), face);
        let mut hasher = std::hash::DefaultHasher::new();
        (text, size.to_bits(), Self::face_key(face)).hash(&mut hasher);
        match line_height {
            LineHeight::Metrics(value) => (0u8, value.to_bits()).hash(&mut hasher),
            LineHeight::Absolute(value) => (1u8, value.to_bits()).hash(&mut hasher),
        }
        for span in spans {
            (span.range.start, span.range.end).hash(&mut hasher);
        }
        // zero is the invalid run
        let id = hasher.finish().max(1);
        let hidden = self.epoch.is_hidden(face.family);
        self.runs
            .entry(id)
            .and_modify(|run| run.used = true)
            .or_insert_with(|| Run {
                // an em space per character keeps the advance of an icon and draws nothing
                text: if hidden && spans.is_empty() {
                    text.chars().map(|_| '\u{2003}').collect::<String>().into()
                } else {
                    text.into()
                },
                size,
                line_height,
                face,
                spans: spans.iter().map(|span| span.range.clone()).collect(),
                used: true,
            });
        TextRun(id)
    }

    fn measure(&mut self, text: TextRun, max_width: Option<f32>, options: TextOptions) -> Fit<LogicalSize> {
        let Some(layout) = self.layout(text, options.wrap, max_width, options.max_lines) else {
            return Fit::exact(LogicalSize::default());
        };
        let min = if options.wrap == TextWrap::None || options.overflow == TextOverflow::Ellipsis {
            layout.width
        } else {
            layout.min_width.min(layout.width)
        };
        Fit::new(
            LogicalSize::new(min, layout.height()),
            LogicalSize::new(layout.width, layout.height()),
        )
    }

    fn offset_at_position(&mut self, area: LogicalRect, request: &TextRequest, position: LogicalPoint) -> usize {
        let options = request.options;
        let Some(layout) = self.layout(
            request.text,
            options.wrap,
            wrap_width(request, &area),
            options.max_lines,
        ) else {
            return 0;
        };
        let top = align_y(options.vertical_align, area.height, layout.height());
        let row = (position.y - area.y + request.offset.y - top) / layout.metrics.line_height;
        let line = (row.floor().max(0.0) as usize).min(layout.lines.len() - 1);
        let x = position.x - area.x + request.offset.x
            - align_x(options.horizontal_align, area.width, layout.lines[line].width);
        let Some(run) = self.runs.get(&request.text.0) else {
            return 0;
        };
        let (text, face, size) = (run.text.clone(), run.face, run.size);
        layout.offset_at(line, &text, x, &mut |word| self.width(face, size, word))
    }

    fn caret_rect(&mut self, area: LogicalRect, request: &TextRequest, offset: usize, upstream: bool) -> LogicalRect {
        let options = request.options;
        let Some(layout) = self.layout(
            request.text,
            options.wrap,
            wrap_width(request, &area),
            options.max_lines,
        ) else {
            return LogicalRect::new(area.x - request.offset.x, area.y - request.offset.y, 0.0, 0.0);
        };
        let top = align_y(options.vertical_align, area.height, layout.height());
        let Some(run) = self.runs.get(&request.text.0) else {
            return LogicalRect::new(area.x - request.offset.x, area.y - request.offset.y, 0.0, 0.0);
        };
        let (text, face, size) = (run.text.clone(), run.face, run.size);
        let offset = offset.min(text.len());
        let line = layout.line_of(offset, upstream);
        let x = layout.x_at(line, &text, offset, &mut |word| self.width(face, size, word))
            + align_x(options.horizontal_align, area.width, layout.lines[line].width);
        LogicalRect::new(
            area.x + x - request.offset.x,
            area.y + line as f32 * layout.metrics.line_height + top - request.offset.y,
            0.0,
            layout.metrics.line_height,
        )
    }

    fn range_rects<'a>(
        &mut self,
        area: LogicalRect,
        request: &TextRequest,
        range: Range<usize>,
        scratch: &'a ScratchBuffer,
    ) -> Scratch<'a, LogicalRect> {
        let options = request.options;
        let Some(layout) = self.layout(
            request.text,
            options.wrap,
            wrap_width(request, &area),
            options.max_lines,
        ) else {
            return scratch.alloc(0);
        };
        let top = align_y(options.vertical_align, area.height, layout.height());
        let Some(run) = self.runs.get(&request.text.0) else {
            return scratch.alloc(0);
        };
        let (text, face, size) = (run.text.clone(), run.face, run.size);
        let mut measure = |word: &str| self.width(face, size, word);
        let mut rects = scratch.alloc(layout.lines.len());
        for (index, line) in layout.lines.iter().enumerate() {
            let (start, end) = (range.start.max(line.start), range.end.min(line.end));
            if start >= end {
                continue;
            }
            let x0 = layout.x_at(index, &text, start, &mut measure);
            let x1 = layout.x_at(index, &text, end, &mut measure);
            let shift = align_x(options.horizontal_align, area.width, line.width) - request.offset.x;
            if x1 > x0 {
                rects.push(LogicalRect::new(
                    area.x + x0 + shift,
                    area.y + index as f32 * layout.metrics.line_height + top - request.offset.y,
                    x1 - x0,
                    layout.metrics.line_height,
                ));
            }
        }
        rects
    }

    fn resolve<'a>(
        &mut self,
        area: LogicalRect,
        request: &TextRequest,
        scale: f32,
        scratch: &'a ScratchBuffer,
    ) -> Scratch<'a, PositionedGlyph> {
        let options = request.options;
        let Some(layout) = self.layout(
            request.text,
            options.wrap,
            wrap_width(request, &area),
            options.max_lines,
        ) else {
            return scratch.alloc(0);
        };
        let Some(run) = self.runs.get(&request.text.0) else {
            return scratch.alloc(0);
        };
        let (text, face, physical, spans) = (
            run.text.clone(),
            run.face,
            (run.size * scale).to_bits(),
            run.spans.clone(),
        );
        let font = Self::face_key(face);
        let top = area.y - request.offset.y + align_y(options.vertical_align, area.height.max(0.0), layout.height());
        let mut glyphs = scratch.alloc(layout.lines.iter().map(|line| line.items.len()).sum());
        for (index, line) in layout.lines.iter().enumerate() {
            let left = area.x - request.offset.x + align_x(options.horizontal_align, area.width.max(0.0), line.width);
            let baseline = top + index as f32 * layout.metrics.line_height + layout.metrics.baseline();
            for item in line.items.iter().filter(|item| item.kind == Kind::Word) {
                let glyph = self.intern(&text[item.start..item.end]);
                glyphs.push(PositionedGlyph {
                    key: GlyphKey {
                        font,
                        size: physical,
                        glyph,
                        phase: 0,
                    },
                    origin: PhysicalPoint::new(
                        ((left + item.x) * scale).round() as i32,
                        (baseline * scale).round() as i32,
                    ),
                    span: spans.iter().position(|span| span.contains(&item.start)).unwrap_or(0) as u32,
                });
            }
        }
        glyphs
    }

    fn rasterize(&mut self, key: GlyphKey) -> GlyphImage {
        let (Some(word), Some(face)) = (self.words.get(&key.glyph), self.faces.get(&key.font)) else {
            return GlyphImage::default();
        };
        let data = text_raster(&self.css(*face, f32::from_bits(key.size)), &word.text);
        let read = |index: usize| u16::from_le_bytes([data[index], data[index + 1]]);
        let (width, height) = (read(0), read(2));
        if width == 0 || height == 0 {
            return GlyphImage::default();
        }
        GlyphImage {
            metrics: GlyphMetrics {
                width,
                height,
                left: read(4) as i16,
                top: read(6) as i16,
            },
            format: GlyphFormat::Alpha8,
            pixels: Cow::Owned(data[8..].to_vec()),
        }
    }

    fn finish_frame(&mut self) {
        self.frame += 1;
        self.runs.retain(|_, run| std::mem::take(&mut run.used));
        let runs = &self.runs;
        self.layouts.retain(|key, _| runs.contains_key(&key.run));
        if self.widths.values().map(HashMap::len).sum::<usize>() > WIDTH_LIMIT {
            self.widths.clear();
        }
        if self.words.len() > WORD_LIMIT {
            let frame = self.frame;
            // rasterize runs in the frame that resolved the word, so older words are unreachable
            self.words.retain(|_, word| word.frame + 1 >= frame);
            let words = &self.words;
            self.word_ids.retain(|_, id| words.contains_key(id));
        }
    }

    fn set_text_scale(&mut self, scale: f32) {
        if scale.is_finite() && scale > 0.0 {
            self.text_scale = scale;
        }
    }

    fn text_scale(&self) -> f32 {
        self.text_scale
    }
}
