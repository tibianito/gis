//! The pens of the user: a list, and the one that is being changed.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Selectable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::SettingsWindow;
use super::pen_editor::PenEditor;
use crate::drawing::custom_pen::{PenId, ToolId};
use crate::settings::Settings;
use crate::ui::stroke::pen_icon;

impl SettingsWindow {
    pub(super) fn pens(&mut self, cx: &mut Context<Self>) -> Div {
        let editor = match &self.pen_editor {
            Some(editor) => div().flex_1().min_w_0().child(editor.clone()),
            None => div()
                .flex_1()
                .min_w_0()
                .text_color(cx.theme().muted_foreground)
                .child(self.texts(cx).pens_info),
        };
        h_flex()
            .items_start()
            .gap_5()
            .child(self.pen_list(cx))
            .child(editor)
    }

    fn pen_list(&self, cx: &mut Context<Self>) -> Div {
        let texts = self.texts(cx);
        let settings = self.settings(cx);
        let is_full = settings.pens.len() >= Settings::MAX_PENS;
        let chosen = self.pen_editor.as_ref().map(|editor| editor.read(cx).id());
        let pens = settings.pens.clone();
        let pens = pens.into_iter().map(|pen| {
            let id = pen.id;
            let is_chosen = chosen == Some(id);
            let name = div().flex_1().min_w_0().truncate().child(pen.label(texts));
            let content = h_flex()
                .w_full()
                .gap_2()
                .child(pen_icon(&pen, cx))
                .child(name);
            Button::new(SharedString::from(format!("edit-{}", ToolId::Pen(id).id())))
                .ghost()
                .small()
                .w_full()
                .accessibility_label(pen.label(texts))
                .selected(is_chosen)
                .toggled(is_chosen)
                .child(content)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.choose_pen(id, window, cx);
                }))
        });
        let pens: Vec<_> = pens.collect();
        let add = Button::new("new-pen")
            .outline()
            .small()
            .w_full()
            .icon(Icon::new(IconName::Plus))
            .label(texts.new_pen)
            .disabled(is_full)
            .on_click(cx.listener(|this, _, window, cx| {
                let add = |settings: &mut Settings| settings.add_pen();
                let id = this
                    .state
                    .update(cx, |state, cx| state.edit_settings(cx, add));
                if let Some(id) = id {
                    this.choose_pen(id, window, cx);
                }
            }));
        v_flex()
            .flex_none()
            .w(px(130.))
            .gap_1()
            .children(pens)
            .child(add)
    }

    fn choose_pen(&mut self, id: PenId, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.clone();
        self.pen_editor = PenEditor::open(state, id, window, cx);
        cx.notify();
    }

    /// The one that was chosen may be gone.
    pub(super) fn check_pen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.settings(cx);
        let chosen = self.pen_editor.as_ref().map(|editor| editor.read(cx).id());
        if chosen.is_some_and(|id| settings.pen(id).is_some()) {
            return;
        }
        let first = settings.pens.first().map(|pen| pen.id);
        self.pen_editor = None;
        if let Some(id) = first {
            self.choose_pen(id, window, cx);
        }
    }
}
