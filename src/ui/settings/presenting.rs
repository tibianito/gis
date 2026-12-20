//! What helps others follow what is on the screen: the mark around the mouse and
//! the spotlight.

use gpui_kit::component::button::*;
use gpui_kit::component::slider::{Slider, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Selectable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::{row, setting_slider, with_value};
use crate::drawing::pen::{Area, Opacity, Rgb};
use crate::drawing::pointer::{PointerMark, PointerStyle};
use crate::settings::Settings;
use crate::state::InkState;
use crate::ui::color_editor::ColorEditor;

pub struct Presenting {
    state: Entity<InkState>,
    size: Entity<SliderState>,
    color: Entity<ColorEditor>,
    darkness: Entity<SliderState>,
    _subscriptions: Vec<Subscription>,
}

impl Presenting {
    pub fn new(state: Entity<InkState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (size, size_changes) = setting_slider(
            &state,
            PointerStyle::MIN_SIZE..=PointerStyle::MAX_SIZE,
            8.,
            |settings| settings.pointer.size,
            |settings, size| settings.pointer.size = size,
            window,
            cx,
        );
        let (darkness, darkness_changes) = setting_slider(
            &state,
            Opacity::MIN.percentage()..=Opacity::MAX.percentage(),
            Opacity::STEP.into(),
            |settings| settings.spotlight.darkness.percentage(),
            |settings, darkness| settings.spotlight.darkness = Opacity::new(darkness),
            window,
            cx,
        );
        let color = state.read(cx).settings().pointer.color;
        let color = cx.new(|cx| ColorEditor::new(state.clone(), color, true, window, cx));
        let mut subscriptions = vec![
            cx.observe(&state, |_, _, cx| cx.notify()),
            cx.subscribe(&color, |this, _, color: &Rgb, cx| {
                let color = *color;
                this.edit(cx, |settings| settings.pointer.color = color);
            }),
        ];
        subscriptions.extend(size_changes);
        subscriptions.extend(darkness_changes);
        Self {
            state,
            size,
            color,
            darkness,
            _subscriptions: subscriptions,
        }
    }

    fn edit(&self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Settings)) {
        self.state
            .update(cx, |state, cx| state.edit_settings(cx, edit));
    }

    /// One of several of which only one is chosen.
    fn option(
        id: &'static str,
        label: &'static str,
        is_current: bool,
        cx: &mut Context<Self>,
        choose: impl Fn(&mut Settings) + 'static,
    ) -> Button {
        Button::new(id)
            .outline()
            .small()
            .label(label)
            .selected(is_current)
            .toggled(is_current)
            .on_click(cx.listener(move |this, _, _, cx| this.edit(cx, &choose)))
    }

    fn pointer(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.state.read(cx).settings();
        let (texts, style) = (settings.texts(), settings.pointer);
        let marks = PointerMark::ALL.map(|mark| {
            let label = mark.label(texts);
            Self::option(mark.id(), label, mark == style.mark, cx, move |settings| {
                settings.pointer.mark = mark;
            })
        });
        let marks = h_flex().gap_1().children(marks);
        let this =
            v_flex()
                .gap_5()
                .child(row(texts.pointer_mark, texts.pointer_mark_info, marks, cx));
        if style.mark == PointerMark::None {
            return this;
        }
        let diameter = format!("{} px", f32::from(style.diameter()).round());
        let size = Slider::new(&self.size).accessibility_label(texts.size);
        let clicks = Switch::new("shows-clicks")
            .accessibility_label(texts.clicks)
            .checked(style.shows_clicks)
            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                this.edit(cx, |settings| settings.pointer.shows_clicks = *checked);
            }));
        this.child(
            h_flex()
                .gap_4()
                .child(div().flex_1().child(texts.size))
                .child(with_value(size, diameter).w(px(220.))),
        )
        .child(row(texts.clicks, texts.clicks_info, clicks, cx))
        .child(self.color.clone())
    }

    fn spotlight(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.state.read(cx).settings();
        let (texts, spotlight) = (settings.texts(), settings.spotlight);
        let areas = Area::ALL.map(|area| {
            let is_current = area == spotlight.area;
            Self::option(area.id(), area.label(texts), is_current, cx, move |it| {
                it.spotlight.area = area;
            })
        });
        let areas = h_flex().gap_1().children(areas);
        let darkness = Slider::new(&self.darkness).accessibility_label(texts.darkness);
        let percentage = format!("{}%", spotlight.darkness.percentage());
        v_flex()
            .gap_5()
            .child(row(texts.spotlight, texts.spotlight_info, areas, cx))
            .child(
                h_flex()
                    .gap_4()
                    .child(div().flex_1().child(texts.darkness))
                    .child(with_value(darkness, percentage).w(px(220.))),
            )
    }
}

impl Render for Presenting {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_5()
            .child(self.pointer(cx))
            .child(div().h_px().w_full().bg(cx.theme().border))
            .child(self.spotlight(cx))
    }
}
