//! Global actions and in-window keyboard shortcuts.
//!
//! The system-wide shortcut is NOT here but in `hotkey.rs`: GPUI only receives
//! keys while its window has focus.

use gpui_kit::*;

use crate::state::InkState;

actions!(
    gis,
    [
        Dismiss, Quit, Undo, Redo, Clear, Delete, SelectAll, Duplicate
    ]
);

const MACOS: bool = cfg!(target_os = "macos");
pub const UNDO_KEYS: &str = if MACOS { "cmd-z" } else { "ctrl-z" };
pub const REDO_KEYS: &str = if MACOS { "cmd-y" } else { "ctrl-y" };
pub const REDO_ALT_KEYS: &str = if MACOS { "cmd-shift-z" } else { "ctrl-shift-z" };

const SELECT_ALL_KEYS: &str = if MACOS { "cmd-a" } else { "ctrl-a" };
const DUPLICATE_KEYS: &str = if MACOS { "cmd-d" } else { "ctrl-d" };

/// Before [`gpui_kit::init`], so that the keys of the text fields come first.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(UNDO_KEYS, Undo, None),
        KeyBinding::new(REDO_KEYS, Redo, None),
        KeyBinding::new(REDO_ALT_KEYS, Redo, None),
        KeyBinding::new("delete", Delete, None),
        KeyBinding::new(SELECT_ALL_KEYS, SelectAll, None),
        KeyBinding::new(DUPLICATE_KEYS, Duplicate, None),
    ]);
}

/// Actions belong to the whole app, not to a view, so that they respond the
/// same whether the overlay or the toolbar has focus.
pub fn init(state: &Entity<InkState>, cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Dismiss, None)]);

    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action({
        let state = state.clone();
        // Closes the open panel, the settings or, if there is nothing open, the
        // app. Before that, a text is finished and what is selected no longer is.
        move |_: &Dismiss, cx| {
            if state.read(cx).panel().is_some() {
                state.update(cx, |state, cx| state.close_panel(cx));
            } else if state.read(cx).is_settings_open() {
                state.update(cx, |state, cx| state.close_settings(cx));
            } else if state.read(cx).typing().is_some() {
                state.update(cx, |state, cx| state.finish_text(cx));
            } else if state.read(cx).selected_count() > 0 {
                state.update(cx, |state, cx| state.deselect(cx));
            } else {
                cx.quit();
            }
        }
    });
    on_state_action(state, cx, |state, _: &Undo, cx| state.undo(cx));
    on_state_action(state, cx, |state, _: &Redo, cx| state.redo(cx));
    on_state_action(state, cx, |state, _: &Clear, cx| {
        state.delete_selected_or_all(cx)
    });
    on_state_action(state, cx, |state, _: &Delete, cx| state.delete(cx));
    on_state_action(state, cx, |state, _: &SelectAll, cx| state.select_all(cx));
    on_state_action(state, cx, |state, _: &Duplicate, cx| state.duplicate(cx));
}

fn on_state_action<A: Action>(
    state: &Entity<InkState>,
    cx: &mut App,
    handle: impl Fn(&mut InkState, &A, &mut Context<InkState>) + 'static,
) {
    let state = state.clone();
    cx.on_action(move |action: &A, cx| state.update(cx, |state, cx| handle(state, action, cx)));
}
