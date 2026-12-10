use blit::input::{Key, Modifiers};
use blit_gui::scale::Scales;

/// keyboard bindings that drive [`Scales::zoom`]
///
/// ctrl with `=` or `+` zooms in, `-` zooms out and `0` resets
/// set [`enabled`](Self::enabled) to false to handle zoom in the application
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomControls {
    pub enabled: bool,
    /// added to the zoom by one key press
    pub step: f32,
    pub min: f32,
    pub max: f32,
}

impl ZoomControls {
    pub const DEFAULT: Self = Self {
        enabled: true,
        step: 0.25,
        min: 0.5,
        max: 4.0,
    };

    /// returns the scales after `key` or none when the key is not a zoom binding
    pub fn apply(&self, scales: Scales, key: Key, modifiers: Modifiers) -> Option<Scales> {
        if !self.enabled || !modifiers.contains(Modifiers::CONTROL) {
            return None;
        }
        let zoom = match key {
            Key::Character('+' | '=') => scales.zoom + self.step,
            Key::Character('-') => scales.zoom - self.step,
            Key::Character('0') => 1.0,
            _ => return None,
        };
        Some(Scales {
            zoom: zoom.clamp(self.min, self.max),
            ..scales
        })
    }
}

impl Default for ZoomControls {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONTROL: Modifiers = Modifiers::CONTROL;

    #[test]
    fn keys_step_clamp_and_reset_zoom() {
        let controls = ZoomControls::DEFAULT;
        let scales = Scales::new(1.0, 1.5);
        let press = |scales, key| controls.apply(scales, key, CONTROL);
        let zoomed = press(scales, Key::Character('=')).unwrap();
        assert_eq!(zoomed, Scales::new(1.25, 1.5));
        assert_eq!(press(zoomed, Key::Character('+')).unwrap().zoom, 1.5);
        assert_eq!(press(zoomed, Key::Character('-')).unwrap().zoom, 1.0);
        assert_eq!(press(zoomed, Key::Character('0')).unwrap(), Scales::new(1.0, 1.5));
        let mut scales = Scales::IDENTITY;
        for _ in 0..40 {
            scales = press(scales, Key::Character('-')).unwrap();
        }
        assert_eq!(scales.zoom, 0.5);
        for _ in 0..40 {
            scales = press(scales, Key::Character('=')).unwrap();
        }
        assert_eq!(scales.zoom, 4.0);
    }

    #[test]
    fn ignored_without_control_or_when_disabled() {
        let scales = Scales::IDENTITY;
        let controls = ZoomControls::DEFAULT;
        assert_eq!(controls.apply(scales, Key::Character('='), Modifiers::NONE), None);
        assert_eq!(controls.apply(scales, Key::Character('a'), CONTROL), None);
        assert_eq!(controls.apply(scales, Key::Enter, CONTROL), None);
        let disabled = ZoomControls {
            enabled: false,
            ..controls
        };
        assert_eq!(disabled.apply(scales, Key::Character('='), CONTROL), None);
        let custom = ZoomControls {
            step: 0.5,
            max: 1.25,
            ..controls
        };
        assert_eq!(custom.apply(scales, Key::Character('='), CONTROL).unwrap().zoom, 1.25);
    }
}
