//! the user's preferences, read from media queries and kept up to date

use blit::{ColorScheme, Contrast, Preferences, input::Input};
use web_sys::{Event, MediaQueryList, Window};

use crate::{events::listen, host::Shared};

const QUERIES: [&str; 5] = [
    "(prefers-reduced-motion: reduce)",
    "(prefers-color-scheme: dark)",
    "(prefers-color-scheme: light)",
    "(forced-colors: active)",
    "(prefers-contrast: more)",
];

fn query(window: &Window, query: &str) -> Option<MediaQueryList> {
    window.match_media(query).ok().flatten()
}

fn matches(window: &Window, name: &str) -> bool {
    query(window, name).is_some_and(|list| list.matches())
}

/// what the browser reports now, the text scale is left to the browser's own zoom
fn read(window: &Window) -> Preferences {
    let [reduced, dark, light, forced, more] = QUERIES.map(|name| matches(window, name));
    Preferences {
        reduced_motion: reduced,
        color_scheme: match (dark, light) {
            (true, _) => ColorScheme::Dark,
            (false, true) => ColorScheme::Light,
            _ => ColorScheme::NoPreference,
        },
        contrast: match (forced, more) {
            (true, _) => Contrast::Forced,
            (false, true) => Contrast::More,
            _ => Contrast::Normal,
        },
        text_scale: 1.0,
    }
}

/// sends the preferences with the first frame, and again from every change of a query
pub fn attach(host: &Shared) {
    let window = host.borrow().window.clone();
    host.borrow_mut().inputs.push(Input::Preferences(read(&window)));
    for name in QUERIES {
        let Some(list) = query(&window, name) else { continue };
        listen::<Event>(&list, "change", host, |host, _| {
            let preferences = read(&host.window);
            host.push_input(Input::Preferences(preferences));
        });
        host.borrow_mut().queries.push(list);
    }
}
