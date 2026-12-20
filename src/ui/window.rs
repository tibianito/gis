//! How the windows of the app are created, and where they go.

use gpui_kit::base::Root;
use gpui_kit::*;

use crate::place::Place;
use crate::state::{InkState, Panel};
use crate::system::platform;

const TOOLBAR_MARGIN: Pixels = px(24.);
const COLOR_PANEL_SIZE: Size<Pixels> = size(px(280.), px(220.));
const OPACITY_PANEL_SIZE: Size<Pixels> = size(px(220.), px(44.));
/// Between the toolbar and its panels and tooltips.
const GAP: Pixels = px(6.);

/// Borderless, transparent and above the others. It is hidden along with the app.
pub fn open_window(
    state: &Entity<InkState>,
    bounds: Option<Bounds<Pixels>>,
    display_id: Option<DisplayId>,
    focus: bool,
    cx: &mut App,
    build_view: impl FnOnce(&mut Window, &mut App) -> AnyView + 'static,
) -> Task<Result<WindowHandle<Root>>> {
    let options = WindowOptions {
        window_bounds: bounds.map(WindowBounds::Windowed),
        display_id,
        titlebar: None,
        focus,
        // `PopUp` keeps the window above the others.
        kind: WindowKind::PopUp,
        window_background: WindowBackgroundAppearance::Transparent,
        // Only the toolbar has where to drag it from.
        is_movable: true,
        is_resizable: false,
        is_minimizable: false,
        app_id: Some("gis".into()),
        ..Default::default()
    };

    // `cx.open_window` is used instead of `gpui_kit::open_window` because the
    // `Root` has to be created by hand: by default it paints the theme
    // background, and here it must be transparent. `Root` is still the first
    // level of the window, as the components require (dialogs, tooltips,
    // focus).
    let state = state.clone();
    cx.open_window(options, move |window, cx| {
        platform::remove_frame(window, cx);
        let view = build_view(window, cx);
        // After the view, so that it has placed the window before showing it.
        hide_with_state(&state, window, cx);
        cx.new(|cx| Root::new(view, window, cx).bg(transparent_black()))
    })
}

fn hide_with_state(state: &Entity<InkState>, window: &mut Window, cx: &mut App) {
    let mut was_hidden = state.read(cx).is_hidden();
    window
        .observe(state, cx, move |state, window, cx| {
            let is_hidden = state.read(cx).is_hidden();
            if is_hidden != was_hidden {
                was_hidden = is_hidden;
                platform::set_visible(window, !is_hidden, cx);
            }
        })
        .detach();
}

/// At the bottom, in the middle, unless it has another place.
pub fn toolbar_bounds(
    place: Option<Place>,
    size: Size<Pixels>,
    screen: Bounds<Pixels>,
) -> Bounds<Pixels> {
    if let Some(place) = place {
        return place.bounds(size, screen);
    }
    let origin = point(
        screen.center().x - size.width / 2.,
        screen.bottom() - size.height - TOOLBAR_MARGIN,
    );
    Bounds::new(origin, size)
}

/// In the middle, or smaller if it does not fit.
pub fn centered_bounds(size: Size<Pixels>, screen: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds::centered_at(screen.center(), size.min(&screen.size))
}

/// Close to the button that opens it.
pub fn panel_bounds(
    panel: Panel,
    toolbar: Bounds<Pixels>,
    screen: Bounds<Pixels>,
) -> Bounds<Pixels> {
    let size = match panel {
        Panel::Color => COLOR_PANEL_SIZE,
        Panel::Opacity => OPACITY_PANEL_SIZE,
    };
    bounds_next_to(toolbar, size, toolbar.left(), screen, Side::Above)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    Above,
    Below,
}

/// On that side of the toolbar or, if there is no room, on the other one.
pub fn bounds_next_to(
    toolbar: Bounds<Pixels>,
    size: Size<Pixels>,
    x: Pixels,
    screen: Bounds<Pixels>,
    side: Side,
) -> Bounds<Pixels> {
    let above = toolbar.top() - GAP - size.height;
    let below = toolbar.bottom() + GAP;
    let y = match side {
        Side::Above if above >= screen.top() => above,
        Side::Below if below + size.height > screen.bottom() => above,
        _ => below,
    };
    let x = x.min(screen.right() - size.width).max(screen.left());
    Bounds::new(point(x, y), size)
}

#[cfg(test)]
mod tests {
    use super::{Side, bounds_next_to, panel_bounds};
    use crate::settings::Settings;
    use crate::state::Panel;
    use crate::ui::toolbar::toolbar_size;
    use gpui_kit::{Bounds, Pixels, point, px, size};

    fn area(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    #[test]
    fn the_panels_fit_next_to_the_toolbar() {
        let screen = area(-1920., 0., 1920., 1040.);
        let size = toolbar_size(&Settings::default());
        let (right, bottom) = (-f32::from(size.width), 1040. - f32::from(size.height));
        for (x, y) in [(-1920., 0.), (right, 0.), (-1200., 500.), (right, bottom)] {
            let toolbar = Bounds::new(point(px(x), px(y)), size);
            for panel in [Panel::Color, Panel::Opacity] {
                let panel = panel_bounds(panel, toolbar, screen);
                assert!(!panel.intersects(&toolbar), "{panel:?}");
                assert_eq!(panel.intersect(&screen), panel);
            }
        }
    }

    #[test]
    fn the_tooltips_avoid_the_panel_if_they_can() {
        let screen = area(0., 0., 1920., 1080.);
        let top = |toolbar_top: f32, side| {
            let toolbar = area(700., toolbar_top, 412., 68.);
            let tooltip = bounds_next_to(toolbar, size(px(80.), px(24.)), px(900.), screen, side);
            assert!(!tooltip.intersects(&toolbar));
            assert_eq!(tooltip.intersect(&screen), tooltip);
            f32::from(tooltip.top())
        };
        assert_eq!(top(500., Side::Above), 470.);
        assert_eq!(top(500., Side::Below), 574.);
        assert_eq!(top(0., Side::Above), 74.);
        assert_eq!(top(1012., Side::Below), 982.);
    }
}
