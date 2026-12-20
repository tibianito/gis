//! The settings window.

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, TestAppContext, VisualTestContext, point, px};

use super::{App, BLACK, RED, WHITE};
use crate::actions::UNDO_KEYS;
use crate::drawing::custom_pen::{PenId, ToolId};
use crate::drawing::pen::{Area, Fill, LineStyle, PenColor, Rgb};
use crate::drawing::pointer::{PointerMark, PointerStyle};
use crate::drawing::tools::Tool;
use crate::i18n::{ENGLISH, Language, SPANISH};
use crate::settings::{Appearance, Settings};

impl App {
    fn open_settings(&mut self) -> AnyWindowHandle {
        self.click("settings");
        self.panel().expect("it opens")
    }

    fn settings(&self) -> Settings {
        self.state
            .read_with(&self.cx, |state, _| state.settings().clone())
    }

    fn press(&mut self, window: AnyWindowHandle, keys: &str) {
        self.cx.simulate_keystrokes(window, keys);
        self.cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn escape_closes_the_settings_and_not_the_app(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.draw_two();
    let window = app.open_settings();
    // These keys are for the drawing.
    app.press(window, UNDO_KEYS);
    app.press(window, "delete");
    app.press(window, "ctrl-a");
    assert_eq!(app.strokes(), 2);
    let tool = app.state.read_with(&app.cx, |state, _| state.tool());
    assert_eq!(tool, Tool::Pen);
    app.press(window, "escape");
    assert_eq!(app.panel(), None);
    assert_eq!(app.cx.windows().len(), 2);

    // Also from the toolbar, and with the buttons.
    app.open_settings();
    app.press(app.toolbar, "escape");
    assert_eq!(app.panel(), None);
    let window = app.open_settings();
    app.click_in(window, "close-settings");
    assert_eq!(app.panel(), None);
    app.open_settings();
    app.click("settings");
    assert_eq!(app.panel(), None);

    // It does not get in the way of drawing.
    app.open_settings();
    app.draw(point(px(50.), px(50.)), point(px(90.), px(70.)));
    assert!(app.panel().is_some());
    assert_eq!(app.strokes(), 3);
}

#[cfg(target_os = "windows")]
#[gpui_kit::test]
fn the_shortcut_is_recorded(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    let window = app.open_settings();
    let shortcut = |app: &App| app.settings().shortcut.map(|keys| keys.label(&ENGLISH));
    let is_recording = |app: &App| {
        app.state
            .read_with(&app.cx, |state, _| state.is_recording_shortcut())
    };

    app.click_in(window, "shortcut");
    assert!(is_recording(&app));
    // Not enough, so it goes on waiting.
    app.press(window, "a");
    assert!(is_recording(&app));
    assert_eq!(shortcut(&app).as_deref(), Some("Ctrl+Alt+D"));
    // Even if they do something else.
    app.press(window, "ctrl-z");
    assert!(!is_recording(&app));
    assert_eq!(shortcut(&app).as_deref(), Some("Ctrl+Z"));

    app.click_in(window, "shortcut");
    app.press(window, "escape");
    assert!(!is_recording(&app));
    assert_eq!(shortcut(&app).as_deref(), Some("Ctrl+Z"));
    assert_eq!(app.panel(), Some(window), "only the recording is over");

    app.click_in(window, "remove-shortcut");
    assert_eq!(shortcut(&app), None);
    app.click_in(window, "shortcut");
    app.press(window, "f9");
    assert_eq!(shortcut(&app).as_deref(), Some("F9"));
}

#[gpui_kit::test]
fn general_settings_apply_right_away(cx: &mut TestAppContext) {
    use gpui_kit::component::Theme;

    let mut app = App::open(cx);
    let window = app.open_settings();
    for appearance in [Appearance::Dark, Appearance::Light] {
        app.click_in(window, appearance.id());
        assert_eq!(app.settings().appearance, appearance);
        let is_dark = app.cx.update(|cx| Theme::global(cx).mode.is_dark());
        assert_eq!(is_dark, appearance == Appearance::Dark);
    }
    app.click_in(window, "starts-with-pointer");
    assert!(app.settings().starts_with_pointer);
    app.click_in(window, "api");
    assert_eq!(app.settings().api_port, None);
    app.click_in(window, "api");
    assert_eq!(
        app.settings(),
        Settings {
            starts_with_pointer: true,
            toolbar: app.settings().toolbar,
            ..Default::default()
        }
    );
}

#[gpui_kit::test]
fn the_language_changes_right_away(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    let window = app.open_settings();
    let name = |app: &mut App| {
        let mut toolbar = VisualTestContext::from_window(app.toolbar, &app.cx);
        toolbar.update(|window, cx| {
            window.render_frame(cx);
            window.find("tool-pen").label().map(String::from)
        })
    };
    assert_eq!(name(&mut app).as_deref(), Some(ENGLISH.pen));
    app.click_in(window, Language::Spanish.id());
    assert_eq!(name(&mut app).as_deref(), Some(SPANISH.pen));
    app.click_in(window, "page-pens");
    app.click_in(window, "new-pen");
    assert_eq!(app.settings().pens[0].name, "Pluma 1");
    app.click_in(window, "page-general");
    app.click_in(window, Language::English.id());
    assert_eq!(name(&mut app).as_deref(), Some(ENGLISH.pen));
}

#[gpui_kit::test]
fn the_toolbar_can_be_changed(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    let window = app.open_settings();
    app.click_in(window, "page-toolbar");
    app.click_in(window, "tool-pen-before");
    app.click_in(window, "show-tool-pointer");
    let first = app.settings().shown_tools().next();
    assert_eq!(first, Some(ToolId::Tool(Tool::Pen)));
    let mut toolbar = VisualTestContext::from_window(app.toolbar, &app.cx);
    toolbar.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(Tool::Pointer.id()).is_none());
    });
    app.click_in(window, "restore-toolbar");
    assert_eq!(app.settings().tools, Settings::default().tools);
}

#[gpui_kit::test]
fn the_colors_can_be_changed(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    let window = app.open_settings();
    let saved = app.settings().swatches;
    let pen = |app: &App| {
        app.state
            .read_with(&app.cx, |state, _| (state.pen().color, state.pen().rgb))
    };
    let on_toolbar = |app: &mut App| {
        let colors = (0..Settings::MAX_COLORS).map(PenColor::Listed);
        let colors: Vec<_> = colors.chain([PenColor::Custom]).collect();
        let mut toolbar = VisualTestContext::from_window(app.toolbar, &app.cx);
        toolbar.update(|window, cx| {
            window.render_frame(cx);
            let is_there = |color: &PenColor| window.try_find(color.id()).is_some();
            colors.into_iter().filter(is_there).collect::<Vec<_>>()
        })
    };
    let first = [BLACK, WHITE, RED, PenColor::Custom];
    assert_eq!(on_toolbar(&mut app), first);

    // The one in use changes right away.
    app.click_in(window, "page-colors");
    app.click_in(window, "edit-color-3");
    let swatch = |color: Rgb| gpui_kit::SharedString::from(format!("swatch-{color}"));
    app.click_in(window, swatch(saved[0]));
    assert_eq!(pen(&app), (RED, saved[0]));
    app.click_in(window, "edit-color-custom");
    app.click_in(window, swatch(saved[1]));
    assert_eq!(app.settings().custom_color, saved[1]);
    assert_eq!(pen(&app), (RED, saved[0]));

    app.click_in(window, "show-color-4");
    app.click_in(window, "show-color-custom");
    app.click_in(window, "new-color");
    let [fourth, last] = [3, 6].map(PenColor::Listed);
    assert_eq!(on_toolbar(&mut app), [BLACK, WHITE, RED, fourth, last]);
    // The new one is chosen. After deleting it, the one before.
    app.click_in(window, swatch(saved[2]));
    app.click(last.id());
    assert_eq!(pen(&app), (last, saved[2]));
    app.click_in(window, "delete-color");
    app.click_in(window, "delete-color");
    assert_eq!(app.settings().colors.len(), 5);
    assert_eq!(
        pen(&app),
        (PenColor::Custom, saved[2]),
        "it goes on drawing"
    );

    app.click_in(window, "restore-colors");
    assert_eq!(app.settings().colors, Settings::default().colors);
    assert_eq!(on_toolbar(&mut app), first);
    // Its editor does not bring back the one it had.
    app.click_in(window, "edit-color-3");
    assert_eq!(app.settings().colors, Settings::default().colors);
}

#[gpui_kit::test]
fn pens_are_made_and_deleted(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    let window = app.open_settings();
    app.click_in(window, "page-pens");
    app.click_in(window, "new-pen");
    app.click_in(window, "draws-tool-line");
    app.click_in(window, LineStyle::Dotted.id());
    app.click_in(window, "swatch-#0a7cff");
    let settings = app.settings();
    let pen = &settings.pens[0];
    assert_eq!((pen.draws, pen.style), (Tool::Line, LineStyle::Dotted));
    assert_eq!(pen.color, Rgb::new(0x0a7cff));

    app.click(ToolId::Pen(pen.id).id());
    app.draw(point(px(50.), px(50.)), point(px(90.), px(70.)));
    app.state.read_with(&app.cx, |state, _| {
        let stroke = state.history().strokes().next().unwrap();
        assert_eq!(stroke.dashes(), LineStyle::Dotted.dashes());
        assert_eq!(Rgb::from(stroke.color()), Rgb::new(0x0a7cff));
    });

    // What there is inside is only for some.
    app.click_in(window, "draws-tool-rectangle");
    app.click_in(window, Fill::Solid.id());
    assert_eq!(app.settings().pens[0].fill, Fill::Solid);
    let mut editor = VisualTestContext::from_window(window, &app.cx);
    editor.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(LineStyle::Dotted.id()).is_none());
    });
    app.click_in(window, "draws-tool-line");

    // The last one made is the one that changes.
    app.click_in(window, "new-pen");
    app.click_in(window, LineStyle::Solid.id());
    let styles = |app: &App| {
        let pens = app.settings().pens;
        pens.iter().map(|pen| pen.style).collect::<Vec<_>>()
    };
    assert_eq!(styles(&app), [LineStyle::Dotted, LineStyle::Solid]);
    app.click_in(window, "edit-pen-1");
    app.click_in(window, "delete-pen");
    assert_eq!(app.settings().pens.len(), 2, "it asks first");
    app.click_in(window, "confirm-delete");
    assert_eq!(styles(&app), [LineStyle::Solid]);
    // The other one takes its place.
    app.click_in(window, LineStyle::Dashed.id());
    assert_eq!(styles(&app), [LineStyle::Dashed]);
    assert_eq!(app.settings().pens[0].id, PenId(2));
}

#[gpui_kit::test]
fn the_defaults_can_be_restored(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.draw_two();
    let window = app.open_settings();
    app.click_in(window, "page-pens");
    app.click_in(window, "new-pen");
    app.click_in(window, "page-general");
    app.click_in(window, "appearance-dark");
    app.click_in(window, "restore");
    app.click_in(window, "cancel-restore");
    assert_eq!(app.settings().pens.len(), 1);
    app.click_in(window, "restore");
    app.click_in(window, "confirm-restore");
    let expected = Settings {
        toolbar: app.settings().toolbar,
        ..Default::default()
    };
    assert_eq!(app.settings(), expected);
    assert_eq!(app.strokes(), 2);
    assert_eq!(app.panel(), Some(window));
}

#[gpui_kit::test]
fn the_pointer_and_the_spotlight_can_be_changed(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    let window = app.open_settings();
    app.click_in(window, "page-presenting");
    app.click_in(window, PointerMark::Laser.id());
    app.click_in(window, "shows-clicks");
    app.click_in(window, "swatch-#0a7cff");
    app.click_in(window, Area::Ellipse.id());
    let settings = app.settings();
    let expected = PointerStyle {
        mark: PointerMark::Laser,
        color: Rgb::new(0x0a7cff),
        shows_clicks: false,
        ..Default::default()
    };
    assert_eq!(settings.pointer, expected);
    assert_eq!(settings.spotlight.area, Area::Ellipse);
    // For the next one.
    app.state.read_with(&app.cx, |state, _| {
        assert_eq!(state.pen().spotlight, settings.spotlight);
    });
}

#[gpui_kit::test]
fn the_keys_of_the_drawing_do_not_reach_the_text_fields(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    app.draw_two();
    let window = app.open_settings();
    app.click_in(window, "page-pens");
    app.click_in(window, "new-pen");
    let mut settings = VisualTestContext::from_window(window, &app.cx);
    settings.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
        window.focus_next(cx);
    });
    let name = |app: &App| app.settings().pens[0].name.clone();
    for _ in 0..12 {
        app.cx.simulate_keystrokes(window, "home");
        app.cx.simulate_input(window, "x");
        if name(&app).starts_with('x') {
            break;
        }
        settings.update(|window, cx| window.focus_next(cx));
    }
    assert_eq!(name(&app), "xPen 1");
    app.cx.simulate_keystrokes(window, "home delete");
    assert_eq!(name(&app), "Pen 1");
    app.cx.simulate_keystrokes(window, UNDO_KEYS);
    assert_eq!(name(&app), "xPen 1");
    assert_eq!(app.strokes(), 2);
}
