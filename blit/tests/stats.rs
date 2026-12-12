use blit::stats;

use super::*;

/// a clipped panel `height` tall holding `count` 20 by 10 rows that paint, like a scroll area
fn panel(ui: Ui<'_>, height: f32, count: usize) {
    let mut root = ui.layout(Column);
    let mut panel = root.child().item(0.0).ui();
    panel.constrain(Constraints::tight(Size::new(20.0, height)));
    panel.clip();
    let mut rows = panel.layout(Column);
    for _ in 0..count {
        let mut row = rows.child().item(0.0).ui();
        row.insert(Fill('r', Size::new(20.0, 10.0)));
    }
}

#[test]
fn a_frame_counts_its_nodes_and_the_painters_outside_the_clip() {
    let (mut tree, mut context) = tree(Size::new(40.0, 200.0));
    render(&mut tree, &mut context, |ui| panel(ui, 30.0, 10));
    let frame = *tree.last_frame_stats();
    assert_eq!(frame.builds, 1);
    assert!(frame.quiet);
    // three rows show, the margin of 16 keeps two more below the clip, five are outside
    assert!(frame.nodes >= 12);
    assert!(frame.visible_nodes < frame.nodes);
    assert_eq!(frame.painted_nodes, 10);
    assert_eq!(frame.painters, 10);
    assert_eq!(frame.outside_nodes, 5, "{frame:?}");
    assert_eq!(frame.outside_painters, frame.outside_nodes);
}

#[test]
fn a_frame_with_two_builds_adds_them_and_the_next_frame_starts_over() {
    let (mut tree, mut context) = tree(Size::new(40.0, 40.0));
    let moved = Input::MouseMove {
        position: Point::new(1.0, 1.0),
        modifiers: Modifiers::NONE,
    };
    render_inputs(&mut tree, &mut context, Duration::ZERO, [moved, Input::None], |ui| {
        panel(ui, 30.0, 3)
    });
    assert_eq!(tree.last_frame_stats().builds, 2);
    assert!(!tree.last_frame_stats().quiet);
    render(&mut tree, &mut context, |ui| panel(ui, 30.0, 3));
    assert_eq!(tree.last_frame_stats().builds, 1);
}

#[test]
fn the_phases_read_the_clock_the_host_set() {
    use core::sync::atomic::{AtomicU64, Ordering};
    static TICKS: AtomicU64 = AtomicU64::new(0);
    // every read moves the clock by a microsecond
    stats::set_clock(|| TICKS.fetch_add(1000, Ordering::Relaxed));
    let (mut tree, mut context) = tree(Size::new(40.0, 40.0));
    render(&mut tree, &mut context, |ui| panel(ui, 30.0, 3));
    let frame = *tree.last_frame_stats();
    assert!(frame.app_ns > 0 && frame.app_ns <= frame.build_ns);
    // the phases of the layout have no gap between them
    assert_eq!(
        frame.layout_ns,
        frame.layout_place_ns + frame.layout_motion_ns + frame.layout_order_ns + frame.interact_ns + frame.semantics_ns
    );
    assert!(frame.paint_ns > 0);
}
