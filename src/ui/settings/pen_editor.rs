//! Everything that can be changed of a pen, with a sample of how it looks.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Selectable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::with_value;
use crate::drawing::custom_pen::{CustomPen, PenId, ToolId};
use crate::drawing::pen::{Fill, LineStyle, Opacity, PenWidth, Rgb};
use crate::drawing::tools::Tool;
use crate::i18n::Texts;
use crate::state::InkState;
use crate::ui::color_editor::ColorEditor;
use crate::ui::stroke::{sample, tool_icon};

pub struct PenEditor {
    state: Entity<InkState>,
    id: PenId,
    name: Entity<InputState>,
    /// In steps, since they are not evenly spaced.
    width: Entity<SliderState>,
    opacity: Entity<SliderState>,
    color: Entity<ColorEditor>,
    /// Whether it is asking if the pen should be deleted.
    is_deleting: bool,
    _subscriptions: [Subscription; 5],
}

impl PenEditor {
    /// `None` if there is no such pen.
    pub fn open(
        state: Entity<InkState>,
        id: PenId,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Entity<Self>> {
        let pen = state.read(cx).settings().pen(id)?.clone();
        Some(cx.new(|cx| Self::new(state, pen, window, cx)))
    }

    fn new(
        state: Entity<InkState>,
        pen: CustomPen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(pen.name.clone())
                .validate(|name, _| name.chars().count() <= CustomPen::MAX_NAME)
        });
        let width = cx.new(|_| {
            SliderState::new()
                .max((PenWidth::COUNT - 1) as f32)
                .step(1.)
                .default_value(pen.width.index() as f32)
        });
        let opacity = cx.new(|_| {
            SliderState::new()
                .min(Opacity::MIN.percentage())
                .max(Opacity::MAX.percentage())
                .step(Opacity::STEP.into())
                .default_value(pen.opacity.percentage())
        });
        let color = cx.new(|cx| ColorEditor::new(state.clone(), pen.color, true, window, cx));
        let _subscriptions = [
            cx.observe(&state, |_, _, cx| cx.notify()),
            cx.subscribe(&name, |this, name, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    let name = name.read(cx).value();
                    this.edit(cx, |pen| pen.name = name.to_string());
                }
            }),
            cx.subscribe(&width, |this, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(value) = event {
                    let width = PenWidth::at(value.end() as usize);
                    this.edit(cx, |pen| pen.width = width);
                }
            }),
            cx.subscribe(&opacity, |this, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(value) = event {
                    let opacity = Opacity::new(value.end());
                    this.edit(cx, |pen| pen.opacity = opacity);
                }
            }),
            cx.subscribe(&color, |this, _, color: &Rgb, cx| {
                let color = *color;
                this.edit(cx, |pen| pen.color = color);
            }),
        ];
        Self {
            state,
            id: pen.id,
            name,
            width,
            opacity,
            color,
            is_deleting: false,
            _subscriptions,
        }
    }

    pub fn id(&self) -> PenId {
        self.id
    }

    fn texts(&self, cx: &App) -> &'static Texts {
        self.state.read(cx).texts()
    }

    fn edit(&self, cx: &mut Context<Self>, edit: impl FnOnce(&mut CustomPen)) {
        let id = self.id;
        self.state.update(cx, |state, cx| {
            state.edit_settings(cx, |settings| settings.pen_mut(id).map(edit));
        });
    }

    fn name(&self, cx: &mut Context<Self>) -> Div {
        let texts = self.texts(cx);
        let tool = ToolId::Pen(self.id);
        let settings = self.state.read(cx).settings();
        let is_shown = settings.shown_tools().any(|shown| shown == tool);
        let is_last = is_shown && settings.shown_tools().count() == 1;
        let switch = Switch::new("show-pen")
            .small()
            .label(texts.on_toolbar)
            .checked(is_shown)
            .disabled(is_last)
            .on_change(cx.listener(move |this, checked: &bool, _, cx| {
                this.state.update(cx, |state, cx| {
                    state.edit_settings(cx, |settings| settings.show_tool(tool, *checked));
                });
            }));
        let delete = Button::new("delete-pen")
            .ghost()
            .small()
            .icon(Icon::new(IconName::Trash))
            .tooltip(texts.delete_pen)
            .accessibility_label(texts.delete_pen)
            .on_click(cx.listener(|this, _, _, cx| {
                this.is_deleting = true;
                cx.notify();
            }));
        h_flex()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .child(Input::new(&self.name).small().aria_label(texts.name)),
            )
            .child(switch)
            .child(delete)
    }

    fn tools(&self, pen: &CustomPen, cx: &mut Context<Self>) -> Div {
        let texts = self.texts(cx);
        let tools = Tool::ALL.into_iter().filter(|tool| tool.can_be_pen());
        let tools = tools.map(|tool| {
            let is_current = tool == pen.draws;
            Button::new(SharedString::from(format!("draws-{}", tool.id())))
                .outline()
                .small()
                .icon(tool_icon(tool))
                .tooltip(tool.label(texts))
                .accessibility_label(tool.label(texts))
                .selected(is_current)
                .toggled(is_current)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.edit(cx, |pen| pen.draws = tool);
                }))
        });
        field(texts.draws, h_flex().gap_1().children(tools), cx)
    }

    fn styles(&self, pen: &CustomPen, cx: &mut Context<Self>) -> Div {
        let texts = self.texts(cx);
        let styles = LineStyle::ALL.map(|style| {
            let is_current = style == pen.style;
            // Always a line, to compare them.
            let line = CustomPen {
                draws: Tool::Pen,
                style,
                color: Rgb::from(cx.theme().foreground),
                ..CustomPen::new(self.id)
            };
            let line = sample(&line, px(2.5), cx).w(px(48.)).h(px(16.));
            Button::new(style.id())
                .outline()
                .small()
                .tooltip(style.label(texts))
                .accessibility_label(style.label(texts))
                .selected(is_current)
                .toggled(is_current)
                .child(line)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.edit(cx, |pen| pen.style = style);
                }))
        });
        field(texts.line_style, h_flex().gap_1().children(styles), cx)
    }

    fn fills(&self, pen: &CustomPen, cx: &mut Context<Self>) -> Div {
        let texts = self.texts(cx);
        let fills = Fill::ALL.map(|fill| {
            let is_current = fill == pen.fill;
            let shape = CustomPen {
                draws: pen.draws,
                style: LineStyle::Solid,
                fill,
                color: Rgb::from(cx.theme().foreground),
                ..CustomPen::new(self.id)
            };
            let shape = sample(&shape, px(1.5), cx).w(px(28.)).h(px(16.));
            Button::new(fill.id())
                .outline()
                .small()
                .tooltip(fill.label(texts))
                .accessibility_label(fill.label(texts))
                .selected(is_current)
                .toggled(is_current)
                .child(shape)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.edit(cx, |pen| pen.fill = fill);
                }))
        });
        field(texts.inside, h_flex().gap_1().children(fills), cx)
    }

    /// Instead of the name, while it is asking.
    fn confirm_delete(&self, cx: &mut Context<Self>) -> Div {
        let texts = self.texts(cx);
        let cancel = Button::new("cancel-delete")
            .ghost()
            .small()
            .label(texts.cancel)
            .on_click(cx.listener(|this, _, _, cx| {
                this.is_deleting = false;
                cx.notify();
            }));
        let confirm = Button::new("confirm-delete")
            .danger()
            .small()
            .label(texts.delete)
            .on_click(cx.listener(|this, _, _, cx| {
                let id = this.id;
                this.state.update(cx, |state, cx| {
                    state.edit_settings(cx, |settings| settings.remove_pen(id));
                });
            }));
        h_flex()
            .gap_1()
            .child(div().flex_1().child(texts.delete_pen_ask))
            // Not where the first button was, in case of a double click.
            .child(confirm)
            .child(cancel)
    }
}

impl Render for PenEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(pen) = self.state.read(cx).settings().pen(self.id).cloned() else {
            return v_flex();
        };
        let texts = self.texts(cx);
        let (_, width) = pen.draws.ink(&pen.ink(&Default::default()));
        let percentage = pen.opacity.percentage();
        let is_covered = pen.draws.has_inside() && pen.fill == Fill::Solid;
        let has_lines = pen.draws != Tool::Number && !is_covered;
        let preview = sample(&pen, px(60.), cx)
            .h(px(64.))
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border);
        let width_slider = Slider::new(&self.width).accessibility_label(texts.width);
        let opacity_slider = Slider::new(&self.opacity).accessibility_label(texts.opacity);
        v_flex()
            .gap_3()
            .child(preview)
            .child(if self.is_deleting {
                self.confirm_delete(cx)
            } else {
                self.name(cx)
            })
            .child(self.tools(&pen, cx))
            .when(has_lines, |this| this.child(self.styles(&pen, cx)))
            .when(pen.draws.has_inside(), |this| {
                this.child(self.fills(&pen, cx))
            })
            .child(field(
                texts.width,
                with_value(width_slider, format!("{} px", f32::from(width))),
                cx,
            ))
            .child(field(
                texts.opacity,
                with_value(opacity_slider, format!("{percentage}%")),
                cx,
            ))
            .child(self.color.clone())
    }
}

fn field(name: &'static str, control: impl IntoElement, cx: &App) -> Div {
    h_flex()
        .gap_3()
        .child(
            div()
                .flex_none()
                .w(px(68.))
                .text_color(cx.theme().muted_foreground)
                .child(name),
        )
        .child(div().flex_1().min_w_0().child(control))
}
