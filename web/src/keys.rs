use blit::input::{Key, Modifiers};

/// the keys the desktop loop passes on, by their `KeyboardEvent.key`
pub fn key(name: &str) -> Option<Key> {
    let mut chars = name.chars();
    if let (Some(character), None) = (chars.next(), chars.next()) {
        return Some(Key::Character(character));
    }
    Some(match name {
        "Backspace" => Key::Backspace,
        "Delete" => Key::Delete,
        "ArrowLeft" => Key::ArrowLeft,
        "ArrowRight" => Key::ArrowRight,
        "ArrowUp" => Key::ArrowUp,
        "ArrowDown" => Key::ArrowDown,
        "Enter" => Key::Enter,
        "Tab" => Key::Tab,
        "Escape" => Key::Escape,
        "Home" => Key::Home,
        "End" => Key::End,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        "Insert" => Key::Insert,
        _ => {
            let number = name.strip_prefix('F')?.parse::<u8>().ok()?;
            Key::Function((1..=12).contains(&number).then_some(number)?)
        }
    })
}

/// browser modifiers as blit modifiers
///
/// widgets bind shortcuts to control, so on apple platforms command takes its place
pub fn modifiers(shift: bool, control: bool, alt: bool, meta: bool, apple: bool) -> Modifiers {
    if apple {
        Modifiers::new(shift, control || meta, alt, false)
    } else {
        Modifiers::new(shift, control, alt, meta)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn maps_named_and_character_keys() {
        assert_eq!(key("a"), Some(Key::Character('a')));
        assert_eq!(key(" "), Some(Key::Character(' ')));
        assert_eq!(key("é"), Some(Key::Character('é')));
        assert_eq!(key("ArrowLeft"), Some(Key::ArrowLeft));
        assert_eq!(key("F12"), Some(Key::Function(12)));
        assert_eq!(key("F13"), None);
        assert_eq!(key("Shift"), None);
        assert_eq!(key("Unidentified"), None);
        assert_eq!(key("Process"), None);
    }

    #[test]
    fn command_acts_as_control_on_apple_platforms() {
        assert_eq!(modifiers(false, false, false, true, true), Modifiers::CONTROL);
        assert_eq!(
            modifiers(true, false, true, false, true),
            Modifiers::new(true, false, true, false)
        );
        assert_eq!(modifiers(false, false, false, true, false), Modifiers::SUPER);
    }
}
