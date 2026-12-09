/// the user's system level preferences, delivered by the host as [`Input::Preferences`](crate::input::Input::Preferences)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preferences {
    /// the user asked for less motion, springs and tweens settle immediately unless essential
    pub reduced_motion: bool,
    pub color_scheme: ColorScheme,
    pub contrast: Contrast,
    /// multiplier for text sizes where `1.0` is the system default
    pub text_scale: f32,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            reduced_motion: false,
            color_scheme: ColorScheme::NoPreference,
            contrast: Contrast::Normal,
            text_scale: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorScheme {
    Light,
    Dark,
    #[default]
    NoPreference,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Contrast {
    #[default]
    Normal,
    /// the user asked for more contrast
    More,
    /// the system overrides app colors, as with forced colors or a high contrast theme
    Forced,
}
