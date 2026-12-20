//! Shared state of the drawing session.
//!
//! It lives in an `Entity<InkState>` that `main` creates and hands to the views
//! and actions that need it. Views observe it (`cx.observe`) to repaint.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::*;

use crate::drawing::custom_pen::{CustomPen, PenId, ToolId};
use crate::drawing::history::{History, Merge, StrokeId};
use crate::drawing::pen::{EraserSize, Opacity, Pen, PenColor, PenSetting, PenWidth, Rgb};
use crate::drawing::selection::{Frame, Selection, stroke_at};
use crate::drawing::stroke::{DragMode, PressMode, Stroke};
use crate::drawing::tools::{Sample, Tool};
use crate::drawing::typing::{Typed, Typing, measure};
use crate::i18n::Texts;
use crate::place::Place;
use crate::settings::Settings;

/// A window with the options that do not fit in the toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    /// The custom color.
    Color,
    Opacity,
}

#[derive(Default)]
pub struct InkState {
    tool: Tool,
    /// The last active tool other than the pointer.
    drawing_tool: Tool,
    /// The pen of the user they belong to, if any.
    custom_pen: Option<ActivePen>,
    /// Whether the windows are hidden. The pointer is always active then.
    hidden: bool,
    pen: Pen,
    settings: Settings,
    /// Changes along with `settings`.
    settings_revision: usize,
    /// The one that is open.
    panel: Option<Panel>,
    is_settings_open: bool,
    /// Whether the settings window is waiting for the keys of the shortcut.
    is_recording_shortcut: bool,
    /// Why what there is in the settings does not work, if so.
    problems: Problems,
    history: History,
    /// What other apps draw, such as an AI that explains something: apart, so that
    /// the user's undo, eraser and selection leave it alone.
    apart: History,
    selection: Selection,
    /// What to draw with once nothing is selected. Until then, `pen` is like what is
    /// selected.
    next_pen: Option<Pen>,
    /// Stroke being drawn, until the button is released.
    current: Option<Stroke>,
    /// Text being typed.
    typing: Option<Typing>,
    /// Another one each time `typing` changes.
    typing_revision: usize,
    /// Eraser pass in progress, until the button is released.
    erasing: Option<Erasing>,
    sample: Option<Sample>,
    /// Hides `sample`, unless it is dropped before.
    sample_timer: Option<Task<()>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Problems {
    /// Usually because another app has the same one.
    pub shortcut: bool,
    /// The same with the port of the API.
    pub api: bool,
}

struct ActivePen {
    id: PenId,
    /// What the rest of the tools draw with.
    shared: Pen,
}

struct Erasing {
    position: Point<Pixels>,
    has_erased: bool,
}

const SAMPLE_DURATION: Duration = Duration::from_millis(800);

impl InkState {
    pub fn new(settings: Settings) -> Self {
        let settings = settings.tidy();
        let tool = if settings.starts_with_pointer {
            Tool::Pointer
        } else {
            Tool::default()
        };
        let color = settings.first_color();
        Self {
            tool,
            pen: Pen {
                color,
                rgb: settings.rgb(color),
                spotlight: settings.spotlight,
                ..Default::default()
            },
            settings,
            ..Default::default()
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// In the chosen language.
    pub fn texts(&self) -> &'static Texts {
        self.settings.texts()
    }

    /// Another one each time the settings change.
    pub fn settings_revision(&self) -> usize {
        self.settings_revision
    }

    pub fn edit_settings<T>(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Settings) -> T,
    ) -> T {
        let before = self.custom_pen().cloned();
        let (custom, count) = (self.settings.custom_color, self.settings.colors.len());
        let result = edit(&mut self.settings);
        self.settings_revision += 1;
        // The pen in use may have changed, or be gone.
        if let Some(before) = before {
            match self.settings.pen(before.id).cloned() {
                Some(pen) if pen != before => {
                    self.use_pen(&pen);
                    self.drawing_tool = pen.draws;
                    if self.tool != Tool::Pointer {
                        self.activate(pen.draws, cx);
                    }
                }
                Some(_) => {}
                None => self.use_shared_ink(),
            }
        }
        // The pens of the user and what is selected have their own color.
        let has_own_color = self.custom_pen.is_some() || self.next_pen.is_some();
        let settings = &self.settings;
        let update = |pen: &mut Pen, has_own_color: bool| {
            pen.spotlight = settings.spotlight;
            match pen.color {
                PenColor::Listed(_) if has_own_color || settings.colors.len() != count => {
                    pen.color = settings.color_of(pen.rgb);
                }
                PenColor::Custom if has_own_color || pen.rgb != custom => {}
                color => pen.rgb = settings.rgb(color),
            }
        };
        update(&mut self.pen, has_own_color);
        if let Some(pen) = &mut self.custom_pen {
            update(&mut pen.shared, false);
        }
        if let Some(pen) = &mut self.next_pen {
            update(pen, self.custom_pen.is_some());
        }
        cx.notify();
        result
    }

    pub fn is_settings_open(&self) -> bool {
        self.is_settings_open
    }

    pub fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.release(cx);
        self.finish_text(cx);
        self.panel = None;
        self.is_settings_open = true;
        cx.notify();
    }

    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        if self.is_settings_open {
            self.is_settings_open = false;
            self.is_recording_shortcut = false;
            cx.notify();
        }
    }

    pub fn is_recording_shortcut(&self) -> bool {
        self.is_recording_shortcut
    }

    /// Meanwhile, the shortcut does nothing.
    pub fn record_shortcut(&mut self, recording: bool, cx: &mut Context<Self>) {
        self.is_recording_shortcut = recording;
        cx.notify();
    }

    pub fn problems(&self) -> Problems {
        self.problems
    }

    pub fn set_shortcut_works(&mut self, works: bool, cx: &mut Context<Self>) {
        self.problems.shortcut = !works;
        cx.notify();
    }

    pub fn set_api_works(&mut self, works: bool, cx: &mut Context<Self>) {
        self.problems.api = !works;
        cx.notify();
    }

    /// Everything as the first time. The strokes stay.
    pub fn restore_defaults(&mut self, cx: &mut Context<Self>) {
        self.finish(cx);
        self.panel = None;
        self.edit_settings(cx, |settings| *settings = Settings::default());
        self.pen = Self::new(Settings::default()).pen;
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    /// The pen of the user the [`tool`](Self::tool) belongs to, if any. With the
    /// pointer, the one that will be used after it.
    pub fn custom_pen(&self) -> Option<&CustomPen> {
        self.settings.pen(self.custom_pen.as_ref()?.id)
    }

    /// What is active.
    pub fn tool_id(&self) -> ToolId {
        match self.custom_pen() {
            Some(pen) if self.tool != Tool::Pointer => ToolId::Pen(pen.id),
            _ => ToolId::Tool(self.tool),
        }
    }

    pub fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        if tool != self.tool {
            self.finish(cx);
        }
        if tool != Tool::Pointer && self.custom_pen.is_some() {
            self.use_shared_ink();
            // Also if it draws the same.
            self.panel = None;
            cx.notify();
        }
        self.activate(tool, cx);
    }

    /// Draws with a pen of the user, as it was made, until another tool is
    /// chosen.
    pub fn set_pen(&mut self, id: PenId, cx: &mut Context<Self>) {
        if let Some(pen) = self.settings.pen(id).cloned() {
            self.finish(cx);
            self.use_pen(&pen);
            self.panel = None;
            self.activate(pen.draws, cx);
            cx.notify();
        }
    }

    pub fn set_tool_id(&mut self, id: ToolId, cx: &mut Context<Self>) {
        match id {
            ToolId::Tool(tool) => self.set_tool(tool, cx),
            ToolId::Pen(pen) => self.set_pen(pen, cx),
        }
    }

    fn use_pen(&mut self, pen: &CustomPen) {
        let shared = self.custom_pen.take().map_or(self.pen, |pen| pen.shared);
        self.custom_pen = Some(ActivePen { id: pen.id, shared });
        self.pen = pen.ink(&Pen {
            eraser: self.pen.eraser,
            ..shared
        });
        self.pen.color = self.settings.color_of(self.pen.rgb);
    }

    fn use_shared_ink(&mut self) {
        if let Some(ActivePen { shared, .. }) = self.custom_pen.take() {
            self.pen = Pen {
                eraser: self.pen.eraser,
                ..shared
            };
        }
    }

    fn activate(&mut self, tool: Tool, cx: &mut Context<Self>) {
        if self.tool != tool {
            self.finish(cx);
            self.sample = None;
            self.panel = None;
            self.tool = tool;
            if tool != Tool::Pointer {
                self.drawing_tool = tool;
            }
            cx.notify();
        }
    }

    /// Ends everything that belongs to the active tool.
    fn finish(&mut self, cx: &mut Context<Self>) {
        self.release(cx);
        self.finish_text(cx);
        self.select(Vec::new(), cx);
    }

    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    /// Hides the app, or shows it ready to draw.
    pub fn set_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        if self.hidden == hidden {
            return;
        }
        if hidden {
            self.activate(Tool::Pointer, cx);
            self.hidden = true;
            self.panel = None;
            self.close_settings(cx);
            cx.notify();
        } else {
            self.toggle_pointer(cx);
        }
    }

    /// Switches to the pointer, or back to the tool used before it, showing the
    /// app if it was hidden.
    pub fn toggle_pointer(&mut self, cx: &mut Context<Self>) {
        self.hidden = false;
        let tool = if self.tool == Tool::Pointer {
            self.drawing_tool
        } else {
            Tool::Pointer
        };
        self.activate(tool, cx);
    }

    /// For upcoming strokes or, if there is something selected, as it is.
    pub fn pen(&self) -> &Pen {
        &self.pen
    }

    /// The tool that `pen` is for: if there is something selected, the one that drew
    /// it.
    pub fn ink_tool(&self) -> Tool {
        self.top_selected().map_or(self.tool, Stroke::tool)
    }

    /// Of the strokes of [`ink_tool`](Self::ink_tool).
    pub fn width(&self) -> Pixels {
        let selected = self.top_selected().map(Stroke::width);
        selected.unwrap_or_else(|| self.tool.ink(&self.pen).1)
    }

    /// Also for the text being typed, or else for what is selected. With `merge`,
    /// several changes in a row are undone at once.
    fn ink_changed(&mut self, setting: PenSetting, merge: bool, cx: &mut Context<Self>) {
        let pen = self.pen;
        if self.typing.is_some() {
            self.edit_text(cx, |typing| typing.set_ink(setting, &pen));
        } else {
            let selected = self.selection.selected(&self.history);
            let changed = selected.filter_map(|(id, stroke)| {
                let stroke = stroke.with_ink(setting, &pen)?;
                Some((id, stroke.into()))
            });
            let changed = changed.collect();
            let merge = merge.then_some(Merge::Ink(setting));
            self.history.replace(changed, merge);
        }
        cx.notify();
    }

    pub fn set_color(&mut self, color: PenColor, cx: &mut Context<Self>) {
        self.change_color(color, false, cx);
    }

    fn change_color(&mut self, color: PenColor, merge: bool, cx: &mut Context<Self>) {
        // The custom one of a pen of the user, or of what is selected, stays as it is.
        if self.pen.color != color {
            self.pen.color = color;
            self.pen.rgb = self.settings.rgb(color);
        }
        self.panel = None;
        self.ink_changed(PenSetting::Color, merge, cx);
    }

    /// Draws with any color, without changing the ones there are.
    pub fn set_rgb(&mut self, rgb: Rgb, cx: &mut Context<Self>) {
        self.pen.color = self.settings.color_of(rgb);
        self.pen.rgb = rgb;
        self.panel = None;
        self.ink_changed(PenSetting::Color, false, cx);
    }

    /// Goes through the ones on the toolbar. See [`PenColor::step`].
    pub fn step_color(&mut self, steps: i32, cx: &mut Context<Self>) {
        let colors = self.settings.shown_colors();
        self.change_color(self.pen.color.step(steps, &colors), true, cx);
    }

    pub fn set_width(&mut self, width: PenWidth, cx: &mut Context<Self>) {
        self.pen.width = width;
        self.ink_changed(PenSetting::Width, false, cx);
    }

    pub fn step_width(&mut self, steps: i32, cx: &mut Context<Self>) {
        self.pen.width = self.pen.width.step(steps);
        self.ink_changed(PenSetting::Width, true, cx);
    }

    pub fn set_eraser(&mut self, size: EraserSize, cx: &mut Context<Self>) {
        self.pen.eraser = size;
        cx.notify();
    }

    pub fn set_opacity(&mut self, opacity: Opacity, cx: &mut Context<Self>) {
        self.pen.opacity = opacity;
        // There are many on the way while moving the slider.
        self.ink_changed(PenSetting::Opacity, true, cx);
    }

    /// Changes what the custom color is, and draws with it.
    pub fn set_custom_color(&mut self, color: Rgb, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.settings.custom_color, color);
        // It is there for every tool, also after a pen of the user.
        let shared = self.custom_pen.as_mut().map(|pen| &mut pen.shared);
        for pen in shared.into_iter().chain(&mut self.next_pen) {
            if pen.color == PenColor::Custom && pen.rgb == before {
                pen.rgb = color;
            }
        }
        self.pen.color = PenColor::Custom;
        self.pen.rgb = color;
        self.ink_changed(PenSetting::Color, true, cx);
    }

    pub fn panel(&self) -> Option<Panel> {
        self.panel
    }

    /// Opens `panel`, or closes it if it was open. The one of the custom color
    /// also selects it.
    pub fn toggle_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        let is_open = self.panel == Some(panel);
        if panel == Panel::Color {
            self.set_color(PenColor::Custom, cx);
        }
        self.panel = (!is_open).then_some(panel);
        cx.notify();
    }

    pub fn close_panel(&mut self, cx: &mut Context<Self>) {
        if self.panel.take().is_some() {
            cx.notify();
        }
    }

    pub fn swatches(&self) -> &[Rgb] {
        &self.settings.swatches
    }

    /// Saves `color`, if there is room, or removes it if it was saved.
    pub fn toggle_swatch(&mut self, color: Rgb, cx: &mut Context<Self>) {
        let swatches = &mut self.settings.swatches;
        if let Some(i) = swatches.iter().position(|saved| *saved == color) {
            swatches.remove(i);
        } else if swatches.len() < Settings::MAX_SWATCHES {
            swatches.push(color);
        }
        cx.notify();
    }

    pub fn set_toolbar_place(&mut self, place: Place, cx: &mut Context<Self>) {
        if self.settings.toolbar != Some(place) {
            self.settings.toolbar = Some(place);
            // It would be left behind.
            self.panel = None;
            cx.notify();
        }
    }

    /// Changes `setting` by `steps`, as [`PenWidth::step`] and the others, and
    /// shows the result at `position`. Only if it makes a difference with the
    /// active tool, and not while the button is pressed.
    pub fn step(
        &mut self,
        setting: PenSetting,
        steps: i32,
        position: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        let is_eraser_size = self.tool == Tool::Eraser && setting == PenSetting::Width;
        let makes_difference = self.ink_tool().uses_ink() || is_eraser_size;
        if !makes_difference || self.is_pressed() {
            return;
        }
        // The text already shows it, and so does what is selected.
        let has_sample = self.typing.is_none() && self.tool != Tool::Select;
        let position = position.filter(|_| has_sample);
        self.sample = position.map(|position| Sample { position, setting });
        self.sample_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAMPLE_DURATION).await;
            // It only fails if the state is gone.
            let _ = this.update(cx, |this, cx| {
                this.sample = None;
                cx.notify();
            });
        }));
        match setting {
            PenSetting::Width if is_eraser_size => {
                self.set_eraser(self.pen.eraser.step(steps), cx);
            }
            PenSetting::Width => self.step_width(steps, cx),
            PenSetting::Color => self.step_color(steps, cx),
            PenSetting::Opacity => self.set_opacity(self.pen.opacity.step(steps), cx),
        }
    }

    /// What to paint with [`Tool::sample`], if anything.
    pub fn sample(&self) -> Option<Sample> {
        self.sample
    }

    pub fn current_stroke(&self) -> Option<&Stroke> {
        self.current.as_ref()
    }

    /// Button pressed: starts a stroke, an eraser pass, a text or a selection,
    /// depending on the active tool.
    pub fn press(&mut self, position: Point<Pixels>, mode: PressMode, cx: &mut Context<Self>) {
        self.release(cx);
        self.finish_text(cx);
        self.history.seal();
        self.sample = None;
        self.close_panel(cx);
        if self.tool == Tool::Eraser || (mode.erase && self.tool.draws()) {
            self.erasing = Some(Erasing {
                position,
                has_erased: false,
            });
            self.erase_to(position, cx);
            return;
        }
        match self.tool {
            Tool::Select => {
                if !(mode.is_double && self.type_at(position, cx)) {
                    self.selection.press(position, mode.extend, &self.history);
                    self.selection_changed(cx);
                }
            }
            Tool::Text => {
                if !self.type_at(position, cx) {
                    self.typing = Some(Typing::new(position, &self.pen, &measure(cx)));
                    self.typing_revision += 1;
                    cx.notify();
                }
            }
            _ => {
                let others = self.history.strokes().map(|stroke| &**stroke);
                self.current = self.tool.start_stroke(position, &self.pen, others);
                cx.notify();
            }
        }
    }

    /// Whether the button is pressed, if it makes any difference.
    pub fn is_pressed(&self) -> bool {
        self.current.is_some() || self.erasing.is_some() || self.selection.is_dragging()
    }

    /// Mouse moved with the button pressed.
    pub fn drag(&mut self, position: Point<Pixels>, mode: DragMode, cx: &mut Context<Self>) {
        self.erase_to(position, cx);
        if let Some(typing) = &mut self.typing
            && typing.drag(position)
        {
            self.edit_text(cx, |_| {});
        }
        let before = self.selected_count();
        if self.selection.drag(position, mode, &self.history) {
            // While marking an area.
            if self.selected_count() != before {
                self.selection_changed(cx);
            }
            cx.notify();
        }
        if let Some(stroke) = &mut self.current
            && stroke.drag_to(position, mode)
        {
            cx.notify();
        }
    }

    /// The finished strokes, as they are to be seen. While they are dragged, the
    /// history still has them as they were. The one whose text is being typed is not
    /// here.
    pub fn strokes(&self) -> impl Iterator<Item = &Arc<Stroke>> {
        let typed = self.typing.as_ref().and_then(Typing::id);
        let strokes = self.selection.strokes(&self.history);
        let strokes = strokes.filter(move |(id, _)| Some(*id) != typed);
        // Above the user's, so that the indices of `dragged` stay the same.
        strokes
            .map(|(_, stroke)| stroke)
            .chain(self.apart.strokes())
    }

    /// Which ones of [`strokes`](Self::strokes) are being dragged, by their place.
    pub fn dragged(&self) -> Vec<usize> {
        self.selection.dragged(&self.history)
    }

    /// Others each time [`strokes`](Self::strokes), [`frame`](Self::frame),
    /// [`area`](Self::area) or [`typing`](Self::typing) change.
    pub fn revisions(&self) -> [usize; 3] {
        // Both only grow.
        let history = self.history.revision() + self.apart.revision();
        [history, self.selection.revision(), self.typing_revision]
    }

    /// Around what is selected, unless it is a text being typed.
    pub fn frame(&self) -> Option<Frame> {
        match self.typing {
            Some(_) => None,
            None => self.selection.frame(&self.history),
        }
    }

    /// See [`Selection::area`].
    pub fn area(&self) -> Option<Stroke> {
        self.selection.area()
    }

    pub fn selected_count(&self) -> usize {
        self.selection.ids().len()
    }

    fn top_selected(&self) -> Option<&Stroke> {
        let selected = self.selection.selected(&self.history);
        selected.last().map(|(_, stroke)| &**stroke)
    }

    fn select(&mut self, ids: Vec<StrokeId>, cx: &mut Context<Self>) {
        if self.selection.ids() != ids {
            self.selection.set(ids);
            self.selection_changed(cx);
        }
    }

    /// There may be others selected, or they may have changed on their own.
    fn selection_changed(&mut self, cx: &mut Context<Self>) {
        self.history.seal();
        self.selection.update(&self.history);
        let next = self.next_pen.unwrap_or(self.pen);
        match self.top_selected().and_then(|stroke| stroke.pen(&next)) {
            Some(pen) => {
                self.next_pen = Some(next);
                self.pen = Pen {
                    color: self.settings.color_of(pen.rgb),
                    ..pen
                };
            }
            None => {
                self.next_pen = None;
                self.pen = Pen {
                    eraser: self.pen.eraser,
                    ..next
                };
            }
        }
        cx.notify();
    }

    /// Selects everything, also if there was another tool. Not while typing.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        if self.typing.is_none() {
            self.set_tool(Tool::Select, cx);
            self.release(cx);
            let ids = self.history.objects().map(|(id, _)| id).collect();
            self.select(ids, cx);
        }
    }

    pub fn deselect(&mut self, cx: &mut Context<Self>) {
        self.release(cx);
        self.select(Vec::new(), cx);
    }

    /// Moves what is selected.
    pub fn nudge(&mut self, by: Point<Pixels>, cx: &mut Context<Self>) {
        self.release(cx);
        let selected = self.selection.selected(&self.history);
        let moved = selected.map(|(id, stroke)| (id, stroke.moved(by).into()));
        let moved = moved.collect();
        self.history.replace(moved, Some(Merge::Move));
        cx.notify();
    }

    /// Leaves another one like each of the selected ones next to it, and selects the
    /// new ones. Not the spotlight, as there can only be one, nor
    /// while typing.
    pub fn duplicate(&mut self, cx: &mut Context<Self>) {
        let offset = point(px(16.), px(16.));
        if self.typing.is_some() {
            return;
        }
        self.release(cx);
        let selected = self.selection.selected(&self.history);
        let copies = selected.filter(|(_, stroke)| !stroke.is_spotlight());
        let copies = copies.map(|(_, stroke)| Arc::new(stroke.moved(offset)));
        let copies: Vec<_> = copies.collect();
        if !copies.is_empty() {
            let ids = self.history.draw_all(copies);
            self.select(ids, cx);
        }
    }

    /// What the key does: with the tool to select, only what is selected, so that
    /// pressing it twice does not clear everything.
    pub fn delete(&mut self, cx: &mut Context<Self>) {
        match self.tool {
            Tool::Select => self.delete_selected(cx),
            _ => self.clear(cx),
        }
    }

    /// What is selected or, if there is nothing, everything.
    pub fn delete_selected_or_all(&mut self, cx: &mut Context<Self>) {
        match self.selected_count() {
            0 => self.clear(cx),
            _ => self.delete_selected(cx),
        }
    }

    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let ids = self.selection.ids().to_vec();
        self.edit_history(|history| history.erase_all(&ids), cx);
    }

    /// Goes on typing what is selected, if it is only a text.
    pub fn type_selected(&mut self, cx: &mut Context<Self>) {
        self.release(cx);
        if let [id] = *self.selection.ids() {
            self.type_again(id, None, cx);
        }
    }

    /// Goes on typing the text that there is at `position`. Returns `false` if there
    /// is none, or if it is below something else.
    fn type_at(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let hit = stroke_at(&self.history, position);
        hit.is_some_and(|id| self.type_again(id, Some(position), cx))
    }

    /// Returns `false` if it is not a text. For `mouse`, see [`Typing::resume`].
    fn type_again(
        &mut self,
        id: StrokeId,
        mouse: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) -> bool {
        let stroke = self.history.get(id);
        let typing = stroke.and_then(|stroke| Typing::resume(id, stroke, mouse, &measure(cx)));
        if typing.is_none() {
            return false;
        }
        // So that the toolbar shows what it is like.
        self.select(vec![id], cx);
        self.typing = typing;
        self.typing_revision += 1;
        cx.notify();
        true
    }

    /// The text being typed, if any. It is not part of the history yet.
    pub fn typing(&self) -> Option<&Typing> {
        self.typing.as_ref()
    }

    /// Does nothing if there is none being typed.
    pub fn edit_text(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Typing)) {
        if let Some(typing) = &mut self.typing {
            edit(typing);
            typing.arrange(&measure(cx));
            self.typing_revision += 1;
            cx.notify();
        }
    }

    pub fn finish_text(&mut self, cx: &mut Context<Self>) {
        if let Some(typing) = self.typing.take() {
            match typing.finish() {
                Typed::New(stroke) => self.history.draw(stroke),
                Typed::Changed(id, stroke) => self.history.replace(vec![(id, stroke)], None),
                Typed::Erased(id) => self.history.erase_all(&[id]),
                Typed::Same => {}
            }
            self.typing_revision += 1;
            if self.tool != Tool::Select {
                self.selection.set(Vec::new());
            }
            self.selection_changed(cx);
        }
    }

    /// Button released: finishes what is being drawn, erased or moved.
    pub fn release(&mut self, cx: &mut Context<Self>) {
        self.erasing = None;
        if let Some(typing) = &mut self.typing {
            typing.release();
        }
        if self.selection.is_dragging() {
            self.selection.release(&mut self.history);
            self.selection_changed(cx);
        }
        if let Some(stroke) = self.current.take() {
            if !stroke.is_empty() {
                self.history.draw(stroke);
            } else if stroke.is_spotlight() {
                // A click turns off the one there is.
                self.history.erase(Stroke::is_spotlight, false);
            }
            cx.notify();
        }
    }

    fn erase_to(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(erasing) = &mut self.erasing else {
            return;
        };
        let from = std::mem::replace(&mut erasing.position, position);
        let radius = self.pen.eraser.diameter() / 2.;
        if self.history.erase(
            |stroke| stroke.is_touched(from, position, radius),
            erasing.has_erased,
        ) {
            erasing.has_erased = true;
            cx.notify();
        }
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        self.edit_history(History::undo, cx);
    }

    pub fn redo(&mut self, cx: &mut Context<Self>) {
        self.edit_history(History::redo, cx);
    }

    /// Also what other apps drew.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.apart.clear();
        self.edit_history(History::clear, cx);
    }

    /// What other apps drew. See [`draw_apart`](Self::draw_apart).
    pub fn apart(&self) -> &History {
        &self.apart
    }

    /// Draws what another app asks for, apart from the user's strokes. With
    /// `replace`, what it drew before goes away. Shows the app if it was hidden, but
    /// leaves the mouse to the other apps if it was.
    pub fn draw_apart(
        &mut self,
        strokes: Vec<Stroke>,
        replace: bool,
        cx: &mut Context<Self>,
    ) -> Vec<StrokeId> {
        if replace {
            self.apart.clear();
        }
        let ids = self.apart.draw_all(strokes.into_iter().map(Arc::new));
        self.hidden = false;
        cx.notify();
        ids
    }

    pub fn erase_apart(&mut self, ids: &[StrokeId], cx: &mut Context<Self>) {
        self.apart.erase_all(ids);
        cx.notify();
    }

    pub fn clear_apart(&mut self, cx: &mut Context<Self>) {
        self.apart.clear();
        cx.notify();
    }

    /// Finishes any stroke or text in progress first, so that it counts too.
    fn edit_history(&mut self, edit: impl FnOnce(&mut History), cx: &mut Context<Self>) {
        self.release(cx);
        self.finish_text(cx);
        edit(&mut self.history);
        self.selection_changed(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::InkState;
    use crate::drawing::custom_pen::{PenId, ToolId};
    use crate::drawing::pen::{LineStyle, Pen, PenColor, PenWidth, Rgb};
    use crate::drawing::tools::Tool;
    use crate::settings::Settings;
    use gpui_kit::{AppContext as _, Context, Entity, TestAppContext};

    /// A thick blue dotted line.
    fn state(cx: &mut TestAppContext) -> (Entity<InkState>, PenId) {
        let mut settings = Settings::default();
        let id = settings.add_pen().unwrap();
        let pen = settings.pen_mut(id).unwrap();
        pen.draws = Tool::Line;
        pen.style = LineStyle::Dotted;
        pen.color = Rgb::BLUE;
        pen.width = PenWidth::THICK;
        (cx.new(|_| InkState::new(settings)), id)
    }

    fn update<T>(
        state: &Entity<InkState>,
        cx: &mut TestAppContext,
        change: impl FnOnce(&mut InkState, &mut Context<InkState>) -> T,
    ) -> (Tool, Pen) {
        state.update(cx, |state, cx| {
            change(state, cx);
            (state.tool(), *state.pen())
        })
    }

    #[gpui_kit::test]
    fn a_pen_does_not_change_what_the_rest_draw_with(cx: &mut TestAppContext) {
        let (state, id) = state(cx);
        let (_, shared) = update(&state, cx, |state, cx| {
            state.set_rgb(Rgb::GREEN, cx);
        });
        let blue = Pen {
            color: PenColor::Listed(5),
            rgb: Rgb::BLUE,
            width: PenWidth::THICK,
            style: LineStyle::Dotted,
            ..shared
        };
        let used = update(&state, cx, |state, cx| state.set_pen(id, cx));
        assert_eq!(used, (Tool::Line, blue));

        // The pointer does not count, and changes last until another is chosen.
        update(&state, cx, |state, cx| state.set_width(PenWidth::THIN, cx));
        let thin = Pen {
            width: PenWidth::THIN,
            ..blue
        };
        let used = update(&state, cx, |state, cx| state.set_tool(Tool::Pointer, cx));
        assert_eq!(used, (Tool::Pointer, thin));
        let used = update(&state, cx, InkState::toggle_pointer);
        assert_eq!(used, (Tool::Line, thin));
        let used = update(&state, cx, |state, cx| state.set_pen(id, cx));
        assert_eq!(used, (Tool::Line, blue));
        // Even if it draws the same.
        let used = update(&state, cx, |state, cx| state.set_tool(Tool::Line, cx));
        assert_eq!(used, (Tool::Line, shared));
    }

    #[gpui_kit::test]
    fn the_custom_color_is_for_every_tool(cx: &mut TestAppContext) {
        let (state, id) = state(cx);
        let color = Rgb::new(0x123456);
        update(&state, cx, |state, cx| {
            state.set_pen(id, cx);
            state.set_custom_color(color, cx);
        });
        let (_, pen) = update(&state, cx, |state, cx| state.set_tool(Tool::Pen, cx));
        assert_eq!(pen.rgb, Rgb::RED);
        state.read_with(cx, |state, _| {
            assert_eq!(state.settings().custom_color, color);
        });
        let (_, pen) = update(&state, cx, |state, cx| {
            state.set_color(PenColor::Custom, cx);
        });
        assert_eq!(pen.rgb, color);
    }

    #[gpui_kit::test]
    fn the_pen_follows_the_colors_of_the_settings(cx: &mut TestAppContext) {
        let (state, id) = state(cx);
        let orange = Rgb::new(0xff8800);
        let edit = |state: &mut InkState, cx: &mut Context<InkState>, color, rgb| {
            state.edit_settings(cx, |settings| settings.set_color(color, rgb));
        };
        let (_, pen) = update(&state, cx, |state, cx| {
            edit(state, cx, PenColor::Listed(2), orange);
        });
        assert_eq!((pen.color, pen.rgb), (PenColor::Listed(2), orange));
        // It is the same, but with another number.
        let (_, pen) = update(&state, cx, |state, cx| {
            state.edit_settings(cx, |settings| settings.remove_color(0));
        });
        assert_eq!((pen.color, pen.rgb), (PenColor::Listed(1), orange));
        // It goes on drawing, even if it is not there.
        let (_, pen) = update(&state, cx, |state, cx| {
            state.edit_settings(cx, |settings| settings.remove_color(1));
        });
        assert_eq!((pen.color, pen.rgb), (PenColor::Custom, orange));
        let (_, pen) = update(&state, cx, |state, cx| {
            state.set_custom_color(orange, cx);
            edit(state, cx, PenColor::Custom, Rgb::GREEN);
        });
        assert_eq!((pen.color, pen.rgb), (PenColor::Custom, Rgb::GREEN));

        // The ones of the user do not change on their own.
        let (_, pen) = update(&state, cx, |state, cx| {
            state.set_pen(id, cx);
            let color = state.settings().color_of(Rgb::BLUE);
            assert_eq!(state.pen().color, color);
            edit(state, cx, color, Rgb::WHITE);
        });
        assert_eq!((pen.color, pen.rgb), (PenColor::Custom, Rgb::BLUE));
    }

    #[gpui_kit::test]
    fn the_pen_in_use_can_be_changed_and_removed(cx: &mut TestAppContext) {
        let (state, id) = state(cx);
        update(&state, cx, |state, cx| state.set_pen(id, cx));
        let (tool, pen) = update(&state, cx, |state, cx| {
            state.edit_settings(cx, |settings| {
                let pen = settings.pen_mut(id).unwrap();
                pen.draws = Tool::Arrow;
                pen.style = LineStyle::Solid;
            });
            assert_eq!(state.tool_id(), ToolId::Pen(id));
        });
        assert_eq!((tool, pen.style), (Tool::Arrow, LineStyle::Solid));

        let used = update(&state, cx, |state, cx| {
            state.edit_settings(cx, |settings| settings.remove_pen(id));
            assert_eq!(state.tool_id(), ToolId::Tool(Tool::Arrow));
        });
        let start = *InkState::new(Settings::default()).pen();
        assert_eq!(used, (Tool::Arrow, start));
    }

    #[gpui_kit::test]
    fn everything_can_go_back_to_the_start(cx: &mut TestAppContext) {
        let (state, id) = state(cx);
        let (_, pen) = update(&state, cx, |state, cx| {
            state.set_custom_color(Rgb::new(0x123456), cx);
            state.set_pen(id, cx);
            state.restore_defaults(cx);
            assert_eq!(*state.settings(), Settings::default());
        });
        assert_eq!(pen, *InkState::new(Settings::default()).pen());
    }
}
