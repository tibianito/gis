//! Floating toolbar. Fills its own window, with no transparent margins that would
//! steal clicks from the apps below.
//!
//! Buttons only have an icon, and the hint at the end is abbreviated. Their full
//! names are for screen readers and for the tooltips, which are shown for whatever
//! is under the mouse, or reached with `Tab`.

use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Selectable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::actions::{Clear, Quit, Redo, Undo};
use crate::drawing::custom_pen::ToolId;
use crate::drawing::pen::{Opacity, Pen, PenColor, PenSetting, PenWidth};
use crate::drawing::tools::Tool;
use crate::i18n::Texts;
use crate::place::Place;
use crate::settings::Settings;
use crate::state::{InkState, Panel};
use crate::ui::stroke::{color_dot, pen_icon, tool_icon};
use crate::ui::tooltip::Tooltips;
use crate::ui::typist::Typist;
use crate::ui::wheel::Wheel;

const BUTTON_SIZE: Pixels = px(28.);

/// What it has to measure to fit the tools and colors the user has chosen.
pub fn toolbar_size(settings: &Settings) -> Size<Pixels> {
    const REST: Pixels = px(194.);
    size(REST + BUTTON_SIZE * columns(settings), px(68.))
}

/// How many buttons fit in the first group of each row.
fn columns(settings: &Settings) -> usize {
    // The opacity goes after the colors.
    let inks = settings.shown_colors().len() + 1;
    settings.shown_tools().count().max(inks)
}

pub struct Toolbar {
    state: Entity<InkState>,
    tooltips: Entity<Tooltips>,
    typist: Entity<Typist>,
    /// The keyboard focus of each button, by its identifier.
    focuses: HashMap<SharedString, FocusHandle>,
    wheel: Wheel,
    _subscriptions: [Subscription; 3],
}

/// What the toolbar shows of the state.
#[derive(PartialEq)]
struct Contents {
    /// See [`InkState::ink_tool`].
    tool: Tool,
    width: Pixels,
    /// How many strokes are selected.
    selected: usize,
    tool_id: ToolId,
    pen: Pen,
    panel: Option<Panel>,
    can_undo: bool,
    can_redo: bool,
    can_clear: bool,
    is_typing: bool,
    settings_revision: usize,
    is_settings_open: bool,
}

impl Contents {
    fn new(state: &InkState) -> Self {
        let history = state.history();
        // They finish the text first.
        let is_typing = state.typing().is_some();
        Self {
            tool: state.ink_tool(),
            width: state.width(),
            selected: state.selected_count(),
            tool_id: state.tool_id(),
            pen: *state.pen(),
            panel: state.panel(),
            can_undo: history.can_undo() || is_typing,
            can_redo: history.can_redo(),
            can_clear: history.can_clear() || is_typing,
            is_typing,
            settings_revision: state.settings_revision(),
            is_settings_open: state.is_settings_open(),
        }
    }
}

impl Toolbar {
    pub fn new(state: Entity<InkState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut painted = Contents::new(state.read(cx));
        let _subscriptions = [
            // Not on every change: while drawing there is one for each mouse
            // move.
            cx.observe(&state, move |this, state, cx| {
                let state = state.read(cx);
                let contents = Contents::new(state);
                let has_changed = painted != contents;
                if has_changed || state.is_pressed() || state.is_hidden() {
                    this.hide_tooltip(cx);
                }
                if has_changed {
                    painted = contents;
                    cx.notify();
                }
            }),
            cx.observe_window_bounds(window, |this, window, cx| {
                // It would be left behind.
                this.hide_tooltip(cx);
                if let Some(display) = window.display(cx) {
                    let place = Place::of(window.bounds(), display.visible_bounds());
                    this.state
                        .update(cx, |state, cx| state.set_toolbar_place(place, cx));
                }
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.hide_tooltip(cx);
                }
            }),
        ];
        Self {
            tooltips: cx.new(|_| Tooltips::new(state.clone())),
            typist: cx.new(|cx| Typist::new(state.clone(), window, cx)),
            state,
            focuses: HashMap::new(),
            wheel: Wheel::default(),
            _subscriptions,
        }
    }

    fn texts(&self, cx: &App) -> &'static Texts {
        self.state.read(cx).texts()
    }

    /// A button with an icon, or with other content that has to be added to it.
    fn button(
        &mut self,
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        icon: Option<Icon>,
        cx: &mut Context<Self>,
    ) -> Button {
        let (id, name) = (id.into(), name.into());
        self.set_name(id.clone(), name.clone(), cx);
        let focus = self.focuses.entry(id.clone());
        let focus = focus.or_insert_with(|| cx.focus_handle());
        Button::new(id)
            .ghost()
            .small()
            .size(BUTTON_SIZE)
            .accessibility_label(name)
            .track_focus(focus)
            .when_some(icon, |this, icon| this.icon(icon))
    }

    /// For its tooltip.
    fn set_name(&self, id: SharedString, name: SharedString, cx: &mut Context<Self>) {
        self.tooltips
            .update(cx, |tooltips, _| tooltips.set_name(id, name));
    }

    fn with_tooltip(
        &self,
        id: impl Into<SharedString>,
        element: impl IntoElement,
        cx: &App,
    ) -> Stateful<Div> {
        Tooltips::wrap(&self.tooltips, id.into(), element, cx)
    }

    fn hide_tooltip(&self, cx: &mut Context<Self>) {
        self.tooltips.update(cx, |tooltips, _| tooltips.hide());
    }

    /// Shows the tooltip of the button reached with `Tab`.
    fn key_up(&mut self, event: &KeyUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "tab" {
            return;
        }
        let mut focuses = self.focuses.iter();
        let focused = focuses.find(|(_, focus)| focus.is_focused(window));
        match focused.map(|(id, _)| id.clone()) {
            Some(id) => self.tooltips.update(cx, |tooltips, cx| {
                tooltips.show(id, Duration::ZERO, window, cx);
            }),
            None => self.hide_tooltip(cx),
        }
    }

    fn scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let notches = self.wheel.notches(event.delta);
        if notches != 0 {
            let keys = event.modifiers;
            let setting = PenSetting::of_wheel(keys.secondary(cx), keys.shift);
            self.state
                .update(cx, |state, cx| state.step(setting, notches, None, cx));
        }
    }

    /// Holds what can be clicked. The toolbar can be dragged from anywhere else.
    fn controls(cx: &mut Context<Self>) -> Div {
        // Not only clicks are kept from the toolbar, but also the wheel.
        h_flex()
            .occlude()
            .on_scroll(cx.listener(Self::scroll))
            // Once clicked, the name is no longer needed.
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| this.hide_tooltip(cx)))
    }

    /// One of several of which only one is active.
    fn option(
        &mut self,
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        icon: Option<Icon>,
        is_active: bool,
        cx: &mut Context<Self>,
        select: impl Fn(&mut InkState, &mut Context<InkState>) + 'static,
    ) -> Button {
        self.button(id, name, icon, cx)
            .selected(is_active)
            .toggled(is_active)
            .on_click(cx.listener(move |this, _, _, cx| this.state.update(cx, &select)))
    }

    /// `keys` is a shortcut that does the same.
    fn action(
        &mut self,
        id: &'static str,
        name: &str,
        keys: &str,
        icon: impl Into<Icon>,
        action: impl Action,
        cx: &mut Context<Self>,
    ) -> Button {
        self.button(id, format!("{name} ({keys})"), Some(icon.into()), cx)
            .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
    }

    /// What the next stroke will be like: its tool and its size, in two lines that
    /// may be cut, and everything in one.
    fn hint(&self, contents: &Contents, cx: &App) -> ([String; 2], String) {
        let Contents { tool, pen, .. } = contents;
        let state = self.state.read(cx);
        let texts = state.texts();
        if contents.is_typing {
            let short = [texts.typing_short.into(), String::new()];
            return (short, texts.typing.into());
        }
        if contents.selected > 1 {
            let count = (texts.selected)(contents.selected);
            return ([count.clone(), String::new()], count);
        }
        let (short, full) = match state.custom_pen() {
            Some(pen) if tool.draws() => (pen.label(texts), pen.label(texts)),
            _ => (tool.label(texts).into(), tool.label(texts).into()),
        };
        let width = match tool {
            Tool::Pointer | Tool::Select | Tool::Spotlight => {
                return ([short, String::new()], full);
            }
            Tool::Eraser => pen.eraser.diameter(),
            _ => contents.width,
        };
        let width = f32::from(width).round();
        let (size, full) = (format!("{width}px"), format!("{full}, {width} px"));
        if tool.uses_ink() && pen.opacity != Opacity::MAX {
            let opacity = pen.opacity.percentage();
            let full = (texts.with_opacity)(&full, opacity);
            ([short, format!("{size} {opacity}%")], full)
        } else {
            ([short, size], full)
        }
    }
}

// Each row is built on its own, and buttons go straight to their parent: there
// are many, they are large, and the main thread has little stack on Windows.
impl Toolbar {
    fn tools(&mut self, contents: &Contents, cx: &mut Context<Self>) -> Div {
        let settings = self.state.read(cx).settings();
        let texts = settings.texts();
        let pen = |id| match id {
            ToolId::Pen(id) => settings.pen(id).cloned(),
            ToolId::Tool(_) => None,
        };
        let tools = settings.shown_tools().map(|id| (id, pen(id)));
        let tools: Vec<_> = tools.collect();
        Self::controls(cx).children(tools.into_iter().map(|(id, pen)| {
            let is_active = id == contents.tool_id;
            let select = move |state: &mut InkState, cx: &mut Context<InkState>| {
                state.set_tool_id(id, cx);
            };
            let option = match (id, pen) {
                (ToolId::Tool(tool), _) => {
                    let icon = Some(tool_icon(tool));
                    self.option(tool.id(), tool.label(texts), icon, is_active, cx, select)
                }
                (_, pen) => {
                    let name = pen.as_ref().map(|pen| pen.label(texts));
                    let name = name.unwrap_or_default();
                    self.option(id.id(), name, None, is_active, cx, select)
                        // The icon would be cut.
                        .px_0()
                        .children(pen.map(|pen| pen_icon(&pen, cx)))
                }
            };
            self.with_tooltip(id.id(), option, cx)
        }))
    }

    fn tools_and_actions(&mut self, contents: &Contents, cx: &mut Context<Self>) -> Div {
        let tools = self.tools(contents, cx);
        let quit = self.action("quit", self.texts(cx).quit, "Esc", IconName::X, Quit, cx);
        let settings = self.settings(contents, cx);
        let app = Self::controls(cx)
            .child(settings)
            .child(self.with_tooltip("quit", quit, cx));
        let end = h_flex().flex_1().justify_end().child(app);
        let edits = self.edits(contents, cx);
        self.row(tools, edits, end, cx)
    }

    /// Three groups with separators. The first one is as wide in both rows, so
    /// that the buttons of one are right above those of the other.
    fn row(&self, first: Div, second: Div, end: impl IntoElement, cx: &App) -> Div {
        let columns = columns(self.state.read(cx).settings());
        h_flex()
            .gap_1p5()
            .child(h_flex().flex_none().w(BUTTON_SIZE * columns).child(first))
            .child(separator(cx))
            .child(second)
            .child(separator(cx))
            .child(end)
    }

    fn opacity(&mut self, contents: &Contents, cx: &mut Context<Self>) -> Stateful<Div> {
        const ID: &str = "opacity";
        let is_open = contents.panel == Some(Panel::Opacity);
        let percentage = contents.pen.opacity.percentage();
        let texts = self.texts(cx);
        let button = self
            .button(ID, texts.opacity_tip, Some(IconName::Blend.into()), cx)
            .accessibility_label((texts.opacity_is)(percentage))
            .aria_expanded(is_open)
            .selected(is_open)
            .on_click(cx.listener(|this, _, _, cx| {
                this.state
                    .update(cx, |state, cx| state.toggle_panel(Panel::Opacity, cx));
            }));
        self.with_tooltip(ID, button, cx)
    }

    fn settings(&mut self, contents: &Contents, cx: &mut Context<Self>) -> Stateful<Div> {
        const ID: &str = "settings";
        let is_open = contents.is_settings_open;
        let button = self
            .button(
                ID,
                self.texts(cx).settings,
                Some(IconName::Settings.into()),
                cx,
            )
            .aria_expanded(is_open)
            .selected(is_open)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.state.update(cx, |state, cx| match is_open {
                    true => state.close_settings(cx),
                    false => state.open_settings(cx),
                });
            }));
        self.with_tooltip(ID, button, cx)
    }

    fn edits(&mut self, contents: &Contents, cx: &mut Context<Self>) -> Div {
        let (undo_keys, redo_keys) = if cfg!(target_os = "macos") {
            ("Cmd+Z", "Cmd+Y")
        } else {
            ("Ctrl+Z", "Ctrl+Y")
        };
        let texts = self.texts(cx);
        let undo = self
            .action("undo", texts.undo, undo_keys, IconName::Undo2, Undo, cx)
            .disabled(!contents.can_undo);
        let redo = self
            .action("redo", texts.redo, redo_keys, IconName::Redo2, Redo, cx)
            .disabled(!contents.can_redo);
        let clear = match contents.selected {
            0 => texts.clear,
            _ => texts.delete_selected,
        };
        let clear = self
            .action("clear", clear, texts.delete_key, IconName::Trash, Clear, cx)
            .disabled(!contents.can_clear);
        Self::controls(cx)
            .child(self.with_tooltip("undo", undo, cx))
            .child(self.with_tooltip("redo", redo, cx))
            .child(self.with_tooltip("clear", clear, cx))
    }

    fn ink(&mut self, contents: &Contents, cx: &mut Context<Self>) -> Div {
        let texts = self.texts(cx);
        let settings = self.state.read(cx).settings();
        let colors = settings.shown_colors().into_iter().map(|color| {
            // A pen of the user, or what is selected, may have another one.
            let rgb = match contents.pen.color == color {
                true => contents.pen.rgb,
                false => settings.rgb(color),
            };
            (color, rgb)
        });
        let colors: Vec<_> = colors.collect();
        let colors = Self::controls(cx).children(colors.into_iter().map(|(color, rgb)| {
            let is_active = color == contents.pen.color;
            let is_custom = color == PenColor::Custom;
            let is_open = contents.panel == Some(Panel::Color);
            let name = color.full_label(rgb, texts);
            let option = self
                .option(color.id(), name, None, is_active, cx, {
                    move |state, cx| match color {
                        PenColor::Custom => state.toggle_panel(Panel::Color, cx),
                        PenColor::Listed(_) => state.set_color(color, cx),
                    }
                })
                .when(is_custom, |this| this.aria_expanded(is_open))
                // The sides of the dot would be cut.
                .px_0()
                .child(color_dot(color, rgb, cx));
            self.with_tooltip(color.id(), option, cx)
        }));
        let colors = colors.child(self.opacity(contents, cx));
        // Each dot is as thick as the actual stroke.
        let widths =
            Self::controls(cx).children(PenWidth::PRESETS.into_iter().map(|(width, id)| {
                let is_active = width == contents.pen.width;
                let dot = dot(width.pixels(), cx.theme().foreground);
                let option = self
                    .option(id, width.label(texts), None, is_active, cx, {
                        move |state, cx| state.set_width(width, cx)
                    })
                    .child(h_flex().size(px(14.)).justify_center().child(dot));
                self.with_tooltip(id, option, cx)
            }));
        let hint = self.hint_with_tooltip(contents, cx);
        self.row(colors, widths, hint, cx)
    }

    /// Opaque while it is being used.
    fn window_opacity(&self, contents: &Contents, window: &Window, cx: &App) -> f32 {
        let has_focus = || self.focuses.values().any(|focus| focus.is_focused(window));
        let is_used = window.is_window_hovered()
            || contents.panel.is_some()
            || (window.last_input_was_keyboard() && has_focus());
        let opacity = self.state.read(cx).settings().toolbar_opacity;
        if is_used { 1. } else { opacity.fraction() }
    }

    fn hint_with_tooltip(&mut self, contents: &Contents, cx: &mut Context<Self>) -> Stateful<Div> {
        const ID: &str = "hint";
        let (short, full) = self.hint(contents, cx);
        let name = SharedString::from(full);
        self.set_name(ID.into(), name.clone(), cx);
        // As wide as the two buttons above it.
        let lines = short.into_iter().filter(|line| !line.is_empty());
        let lines = lines.map(|line| div().truncate().child(line));
        let hint = v_flex()
            .id(ID)
            .test_support()
            .role(Role::Status)
            .aria_label(name)
            .text_size(px(11.))
            .line_height(px(13.))
            .text_color(cx.theme().muted_foreground)
            .children(lines);
        self.with_tooltip(ID, hint, cx).flex_1().min_w_0()
    }
}

impl Render for Toolbar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let contents = Contents::new(self.state.read(cx));
        let opacity = self.window_opacity(&contents, window, cx);
        let rows = v_flex()
            .flex_1()
            // Otherwise a long name in the hint would push the buttons out.
            .min_w_0()
            .h_full()
            .justify_between()
            .py_1()
            .pr_1()
            .child(self.tools_and_actions(&contents, cx))
            .child(self.ink(&contents, cx));

        h_flex()
            .id("toolbar")
            .role(Role::Toolbar)
            .aria_label(self.texts(cx).drawing_tools)
            .size_full()
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .opacity(opacity)
            .on_scroll(cx.listener(Self::scroll))
            .on_key_up(cx.listener(Self::key_up))
            // On Windows, the system moves the window on its own.
            .window_control_area(WindowControlArea::Drag)
            .when(cfg!(not(target_os = "windows")), |this| {
                this.on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
            })
            .child(grip(cx))
            .child(rows)
            .child(self.typist.clone())
    }
}

/// Only a hint that the toolbar can be dragged.
fn grip(cx: &App) -> impl IntoElement {
    h_flex()
        .h_full()
        .px_1()
        .text_color(cx.theme().muted_foreground)
        .child(Icon::new(IconName::GripVertical).small())
}

fn dot(size: Pixels, color: Hsla) -> Div {
    div().flex_none().size(size).rounded_full().bg(color)
}

fn separator(cx: &App) -> Div {
    div().w_px().h_4().bg(cx.theme().border)
}
