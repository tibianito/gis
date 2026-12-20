//! The settings window. Every change applies, and is saved, right away.

mod colors;
mod general;
mod pen_editor;
mod pens;
mod presenting;
mod toolbar;

use std::ops::RangeInclusive;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme, Icon, Selectable, Sizable, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::actions::{Delete, Dismiss, Duplicate, Redo, SelectAll, Undo};
use crate::drawing::pen::{Opacity, PenColor};
use crate::i18n::Texts;
use crate::settings::Settings;
use crate::state::InkState;
use crate::system::shortcut::BadKeys;
use crate::ui::color_editor::ColorEditor;
use crate::ui::settings::pen_editor::PenEditor;
use crate::ui::settings::presenting::Presenting;

pub const SETTINGS_SIZE: Size<Pixels> = size(px(560.), px(590.));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    General,
    Toolbar,
    Colors,
    Pens,
    Presenting,
}

impl Page {
    const ALL: [Page; 5] = [
        Page::General,
        Page::Toolbar,
        Page::Colors,
        Page::Pens,
        Page::Presenting,
    ];

    /// Stable identifier, used as the button's `ElementId`.
    fn id(self) -> &'static str {
        match self {
            Page::General => "page-general",
            Page::Toolbar => "page-toolbar",
            Page::Colors => "page-colors",
            Page::Pens => "page-pens",
            Page::Presenting => "page-presenting",
        }
    }

    fn label(self, texts: &Texts) -> &'static str {
        match self {
            Page::General => texts.page_general,
            Page::Toolbar => texts.page_toolbar,
            Page::Colors => texts.colors,
            Page::Pens => texts.page_pens,
            Page::Presenting => texts.page_presenting,
        }
    }
}

pub struct SettingsWindow {
    state: Entity<InkState>,
    page: Page,
    focus: FocusHandle,
    /// Takes the keys while waiting for the ones of the shortcut.
    recorder: Option<Subscription>,
    /// What is wrong with the last keys.
    shortcut_error: Option<BadKeys>,
    /// To go back to it when turning it on again.
    api_port: u16,
    /// Whether it is asking if the defaults should be restored.
    is_restoring: bool,
    /// The color that is chosen, and its editor.
    color: PenColor,
    color_editor: Option<(Entity<ColorEditor>, Subscription)>,
    /// The one of the pen that is chosen.
    pen_editor: Option<Entity<PenEditor>>,
    toolbar_opacity: Entity<SliderState>,
    /// Its page, once it has been opened.
    presenting: Option<Entity<Presenting>>,
    _subscriptions: [Subscription; 4],
}

impl SettingsWindow {
    pub fn new(state: Entity<InkState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        // The keys only reach it if something in it has focus.
        focus.focus(window, cx);
        window.on_window_should_close(cx, {
            let state = state.clone();
            move |_, cx| {
                state.update(cx, |state, cx| state.close_settings(cx));
                true
            }
        });
        let (toolbar_opacity, [slider_moved, opacity_changed]) = setting_slider(
            &state,
            Opacity::MIN.percentage()..=Opacity::MAX.percentage(),
            Opacity::STEP.into(),
            |settings| settings.toolbar_opacity.percentage(),
            |settings, opacity| settings.toolbar_opacity = Opacity::new(opacity),
            window,
            cx,
        );
        let _subscriptions = [
            slider_moved,
            opacity_changed,
            cx.observe_in(&state, window, |this, _, window, cx| {
                this.check_color(window, cx);
                this.check_pen(window, cx);
                cx.notify();
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.stop_recording(cx);
                }
            }),
        ];
        let port = state.read(cx).settings().api_port;
        let mut this = Self {
            state,
            page: Page::General,
            focus,
            recorder: None,
            shortcut_error: None,
            api_port: port.unwrap_or(crate::api::DEFAULT_PORT),
            is_restoring: false,
            color: PenColor::Listed(0),
            color_editor: None,
            pen_editor: None,
            toolbar_opacity,
            presenting: None,
            _subscriptions,
        };
        this.check_color(window, cx);
        this.check_pen(window, cx);
        this
    }

    fn settings<'a>(&self, cx: &'a App) -> &'a Settings {
        self.state.read(cx).settings()
    }

    fn texts(&self, cx: &App) -> &'static Texts {
        self.settings(cx).texts()
    }

    fn edit(&self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Settings)) {
        self.state
            .update(cx, |state, cx| state.edit_settings(cx, edit));
    }

    /// A handler that changes the settings.
    fn editing<E>(
        cx: &mut Context<Self>,
        edit: impl Fn(&mut Settings) + 'static,
    ) -> impl Fn(&E, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _: &E, _, cx| this.edit(cx, &edit))
    }

    fn header(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let texts = self.texts(cx);
        let pages = Page::ALL.into_iter().map(|page| {
            let is_open = page == self.page;
            Button::new(page.id())
                .ghost()
                .small()
                .label(page.label(texts))
                .selected(is_open)
                .toggled(is_open)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.stop_recording(cx);
                    this.is_restoring = false;
                    this.page = page;
                    if page == Page::Presenting {
                        // Another one, as the color may have been restored.
                        let state = this.state.clone();
                        let new = cx.new(|cx| Presenting::new(state, window, cx));
                        this.presenting = Some(new);
                    }
                    cx.notify();
                }))
        });
        let pages = h_flex().occlude().gap_1().children(pages);
        let close = Button::new("close-settings")
            .ghost()
            .small()
            .icon(Icon::new(IconName::X))
            .accessibility_label(texts.close)
            .on_click(cx.listener(|this, _, _, cx| {
                this.state.update(cx, |state, cx| state.close_settings(cx));
            }));
        h_flex()
            .id("settings-header")
            .flex_none()
            .gap_4()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(cx.theme().border)
            // As the toolbar.
            .window_control_area(WindowControlArea::Drag)
            .when(cfg!(not(target_os = "windows")), |this| {
                this.on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
            })
            .child(div().font_semibold().child(texts.settings))
            .child(pages)
            .child(div().flex_1())
            .child(div().occlude().child(close))
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.page {
            Page::General => self.general(cx).into_any_element(),
            Page::Toolbar => self.toolbar(cx).into_any_element(),
            Page::Colors => self.colors(cx).into_any_element(),
            Page::Pens => self.pens(cx).into_any_element(),
            Page::Presenting => div().children(self.presenting.clone()).into_any_element(),
        };
        // Each one has its own place when scrolling.
        let content = div()
            .id(SharedString::from(format!("{}-content", self.page.id())))
            .flex_1()
            .min_h_0()
            .p_4()
            .child(page)
            .overflow_y_scrollbar();
        v_flex()
            .id("settings-window")
            .test_support()
            .role(Role::Dialog)
            .aria_label(self.texts(cx).settings)
            .track_focus(&self.focus)
            // The ones of the drawing have nothing to do with this window.
            .on_action(|_: &Undo, _, _| {})
            .on_action(|_: &Redo, _, _| {})
            .on_action(|_: &Delete, _, _| {})
            .on_action(|_: &SelectAll, _, _| {})
            .on_action(|_: &Duplicate, _, _| {})
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| {
                this.state.update(cx, |state, cx| state.close_settings(cx));
            }))
            .size_full()
            .text_sm()
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.header(cx))
            .child(content)
    }
}

/// A setting, with what it is for, and its control to the right.
fn row(
    name: &'static str,
    description: impl Into<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    let text = v_flex().flex_1().min_w_0().child(name).child(
        div()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(description.into()),
    );
    h_flex()
        .gap_4()
        .child(text)
        .child(div().flex_none().child(control))
}

/// A slider for one of the settings, and what keeps both the same.
fn setting_slider<T: 'static>(
    state: &Entity<InkState>,
    range: RangeInclusive<f32>,
    step: f32,
    read: impl Fn(&Settings) -> f32 + 'static,
    write: impl Fn(&mut Settings, f32) + 'static,
    window: &mut Window,
    cx: &mut Context<T>,
) -> (Entity<SliderState>, [Subscription; 2]) {
    let value = read(state.read(cx).settings());
    let slider = cx.new(|_| {
        SliderState::new()
            .min(*range.start())
            .max(*range.end())
            .step(step)
            .default_value(value)
    });
    let moved = cx.subscribe(&slider, {
        let state = state.clone();
        move |_, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(value) = event {
                let edit = |settings: &mut Settings| write(settings, value.end());
                state.update(cx, |state, cx| state.edit_settings(cx, edit));
            }
        }
    });
    let changed = cx.observe_in(state, window, {
        let slider = slider.clone();
        move |_, state, window, cx| {
            let value = read(state.read(cx).settings());
            if slider.read(cx).value().end() != value {
                slider.update(cx, |slider, cx| slider.set_value(value, window, cx));
            }
        }
    });
    (slider, [moved, changed])
}

fn with_value(slider: Slider, value: String) -> Div {
    h_flex().gap_3().child(slider).child(
        div()
            .flex_none()
            // As wide as any of them, so that the slider does not move.
            .w(px(40.))
            .text_xs()
            .text_right()
            .child(value),
    )
}

/// Something that does not work.
fn problem(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().danger)
        .child(text.into())
}
