//! What the mouse does on the overlay, with each tool and key.

use std::time::Duration;

use gpui_kit::{
    KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, ScrollDelta, ScrollEvent,
    TestAppContext, VisualTestContext, point, px,
};

use super::{App, BLACK, WHITE};
use crate::actions::UNDO_KEYS;
use crate::drawing::custom_pen::ToolId;
use crate::drawing::pen::{EraserSize, Opacity, Pen, PenSetting, PenWidth, Rgb};
use crate::drawing::tools::{Sample, Tool};

#[gpui_kit::test]
fn every_tool_draws_except_pointer_and_eraser(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.state.update(&mut app.cx, |state, cx| {
        state.edit_settings(cx, |settings| {
            for tool in Tool::ALL {
                settings.show_tool(ToolId::Tool(tool), true);
            }
        });
    });
    for (i, tool) in Tool::ALL.into_iter().enumerate() {
        // Each in its own area, so that the eraser finds nothing.
        let x = px(50. + 60. * i as f32);
        let before = app.strokes();
        app.click(tool.id());
        app.draw(point(x, px(50.)), point(x + px(40.), px(70.)));
        // Texts are typed.
        let draws = tool.draws() && tool != Tool::Text;
        assert_eq!(app.strokes() - before, usize::from(draws), "{tool:?}");
    }
}

#[gpui_kit::test]
fn clicking_with_a_shape_is_not_added_to_the_history(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.click(Tool::Rectangle.id());
    app.draw(point(px(50.), px(50.)), point(px(50.), px(50.)));
    assert!(
        !app.state
            .read_with(&app.cx, |state, _| state.history().can_undo())
    );
}

#[gpui_kit::test]
fn the_highlighter_is_wide_and_translucent(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.click(Tool::Highlighter.id());
    app.draw(point(px(50.), px(50.)), point(px(90.), px(70.)));
    app.state.read_with(&app.cx, |state, _| {
        let stroke = state.history().strokes().next().unwrap();
        assert!(stroke.color().a < 1.);
        assert!(stroke.width() > PenWidth::MEDIUM.pixels());
    });
}

#[gpui_kit::test]
fn undoing_mid_stroke_removes_that_stroke(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.draw_two();
    let mut overlay = VisualTestContext::from_window(app.overlay, &app.cx);
    overlay.simulate_mouse_down(
        point(px(10.), px(10.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    assert_eq!(app.strokes(), 3);
    app.cx.simulate_keystrokes(app.overlay, UNDO_KEYS);
    assert_eq!(app.strokes(), 2);
}

#[gpui_kit::test]
fn color_and_width_only_affect_new_strokes(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.draw(point(px(50.), px(50.)), point(px(90.), px(70.)));
    app.click(BLACK.id());
    app.click("width-thick");
    app.draw(point(px(50.), px(90.)), point(px(90.), px(99.)));

    let strokes = app.state.read_with(&app.cx, |state, _| {
        let strokes = state.history().strokes();
        strokes.map(|s| (s.color(), s.width())).collect::<Vec<_>>()
    });
    let black = Pen {
        rgb: Rgb::BLACK,
        ..Default::default()
    };
    assert_eq!(
        strokes,
        [
            (Pen::default().hsla(), PenWidth::MEDIUM.pixels()),
            (black.hsla(), PenWidth::THICK.pixels()),
        ]
    );
}

#[gpui_kit::test]
fn the_eraser_removes_the_strokes_it_touches(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.draw_two();
    app.draw(point(px(300.), px(50.)), point(px(400.), px(50.)));

    // Goes down across the first two, staying away from the third.
    app.click(Tool::Eraser.id());
    app.draw(point(px(70.), px(20.)), point(px(70.), px(150.)));
    assert_eq!(app.strokes(), 1);
    app.click("undo");
    assert_eq!(app.strokes(), 3);

    // Where there is nothing it does not count as an edit: the next thing to be
    // undone is the third stroke.
    app.draw(point(px(600.), px(20.)), point(px(600.), px(150.)));
    app.click("undo");
    assert_eq!(app.strokes(), 2);
}

#[gpui_kit::test]
fn ctrl_erases_without_changing_the_tool(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    let ctrl = app.cx.update(|cx| Modifiers::secondary_key(cx));
    for tool in [Tool::Pen, Tool::Rectangle] {
        app.click(tool.id());
        app.draw_two();
        app.draw_with(ctrl, point(px(70.), px(20.)), point(px(70.), px(150.)));
        assert_eq!(app.strokes(), 0, "{tool:?}");
        app.draw(point(px(50.), px(50.)), point(px(90.), px(70.)));
        assert_eq!(app.strokes(), 1, "{tool:?} draws again");
        app.click("clear");
    }

    // The pointer never touches the strokes.
    app.draw_two();
    app.click(Tool::Pointer.id());
    app.draw_with(ctrl, point(px(70.), px(20.)), point(px(70.), px(150.)));
    assert_eq!(app.strokes(), 2);
}

#[gpui_kit::test]
fn space_moves_the_shape_being_drawn(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.click(Tool::Rectangle.id());
    let keys = Modifiers::default();
    let keystroke = Keystroke::parse("space").unwrap();
    let mut cx = VisualTestContext::from_window(app.overlay, &app.cx);
    cx.simulate_mouse_down(point(px(50.), px(50.)), MouseButton::Left, keys);
    cx.simulate_mouse_move(point(px(90.), px(70.)), MouseButton::Left, keys);
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_mouse_move(point(px(290.), px(170.)), MouseButton::Left, keys);
    cx.simulate_event(KeyUpEvent { keystroke });
    cx.simulate_mouse_move(point(px(300.), px(180.)), MouseButton::Left, keys);
    cx.simulate_mouse_up(point(px(300.), px(180.)), MouseButton::Left, keys);

    let is_at = |x: f32, y: f32| {
        app.state.read_with(&app.cx, |state, _| {
            let corner = point(px(x), px(y));
            let mut strokes = state.history().strokes();
            strokes.any(|stroke| stroke.is_touched(corner, corner, px(1.)))
        })
    };
    assert!(is_at(250., 150.) && is_at(300., 180.));
    assert!(!is_at(50., 50.));
}

#[gpui_kit::test]
fn the_wheel_changes_the_pen_and_shows_it_for_a_moment(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    let position = point(px(200.), px(100.));
    let ctrl = app.cx.update(|cx| Modifiers::secondary_key(cx));
    let scroll = |app: &mut App, modifiers, notches: f32| {
        let mut cx = VisualTestContext::from_window(app.overlay, &app.cx);
        cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Lines(point(0., 3. * notches)),
            modifiers,
            ..Default::default()
        });
    };
    let pen = |app: &App| app.state.read_with(&app.cx, |state, _| *state.pen());
    let sample = |app: &App| app.state.read_with(&app.cx, |state, _| state.sample());

    let none = Modifiers::default();
    let shift = Modifiers::shift();
    let initial = pen(&app);
    // The wheel goes down first, because the opacity starts at the top.
    for (keys, setting, changed) in [
        (
            none,
            PenSetting::Width,
            Pen {
                width: initial.width.step(-1),
                ..initial
            },
        ),
        (
            ctrl,
            PenSetting::Color,
            Pen {
                color: WHITE,
                rgb: Rgb::WHITE,
                ..initial
            },
        ),
        (
            shift,
            PenSetting::Opacity,
            Pen {
                opacity: Opacity::new(90.),
                ..initial
            },
        ),
    ] {
        let shown = Some(Sample { position, setting });
        scroll(&mut app, keys, -1.);
        assert_eq!((pen(&app), sample(&app)), (changed, shown));
        scroll(&mut app, keys, 1.);
        assert_eq!((pen(&app), sample(&app)), (initial, shown));
    }
    assert_eq!(app.strokes(), 0);

    app.cx.executor().advance_clock(Duration::from_secs(1));
    app.cx.run_until_parked();
    assert_eq!(sample(&app), None);

    // Drawing does not wait for it to go away.
    scroll(&mut app, none, 1.);
    app.draw(point(px(50.), px(50.)), point(px(90.), px(70.)));
    assert_eq!(sample(&app), None);
}

#[gpui_kit::test]
fn the_wheel_changes_the_size_of_the_eraser(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.draw_two();
    app.click(Tool::Eraser.id());
    let scroll = |app: &mut App, modifiers| {
        let mut cx = VisualTestContext::from_window(app.overlay, &app.cx);
        cx.simulate_event(ScrollEvent {
            position: point(px(200.), px(60.)),
            delta: ScrollDelta::Lines(point(0., 3.)),
            modifiers,
            ..Default::default()
        });
    };
    // Too far from the strokes, which are 110 pixels away.
    let erase = |app: &mut App| app.draw(point(px(200.), px(60.)), point(px(200.), px(60.)));
    erase(&mut app);
    assert_eq!(app.strokes(), 2);

    // The other settings make no difference.
    let ctrl = app.cx.update(|cx| Modifiers::secondary_key(cx));
    let pen = app.state.read_with(&app.cx, |state, _| *state.pen());
    for keys in [ctrl, Modifiers::shift()] {
        scroll(&mut app, keys);
        app.state.read_with(&app.cx, |state, _| {
            assert_eq!((*state.pen(), state.sample()), (pen, None));
        });
    }

    for _ in 0..10 {
        scroll(&mut app, Modifiers::default());
    }
    app.state.read_with(&app.cx, |state, _| {
        let eraser = EraserSize::default().step(10);
        assert_eq!(state.pen().eraser, eraser);
        assert_eq!(state.pen().width, PenWidth::MEDIUM);
        assert!(state.sample().is_some());
    });
    app.draw(point(px(150.), px(60.)), point(px(150.), px(60.)));
    assert_eq!(app.strokes(), 0);
}

#[gpui_kit::test]
fn strokes_have_the_chosen_opacity(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.state.update(&mut app.cx, |state, cx| {
        state.set_opacity(Opacity::new(50.), cx);
    });
    for tool in [Tool::Pen, Tool::Highlighter, Tool::Arrow] {
        app.click(tool.id());
        app.draw(point(px(50.), px(50.)), point(px(90.), px(70.)));
    }
    app.state.read_with(&app.cx, |state, _| {
        let opacities: Vec<_> = state.history().strokes().map(|s| s.color().a).collect();
        assert_eq!(opacities, [0.5, 0.2, 0.5]);
    });
}

#[gpui_kit::test]
fn numbers_count_up(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.state
        .update(&mut app.cx, |state, cx| state.set_tool(Tool::Number, cx));
    let numbers = |app: &App| {
        app.state.read_with(&app.cx, |state, _| {
            let numbers = state.history().strokes().filter_map(|s| s.number());
            numbers.collect::<Vec<_>>()
        })
    };
    let click = |app: &mut App, x: f32| app.draw(point(px(x), px(50.)), point(px(x), px(50.)));
    for x in [100., 200., 300.] {
        click(&mut app, x);
    }
    assert_eq!(numbers(&app), [1, 2, 3]);
    app.click("undo");
    click(&mut app, 300.);
    assert_eq!(numbers(&app), [1, 2, 3], "it takes its place");
    // With Ctrl, the first one is erased.
    let first = point(px(100.), px(50.));
    let ctrl = app.cx.update(|cx| Modifiers::secondary_key(cx));
    app.draw_with(ctrl, first, first);
    click(&mut app, 400.);
    assert_eq!(numbers(&app), [2, 3, 4]);
    app.click("clear");
    click(&mut app, 100.);
    assert_eq!(numbers(&app), [1]);
}

#[gpui_kit::test]
fn texts_are_typed(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.click(Tool::Text.id());
    app.draw(point(px(50.), px(50.)), point(px(60.), px(60.)));
    let content = |app: &App| {
        app.state.read_with(&app.cx, |state, _| {
            state.typing().map(|typing| typing.content().to_string())
        })
    };
    // The keyboard goes to the window that has the focus.
    for window in [app.overlay, app.toolbar] {
        app.cx.simulate_input(window, "ab c");
    }
    app.cx
        .simulate_keystrokes(app.toolbar, "backspace enter x left delete y");
    assert_eq!(content(&app).as_deref(), Some("ab cab \ny"));
    assert_eq!(app.strokes(), 0, "it is not finished");
    app.cx.simulate_keystrokes(app.toolbar, "escape");
    assert_eq!((content(&app), app.strokes()), (None, 1));

    // Clicking somewhere else also finishes it, and so does another tool.
    app.draw(point(px(50.), px(150.)), point(px(50.), px(150.)));
    app.cx.simulate_input(app.toolbar, "one");
    app.draw(point(px(50.), px(250.)), point(px(50.), px(250.)));
    assert_eq!(app.strokes(), 2);
    app.cx.simulate_input(app.toolbar, "two");
    app.click(Tool::Eraser.id());
    assert_eq!(app.strokes(), 3);
    // Anywhere on it, and nowhere else.
    app.draw(point(px(52.), px(255.)), point(px(52.), px(255.)));
    assert_eq!(app.strokes(), 2);

    // Nothing is left if nothing is typed.
    app.click(Tool::Text.id());
    app.draw(point(px(50.), px(350.)), point(px(50.), px(350.)));
    app.click(Tool::Pen.id());
    assert_eq!((content(&app), app.strokes()), (None, 2));
}

#[gpui_kit::test]
fn a_click_turns_off_the_spotlight(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.draw_two();
    app.state.update(&mut app.cx, |state, cx| {
        state.set_tool(Tool::Spotlight, cx);
    });
    let (start, end) = (point(px(200.), px(200.)), point(px(300.), px(300.)));
    app.draw(start, end);
    app.draw(end, start);
    assert_eq!(app.strokes(), 3, "the second one replaces the first");
    app.draw(end, end);
    assert_eq!(app.strokes(), 2);
    app.draw(end, end);
    app.click("undo");
    assert_eq!(app.strokes(), 3, "a click with none is not an edit");
}

#[gpui_kit::test]
fn filled_shapes_do_not_need_a_pen(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    for (i, tool) in [Tool::FilledRectangle, Tool::Rectangle]
        .into_iter()
        .enumerate()
    {
        app.state
            .update(&mut app.cx, |state, cx| state.set_tool(tool, cx));
        let x = px(50. + 100. * i as f32);
        app.draw(point(x, px(50.)), point(x + px(80.), px(90.)));
        let middle = point(x + px(40.), px(70.));
        app.state.read_with(&app.cx, |state, _| {
            let last = state.history().strokes().last().unwrap();
            let is_filled = last.is_touched(middle, middle, px(1.));
            assert_eq!(is_filled, tool == Tool::FilledRectangle);
        });
    }
}
