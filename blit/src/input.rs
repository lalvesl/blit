use alloc::string::String;

use crate::{Action, Id, Point, Preferences, Rect};

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Input<T> {
    #[default]
    None,
    MouseDown {
        position: Point<T>,
        button: MouseButton,
        modifiers: Modifiers,
    },
    MouseUp {
        position: Point<T>,
        button: MouseButton,
        modifiers: Modifiers,
        leave: bool,
    },
    MouseMove {
        position: Point<T>,
        modifiers: Modifiers,
    },
    MouseLeave,
    Touch {
        id: u64,
        position: Point<T>,
        phase: TouchPhase,
    },
    /// cancels all mouse and touch sequences
    Cancel,
    Scroll {
        position: Point<T>,
        delta: Point<f32>,
        modifiers: Modifiers,
        continuous: bool,
        phase: ScrollPhase,
    },
    Text(String),
    /// the text an input method is composing, replacing any previous composition
    ///
    /// an empty `text` ends the composition. committed text arrives as [`Input::Text`].
    Composition {
        text: String,
        /// the caret or selected byte range within `text`
        cursor: Option<(usize, usize)>,
    },
    Key(KeyInput),
    /// assistive technology asks the node to act, see [`Semantics`](crate::Semantics)
    Action {
        node: Id,
        action: Action,
    },
    /// replaces the system preferences from this frame on
    Preferences(Preferences),
}

/// what kind of keyboard a text input wants, for hosts that can adapt
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputMode {
    #[default]
    Text,
    /// digits and a decimal separator
    Decimal,
    /// digits only
    Numeric,
    Telephone,
    Email,
    Url,
    Search,
}

/// the focused text input's needs from the host, set while it builds
#[derive(Clone, Debug, PartialEq)]
pub struct TextInputRequest<T> {
    /// the requesting node, which changes when focus moves to another input
    pub id: Id,
    /// the caret, where an input method places its candidate window
    pub caret: Rect<T>,
    pub mode: InputMode,
    /// the text is secret, so no input method learning or suggestions
    pub password: bool,
    /// the edited text, empty for a password, for hosts that mirror it into a native text field
    pub value: String,
    /// the selected byte range of `value`, equal ends for a caret
    pub selection: (usize, usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchPhase {
    Down,
    Move,
    Up,
    /// aborts this contact and any gesture that depends on it
    Cancel,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollPhase {
    Started,
    #[default]
    Moved,
    Ended,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyInput {
    pub key: Key,
    pub modifiers: Modifiers,
    pub pressed: bool,
    pub repeat: bool,
}

impl KeyInput {
    pub const fn new(key: Key) -> Self {
        Self {
            key,
            modifiers: Modifiers::NONE,
            pressed: true,
            repeat: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Character(char),
    Backspace,
    Delete,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Enter,
    Tab,
    Escape,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Function(u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers(u8);

impl Modifiers {
    pub const ALT: Self = Self(1 << 2);
    pub const CONTROL: Self = Self(1 << 1);
    pub const NONE: Self = Self(0);
    pub const SHIFT: Self = Self(1 << 0);
    pub const SUPER: Self = Self(1 << 3);

    pub const fn new(shift: bool, control: bool, alt: bool, super_key: bool) -> Self {
        let mut bits = 0;
        if shift {
            bits |= Self::SHIFT.0;
        }
        if control {
            bits |= Self::CONTROL.0;
        }
        if alt {
            bits |= Self::ALT.0;
        }
        if super_key {
            bits |= Self::SUPER.0;
        }
        Self(bits)
    }

    pub const fn contains(self, modifiers: Self) -> bool {
        self.0 & modifiers.0 == modifiers.0
    }

    pub const fn shift(self) -> bool {
        self.contains(Self::SHIFT)
    }

    pub const fn control(self) -> bool {
        self.contains(Self::CONTROL)
    }

    pub const fn alt(self) -> bool {
        self.contains(Self::ALT)
    }

    pub const fn super_key(self) -> bool {
        self.contains(Self::SUPER)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MouseButton {
    #[default]
    Primary,
    Secondary,
    Middle,
    Back,
    Forward,
    Other(u16),
}
