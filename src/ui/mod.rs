//! The app's windows, borderless and always on top:
//!
//! - the overlay, transparent and covering every display, holding the canvas;
//! - the toolbar, kept separate so that it still receives clicks while the
//!   overlay lets them through to the apps below (pointer mode);
//! - the panels, only while choosing the custom color or the opacity;
//! - the tooltips of the toolbar;
//! - the settings.
//!
//! On Windows, the overlay is not a GPUI window: see `direct2d`.

mod appearance;
#[cfg(any(test, not(target_os = "windows")))]
mod canvas;
mod color_editor;
mod color_panel;
mod opacity_panel;
mod settings;
mod stroke;
mod toolbar;
pub mod tooltip;
mod typist;
mod wheel;
mod window;

use std::rc::Rc;

use gpui_kit::base::Root;
use gpui_kit::*;

#[cfg(all(target_os = "windows", not(test)))]
use crate::direct2d;
use crate::drawing::tools::Tool;
use crate::place::Place;
use crate::state::{InkState, Panel};
use crate::system::platform;
#[cfg(any(test, not(target_os = "windows")))]
use crate::ui::canvas::Canvas;
use crate::ui::color_panel::ColorPanel;
use crate::ui::opacity_panel::OpacityPanel;
use crate::ui::settings::{SETTINGS_SIZE, SettingsWindow};
use crate::ui::toolbar::{Toolbar, toolbar_size};
use crate::ui::window::{centered_bounds, open_window, panel_bounds, toolbar_bounds};

/// Opens the overlay, and the toolbar on the display the mouse is on.
pub fn open(state: Entity<InkState>, cx: &mut App) {
    typist::bind_keys(cx);
    return_focus_with_pointer(&state, cx);
    appearance::init(&state, cx);

    // Tests cannot open real windows, so they always use the GPUI canvas.
    #[cfg(any(test, not(target_os = "windows")))]
    {
        // First, to be below the toolbar.
        open_canvas(&state, cx).detach_and_log_err(cx);
        open_toolbar(&state, false, cx).detach_and_log_err(cx);
    }
    #[cfg(all(target_os = "windows", not(test)))]
    {
        // With focus, because it is the one that receives the keyboard.
        let toolbar = open_toolbar(&state, true, cx);
        cx.spawn(async move |cx| {
            toolbar
                .await?
                .update(cx, |_, toolbar, cx| direct2d::open(&state, toolbar, cx))
        })
        .detach_and_log_err(cx);
    }
}

#[cfg(any(test, not(target_os = "windows")))]
fn open_canvas(state: &Entity<InkState>, cx: &mut App) -> Task<Result<WindowHandle<Root>>> {
    let display = display_under_mouse(cx);
    let display_id = display.as_ref().map(|display| display.id());
    let bounds = display.map(|display| display.bounds());
    open_window(state, bounds, display_id, true, cx, {
        let state = state.clone();
        move |window, cx| cx.new(|cx| Canvas::new(state, window, cx)).into()
    })
}

fn open_toolbar(
    state: &Entity<InkState>,
    focus: bool,
    cx: &mut App,
) -> Task<Result<WindowHandle<Root>>> {
    let display = display_under_mouse(cx);
    let display_id = display.as_ref().map(|display| display.id());
    // `visible_bounds` leaves out the taskbar, so that we do not cover it.
    let settings = state.read(cx).settings();
    let (place, size) = (settings.toolbar, toolbar_size(settings));
    let bounds = display.map(|display| toolbar_bounds(place, size, display.visible_bounds()));
    open_window(state, bounds, display_id, focus, cx, {
        let state = state.clone();
        move |window, cx| {
            if let (Some(bounds), Some(display)) = (bounds, display_id) {
                // GPUI leaves it some pixels away, which would add up every
                // time the app opens.
                platform::move_window(window, bounds, display, cx);
            }
            follow_mouse_display(&state, window, cx);
            resize_with_settings(&state, window, cx);
            open_panels_with_state(&state, window, cx);
            open_settings_with_state(&state, window, cx);
            appearance::follow_system(&state, window);
            cx.new(|cx| Toolbar::new(state, window, cx)).into()
        }
    })
}

/// Gives focus back to the app the user was in when switching to the pointer.
fn return_focus_with_pointer(state: &Entity<InkState>, cx: &mut App) {
    let mut was_pointer = state.read(cx).tool() == Tool::Pointer;
    cx.observe(state, move |state, cx| {
        let is_pointer = state.read(cx).tool() == Tool::Pointer;
        if is_pointer && !was_pointer {
            platform::return_focus(cx);
        }
        was_pointer = is_pointer;
    })
    .detach();
}

fn display_under_mouse(cx: &App) -> Option<Rc<dyn PlatformDisplay>> {
    platform::display_under_mouse()
        .and_then(|id| cx.find_display(id))
        .or_else(|| cx.primary_display())
}

/// Takes the toolbar to the display the mouse is on whenever the user goes from
/// the pointer back to drawing. It stays in the same part of the display, where
/// the user has moved it to.
fn follow_mouse_display(state: &Entity<InkState>, toolbar: &mut Window, cx: &mut App) {
    let mut was_pointer = state.read(cx).tool() == Tool::Pointer;
    toolbar
        .observe(state, cx, move |state, toolbar, cx| {
            let is_pointer = state.read(cx).tool() == Tool::Pointer;
            if was_pointer
                && !is_pointer
                && let Some(to) = display_under_mouse(cx)
            {
                place_toolbar(&state, toolbar, &*to, cx);
            }
            was_pointer = is_pointer;
        })
        .detach();
}

/// When there are more buttons, or fewer, or when its place is forgotten.
fn resize_with_settings(state: &Entity<InkState>, toolbar: &mut Window, cx: &mut App) {
    let settings = state.read(cx).settings();
    let mut last = toolbar_size(settings);
    let mut had_place = settings.toolbar.is_some();
    toolbar
        .observe(state, cx, move |state, toolbar, cx| {
            let settings = state.read(cx).settings();
            let size = toolbar_size(settings);
            let has_place = settings.toolbar.is_some();
            let is_lost = std::mem::replace(&mut had_place, has_place) && !has_place;
            if (size != last || is_lost)
                && let Some(display) = toolbar.display(cx)
            {
                last = size;
                place_toolbar(&state, toolbar, &*display, cx);
            }
        })
        .detach();
}

/// In the same part of `display` as it is now in its own.
fn place_toolbar(
    state: &Entity<InkState>,
    toolbar: &mut Window,
    display: &dyn PlatformDisplay,
    cx: &mut App,
) {
    let settings = state.read(cx).settings();
    let (place, size) = (settings.toolbar, toolbar_size(settings));
    let bounds = toolbar_bounds(place, size, display.visible_bounds());
    if cfg!(any(test, not(target_os = "windows"))) {
        toolbar.resize(size);
    }
    platform::move_window(toolbar, bounds, display.id(), cx);
    if place.is_none() {
        let place = Place::of(bounds, display.visible_bounds());
        state.update(cx, |state, cx| state.set_toolbar_place(place, cx));
    }
}

/// Opens the window of each panel. It closes on its own.
fn open_panels_with_state(state: &Entity<InkState>, toolbar: &mut Window, cx: &mut App) {
    let mut last = state.read(cx).panel();
    toolbar
        .observe(state, cx, move |state, toolbar, cx| {
            let panel = state.read(cx).panel();
            if panel == last {
                return;
            }
            last = panel;
            if let Some(panel) = panel {
                open_panel(panel, &state, toolbar, cx).detach_and_log_err(cx);
                return;
            }
            take_focus_back(&state, toolbar, cx);
        })
        .detach();
}

/// So that the keys keep working, unless other apps are being used.
fn take_focus_back(state: &Entity<InkState>, toolbar: &mut Window, cx: &App) {
    let state = state.read(cx);
    if !state.is_hidden() && state.tool() != Tool::Pointer {
        toolbar.activate_window();
    }
}

/// Opens the settings window. It closes on its own.
fn open_settings_with_state(state: &Entity<InkState>, toolbar: &mut Window, cx: &mut App) {
    let mut was_open = false;
    toolbar
        .observe(state, cx, move |state, toolbar, cx| {
            let is_open = state.read(cx).is_settings_open();
            if is_open == was_open {
                return;
            }
            was_open = is_open;
            if is_open {
                open_settings(&state, toolbar, cx).detach_and_log_err(cx);
            } else {
                take_focus_back(&state, toolbar, cx);
            }
        })
        .detach();
}

fn open_settings(
    state: &Entity<InkState>,
    toolbar: &Window,
    cx: &mut App,
) -> Task<Result<WindowHandle<Root>>> {
    let display = toolbar.display(cx);
    let display_id = display.as_ref().map(|display| display.id());
    let bounds = display.map(|display| centered_bounds(SETTINGS_SIZE, display.visible_bounds()));
    let toolbar = toolbar.window_handle();
    let window = open_window(state, bounds, display_id, true, cx, {
        let state = state.clone();
        move |window, cx| {
            close_when(&state, window, cx, |state| !state.is_settings_open());
            cx.new(|cx| SettingsWindow::new(state, window, cx)).into()
        }
    });
    cx.spawn(async move |cx| {
        let window = window.await?;
        // Otherwise the overlay, which goes right below the toolbar, could end up
        // above it.
        toolbar.update(cx, |_, toolbar, cx| {
            window.update(cx, |_, window, cx| {
                platform::keep_above(window, toolbar, cx)
            })
        })??;
        Ok(window)
    })
}

/// Also if it happened while the window was opening.
fn close_when(
    state: &Entity<InkState>,
    window: &mut Window,
    cx: &mut App,
    is_over: impl Fn(&InkState) -> bool + 'static,
) {
    let close = move |state: &InkState, window: &mut Window| {
        if is_over(state) {
            window.remove_window();
        }
    };
    close(state.read(cx), window);
    window
        .observe(state, cx, move |state, window, cx| {
            close(state.read(cx), window)
        })
        .detach();
}

fn open_panel(
    panel: Panel,
    state: &Entity<InkState>,
    toolbar: &Window,
    cx: &mut App,
) -> Task<Result<WindowHandle<Root>>> {
    let display = toolbar.display(cx);
    let display_id = display.as_ref().map(|display| display.id());
    let bounds =
        display.map(|display| panel_bounds(panel, toolbar.bounds(), display.visible_bounds()));
    open_window(state, bounds, display_id, true, cx, {
        let state = state.clone();
        move |window, cx| {
            close_when(&state, window, cx, move |state| {
                state.panel() != Some(panel)
            });
            match panel {
                Panel::Color => cx.new(|cx| ColorPanel::new(state, window, cx)).into(),
                Panel::Opacity => cx.new(|cx| OpacityPanel::new(state, window, cx)).into(),
            }
        }
    })
}
