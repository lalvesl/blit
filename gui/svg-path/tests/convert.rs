use blit_svg_path::{Error, Segment, generate, parse, path_data, view_box};

const CHECK: &str = r#"<?xml version="1.0"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24">
  <path id="a" d="M5 12.5l4.5 4.5L19 7.5" fill="none"/>
  <path d="M3,3 h4 v4 H3 z m10 10 c1 0 2 1 2 2s1 2 2 2q1-1 2 0t2 0Z"/>
</svg>"#;

#[test]
fn absolute_and_relative_commands() {
    assert_eq!(
        parse("M10 10 L20 10 l0 10 H5 h-1 V0 v3 Z").unwrap(),
        [
            Segment::Move(10.0, 10.0),
            Segment::Line(20.0, 10.0),
            Segment::Line(20.0, 20.0),
            Segment::Line(5.0, 20.0),
            Segment::Line(4.0, 20.0),
            Segment::Line(4.0, 0.0),
            Segment::Line(4.0, 3.0),
            Segment::Close,
        ]
    );
}

#[test]
fn implicit_lines_and_compact_numbers() {
    assert_eq!(
        parse("m1-1 2 2.5.5-1e1").unwrap(),
        [
            Segment::Move(1.0, -1.0),
            Segment::Line(3.0, 1.5),
            Segment::Line(3.5, -8.5),
        ]
    );
}

#[test]
fn smooth_curves_reflect_the_previous_control_point() {
    let segments = parse("M0 0 C1 1 2 1 3 0 S5 -1 6 0 Q7 1 8 0 T10 0").unwrap();
    assert_eq!(segments[2], Segment::Cubic([4.0, -1.0, 5.0, -1.0, 6.0, 0.0]));
    assert_eq!(segments[4], Segment::Quad([9.0, -1.0, 10.0, 0.0]));
    assert_eq!(
        parse("M0 0 S1 1 2 0").unwrap()[1],
        Segment::Cubic([0.0, 0.0, 1.0, 1.0, 2.0, 0.0])
    );
}

#[test]
fn close_returns_to_the_subpath_start() {
    let segments = parse("M2 3 l1 1 z l1 1").unwrap();
    assert_eq!(segments[3], Segment::Line(3.0, 4.0));
}

#[test]
fn rejects_unsupported_and_broken_data() {
    assert_eq!(parse("M0 0 A5 5 0 0 1 10 10"), Err(Error::Unsupported('A')));
    assert_eq!(parse("L1 1"), Err(Error::MissingMove));
    assert!(matches!(parse("M1"), Err(Error::Syntax(_))));
    assert!(matches!(parse("M0 0 z 5"), Err(Error::Syntax(_))));
    assert_eq!(generate("x", "<svg></svg>"), Err(Error::NoPath));
}

#[test]
fn reads_paths_and_view_box_from_a_document() {
    assert_eq!(path_data(CHECK).len(), 2);
    assert_eq!(path_data("<pathology d=\"M0 0\"/>"), Vec::<String>::new());
    assert_eq!(view_box(CHECK), Some([0.0, 0.0, 24.0, 24.0]));
    assert_eq!(
        view_box("<svg width=\"16px\" height=\"8\"></svg>"),
        Some([0.0, 0.0, 16.0, 8.0])
    );
}

#[test]
fn generates_constants() {
    let code = generate("check", CHECK).unwrap();
    assert!(code.contains("pub const CHECK_VERBS: &[::blit_gui::path::Verb]"));
    assert!(code.contains("::blit_gui::path::Verb::Cubic,"));
    assert!(code.contains("::blit::LogicalPoint::new(5.0, 12.5),"));
    assert!(code.contains("pub const CHECK_VIEW_BOX: [f32; 4] = [0.0, 0.0, 24.0, 24.0];"));
    let verbs: Vec<usize> = code
        .lines()
        .filter_map(|line| line.trim().strip_prefix("::blit_gui::path::Verb::"))
        .map(|verb| match verb.trim_end_matches(',') {
            "Move" | "Line" => 1,
            "Quad" => 2,
            "Cubic" => 3,
            "Close" => 0,
            other => panic!("{other}"),
        })
        .collect();
    let points = code.matches("LogicalPoint::new").count();
    assert_eq!(verbs.iter().sum::<usize>(), points);
    assert_eq!(verbs.len(), 14);
}

#[test]
fn names_become_identifiers() {
    let code = generate("arrow-left", CHECK).unwrap();
    assert!(code.contains("pub const ARROW_LEFT_VERBS"));
    assert!(generate("2x", CHECK).unwrap().contains("pub const _2X_POINTS"));
}

#[test]
fn comments_viewbox_and_numbers() {
    let svg = "<svg viewBox=\"0 0 8 8\"><!-- <path d=\"M0 0\"/> --><path d=\"M1 1h2\"/></svg>";
    assert_eq!(path_data(svg), ["M1 1h2"]);
    assert_eq!(generate("a", "<svg><path d=\"M0 0\"/></svg>"), Err(Error::NoViewBox));
    assert!(matches!(parse("M1e999 0"), Err(Error::Syntax(_))));
}
