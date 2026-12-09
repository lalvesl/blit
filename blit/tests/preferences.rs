use blit::{ColorScheme, Contrast};

use super::*;

fn reduced() -> Input<f32> {
    Input::Preferences(Preferences {
        reduced_motion: true,
        ..Preferences::default()
    })
}

#[test]
fn propagation() {
    let (mut tree, mut context) = tree(Size::uniform(1.0));
    let read = |tree: &mut Tree<TestContext>, context: &mut TestContext, input| {
        render_inputs(tree, context, Duration::ZERO, [input], |ui: Ui<'_>| *ui.preferences())
    };
    assert_eq!(read(&mut tree, &mut context, Input::None), Preferences::default());
    let dark = Preferences {
        reduced_motion: true,
        color_scheme: ColorScheme::Dark,
        contrast: Contrast::More,
        text_scale: 1.5,
    };
    assert_eq!(read(&mut tree, &mut context, Input::Preferences(dark)), dark);
    // later frames keep them
    assert_eq!(read(&mut tree, &mut context, Input::None), dark);
    assert_eq!(tree.preferences(), &dark);
}

#[test]
fn reduced_motion_settles_animations() {
    for (essential, expected) in [(false, [0.0, 1.0, 1.0]), (true, [0.0, 0.0, 0.5])] {
        let (mut tree, mut context) = tree(Size::uniform(1.0));
        let mut values = Vec::new();
        for (millis, target, inputs) in [
            (0, 0.0, vec![reduced()]),
            (0, 1.0, vec![Input::None]),
            (500, 1.0, vec![Input::None, Input::None]),
        ] {
            values.push(render_inputs(
                &mut tree,
                &mut context,
                Duration::from_millis(millis),
                inputs,
                |mut ui: Ui<'_>| {
                    ui.animate(
                        target,
                        Tween::new(1.0, Easing::LINEAR),
                        AnimationOptions::new().essential(essential),
                    )
                },
            ));
        }
        assert_eq!(values, expected);
        assert_eq!(tree.has_pending_redraw(), essential);
    }
}

#[test]
fn reduced_motion_applies_to_springs_and_turning_off_restores_motion() {
    let (mut tree, mut context) = tree(Size::uniform(1.0));
    let mut step = |millis: u64, target: f32, input| {
        render_inputs(
            &mut tree,
            &mut context,
            Duration::from_millis(millis),
            [input],
            |mut ui: Ui<'_>| ui.animate(target, Spring::new(1.0, 0.0), AnimationOptions::new()),
        )
    };
    step(0, 0.0, reduced());
    assert_eq!(step(10, 1.0, Input::None), 1.0);
    step(20, 1.0, Input::Preferences(Preferences::default()));
    step(30, 0.0, Input::None);
    let value = step(130, 0.0, Input::None);
    assert!(value > 0.0 && value < 1.0, "{value}");
}

#[test]
fn reduced_motion_disables_layout_motion() {
    for (reduce, area) in [
        (true, Rect::new(0.0, 2.0, 1.0, 3.0)),
        (false, Rect::new(0.0, 1.0, 1.0, 2.0)),
    ] {
        let (mut tree, mut context) = tree(Size::new(1.0, 5.0));
        let initial = if reduce { reduced() } else { Input::None };
        for (extent, gap, millis, input) in [
            (1.0, 0.0, 0, initial),
            (3.0, 2.0, 0, Input::None),
            (3.0, 2.0, 500, Input::None),
        ] {
            render_inputs(
                &mut tree,
                &mut context,
                Duration::from_millis(millis),
                [input, Input::None],
                |ui: Ui<'_>| {
                    let mut column = ui.layout(Column);
                    let mut child = column.child().item(gap).ui();
                    child.motion(Motion::new(Tween::new(1.0, Easing::LINEAR)).height().y());
                    child.layout(()).child().insert(Fill('X', Size::new(1.0, extent)));
                    column.child().insert(Fill('Y', Size::uniform(1.0)));
                },
            );
        }
        assert_eq!(context.commands[0], Paint('X', area));
        assert_eq!(tree.has_pending_redraw(), !reduce);
    }
}

#[test]
fn essential_layout_motion_still_animates() {
    let (mut tree, mut context) = tree(Size::new(1.0, 5.0));
    for (extent, gap, millis, input) in [
        (1.0, 0.0, 0, reduced()),
        (3.0, 2.0, 0, Input::None),
        (3.0, 2.0, 500, Input::None),
    ] {
        render_inputs(
            &mut tree,
            &mut context,
            Duration::from_millis(millis),
            [input, Input::None],
            |ui: Ui<'_>| {
                let mut column = ui.layout(Column);
                let mut child = column.child().item(gap).ui();
                child.motion(
                    Motion::new(Tween::new(1.0, Easing::LINEAR))
                        .height()
                        .y()
                        .essential(true),
                );
                child.layout(()).child().insert(Fill('X', Size::new(1.0, extent)));
                column.child().insert(Fill('Y', Size::uniform(1.0)));
            },
        );
    }
    assert_eq!(context.commands[0], Paint('X', Rect::new(0.0, 1.0, 1.0, 2.0)));
}

#[test]
fn enabling_reduced_motion_mid_animation_snaps_to_the_target() {
    let (mut tree, mut context) = tree(Size::uniform(1.0));
    let mut step = |millis: u64, target: f32, inputs: Vec<Input<f32>>| {
        render_inputs(
            &mut tree,
            &mut context,
            Duration::from_millis(millis),
            inputs,
            |mut ui: Ui<'_>| ui.animate(target, Tween::new(1.0, Easing::LINEAR), AnimationOptions::new()),
        )
    };
    step(0, 0.0, vec![Input::None]);
    step(0, 1.0, vec![Input::None]);
    assert_eq!(step(500, 1.0, vec![Input::None]), 0.5);
    assert_eq!(step(600, 1.0, vec![reduced(), Input::None]), 1.0);
    assert_eq!(step(700, 1.0, vec![Input::None, Input::None]), 1.0);
    assert!(!tree.has_pending_redraw());
}

#[test]
fn loops_keep_running_under_reduced_motion() {
    let (mut tree, mut context) = tree(Size::uniform(1.0));
    let mut step = |millis: u64, input| {
        render_inputs(
            &mut tree,
            &mut context,
            Duration::from_millis(millis),
            [input],
            |mut ui: Ui<'_>| ui.animate_loop(Tween::new(1.0, Easing::LINEAR)),
        )
    };
    step(0, reduced());
    assert_eq!(step(500, Input::None), 0.5);
}
