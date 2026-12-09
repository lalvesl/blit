//! driving widgets with Tab, arrows, Enter, Space and Escape alone, as a keyboard user does

use std::time::Duration;

use blit::{
    Axis, Constraints, FocusGroup, FrameInfo, Role, Scope, Semantics, Size, Tree, Ui,
    input::{Input, Key, KeyInput, Modifiers},
};
use blit_widget::{
    interact,
    layout::flex,
    popover::{Popover, PopoverClose, PopoverState},
    split::{Split, SplitState},
};

struct TestContext;

impl blit::Context for TestContext {
    type Scalar = f32;
}

impl blit_widget::Context for TestContext {
    const SLOP: f32 = 6.0;
    const MOUSE_SLOP: f32 = 2.0;
}

struct Keyboard {
    tree: Tree<TestContext>,
}

impl Keyboard {
    fn new() -> Self {
        Self { tree: Tree::default() }
    }

    fn frame<O>(&mut self, input: Input<f32>, build: impl FnOnce(Ui<'_, TestContext>) -> O) -> O {
        let output = self.tree.build(
            &mut TestContext,
            FrameInfo::new(Size::uniform(200.0)),
            Duration::ZERO,
            input,
            build,
        );
        self.tree.layout(&mut TestContext);
        output
    }

    /// delivers one key and the frame after it, which shows where focus went
    fn press<O>(&mut self, key: Key, shift: bool, mut build: impl FnMut(Ui<'_, TestContext>) -> O) -> O {
        let input = Input::Key(KeyInput {
            modifiers: Modifiers::new(shift, false, false, false),
            ..KeyInput::new(key)
        });
        self.frame(input, &mut build);
        self.frame(Input::None, build)
    }
}

/// a focusable control that reports focus, whether the ring shows and activations
fn control(mut ui: Ui<'_, TestContext>, role: Role) -> interact::press::Response {
    ui.semantics(Semantics::new(role).focusable(true));
    let press = ui.interact(interact::press());
    ui.interact(interact::focus());
    ui.constrain(Constraints::tight(Size::new(40.0, 10.0)));
    press
}

#[test]
fn enter_and_space_click_a_focused_control() {
    let mut keyboard = Keyboard::new();
    let clicks = std::cell::Cell::new(0);
    let build = |ui: Ui<'_, TestContext>| {
        let press = control(ui, Role::Button);
        if press.clicked {
            clicks.set(clicks.get() + 1);
        }
        press.focused
    };
    keyboard.frame(Input::None, build);
    // nothing is focused, so Enter is not for the button
    assert!(!keyboard.press(Key::Enter, false, build));
    assert_eq!(clicks.get(), 0);
    assert!(keyboard.press(Key::Tab, false, build));
    keyboard.press(Key::Enter, false, build);
    assert_eq!(clicks.get(), 1);
    keyboard.press(Key::Character(' '), false, build);
    assert_eq!(clicks.get(), 2);
    // holding the key does not click again
    keyboard.frame(
        Input::Key(KeyInput {
            repeat: true,
            ..KeyInput::new(Key::Enter)
        }),
        build,
    );
    assert_eq!(clicks.get(), 2);
    keyboard.press(Key::Character('x'), false, build);
    keyboard.press(Key::Escape, false, build);
    assert_eq!(clicks.get(), 2);
}

#[test]
fn split_dividers_move_with_arrows() {
    let mut keyboard = Keyboard::new();
    let mut split = SplitState::<f32>::new();
    let mut build = |ui: Ui<'_, TestContext>| {
        let (mut width, mut ring) = (0.0, false);
        Split::new(&mut split)
            .axis(Axis::Horizontal)
            .divider_extent(4.0)
            .minimum_first(20.0)
            .minimum_second(20.0)
            .step(10.0)
            .begin(ui)
            .first(|ui| width = ui.area().map_or(0.0, |area| area.width))
            .divider(|mut ui, divider| {
                ring = divider.focus_visible;
                ui.constrain(Constraints::tight(Size::new(4.0, 200.0)));
            })
            .second(|_| ());
        (width, ring)
    };
    keyboard.frame(Input::None, &mut build);
    keyboard.frame(Input::None, &mut build);
    assert_eq!(keyboard.press(Key::Tab, false, &mut build), (98.0, true));
    let mut key = |key| keyboard.press(key, false, &mut build).0;
    assert_eq!(key(Key::ArrowRight), 108.0);
    assert_eq!(key(Key::ArrowLeft), 98.0);
    assert_eq!(key(Key::ArrowUp), 98.0, "a horizontal split ignores vertical arrows");
    assert_eq!(key(Key::Home), 20.0);
    assert_eq!(key(Key::End), 176.0);
}

/// what a menu scenario reports: the control before it, the trigger and the item with focus
#[derive(Debug, PartialEq)]
struct Seen {
    before: bool,
    trigger: bool,
    item: Option<u32>,
}

fn menu_frame(ui: Ui<'_, TestContext>, state: &mut PopoverState, role: Role, items: u32) -> Seen {
    let mut seen = Seen {
        before: false,
        trigger: false,
        item: None,
    };
    let mut root = ui.layout(flex::column::<f32>());
    seen.before = control(root.child().key(Scope::ROOT, 1u32).ui(), Role::Button).focused;
    Popover::new(state)
        .content_role(role)
        .width(60.0)
        .height(60.0)
        .begin(root.child().key(Scope::ROOT, 2u32).ui())
        .trigger(|mut ui, press, _| {
            seen.trigger = press.focused;
            ui.constrain(Constraints::tight(Size::new(20.0, 10.0)));
        })
        .content(|ui| {
            let mut column = ui.layout(flex::column::<f32>());
            for key in 10..10 + items {
                let item = control(column.child().key(Scope::ROOT, key).ui(), Role::MenuItem);
                if item.focused {
                    seen.item = Some(key);
                }
            }
        });
    seen
}

#[test]
fn a_menu_opens_with_enter_roves_with_arrows_and_closes_with_escape() {
    let mut keyboard = Keyboard::new();
    let mut state = PopoverState::new();
    let mut build = |ui: Ui<'_, TestContext>| menu_frame(ui, &mut state, Role::Menu, 3);
    keyboard.frame(Input::None, &mut build);
    let mut key = |key| keyboard.press(key, false, &mut build);
    let seen = |before, trigger, item| Seen { before, trigger, item };
    assert_eq!(key(Key::Tab), seen(true, false, None));
    assert_eq!(key(Key::Tab), seen(false, true, None));
    // Enter opens the menu, which takes focus
    assert_eq!(key(Key::Enter), seen(false, false, Some(10)));
    assert_eq!(key(Key::ArrowDown), seen(false, false, Some(11)));
    assert_eq!(key(Key::ArrowDown), seen(false, false, Some(12)));
    // the menu is one stop inside a trap, so Tab has nowhere else to go
    assert_eq!(key(Key::Tab), seen(false, false, Some(12)));
    assert_eq!(key(Key::ArrowDown), seen(false, false, Some(10)));
    // Escape closes it and focus is back on the trigger
    assert_eq!(key(Key::Escape), seen(false, true, None));
    assert_eq!(key(Key::Tab), seen(true, false, None));
}

#[test]
fn a_dialog_traps_tab() {
    let mut keyboard = Keyboard::new();
    let mut state = PopoverState::new();
    let mut build = |ui: Ui<'_, TestContext>| menu_frame(ui, &mut state, Role::Dialog, 2);
    keyboard.frame(Input::None, &mut build);
    let mut key = |key, shift| keyboard.press(key, shift, &mut build);
    key(Key::Tab, false);
    key(Key::Tab, false);
    assert_eq!(key(Key::Character(' '), false).item, Some(10));
    assert_eq!(key(Key::Tab, false).item, Some(11));
    assert_eq!(key(Key::Tab, false).item, Some(10), "Tab wraps inside the dialog");
    assert_eq!(key(Key::Tab, true).item, Some(11), "Shift+Tab wraps inside the dialog");
    let seen = key(Key::Escape, false);
    assert!(
        seen.trigger && seen.item.is_none(),
        "closing restores focus to the trigger"
    );
}

/// a page like the demos' header: options in one group, a hover popover of actions and a split
#[test]
fn a_page_of_groups_popovers_and_splits_works_without_a_pointer() {
    #[derive(Default)]
    struct Page {
        choice: usize,
        resets: u32,
        divider: f32,
        focused: Option<&'static str>,
    }

    let mut keyboard = Keyboard::new();
    let (mut popover, mut split) = (PopoverState::new().open(false), SplitState::<f32>::new());
    let mut page = Page::default();
    let mut build = |ui: Ui<'_, TestContext>| {
        let mut root = ui.layout(flex::column::<f32>());
        let mut options = root.child().key(Scope::ROOT, 1u32).layout(flex::row::<f32>());
        options.focus_group(FocusGroup::Both);
        for index in 0..3 {
            let press = control(
                options.child().key(Scope::ROOT, 100 + index as u32).ui(),
                Role::RadioButton,
            );
            if press.clicked {
                page.choice = index;
            }
            if press.focused {
                page.focused = Some("option");
            }
        }
        drop(options);
        Popover::new(&mut popover)
            .open_on_hover(true)
            .close(PopoverClose::Exit)
            .width(60.0)
            .height(30.0)
            .begin(root.child().key(Scope::ROOT, 2u32).ui())
            .trigger(|mut ui, press, _| {
                if press.focused {
                    page.focused = Some("settings");
                }
                ui.constrain(Constraints::tight(Size::new(20.0, 10.0)));
            })
            .content(|ui| {
                let mut column = ui.layout(flex::column::<f32>());
                if control(column.child().key(Scope::ROOT, 20u32).ui(), Role::MenuItem).clicked {
                    page.resets += 1;
                }
            });
        let mut pane = root.child().key(Scope::ROOT, 3u32).ui();
        pane.constrain(Constraints::tight(Size::new(150.0, 20.0)));
        Split::new(&mut split)
            .divider_extent(4.0)
            .step(10.0)
            .begin(pane)
            .first(|ui| page.divider = ui.area().map_or(0.0, |area| area.width))
            .divider(|mut ui, _| {
                ui.constrain(Constraints::tight(Size::new(4.0, 20.0)));
            })
            .second(|_| ());
        (
            page.choice,
            page.resets,
            page.divider,
            page.focused.take(),
            popover.open,
        )
    };
    keyboard.frame(Input::None, &mut build);
    keyboard.frame(Input::None, &mut build);
    let mut key = |key| keyboard.press(key, false, &mut build);
    // the options are one Tab stop, and arrows choose within them
    assert_eq!(key(Key::Tab).3, Some("option"));
    key(Key::ArrowRight);
    assert_eq!(key(Key::Enter).0, 1);
    // Tab skips the other two options and reaches the popover, which a key opens
    assert_eq!(key(Key::Tab).3, Some("settings"));
    assert!(key(Key::Enter).4);
    // the content follows the trigger in tab order
    key(Key::Tab);
    assert_eq!(key(Key::Enter).1, 1);
    assert!(!key(Key::Escape).4, "Escape closes it");
    let before = key(Key::Tab).2;
    key(Key::Tab);
    key(Key::Tab);
    assert_eq!(key(Key::ArrowRight).2, before + 10.0);
}
