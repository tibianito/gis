//! gis: on-screen annotation and drawing for tutorials.
//!
//! This file only starts the application. Each folder explains what it has in its
//! `mod.rs`, and `README.md` lists all the files.

// Without a console window when opened with a double click. Debug builds keep it
// to show messages.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod api;
mod assets;
// Tests never open its window.
#[cfg(target_os = "windows")]
#[cfg_attr(test, allow(dead_code))]
mod direct2d;
mod drawing;
mod i18n;
mod mcp;
mod place;
mod settings;
mod state;
mod system;
#[cfg(test)]
mod tests;
mod ui;

use gpui_kit::AppContext as _;

use crate::state::InkState;
use crate::system::{hotkey, platform, tray};

fn main() {
    // An AI assistant starts it like this, to draw through the app that is open.
    if std::env::args().any(|argument| argument == "--mcp") {
        mcp::run();
        return;
    }
    if tray::show_running_instance() {
        eprintln!("gis is already running.");
        return;
    }

    gpui_kit::application()
        // Without them, icons are drawn blank.
        .with_assets(assets::Assets)
        .run(|cx| {
            actions::bind_keys(cx);
            // Must be called before using any GPUI Kit component.
            gpui_kit::init(cx);

            let path = settings::file::path();
            let settings = path
                .as_deref()
                .map(settings::file::load)
                .unwrap_or_default();
            let state = cx.new(|_| InkState::new(settings));
            if let Some(path) = path {
                settings::file::save_changes(&state, path, cx);
            }
            actions::init(&state, cx);
            platform::track_focus();
            hotkey::init(&state, cx);
            tray::init(&state, cx);
            api::init(&state, cx);
            ui::open(state, cx);
        });
}
