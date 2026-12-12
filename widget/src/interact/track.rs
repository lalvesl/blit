use blit::{Context, InteractCx};

/// follows the pointer over this widget: a host draws a frame for every mouse or pen move over it, not only for a
/// change of the widget under the pointer, and the move reaches [`blit::Ui::mouse_position`]
///
/// add it to a node whose build reads the pointer position without a press or a drag, such as a tooltip that
/// follows the pointer or a readout under it. it returns whether the pointer is over the widget or its children
#[derive(Clone, Copy, Debug)]
pub struct Interact;

impl<C: Context> blit::Interact<C> for Interact {
    type State = ();
    type Response = bool;

    const TRACK: bool = true;

    fn update(&self, _: &mut (), cx: &mut InteractCx<'_, C::Scalar>) -> bool {
        cx.hovered()
    }
}

#[cfg(test)]
mod tests {
    use blit::{Point, Tree, Ui};

    use crate::{
        interact,
        test::{TestContext, step},
    };

    #[test]
    fn a_tracking_node_asks_for_a_frame_on_every_move_over_it() {
        let mut tree = Tree::<TestContext>::default();
        let build = |tree: &mut Tree<TestContext>, input| {
            step(tree, input, |mut ui: Ui<'_, TestContext>| {
                ui.interact(interact::press());
                ui.interact(interact::track())
            })
        };
        build(&mut tree, blit::input::Input::None);
        build(&mut tree, blit::input::Input::None);
        let inside = |x| Point::new(x, 5.0);
        // entering is a change of the widget under the pointer
        assert!(tree.pointer_move_needs_frame(inside(1.0)));
        for x in 2..6 {
            assert!(tree.pointer_move_needs_frame(inside(x as f32)), "inside it");
        }
        assert!(
            tree.pointer_move_needs_frame(Point::new(9000.0, 9000.0)),
            "leaving it is a change too"
        );
        assert!(!tree.pointer_move_needs_frame(Point::new(9001.0, 9000.0)));
    }
}
