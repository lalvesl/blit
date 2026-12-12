use std::{cell::Cell, time::Duration};

use blit::{Constraints, FrameInfo, Id, Lazy, Scope, Size, Tree, Ui, input::Input};
use blit_widget::{
    layout::flex,
    scroll::{Scroll, ScrollState},
};

struct TestContext;

impl blit::Context for TestContext {
    type Scalar = f32;
}

impl blit_widget::Context for TestContext {
    const SLOP: f32 = 6.0;
    const MOUSE_SLOP: f32 = 2.0;
}

const WINDOW: f32 = 100.0;

struct Page {
    tree: Tree<TestContext>,
    state: ScrollState<f32>,
    heights: Vec<f32>,
    anchoring: bool,
    stick_to_end: bool,
    lazy: bool,
    nested: bool,
    time: Duration,
    built: Cell<usize>,
}

impl Page {
    fn new(heights: &[f32]) -> Self {
        Self {
            tree: Tree::default(),
            state: ScrollState::new(),
            heights: heights.to_vec(),
            anchoring: true,
            stick_to_end: false,
            lazy: false,
            nested: false,
            time: Duration::ZERO,
            built: Cell::new(0),
        }
    }

    fn frame(&mut self) {
        self.time += Duration::from_millis(16);
        let (heights, anchoring, stick_to_end, lazy, nested) = (
            self.heights.clone(),
            self.anchoring,
            self.stick_to_end,
            self.lazy,
            self.nested,
        );
        let built = &self.built;
        built.set(0);
        let state = &mut self.state;
        self.tree.build(
            &mut TestContext,
            FrameInfo::new(Size::new(50.0, WINDOW)),
            self.time,
            Input::None,
            |ui: Ui<'_, TestContext>| {
                Scroll::new(state)
                    .anchoring(anchoring)
                    .stick_to_end(stick_to_end)
                    .begin(ui)
                    .content(|ui| {
                        let mut column = ui.layout(flex::column());
                        for (index, height) in heights.iter().copied().enumerate() {
                            let item = column.child().key(Scope::ROOT, index);
                            let item = item.item(flex::item()).ui();
                            let section = |ui: Ui<'_, TestContext>| {
                                built.set(built.get() + 1);
                                let mut inner = ui.layout(flex::column());
                                let leaf = inner.child().key(Scope::ROOT, 1000 + index).ui();
                                let fill = |mut ui: Ui<'_, TestContext>| {
                                    ui.constrain(Constraints::tight(Size::new(50.0, height)));
                                };
                                if nested {
                                    Lazy::new().build(leaf, fill);
                                } else {
                                    fill(leaf);
                                }
                            };
                            if lazy {
                                Lazy::new().build(item, section);
                            } else {
                                section(item);
                            }
                        }
                    })
                    .scrollbar(|_| (), |_, _| ());
            },
        );
        self.tree.layout(&mut TestContext);
    }

    fn settle(&mut self) {
        for _ in 0..4 {
            self.frame();
        }
    }

    fn top(&self, key: usize) -> f32 {
        self.tree.area(self.tree.find(Scope::ROOT, key).unwrap()).unwrap().y
    }

    fn id(&self, key: usize) -> Id {
        self.tree.find(Scope::ROOT, key).unwrap()
    }
}

#[test]
fn a_scroll_area_holds_the_view_when_an_item_above_it_grows() {
    let mut page = Page::new(&[50.0; 10]);
    page.settle();
    page.state.jump_to(200.0);
    page.settle();
    assert_eq!(page.top(4), 0.0);
    page.heights[1] = 130.0;
    page.frame();
    assert_eq!(page.top(4), 0.0, "in the frame it grew");
    page.settle();
    assert_eq!(page.top(4), 0.0);
    assert_eq!(page.state.offset, 280.0);
}

#[test]
fn a_scroll_area_with_anchoring_off_lets_the_content_move() {
    let mut page = Page::new(&[50.0; 10]);
    page.anchoring = false;
    page.settle();
    page.state.jump_to(200.0);
    page.settle();
    page.heights[1] = 130.0;
    page.frame();
    assert_eq!(page.top(4), 80.0);
}

#[test]
fn an_area_that_sticks_follows_content_that_arrives_at_its_end_and_only_then() {
    let mut page = Page::new(&[50.0; 6]);
    page.stick_to_end = true;
    page.settle();
    page.state.jump_to(200.0);
    page.settle();
    assert_eq!(page.state.offset, 200.0, "at the end of 300 in 100");
    page.heights.push(50.0);
    page.settle();
    assert_eq!(page.state.offset, 250.0);
    // scrolled away from the end, new content does not move the view
    page.state.jump_to(100.0);
    page.settle();
    page.heights.push(50.0);
    page.settle();
    assert_eq!(page.state.offset, 100.0);
    assert_eq!(page.top(2), 0.0);
}

#[test]
fn a_reveal_of_a_node_in_a_lazy_section_builds_it_and_gets_there() {
    let mut page = Page::new(&[80.0; 12]);
    page.lazy = true;
    page.settle();
    page.frame();
    assert!(
        page.built.get() < 12,
        "sections out of view are skipped: {}",
        page.built.get()
    );
    let target = page.id(1000 + 10);
    page.state.reveal(target);
    for _ in 0..180 {
        page.frame();
    }
    assert!(
        page.tree.visible_rect(target).is_some(),
        "the node is on screen, offset {}",
        page.state.offset
    );
    assert!(!page.state.is_moving());
}

#[test]
fn a_reveal_reaches_a_node_in_a_lazy_subtree_inside_another() {
    let mut page = Page::new(&[80.0; 12]);
    page.lazy = true;
    page.nested = true;
    page.settle();
    page.frame();
    let target = page.id(1000 + 10);
    assert!(page.tree.visible_rect(target).is_none());
    page.state.reveal(target);
    for _ in 0..240 {
        page.frame();
    }
    assert!(page.tree.visible_rect(target).is_some(), "offset {}", page.state.offset);
    assert!(!page.state.is_moving());
}
