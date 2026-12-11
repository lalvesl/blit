//! line layout over an abstract width measure, so it runs and tests without a browser

use blit_gui::text::TextWrap;

/// measures a string in the layout's font
pub type Measure<'a> = &'a mut dyn FnMut(&str) -> f32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub ascent: f32,
    pub descent: f32,
    /// the width of one space
    pub space: f32,
    pub line_height: f32,
}

impl Metrics {
    fn natural(&self) -> f32 {
        self.ascent + self.descent
    }

    pub fn baseline(&self) -> f32 {
        (self.line_height - self.natural()) * 0.5 + self.ascent
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Word,
    Space,
    Newline,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item {
    pub start: usize,
    pub end: usize,
    pub x: f32,
    pub width: f32,
    pub kind: Kind,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    /// the byte range of the line, a hanging space or newline included
    pub start: usize,
    pub end: usize,
    /// ends in a newline rather than a soft wrap
    pub hard: bool,
    /// the width up to the last word
    pub width: f32,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub lines: Vec<Line>,
    pub metrics: Metrics,
    pub width: f32,
    /// the widest unbreakable run
    pub min_width: f32,
}

impl Layout {
    pub fn height(&self) -> f32 {
        self.lines.len() as f32 * self.metrics.line_height
    }
}

fn space_units(text: &str) -> f32 {
    text.chars()
        .map(|character| if character == '\t' { 4.0 } else { 1.0 })
        .sum()
}

/// breaks `text` into lines of at most `limit` where a word or, for character wrap, a character allows it
pub fn build(
    text: &str,
    wrap: TextWrap,
    limit: Option<f32>,
    max_lines: Option<u16>,
    metrics: Metrics,
    measure: Measure,
) -> Layout {
    let limit = (wrap != TextWrap::None)
        .then_some(limit)
        .flatten()
        .filter(|limit| limit.is_finite());
    let mut lines = vec![Line::default()];
    let (mut x, mut has_word, mut min_width) = (0.0f32, false, 0.0f32);
    let mut tokens = Vec::new();
    let mut start = None;
    let flush = |tokens: &mut Vec<(usize, usize, Kind)>, start: &mut Option<usize>, end: usize| {
        let Some(from) = start.take() else { return };
        if wrap == TextWrap::Character {
            for (offset, character) in text[from..end].char_indices() {
                tokens.push((from + offset, from + offset + character.len_utf8(), Kind::Word));
            }
        } else {
            tokens.push((from, end, Kind::Word));
        }
    };
    let mut space_start = None;
    for (index, character) in text.char_indices() {
        if character == '\n' {
            flush(&mut tokens, &mut start, index);
            if let Some(from) = space_start.take() {
                tokens.push((from, index, Kind::Space));
            }
            tokens.push((index, index + 1, Kind::Newline));
        } else if character.is_whitespace() {
            flush(&mut tokens, &mut start, index);
            space_start.get_or_insert(index);
        } else {
            if let Some(from) = space_start.take() {
                tokens.push((from, index, Kind::Space));
            }
            start.get_or_insert(index);
        }
    }
    flush(&mut tokens, &mut start, text.len());
    if let Some(from) = space_start {
        tokens.push((from, text.len(), Kind::Space));
    }
    for (token_start, token_end, kind) in tokens {
        let width = match kind {
            Kind::Word => measure(&text[token_start..token_end]),
            Kind::Space => space_units(&text[token_start..token_end]) * metrics.space,
            Kind::Newline => 0.0,
        };
        if kind == Kind::Word {
            min_width = min_width.max(width);
            if has_word && limit.is_some_and(|limit| x + width > limit) {
                lines.push(Line {
                    start: token_start,
                    ..Line::default()
                });
                (x, has_word) = (0.0, false);
            }
        }
        let line = lines.last_mut().expect("a layout has a line");
        line.items.push(Item {
            start: token_start,
            end: token_end,
            x,
            width,
            kind,
        });
        line.end = token_end;
        x += width;
        match kind {
            Kind::Word => {
                line.width = x;
                has_word = true;
            }
            Kind::Space => {}
            Kind::Newline => {
                line.hard = true;
                lines.push(Line {
                    start: token_end,
                    end: token_end,
                    ..Line::default()
                });
                (x, has_word) = (0.0, false);
            }
        }
    }
    if let Some(max) = max_lines {
        lines.truncate(usize::from(max).max(1));
    }
    let width = lines.iter().fold(0.0f32, |width, line| width.max(line.width));
    Layout {
        lines,
        metrics,
        width,
        min_width,
    }
}

impl Layout {
    /// the line holding `offset`, with an offset at a soft wrap on the line it ends when `upstream`
    pub fn line_of(&self, offset: usize, upstream: bool) -> usize {
        let last = self.lines.len() - 1;
        for (index, line) in self.lines.iter().enumerate() {
            if offset < line.end || (offset == line.end && (index == last || (!line.hard && upstream))) {
                return index;
            }
        }
        last
    }

    /// the distance from the line's start to `offset`
    pub fn x_at(&self, line: usize, text: &str, offset: usize, measure: Measure) -> f32 {
        let mut end = 0.0;
        for item in &self.lines[line].items {
            if offset <= item.start {
                return item.x;
            }
            if offset < item.end {
                let prefix = &text[item.start..offset];
                return item.x
                    + match item.kind {
                        Kind::Word => measure(prefix),
                        Kind::Space => space_units(prefix) * self.metrics.space,
                        Kind::Newline => 0.0,
                    };
            }
            end = item.x + item.width;
        }
        end
    }

    /// the offset on `line` nearest to `x`, never past the line's visible end
    pub fn offset_at(&self, line: usize, text: &str, x: f32, measure: Measure) -> usize {
        let last = line + 1 == self.lines.len();
        let line = &self.lines[line];
        let visible_end = if last {
            text.len()
        } else if line.hard {
            line.end - 1
        } else {
            line.items
                .iter()
                .rev()
                .find(|item| item.kind == Kind::Word)
                .map_or(line.start, |item| item.end)
        };
        for item in &line.items {
            if x >= item.x + item.width || item.kind == Kind::Newline {
                continue;
            }
            if x <= item.x {
                return item.start;
            }
            let slice = &text[item.start..item.end];
            let boundaries: Vec<usize> = slice
                .char_indices()
                .map(|(index, _)| index)
                .chain([slice.len()])
                .collect();
            let mut position = |index: usize| match item.kind {
                Kind::Word => measure(&slice[..boundaries[index]]),
                _ => space_units(&slice[..boundaries[index]]) * self.metrics.space,
            };
            let (mut low, mut high) = (0, boundaries.len() - 1);
            while high - low > 1 {
                let middle = (low + high) / 2;
                if item.x + position(middle) <= x {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            let nearer = if x - (item.x + position(low)) < item.x + position(high) - x {
                low
            } else {
                high
            };
            return (item.start + boundaries[nearer]).min(visible_end);
        }
        visible_end
    }
}

#[cfg(test)]
mod test {
    use super::*;

    const METRICS: Metrics = Metrics {
        ascent: 8.0,
        descent: 2.0,
        space: 5.0,
        line_height: 12.0,
    };

    /// every character is 10 wide
    fn mono(text: &str) -> f32 {
        text.chars().count() as f32 * 10.0
    }

    fn layout(text: &str, wrap: TextWrap, limit: Option<f32>) -> Layout {
        build(text, wrap, limit, None, METRICS, &mut mono)
    }

    fn ranges(layout: &Layout) -> Vec<(usize, usize)> {
        layout.lines.iter().map(|line| (line.start, line.end)).collect()
    }

    #[test]
    fn empty_text_has_one_line() {
        let layout = layout("", TextWrap::None, None);
        assert_eq!(layout.lines.len(), 1);
        assert_eq!(layout.height(), 12.0);
        assert_eq!(layout.width, 0.0);
    }

    #[test]
    fn unwrapped_text_keeps_every_space() {
        let layout = layout("ab  cd", TextWrap::None, None);
        assert_eq!(layout.lines.len(), 1);
        assert_eq!(layout.width, 20.0 + 10.0 + 20.0);
        let mut measure = mono;
        assert_eq!(layout.x_at(0, "ab  cd", 4, &mut measure), 20.0 + 10.0);
        assert_eq!(layout.x_at(0, "ab  cd", 3, &mut measure), 20.0 + 5.0);
    }

    #[test]
    fn trailing_space_moves_the_caret_but_not_the_width() {
        let layout = layout("ab ", TextWrap::None, None);
        assert_eq!(layout.width, 20.0);
        assert_eq!(layout.x_at(0, "ab ", 3, &mut mono), 25.0);
    }

    #[test]
    fn newline_breaks_lines() {
        let layout = layout("ab\ncd\n", TextWrap::None, None);
        assert_eq!(ranges(&layout), [(0, 3), (3, 6), (6, 6)]);
        assert!(layout.lines[0].hard && layout.lines[1].hard && !layout.lines[2].hard);
        assert_eq!(layout.line_of(2, false), 0);
        assert_eq!(layout.line_of(3, false), 1);
        assert_eq!(layout.line_of(6, false), 2);
    }

    #[test]
    fn words_wrap_at_the_limit() {
        let layout = layout("aaa bbb ccc", TextWrap::Word, Some(60.0));
        assert_eq!(ranges(&layout), [(0, 4), (4, 8), (8, 11)]);
        assert_eq!(layout.min_width, 30.0);
        assert_eq!(layout.width, 30.0);
    }

    #[test]
    fn long_words_overflow_on_their_own_line() {
        let layout = layout("a bbbbbb c", TextWrap::Word, Some(30.0));
        assert_eq!(layout.lines.len(), 3);
        assert_eq!(layout.lines[1].width, 60.0);
    }

    #[test]
    fn character_wrap_breaks_inside_words() {
        let layout = layout("abcdef", TextWrap::Character, Some(30.0));
        assert_eq!(ranges(&layout), [(0, 3), (3, 6)]);
        assert_eq!(layout.min_width, 10.0);
    }

    #[test]
    fn max_lines_truncates() {
        let layout = build("a b c d", TextWrap::Word, Some(10.0), Some(2), METRICS, &mut mono);
        assert_eq!(layout.lines.len(), 2);
    }

    #[test]
    fn soft_wrap_offset_follows_upstream() {
        let layout = layout("aaa bbb", TextWrap::Word, Some(40.0));
        assert_eq!(ranges(&layout), [(0, 4), (4, 7)]);
        assert_eq!(layout.line_of(4, false), 1);
        assert_eq!(layout.line_of(4, true), 0);
        assert_eq!(layout.line_of(7, false), 1);
    }

    #[test]
    fn offset_at_snaps_to_the_nearest_boundary() {
        let text = "ab cd";
        let layout = layout(text, TextWrap::None, None);
        let at = |x| layout.offset_at(0, text, x, &mut mono);
        assert_eq!(at(-5.0), 0);
        assert_eq!(at(4.0), 0);
        assert_eq!(at(6.0), 1);
        assert_eq!(at(21.0), 2);
        assert_eq!(at(27.0), 3);
        assert_eq!(at(38.0), 4);
        assert_eq!(at(1000.0), 5);
    }

    #[test]
    fn offset_at_stops_before_a_newline_and_a_soft_wrap() {
        let text = "ab\ncd";
        let hard = layout(text, TextWrap::None, None);
        assert_eq!(hard.offset_at(0, text, 500.0, &mut mono), 2);
        let text = "aa bb";
        let soft = layout(text, TextWrap::Word, Some(30.0));
        assert_eq!(soft.offset_at(0, text, 500.0, &mut mono), 2);
        assert_eq!(soft.offset_at(1, text, 500.0, &mut mono), 5);
    }

    #[test]
    fn multibyte_text_stays_on_char_boundaries() {
        let text = "héllo wörld";
        let layout = layout(text, TextWrap::Word, Some(60.0));
        for line in 0..layout.lines.len() {
            for x in [0.0, 13.0, 27.0, 55.0, 90.0] {
                assert!(text.is_char_boundary(layout.offset_at(line, text, x, &mut mono)));
            }
        }
    }

    /// a password is drawn as bullets, so the caret after N graphemes is N bullets wide and a hit lands between bullets
    #[test]
    fn bullets_place_the_caret_one_per_grapheme() {
        const BULLET: char = '\u{2022}';
        let bullets = |text: &str| text.chars().count() as f32 * 4.5;
        for count in [0usize, 1, 3, 8] {
            let text: String = std::iter::repeat_n(BULLET, count).collect();
            let layout = build(&text, TextWrap::None, None, None, METRICS, &mut |word| bullets(word));
            for n in 0..=count {
                let offset = n * BULLET.len_utf8();
                assert_eq!(layout.x_at(0, &text, offset, &mut |word| bullets(word)), n as f32 * 4.5);
                // a hit anywhere within half a bullet of the boundary resolves to that boundary
                let x = n as f32 * 4.5 + 1.0;
                let hit = layout.offset_at(0, &text, x, &mut |word| bullets(word));
                assert_eq!(hit, offset, "{count} bullets, hit at {x}");
            }
        }
    }
}
