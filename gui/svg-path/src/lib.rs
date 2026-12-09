//! converts simple svg icons into blit path data at build time
//!
//! use it from a `build.rs` to turn `.svg` files into constants, so icons cost no decoder at
//! runtime and scale without raster blur:
//!
//! ```no_run
//! let svg = std::fs::read_to_string("icons/check.svg").unwrap();
//! let code = blit_svg_path::generate("CHECK", &svg).unwrap();
//! std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("check.rs"), code).unwrap();
//! ```
//!
//! the generated code, included with `include!`, defines `CHECK_VERBS: &[Verb]`,
//! `CHECK_POINTS: &[LogicalPoint]` and `CHECK_VIEW_BOX: [f32; 4]` (x, y, width, height). Points
//! are in view box units; map them to the target rectangle and paint with
//! `Path::new(CHECK_VERBS, &mapped_points)`.
//!
//! # Supported
//!
//! the `d` attribute of `<path>` elements with the commands `M L H V C S Q T Z`, absolute and
//! relative, implicit repeated coordinates (`M` repeats as `L`), and compact number forms
//! (`.5.5`, `1e-3`, `-1-1`). `S` and `T` reflect the previous control point like the spec says.
//!
//! # Not supported
//!
//! these return [`Error`] or are ignored as noted
//!
//! - arcs (`A`, `a`): convert them to curves in the source editor first
//! - shapes other than `<path>` (`<rect>`, `<circle>`, ...), `<use>`, `<g transform>`,
//!   `transform` attributes, styles, gradients, strokes: only the geometry of `<path d>` is read,
//!   everything else in the file is ignored
//! - fill rule attributes: the generated data carries geometry only; choose `FillRule` when painting

use std::fmt::Write;

/// one path drawing command in absolute coordinates
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    Move(f32, f32),
    Line(f32, f32),
    Quad([f32; 4]),
    Cubic([f32; 6]),
    Close,
}

/// why an icon could not be converted
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// a command letter this converter does not handle, such as an arc
    Unsupported(char),
    /// a number is malformed or a command has too few coordinates
    Syntax(usize),
    /// a drawing command appears before any `M`
    MissingMove,
    /// the document has no `<path d>` element
    NoPath,
    /// the root `<svg>` has neither a `viewBox` nor a `width` and `height`
    NoViewBox,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(command) => write!(f, "unsupported path command `{command}`"),
            Self::Syntax(at) => write!(f, "invalid path data at byte {at}"),
            Self::MissingMove => f.write_str("path data does not start with a move"),
            Self::NoPath => f.write_str("no <path d=\"...\"> element found"),
            Self::NoViewBox => f.write_str("the svg has no viewBox or size"),
        }
    }
}

impl std::error::Error for Error {}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn skip_separators(&mut self) {
        while self
            .data
            .get(self.at)
            .is_some_and(|&byte| byte.is_ascii_whitespace() || byte == b',')
        {
            self.at += 1;
        }
    }

    fn number(&mut self) -> Result<f32, Error> {
        self.skip_separators();
        let start = self.at;
        let digits = |reader: &mut Self| {
            let before = reader.at;
            while reader.data.get(reader.at).is_some_and(u8::is_ascii_digit) {
                reader.at += 1;
            }
            reader.at > before
        };
        if matches!(self.data.get(self.at), Some(b'-' | b'+')) {
            self.at += 1;
        }
        let mut any = digits(self);
        if self.data.get(self.at) == Some(&b'.') {
            self.at += 1;
            any |= digits(self);
        }
        if !any {
            return Err(Error::Syntax(start));
        }
        if matches!(self.data.get(self.at), Some(b'e' | b'E')) {
            let mark = self.at;
            self.at += 1;
            if matches!(self.data.get(self.at), Some(b'-' | b'+')) {
                self.at += 1;
            }
            if !digits(self) {
                self.at = mark;
            }
        }
        std::str::from_utf8(&self.data[start..self.at])
            .ok()
            .and_then(|text| text.parse::<f32>().ok())
            .filter(|value| value.is_finite())
            .ok_or(Error::Syntax(start))
    }

    fn numbers<const N: usize>(&mut self) -> Result<[f32; N], Error> {
        let mut out = [0.0; N];
        for value in &mut out {
            *value = self.number()?;
        }
        Ok(out)
    }
}

/// parses the `d` attribute of a path into absolute segments
pub fn parse(d: &str) -> Result<Vec<Segment>, Error> {
    let mut reader = Reader {
        data: d.as_bytes(),
        at: 0,
    };
    let mut out = Vec::new();
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let (mut start_x, mut start_y) = (0.0f32, 0.0f32);
    // last control point and whether it came from a cubic (`true`) or a quad, for S and T
    let mut control: Option<(f32, f32, bool)> = None;
    let mut command = None;
    loop {
        reader.skip_separators();
        let Some(&byte) = reader.data.get(reader.at) else {
            break;
        };
        let current = if byte.is_ascii_alphabetic() {
            reader.at += 1;
            byte as char
        } else {
            match command {
                // extra coordinate pairs after a move are lines
                Some('M') => 'L',
                Some('m') => 'l',
                Some('Z' | 'z') | None => return Err(Error::Syntax(reader.at)),
                Some(previous) => previous,
            }
        };
        command = Some(current);
        let relative = current.is_ascii_lowercase();
        let (ox, oy) = if relative { (x, y) } else { (0.0, 0.0) };
        if !matches!(current, 'M' | 'm') && out.is_empty() {
            return Err(Error::MissingMove);
        }
        let mut next_control = None;
        match current.to_ascii_uppercase() {
            'M' => {
                let [px, py] = reader.numbers()?;
                (x, y) = (ox + px, oy + py);
                (start_x, start_y) = (x, y);
                out.push(Segment::Move(x, y));
            }
            'L' => {
                let [px, py] = reader.numbers()?;
                (x, y) = (ox + px, oy + py);
                out.push(Segment::Line(x, y));
            }
            'H' => {
                x = ox + reader.number()?;
                out.push(Segment::Line(x, y));
            }
            'V' => {
                y = oy + reader.number()?;
                out.push(Segment::Line(x, y));
            }
            'C' => {
                let [c1x, c1y, c2x, c2y, px, py] = reader.numbers()?;
                let (c2x, c2y) = (ox + c2x, oy + c2y);
                out.push(Segment::Cubic([ox + c1x, oy + c1y, c2x, c2y, ox + px, oy + py]));
                (x, y) = (ox + px, oy + py);
                next_control = Some((c2x, c2y, true));
            }
            'S' => {
                let [c2x, c2y, px, py] = reader.numbers()?;
                let (c1x, c1y) = match control {
                    Some((cx, cy, true)) => (2.0 * x - cx, 2.0 * y - cy),
                    _ => (x, y),
                };
                let (c2x, c2y) = (ox + c2x, oy + c2y);
                out.push(Segment::Cubic([c1x, c1y, c2x, c2y, ox + px, oy + py]));
                (x, y) = (ox + px, oy + py);
                next_control = Some((c2x, c2y, true));
            }
            'Q' => {
                let [cx, cy, px, py] = reader.numbers()?;
                let (cx, cy) = (ox + cx, oy + cy);
                out.push(Segment::Quad([cx, cy, ox + px, oy + py]));
                (x, y) = (ox + px, oy + py);
                next_control = Some((cx, cy, false));
            }
            'T' => {
                let [px, py] = reader.numbers()?;
                let (cx, cy) = match control {
                    Some((cx, cy, false)) => (2.0 * x - cx, 2.0 * y - cy),
                    _ => (x, y),
                };
                out.push(Segment::Quad([cx, cy, ox + px, oy + py]));
                (x, y) = (ox + px, oy + py);
                next_control = Some((cx, cy, false));
            }
            'Z' => {
                out.push(Segment::Close);
                (x, y) = (start_x, start_y);
            }
            other => return Err(Error::Unsupported(other)),
        }
        control = next_control;
    }
    Ok(out)
}

/// returns the `d` attribute of every `<path>` element in an svg document
///
/// this is a scanner, not an xml parser: it handles quoted attributes in any order and ignores
/// comments, but not entities or CDATA
pub fn path_data(svg: &str) -> Vec<String> {
    let svg = strip_comments(svg);
    let mut out = Vec::new();
    let mut rest = svg.as_str();
    while let Some(open) = rest.find("<path") {
        rest = &rest[open + 5..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..end];
        if tag.starts_with(|c: char| c.is_ascii_whitespace())
            && let Some(value) = attribute(tag, "d")
        {
            out.push(value.to_owned());
        }
        rest = &rest[end..];
    }
    out
}

/// returns the view box of the root `<svg>` element, falling back to its `width` and `height`
pub fn view_box(svg: &str) -> Option<[f32; 4]> {
    let svg = strip_comments(svg);
    let start = svg.find("<svg")?;
    let tag = &svg[start..start + svg[start..].find('>')?];
    if let Some(value) = attribute(tag, "viewBox") {
        let numbers: Vec<f32> = value
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|part| !part.is_empty())
            .map(|part| part.parse())
            .collect::<Result<_, _>>()
            .ok()?;
        return <[f32; 4]>::try_from(numbers).ok();
    }
    let size = |name| attribute(tag, name)?.trim_end_matches("px").parse::<f32>().ok();
    Some([0.0, 0.0, size("width")?, size("height")?])
}

fn strip_comments(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        match rest[start..].find("-->") {
            Some(end) => rest = &rest[start + end + 3..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// makes a valid upper case Rust identifier out of an icon name
fn identifier(name: &str) -> String {
    let mut ident: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    if ident.is_empty() || ident.starts_with(|c: char| c.is_ascii_digit()) {
        ident.insert(0, '_');
    }
    ident
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    while let Some(at) = rest.find(name) {
        let before = rest[..at].chars().next_back();
        let after = rest[at + name.len()..].trim_start();
        rest = &rest[at + name.len()..];
        if before.is_some_and(|c| !c.is_ascii_whitespace()) {
            continue;
        }
        let Some(value) = after.strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start();
        let quote = value.chars().next().filter(|&c| c == '"' || c == '\'')?;
        let value = &value[1..];
        return Some(&value[..value.find(quote)?]);
    }
    None
}

/// converts every path of an svg document into Rust constants named after `name`
///
/// `name` is turned into an upper case identifier: other characters become `_` and a leading digit gets a `_` prefix
///
/// all `<path>` elements are merged into one verb and point list, in document order
pub fn generate(name: &str, svg: &str) -> Result<String, Error> {
    let paths = path_data(svg);
    if paths.is_empty() {
        return Err(Error::NoPath);
    }
    let mut verbs = Vec::new();
    let mut points = Vec::new();
    for d in &paths {
        for segment in parse(d)? {
            match segment {
                Segment::Move(x, y) => {
                    verbs.push("Move");
                    points.extend([x, y]);
                }
                Segment::Line(x, y) => {
                    verbs.push("Line");
                    points.extend([x, y]);
                }
                Segment::Quad(p) => {
                    verbs.push("Quad");
                    points.extend(p);
                }
                Segment::Cubic(p) => {
                    verbs.push("Cubic");
                    points.extend(p);
                }
                Segment::Close => verbs.push("Close"),
            }
        }
    }
    let [x, y, width, height] = view_box(svg).ok_or(Error::NoViewBox)?;
    let upper = identifier(name);
    let mut code = String::new();
    let _ = writeln!(code, "pub const {upper}_VERBS: &[::blit_gui::path::Verb] = &[");
    for verb in verbs {
        let _ = writeln!(code, "    ::blit_gui::path::Verb::{verb},");
    }
    code.push_str("];\n");
    let _ = writeln!(code, "pub const {upper}_POINTS: &[::blit::LogicalPoint] = &[");
    for pair in points.chunks_exact(2) {
        let _ = writeln!(code, "    ::blit::LogicalPoint::new({:?}, {:?}),", pair[0], pair[1]);
    }
    code.push_str("];\n");
    let _ = writeln!(
        code,
        "pub const {upper}_VIEW_BOX: [f32; 4] = [{x:?}, {y:?}, {width:?}, {height:?}];"
    );
    Ok(code)
}
