//! The colors to draw with: a list, and the one that is being changed.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Icon, Selectable, Sizable, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::{SettingsWindow, row};
use crate::drawing::pen::{PenColor, Rgb};
use crate::settings::Settings;
use crate::ui::color_editor::ColorEditor;
use crate::ui::stroke::color_dot;

impl SettingsWindow {
    pub(super) fn colors(&mut self, cx: &mut Context<Self>) -> Div {
        let texts = self.texts(cx);
        let restore = Button::new("restore-colors")
            .outline()
            .small()
            .label(texts.restore)
            .accessibility_label(texts.restore_colors)
            .on_click(Self::editing(cx, |settings| settings.restore_colors()));
        let content = h_flex()
            .items_start()
            .gap_5()
            .child(self.color_list(cx))
            .child(self.chosen_color(cx));
        v_flex()
            .gap_5()
            .child(row(texts.colors, texts.colors_info, restore, cx))
            .child(content)
    }

    fn color_list(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings(cx);
        let is_full = settings.colors.len() >= Settings::MAX_COLORS;
        let shown = settings.shown_colors();
        let listed = (0..settings.colors.len()).map(PenColor::Listed);
        let colors = listed.chain([PenColor::Custom]);
        let colors = colors.map(|color| (color, settings.rgb(color)));
        let colors: Vec<_> = colors.collect();
        let rows = colors.into_iter().map(|(color, rgb)| {
            let is_shown = shown.contains(&color);
            self.color_row(color, rgb, is_shown, is_shown && shown.len() == 1, cx)
        });
        let rows: Vec<_> = rows.collect();
        let add = Button::new("new-color")
            .outline()
            .small()
            .w_full()
            .icon(Icon::new(IconName::Plus))
            .label(self.texts(cx).new_color)
            .disabled(is_full)
            .on_click(cx.listener(|this, _, window, cx| {
                let add = |settings: &mut Settings| settings.add_color();
                let color = this
                    .state
                    .update(cx, |state, cx| state.edit_settings(cx, add));
                if let Some(color) = color {
                    this.choose_color(color, window, cx);
                }
            }));
        v_flex()
            .flex_none()
            .w(px(170.))
            .gap_1()
            .children(rows)
            .child(add)
    }

    fn color_row(
        &self,
        color: PenColor,
        rgb: Rgb,
        is_shown: bool,
        is_last: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let texts = self.texts(cx);
        let is_chosen = color == self.color;
        let (id, name) = (color.id(), color.full_label(rgb, texts));
        let content = h_flex()
            .w_full()
            .gap_2()
            .child(color_dot(color, rgb, cx))
            .child(color.label(texts));
        let choose = Button::new(SharedString::from(format!("edit-{id}")))
            .ghost()
            .small()
            .w_full()
            .accessibility_label(name.clone())
            .selected(is_chosen)
            .toggled(is_chosen)
            .child(content)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.choose_color(color, window, cx);
            }));
        let switch = Switch::new(SharedString::from(format!("show-{id}")))
            .small()
            .accessibility_label((texts.name_on_toolbar)(&name))
            .checked(is_shown)
            .disabled(is_last)
            .on_change(cx.listener(move |this, checked: &bool, _, cx| {
                this.edit(cx, |settings| settings.show_color(color, *checked));
            }));
        h_flex()
            .gap_2()
            .child(div().flex_1().min_w_0().child(choose))
            .child(switch)
    }

    fn chosen_color(&self, cx: &mut Context<Self>) -> Div {
        let texts = self.texts(cx);
        let name = self.color.label(texts);
        let title = h_flex()
            // Also without the button.
            .h_6()
            .justify_between()
            .child(div().font_semibold().child(name.clone()));
        let title = match self.color {
            PenColor::Custom => title,
            PenColor::Listed(index) => title.child(
                Button::new("delete-color")
                    .ghost()
                    .small()
                    .icon(Icon::new(IconName::Trash))
                    .accessibility_label((texts.delete_color)(&name))
                    .on_click(Self::editing(cx, move |settings| {
                        settings.remove_color(index);
                    })),
            ),
        };
        let editor = self.color_editor.as_ref().map(|(editor, _)| editor.clone());
        v_flex()
            .flex_1()
            .min_w_0()
            .gap_3()
            .child(title)
            .children(editor)
    }

    fn choose_color(&mut self, color: PenColor, window: &mut Window, cx: &mut Context<Self>) {
        self.color = color;
        // Another one, as the box for the code keeps what was typed in it.
        self.color_editor = None;
        self.check_color(window, cx);
        cx.notify();
    }

    /// The one that was chosen may be gone, or have changed somewhere else.
    pub(super) fn check_color(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.settings(cx);
        if let PenColor::Listed(index) = self.color {
            self.color = match settings.colors.len() {
                0 => PenColor::Custom,
                count => PenColor::Listed(index.min(count - 1)),
            };
        }
        let color = settings.rgb(self.color);
        let editor = self.color_editor.as_ref();
        if editor.is_some_and(|(editor, _)| editor.read(cx).color() == color) {
            return;
        }
        let state = self.state.clone();
        let editor = cx.new(|cx| ColorEditor::new(state, color, false, window, cx));
        let changed = cx.subscribe(&editor, |this, _, rgb: &Rgb, cx| {
            let (color, rgb) = (this.color, *rgb);
            this.edit(cx, |settings| settings.set_color(color, rgb));
        });
        self.color_editor = Some((editor, changed));
    }
}
