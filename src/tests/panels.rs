//! The panels of the custom color and the opacity.

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{SharedString, TestAppContext, VisualTestContext, point, px};

use super::{App, RED};
use crate::drawing::pen::{PenColor, Rgb};
use crate::drawing::tools::Tool;
use crate::settings::Settings;

#[gpui_kit::test]
fn the_custom_color_has_its_own_panel(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    let custom = "color-custom";
    let color = |app: &App| {
        app.state.read_with(&app.cx, |state, _| {
            let pen = state.pen();
            (pen.color, pen.rgb)
        })
    };
    let saved = Settings::default().swatches;

    app.click(custom);
    let panel = app.panel().expect("it opens");
    assert_eq!(color(&app), (PenColor::Custom, Rgb::default()));

    app.click_in(panel, SharedString::from(format!("swatch-{}", saved[1])));
    assert_eq!(color(&app), (PenColor::Custom, saved[1]));
    app.click_in(panel, "toggle-swatch");
    let swatches = |app: &App| {
        app.state
            .read_with(&app.cx, |state, _| state.swatches().to_vec())
    };
    assert_eq!(swatches(&app), [saved[0], saved[2], saved[3]]);
    app.click_in(panel, "toggle-swatch");
    assert_eq!(swatches(&app), [saved[0], saved[2], saved[3], saved[1]]);

    // Escape only closes the panel.
    app.cx.simulate_keystrokes(panel, "escape");
    assert_eq!(app.panel(), None);
    assert_eq!(color(&app), (PenColor::Custom, saved[1]));

    // The button closes it as well, and so does going on with something else.
    app.click(custom);
    assert!(app.panel().is_some());
    app.click(custom);
    assert_eq!(app.panel(), None);
    for button in [RED.id(), Tool::Arrow.id().into()] {
        app.click(custom);
        assert!(app.panel().is_some());
        app.click(button.clone());
        assert_eq!(app.panel(), None, "after {button}");
    }
    app.click(custom);
    app.state
        .update(&mut app.cx, |state, cx| state.set_hidden(true, cx));
    app.cx.run_until_parked();
    assert_eq!(app.panel(), None, "when hiding the app");
    app.state
        .update(&mut app.cx, |state, cx| state.set_hidden(false, cx));
    app.click(custom);
    app.draw(point(px(50.), px(50.)), point(px(90.), px(70.)));
    app.cx.run_until_parked();
    assert_eq!(app.panel(), None);
    assert_eq!(app.strokes(), 1);
}

#[gpui_kit::test]
fn the_opacity_has_its_own_panel(cx: &mut TestAppContext) {
    let mut app = App::open(cx);
    let opacity = |app: &App| {
        app.state
            .read_with(&app.cx, |state, _| state.pen().opacity.percentage())
    };
    app.click("opacity");
    let panel = app.panel().expect("it opens");
    let mut window = VisualTestContext::from_window(panel, &app.cx);
    window.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("opacity-panel").is_some());
        // Painting it gives focus to the slider, but not in a test.
        window.focus_next(cx);
        window.render_frame(cx);
    });
    app.cx.simulate_keystrokes(panel, "left left");
    assert_eq!(opacity(&app), 80.);
    assert_eq!(app.panel(), Some(panel), "it goes on open");

    // The one of the color takes its place.
    app.click(PenColor::Custom.id());
    let other = app.panel().expect("it opens");
    assert_ne!(other, panel);
    assert_eq!(app.cx.windows().len(), 3);
    app.click("opacity");
    app.click("opacity");
    assert_eq!(app.panel(), None);
    app.click("opacity");
    app.cx
        .simulate_keystrokes(app.panel().expect("it opens"), "escape");
    assert_eq!(app.panel(), None);
    assert_eq!(opacity(&app), 80.);
}
