//! A combination of keys that works from any app.

use gpui_kit::Keystroke;
use serde::{Deserialize, Serialize};

use crate::i18n::{ENGLISH, Texts};

/// In a file, it is like `ctrl-alt-d`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Cmd on macOS.
    pub win: bool,
    /// As GPUI calls it: a character, or something like `pageup`.
    key: String,
}

/// Their names are in [`Texts::keys`], in the same order.
const NAMED_KEYS: [&str; 14] = [
    "space",
    "enter",
    "tab",
    "backspace",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "pageup",
    "pagedown",
    "insert",
    "delete",
];

/// Why some keys cannot be a shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadKeys {
    Key,
    /// It would stop working in the other apps.
    NoModifier,
}

impl BadKeys {
    pub fn label(self, texts: &Texts) -> &'static str {
        match self {
            BadKeys::Key => texts.bad_key,
            BadKeys::NoModifier => texts.bad_keys,
        }
    }
}

impl Default for Shortcut {
    fn default() -> Self {
        Self {
            ctrl: true,
            alt: true,
            shift: false,
            win: false,
            key: "d".into(),
        }
    }
}

impl Shortcut {
    /// The one that has just been pressed, or why it cannot be used.
    pub fn from_keystroke(keystroke: &Keystroke) -> Result<Self, BadKeys> {
        let keys = keystroke.modifiers;
        Self {
            ctrl: keys.control,
            alt: keys.alt,
            shift: keys.shift,
            win: keys.platform,
            key: keystroke.key.clone(),
        }
        .check()
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    /// From 1 to 24, for keys like F5.
    pub fn function_key(&self) -> Option<u8> {
        let number = self.key.strip_prefix('f')?.parse().ok()?;
        (1..=24).contains(&number).then_some(number)
    }

    fn check(self) -> Result<Self, BadKeys> {
        let is_function_key = self.function_key().is_some();
        let is_character = self.key.chars().count() == 1;
        let is_named = NAMED_KEYS.contains(&self.key.as_str());
        if !is_function_key && !is_character && !is_named {
            return Err(BadKeys::Key);
        }
        if !is_function_key && !(self.ctrl || self.alt || self.win) {
            return Err(BadKeys::NoModifier);
        }
        Ok(self)
    }
}

impl TryFrom<String> for Shortcut {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let text = text.to_lowercase();
        let mut shortcut = Self {
            ctrl: false,
            alt: false,
            shift: false,
            win: false,
            key: String::new(),
        };
        let mut key = text.as_str();
        // The key can also be a hyphen.
        while let Some((name, rest)) = key.split_once('-') {
            match name {
                "ctrl" => shortcut.ctrl = true,
                "alt" => shortcut.alt = true,
                "shift" => shortcut.shift = true,
                "win" | "cmd" => shortcut.win = true,
                _ => break,
            }
            key = rest;
        }
        shortcut.key = key.into();
        shortcut.check().map_err(|error| {
            let error = error.label(&ENGLISH);
            format!("`{text}` is not a shortcut like ctrl-alt-d: {error}")
        })
    }
}

impl From<Shortcut> for String {
    fn from(shortcut: Shortcut) -> Self {
        let names = shortcut.modifiers(["ctrl-", "alt-", "shift-", "win-"]);
        names.concat() + &shortcut.key
    }
}

impl Shortcut {
    /// The ones it has, out of these names.
    fn modifiers<'a>(&self, names: [&'a str; 4]) -> Vec<&'a str> {
        let is_used = [self.ctrl, self.alt, self.shift, self.win];
        let names = names.into_iter().zip(is_used);
        names
            .filter_map(|(name, is_used)| is_used.then_some(name))
            .collect()
    }
}

impl Shortcut {
    /// Like `Ctrl+Alt+D`.
    pub fn label(&self, texts: &Texts) -> String {
        let win = if cfg!(target_os = "macos") {
            "Cmd+"
        } else {
            "Win+"
        };
        let name = NAMED_KEYS.iter().position(|key| *key == self.key);
        let name = match name {
            Some(index) => texts.keys[index].into(),
            None => self.key.to_uppercase(),
        };
        self.modifiers(["Ctrl+", "Alt+", "Shift+", win]).concat() + &name
    }
}

#[cfg(test)]
mod tests {
    use super::Shortcut;
    use crate::i18n::ENGLISH;
    use gpui_kit::Keystroke;

    fn parse(text: &str) -> Result<Shortcut, String> {
        Shortcut::try_from(text.to_string())
    }

    #[test]
    fn shortcuts_survive_being_saved() {
        for (text, name) in [
            ("ctrl-alt-d", "Ctrl+Alt+D"),
            ("f9", "F9"),
            ("shift-f12", "Shift+F12"),
            ("ctrl--", "Ctrl+-"),
            ("alt-ñ", "Alt+Ñ"),
            ("ctrl-shift-pageup", "Ctrl+Shift+Page Up"),
        ] {
            let shortcut = parse(text).unwrap();
            assert_eq!(shortcut.label(&ENGLISH), name);
            assert_eq!(String::from(shortcut), text);
        }
        assert_eq!(parse("Alt-Ctrl-D"), Ok(Shortcut::default()));
    }

    #[test]
    fn some_keys_cannot_be_used() {
        for text in ["", "d", "shift-d", "ctrl-", "ctrl-escape", "ctrl-dd", "f25"] {
            assert!(parse(text).is_err(), "{text}");
        }
        for keys in ["ctrl", "shift", "a", "escape"] {
            let keystroke = Keystroke::parse(keys).unwrap();
            assert!(Shortcut::from_keystroke(&keystroke).is_err(), "{keys}");
        }
        let keystroke = Keystroke::parse("ctrl-alt-d").unwrap();
        assert_eq!(
            Shortcut::from_keystroke(&keystroke),
            Ok(Shortcut::default())
        );
    }
}
