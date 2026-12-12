use super::*;

/// a clipped panel `height` tall holding `count` 20 by 10 rows, like a scroll area
fn panel(ui: Ui<'_>, height: f32, count: usize) -> Vec<Id> {
    let mut root = ui.layout(Column);
    let mut panel = root.child().item(0.0).ui();
    panel.constrain(Constraints::tight(Size::new(20.0, height)));
    panel.clip();
    let mut rows = panel.layout(Column);
    (0..count)
        .map(|_| {
            let mut row = rows.child().item(0.0).ui();
            row.insert(Fill('r', Size::new(20.0, 10.0)));
            row.id()
        })
        .collect()
}

fn visible(tree: &Tree<TestContext>, ids: &[Id]) -> Vec<Option<Rect<f32>>> {
    ids.iter().map(|&id| tree.visible_rect(id)).collect()
}

#[test]
fn a_row_scrolled_out_of_a_clip_is_not_visible() {
    let (mut tree, mut context) = tree(Size::new(40.0, 40.0));
    let ids = render(&mut tree, &mut context, |ui| panel(ui, 10.0, 3));
    assert_eq!(
        visible(&tree, &ids),
        [Some(Rect::new(0.0, 0.0, 20.0, 10.0)), None, None]
    );
}

#[test]
fn a_partly_clipped_row_is_visible_by_its_visible_part() {
    let (mut tree, mut context) = tree(Size::new(40.0, 40.0));
    let ids = render(&mut tree, &mut context, |ui| panel(ui, 15.0, 3));
    assert_eq!(
        visible(&tree, &ids),
        [
            Some(Rect::new(0.0, 0.0, 20.0, 10.0)),
            Some(Rect::new(0.0, 10.0, 20.0, 5.0)),
            None
        ]
    );
}

#[test]
fn a_node_larger_than_the_window_is_visible() {
    let (mut tree, mut context) = tree(Size::new(8.0, 6.0));
    let id = render(&mut tree, &mut context, |ui| {
        let mut root = ui.layout(Column);
        let mut big = root.child().place(Id::ROOT, At(|_| Point::new(-5.0, -5.0)));
        big.insert(Fill('b', Size::new(30.0, 30.0)));
        big.id()
    });
    assert_eq!(tree.visible_rect(id), Some(Rect::new(0.0, 0.0, 8.0, 6.0)));
}

#[test]
fn a_node_outside_the_window_is_not_visible() {
    let (mut tree, mut context) = tree(Size::new(8.0, 6.0));
    let id = render(&mut tree, &mut context, |ui| {
        let mut root = ui.layout(Column);
        let mut far = root.child().place(Id::ROOT, At(|_| Point::new(100.0, 100.0)));
        far.insert(Fill('f', Size::new(4.0, 4.0)));
        far.id()
    });
    assert_eq!(tree.visible_rect(id), None);
}

#[test]
fn the_clips_of_nested_scrolls_combine() {
    let (mut tree, mut context) = tree(Size::new(40.0, 40.0));
    let ids = render(&mut tree, &mut context, |ui| {
        let mut root = ui.layout(Column);
        let mut outer = root.child().item(0.0).ui();
        outer.constrain(Constraints::tight(Size::new(20.0, 10.0)));
        outer.clip();
        let mut outer = outer.layout(Column);
        outer.child().item(0.0).insert(Fill('a', Size::new(20.0, 6.0)));
        let mut inner = outer.child().item(0.0).ui();
        inner.constrain(Constraints::tight(Size::new(20.0, 10.0)));
        inner.clip();
        let mut rows = inner.layout(Column);
        (0..2)
            .map(|_| {
                let mut row = rows.child().item(0.0).ui();
                row.insert(Fill('r', Size::new(20.0, 10.0)));
                row.id()
            })
            .collect::<Vec<_>>()
    });
    // the inner scroll shows 6..16, the outer one cuts that to 6..10
    assert_eq!(visible(&tree, &ids), [Some(Rect::new(0.0, 6.0, 20.0, 4.0)), None]);
}

#[test]
fn a_build_sees_the_previous_frame_through_the_ui() {
    let (mut tree, mut context) = tree(Size::new(40.0, 40.0));
    let ids = render(&mut tree, &mut context, |ui| panel(ui, 10.0, 2));
    // the first build of a node has no previous layout
    let seen = render(&mut tree, &mut context, |ui| {
        let mut root = ui.layout(Column);
        let seen = ids.iter().map(|&id| root.node(id).is_visible()).collect::<Vec<_>>();
        let mut panel = root.child().item(0.0).ui();
        panel.constrain(Constraints::tight(Size::new(20.0, 10.0)));
        panel.clip();
        let mut rows = panel.layout(Column);
        for _ in 0..2 {
            rows.child().item(0.0).insert(Fill('r', Size::new(20.0, 10.0)));
        }
        seen
    });
    assert_eq!(seen, [true, false]);
    let one = |ui: Ui<'_>| {
        let mut panel = ui.layout(Column);
        let mut row = panel.child().item(0.0).ui();
        row.insert(Fill('r', Size::new(20.0, 10.0)));
        (row.is_visible(), row.visible_rect())
    };
    let own = render(&mut tree, &mut context, one);
    assert_eq!(own, (false, None), "a new node was not laid out yet");
    let own = render(&mut tree, &mut context, one);
    assert_eq!(own, (true, Some(Rect::new(0.0, 0.0, 20.0, 10.0))));
}

#[test]
fn an_overlay_is_clipped_by_its_visual_parent_not_its_tree_parent() {
    let (mut tree, mut context) = tree(Size::new(60.0, 60.0));
    let ids = render(&mut tree, &mut context, |ui| {
        let mut root = ui.layout(Column);
        let (scroll_id, trigger_id) = {
            let mut scroll = root.child().item(0.0).ui();
            scroll.constrain(Constraints::tight(Size::new(20.0, 10.0)));
            scroll.clip();
            let scroll_id = scroll.id();
            let mut rows = scroll.layout(Column);
            let mut trigger = rows.child().item(0.0).ui();
            trigger.insert(Fill('t', Size::new(20.0, 10.0)));
            (scroll_id, trigger.id())
        };
        // popovers built under the root, below the trigger and so below the scroll area's clip
        let inside = {
            let mut inside = root.child().place(trigger_id, At(|_| Point::new(0.0, 20.0)));
            inside.parent(scroll_id);
            inside.insert(Fill('i', Size::new(10.0, 10.0)));
            inside.id()
        };
        let mut free = root.child().place(trigger_id, At(|_| Point::new(0.0, 20.0)));
        free.insert(Fill('f', Size::new(10.0, 10.0)));
        [trigger_id, inside, free.id()]
    });
    assert_eq!(
        visible(&tree, &ids),
        [
            Some(Rect::new(0.0, 0.0, 20.0, 10.0)),
            None,
            Some(Rect::new(0.0, 20.0, 10.0, 10.0))
        ]
    );
}

#[test]
fn touching_an_edge_or_having_no_size_is_not_visible() {
    let (mut tree, mut context) = tree(Size::new(8.0, 6.0));
    let ids = render(&mut tree, &mut context, |ui| {
        let mut root = ui.layout(Column);
        let edge = {
            let mut edge = root.child().place(Id::ROOT, At(|_| Point::new(8.0, 0.0)));
            edge.insert(Fill('e', Size::new(4.0, 4.0)));
            edge.id()
        };
        let mut empty = root.child().place(Id::ROOT, At(|_| Point::new(2.0, 2.0)));
        empty.insert(Fill('z', Size::new(0.0, 0.0)));
        [edge, empty.id()]
    });
    assert_eq!(visible(&tree, &ids), [None, None]);
}
