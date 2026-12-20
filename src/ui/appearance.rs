//! Light or dark, as the settings say, and the language of the components.

use gpui_kit::component::{Theme, ThemeMode, set_locale};
use gpui_kit::*;

use crate::settings::Appearance;
use crate::state::InkState;

/// Follows the settings.
pub fn init(state: &Entity<InkState>, cx: &mut App) {
    let wanted = |state: &InkState| (state.settings().appearance, state.texts().locale);
    let mut current = wanted(state.read(cx));
    apply(current.0, cx);
    set_locale(current.1);
    cx.observe(state, move |state, cx| {
        let wanted = wanted(state.read(cx));
        if wanted != current {
            current = wanted;
            apply(wanted.0, cx);
            set_locale(wanted.1);
        }
    })
    .detach();
}

/// Follows the system, when the settings say so. Only windows know when it
/// changes.
pub fn follow_system(state: &Entity<InkState>, window: &mut Window) {
    let state = state.clone();
    window
        .observe_window_appearance(move |_, cx| {
            let appearance = state.read(cx).settings().appearance;
            if appearance == Appearance::System {
                apply(appearance, cx);
            }
        })
        .detach();
}

fn apply(appearance: Appearance, cx: &mut App) {
    let mode = match appearance {
        Appearance::System => cx.window_appearance().into(),
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
    };
    Theme::change(mode, None, cx);
}
