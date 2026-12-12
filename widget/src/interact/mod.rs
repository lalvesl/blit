pub mod action;
pub mod drag;
pub mod focus;
pub mod keyboard;
pub mod pinch;
pub mod press;
pub mod scroll;
pub mod track;

/// reports the action assistive technology asked of this widget
pub fn action() -> action::Interact {
    action::Interact
}

pub fn press() -> press::Interact {
    press::Interact::new()
}

pub fn drag() -> drag::Interact {
    drag::Interact::new()
}

pub fn focus() -> focus::Interact {
    focus::Interact
}

/// handles routed keyboard and text input, claiming it when `handler` returns `Some`
///
/// return an action and apply it during the build.
/// use [`keyboard::Interact::require_focus`] to require this widget to have focus.
pub fn keyboard<F: keyboard::Handler>(handler: F) -> keyboard::Interact<F> {
    keyboard::Interact::new(handler)
}

/// zoom and pan from two fingers or ctrl and wheel, see [`pinch::Interact`]
pub fn pinch() -> pinch::Interact {
    pinch::Interact::new()
}

pub fn scroll() -> scroll::Interact {
    scroll::Interact::new()
}

/// follows every move of the pointer over this widget, see [`track::Interact`]
pub fn track() -> track::Interact {
    track::Interact
}
