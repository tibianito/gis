//! Choosing finished strokes, and what can be done with them.

use gpui_kit::{
    Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px,
};

use super::{App, BLACK, RED, WHITE};
use crate::drawing::pen::{Pen, PenSetting, PenWidth, Rgb};
use crate::drawing::tools::Tool;

fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

impl App {
    /// With the tool to select, and two lines: from (50, 50) to (150, 50), and 100
    /// pixels below.
    fn open_with_lines(cx: &TestAppContext) -> Self {
        let mut app = Self::open(cx);
        app.state
            .update(&mut app.cx, |state, cx| state.set_tool(Tool::Line, cx));
        for y in [50., 150.] {
            app.draw(at(50., y), at(150., y));
        }
        app.click(Tool::Select.id());
        app
    }

    fn click_at(&mut self, x: f32, y: f32) {
        self.draw(at(x, y), at(x, y));
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.toolbar, keys);
    }

    /// The left and the top of each stroke.
    fn corners(&self) -> Vec<(f32, f32)> {
        self.state.read_with(&self.cx, |state, _| {
            let bounds = state.strokes().map(|stroke| stroke.content_bounds());
            let corners = bounds.map(|bounds| (bounds.left().into(), bounds.top().into()));
            corners.collect()
        })
    }

    fn pen(&self) -> Pen {
        self.state.read_with(&self.cx, |state, _| *state.pen())
    }

    fn selected(&self) -> usize {
        self.state
            .read_with(&self.cx, |state, _| state.selected_count())
    }

    fn typed(&self) -> Option<String> {
        self.state.read_with(&self.cx, |state, _| {
            state.typing().map(|typing| typing.content().to_string())
        })
    }

    /// What the finished texts say.
    fn texts(&self) -> Vec<String> {
        self.state.read_with(&self.cx, |state, _| {
            let texts = state.history().strokes().filter_map(|s| s.as_text());
            texts.map(|(_, content)| content.to_string()).collect()
        })
    }
}

#[gpui_kit::test]
fn finished_strokes_can_be_moved(cx: &mut TestAppContext) {
    let mut app = App::open_with_lines(cx);
    app.draw(at(100., 50.), at(120., 60.));
    assert_eq!(app.corners(), [(70., 60.), (50., 150.)]);
    app.keys("right shift-down");
    assert_eq!(app.corners(), [(71., 70.), (50., 150.)]);
    app.click("undo");
    assert_eq!(app.corners(), [(70., 60.), (50., 150.)], "both at once");
    app.click("undo");
    assert_eq!(app.corners(), [(50., 50.), (50., 150.)]);
    assert_eq!(app.selected(), 1, "it is still there");
    app.click("redo");

    // With the mouse around both of them.
    app.draw(at(10., 10.), at(400., 400.));
    assert_eq!(app.selected(), 2);
    app.keys("up");
    assert_eq!(app.corners(), [(70., 59.), (50., 149.)]);
    app.keys("escape");
    assert_eq!(app.selected(), 0);
    app.keys("up");
    assert_eq!(app.corners(), [(70., 59.), (50., 149.)], "nothing to move");
}

#[gpui_kit::test]
fn the_ink_of_what_is_selected_is_not_the_next_one(cx: &mut TestAppContext) {
    let mut app = App::open_with_lines(cx);
    app.click(BLACK.id());
    assert_eq!(app.pen().color, BLACK, "nothing is selected");
    let next = app.pen();

    app.click_at(100., 50.);
    assert_eq!(app.pen().color, RED, "like the line");
    app.click(WHITE.id());
    app.click("width-thick");
    app.state.update(&mut app.cx, |state, cx| {
        for _ in 0..2 {
            state.step(PenSetting::Opacity, -1, None, cx);
        }
    });
    let pens = |app: &App| {
        app.state.read_with(&app.cx, |state, _| {
            let pens = state.strokes().map(|stroke| stroke.pen(&next).unwrap());
            let pens = pens.map(|pen| (pen.rgb, pen.width, pen.opacity.percentage()));
            pens.collect::<Vec<_>>()
        })
    };
    let other = (Rgb::RED, PenWidth::MEDIUM, 100.);
    let changed = (Rgb::WHITE, PenWidth::THICK, 80.);
    assert_eq!(pens(&app), [changed, other]);

    app.keys("ctrl-z");
    let changed = (Rgb::WHITE, PenWidth::THICK, 100.);
    assert_eq!(pens(&app), [changed, other]);
    assert_eq!(app.pen().opacity.percentage(), 100.);

    app.click(Tool::Pen.id());
    assert_eq!(app.pen(), next);
    assert_eq!(app.selected(), 0);
}

#[gpui_kit::test]
fn what_is_selected_can_be_deleted_and_duplicated(cx: &mut TestAppContext) {
    let mut app = App::open_with_lines(cx);
    app.keys("delete");
    assert_eq!(app.strokes(), 2, "nothing is selected");
    app.click_at(100., 50.);
    app.keys("ctrl-d");
    assert_eq!(app.corners(), [(50., 50.), (50., 150.), (66., 66.)]);
    app.keys("left");
    assert_eq!(app.corners()[2], (65., 66.), "the new one is selected");
    app.keys("delete delete");
    assert_eq!(app.corners(), [(50., 50.), (50., 150.)]);
    app.click_at(100., 50.);
    app.click("clear");
    assert_eq!(app.corners(), [(50., 150.)]);
    app.click("clear");
    assert_eq!(app.strokes(), 0, "there is nothing selected");
    app.click("undo");
    app.click("undo");

    // From any tool.
    app.click(Tool::Pen.id());
    app.keys("ctrl-a");
    assert_eq!(app.selected(), 2);
    app.keys("backspace");
    assert_eq!(app.strokes(), 0);
}

#[gpui_kit::test]
fn shift_adds_to_what_is_selected(cx: &mut TestAppContext) {
    let mut app = App::open_with_lines(cx);
    let shift = Modifiers::shift();
    app.click_at(100., 50.);
    app.draw_with(shift, at(100., 150.), at(100., 150.));
    assert_eq!(app.selected(), 2);
    app.draw_with(shift, at(100., 50.), at(100., 50.));
    assert_eq!(app.selected(), 1);
    app.click(Tool::Pointer.id());
    assert_eq!(app.selected(), 0);
}

#[gpui_kit::test]
fn finished_texts_can_be_typed_again(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.click(Tool::Text.id());
    app.click_at(50., 50.);
    app.cx.simulate_input(app.toolbar, "hello");
    app.click_at(50., 250.);
    app.cx.simulate_input(app.toolbar, "bye");
    app.keys("escape");
    assert_eq!(app.texts(), ["hello", "bye"]);

    // With the same tool, a click on it is enough.
    app.click_at(51., 50.);
    assert_eq!(app.typed().as_deref(), Some("hello"));
    app.cx.simulate_input(app.toolbar, "O");
    app.state.read_with(&app.cx, |state, _| {
        assert_eq!(state.strokes().count(), 1, "it is not painted twice");
    });
    app.keys("escape");
    assert_eq!(app.texts(), ["Ohello", "bye"]);
    app.keys("ctrl-z");
    assert_eq!(app.texts(), ["hello", "bye"]);

    // With the one to select, it takes a double click.
    app.click(Tool::Select.id());
    app.click_at(52., 50.);
    assert_eq!((app.typed(), app.selected()), (None, 1));
    let mut overlay = VisualTestContext::from_window(app.overlay, &app.cx);
    overlay.simulate_event(gpui_kit::MouseDownEvent {
        position: at(52., 50.),
        button: MouseButton::Left,
        click_count: 2,
        ..Default::default()
    });
    overlay.simulate_mouse_up(at(52., 50.), MouseButton::Left, Modifiers::default());
    assert_eq!(app.typed().as_deref(), Some("hello"));
    app.keys("end");
    app.cx.simulate_input(app.toolbar, "!");
    app.click(BLACK.id());
    app.keys("escape");
    assert_eq!(app.texts(), ["hello!", "bye"]);
    assert_eq!((app.selected(), app.pen().color), (1, BLACK));

    // Or Enter, with the caret at the end. Nothing is left of an empty one.
    app.keys("enter");
    assert_eq!(app.typed().as_deref(), Some("hello!"));
    app.keys("backspace backspace backspace backspace backspace backspace escape");
    assert_eq!(app.texts(), ["bye"]);
    assert_eq!(app.selected(), 0);
    app.keys("ctrl-z");
    assert_eq!(app.texts(), ["hello!", "bye"]);
}
