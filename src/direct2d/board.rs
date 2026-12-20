//! What there is to paint: the last scene received and, above it, the strokes
//! that are not part of it yet.

use async_channel::Sender;
use gpui_kit::{Pixels, Point};

use super::{Event, Scene};
use crate::drawing::pen::PenSetting;
use crate::drawing::selection::{Cursor, Frame};
use crate::drawing::stroke::{DragMode, PressMode, Stroke};
use crate::drawing::tools::Tool;

pub struct Board {
    scene: Scene,
    /// Strokes drawn here whose press is not over in `scene`, with the number
    /// of that press. There can be more than one if the scene takes a while.
    previews: Vec<(usize, Stroke)>,
    /// See [`Tool::sample`](crate::drawing::tools::Tool::sample).
    sample: Option<Stroke>,
    /// What shows the selection.
    marks: Vec<Stroke>,
    presses: usize,
    is_pressed: bool,
    events: Sender<Event>,
}

impl Board {
    pub fn new(events: Sender<Event>) -> Self {
        Self {
            scene: Scene::default(),
            previews: Vec::new(),
            sample: None,
            marks: Vec::new(),
            presses: 0,
            is_pressed: false,
            events,
        }
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// What to paint above the strokes of the scene.
    pub fn previews(&self) -> impl Iterator<Item = &Stroke> {
        let previews = self.previews.iter().map(|(_, stroke)| stroke);
        let typing = self.scene.typing.iter().map(|stroke| &**stroke);
        let strokes = typing.chain(previews).chain(&self.sample);
        strokes.chain(&self.marks)
    }

    /// The preview that follows the mouse, if any.
    pub fn current(&self) -> Option<&Stroke> {
        let (press, stroke) = self.previews.last()?;
        (self.is_pressed && *press == self.presses).then_some(stroke)
    }

    /// Replaces the scene, along with the previews that are already in it or
    /// will never be.
    pub fn set_scene(&mut self, scene: Scene) {
        self.previews
            .retain(|(press, _)| *press > scene.settings.presses_over);
        let settings = &scene.settings;
        self.sample = settings
            .sample
            .and_then(|sample| settings.tool.sample(sample, &settings.pen));
        let frame = scene.frame.iter().flat_map(Frame::strokes);
        self.marks = frame.chain(scene.area.clone()).collect();
        self.scene = scene;
    }

    pub fn press(&mut self, position: Point<Pixels>, mode: PressMode) {
        self.release();
        self.is_pressed = true;
        self.sample = None;
        self.presses += 1;
        // Erasing is up to the state, which has the strokes.
        if !mode.erase {
            let settings = &self.scene.settings;
            // The scene may not have the last ones yet.
            let finished = self.scene.strokes.iter().map(|stroke| &**stroke);
            let others = finished.chain(self.previews.iter().map(|(_, stroke)| stroke));
            let stroke = settings.tool.start_stroke(position, &settings.pen, others);
            self.previews
                .extend(stroke.map(|stroke| (self.presses, stroke)));
        }
        self.send(Event::Press { position, mode });
    }

    /// None while the button is pressed, as it stays the same.
    pub fn cursor_at(&self, position: Point<Pixels>) -> Option<Cursor> {
        match self.scene.settings.tool {
            _ if self.is_pressed => None,
            Tool::Text => Some(Cursor::Text),
            Tool::Select => {
                let strokes = self.scene.strokes.iter().map(|stroke| &**stroke);
                Some(Cursor::at(position, self.scene.frame.as_ref(), strokes))
            }
            _ => Some(Cursor::Arrow),
        }
    }

    /// Does nothing unless the button is pressed. Returns whether there is
    /// something new to paint.
    pub fn drag(&mut self, position: Point<Pixels>, mode: DragMode) -> bool {
        if !self.is_pressed {
            return false;
        }
        self.send(Event::Drag { position, mode });
        match self.previews.last_mut() {
            Some((press, stroke)) if *press == self.presses => stroke.drag_to(position, mode),
            _ => false,
        }
    }

    /// Keeps the preview, so that it does not disappear until the scene brings
    /// the finished stroke.
    pub fn release(&mut self) {
        if std::mem::take(&mut self.is_pressed) {
            self.send(Event::Release);
        }
    }

    pub fn scroll(&self, position: Point<Pixels>, notches: i32, setting: PenSetting) {
        self.send(Event::Scroll {
            position,
            notches,
            setting,
        });
    }

    fn send(&self, event: Event) {
        // It only fails while the app is quitting.
        let _ = self.events.try_send(event);
    }
}

#[cfg(test)]
mod tests {
    use async_channel::Receiver;
    use gpui_kit::{point, px};

    use super::{Board, DragMode, Event, PenSetting, Pixels, Point, PressMode, Scene, Stroke};
    use crate::direct2d::Settings;
    use crate::drawing::tools::{Sample, Tool};

    const PLAIN: PressMode = PressMode {
        erase: false,
        extend: false,
        is_double: false,
    };
    const ERASE: PressMode = PressMode {
        erase: true,
        ..PLAIN
    };

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    fn board() -> (Board, Receiver<Event>) {
        let (sender, receiver) = async_channel::unbounded();
        (Board::new(sender), receiver)
    }

    fn scene(tool: Tool, presses_over: usize) -> Scene {
        Scene {
            settings: Settings {
                tool,
                presses_over,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn sends_the_mouse_only_while_pressed() {
        let (mut board, events) = board();
        board.drag(at(1., 1.), DragMode::default());
        board.release();
        assert!(events.is_empty());

        board.press(at(1., 1.), PLAIN);
        let mode = DragMode {
            constrain: true,
            from_center: true,
            is_moving: true,
        };
        board.drag(at(2., 2.), mode);
        board.release();
        let events: Vec<_> = std::iter::from_fn(|| events.try_recv().ok()).collect();
        let drag = Event::Drag {
            position: at(2., 2.),
            mode,
        };
        let press = Event::Press {
            position: at(1., 1.),
            mode: PLAIN,
        };
        assert_eq!(events, [press, drag, Event::Release]);
    }

    #[test]
    fn previews_stay_until_the_scene_has_them() {
        let (mut board, _events) = board();
        for x in [10., 20.] {
            board.press(at(x, 0.), PLAIN);
            assert!(board.drag(at(x, 50.), DragMode::default()));
        }
        assert_eq!(board.previews().count(), 2);
        board.set_scene(scene(Tool::Pen, 0));
        assert_eq!(board.previews().count(), 2);
        board.set_scene(scene(Tool::Pen, 1));
        assert_eq!(board.previews().count(), 1);
        assert!(board.current().is_some(), "still being drawn");
        board.release();
        assert!(board.current().is_none());
        board.set_scene(scene(Tool::Pen, 2));
        assert_eq!(board.previews().count(), 0);
    }

    #[test]
    fn numbers_do_not_wait_for_the_scene() {
        let (mut board, _events) = board();
        board.set_scene(scene(Tool::Number, 0));
        for _ in 0..3 {
            board.press(at(10., 10.), PLAIN);
        }
        let numbers: Vec<_> = board.previews().filter_map(Stroke::number).collect();
        assert_eq!(numbers, [1, 2, 3]);

        let mut scene = scene(Tool::Number, 3);
        let shape = crate::drawing::stroke::Shape::Number(7);
        let stroke = Stroke::new(shape, at(0., 0.), gpui_kit::black(), px(30.));
        scene.strokes.push(stroke.into());
        board.set_scene(scene);
        board.press(at(10., 10.), PLAIN);
        assert_eq!(board.current().and_then(Stroke::number), Some(8));
    }

    #[test]
    fn a_stroke_undone_halfway_does_not_go_on() {
        let (mut board, _events) = board();
        board.press(at(10., 10.), PLAIN);
        board.set_scene(scene(Tool::Pen, 1));
        assert!(!board.drag(at(50., 50.), DragMode::default()));
        assert_eq!(board.previews().count(), 0);
    }

    #[test]
    fn the_sample_goes_away_when_drawing() {
        let (mut board, _events) = board();
        let mut scene = scene(Tool::Arrow, 0);
        scene.settings.sample = Some(Sample {
            position: at(30., 30.),
            setting: PenSetting::Width,
        });
        board.set_scene(scene);
        let dots: Vec<_> = board.previews().map(Stroke::dot).collect();
        assert_eq!(dots, [Some(at(30., 30.))]);
        board.press(at(10., 10.), PLAIN);
        let dots: Vec<_> = board.previews().map(Stroke::dot).collect();
        assert_eq!(dots, [None], "only the arrow");
    }

    #[test]
    fn there_is_no_preview_without_drawing() {
        for tool in [Tool::Pointer, Tool::Select, Tool::Eraser, Tool::Text] {
            let (mut board, _events) = board();
            board.set_scene(scene(tool, 0));
            board.press(at(10., 10.), PLAIN);
            board.drag(at(50., 50.), DragMode::default());
            assert_eq!(board.previews().count(), 0, "{tool:?}");
        }
        let (mut board, _events) = board();
        board.press(at(10., 10.), ERASE);
        assert_eq!(board.previews().count(), 0, "erasing with the pen");
    }
}
