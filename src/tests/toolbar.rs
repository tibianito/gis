//! The buttons, tooltips and keyboard shortcuts.

use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    Context, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext, point, px,
};

use super::{App, BLACK, RED, WHITE};
use crate::actions::{REDO_ALT_KEYS, REDO_KEYS, UNDO_KEYS};
use crate::assets;
use crate::drawing::custom_pen::ToolId;
use crate::drawing::pen::{LineStyle, Opacity, PenColor, PenWidth, Rgb};
use crate::drawing::tools::Tool;
use crate::settings::Settings;
use crate::state::InkState;
use crate::ui::tooltip;

#[gpui_kit::test]
fn shortcuts_work_from_both_windows(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    for window in [app.overlay, app.toolbar] {
        app.draw_two();
        for (keys, expected) in [
            (UNDO_KEYS, 1),
            (REDO_KEYS, 2),
            (UNDO_KEYS, 1),
            (REDO_ALT_KEYS, 2),
            ("delete", 0),
            (UNDO_KEYS, 2),
            ("delete", 0),
        ] {
            app.cx.simulate_keystrokes(window, keys);
            assert_eq!(app.strokes(), expected, "after {keys}");
        }
    }
}

#[gpui_kit::test]
fn toolbar_buttons(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.draw_two();
    for (button, expected) in [("undo", 1), ("redo", 2), ("clear", 0), ("undo", 2)] {
        app.click(button);
        assert_eq!(app.strokes(), expected, "after {button}");
    }
}

#[gpui_kit::test]
fn toggling_the_pointer_goes_back_to_the_previous_tool(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    let toggle = |app: &mut App| {
        app.state.update(&mut app.cx, |state, cx| {
            state.toggle_pointer(cx);
            state.tool()
        })
    };
    assert_eq!(toggle(&mut app), Tool::Pointer);
    assert_eq!(toggle(&mut app), Tool::Pen);

    // Also when the pointer was chosen on the toolbar.
    app.click(Tool::Arrow.id());
    app.click(Tool::Pointer.id());
    assert_eq!(toggle(&mut app), Tool::Arrow);
}

#[gpui_kit::test]
fn hiding_keeps_the_strokes_and_the_tool(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.draw_two();
    app.click(Tool::Arrow.id());
    let mut update = |change: fn(&mut InkState, &mut Context<InkState>)| {
        app.state.update(&mut app.cx, |state, cx| {
            change(state, cx);
            (state.is_hidden(), state.tool())
        })
    };
    let hide = |state: &mut InkState, cx: &mut Context<InkState>| state.set_hidden(true, cx);
    let show = |state: &mut InkState, cx: &mut Context<InkState>| state.set_hidden(false, cx);

    assert_eq!(update(hide), (true, Tool::Pointer));
    assert_eq!(update(hide), (true, Tool::Pointer));
    assert_eq!(update(show), (false, Tool::Arrow));

    // The global shortcut shows it as well, also if the pointer was active.
    update(InkState::toggle_pointer);
    assert_eq!(update(hide), (true, Tool::Pointer));
    assert_eq!(update(InkState::toggle_pointer), (false, Tool::Arrow));
    assert_eq!(app.strokes(), 2);
}

#[gpui_kit::test]
fn tooltips_have_the_names(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    let name = |app: &mut App| {
        let window = app.panel()?;
        let mut cx = VisualTestContext::from_window(window, &app.cx);
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find("tooltip").label().map(String::from)
        })
    };
    let point_at = |app: &mut App, id: &'static str| {
        let mut cx = VisualTestContext::from_window(app.toolbar, &app.cx);
        let position = cx.update(|window, cx| {
            window.render_frame(cx);
            window.find(id).bounds().center()
        });
        cx.simulate_mouse_move(position, None, Modifiers::default());
    };

    point_at(&mut app, Tool::Arrow.id());
    assert_eq!(name(&mut app), None, "not right away");
    app.cx.executor().advance_clock(tooltip::DELAY);
    app.cx.run_until_parked();
    assert_eq!(name(&mut app).as_deref(), Some("Arrow"));

    // There is nothing to undo, but it also has a name. The wait is over.
    for (id, expected) in [("undo", UNDO_NAME), ("hint", "Pen, 4 px")] {
        point_at(&mut app, id);
        app.cx.executor().advance_clock(Duration::ZERO);
        app.cx.run_until_parked();
        assert_eq!(name(&mut app).as_deref(), Some(expected));
        assert_eq!(app.cx.windows().len(), 3);
    }

    // It goes away when clicking and when drawing.
    app.click(Tool::Highlighter.id());
    assert_eq!(name(&mut app), None);
    let show = |app: &mut App, id| {
        point_at(app, id);
        app.cx.executor().advance_clock(tooltip::DELAY);
        app.cx.run_until_parked();
    };
    show(&mut app, Tool::Pen.id());
    assert_eq!(name(&mut app).as_deref(), Some("Pen"));
    app.draw(point(px(50.), px(50.)), point(px(90.), px(70.)));
    app.cx.run_until_parked();
    assert_eq!(name(&mut app), None);

    // Going through the buttons with the keyboard shows it as well.
    app.cx.simulate_keystrokes(app.toolbar, "tab");
    let mut toolbar = VisualTestContext::from_window(app.toolbar, &app.cx);
    toolbar.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("tab").unwrap(),
    });
    app.cx.executor().advance_clock(Duration::ZERO);
    app.cx.run_until_parked();
    assert!(name(&mut app).is_some());
}

const UNDO_NAME: &str = if cfg!(target_os = "macos") {
    "Undo (Cmd+Z)"
} else {
    "Undo (Ctrl+Z)"
};

#[gpui_kit::test]
fn the_hint_is_short_but_has_a_full_name(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.click(Tool::Highlighter.id());
    app.state.update(&mut app.cx, |state, cx| {
        state.set_opacity(Opacity::new(90.), cx)
    });
    app.cx.run_until_parked();
    let mut toolbar = VisualTestContext::from_window(app.toolbar, &app.cx);
    toolbar.update(|window, cx| {
        window.render_frame(cx);
        let label = window.find("hint").label().map(String::from);
        assert_eq!(label.as_deref(), Some("Highlighter, 20 px, opacity 90%"));
    });
}

#[gpui_kit::test]
fn the_buttons_of_both_rows_are_aligned(cx: &mut TestAppContext) {
    let app = App::open(cx);
    let edits = ["undo", "redo", "clear"];
    let widths = PenWidth::PRESETS.map(|(_, id)| gpui_kit::SharedString::from(id));
    let settings = Settings::default();
    let tools: Vec<_> = settings.shown_tools().map(ToolId::id).collect();
    let colors = settings.shown_colors().into_iter().map(PenColor::id);
    let colors = colors.chain(["opacity".into()]);
    // There are more tools than colors, so these end before.
    let first = tools.into_iter().zip(colors);
    let second = edits
        .map(gpui_kit::SharedString::from)
        .into_iter()
        .zip(widths);
    let mut toolbar = VisualTestContext::from_window(app.toolbar, &app.cx);
    toolbar.update(|window, cx| {
        window.render_frame(cx);
        let end = [("settings".into(), "hint".into())];
        for (top, bottom) in first.chain(second).chain(end) {
            let name = format!("{top} and {bottom}");
            let top = window.find(top).bounds().left();
            assert_eq!(top, window.find(bottom).bounds().left(), "{name}");
        }
    });
}

#[gpui_kit::test]
fn the_toolbar_has_what_the_user_wants(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    let pens = app.state.update(&mut app.cx, |state, cx| {
        state.edit_settings(cx, |settings| {
            settings.show_tool(ToolId::Tool(Tool::Rectangle), false);
            settings.show_tool(ToolId::Tool(Tool::Line), true);
            settings.show_color(BLACK, false);
            [settings.add_pen(), settings.add_pen()].map(Option::unwrap)
        })
    });
    app.cx.run_until_parked();

    let mut toolbar = VisualTestContext::from_window(app.toolbar, &app.cx);
    // The system would do it on its own.
    let size = toolbar.update(|window, _| window.bounds().size);
    toolbar.simulate_resize(size);
    toolbar.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(Tool::Rectangle.id()).is_none());
        assert!(window.try_find(BLACK.id()).is_none());
        assert_eq!(window.find(RED.id()).label(), Some("Color 3 (Red)"));
        let left = |id: &'static str| window.find(id).bounds().left();
        // There are many more tools than colors.
        assert_eq!(left("undo"), left(PenWidth::PRESETS[0].1));
        let end = window.find("quit").bounds().right();
        assert!(end <= size.width && end > size.width - px(12.), "{end}");
    });

    app.click_in(app.toolbar, ToolId::Pen(pens[1]).id());
    app.draw(point(px(50.), px(50.)), point(px(90.), px(70.)));
    app.state.read_with(&app.cx, |state, _| {
        assert_eq!(state.tool_id(), ToolId::Pen(pens[1]));
        let dashes = state.history().strokes().map(|stroke| stroke.dashes());
        assert_eq!(dashes.collect::<Vec<_>>(), [LineStyle::Dashed.dashes()]);
    });
    app.click(Tool::Line.id());
    app.draw(point(px(50.), px(50.)), point(px(90.), px(70.)));
    app.state.read_with(&app.cx, |state, _| {
        let last = state.history().strokes().last().unwrap();
        assert!(last.dashes().is_empty());
    });
}

#[gpui_kit::test]
fn a_pen_with_a_long_name_does_not_move_the_buttons(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    let pen = app.state.update(&mut app.cx, |state, cx| {
        state.edit_settings(cx, |settings| {
            let id = settings.add_pen().unwrap();
            settings.pen_mut(id).unwrap().name = "Dashes for the diagrams".into();
            id
        })
    });
    app.cx.run_until_parked();
    let mut toolbar = VisualTestContext::from_window(app.toolbar, &app.cx);
    // The system would do it on its own.
    let size = toolbar.update(|window, _| window.bounds().size);
    toolbar.simulate_resize(size);

    app.click_in(app.toolbar, ToolId::Pen(pen).id());
    toolbar.update(|window, cx| {
        window.render_frame(cx);
        for id in ["quit", "hint"] {
            let end = window.find(id).bounds().right();
            assert!(end <= size.width, "{id}: {end}");
        }
    });
}

#[gpui_kit::test]
fn clearing_also_removes_the_text_being_typed(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.click(Tool::Text.id());
    app.draw(point(px(50.), px(50.)), point(px(50.), px(50.)));
    app.cx.simulate_input(app.toolbar, "hello");
    app.click(WHITE.id());
    app.cx.simulate_input(app.toolbar, "!");
    app.state.read_with(&app.cx, |state, _| {
        let typing = state.typing().expect("a color does not finish it");
        assert_eq!(typing.content(), "hello!");
        assert_eq!(typing.strokes()[0].color(), Rgb::WHITE.into());
    });
    app.click("clear");
    assert_eq!(app.strokes(), 0);
    app.click("undo");
    assert_eq!(app.strokes(), 1);
}

#[gpui_kit::test]
fn every_icon_exists(_: &mut TestAppContext) {
    use gpui_kit::AssetSource as _;

    for tool in Tool::ALL {
        let icon = assets::Assets.load(&tool.icon()).unwrap();
        assert!(icon.is_some(), "{tool:?}");
    }
}
