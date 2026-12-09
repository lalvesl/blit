//! where the widgets put video, which the host turns into `<video>` elements

use blit::{Corners, LogicalRect};
use blit_gui::{
    image::ImageFit,
    video::{VideoHandle, VideoMode},
};

/// a video as the widget painted it in the current frame
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Placement {
    pub video: VideoHandle,
    pub area: LogicalRect,
    /// the part of the area that is visible, `None` when clipped away entirely
    pub clip: Option<Clip>,
    pub fit: ImageFit,
    pub mode: VideoMode,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Clip {
    pub rect: LogicalRect,
    pub radius: Corners<f32>,
}

/// the clips in force while painting, nested ones intersected
#[derive(Debug, Default)]
pub(crate) struct Clips {
    stack: Vec<Option<Clip>>,
}

impl Clips {
    pub fn push(&mut self, area: LogicalRect, radius: Corners<f32>) {
        let clip = match self.stack.last() {
            None => Some(Clip { rect: area, radius }),
            Some(None) => None,
            Some(Some(parent)) => parent.rect.intersection(area).map(|rect| Clip {
                rect,
                // the corners of the inner clip only show where it was not cut by the outer one
                radius: if rect == area { radius } else { parent.radius },
            }),
        };
        self.stack.push(clip);
    }

    pub fn pop(&mut self) {
        self.stack.pop();
    }

    pub fn clear(&mut self) {
        self.stack.clear();
    }

    /// the visible part of `area`
    pub fn visible(&self, area: LogicalRect) -> Option<Clip> {
        match self.stack.last() {
            None => Some(Clip {
                rect: area,
                radius: Corners::all(0.0),
            }),
            Some(clip) => {
                let clip = (*clip)?;
                let rect = clip.rect.intersection(area)?;
                Some(Clip {
                    rect,
                    radius: if rect == clip.rect {
                        clip.radius
                    } else {
                        Corners::all(0.0)
                    },
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RADIUS: Corners<f32> = Corners {
        top_left: 8.0,
        top_right: 8.0,
        bottom_right: 8.0,
        bottom_left: 8.0,
    };

    #[test]
    fn unclipped_area_is_visible_whole() {
        let clips = Clips::default();
        let area = LogicalRect::new(10.0, 10.0, 100.0, 50.0);
        assert_eq!(clips.visible(area).unwrap().rect, area);
    }

    #[test]
    fn nested_clips_intersect() {
        let mut clips = Clips::default();
        clips.push(LogicalRect::new(0.0, 0.0, 100.0, 100.0), Corners::all(0.0));
        clips.push(LogicalRect::new(50.0, 50.0, 100.0, 100.0), Corners::all(0.0));
        let visible = clips.visible(LogicalRect::new(0.0, 0.0, 200.0, 200.0)).unwrap();
        assert_eq!(visible.rect, LogicalRect::new(50.0, 50.0, 50.0, 50.0));
        clips.pop();
        let visible = clips.visible(LogicalRect::new(0.0, 0.0, 200.0, 200.0)).unwrap();
        assert_eq!(visible.rect, LogicalRect::new(0.0, 0.0, 100.0, 100.0));
    }

    #[test]
    fn area_outside_the_clip_is_hidden() {
        let mut clips = Clips::default();
        clips.push(LogicalRect::new(0.0, 0.0, 10.0, 10.0), Corners::all(0.0));
        assert_eq!(clips.visible(LogicalRect::new(20.0, 20.0, 5.0, 5.0)), None);
        clips.push(LogicalRect::new(0.0, 0.0, 5.0, 5.0), Corners::all(0.0));
        assert_eq!(
            clips
                .visible(LogicalRect::new(0.0, 0.0, 5.0, 5.0))
                .map(|clip| clip.rect.width),
            Some(5.0)
        );
        clips.push(LogicalRect::new(100.0, 100.0, 5.0, 5.0), Corners::all(0.0));
        assert_eq!(clips.visible(LogicalRect::new(0.0, 0.0, 200.0, 200.0)), None);
    }

    #[test]
    fn rounded_corners_are_kept_where_the_clip_is_the_visible_edge() {
        let mut clips = Clips::default();
        clips.push(LogicalRect::new(0.0, 0.0, 100.0, 100.0), RADIUS);
        let inside = clips.visible(LogicalRect::new(0.0, 0.0, 100.0, 100.0)).unwrap();
        assert_eq!(inside.radius, RADIUS);
        let cut = clips.visible(LogicalRect::new(10.0, 10.0, 20.0, 20.0)).unwrap();
        assert_eq!(cut.radius, Corners::all(0.0));
        let larger = clips.visible(LogicalRect::new(-10.0, -10.0, 200.0, 200.0)).unwrap();
        assert_eq!(larger.radius, RADIUS);
    }

    #[test]
    fn a_cut_inner_clip_keeps_the_outer_corners() {
        let mut clips = Clips::default();
        clips.push(LogicalRect::new(0.0, 0.0, 100.0, 100.0), RADIUS);
        clips.push(LogicalRect::new(-50.0, -50.0, 200.0, 200.0), Corners::all(0.0));
        let visible = clips.visible(LogicalRect::new(0.0, 0.0, 100.0, 100.0)).unwrap();
        assert_eq!(visible.radius, RADIUS);
    }
}
