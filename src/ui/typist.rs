//! Takes the keyboard while a text is being typed or there is something selected. It
//! goes in whichever window has the focus while drawing, and it cannot be seen: the
//! text is painted along with the strokes.

use std::ops::Range;

use gpui_kit::*;

use crate::actions;
use crate::drawing::typing::{Move, Typing};
use crate::state::InkState;

actions!(
    typing,
    [
        NewLine, Backspace, Delete, Left, Right, Up, Down, Home, End, Paste, EditText
    ]
);

/// Moves what is selected this many pixels.
#[derive(Action, Clone, Debug, PartialEq)]
#[action(namespace = typing, no_json)]
struct Nudge(i8, i8);

/// While typing.
const CONTEXT: &str = "Typing";
/// While there is something selected.
const SELECTING: &str = "Selecting";

/// After the rest of the keys of the app, to come before them.
pub fn bind_keys(cx: &mut App) {
    let paste = if cfg!(target_os = "macos") {
        "cmd-v"
    } else {
        "ctrl-v"
    };
    cx.bind_keys([
        KeyBinding::new("enter", NewLine, Some(CONTEXT)),
        KeyBinding::new("shift-enter", NewLine, Some(CONTEXT)),
        KeyBinding::new("backspace", Backspace, Some(CONTEXT)),
        KeyBinding::new("shift-backspace", Backspace, Some(CONTEXT)),
        KeyBinding::new("delete", Delete, Some(CONTEXT)),
        KeyBinding::new("left", Left, Some(CONTEXT)),
        KeyBinding::new("right", Right, Some(CONTEXT)),
        KeyBinding::new("up", Up, Some(CONTEXT)),
        KeyBinding::new("down", Down, Some(CONTEXT)),
        KeyBinding::new("home", Home, Some(CONTEXT)),
        KeyBinding::new("end", End, Some(CONTEXT)),
        KeyBinding::new(paste, Paste, Some(CONTEXT)),
        KeyBinding::new("enter", EditText, Some(SELECTING)),
        KeyBinding::new("backspace", actions::Delete, Some(SELECTING)),
    ]);
    for (key, far, x, y) in [
        ("left", "shift-left", -1, 0),
        ("right", "shift-right", 1, 0),
        ("up", "shift-up", 0, -1),
        ("down", "shift-down", 0, 1),
    ] {
        cx.bind_keys([
            KeyBinding::new(key, Nudge(x, y), Some(SELECTING)),
            KeyBinding::new(far, Nudge(10 * x, 10 * y), Some(SELECTING)),
        ]);
    }
}

pub struct Typist {
    state: Entity<InkState>,
    focus: FocusHandle,
    _observe_state: Subscription,
}

impl Typist {
    pub fn new(state: Entity<InkState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut before = (false, 0);
        let _observe_state = cx.observe_in(&state, window, move |this, state, window, cx| {
            let state = state.read(cx);
            let now = (state.typing().is_some(), state.selected_count());
            let has_changed = std::mem::replace(&mut before, now) != now;
            let takes_focus = match now {
                // Also after clicking on a button, such as the one of another color.
                (true, _) => true,
                (false, 0) => false,
                // But the buttons can be reached with the keyboard.
                (false, _) => has_changed || !window.last_input_was_keyboard(),
            };
            let is_focused = this.focus.is_focused(window);
            if takes_focus && !is_focused {
                window.focus(&this.focus, cx);
            } else if now == (false, 0) && is_focused {
                window.blur(cx);
            }
            if has_changed {
                cx.notify();
            }
        });
        Self {
            state,
            focus: cx.focus_handle(),
            _observe_state,
        }
    }

    fn typing<'a>(&self, cx: &'a App) -> Option<&'a Typing> {
        self.state.read(cx).typing()
    }

    fn edit(&self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Typing)) {
        self.state.update(cx, |state, cx| state.edit_text(cx, edit));
    }

    fn insert(&self, text: &str, cx: &mut Context<Self>) {
        self.edit(cx, |typing| {
            typing.insert(None, text);
        });
    }

    fn move_caret(&self, to: Move, cx: &mut Context<Self>) {
        self.edit(cx, |typing| typing.move_caret(to));
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        if let Some(text) = text {
            self.insert(&text, cx);
        }
    }
}

/// The positions of the system are in units of UTF-16.
fn to_utf16(text: &str, range: Range<usize>) -> Range<usize> {
    let count = |index| text[..index].encode_utf16().count();
    count(range.start)..count(range.end)
}

fn from_utf16(text: &str, range: Range<usize>) -> Range<usize> {
    let index = |units| {
        let mut before = 0;
        let mut letters = text.char_indices();
        let letter = letters.find(|(_, letter)| {
            before += letter.len_utf16();
            before > units
        });
        letter.map_or(text.len(), |(index, _)| index)
    };
    index(range.start)..index(range.end)
}

impl EntityInputHandler for Typist {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let text = self.typing(cx)?.content();
        let range = from_utf16(text, range);
        let range = range.start..range.end.max(range.start);
        *adjusted = Some(to_utf16(text, range.clone()));
        Some(text[range].into())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let typing = self.typing(cx)?;
        Some(UTF16Selection {
            range: to_utf16(typing.content(), typing.caret()..typing.caret()),
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, cx: &mut Context<Self>) -> Option<Range<usize>> {
        let typing = self.typing(cx)?;
        Some(to_utf16(typing.content(), typing.marked()?))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, Typing::unmark);
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(cx, |typing| {
            let range = range.map(|range| from_utf16(typing.content(), range));
            typing.insert(range, text);
        });
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(cx, |typing| {
            let range = range.map(|range| from_utf16(typing.content(), range));
            let caret = selected.map(|selected| from_utf16(text, selected).end);
            typing.compose(range, text, caret);
        });
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        // The text is in another window, so input methods open next to this one.
        Some(bounds)
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl Render for Typist {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let focus = self.focus.clone();
        let context = match self.typing(cx) {
            Some(_) => CONTEXT,
            None => SELECTING,
        };
        div()
            .id("typist")
            .absolute()
            .size_0()
            .key_context(context)
            .track_focus(&self.focus)
            .tab_stop(false)
            .on_action(cx.listener(|this, _: &NewLine, _, cx| this.insert("\n", cx)))
            .on_action(cx.listener(|this, _: &Backspace, _, cx| {
                this.edit(cx, |typing| typing.delete(false));
            }))
            .on_action(cx.listener(|this, _: &Delete, _, cx| {
                this.edit(cx, |typing| typing.delete(true));
            }))
            .on_action(cx.listener(|this, _: &Left, _, cx| this.move_caret(Move::Left, cx)))
            .on_action(cx.listener(|this, _: &Right, _, cx| this.move_caret(Move::Right, cx)))
            .on_action(cx.listener(|this, _: &Up, _, cx| this.move_caret(Move::Up, cx)))
            .on_action(cx.listener(|this, _: &Down, _, cx| this.move_caret(Move::Down, cx)))
            .on_action(cx.listener(|this, _: &Home, _, cx| this.move_caret(Move::Home, cx)))
            .on_action(cx.listener(|this, _: &End, _, cx| this.move_caret(Move::End, cx)))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(|this, _: &EditText, _, cx| {
                this.state.update(cx, |state, cx| state.type_selected(cx));
            }))
            .on_action(cx.listener(|this, &Nudge(x, y): &Nudge, _, cx| {
                let by = point(px(x.into()), px(y.into()));
                this.state.update(cx, |state, cx| state.nudge(by, cx));
            }))
            .child(canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    if this.read(cx).typing(cx).is_some() {
                        let handler = ElementInputHandler::new(bounds, this.clone());
                        window.handle_input(&focus, handler, cx);
                    }
                },
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::{from_utf16, to_utf16};

    #[test]
    fn positions_survive_being_converted() {
        let text = "añ😀b";
        for (bytes, units) in [(0..1, 0..1), (1..3, 1..2), (3..7, 2..4), (7..8, 4..5)] {
            assert_eq!(to_utf16(text, bytes.clone()), units);
            assert_eq!(from_utf16(text, units), bytes);
        }
        assert_eq!(from_utf16(text, 5..99), 8..8);
    }
}
