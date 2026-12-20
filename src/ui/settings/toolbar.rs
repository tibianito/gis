//! What is on the toolbar, and in which order.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::{SettingsWindow, row, with_value};
use crate::drawing::custom_pen::ToolId;
use crate::ui::stroke::{pen_icon, tool_icon};

impl SettingsWindow {
    pub(super) fn toolbar(&mut self, cx: &mut Context<Self>) -> Div {
        let texts = self.texts(cx);
        let restore = Button::new("restore-toolbar")
            .outline()
            .small()
            .label(texts.restore)
            .accessibility_label(texts.restore_toolbar)
            .on_click(Self::editing(cx, |settings| settings.restore_tools()));
        let opacity = self.settings(cx).toolbar_opacity.percentage();
        let slider = Slider::new(&self.toolbar_opacity).accessibility_label(texts.opacity);
        let slider = with_value(slider, format!("{opacity}%")).w(px(220.));
        v_flex()
            .gap_5()
            .child(row(texts.opacity, texts.toolbar_opacity_info, slider, cx))
            .child(row(texts.tools, texts.toolbar_items_info, restore, cx))
            .child(self.tool_list(cx))
    }

    fn tool_list(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings(cx);
        let tools = settings.tools.clone();
        let is_last_shown = settings.shown_tools().count() == 1;
        let count = tools.len();
        let rows = tools.into_iter().enumerate().map(|(i, item)| {
            let can_hide = !(item.shown && is_last_shown);
            let is_end = [i == 0, i + 1 == count];
            self.tool_row(item.tool, item.shown, can_hide, is_end, cx)
                .when(i > 0, |this| this.border_t_1())
        });
        let rows: Vec<_> = rows.collect();
        v_flex()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .children(rows)
    }

    /// `is_end` says if it is the first one and if it is the last one.
    fn tool_row(
        &self,
        tool: ToolId,
        shown: bool,
        can_hide: bool,
        is_end: [bool; 2],
        cx: &mut Context<Self>,
    ) -> Div {
        let texts = self.texts(cx);
        let (icon, name) = match tool {
            ToolId::Tool(tool) => (
                div().child(tool_icon(tool).small()),
                tool.label(texts).to_string(),
            ),
            ToolId::Pen(id) => {
                let pen = self.settings(cx).pen(id);
                let name = pen.map(|pen| pen.label(texts)).unwrap_or_default();
                (div().children(pen.map(|pen| pen_icon(pen, cx))), name)
            }
        };
        let id = tool.id();
        let step = |forward: bool, cx: &mut Context<Self>| {
            let (verb, icon, label) = match forward {
                false => ("before", IconName::ChevronUp, texts.move_before),
                true => ("after", IconName::ChevronDown, texts.move_after),
            };
            Button::new(SharedString::from(format!("{id}-{verb}")))
                .ghost()
                .xsmall()
                .icon(Icon::new(icon))
                .accessibility_label(label(&name))
                .disabled(is_end[usize::from(forward)])
                .on_click(Self::editing(cx, move |settings| {
                    settings.move_tool(tool, forward);
                }))
        };
        let (before, after) = (step(false, cx), step(true, cx));
        let switch = Switch::new(SharedString::from(format!("show-{id}")))
            .small()
            .accessibility_label((texts.name_on_toolbar)(&name))
            .checked(shown)
            .disabled(!can_hide)
            .on_change(cx.listener(move |this, checked: &bool, _, cx| {
                this.edit(cx, |settings| settings.show_tool(tool, *checked));
            }));
        h_flex()
            .gap_3()
            .px_3()
            .py(px(5.))
            .border_color(cx.theme().border)
            .child(h_flex().w_5().justify_center().child(icon))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(h_flex().child(before).child(after))
            .child(switch)
    }
}
