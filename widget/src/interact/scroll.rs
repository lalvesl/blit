use blit::{Action, Axis, Context, InteractCx, Phase, Point, Scalar, builder, input::Modifiers};

builder! {
    /// wheel and trackpad scrolling, keeping continuous sequences until they end
    ///
    /// with an `axis`, takes only scrolling that starts mostly along it, leaving the rest to ancestors
    #[derive(Clone, Copy, Debug)]
    pub struct Interact {
        new(),
        #[into]
        axis: Option<Axis> = None,
        /// whether the widget can still scroll toward the start (up, left)
        ///
        /// a new sequence that only moves toward a side that is `false` is left to ancestors, like a browser
        /// chaining scroll to the parent once the child is at its edge. a sequence already held keeps going
        can_start: bool = true,
        /// whether the widget can still scroll toward the end (down, right), see `can_start`
        can_end: bool = true,
    }
}

/// the response of [`Interact`]
///
/// `activated` implies `active` unless `deactivated`, and `released` implies `deactivated`
///
/// new fields may follow, so build one from [`Response::default`]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Response {
    /// this widget holds a continuous trackpad sequence
    pub active: bool,
    pub activated: bool,
    pub deactivated: bool,
    /// the held sequence ended by lifting rather than being cancelled
    pub released: bool,
    /// scrolling during this update
    pub delta: Point<f32>,
    /// trackpad scrolling rather than wheel steps
    pub continuous: bool,
    /// assistive technology asked to scroll by this many viewports, positive down and right
    pub pages: Point<f32>,
}

impl<C: Context> blit::Interact<C> for Interact {
    /// holding a continuous sequence
    type State = bool;
    type Response = Response;

    fn update(&self, active: &mut bool, cx: &mut InteractCx<'_, C::Scalar>) -> Response {
        let pages = match cx.action() {
            Some(Action::ScrollUp) => Point::new(0.0, -1.0),
            Some(Action::ScrollDown) => Point::new(0.0, 1.0),
            Some(Action::ScrollLeft) => Point::new(-1.0, 0.0),
            Some(Action::ScrollRight) => Point::new(1.0, 0.0),
            _ => Point::ZERO,
        };
        let pages = match self.axis {
            Some(Axis::Horizontal) => Point::new(pages.x, 0.0),
            Some(Axis::Vertical) => Point::new(0.0, pages.y),
            None => pages,
        };
        Response {
            pages,
            ..self.wheel(active, cx)
        }
    }
}

impl Interact {
    fn wheel<T: Scalar>(&self, active: &mut bool, cx: &mut InteractCx<'_, T>) -> Response {
        let held = *active;
        let Some(event) = cx.scroll() else {
            return Response {
                active: held,
                continuous: held,
                ..Response::default()
            };
        };
        // ctrl or super with a wheel is a zoom, which only a zooming widget takes: a browser zooms the page
        // with it and a touchpad pinch arrives as one, so it never scrolls
        if !held && (event.modifiers.contains(Modifiers::CONTROL) || event.modifiers.contains(Modifiers::SUPER)) {
            return Response::default();
        }
        let Point { x, y } = event.delta;
        // a held sequence stays whatever its direction, so only one not yet held waits for a direction
        if !held
            && ((x == 0.0 && y == 0.0)
                || self
                    .axis
                    .is_some_and(|axis| (axis == Axis::Horizontal) != (x.abs() > y.abs())))
        {
            return Response::default();
        }
        if !held && let Some(axis) = self.axis {
            let along = if axis == Axis::Horizontal { x } else { y };
            if (along > 0.0 && !self.can_end) || (along < 0.0 && !self.can_start) {
                return Response::default();
            }
        }
        // a cancellation ends this widget's sequence, so it must not take the next one
        if event.phase != Phase::Cancelled {
            cx.capture_scroll();
        }
        *active = event.continuous && matches!(event.phase, Phase::Started | Phase::Changed);
        Response {
            active: *active,
            activated: *active && !held,
            deactivated: held && !*active,
            released: held && event.phase == Phase::Ended,
            delta: event.delta,
            continuous: event.continuous,
            pages: Point::ZERO,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use blit::{
        Rect, Scope, Tree, Ui,
        input::{Input, Modifiers, ScrollPhase},
    };

    use super::*;
    use crate::{
        interact,
        layout::rect,
        test::{TestContext, step},
    };

    #[test]
    fn uncaptured_scroll_follows_reordered_nodes() {
        let mut tree = Tree::<TestContext>::default();
        let order = Cell::new([0, 1]);
        let build = |mut ui: Ui<'_, TestContext>| {
            let responses = [0, 1].map(|key| {
                let id = ui.resolve(Scope::ROOT, key);
                ui.node(id).interact(interact::scroll())
            });
            let mut root = ui.layout(rect::new());
            for id in order.get() {
                root.child()
                    .key(Scope::ROOT, id)
                    .item(Rect::new(id as f32 * 100.0, 0.0, 100.0, 200.0))
                    .insert(());
            }
            responses
        };
        let mut next = |input| step(&mut tree, input, build);
        let scroll = |phase, delta_y| Input::Scroll {
            position: Point::new(10.0, 10.0),
            delta: Point::new(0.0, delta_y),
            continuous: true,
            phase,
            modifiers: Modifiers::NONE,
        };
        next(Input::None);
        assert_eq!(next(scroll(ScrollPhase::Started, 0.0)), [Response::default(); 2]);
        order.set([1, 0]);
        next(Input::None);
        let [left, right] = next(scroll(ScrollPhase::Moved, 5.0));
        assert!(left.activated && left.active);
        assert_eq!(left.delta, Point::new(0.0, 5.0));
        assert_eq!(right, Response::default());
        let [left, right] = next(scroll(ScrollPhase::Ended, 0.0));
        assert!(left.deactivated && left.released && !left.active);
        assert_eq!(right, Response::default());
    }

    #[test]
    fn ctrl_or_super_wheel_does_not_scroll() {
        let mut tree = Tree::<TestContext>::default();
        let mut next = |input| {
            step(&mut tree, input, |mut ui: Ui<'_, TestContext>| {
                ui.interact(interact::scroll())
            })
        };
        let scroll = |modifiers, phase| Input::Scroll {
            position: Point::new(10.0, 10.0),
            delta: Point::new(0.0, 5.0),
            continuous: true,
            phase,
            modifiers,
        };
        next(Input::None);
        for modifiers in [Modifiers::CONTROL, Modifiers::SUPER] {
            assert_eq!(next(scroll(modifiers, ScrollPhase::Started)), Response::default());
        }
        assert!(next(scroll(Modifiers::NONE, ScrollPhase::Started)).active);
    }

    #[test]
    fn new_sequence_ends_the_held_one() {
        let mut tree = Tree::<TestContext>::default();
        let build = |mut ui: Ui<'_, TestContext>| {
            let responses = [0, 1].map(|key| {
                let id = ui.resolve(Scope::ROOT, key);
                ui.node(id).interact(interact::scroll())
            });
            let mut root = ui.layout(rect::new());
            for id in [0, 1] {
                root.child()
                    .key(Scope::ROOT, id)
                    .item(Rect::new(id as f32 * 100.0, 0.0, 100.0, 200.0))
                    .insert(());
            }
            responses
        };
        let mut next = |input| step(&mut tree, input, build);
        let scroll = |x, phase| Input::Scroll {
            position: Point::new(x, 10.0),
            delta: Point::new(0.0, 5.0),
            continuous: true,
            phase,
            modifiers: Modifiers::NONE,
        };
        next(Input::None);
        assert!(next(scroll(10.0, ScrollPhase::Started))[0].active);
        let [left, right] = next(scroll(110.0, ScrollPhase::Started));
        assert!(left.deactivated && !left.released && !left.active);
        assert!(right.activated && right.active);
    }

    #[test]
    fn removed_named_owner_is_cancelled() {
        let owner = 1000;
        for phase in [
            None,
            Some(ScrollPhase::Moved),
            Some(ScrollPhase::Ended),
            Some(ScrollPhase::Started),
        ] {
            let mut tree = Tree::<TestContext>::default();
            let mounted = Cell::new(true);
            let build = |mut ui: Ui<'_, TestContext>| {
                let owner_id = ui.resolve(Scope::ROOT, owner);
                let response = ui.node(owner_id).interact(interact::scroll());
                let mut root = ui.layout(());
                if mounted.get() {
                    root.child().key(Scope::ROOT, owner).insert(());
                }
                response
            };
            let mut next = |input| step(&mut tree, input, build);
            let scroll = |phase| Input::Scroll {
                position: Point::new(10.0, 10.0),
                delta: Point::new(0.0, 5.0),
                continuous: true,
                phase,
                modifiers: Modifiers::NONE,
            };
            next(Input::None);
            assert!(next(scroll(ScrollPhase::Started)).active);
            mounted.set(false);
            next(Input::None);
            assert_eq!(
                next(phase.map_or(Input::None, scroll)),
                Response {
                    deactivated: true,
                    continuous: true,
                    ..Response::default()
                }
            );
            assert_eq!(next(Input::None), Response::default());
            assert_eq!(next(scroll(ScrollPhase::Ended)), Response::default());
            mounted.set(true);
            next(Input::None);
            let restarted = next(scroll(ScrollPhase::Started));
            assert!(restarted.activated && restarted.active);
        }
    }

    #[test]
    fn scroll() {
        // zero delta endings stay with the owner even outside its bounds
        for horizontal in [true, false] {
            let mut tree = Tree::<TestContext>::default();
            let mut scroll = |input| {
                step(&mut tree, input, |mut ui: Ui<'_, TestContext>| {
                    ui.interact(interact::scroll())
                })
            };
            scroll(Input::None);
            let held = Response {
                active: true,
                continuous: true,
                ..Response::default()
            };
            let ended = Response {
                deactivated: true,
                released: true,
                continuous: true,
                ..Response::default()
            };
            for (phase, expected, after) in [
                (
                    ScrollPhase::Started,
                    Response {
                        activated: true,
                        ..held
                    },
                    held,
                ),
                (ScrollPhase::Moved, held, held),
                (ScrollPhase::Ended, ended, Response::default()),
            ] {
                let delta = if phase == ScrollPhase::Ended {
                    Point::ZERO
                } else if horizontal {
                    Point::new(0.5, -0.25)
                } else {
                    Point::new(0.25, -0.5)
                };
                let response = scroll(Input::Scroll {
                    position: if phase == ScrollPhase::Ended {
                        Point::new(300.0, 300.0)
                    } else {
                        Point::new(10.0, 10.0)
                    },
                    delta,
                    continuous: true,
                    phase,
                    modifiers: Modifiers::NONE,
                });
                assert_eq!(response, Response { delta, ..expected });
                assert_eq!(scroll(Input::None), after);
            }
            // native and global cancellation both end capture
            for global in [false, true] {
                scroll(Input::Scroll {
                    position: Point::new(10.0, 10.0),
                    delta: Point::new(if horizontal { 0.5 } else { 0.0 }, if horizontal { 0.0 } else { 0.5 }),
                    continuous: true,
                    phase: ScrollPhase::Started,
                    modifiers: Modifiers::NONE,
                });
                let cancel = if global {
                    Input::Cancel
                } else {
                    Input::Scroll {
                        position: Point::new(300.0, 300.0),
                        delta: Point::ZERO,
                        continuous: true,
                        phase: ScrollPhase::Cancelled,
                        modifiers: Modifiers::NONE,
                    }
                };
                let cancelled = scroll(cancel);
                assert!(cancelled.deactivated && !cancelled.released && !cancelled.active);
            }
        }
    }

    #[test]
    fn wheel_axis_leaves_other_directions_to_ancestors() {
        let mut tree = Tree::<TestContext>::default();
        let build = |mut ui: Ui<'_, TestContext>| {
            let list = ui.interact(interact::scroll().axis(Axis::Vertical));
            let carousel = ui
                .layout(())
                .child()
                .ui()
                .interact(interact::scroll().axis(Axis::Horizontal));
            (list, carousel)
        };
        step(&mut tree, Input::None, build);
        let mut wheel = |phase, continuous, delta_x, delta_y| {
            let input = Input::Scroll {
                position: Point::new(10.0, 10.0),
                delta: Point::new(delta_x, delta_y),
                continuous,
                phase,
                modifiers: Modifiers::NONE,
            };
            let (list, carousel) = step(&mut tree, input, build);
            (list.delta != Point::ZERO, carousel.delta != Point::ZERO)
        };
        assert_eq!(wheel(ScrollPhase::Moved, false, 5.0, 1.0), (false, true));
        assert_eq!(wheel(ScrollPhase::Moved, false, 1.0, 5.0), (true, false));
        // a trackpad sequence waits for a direction, then stays with whoever took it
        assert_eq!(wheel(ScrollPhase::Started, true, 0.0, 0.0), (false, false));
        assert_eq!(wheel(ScrollPhase::Moved, true, 1.0, 5.0), (true, false));
        assert_eq!(wheel(ScrollPhase::Moved, true, 5.0, 1.0), (true, false));
    }

    #[test]
    fn a_new_sequence_at_the_edge_goes_to_the_ancestor() {
        let mut tree = Tree::<TestContext>::default();
        let build = |mut ui: Ui<'_, TestContext>| {
            let outer = ui.interact(interact::scroll().axis(Axis::Vertical));
            let inner = ui
                .layout(())
                .child()
                .ui()
                .interact(interact::scroll().axis(Axis::Vertical).can_end(false));
            (outer, inner)
        };
        step(&mut tree, Input::None, build);
        let mut wheel = |phase, continuous, delta_y| {
            let input = Input::Scroll {
                position: Point::new(10.0, 10.0),
                delta: Point::new(0.0, delta_y),
                continuous,
                phase,
                modifiers: Modifiers::NONE,
            };
            let (outer, inner) = step(&mut tree, input, build);
            (outer.delta != Point::ZERO, inner.delta != Point::ZERO)
        };
        // down is blocked in the inner one, up is not
        assert_eq!(wheel(ScrollPhase::Moved, false, 5.0), (true, false));
        assert_eq!(wheel(ScrollPhase::Moved, false, -5.0), (false, true));
        // a trackpad sequence stays with whoever took it
        assert_eq!(wheel(ScrollPhase::Started, true, 3.0), (true, false));
        assert_eq!(wheel(ScrollPhase::Moved, true, -3.0), (true, false));
    }
}
