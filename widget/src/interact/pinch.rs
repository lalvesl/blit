use blit::{
    ContactId, ContactSource, Context, InteractCx, Phase, Point, Scalar, builder,
    input::{Input, Modifiers},
};

builder! {
    /// zooms and pans with two fingers, or with a wheel turned while ctrl or super is held
    ///
    /// a second finger landing on the widget takes both fingers, so the page does not scroll under them
    /// and a drag or press of this widget's own stops. a finger already captured by another widget stays
    /// with it, so a gesture starts when both fingers land before either moves far. one finger alone is
    /// left to whoever wants it, and the remaining finger of a pinch stays here, doing nothing, until it lifts, so a single finger never pans.
    ///
    /// ctrl or super with a wheel is taken only here, so an ancestor's scroll does not see it. a wheel
    /// without them is not taken, its [`Response::plain_wheel`] tells the widget to hint at the shortcut.
    /// a host that leaves ctrl and wheel to the browser zoom lets this widget have them
    /// (see [`blit::Interact::ZOOM`])
    #[derive(Clone, Copy, Debug)]
    pub struct Interact {
        new(),
        /// the wheel zooms by `exp(-delta * wheel_speed)` per logical pixel of delta
        wheel_speed: f32 = 0.005,
        /// the most one event may scale by, in either direction, so a coarse wheel notch does not jump
        max_step: f32 = 1.6,
    }
}

/// the response of [`Interact`]
///
/// `activated` implies `active` unless `deactivated`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Response<T> {
    /// fingers are down on the widget, or a wheel sequence holds it
    pub active: bool,
    pub activated: bool,
    pub deactivated: bool,
    /// the number of fingers of the gesture, zero for a wheel
    pub fingers: u8,
    /// the factor to scale by during this update, one for no change, above one zooms in
    pub scale: f32,
    /// where the zoom is centred: the midpoint of the fingers, or the pointer for a wheel
    pub focus: Point<T>,
    /// how far the midpoint of the fingers moved during this update
    pub pan: Point<T>,
    /// a wheel without ctrl or super turned over the widget
    pub plain_wheel: bool,
}

impl<T: Scalar> Default for Response<T> {
    fn default() -> Self {
        Self {
            active: false,
            activated: false,
            deactivated: false,
            fingers: 0,
            scale: 1.0,
            focus: Point::ZERO,
            pan: Point::ZERO,
            plain_wheel: false,
        }
    }
}

impl<T: Scalar> Response<T> {
    /// whether this update zooms or pans
    pub fn changed(&self) -> bool {
        self.scale != 1.0 || self.pan != Point::ZERO
    }
}

/// the fingers of a gesture and where they were
#[derive(Clone, Copy, Debug)]
pub struct State<T> {
    fingers: [Option<(ContactId, Point<T>)>; 2],
    /// a ctrl wheel sequence is held
    wheel: bool,
}

impl<T> Default for State<T> {
    fn default() -> Self {
        Self {
            fingers: [None, None],
            wheel: false,
        }
    }
}

impl<C: Context> blit::Interact<C> for Interact {
    type State = State<C::Scalar>;
    type Response = Response<C::Scalar>;
    const ZOOM: bool = true;

    fn update(&self, state: &mut State<C::Scalar>, cx: &mut InteractCx<'_, C::Scalar>) -> Response<C::Scalar> {
        let wheel = self.wheel(state, cx);
        // a wheel sequence a browser never ends is held, but fingers still land, lift and are tracked, so
        // they are not lost when it finally ends
        let touch = self.touch(state, cx);
        if wheel.active || wheel.deactivated || wheel.plain_wheel {
            return wheel;
        }
        touch
    }
}

impl Interact {
    fn wheel<T: Scalar>(&self, state: &mut State<T>, cx: &mut InteractCx<'_, T>) -> Response<T> {
        let held = state.wheel;
        let Some(event) = cx.scroll() else {
            return Response {
                active: held,
                ..Response::default()
            };
        };
        let zoom = event.modifiers.contains(Modifiers::CONTROL) || event.modifiers.contains(Modifiers::SUPER);
        if !held && !zoom {
            return Response {
                plain_wheel: event.delta != Point::ZERO,
                ..Response::default()
            };
        }
        if event.phase != Phase::Cancelled {
            cx.capture_scroll();
        }
        state.wheel = event.continuous && matches!(event.phase, Phase::Started | Phase::Changed);
        let along = if event.delta.y != 0.0 {
            event.delta.y
        } else {
            event.delta.x
        };
        let limit = libm::logf(self.max_step.max(1.0));
        let scale = libm::expf((-along * self.wheel_speed).clamp(-limit, limit));
        let focus = match cx.input() {
            Input::Scroll { position, .. } => *position,
            _ => Point::ZERO,
        };
        Response {
            active: state.wheel,
            activated: state.wheel && !held,
            deactivated: held && !state.wheel,
            fingers: 0,
            scale,
            focus,
            pan: Point::ZERO,
            plain_wheel: false,
        }
    }

    fn touch<T: Scalar>(&self, state: &mut State<T>, cx: &mut InteractCx<'_, T>) -> Response<T> {
        let previous = state.fingers;
        let before = previous.iter().flatten().count();
        let live = |phase| !matches!(phase, Phase::Ended | Phase::Cancelled);
        // fingers of the gesture that are still down and still ours
        let mut kept: [Option<(ContactId, Point<T>)>; 2] = [None, None];
        let mut count = 0;
        for &(id, _) in previous.iter().flatten() {
            if let Some(contact) = cx
                .contacts()
                .find(|contact| contact.id == id && contact.free && live(contact.phase))
            {
                kept[count] = Some((id, contact.position));
                count += 1;
            }
        }
        let mut joined = false;
        if count < 2 {
            // fingers on the widget that nobody else holds
            let mut found: [Option<(ContactId, Point<T>)>; 2] = [None, None];
            let mut n = 0;
            for contact in cx.contacts() {
                let tracked = kept.iter().flatten().any(|(id, _)| *id == contact.id);
                if !tracked
                    && n < 2 - count
                    && contact.free
                    && contact.over
                    && live(contact.phase)
                    && matches!(contact.source, ContactSource::Touch(_))
                {
                    found[n] = Some((contact.id, contact.position));
                    n += 1;
                }
            }
            // a lone finger is left to whoever wants it, the second one takes both
            if count + n == 2 {
                for (id, position) in found.into_iter().flatten() {
                    if let Some(mut contact) = cx.contacts().find(|contact| contact.id == id) {
                        // a finger this widget already holds fails to capture and stays ours
                        contact.capture();
                    }
                    kept[count] = Some((id, position));
                    count += 1;
                }
                joined = true;
            }
        }
        state.fingers = kept;
        if count == 0 {
            return Response {
                deactivated: before > 0,
                ..Response::default()
            };
        }
        let centre = |fingers: &[Option<(ContactId, Point<T>)>; 2]| {
            let (mut x, mut y) = (0.0, 0.0);
            for (_, position) in fingers.iter().flatten() {
                x += position.x.to_f32();
                y += position.y.to_f32();
            }
            (x / count as f32, y / count as f32)
        };
        let (x, y) = centre(&kept);
        let mut response = Response {
            active: true,
            activated: before == 0,
            fingers: count as u8,
            focus: Point::new(T::from_f32(x), T::from_f32(y)),
            ..Response::default()
        };
        // only the same fingers as before have a movement to report
        if before == count && count == 2 && !joined {
            let (was_x, was_y) = centre(&previous);
            response.pan = Point::new(T::from_f32(x - was_x), T::from_f32(y - was_y));
            if let ([Some(a), Some(b)], [Some(c), Some(d)]) = (kept, previous) {
                let (now, then) = (distance(a.1, b.1), distance(c.1, d.1));
                if now > 0.0 && then > 0.0 {
                    response.scale = now / then;
                }
            }
        }
        response
    }
}

fn distance<T: Scalar>(a: Point<T>, b: Point<T>) -> f32 {
    libm::hypotf((b.x - a.x).to_f32(), (b.y - a.y).to_f32())
}

#[cfg(test)]
mod tests {
    use blit::{
        Axis, Tree, Ui,
        input::{
            Input, Modifiers, ScrollPhase,
            TouchPhase::{Down, Move, Up},
        },
    };

    use super::*;
    use crate::{
        interact::{self, drag},
        test::{TestContext, pointer, step},
    };

    type Pair = (Response<f32>, drag::Response<f32>, interact::scroll::Response);

    /// a pinch inside a vertical drag and a vertical scroll, like a chart in a page
    fn chart(mut ui: Ui<'_, TestContext>) -> Pair {
        let page = ui.interact(interact::drag().axis(Axis::Vertical));
        let scroll = ui.interact(interact::scroll());
        let pinch = ui.layout(()).child().ui().interact(interact::pinch());
        (pinch, page, scroll)
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    fn wheel(dy: f32, modifiers: Modifiers, phase: ScrollPhase) -> Input<f32> {
        Input::Scroll {
            position: Point::new(40.0, 60.0),
            delta: Point::new(0.0, dy),
            modifiers,
            continuous: true,
            phase,
        }
    }

    #[test]
    fn two_fingers_scale_pan_and_report_the_midpoint() {
        let mut tree = Tree::default();
        let mut next = |input| step(&mut tree, input, chart);
        next(Input::None);
        // a lone finger is left alone
        let one = next(pointer(Some(1), Down, 40.0, 50.0));
        assert_eq!(one.0, Response::default());
        let joined = next(pointer(Some(2), Down, 80.0, 50.0));
        assert!(joined.0.activated && joined.0.active && joined.0.fingers == 2);
        assert_eq!(joined.0.focus, Point::new(60.0, 50.0));
        assert_eq!(joined.0.scale, 1.0);
        // moving apart doubles the distance around the same midpoint
        let apart = next(pointer(Some(2), Move, 120.0, 50.0));
        assert!(close(apart.0.scale, 2.0), "{:?}", apart.0);
        assert_eq!(apart.0.pan, Point::new(20.0, 0.0));
        assert_eq!(apart.0.focus, Point::new(80.0, 50.0));
        // both fingers moving the same way pan without scaling
        next(pointer(Some(1), Move, 60.0, 70.0));
        let panned = next(pointer(Some(2), Move, 140.0, 70.0));
        assert!(panned.0.pan.y == 10.0 && panned.0.pan.x == 10.0, "{panned:?}");
        // lifting one finger leaves the other held but still
        let lifted = next(pointer(Some(1), Up, 60.0, 70.0));
        assert!(lifted.0.active && lifted.0.fingers == 1 && lifted.0.pan == Point::ZERO);
        let tail = next(pointer(Some(2), Move, 150.0, 70.0));
        assert!(tail.0.fingers == 1 && !tail.0.changed());
        let done = next(pointer(Some(2), Up, 150.0, 70.0));
        assert!(done.0.deactivated && !done.0.active);
        assert_eq!(next(Input::None).0, Response::default());
    }

    #[test]
    fn two_fingers_do_not_scroll_the_page_under_them() {
        let mut tree = Tree::default();
        let mut next = |input| step(&mut tree, input, chart);
        next(Input::None);
        next(pointer(Some(1), Down, 40.0, 50.0));
        next(pointer(Some(2), Down, 80.0, 50.0));
        for y in [60.0, 80.0, 100.0] {
            next(pointer(Some(1), Move, 40.0, y));
            let moved = next(pointer(Some(2), Move, 80.0, y));
            assert!(moved.0.active && !moved.1.active && !moved.1.activated);
        }
        // one finger alone still drags the page
        let mut tree = Tree::default();
        let mut next = |input| step(&mut tree, input, chart);
        next(Input::None);
        next(pointer(Some(1), Down, 40.0, 50.0));
        let moved = next(pointer(Some(1), Move, 40.0, 80.0));
        assert!(moved.1.activated && !moved.0.active);
    }

    #[test]
    fn a_finger_the_page_already_took_stays_with_it() {
        let mut tree = Tree::default();
        let mut next = |input| step(&mut tree, input, chart);
        next(Input::None);
        next(pointer(Some(1), Down, 40.0, 50.0));
        assert!(next(pointer(Some(1), Move, 40.0, 80.0)).1.active);
        let second = next(pointer(Some(2), Down, 80.0, 50.0));
        assert!(!second.0.active);
    }

    #[test]
    fn ctrl_wheel_zooms_around_the_pointer_and_plain_wheel_is_left_alone() {
        let mut tree = Tree::default();
        let mut next = |input| step(&mut tree, input, chart);
        next(Input::None);
        let zoom = next(wheel(-100.0, Modifiers::CONTROL, ScrollPhase::Started));
        assert!(zoom.0.scale > 1.0 && zoom.0.focus == Point::new(40.0, 60.0));
        // the scroll behind it never saw the event
        assert_eq!(zoom.2, interact::scroll::Response::default());
        let out = next(wheel(100.0, Modifiers::CONTROL, ScrollPhase::Moved));
        assert!(out.0.scale < 1.0 && close(out.0.scale * zoom.0.scale, 1.0));
        let plain = next(wheel(30.0, Modifiers::NONE, ScrollPhase::Started));
        // the sequence that zoomed is still held until it ends
        assert!(plain.0.scale > 0.0);
        next(wheel(0.0, Modifiers::CONTROL, ScrollPhase::Ended));
        next(Input::None);
        let plain = next(wheel(30.0, Modifiers::NONE, ScrollPhase::Started));
        assert!(plain.0.plain_wheel && plain.0.scale == 1.0 && !plain.0.active);
        assert_eq!(plain.2.delta, Point::new(0.0, 30.0));
        // super takes it too
        let zoom = next(wheel(-20.0, Modifiers::SUPER, ScrollPhase::Started));
        assert!(zoom.0.scale > 1.0);
    }

    #[test]
    fn fingers_are_tracked_while_a_wheel_sequence_is_held() {
        let mut tree = Tree::default();
        let mut next = |input| step(&mut tree, input, chart);
        next(Input::None);
        assert!(next(wheel(-100.0, Modifiers::CONTROL, ScrollPhase::Started)).0.active);
        // a browser never ends it, the fingers still land and the wheel says nothing more
        next(pointer(Some(1), Down, 40.0, 50.0));
        let joined = next(pointer(Some(2), Down, 80.0, 50.0));
        assert!(joined.0.active && joined.0.fingers == 0 && !joined.0.changed());
        next(wheel(0.0, Modifiers::CONTROL, ScrollPhase::Ended));
        let after = next(Input::None);
        assert!(after.0.active && after.0.fingers == 2, "{:?}", after.0);
    }

    #[test]
    fn zoom_at_finds_only_widgets_with_the_interaction() {
        let mut tree = Tree::<TestContext>::default();
        let build = |mut ui: Ui<'_, TestContext>| {
            ui.interact(interact::scroll());
            ui.layout(()).child().ui().interact(interact::pinch());
        };
        step(&mut tree, Input::None, build);
        assert!(tree.zoom_at(Point::new(10.0, 10.0)));
        assert!(!tree.zoom_at(Point::new(500.0, 500.0)));
        let mut plain = Tree::<TestContext>::default();
        step(&mut plain, Input::None, |mut ui: Ui<'_, TestContext>| {
            ui.interact(interact::scroll());
        });
        assert!(!plain.zoom_at(Point::new(10.0, 10.0)));
    }
}
