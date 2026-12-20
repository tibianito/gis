//! Tests of the whole app, with its two windows simulated: mouse on the
//! overlay, keyboard shortcuts and toolbar buttons.

mod drawing;
mod panels;
mod selecting;
mod settings;
mod toolbar;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, ElementId, Entity, Modifiers, MouseButton, Pixels, Point,
    TestAppContext, VisualTestContext, point, px,
};

use crate::drawing::pen::PenColor;
use crate::settings::Settings;
use crate::state::InkState;
use crate::{actions, ui};

/// The ones on the toolbar at first.
const BLACK: PenColor = PenColor::Listed(0);
const WHITE: PenColor = PenColor::Listed(1);
const RED: PenColor = PenColor::Listed(2);

struct App {
    state: Entity<InkState>,
    overlay: AnyWindowHandle,
    toolbar: AnyWindowHandle,
    cx: TestAppContext,
}

impl App {
    fn open(cx: &TestAppContext) -> Self {
        let mut cx = cx.clone();
        let state = cx.update(|cx| {
            actions::bind_keys(cx);
            gpui_kit::init(cx);
            let state = cx.new(|_| InkState::new(Settings::default()));
            actions::init(&state, cx);
            ui::open(state.clone(), cx);
            state
        });
        cx.run_until_parked();

        // The toolbar is the only window with buttons.
        let windows = cx.windows();
        assert_eq!(windows.len(), 2);
        let is_toolbar = |window: &AnyWindowHandle, cx: &mut TestAppContext| {
            cx.update_window(*window, |_, window, cx| {
                window.render_frame(cx);
                window.try_find("quit").is_some()
            })
            .unwrap()
        };
        let (toolbar, overlay) = if is_toolbar(&windows[0], &mut cx) {
            (windows[0], windows[1])
        } else {
            (windows[1], windows[0])
        };
        Self {
            state,
            overlay,
            toolbar,
            cx,
        }
    }

    fn draw(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.draw_with(Modifiers::default(), from, to);
    }

    fn draw_with(&mut self, keys: Modifiers, from: Point<Pixels>, to: Point<Pixels>) {
        let mut cx = VisualTestContext::from_window(self.overlay, &self.cx);
        cx.simulate_mouse_down(from, MouseButton::Left, keys);
        cx.simulate_mouse_move(to, MouseButton::Left, keys);
        cx.simulate_mouse_up(to, MouseButton::Left, keys);
    }

    fn draw_two(&mut self) {
        self.draw(point(px(50.), px(50.)), point(px(90.), px(70.)));
        self.draw(point(px(50.), px(90.)), point(px(90.), px(99.)));
        assert_eq!(self.strokes(), 2);
    }

    fn click(&mut self, button: impl Into<ElementId>) {
        self.click_in(self.toolbar, button);
    }

    fn click_in(&mut self, window: AnyWindowHandle, button: impl Into<ElementId>) {
        let button = button.into();
        self.cx
            .update_window(window, |_, window, cx| {
                window.render_frame(cx);
                window.click(button, cx);
            })
            .unwrap();
        self.cx.run_until_parked();
    }

    /// The only other window there is, which may also be a tooltip.
    fn panel(&self) -> Option<AnyWindowHandle> {
        let mut windows = self.cx.windows().into_iter();
        windows.find(|window| ![self.overlay, self.toolbar].contains(window))
    }

    fn strokes(&self) -> usize {
        self.state.read_with(&self.cx, |state, _| {
            state.history().strokes().count() + state.current_stroke().iter().count()
        })
    }
}
