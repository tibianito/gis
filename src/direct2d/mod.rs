//! The overlay on Windows, without GPUI, so that strokes keep closer to the
//! mouse: Win32 for the window, Direct2D to paint and DirectComposition for the
//! transparency.
//!
//! - [`window`]: the window and its message loop, on its own thread, so that
//!   nothing else the app does delays a stroke.
//! - [`board`]: what there is to paint.
//! - [`renderer`]: how it is painted.
//! - [`keys`]: the keys that change what is being drawn.
//!
//! [`InkState`] still has the last word, like for the rest of the app. The
//! overlay sends it the mouse [`Event`]s and gets a [`Scene`] back whenever
//! something it shows changes. Meanwhile, it paints the stroke in progress on
//! its own.

mod board;
mod keys;
mod renderer;
mod window;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::*;

use crate::drawing::pen::{Pen, PenSetting};
use crate::drawing::pointer::PointerStyle;
use crate::drawing::selection::Frame;
use crate::drawing::stroke::{DragMode, PressMode, Stroke};
use crate::drawing::tools::{Sample, Tool};
use crate::state::InkState;
use crate::system::platform;

use window::Overlay;

/// Mouse input, in logical pixels from the top left corner of the overlay.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Press {
        position: Point<Pixels>,
        mode: PressMode,
    },
    Drag {
        position: Point<Pixels>,
        mode: DragMode,
    },
    Release,
    /// The wheel has turned this many notches, away from the user if positive.
    Scroll {
        position: Point<Pixels>,
        notches: i32,
        setting: PenSetting,
    },
}

/// What the overlay needs to know of the state.
#[derive(Default)]
struct Scene {
    settings: Settings,
    /// The finished strokes, from oldest to newest.
    strokes: Vec<Arc<Stroke>>,
    /// The indices in `strokes` of the ones being dragged.
    dragged: Vec<usize>,
    /// The text being typed and its caret.
    typing: Vec<Arc<Stroke>>,
    /// Around what is selected.
    frame: Option<Frame>,
    /// The one being marked, to select what there is inside.
    area: Option<Stroke>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Settings {
    tool: Tool,
    pen: Pen,
    hidden: bool,
    /// See [`InkState::sample`].
    sample: Option<Sample>,
    pointer: PointerStyle,
    /// How many [`Event::Press`] are over. Their strokes are in
    /// [`Scene::strokes`], unless they came to nothing or were undone.
    presses_over: usize,
}

/// Opens the overlay below `toolbar`.
pub fn open(state: &Entity<InkState>, toolbar: &Window, cx: &mut App) {
    let (sender, events) = async_channel::unbounded();
    let bridge = Rc::new(Bridge {
        state: state.clone(),
        presses: Cell::new(0),
        sent: RefCell::new(None),
        overlay: Overlay::open(platform::hwnd(toolbar), sender),
    });
    bridge.send_scene(cx);

    cx.observe(state, {
        let bridge = bridge.clone();
        move |_, cx| bridge.send_scene(cx)
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Ok(mut event) = events.recv().await {
            // There may be a thousand each second, and what is selected may be large.
            while let Event::Drag { .. } = event
                && let Ok(next) = events.try_recv()
            {
                let is_skipped = matches!(next, Event::Drag { .. });
                cx.update(|cx| {
                    if !is_skipped || !bridge.only_last_drag_matters(cx) {
                        bridge.handle(event, cx);
                    }
                });
                event = next;
            }
            cx.update(|cx| bridge.handle(event, cx));
        }
        // The overlay is gone, and without it there is nowhere to draw.
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// Connects the state with the overlay, on the GPUI thread.
struct Bridge {
    state: Entity<InkState>,
    overlay: Arc<Overlay>,
    /// How many [`Event::Press`] have arrived.
    presses: Cell<usize>,
    /// The last scene sent, as its settings and [`InkState::revisions`].
    sent: RefCell<Option<(Settings, [usize; 3])>>,
}

impl Bridge {
    fn handle(&self, event: Event, cx: &mut App) {
        if let Event::Press { .. } = event {
            self.presses.update(|presses| presses + 1);
        }
        self.state.update(cx, |state, cx| match event {
            Event::Press { position, mode } => state.press(position, mode, cx),
            Event::Drag { position, mode } => state.drag(position, mode, cx),
            Event::Release => state.release(cx),
            Event::Scroll {
                position,
                notches,
                setting,
            } => state.step(setting, notches, Some(position), cx),
        });
        // Also when the state has not changed: the press may be over.
        self.send_scene(cx);
    }

    /// The tools that draw need all of them, and so does the eraser.
    fn only_last_drag_matters(&self, cx: &App) -> bool {
        self.state.read(cx).tool() == Tool::Select
    }

    /// Sends the scene if it is not the same as the last one.
    fn send_scene(&self, cx: &App) {
        let state = self.state.read(cx);
        let settings = Settings {
            tool: state.tool(),
            pen: *state.pen(),
            hidden: state.is_hidden(),
            sample: state.sample(),
            pointer: state.settings().pointer,
            presses_over: self.presses.get() - usize::from(state.current_stroke().is_some()),
        };
        let scene = Some((settings, state.revisions()));
        if self.sent.replace(scene) != scene {
            self.overlay.show(Scene {
                settings,
                strokes: state.strokes().cloned().collect(),
                dragged: state.dragged(),
                typing: state
                    .typing()
                    .map(|typing| typing.strokes().to_vec())
                    .unwrap_or_default(),
                frame: state.frame(),
                area: state.area(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    // No glob: `gpui_kit::*` brings its own `test`, which would shadow
    // `#[test]`.
    use super::{Bridge, Event, Overlay, PressMode, Scene};
    use crate::drawing::tools::Tool;
    use crate::state::InkState;
    use gpui_kit::{AppContext as _, Pixels, Point, TestAppContext, point, px};

    fn at(x: f32) -> Point<Pixels> {
        point(px(x), px(0.))
    }

    fn press(x: f32) -> Event {
        Event::Press {
            position: at(x),
            mode: Default::default(),
        }
    }

    fn drag(x: f32) -> Event {
        Event::Drag {
            position: at(x),
            mode: Default::default(),
        }
    }

    /// The scene sent after `events`, if there is a new one.
    fn send(bridge: &Bridge, events: &[Event], cx: &mut TestAppContext) -> Option<Scene> {
        for event in events {
            cx.update(|cx| bridge.handle(*event, cx));
        }
        bridge.overlay.take_scene()
    }

    fn bridge(tool: Tool, cx: &mut TestAppContext) -> Bridge {
        Bridge {
            state: cx.update(|cx| {
                cx.new(|cx| {
                    let mut state = InkState::default();
                    state.set_tool(tool, cx);
                    state
                })
            }),
            overlay: Overlay::default().into(),
            presses: Default::default(),
            sent: Default::default(),
        }
    }

    #[gpui_kit::test]
    fn a_press_is_over_when_its_stroke_is_finished(cx: &mut TestAppContext) {
        let bridge = bridge(Tool::Pen, cx);
        let start = send(&bridge, &[press(0.)], cx).unwrap();
        assert_eq!(start.settings.presses_over, 0);
        assert!(send(&bridge, &[drag(10.), drag(20.)], cx).is_none());
        let end = send(&bridge, &[Event::Release], cx).unwrap();
        assert_eq!((end.settings.presses_over, end.strokes.len()), (1, 1));
    }

    #[gpui_kit::test]
    fn undoing_mid_stroke_ends_the_press(cx: &mut TestAppContext) {
        let bridge = bridge(Tool::Pen, cx);
        send(&bridge, &[press(0.), drag(10.)], cx);
        bridge.state.update(cx, |state, cx| state.undo(cx));
        let undone = send(&bridge, &[drag(20.)], cx).unwrap();
        assert_eq!((undone.settings.presses_over, undone.strokes.len()), (1, 0));
    }

    #[gpui_kit::test]
    fn a_text_is_sent_while_it_is_typed(cx: &mut TestAppContext) {
        let bridge = bridge(Tool::Text, cx);
        let scene = send(&bridge, &[press(0.), Event::Release], cx).unwrap();
        let result = (scene.settings.presses_over, scene.typing.len());
        assert_eq!(result, (1, 2), "with the caret");
        bridge.state.update(cx, |state, cx| {
            state.edit_text(cx, |typing| {
                typing.insert(None, "a");
            });
        });
        let scene = send(&bridge, &[press(50.)], cx).unwrap();
        assert_eq!((scene.strokes.len(), scene.typing.len()), (1, 2));
        bridge.state.update(cx, |state, cx| state.finish_text(cx));
        let scene = send(&bridge, &[Event::Release], cx).unwrap();
        assert_eq!((scene.strokes.len(), scene.typing.len()), (1, 0));
    }

    #[gpui_kit::test]
    fn what_is_selected_is_sent_while_it_moves(cx: &mut TestAppContext) {
        let bridge = bridge(Tool::Line, cx);
        send(&bridge, &[press(0.), drag(90.), Event::Release], cx);
        bridge.state.update(cx, |state, cx| {
            state.set_tool(Tool::Select, cx);
        });
        let scene = send(&bridge, &[press(50.)], cx).unwrap();
        assert!(scene.frame.is_some() && scene.settings.presses_over == 2);
        let left = |scene: &Scene| scene.strokes[0].content_bounds().left();
        let scene = send(&bridge, &[drag(60.)], cx).unwrap();
        assert_eq!((left(&scene), &scene.dragged[..]), (px(10.), &[0][..]));
        let scene = send(&bridge, &[Event::Release], cx).unwrap();
        assert_eq!((left(&scene), &scene.dragged[..]), (px(10.), &[][..]));
        let scene = send(&bridge, &[press(500.), drag(600.)], cx).unwrap();
        assert!(scene.frame.is_none() && scene.area.is_some());
    }

    /// If not, what the overlay painted in the meantime would stay there.
    #[gpui_kit::test]
    fn presses_that_draw_nothing_are_over_too(cx: &mut TestAppContext) {
        for tool in [Tool::Pointer, Tool::Eraser, Tool::Arrow] {
            let bridge = bridge(tool, cx);
            let events = [press(0.), Event::Release];
            let scene = send(&bridge, &events, cx).unwrap();
            let result = (scene.settings.presses_over, scene.strokes.len());
            assert_eq!(result, (1, 0), "{tool:?}");
        }

        let bridge = bridge(Tool::Pen, cx);
        let erase = Event::Press {
            position: at(0.),
            mode: PressMode {
                erase: true,
                ..Default::default()
            },
        };
        let scene = send(&bridge, &[erase, drag(10.), Event::Release], cx).unwrap();
        let result = (scene.settings.presses_over, scene.strokes.len());
        assert_eq!(result, (1, 0), "erasing with the pen");
    }
}
