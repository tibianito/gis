//! The panel to choose the opacity, in its own window because
//! a slider would take too much room in the toolbar.

use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::drawing::pen::Opacity;
use crate::state::InkState;

pub struct OpacityPanel {
    state: Entity<InkState>,
    slider: Entity<SliderState>,
    _subscriptions: [Subscription; 2],
}

impl OpacityPanel {
    pub fn new(state: Entity<InkState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let percentage = state.read(cx).pen().opacity.percentage();
        let slider = cx.new(|_| {
            SliderState::new()
                .min(Opacity::MIN.percentage())
                .max(Opacity::MAX.percentage())
                .step(Opacity::STEP.into())
                .default_value(percentage)
        });
        let _subscriptions = [
            // The wheel also changes it.
            cx.observe_in(&state, window, |this, state, window, cx| {
                let percentage = state.read(cx).pen().opacity.percentage();
                if this.slider.read(cx).value().end() != percentage {
                    this.slider
                        .update(cx, |slider, cx| slider.set_value(percentage, window, cx));
                }
                cx.notify();
            }),
            cx.subscribe(&slider, |this, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(value) = event {
                    let opacity = Opacity::new(value.end());
                    this.state
                        .update(cx, |state, cx| state.set_opacity(opacity, cx));
                }
            }),
        ];
        // So that the arrow keys change it right away. It can only have focus
        // once it has been painted.
        window.on_next_frame(|window, cx| window.focus_next(cx));
        Self {
            state,
            slider,
            _subscriptions,
        }
    }
}

impl Render for OpacityPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let percentage = state.pen().opacity.percentage();
        let name = state.texts().opacity;
        h_flex()
            .id("opacity-panel")
            .test_support()
            .role(Role::Group)
            .aria_label(name)
            .size_full()
            .px_4()
            .gap_4()
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .child(Slider::new(&self.slider).accessibility_label(name))
            .child(
                div()
                    .flex_none()
                    // As wide as 100%, so that the slider does not move.
                    .w(px(32.))
                    .text_xs()
                    .text_right()
                    .child(format!("{percentage}%")),
            )
    }
}
