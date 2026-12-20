//! Drawing surface painted with GPUI. Fills the whole window, turns mouse input
//! into strokes and paints them.
//!
//! Windows has its own, more responsive, in `direct2d`; there, this one is only
//! used by the tests.
//!
//! The stroke in progress is repainted every frame and has to keep up with the
//! mouse, so finished strokes live in a separate, cached view: their cost goes
//! unnoticed no matter how many there are.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::*;

use crate::drawing::pen::PenSetting;
use crate::drawing::selection::Cursor;
use crate::drawing::stroke::{DragMode, PressMode, Stroke};
use crate::drawing::tools::Tool;
use crate::drawing::typing::Typing;
use crate::state::InkState;
use crate::ui::stroke::{Pieces, build, paint};
use crate::ui::typist::Typist;
use crate::ui::wheel::Wheel;

pub struct Canvas {
    state: Entity<InkState>,
    finished: Entity<FinishedStrokes>,
    typist: Entity<Typist>,
    wheel: Wheel,
    /// On the canvas while drawing, to know about the space bar.
    focus: FocusHandle,
    is_space_down: bool,
    cursor: Cursor,
    _observe_state: Subscription,
}

impl Canvas {
    pub fn new(state: Entity<InkState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let _observe_state = cx.observe_in(&state, window, |_, state, window, cx| {
            // With the pointer, clicks go through to the apps below. GPUI only
            // implements this on Wayland; elsewhere it has no effect.
            let pointer = state.read(cx).tool() == Tool::Pointer;
            window.set_input_region(pointer.then_some(&[]));
            cx.notify();
        });
        Self {
            finished: cx.new(|cx| FinishedStrokes::new(state.clone(), cx)),
            typist: cx.new(|cx| Typist::new(state.clone(), window, cx)),
            state,
            wheel: Wheel::default(),
            focus: cx.focus_handle(),
            is_space_down: false,
            cursor: Cursor::default(),
            _observe_state,
        }
    }
}

impl Render for Canvas {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.clone();
        let spotlight = {
            let state = state.clone();
            canvas(
                |_, _, _| {},
                move |_, _, window, cx| {
                    let state = state.read(cx);
                    let finished = state.strokes().map(|stroke| &**stroke);
                    let spotlights = finished.chain(state.current_stroke());
                    let spotlights = spotlights.filter(|stroke| stroke.is_spotlight());
                    if let Some(stroke) = spotlights.filter(|stroke| !stroke.is_empty()).last() {
                        paint(&build(stroke), window, cx);
                    }
                },
            )
        };

        div()
            .id("canvas")
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .cursor(cursor_style(self.cursor))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, _| {
                this.is_space_down |= event.keystroke.key == "space";
            }))
            .on_key_up(cx.listener(|this, event: &KeyUpEvent, _, _| {
                this.is_space_down &= event.keystroke.key != "space";
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    // In case it was released without the event reaching us. If
                    // not, it repeats.
                    this.is_space_down = false;
                    // Not Ctrl on macOS, where it means a right click.
                    let erase = event.modifiers.secondary(cx);
                    let mode = PressMode {
                        erase,
                        extend: erase || event.modifiers.shift,
                        is_double: event.click_count == 2,
                    };
                    this.state
                        .update(cx, |state, cx| state.press(event.position, mode, cx));
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let is_moving = this.is_space_down;
                this.state.update(cx, |state, cx| {
                    if event.pressed_button == Some(MouseButton::Left) {
                        let mode = DragMode {
                            constrain: event.modifiers.shift,
                            from_center: event.modifiers.alt,
                            is_moving,
                        };
                        state.drag(event.position, mode, cx);
                    } else {
                        // In case the button was released without the event
                        // reaching us.
                        state.release(cx);
                    }
                });
                let state = this.state.read(cx);
                let cursor = match state.tool() {
                    _ if state.is_pressed() => this.cursor,
                    Tool::Text => Cursor::Text,
                    Tool::Select => {
                        let strokes = state.strokes().map(|stroke| &**stroke);
                        Cursor::at(event.position, state.frame().as_ref(), strokes)
                    }
                    _ => Cursor::Arrow,
                };
                if this.cursor != cursor {
                    this.cursor = cursor;
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.state.update(cx, |state, cx| state.release(cx));
                }),
            )
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let notches = this.wheel.notches(event.delta);
                if notches != 0 {
                    let keys = event.modifiers;
                    let setting = PenSetting::of_wheel(keys.secondary(cx), keys.shift);
                    this.state.update(cx, |state, cx| {
                        state.step(setting, notches, Some(event.position), cx);
                    });
                }
            }))
            .child(spotlight.absolute().inset_0().size_full())
            .child(
                self.finished
                    .clone()
                    .cached(StyleRefinement::default().absolute().inset_0().size_full()),
            )
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, cx| {
                        let state = state.read(cx);
                        let current = state.current_stroke();
                        let current = current.filter(|stroke| !stroke.is_spotlight());
                        let typing = state.typing().into_iter().flat_map(Typing::strokes);
                        let sample = state
                            .sample()
                            .and_then(|sample| state.tool().sample(sample, state.pen()));
                        let strokes = typing.map(|stroke| &**stroke).chain(current);
                        let frame = state.frame().map(|frame| frame.strokes());
                        let area = state.area();
                        let strokes = strokes.chain(frame.iter().flatten()).chain(&area);
                        let strokes = strokes.chain(&sample).map(build);
                        for pieces in strokes.collect::<Vec<_>>() {
                            paint(&pieces, window, cx);
                        }
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .child(self.typist.clone())
    }
}

fn cursor_style(cursor: Cursor) -> CursorStyle {
    match cursor {
        Cursor::Arrow => CursorStyle::Arrow,
        Cursor::Text => CursorStyle::IBeam,
        Cursor::Move => CursorStyle::OpenHand,
        Cursor::LeftRight => CursorStyle::ResizeLeftRight,
        Cursor::UpDown => CursorStyle::ResizeUpDown,
        Cursor::TopLeftBottomRight => CursorStyle::ResizeUpLeftDownRight,
        Cursor::TopRightBottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

struct FinishedStrokes {
    /// With their geometry, which takes longer to compute than to paint.
    strokes: Vec<(Arc<Stroke>, Pieces)>,
    _observe_state: Subscription,
}

impl FinishedStrokes {
    fn new(state: Entity<InkState>, cx: &mut Context<Self>) -> Self {
        let mut painted = state.read(cx).revisions();
        let _observe_state = cx.observe(&state, move |this: &mut Self, state, cx| {
            let state = state.read(cx);
            if painted != state.revisions() {
                painted = state.revisions();
                this.set_strokes(state.strokes());
                cx.notify();
            }
        });
        Self {
            strokes: Vec::new(),
            _observe_state,
        }
    }

    fn set_strokes<'a>(&mut self, strokes: impl Iterator<Item = &'a Arc<Stroke>>) {
        let mut known: HashMap<_, _> = std::mem::take(&mut self.strokes)
            .into_iter()
            .map(|(stroke, pieces)| (Arc::as_ptr(&stroke), (stroke, pieces)))
            .collect();
        self.strokes = strokes
            // Below the rest, so it is painted apart.
            .filter(|stroke| !stroke.is_spotlight())
            .map(|stroke| {
                known
                    .remove(&Arc::as_ptr(stroke))
                    .unwrap_or_else(|| (stroke.clone(), build(stroke)))
            })
            .collect();
    }
}

impl Render for FinishedStrokes {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, cx| {
                // Painting needs the whole context.
                let strokes = this.update(cx, |this, _| std::mem::take(&mut this.strokes));
                for (_, pieces) in &strokes {
                    paint(pieces, window, cx);
                }
                this.update(cx, |this, _| this.strokes = strokes);
            },
        )
        .size_full()
    }
}
