//! The panel to choose the custom color, in its own window
//! because the toolbar has no room for it.

use gpui_kit::component::{ActiveTheme, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::drawing::pen::Rgb;
use crate::state::InkState;
use crate::ui::color_editor::ColorEditor;

pub struct ColorPanel {
    editor: Entity<ColorEditor>,
    _subscription: Subscription,
}

impl ColorPanel {
    pub fn new(state: Entity<InkState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let color = state.read(cx).pen().rgb;
        let editor = cx.new(|cx| ColorEditor::new(state.clone(), color, false, window, cx));
        let _subscription = cx.subscribe(&editor, move |_, _, color: &Rgb, cx| {
            state.update(cx, |state, cx| state.set_custom_color(*color, cx));
        });
        Self {
            editor,
            _subscription,
        }
    }
}

impl Render for ColorPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("color-panel")
            .role(Role::Group)
            .aria_label(self.editor.read(cx).texts(cx).custom_color)
            .size_full()
            .p_3()
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .child(self.editor.clone())
    }
}
