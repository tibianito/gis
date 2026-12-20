//! Sliders, a box for codes and the saved colors, to choose any color.

use gpui_kit::assets::IconName;
use gpui_kit::base::{ColorPickerState, ColorSwatch};
use gpui_kit::component::button::*;
use gpui_kit::component::input::Input;
use gpui_kit::component::slider::{Slider, SliderState};
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::drawing::pen::Rgb;
use crate::i18n::Texts;
use crate::settings::Settings;
use crate::state::InkState;

/// It emits the color each time it changes.
pub struct ColorEditor {
    state: Entity<InkState>,
    color: Rgb,
    /// Whether to show the ones of the settings along with the saved ones.
    has_listed_colors: bool,
    picker: Entity<ColorPickerState>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<Rgb> for ColorEditor {}

impl ColorEditor {
    pub fn new(
        state: Entity<InkState>,
        color: Rgb,
        has_listed_colors: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let picker = cx.new(|cx| ColorPickerState::new(window, cx).default_value(color));
        let _subscriptions = [
            // The saved ones may change.
            cx.observe(&state, |_, _, cx| cx.notify()),
            // Not only when a color is committed, so that it also changes while
            // typing it.
            cx.observe(&picker, |this, picker, cx| {
                let color = picker.read(cx).displayed_color().map(Rgb::from);
                if let Some(color) = color.filter(|color| *color != this.color) {
                    this.color = color;
                    cx.emit(color);
                }
                cx.notify();
            }),
        ];
        Self {
            state,
            color,
            has_listed_colors,
            picker,
            _subscriptions,
        }
    }

    pub fn color(&self) -> Rgb {
        self.color
    }

    pub fn texts(&self, cx: &App) -> &'static Texts {
        self.state.read(cx).texts()
    }

    fn hex(&self, cx: &mut Context<Self>) -> Div {
        let state = self.state.read(cx);
        let color = self.color;
        let is_saved = state.swatches().contains(&color);
        let is_full = state.swatches().len() >= Settings::MAX_SWATCHES;
        let texts = state.texts();
        let (icon, label, full) = if is_saved {
            (IconName::Trash, texts.remove, texts.remove_color)
        } else {
            (IconName::Plus, texts.save, texts.save_color)
        };
        h_flex()
            .gap_2()
            .child(
                div()
                    .flex_none()
                    .size_6()
                    .rounded(cx.theme().radius)
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(Hsla::from(color)),
            )
            .child(Input::new(self.picker.read(cx).hex_input()).small())
            .child(
                Button::new("toggle-swatch")
                    .small()
                    .flex_none()
                    .icon(Icon::new(icon))
                    .label(label)
                    .accessibility_label(full(&color.to_string()))
                    .disabled(is_full && !is_saved)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.state
                            .update(cx, |state, cx| state.toggle_swatch(color, cx));
                    })),
            )
    }

    fn sliders(&self, cx: &App) -> Div {
        let texts = self.texts(cx);
        let picker = self.picker.read(cx);
        // Not the one in the state, which loses the hue of grays.
        let Hsla { h, s, l, .. } = picker.displayed_color().unwrap_or_default();
        let sliders = picker.sliders();
        let hues = (0..=6).map(|i| hsla(i as f32 / 6., 1., 0.5, 1.)).collect();
        let saturations = vec![hsla(h, 0., l, 1.), hsla(h, 1., l, 1.)];
        let lightnesses = vec![hsla(h, s, 0., 1.), hsla(h, s, 0.5, 1.), hsla(h, s, 1., 1.)];
        v_flex()
            .child(slider(texts.hue, sliders.hue(), hues, cx))
            .child(slider(
                texts.saturation,
                sliders.saturation(),
                saturations,
                cx,
            ))
            .child(slider(
                texts.lightness,
                sliders.lightness(),
                lightnesses,
                cx,
            ))
    }

    fn swatches(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let current = self.color;
        let listed = state.settings().colors.iter().map(|item| item.color);
        let listed = listed.filter(|_| self.has_listed_colors);
        let mut colors: Vec<Rgb> = Vec::new();
        for color in listed.chain(state.swatches().iter().copied()) {
            if !colors.contains(&color) {
                colors.push(color);
            }
        }
        let (ring, border) = (cx.theme().ring, cx.theme().border);
        h_flex()
            .id("swatches")
            .role(Role::RadioGroup)
            .aria_label(state.texts().colors)
            .flex_wrap()
            .gap(px(6.))
            .children(colors.into_iter().map(|color| {
                let is_current = color == current;
                let id = SharedString::from(format!("swatch-{color}"));
                let swatch = ColorSwatch::new("color", color.into())
                    .accessibility_label(color.to_string())
                    .selected(is_current)
                    .size(px(22.))
                    .rounded(px(4.))
                    .bg(Hsla::from(color))
                    .border_1()
                    .border_color(border)
                    .when(is_current, |this| this.border_2().border_color(ring))
                    .on_click({
                        let picker = self.picker.clone();
                        move |color, _, window, cx| {
                            picker.update(cx, |picker, cx| picker.set_value(color, window, cx));
                        }
                    });
                div().id(id).test_support().child(swatch)
            }))
    }
}

impl Render for ColorEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.picker
            .update(cx, |picker, cx| picker.sync_pending_value(window, cx));
        v_flex()
            .gap_3()
            .child(self.hex(cx))
            .child(self.sliders(cx))
            .child(self.swatches(cx))
    }
}

/// Above a strip with the color it would give at each point.
fn slider(name: &'static str, state: &Entity<SliderState>, colors: Vec<Hsla>, cx: &App) -> Div {
    let pairs = colors.windows(2).map(|pair| {
        div().flex_1().h_full().bg(linear_gradient(
            90.,
            linear_color_stop(pair[0], 0.),
            linear_color_stop(pair[1], 1.),
        ))
    });
    h_flex()
        .relative()
        .h_7()
        .child(
            h_flex()
                .absolute()
                .left_0()
                .right_0()
                .h_2()
                .children(pairs.collect::<Vec<_>>()),
        )
        .child(
            Slider::new(state)
                .accessibility_label(name)
                .bg(transparent_black())
                // Of the thumb.
                .text_color(cx.theme().foreground),
        )
}
