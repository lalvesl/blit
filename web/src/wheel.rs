//! infers wheel gestures from a stream of dom wheel events
//!
//! a browser reports no beginning or end of a wheel gesture, but blit routes a continuous scroll
//! by sequence: the widget under the pointer when it starts keeps the rest of it. this latches
//! the way browsers do, so a pause or a moving pointer starts a new sequence

use blit::input::ScrollPhase;

/// a wheel event after this long since the previous one starts a new sequence, in milliseconds
const IDLE: f64 = 150.0;

/// the distance the pointer may drift during one sequence, in logical pixels
const DRIFT: f32 = 4.0;

/// a pointer that moves while wheel events still stream, such as trackpad momentum, keeps the
/// sequence: it only counts after this long without one, in milliseconds
const QUIET: f64 = 100.0;

/// whether a wheel event is left to the browser's page zoom
///
/// a pinch on a trackpad arrives as a wheel with ctrl held, and the page zooms unless the event is cancelled in
/// the listener itself, so the decision is made at once from the last frame: ctrl over a widget that zooms
/// itself is blit's, anywhere else it is the browser's
pub(crate) fn leaves_to_browser(ctrl: bool, over_zoom: bool) -> bool {
    ctrl && !over_zoom
}

/// `WheelEvent.deltaMode`: the deltas are css pixels, lines or pages
pub(crate) const DELTA_PIXEL: u32 = 0;
pub(crate) const DELTA_LINE: u32 = 1;

/// the logical distance of one wheel line, like the desktop loop
pub(crate) const LINE: f32 = 40.0;

/// the scroll a wheel event carries, in logical pixels, and whether it is continuous
///
/// `delta` is what the dom reports. in `DELTA_PIXEL` it is css pixels whatever the device pixel ratio, so it is
/// multiplied by `css`, the logical pixels in a css pixel (the page zoom, 1 when there is none). a line is
/// `LINE` logical pixels and a page is `page`, the height of the canvas in logical pixels
pub(crate) fn delta(mode: u32, delta: (f32, f32), css: f32, page: f32) -> ((f32, f32), bool) {
    let (x, y) = delta;
    match mode {
        DELTA_PIXEL => ((x * css, y * css), true),
        DELTA_LINE => ((x * LINE, y * LINE), false),
        _ => ((x * page, y * page), false),
    }
}

/// what to send for one wheel event
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Step {
    /// the position of the sequence that ends before this event, if one was open
    pub end: Option<(f32, f32)>,
    pub phase: ScrollPhase,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct WheelLatch {
    /// the time, position and ctrl of the last event of the open sequence
    open: Option<(f64, (f32, f32), bool)>,
}

impl WheelLatch {
    /// takes a wheel event at `time` milliseconds and `position`
    ///
    /// a line or page step is not continuous: it never joins a sequence and closes an open one
    ///
    /// pressing or releasing ctrl ends the sequence, so a plain wheel latched to the page does not carry
    /// a pinch that follows it
    pub fn wheel(&mut self, time: f64, position: (f32, f32), continuous: bool, ctrl: bool) -> Step {
        if !continuous {
            return Step {
                end: self.open.take().map(|(_, at, _)| at),
                phase: ScrollPhase::Moved,
            };
        }
        let continues = self.continues(time, position, ctrl);
        let end = if continues {
            None
        } else {
            self.open.map(|(_, at, _)| at)
        };
        self.open = Some((time, position, ctrl));
        Step {
            end,
            phase: if continues {
                ScrollPhase::Moved
            } else {
                ScrollPhase::Started
            },
        }
    }

    fn continues(&self, time: f64, position: (f32, f32), ctrl: bool) -> bool {
        self.open.is_some_and(|(last, at, was)| {
            was == ctrl && time - last <= IDLE && (time - last <= QUIET || far(at, position) <= DRIFT)
        })
    }

    /// whether a ctrl wheel event continues a ctrl sequence that blit took, wherever the pointer drifted
    ///
    /// such an event keeps being cancelled and sent on, so the page does not zoom halfway through a pinch
    pub fn holds_zoom(&self, time: f64, position: (f32, f32), ctrl: bool) -> bool {
        ctrl && self.continues(time, position, ctrl)
    }

    /// the pointer moved: ends the open sequence once the pointer left the spot it scrolled at and the wheel went quiet
    pub fn moved(&mut self, time: f64, position: (f32, f32)) -> Option<(f32, f32)> {
        let (last, at, _) = self.open?;
        if time - last > QUIET && far(at, position) > DRIFT {
            self.open.take().map(|(_, at, _)| at)
        } else {
            None
        }
    }

    /// the pointer left or the input was cancelled: ends the open sequence
    pub fn end(&mut self) -> Option<(f32, f32)> {
        self.open.take().map(|(_, at, _)| at)
    }
}

fn far(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_is_the_browsers_unless_a_widget_zooms() {
        assert!(leaves_to_browser(true, false));
        assert!(!leaves_to_browser(true, true));
        assert!(!leaves_to_browser(false, false));
        assert!(!leaves_to_browser(false, true));
    }

    const HERE: (f32, f32) = (100.0, 100.0);

    #[test]
    fn pixel_deltas_are_css_pixels_and_do_not_depend_on_the_device_pixel_ratio() {
        // the canvas has `dpr` physical pixels to a css pixel and the page `dpr` to a logical one, so a css
        // pixel is one logical pixel: a browser that scrolls 120 css pixels scrolls the content 120 logical ones
        for dpr in [1.0f64, 2.0, 3.0] {
            // what `Host` computes: physical pixels per css pixel over physical pixels per logical pixel
            let (pixels_per_css, scale) = (dpr, dpr);
            let css = (pixels_per_css / scale) as f32;
            assert_eq!(delta(DELTA_PIXEL, (0.0, 120.0), css, 700.0), ((0.0, 120.0), true));
        }
        // with a page zoom of 1.25 a css pixel is 0.8 logical pixels
        let ((_, y), continuous) = delta(DELTA_PIXEL, (0.0, 100.0), 1.0 / 1.25, 700.0);
        assert!(continuous && (y - 80.0).abs() < 1e-4);
    }

    #[test]
    fn line_and_page_deltas_are_steps() {
        assert_eq!(delta(DELTA_LINE, (0.0, 3.0), 1.0, 700.0), ((0.0, 120.0), false));
        assert_eq!(delta(2, (0.0, 1.0), 1.0, 700.0), ((0.0, 700.0), false));
    }

    #[test]
    fn the_first_event_starts() {
        let step = WheelLatch::default().wheel(0.0, HERE, true, false);
        assert_eq!(step.phase, ScrollPhase::Started);
        assert_eq!(step.end, None);
    }

    #[test]
    fn quick_events_stay_one_sequence() {
        let mut latch = WheelLatch::default();
        latch.wheel(0.0, HERE, true, false);
        for time in [16.0, 40.0, 100.0, 240.0] {
            let step = latch.wheel(time, (101.0, 99.0), true, false);
            assert_eq!(step.phase, ScrollPhase::Moved);
            assert_eq!(step.end, None);
        }
    }

    #[test]
    fn a_pause_starts_a_new_sequence_and_ends_the_old_one() {
        let mut latch = WheelLatch::default();
        latch.wheel(0.0, HERE, true, false);
        latch.wheel(50.0, HERE, true, false);
        let step = latch.wheel(50.0 + IDLE + 1.0, HERE, true, false);
        assert_eq!(step.phase, ScrollPhase::Started);
        assert_eq!(step.end, Some(HERE));
        assert_eq!(latch.wheel(250.0, HERE, true, false).phase, ScrollPhase::Moved);
    }

    #[test]
    fn a_wheel_event_elsewhere_starts_a_new_sequence() {
        let mut latch = WheelLatch::default();
        latch.wheel(0.0, HERE, true, false);
        let step = latch.wheel(120.0, (300.0, 100.0), true, false);
        assert_eq!(step.phase, ScrollPhase::Started);
        assert_eq!(step.end, Some(HERE));
    }

    #[test]
    fn a_pointer_move_during_a_fast_stream_keeps_the_sequence() {
        let mut latch = WheelLatch::default();
        for step in 0..5 {
            latch.wheel(f64::from(step) * 16.0, HERE, true, false);
        }
        assert_eq!(latch.moved(80.0, (200.0, 100.0)), None);
        let step = latch.wheel(96.0, (200.0, 100.0), true, false);
        assert_eq!(step.phase, ScrollPhase::Moved);
        assert_eq!(step.end, None);
        // the same move after a quiet period ends it
        assert_eq!(latch.moved(96.0 + 200.0, (400.0, 100.0)), Some((200.0, 100.0)));
    }
    #[test]
    fn a_pointer_move_ends_the_sequence_and_the_next_event_starts() {
        let mut latch = WheelLatch::default();
        latch.wheel(0.0, HERE, true, false);
        assert_eq!(latch.moved(10.0, (101.0, 101.0)), None);
        assert_eq!(latch.moved(300.0, (200.0, 100.0)), Some(HERE));
        assert_eq!(latch.moved(310.0, (300.0, 100.0)), None);
        let step = latch.wheel(20.0, (200.0, 100.0), true, false);
        assert_eq!(step.phase, ScrollPhase::Started);
        assert_eq!(step.end, None);
    }

    #[test]
    fn line_steps_are_never_a_sequence() {
        let mut latch = WheelLatch::default();
        for time in [0.0, 10.0, 500.0] {
            assert_eq!(
                latch.wheel(time, HERE, false, false),
                Step {
                    end: None,
                    phase: ScrollPhase::Moved
                }
            );
        }
        assert_eq!(latch.moved(600.0, (500.0, 500.0)), None);
    }

    #[test]
    fn a_line_step_closes_a_pixel_sequence() {
        let mut latch = WheelLatch::default();
        latch.wheel(0.0, HERE, true, false);
        assert_eq!(latch.wheel(10.0, HERE, false, false).end, Some(HERE));
        assert_eq!(latch.wheel(20.0, HERE, true, false).phase, ScrollPhase::Started);
    }

    #[test]
    fn a_ctrl_sequence_stays_blits_while_the_pointer_drifts() {
        let mut latch = WheelLatch::default();
        latch.wheel(0.0, HERE, true, true);
        assert!(latch.holds_zoom(50.0, (300.0, 100.0), true));
        assert!(!latch.holds_zoom(50.0, HERE, false));
        // a pause ends it
        assert!(!latch.holds_zoom(IDLE + 1.0, HERE, true));
        // a plain sequence is never a zoom one
        let mut plain = WheelLatch::default();
        plain.wheel(0.0, HERE, true, false);
        assert!(!plain.holds_zoom(10.0, HERE, true));
    }

    #[test]
    fn ctrl_changing_ends_the_sequence() {
        let mut latch = WheelLatch::default();
        latch.wheel(0.0, HERE, true, false);
        let step = latch.wheel(20.0, HERE, true, true);
        assert_eq!(step.phase, ScrollPhase::Started);
        assert_eq!(step.end, Some(HERE));
        let step = latch.wheel(40.0, HERE, true, false);
        assert_eq!((step.phase, step.end), (ScrollPhase::Started, Some(HERE)));
    }

    #[test]
    fn end_closes_once() {
        let mut latch = WheelLatch::default();
        latch.wheel(0.0, HERE, true, false);
        assert_eq!(latch.end(), Some(HERE));
        assert_eq!(latch.end(), None);
    }
}
