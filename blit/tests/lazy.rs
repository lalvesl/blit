use std::cell::{Cell, RefCell};

use blit::{
    Actions, Lazy, Role, ScrollAnchor, Semantics,
    input::{Input, Key, KeyInput},
};

use super::*;

const VIEW: f32 = 40.0;
const SECTIONS: usize = 10;
const ROWS: usize = 3;
const ROW: f32 = 10.0;

/// a column that can be taller than its box, shifted by an offset like the content of a scroll area
struct Scrolled(f32);

impl Layout<TestContext> for Scrolled {
    type Item = ();

    fn fit(&self, cx: &mut LayoutCx<'_, TestContext>, axis: Axis) -> Fit<f32> {
        let mut extent = Fit::ZERO;
        for child in cx.children() {
            extent = extent.max(cx.fit(child, axis));
        }
        if axis == Axis::Vertical {
            extent.min = 0.0;
        }
        extent
    }

    fn distribute(&self, cx: &mut LayoutCx<'_, TestContext>, axis: Axis, extent: f32) {
        for child in cx.children() {
            let size = cx.set_extent(child, cx.fit(child, axis).natural);
            match axis {
                Axis::Horizontal => cx.set_offset(child, 0.0),
                Axis::Vertical => cx.set_offset(child, -self.0.clamp(0.0, (size - extent).max(0.0))),
            }
        }
    }
}

/// what one frame of a page of lazy sections did
#[derive(Default)]
struct Page {
    offset: f32,
    version: Option<u64>,
    eager: bool,
    /// how much wider than the panel the rows are
    wide: f32,
    /// the sections whose closure ran in the latest frame
    built: RefCell<Vec<usize>>,
    focus: Cell<Option<usize>>,
    /// the section that holds the focus as the latest build began
    focused: Cell<Option<usize>>,
    /// a section without a focusable node
    plain: Option<usize>,
    /// no section has a focusable node
    focusless: bool,
    /// a section that is not built at all, as if the app dropped it
    hidden: Option<usize>,
    /// a section that holds an open overlay, a node outside the flow
    overlay: Option<usize>,
}

impl Page {
    fn frame(&self, tree: &mut Tree<TestContext>, context: &mut TestContext) -> Vec<usize> {
        self.frame_at(tree, context, Duration::ZERO, Input::None)
    }

    fn frame_at(
        &self,
        tree: &mut Tree<TestContext>,
        context: &mut TestContext,
        time: Duration,
        input: Input<f32>,
    ) -> Vec<usize> {
        self.built.borrow_mut().clear();
        self.focused.set(None);
        render_inputs(tree, context, time, [input], |ui| self.build(ui));
        self.built.borrow().clone()
    }

    fn build(&self, ui: Ui<'_>) {
        let mut root = ui.layout(Column);
        let mut panel = root.child().item(0.0).ui();
        panel.constrain(Constraints::tight(Size::new(20.0, VIEW)));
        panel.clip();
        let mut content = panel.layout(Scrolled(self.offset));
        let mut list = content.child().ui().layout(Column);
        for index in 0..SECTIONS {
            if self.hidden == Some(index) {
                continue;
            }
            let ui = list.child().key(Scope::ROOT, index).item(0.0).ui();
            Lazy::new()
                .version(self.version)
                .label("section")
                .eager(self.eager)
                .build(ui, |mut ui| {
                    self.built.borrow_mut().push(index);
                    ui.interact(Watch(|_| false));
                    ui.semantics(Semantics::new(Role::Button).focusable(self.plain != Some(index) && !self.focusless));
                    if self.focus.get() == Some(index) {
                        ui.focus();
                    }
                    if ui.focused() {
                        self.focused.set(Some(index));
                    }
                    let mut rows = ui.layout(Column);
                    if self.overlay == Some(index) {
                        rows.child()
                            .place(Id::ROOT, At(|_| Point::new(0.0, 0.0)))
                            .insert(Fill('o', Size::new(5.0, 5.0)));
                    }
                    for _ in 0..ROWS {
                        let mut row = rows.child().item(0.0).ui();
                        row.semantics(Semantics::new(Role::Label));
                        row.insert(Fill('r', Size::new(20.0 + self.wide, ROW)));
                    }
                });
        }
    }
}

fn section_area(tree: &Tree<TestContext>, index: usize) -> Rect<f32> {
    tree.area(tree.find(Scope::ROOT, index).expect("the section was built"))
        .unwrap()
}

/// frames until the page has built every section once and then settled, so the sizes are measured
fn measured(page: &Page, tree: &mut Tree<TestContext>, context: &mut TestContext) {
    assert_eq!(page.frame(tree, context).len(), SECTIONS, "the first frame builds all");
    page.frame(tree, context);
    page.frame(tree, context);
}

#[test]
fn a_section_out_of_sight_is_not_built_once_measured() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let page = Page::default();
    measured(&page, &mut tree, &mut context);
    // 40 high, half a viewport of preload: sections 0 and 1 (0..60) and nothing further
    assert_eq!(page.frame(&mut tree, &mut context), [0, 1]);
    assert_eq!(tree.skipped_nodes(), (SECTIONS - 2) * ROWS);
    // the skipped ones keep their size, so the content is as tall as before
    for index in 0..SECTIONS {
        assert_eq!(section_area(&tree, index).height, ROW * ROWS as f32);
    }
    assert_eq!(section_area(&tree, 9).y, 9.0 * ROW * ROWS as f32);
}

#[test]
fn a_section_scrolled_back_in_is_built_in_the_frame_it_shows() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let mut page = Page::default();
    measured(&page, &mut tree, &mut context);
    let mut seen = Vec::new();
    // scroll down 20 a frame, as a wheel does
    for step in 1..=13 {
        page.offset = (step as f32 * 20.0).min(260.0);
        page.frame(&mut tree, &mut context);
        assert!(!tree.lazy_stale(), "a blank box showed at offset {}", page.offset);
        let painted = context
            .commands
            .iter()
            .filter(|command| matches!(command, Paint(_, area) if area.y + area.height > 0.0 && area.y < VIEW))
            .count();
        assert_eq!(painted, 4, "a row of the 40 high view missed at offset {}", page.offset);
        seen.extend(page.built.borrow().iter().copied());
    }
    // and back up
    for step in (0..13).rev() {
        page.offset = step as f32 * 20.0;
        page.frame(&mut tree, &mut context);
        assert!(!tree.lazy_stale());
    }
    assert!(seen.contains(&9), "the last section was built on the way: {seen:?}");
}

#[test]
fn a_jump_further_than_the_preload_is_built_a_frame_later_and_says_so() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let mut page = Page::default();
    measured(&page, &mut tree, &mut context);
    page.frame(&mut tree, &mut context);
    page.offset = 200.0;
    let built = page.frame(&mut tree, &mut context);
    assert!(
        !built.contains(&6),
        "the layout of the frame before had no section 6 near"
    );
    assert!(tree.lazy_stale());
    assert!(tree.has_pending_redraw());
    let built = page.frame(&mut tree, &mut context);
    assert!(built.contains(&6) && built.contains(&7));
    assert!(!tree.lazy_stale());
}

#[test]
fn what_a_section_keeps_under_its_nodes_survives_being_skipped() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let mut page = Page::default();
    measured(&page, &mut tree, &mut context);
    // an animation and a timer in section 8, which is far away
    let state = Cell::new((0.0, 0u64, None));
    let probe = |tree: &mut Tree<TestContext>, context: &mut TestContext, page: &Page, time: Duration| {
        render_inputs(tree, context, time, [Input::None], |ui| {
            let mut root = ui.layout(Column);
            let mut panel = root.child().item(0.0).ui();
            panel.constrain(Constraints::tight(Size::new(20.0, VIEW)));
            panel.clip();
            let mut content = panel.layout(Scrolled(page.offset));
            let mut list = content.child().ui().layout(Column);
            for index in 0..SECTIONS {
                let ui = list.child().key(Scope::ROOT, index).item(0.0).ui();
                Lazy::new().build(ui, |mut ui| {
                    if index == 8 {
                        let value = ui.animate(
                            1.0,
                            Tween::new(0.1, Easing::LINEAR),
                            AnimationOptions::new().initial(0.0),
                        );
                        let count = ui.interval(Duration::from_secs(100)).count();
                        state.set((value, count, None));
                    }
                    let mut rows = ui.layout(Column);
                    for row in 0..ROWS {
                        let mut ui = rows.child().item(0.0).ui();
                        if index == 8 && row == 0 {
                            let (value, count, _) = state.get();
                            state.set((value, count, Some(ui.id())));
                        }
                        ui.insert(Fill('r', Size::new(20.0, ROW)));
                    }
                });
            }
        });
    };
    // section 8 is out of sight, so scroll to it in small steps: it builds and the animation runs to its end
    for step in 0..=11 {
        page.offset = step as f32 * 20.0;
        probe(&mut tree, &mut context, &page, Duration::from_millis(step * 20));
    }
    let (value, _, child) = state.get();
    assert_eq!(value, 0.0, "the animation started");
    for step in 0..30 {
        probe(&mut tree, &mut context, &page, Duration::from_millis(300 + step * 20));
    }
    assert_eq!(state.get().0, 1.0, "and has come to rest");
    let child = child.unwrap();
    // away from it, long enough for the id slots to age out if nothing kept them
    page.offset = 0.0;
    for step in 0..40 {
        probe(&mut tree, &mut context, &page, Duration::from_millis(1000 + step * 20));
    }
    state.set((-1.0, 0, None));
    assert!(tree.skipped_nodes() > 0);
    // back in, the animation is where it came to rest, not at its initial value, and the node is the same node
    for step in 0..=11 {
        page.offset = step as f32 * 20.0;
        probe(&mut tree, &mut context, &page, Duration::from_millis(2000 + step * 20));
    }
    let (value, count, again) = state.get();
    assert_eq!(value, 1.0);
    assert_eq!(count, 0);
    assert_eq!(again, Some(child), "the node under a skipped section keeps its id");
}

#[test]
fn focus_in_a_section_keeps_it_built_wherever_it_is() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let mut page = Page::default();
    measured(&page, &mut tree, &mut context);
    // scroll to section 7 and focus it there
    for step in 1..=9 {
        page.offset = step as f32 * 20.0;
        page.frame(&mut tree, &mut context);
    }
    page.focus.set(Some(7));
    page.frame(&mut tree, &mut context);
    page.focus.set(None);
    page.frame(&mut tree, &mut context);
    // and scroll back to the top, in steps within the preload
    for step in (0..9).rev() {
        page.offset = step as f32 * 20.0;
        let built = page.frame(&mut tree, &mut context);
        assert!(built.contains(&7), "built at offset {}: {built:?}", page.offset);
    }
    assert_eq!(
        page.frame(&mut tree, &mut context),
        [0, 1, 7],
        "while it holds the focus, and the view is at the top"
    );
    assert!(tree.skipped_nodes() > 0);
}

#[test]
fn a_new_version_builds_the_section_where_it_is() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let mut page = Page {
        version: Some(1),
        ..Page::default()
    };
    measured(&page, &mut tree, &mut context);
    assert_eq!(page.frame(&mut tree, &mut context), [0, 1]);
    page.version = Some(2);
    assert_eq!(page.frame(&mut tree, &mut context).len(), SECTIONS);
    assert_eq!(
        page.frame(&mut tree, &mut context),
        [0, 1],
        "and no longer once measured again"
    );
}

#[test]
fn a_resize_builds_everything_once() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let page = Page::default();
    measured(&page, &mut tree, &mut context);
    context.info = blit::FrameInfo::new(Size::new(30.0, VIEW));
    assert_eq!(page.frame(&mut tree, &mut context).len(), SECTIONS);
    assert_eq!(page.frame(&mut tree, &mut context), [0, 1]);
}

#[test]
fn a_timer_that_falls_due_builds_its_section() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let page = Page::default();
    let fired = Cell::new(false);
    let frame = |tree: &mut Tree<TestContext>, context: &mut TestContext, time: Duration| {
        render_inputs(tree, context, time, [Input::None], |ui| {
            let mut root = ui.layout(Column);
            let mut panel = root.child().item(0.0).ui();
            panel.constrain(Constraints::tight(Size::new(20.0, VIEW)));
            panel.clip();
            let mut content = panel.layout(Scrolled(page.offset));
            let mut list = content.child().ui().layout(Column);
            for index in 0..SECTIONS {
                let ui = list.child().key(Scope::ROOT, index).item(0.0).ui();
                Lazy::new().build(ui, |mut ui| {
                    if index == 8 && ui.timer(Duration::from_secs(5)).fired() {
                        fired.set(true);
                    }
                    let mut rows = ui.layout(Column);
                    for _ in 0..ROWS {
                        rows.child().item(0.0).insert(Fill('r', Size::new(20.0, ROW)));
                    }
                });
            }
        });
    };
    for second in 0..3 {
        frame(&mut tree, &mut context, Duration::from_secs(second));
    }
    assert!(tree.skipped_nodes() > 0);
    assert_eq!(
        tree.next_timer_deadline(),
        Some(Duration::from_secs(5)),
        "the timer outlives the skip"
    );
    frame(&mut tree, &mut context, Duration::from_secs(5));
    assert!(fired.get(), "its section built, though far out of sight");
    assert!(tree.skipped_nodes() > 0, "the others did not");
}

#[test]
fn a_skipped_section_is_a_labelled_node_that_a_reader_can_ask_to_show() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    tree.set_semantics(true);
    let page = Page::default();
    measured(&page, &mut tree, &mut context);
    page.frame(&mut tree, &mut context);
    let marker = tree.find(Scope::ROOT, 5).unwrap();
    let semantics = tree.semantics().unwrap();
    let node = semantics.get(marker).expect("the stand-in is described");
    assert_eq!(node.label(), Some("section"));
    assert!(node.actions().contains(Actions::SCROLL_INTO_VIEW));
    assert!(semantics.children(marker).next().is_none(), "nothing of its content");
    let built = page.frame_at(
        &mut tree,
        &mut context,
        Duration::ZERO,
        Input::Action {
            node: marker,
            action: blit::Action::ScrollIntoView,
        },
    );
    assert!(built.contains(&5), "the request builds the section");
    let held = page.frame(&mut tree, &mut context);
    assert!(held.contains(&5), "and holds it for the frames that follow");
    let semantics = tree.semantics().unwrap();
    assert!(
        semantics.children(marker).next().is_some(),
        "now its content is described"
    );
}

#[test]
fn eager_builds_every_frame() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let page = Page {
        eager: true,
        ..Page::default()
    };
    measured(&page, &mut tree, &mut context);
    assert_eq!(page.frame(&mut tree, &mut context).len(), SECTIONS);
    assert_eq!(tree.skipped_nodes(), 0);
}

#[test]
fn skipping_leaves_the_closures_and_the_nodes_of_far_sections_out_of_a_frame() {
    let work = |eager: bool| {
        let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
        let page = Page {
            eager,
            ..Page::default()
        };
        measured(&page, &mut tree, &mut context);
        // every row of a built section measures once, so the fills of a frame are the work it did
        let built = page.frame(&mut tree, &mut context).len();
        let painted = context
            .commands
            .iter()
            .filter(|command| matches!(command, Paint('r', _)))
            .count();
        (built, painted, tree.skipped_nodes())
    };
    let (lazy_built, lazy_painted, skipped) = work(false);
    let (eager_built, eager_painted, none) = work(true);
    assert_eq!((lazy_built, eager_built, none), (2, SECTIONS, 0));
    assert_eq!(skipped, 8 * ROWS);
    // the painters of the skipped rows are not in the frame either
    assert_eq!(lazy_painted, 2 * ROWS);
    assert_eq!(eager_painted, SECTIONS * ROWS);
}

/// a scroll area of items of the given heights, anchored or not
struct Scene {
    heights: Vec<f32>,
    offset: f32,
    anchoring: bool,
    stick: bool,
}

const WINDOW: f32 = 20.0;

impl Scene {
    fn new(heights: &[f32], offset: f32) -> Self {
        Self {
            heights: heights.to_vec(),
            offset,
            anchoring: true,
            stick: false,
        }
    }

    fn frame(&mut self, tree: &mut Tree<TestContext>, context: &mut TestContext) {
        let mut offset = self.offset;
        let (heights, anchoring, stick) = (self.heights.clone(), self.anchoring, self.stick);
        render(tree, context, |ui| {
            let mut root = ui.layout(Column);
            let mut panel = root.child().item(0.0).ui();
            panel.constrain(Constraints::tight(Size::new(20.0, WINDOW)));
            panel.clip();
            let content = panel.resolve(Scope::ROOT, 1000usize);
            if anchoring {
                offset += panel.anchor_shift();
                panel.anchor_scroll(content, ScrollAnchor::new(Axis::Vertical, offset).stick(stick));
            }
            let mut viewport = panel.layout(Scrolled(offset));
            let mut list = viewport.child().key(Scope::ROOT, 1000usize).ui().layout(Column);
            for (index, height) in heights.iter().enumerate() {
                list.child()
                    .key(Scope::ROOT, index)
                    .item(0.0)
                    .insert(Fill('i', Size::new(20.0, *height)));
            }
        });
        self.offset = offset;
    }

    /// where item `index` is on screen
    fn top(&self, tree: &Tree<TestContext>, index: usize) -> f32 {
        tree.area(tree.find(Scope::ROOT, index).unwrap()).unwrap().y
    }
}

fn settled(scene: &mut Scene, tree: &mut Tree<TestContext>, context: &mut TestContext) {
    for _ in 0..3 {
        scene.frame(tree, context);
    }
}

#[test]
fn an_item_above_the_view_growing_does_not_move_what_shows() {
    let (mut tree, mut context) = tree(Size::new(20.0, WINDOW));
    let mut scene = Scene::new(&[10.0; 6], 20.0);
    settled(&mut scene, &mut tree, &mut context);
    assert_eq!(scene.top(&tree, 2), 0.0);
    scene.heights[0] = 30.0;
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.top(&tree, 2), 0.0, "in the very frame the item grew");
    assert_eq!(scene.top(&tree, 3), 10.0);
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.top(&tree, 2), 0.0, "and the next one");
    assert_eq!(scene.offset, 40.0);
    // shrinking works the same
    scene.heights[1] = 0.0;
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.top(&tree, 2), 0.0);
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.offset, 30.0);
}

#[test]
fn an_item_below_the_view_growing_changes_nothing() {
    let (mut tree, mut context) = tree(Size::new(20.0, WINDOW));
    let mut scene = Scene::new(&[10.0; 6], 20.0);
    settled(&mut scene, &mut tree, &mut context);
    scene.heights[5] = 50.0;
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.top(&tree, 2), 0.0);
    assert_eq!(scene.offset, 20.0);
}

#[test]
fn the_user_scrolling_in_the_same_frame_is_kept_and_not_fought() {
    let (mut tree, mut context) = tree(Size::new(20.0, WINDOW));
    let mut scene = Scene::new(&[10.0; 6], 20.0);
    settled(&mut scene, &mut tree, &mut context);
    scene.heights[0] = 30.0;
    scene.offset += 5.0;
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.top(&tree, 2), -5.0, "moved by the user, and by nothing else");
    scene.offset -= 8.0;
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.top(&tree, 2), 3.0);
}

#[test]
fn the_offset_stays_within_the_content() {
    let (mut tree, mut context) = tree(Size::new(20.0, WINDOW));
    // at the end of 60 in a window of 20
    let mut scene = Scene::new(&[10.0; 6], 40.0);
    settled(&mut scene, &mut tree, &mut context);
    // the first item shrinks to nothing: its 10 are gone, and the end is 10 closer
    scene.heights[0] = 0.0;
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.top(&tree, 4), 0.0);
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.offset, 30.0);
    // everything shrinks to less than the window: back to the start, not before it
    scene.heights = vec![5.0; 2];
    scene.frame(&mut tree, &mut context);
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.offset, 0.0);
    assert_eq!(scene.top(&tree, 0), 0.0);
}

#[test]
fn content_that_arrives_below_does_not_move_the_view_unless_it_sticks() {
    let (mut tree, mut context) = tree(Size::new(20.0, WINDOW));
    let mut scene = Scene::new(&[10.0; 6], 40.0);
    settled(&mut scene, &mut tree, &mut context);
    scene.heights.push(10.0);
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.top(&tree, 4), 0.0, "the view stays where the reader had it");
    assert_eq!(scene.offset, 40.0);

    // sticking to the end: at the end, it follows
    let (mut tree, mut context) = tree_pair();
    let mut scene = Scene::new(&[10.0; 6], 40.0);
    scene.stick = true;
    settled(&mut scene, &mut tree, &mut context);
    scene.heights.push(10.0);
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.top(&tree, 6), 10.0, "the new last item shows");
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.offset, 50.0);
    // not at the end: it does not
    scene.offset = 20.0;
    scene.frame(&mut tree, &mut context);
    scene.heights.push(10.0);
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.top(&tree, 2), 0.0);
    assert_eq!(scene.offset, 20.0);
}

fn tree_pair() -> (Tree<TestContext>, TestContext) {
    tree(Size::new(20.0, WINDOW))
}

#[test]
fn a_reader_who_scrolls_up_in_the_frame_content_arrives_is_not_dragged_to_the_end() {
    let (mut tree, mut context) = tree_pair();
    let mut scene = Scene::new(&[10.0; 6], 40.0);
    scene.stick = true;
    settled(&mut scene, &mut tree, &mut context);
    scene.heights.push(10.0);
    scene.offset -= 10.0;
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.top(&tree, 3), 0.0);
    assert_eq!(scene.offset, 30.0);
}

#[test]
fn without_anchoring_the_view_moves_with_the_content() {
    let (mut tree, mut context) = tree_pair();
    let mut scene = Scene::new(&[10.0; 6], 20.0);
    scene.anchoring = false;
    settled(&mut scene, &mut tree, &mut context);
    scene.heights[0] = 30.0;
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.top(&tree, 2), 20.0, "pushed down by the 20 that grew above it");
}

#[test]
fn a_lazy_section_measured_taller_than_its_stand_in_does_not_move_the_view() {
    let (mut tree, mut context) = tree_pair();
    // 20 stand-ins of 10, the first of which grows to 50 when it builds
    let mut heights = vec![10.0f32; 8];
    let mut scene = Scene::new(&heights, 40.0);
    settled(&mut scene, &mut tree, &mut context);
    heights[1] = 50.0;
    scene.heights = heights;
    scene.frame(&mut tree, &mut context);
    assert_eq!(scene.top(&tree, 4), 0.0);
}

#[cfg(feature = "frame-stats")]
#[test]
fn the_frame_stats_count_the_nodes_left_out() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let page = Page::default();
    measured(&page, &mut tree, &mut context);
    page.frame(&mut tree, &mut context);
    let stats = *tree.last_frame_stats();
    assert_eq!(stats.skipped_nodes as usize, tree.skipped_nodes());
    assert!(stats.skipped_nodes >= (8 * ROWS) as u32);
    assert!(stats.nodes > stats.skipped_nodes);
}

#[test]
fn a_section_wider_than_its_parent_settles_instead_of_flipping_between_widths() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let page = Page {
        wide: 10.0,
        ..Page::default()
    };
    measured(&page, &mut tree, &mut context);
    for _ in 0..5 {
        assert_eq!(page.frame(&mut tree, &mut context), [0, 1]);
    }
    assert!(
        !tree.has_pending_redraw(),
        "a width that never matches asks for frames for ever"
    );
}

fn tab(shift: bool) -> Input<f32> {
    Input::Key(KeyInput {
        modifiers: blit::input::Modifiers::new(shift, false, false, false),
        ..KeyInput::new(Key::Tab)
    })
}

/// presses Tab and runs the frames that follow, returns the section that holds the focus after them
fn press(page: &Page, tree: &mut Tree<TestContext>, context: &mut TestContext, shift: bool) -> Option<usize> {
    page.frame_at(tree, context, Duration::ZERO, tab(shift));
    page.frame(tree, context);
    page.frame(tree, context);
    page.focused.get()
}

#[test]
fn tab_walks_through_sections_that_are_skipped_without_losing_a_step() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let page = Page::default();
    measured(&page, &mut tree, &mut context);
    page.focus.set(Some(0));
    page.frame(&mut tree, &mut context);
    page.focus.set(None);
    page.frame(&mut tree, &mut context);
    assert_eq!(page.focused.get(), Some(0));
    // sections 2 and up are far from the 40 high view and its preload
    assert!(tree.skipped_nodes() > 0);
    for expected in 1..SECTIONS {
        assert_eq!(
            press(&page, &mut tree, &mut context, false),
            Some(expected),
            "Tab to {expected}"
        );
    }
    // and on from the last one it wraps to the first
    assert_eq!(press(&page, &mut tree, &mut context, false), Some(0));
}

#[test]
fn shift_tab_walks_back_through_skipped_sections_and_wraps_to_the_last() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let page = Page::default();
    measured(&page, &mut tree, &mut context);
    page.focus.set(Some(0));
    page.frame(&mut tree, &mut context);
    page.focus.set(None);
    page.frame(&mut tree, &mut context);
    assert_eq!(
        press(&page, &mut tree, &mut context, true),
        Some(SECTIONS - 1),
        "wraps to the last, far away"
    );
    for expected in (0..SECTIONS - 1).rev() {
        assert_eq!(
            press(&page, &mut tree, &mut context, true),
            Some(expected),
            "Shift+Tab to {expected}"
        );
    }
}

#[test]
fn tab_goes_on_past_a_skipped_section_that_has_nothing_to_focus() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let page = Page {
        plain: Some(4),
        ..Page::default()
    };
    measured(&page, &mut tree, &mut context);
    page.focus.set(Some(3));
    // section 3 is far away: scroll to it in steps so it can be focused
    let mut page = page;
    for step in 1..=7 {
        page.offset = step as f32 * 10.0;
        page.frame(&mut tree, &mut context);
    }
    page.focus.set(None);
    page.offset = 0.0;
    for _ in 0..6 {
        page.frame(&mut tree, &mut context);
    }
    // section 4 stays skipped unless Tab reaches it, and has no stop: Tab goes on to 5
    assert_eq!(press(&page, &mut tree, &mut context, false), Some(5));
    assert_eq!(press(&page, &mut tree, &mut context, true), Some(3), "and back over it");
}

#[test]
fn an_open_overlay_keeps_its_section_built() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let mut page = Page::default();
    measured(&page, &mut tree, &mut context);
    page.overlay = Some(6);
    for step in 1..=11 {
        page.offset = step as f32 * 20.0;
        page.frame(&mut tree, &mut context);
    }
    page.frame(&mut tree, &mut context);
    for step in (0..=11).rev() {
        page.offset = step as f32 * 20.0;
        page.frame(&mut tree, &mut context);
    }
    page.frame(&mut tree, &mut context);
    assert!(
        page.built.borrow().contains(&6),
        "built far from the view while its overlay is open"
    );
    page.overlay = None;
    page.frame(&mut tree, &mut context);
    page.frame(&mut tree, &mut context);
    assert_eq!(*page.built.borrow(), [0, 1], "and let go when it closes");
}

/// outer sections of three inner lazy rows
fn nested(
    tree: &mut Tree<TestContext>,
    context: &mut TestContext,
    offset: f32,
    rows_built: &RefCell<Vec<(usize, usize)>>,
) {
    rows_built.borrow_mut().clear();
    render(tree, context, |ui| {
        let mut root = ui.layout(Column);
        let mut panel = root.child().item(0.0).ui();
        panel.constrain(Constraints::tight(Size::new(20.0, VIEW)));
        panel.clip();
        let mut content = panel.layout(Scrolled(offset));
        let mut list = content.child().ui().layout(Column);
        for section in 0..SECTIONS {
            let ui = list.child().key(Scope::ROOT, section).item(0.0).ui();
            Lazy::new().build(ui, |ui| {
                let mut rows = ui.layout(Column);
                for row in 0..ROWS {
                    let ui = rows.child().item(0.0).ui();
                    Lazy::new().build(ui, |mut ui| {
                        rows_built.borrow_mut().push((section, row));
                        ui.insert(Fill('r', Size::new(20.0, ROW)));
                    });
                }
            });
        }
    });
}

#[test]
fn lazy_subtrees_nest() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let rows = RefCell::new(Vec::new());
    for _ in 0..4 {
        nested(&mut tree, &mut context, 0.0, &rows);
    }
    // far sections build none of their rows, the near ones build the rows near the view
    let built = rows.borrow().clone();
    assert!(built.iter().all(|&(section, _)| section < 2), "{built:?}");
    assert!(built.len() >= 4);
    assert!(tree.skipped_nodes() >= 8 * ROWS);
    // scrolling through: every frame paints the four rows of the view, so no inner row is blank
    for step in 1..=13 {
        nested(&mut tree, &mut context, (step as f32 * 20.0).min(260.0), &rows);
        assert!(!tree.lazy_stale(), "offset {}", step * 20);
        let painted = context
            .commands
            .iter()
            .filter(|command| matches!(command, Paint(_, area) if area.y + area.height > 0.0 && area.y < VIEW))
            .count();
        assert_eq!(painted, 4, "step {step}");
    }
    // and back to the top, where the first section is rebuilt with its rows
    for step in (0..13).rev() {
        nested(&mut tree, &mut context, step as f32 * 20.0, &rows);
        assert!(!tree.lazy_stale());
    }
    for _ in 0..3 {
        nested(&mut tree, &mut context, 0.0, &rows);
    }
    assert!(rows.borrow().iter().all(|&(section, _)| section < 2));
}

/// frames until the tree asks for none, at most `limit`, returns how many it took
fn frames_until_idle(page: &Page, tree: &mut Tree<TestContext>, context: &mut TestContext, limit: usize) -> usize {
    for frames in 0..limit {
        if !tree.has_pending_redraw() {
            return frames;
        }
        page.frame(tree, context);
    }
    panic!("the tree still asks for frames after {limit}");
}

#[test]
fn tab_through_sections_with_nothing_to_focus_ends_and_the_tree_is_idle() {
    for shift in [false, true] {
        let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
        let page = Page {
            focusless: true,
            ..Page::default()
        };
        measured(&page, &mut tree, &mut context);
        frames_until_idle(&page, &mut tree, &mut context, 10);
        page.frame_at(&mut tree, &mut context, Duration::ZERO, tab(shift));
        // one section a build, there are eight of them, then the chain comes round and stops
        frames_until_idle(&page, &mut tree, &mut context, 40);
        assert_eq!(page.focused.get(), None, "focus stays where it was");
        assert_eq!(tree.next_timer_deadline(), None);
        // nothing asks for frames, whatever the hold of the sections that were built along the way
        for _ in 0..10 {
            page.frame(&mut tree, &mut context);
        }
        assert!(!tree.has_pending_redraw());
    }
}

#[test]
fn a_trap_holding_only_an_empty_lazy_subtree_is_idle_after_tab() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let build = |ui: Ui<'_>| {
        let mut root = ui.layout(Column);
        root.child().item(0.0).insert(Fill('f', Size::new(20.0, 100.0)));
        let mut dialog = root.child().item(0.0).ui();
        dialog.focus_scope(blit::FocusScope::Trap);
        let mut inner = dialog.layout(Column);
        let ui = inner.child().item(0.0).ui();
        Lazy::new().build(ui, |_| {});
    };
    for _ in 0..4 {
        render(&mut tree, &mut context, build);
    }
    for shift in [false, true, false] {
        render_inputs(&mut tree, &mut context, Duration::ZERO, [tab(shift)], build);
        for _ in 0..20 {
            if !tree.has_pending_redraw() {
                break;
            }
            render(&mut tree, &mut context, build);
        }
        assert!(!tree.has_pending_redraw(), "idle after Tab (shift {shift})");
    }
}

#[test]
fn a_chain_to_a_section_that_goes_away_does_not_focus_what_takes_its_place() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let mut page = Page::default();
    measured(&page, &mut tree, &mut context);
    page.focus.set(Some(1));
    page.frame(&mut tree, &mut context);
    page.focus.set(None);
    page.frame(&mut tree, &mut context);
    assert_eq!(page.focused.get(), Some(1));
    // Tab goes for section 2, which the app does not build in that very build
    page.hidden = Some(2);
    page.frame_at(&mut tree, &mut context, Duration::ZERO, tab(false));
    page.hidden = None;
    for _ in 0..8 {
        page.frame(&mut tree, &mut context);
    }
    assert_eq!(
        page.focused.get(),
        Some(1),
        "focus stayed, section 2 is not entered later on its own"
    );
}

#[test]
fn a_second_tab_goes_on_from_the_section_the_first_was_entering() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let page = Page::default();
    measured(&page, &mut tree, &mut context);
    page.focus.set(Some(0));
    page.frame(&mut tree, &mut context);
    page.focus.set(None);
    page.frame(&mut tree, &mut context);
    // the two Tabs come in one batch, before the chain has done a build in between
    render_inputs(
        &mut tree,
        &mut context,
        Duration::ZERO,
        [tab(false), tab(false), tab(false)],
        |ui| page.build(ui),
    );
    page.frame(&mut tree, &mut context);
    page.frame(&mut tree, &mut context);
    assert_eq!(page.focused.get(), Some(3), "three steps, from 0 to 3");
}

#[test]
fn entering_a_section_goes_to_the_stop_tab_reaches_first_in_it() {
    let (mut tree, mut context) = tree(Size::new(20.0, VIEW));
    let focused = Cell::new(None);
    let build = |ui: Ui<'_>| {
        focused.set(None);
        let mut root = ui.layout(Column);
        root.child().item(0.0).insert(Fill('f', Size::new(20.0, 100.0)));
        let ui = root.child().item(0.0).ui();
        Lazy::new().build(ui, |ui| {
            let mut rows = ui.layout(Column);
            for (key, tab_index) in [(0usize, 0), (1, 2), (2, 1)] {
                let mut row = rows.child().key(Scope::ROOT, key).item(0.0).ui();
                row.semantics(Semantics::new(Role::Button).focusable(true));
                row.tab_index(tab_index);
                if row.focused() {
                    focused.set(Some(key));
                }
                row.interact(Watch(|_| false));
                row.insert(Fill('r', Size::new(20.0, ROW)));
            }
        });
    };
    for _ in 0..4 {
        render(&mut tree, &mut context, build);
    }
    // the one with tab index 1 comes first, then 2, then the one without
    render_inputs(&mut tree, &mut context, Duration::ZERO, [tab(false)], build);
    render(&mut tree, &mut context, build);
    render(&mut tree, &mut context, build);
    assert_eq!(focused.get(), Some(2));
    render_inputs(&mut tree, &mut context, Duration::ZERO, [tab(true)], build);
    render(&mut tree, &mut context, build);
    render(&mut tree, &mut context, build);
    // Shift+Tab from the first in the order wraps to the last, the one without an index
    assert_eq!(focused.get(), Some(0));
}
