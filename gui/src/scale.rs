/// user controlled scales applied on top of the operating system scale factor
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scales {
    /// enlarges everything and is multiplied with the operating system scale factor
    pub zoom: f32,
    /// enlarges only text before shaping so measurements grow and layout reflows
    pub text: f32,
}

impl Scales {
    pub const IDENTITY: Self = Self { zoom: 1.0, text: 1.0 };

    pub const fn new(zoom: f32, text: f32) -> Self {
        Self { zoom, text }
    }

    /// physical pixels per logical unit
    pub fn physical(self, os_scale: f32) -> f32 {
        os_scale * self.zoom
    }

    /// replaces non finite or non positive values with 1 and limits both to `min..=max`
    pub fn sanitized(self, min: f32, max: f32) -> Self {
        let fix = |value: f32| {
            if value.is_finite() && value > 0.0 {
                value.clamp(min, max)
            } else {
                1.0
            }
        };
        Self {
            zoom: fix(self.zoom),
            text: fix(self.text),
        }
    }
}

impl Default for Scales {
    fn default() -> Self {
        Self::IDENTITY
    }
}
