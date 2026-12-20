//! The names of what is in the toolbar, shown for whatever is under the mouse or
//! reached with the keyboard. The ones of GPUI Kit are painted inside the window of
//! the button, and the toolbar has no room for them, so these have their own.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{ActiveTheme, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::state::InkState;
use crate::ui::window::{Side, bounds_next_to, open_window, panel_bounds};

/// How long the mouse has to be on something.
pub const DELAY: Duration = Duration::from_millis(400);
/// When going from one to another in less than this, there is no wait.
const PAUSE: Duration = Duration::from_millis(200);

/// The tooltips of the toolbar, of which at most one is shown.
pub struct Tooltips {
    state: Entity<InkState>,
    /// What has a tooltip, by its identifier.
    named: HashMap<SharedString, Named>,
    current: Option<Current>,
    /// When the mouse last left something whose tooltip was shown.
    left: Option<Instant>,
}

#[derive(Default)]
struct Named {
    name: SharedString,
    /// Where it is in the toolbar, from left to right.
    center: Rc<Cell<Pixels>>,
}

struct Current {
    /// What it names.
    id: SharedString,
    /// Keeps its window open. `None` until it has been long enough.
    shown: Option<Entity<()>>,
    _timer: Task<()>,
}

impl Tooltips {
    pub fn new(state: Entity<InkState>) -> Self {
        Self {
            state,
            named: HashMap::new(),
            current: None,
            left: None,
        }
    }

    pub fn set_name(&mut self, id: SharedString, name: SharedString) {
        self.named.entry(id).or_default().name = name;
    }

    /// Shows the name of `id` when the mouse is on `element`. It goes around it,
    /// because buttons ignore the mouse while they are disabled.
    pub fn wrap(
        this: &Entity<Self>,
        id: SharedString,
        element: impl IntoElement,
        cx: &App,
    ) -> Stateful<Div> {
        let center = this.read(cx).named[&id].center.clone();
        let this = this.clone();
        div()
            .id(SharedString::from(format!("{id}-with-tooltip")))
            .on_prepaint(move |bounds, _, _| center.set(bounds.center().x))
            .on_hover(move |hovered, window, cx| {
                this.update(cx, |this, cx| this.hover(id.clone(), *hovered, window, cx));
            })
            .child(element)
    }

    fn hover(
        &mut self,
        id: SharedString,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The mouse may already be on another one when it leaves.
        let is_shown = |current: &Current| current.shown.is_some();
        if hovered {
            let was_shown = self.current.as_ref().is_some_and(is_shown)
                || self.left.is_some_and(|left| left.elapsed() < PAUSE);
            let delay = if was_shown { Duration::ZERO } else { DELAY };
            self.show(id, delay, window, cx);
        } else if let Some(current) = self.current.take_if(|current| current.id == id)
            && is_shown(&current)
        {
            self.left = Some(Instant::now());
        }
    }

    pub fn show(
        &mut self,
        id: SharedString,
        delay: Duration,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let timer = cx.spawn_in(window, {
            let id = id.clone();
            async move |this, cx| {
                cx.background_executor().timer(delay).await;
                // It only fails if the toolbar is gone.
                let _ = this.update_in(cx, |this, window, cx| {
                    let named = &this.named[&id];
                    let (name, center) = (named.name.clone(), named.center.get());
                    let shown = open(name, center, &this.state, window, cx);
                    if let Some(current) = &mut this.current {
                        current.shown = Some(shown);
                    }
                });
            }
        });
        self.current = Some(Current {
            id,
            shown: None,
            _timer: timer,
        });
    }

    pub fn hide(&mut self) {
        self.current = None;
    }
}

/// Shows `text` next to the toolbar, centered on `x`, until what it returns is
/// dropped.
fn open(
    text: SharedString,
    x: Pixels,
    state: &Entity<InkState>,
    toolbar: &Window,
    cx: &mut App,
) -> Entity<()> {
    let label = Label { text };
    let size = label.size(toolbar, cx);
    let display = toolbar.display(cx);
    let display_id = display.as_ref().map(|display| display.id());
    let bounds = display.map(|display| {
        let toolbar = toolbar.bounds();
        let x = toolbar.left() + x - size.width / 2.;
        // Without covering the panel, if there is one.
        let panel = state.read(cx).panel();
        let panel = panel.map(|panel| panel_bounds(panel, toolbar, display.visible_bounds()));
        let side = match panel {
            Some(panel) if panel.top() < toolbar.top() => Side::Below,
            _ => Side::Above,
        };
        // It may cover the taskbar, which is better than not seeing it.
        bounds_next_to(toolbar, size, x, display.bounds(), side)
    });
    let shown = cx.new(|_| ());
    let weak = shown.downgrade();
    open_window(state, bounds, display_id, false, cx, move |window, cx| {
        match weak.upgrade() {
            Some(shown) => window
                .observe_release(&shown, cx, |_, window, _| window.remove_window())
                .detach(),
            None => window.remove_window(),
        }
        cx.new(|_| label).into()
    })
    .detach_and_log_err(cx);
    shown
}

const PADDING: Pixels = px(8.);
/// Windows does not let windows with a frame be much smaller.
const HEIGHT: Pixels = px(32.);

/// What fills the window of a tooltip.
struct Label {
    text: SharedString,
}

impl Label {
    /// What its window has to measure.
    fn size(&self, window: &Window, cx: &App) -> Size<Pixels> {
        let mut style = window.text_style();
        style.font_family = cx.theme().font_family.clone();
        let run = style.to_run(self.text.len());
        let font_size = rems(0.75).to_pixels(window.rem_size());
        let text = window
            .text_system()
            .shape_line(self.text.clone(), font_size, &[run], None);
        size((text.width + PADDING * 2.).ceil() + px(2.), HEIGHT)
    }
}

impl Render for Label {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .id("tooltip")
            .test_support()
            .role(Role::Tooltip)
            .aria_label(self.text.clone())
            .size_full()
            .justify_center()
            .whitespace_nowrap()
            .text_xs()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .child(self.text.clone())
    }
}
