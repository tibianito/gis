//! Keeps the settings in a file of the user:
//! `%APPDATA%\gis\settings.json` on Windows.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::*;

use crate::settings::Settings;
use crate::state::InkState;

/// How long to wait before saving, because more changes usually follow.
const SAVE_DELAY: Duration = Duration::from_millis(500);

/// The ones of `path`, or the default ones if there are none yet.
pub fn load(path: &Path) -> Settings {
    let json = match fs::read(path) {
        Ok(json) => json,
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                eprintln!("The settings cannot be read: {error}");
            }
            return Settings::default();
        }
    };
    serde_json::from_slice(&json).unwrap_or_else(|error| {
        eprintln!("The settings are not valid, so the default ones are used: {error}");
        // Out of the way, so that saving does not lose it.
        let _ = fs::rename(path, path.with_extension("json.bad"));
        Settings::default()
    })
}

/// Saves the settings to `path` whenever they change, and before quitting.
pub fn save_changes(state: &Entity<InkState>, path: PathBuf, cx: &mut App) {
    let saver = cx.new(|cx| {
        cx.observe(state, |this: &mut Saver, _, cx| this.save_later(cx))
            .detach();
        Saver {
            path,
            saved: state.read(cx).settings().clone(),
            state: state.clone(),
            timer: None,
        }
    });
    // It also keeps it alive.
    cx.on_app_quit(move |cx| {
        saver.update(cx, |saver, cx| saver.save(cx));
        async {}
    })
    .detach();
}

/// Where they are, unless the system does not say.
pub fn path() -> Option<PathBuf> {
    let variable = |name| std::env::var_os(name).map(PathBuf::from);
    let folder = if cfg!(target_os = "windows") {
        variable("APPDATA")
    } else if cfg!(target_os = "macos") {
        variable("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        variable("XDG_CONFIG_HOME").or_else(|| variable("HOME").map(|home| home.join(".config")))
    };
    let folder = folder?;
    let (old, new) = (folder.join("screen-ink"), folder.join("gis"));
    // The app used to be called screen-ink: its settings come along. Not in the tests,
    // which must not touch the user's.
    if !cfg!(test) && !new.exists() && old.exists() {
        let _ = std::fs::rename(old, &new);
    }
    Some(new.join("settings.json"))
}

struct Saver {
    state: Entity<InkState>,
    path: PathBuf,
    saved: Settings,
    timer: Option<Task<()>>,
}

impl Saver {
    fn save_later(&mut self, cx: &mut Context<Self>) {
        if self.timer.is_some() || *self.state.read(cx).settings() == self.saved {
            return;
        }
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            // It only fails if the app is quitting, which also saves.
            let _ = this.update(cx, |this, cx| {
                this.timer = None;
                this.save(cx);
            });
        }));
    }

    fn save(&mut self, cx: &App) {
        let settings = self.state.read(cx).settings();
        if *settings == self.saved {
            return;
        }
        if let Err(error) = write(&self.path, settings) {
            eprintln!("The settings cannot be saved: {error}");
        }
        // Also if it fails, not to try again until there is something new.
        self.saved = settings.clone();
    }
}

fn write(path: &Path, settings: &Settings) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    // In two steps, so that there is never half a file.
    let new = path.with_extension("json.new");
    fs::write(&new, serde_json::to_vec_pretty(settings)?)?;
    fs::rename(new, path)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::{SAVE_DELAY, load, save_changes, write};
    use crate::drawing::custom_pen::ToolId;
    use crate::drawing::pen::{LineStyle, PenColor, Rgb};
    use crate::settings::{Appearance, Settings};
    use crate::state::InkState;
    use gpui_kit::{AppContext as _, TestAppContext};

    /// Of its own for each test, and removed at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("gis-{name}-{}", std::process::id());
            Self(std::env::temp_dir().join(name))
        }

        fn file(&self) -> PathBuf {
            self.0.join("settings.json")
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[gpui_kit::test]
    fn changes_are_saved(cx: &mut TestAppContext) {
        let folder = Folder::new("saved");
        let loaded = load(&folder.file());
        assert_eq!(loaded, Settings::default());
        let state = cx.new(|_| InkState::new(loaded));
        cx.update(|cx| save_changes(&state, folder.file(), cx));

        let color = Rgb::new(0x123456);
        state.update(cx, |state, cx| {
            state.set_custom_color(color, cx);
            state.toggle_swatch(color, cx);
        });
        cx.run_until_parked();
        assert!(!folder.file().exists(), "not right away");
        cx.executor().advance_clock(SAVE_DELAY);
        cx.run_until_parked();

        let saved = load(&folder.file());
        assert_eq!(
            saved,
            state.read_with(cx, |state, _| state.settings().clone())
        );
        assert_eq!(saved.custom_color, color);
        assert_eq!(saved.swatches.last(), Some(&color));
    }

    #[test]
    fn files_from_other_versions_are_valid() {
        let folder = Folder::new("versions");
        fs::create_dir_all(&folder.0).unwrap();
        fs::write(
            folder.file(),
            r##"{"custom_color": "#0a0B0c", "hidden_colors": ["red"], "new": 1}"##,
        )
        .unwrap();
        let expected = Settings {
            custom_color: Rgb::new(0x0a0b0c),
            ..Default::default()
        };
        assert_eq!(load(&folder.file()), expected);
    }

    #[gpui_kit::test]
    fn the_port_is_kept(cx: &mut TestAppContext) {
        let folder = Folder::new("port");
        fs::create_dir_all(&folder.0).unwrap();
        for (json, port) in [
            (r#"{"api_port": 5000}"#, Some(5000)),
            (r#"{"api_port": null}"#, None),
        ] {
            fs::write(folder.file(), json).unwrap();
            let state = cx.new(|_| InkState::new(load(&folder.file())));
            let settings = state.read_with(cx, |state, _| state.settings().clone());
            assert_eq!(settings.api_port, port);
        }
    }

    #[test]
    fn everything_can_be_written_by_hand() {
        let folder = Folder::new("by-hand");
        fs::create_dir_all(&folder.0).unwrap();
        let json = r##"{
            "shortcut": null,
            "appearance": "dark",
            "tools": [{"tool": "pen", "shown": true}, {"tool": 1, "shown": true}],
            "colors": [{"color": "#123456", "shown": true}],
            "pens": [{"id": 1, "name": "Dots", "draws": "line", "style": "dash-dot",
                      "color": "#00ff00", "width": 6, "opacity": 50}]
        }"##;
        fs::write(folder.file(), json).unwrap();
        let settings = load(&folder.file());
        assert_eq!(
            (&settings.shortcut, settings.appearance),
            (&None, Appearance::Dark)
        );
        let color = PenColor::Listed(0);
        assert_eq!(settings.shown_colors(), [color, PenColor::Custom]);
        assert_eq!(settings.rgb(color), Rgb::new(0x123456));
        let [pen] = &settings.pens[..] else {
            panic!("{:?}", settings.pens);
        };
        assert_eq!(
            (pen.slug().as_str(), pen.style),
            ("dots", LineStyle::DashDot)
        );
        let width: f32 = pen.width.into();
        assert_eq!((width, pen.opacity.percentage()), (6., 50.));
        let id = pen.id;
        let state = InkState::new(settings);
        let shown: Vec<_> = state.settings().shown_tools().collect();
        assert_eq!(shown.last(), Some(&ToolId::Pen(id)));

        write(&folder.file(), state.settings()).unwrap();
        assert_eq!(load(&folder.file()), *state.settings());
    }

    #[test]
    fn a_file_that_is_not_valid_is_kept_aside() {
        let folder = Folder::new("invalid");
        fs::create_dir_all(&folder.0).unwrap();
        fs::write(folder.file(), r#"{"custom_color": "red"}"#).unwrap();
        assert_eq!(load(&folder.file()), Settings::default());
        assert!(!folder.file().exists());
        assert!(folder.0.join("settings.json.bad").exists());
    }
}
