//! The global shortcut, the appearance and how the app behaves.

use gpui_kit::component::button::*;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, Selectable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::{SettingsWindow, problem, row};
use crate::i18n::Language;
use crate::settings::Appearance;
use crate::system::shortcut::Shortcut;

impl SettingsWindow {
    pub(super) fn general(&mut self, cx: &mut Context<Self>) -> Div {
        v_flex()
            .gap_5()
            // There is none yet on the others.
            .when(cfg!(target_os = "windows"), |this| {
                this.child(self.shortcut(cx))
            })
            .child(self.language(cx))
            .child(self.appearance(cx))
            .child(self.start(cx))
            .child(self.api(cx))
            .child(self.screenshots(cx))
            .child(div().h_px().bg(cx.theme().border))
            .child(self.restore(cx))
    }

    fn shortcut(&self, cx: &mut Context<Self>) -> Div {
        let state = self.state.read(cx);
        let texts = state.texts();
        let shortcut = state.settings().shortcut.clone();
        let is_recording = self.recorder.is_some();
        let label = match &shortcut {
            _ if is_recording => texts.press_keys.into(),
            Some(shortcut) => shortcut.label(texts),
            None => texts.shortcut_none.into(),
        };
        let error = match (self.shortcut_error, &shortcut) {
            (Some(error), _) => Some(error.label(texts).to_string()),
            (None, Some(shortcut)) if state.problems().shortcut && !is_recording => {
                Some((texts.shortcut_taken)(&shortcut.label(texts)))
            }
            _ => None,
        };
        let change = Button::new("shortcut")
            .outline()
            .small()
            .w(px(140.))
            .label(label.clone())
            .accessibility_label((texts.shortcut_is)(&label))
            .selected(is_recording)
            .on_click(cx.listener(|this, _, window, cx| {
                if this.recorder.is_some() {
                    this.stop_recording(cx);
                } else {
                    this.start_recording(window, cx);
                }
            }));
        let remove = Button::new("remove-shortcut")
            .ghost()
            .small()
            .label(texts.remove)
            .accessibility_label(texts.remove_shortcut)
            .disabled(shortcut.is_none())
            .on_click(cx.listener(|this, _, _, cx| {
                this.stop_recording(cx);
                this.edit(cx, |settings| settings.shortcut = None);
            }));
        let description = if is_recording {
            texts.press_keys_info
        } else {
            texts.shortcut_info
        };
        let control = h_flex().gap_1().child(change).child(remove);
        v_flex()
            .gap_1()
            .child(row(texts.shortcut, description, control, cx))
            .children(error.map(|error| problem(error, cx)))
    }

    fn start_recording(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.state
            .update(cx, |state, cx| state.record_shortcut(true, cx));
        let this = cx.weak_entity();
        let window = window.window_handle();
        // Before anything else, since the keys may already do something.
        self.recorder = Some(cx.intercept_keystrokes(move |event, source, cx| {
            if source.window_handle() != window {
                return;
            }
            cx.stop_propagation();
            // It only fails if the window is gone.
            let _ = this.update(cx, |this, cx| this.record(&event.keystroke, cx));
        }));
        cx.notify();
    }

    fn record(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) {
        if keystroke.is_modifier_key() {
            return;
        }
        if keystroke.key == "escape" {
            self.stop_recording(cx);
            return;
        }
        match Shortcut::from_keystroke(keystroke) {
            Ok(shortcut) => {
                self.edit(cx, |settings| settings.shortcut = Some(shortcut));
                self.stop_recording(cx);
            }
            Err(error) => {
                self.shortcut_error = Some(error);
                cx.notify();
            }
        }
    }

    pub(super) fn stop_recording(&mut self, cx: &mut Context<Self>) {
        self.shortcut_error = None;
        if self.recorder.take().is_some() {
            self.state
                .update(cx, |state, cx| state.record_shortcut(false, cx));
            cx.notify();
        }
    }

    fn language(&self, cx: &mut Context<Self>) -> Div {
        let texts = self.texts(cx);
        let current = self.settings(cx).language;
        let options = Language::ALL.map(|language| {
            let is_current = language == current;
            Button::new(language.id())
                .outline()
                .small()
                .label(language.label(texts))
                .selected(is_current)
                .toggled(is_current)
                .on_click(Self::editing(cx, move |settings| {
                    settings.language = language;
                }))
        });
        let options = h_flex().gap_1().children(options);
        row(texts.language, texts.language_info, options, cx)
    }

    fn appearance(&self, cx: &mut Context<Self>) -> Div {
        let texts = self.texts(cx);
        let current = self.settings(cx).appearance;
        let options = Appearance::ALL.map(|appearance| {
            let is_current = appearance == current;
            Button::new(appearance.id())
                .outline()
                .small()
                .label(appearance.label(texts))
                .selected(is_current)
                .toggled(is_current)
                .on_click(Self::editing(cx, move |settings| {
                    settings.appearance = appearance;
                }))
        });
        let options = h_flex().gap_1().children(options);
        row(texts.appearance, texts.appearance_info, options, cx)
    }

    fn start(&self, cx: &mut Context<Self>) -> Div {
        let texts = self.texts(cx);
        let name = texts.start_pointer;
        let switch = Switch::new("starts-with-pointer")
            .accessibility_label(name)
            .checked(self.settings(cx).starts_with_pointer)
            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                this.edit(cx, |settings| settings.starts_with_pointer = *checked);
            }));
        row(name, texts.start_pointer_info, switch, cx)
    }

    fn api(&self, cx: &mut Context<Self>) -> Div {
        let texts = self.texts(cx);
        let name = texts.api;
        let port = self.settings(cx).api_port;
        let is_taken = self.state.read(cx).problems().api;
        let switch = Switch::new("api")
            .accessibility_label(name)
            .checked(port.is_some())
            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                let port = this.api_port;
                this.edit(cx, |settings| settings.api_port = checked.then_some(port));
            }));
        let address = (texts.api_info)(port.unwrap_or(self.api_port));
        let error = port.filter(|_| is_taken).map(texts.api_taken);
        v_flex()
            .gap_1()
            .child(row(name, address, switch, cx))
            .children(error.map(|error| problem(error, cx)))
    }

    /// Only through the API, so it does nothing while that is off.
    fn screenshots(&self, cx: &mut Context<Self>) -> Div {
        let texts = self.texts(cx);
        let name = texts.screenshots;
        let settings = self.settings(cx);
        let switch = Switch::new("screenshots")
            .accessibility_label(name)
            .checked(settings.allows_screenshots)
            .disabled(settings.api_port.is_none())
            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                this.edit(cx, |settings| settings.allows_screenshots = *checked);
            }));
        row(name, texts.screenshots_info, switch, cx)
    }

    fn restore(&self, cx: &mut Context<Self>) -> Div {
        let texts = self.texts(cx);
        if !self.is_restoring {
            let restore = Button::new("restore")
                .outline()
                .small()
                .label(texts.restore)
                .accessibility_label(texts.restore_all)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.is_restoring = true;
                    cx.notify();
                }));
            return row(texts.restore_all, texts.restore_all_info, restore, cx);
        }
        let cancel = Button::new("cancel-restore")
            .ghost()
            .small()
            .label(texts.cancel)
            .on_click(cx.listener(|this, _, _, cx| {
                this.is_restoring = false;
                cx.notify();
            }));
        let confirm = Button::new("confirm-restore")
            .danger()
            .small()
            .label(texts.restore)
            .on_click(cx.listener(|this, _, _, cx| {
                this.is_restoring = false;
                this.api_port = crate::api::DEFAULT_PORT;
                this.state
                    .update(cx, |state, cx| state.restore_defaults(cx));
            }));
        row(
            texts.restore_all_ask,
            texts.restore_all_warning,
            // Not where the first button was, in case of a double click.
            h_flex().gap_1().child(confirm).child(cancel),
            cx,
        )
    }
}
