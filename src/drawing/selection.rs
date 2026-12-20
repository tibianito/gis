//! Finished strokes as objects: choosing some of them, moving them and changing
//! their size.
//!
//! While the button is pressed, the history is left alone: [`Selection::strokes`]
//! gives what there is to see. The whole drag is a single edit at the end.

use std::sync::Arc;

use gpui_kit::{Bounds, Pixels, Point, hsla, point, px, size, white};

use crate::drawing::history::{History, StrokeId};
use crate::drawing::pen::Fill;
use crate::drawing::stroke::{DragMode, Resize, Shape, Stroke};

/// How close to a stroke counts as on it.
const REACH: Pixels = px(5.);
/// How far the mouse has to go for it not to be a click.
pub const DRAG_THRESHOLD: Pixels = px(3.);
/// Between what is selected and the frame around it.
const PADDING: Pixels = px(6.);
const HANDLE_SIZE: Pixels = px(9.);
/// From the center of a handle.
const HANDLE_REACH: Pixels = px(7.);
/// In a shorter side, the handle in the middle would be too close to the others.
const MIN_SIDE: Pixels = px(48.);

#[derive(Default)]
pub struct Selection {
    /// Without any order.
    ids: Vec<StrokeId>,
    drag: Option<Drag>,
    revision: usize,
}

struct Drag {
    from: Point<Pixels>,
    action: Action,
    /// The ones that were selected, in the order of the history.
    before: Vec<(StrokeId, Arc<Stroke>)>,
    /// The same ones as they are now, unless it is still a click.
    changed: Option<Vec<(StrokeId, Arc<Stroke>)>>,
}

enum Action {
    Move {
        /// What to select if it ends up being a click, if it is not the same.
        click: Option<Vec<StrokeId>>,
    },
    Resize(Frame, Handle),
    /// Selects what there is in an area, up to this corner.
    Area(Point<Pixels>),
}

impl Selection {
    pub fn ids(&self) -> &[StrokeId] {
        &self.ids
    }

    /// Changes whenever [`strokes`](Self::strokes), [`frame`](Self::frame) or
    /// [`area`](Self::area) may have changed without the history doing so.
    pub fn revision(&self) -> usize {
        self.revision
    }

    pub fn set(&mut self, ids: Vec<StrokeId>) {
        self.ids = ids;
        self.drag = None;
        self.revision += 1;
    }

    /// Leaves out the ones that are gone.
    pub fn update(&mut self, history: &History) {
        let exists = |id: &StrokeId| history.objects().any(|(other, _)| other == *id);
        self.ids.retain(exists);
        self.revision += 1;
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The button has been pressed. With `extend`, the rest of the selection stays, and
    /// what was already selected no longer is.
    pub fn press(&mut self, position: Point<Pixels>, extend: bool, history: &History) {
        let frame = self.frame(history).filter(|_| !extend);
        let handle = frame.as_ref().and_then(|frame| frame.handle_at(position));
        let is_inside = frame.as_ref().is_some_and(|frame| frame.contains(position));
        let hit = stroke_at(history, position);
        let is_selected = |id: StrokeId| self.ids.contains(&id);
        let is_on_selected = || {
            let mut touched = history
                .objects()
                .filter(|(_, stroke)| hits(stroke, position));
            touched.any(|(id, _)| is_selected(id))
        };
        let action = match (handle, frame, hit) {
            (Some(handle), Some(frame), _) => Some(Action::Resize(frame, handle)),
            (_, _, Some(id)) if extend => {
                if is_selected(id) {
                    self.ids.retain(|other| *other != id);
                    None
                } else {
                    self.ids.push(id);
                    Some(Action::Move { click: None })
                }
            }
            // Even if there is another one above: it is the one being moved.
            (_, _, Some(id)) if is_on_selected() => Some(Action::Move {
                click: Some(vec![id]),
            }),
            (_, _, Some(id)) => {
                self.ids = vec![id];
                Some(Action::Move { click: None })
            }
            (_, _, None) if is_inside => Some(Action::Move {
                click: Some(Vec::new()),
            }),
            (_, _, None) => {
                if !extend {
                    self.ids.clear();
                }
                Some(Action::Area(position))
            }
        };
        let selected = self.selected(history);
        let before = selected.map(|(id, stroke)| (id, stroke.clone())).collect();
        self.drag = action.map(|action| Drag {
            from: position,
            action,
            before,
            changed: None,
        });
        self.revision += 1;
    }

    /// The mouse has moved with the button pressed. Returns whether something has
    /// changed.
    pub fn drag(&mut self, position: Point<Pixels>, mode: DragMode, history: &History) -> bool {
        let Some(drag) = &mut self.drag else {
            return false;
        };
        let by = position - drag.from;
        let is_click = by.x.abs().max(by.y.abs()) < DRAG_THRESHOLD;
        if drag.changed.is_none() && is_click {
            return false;
        }
        let change = |change: &dyn Fn(&Stroke) -> Stroke| {
            let changed = drag.before.iter().map(|(id, stroke)| {
                let stroke = change(stroke);
                (*id, Arc::new(stroke))
            });
            changed.collect::<Vec<_>>()
        };
        let changed = match &mut drag.action {
            Action::Move { .. } => {
                let by = match mode.constrain {
                    true if by.x.abs() >= by.y.abs() => point(by.x, px(0.)),
                    true => point(px(0.), by.y),
                    false => by,
                };
                change(&|stroke| stroke.moved(by))
            }
            Action::Resize(frame, handle) => {
                let resize = frame.resize(*handle, by, mode);
                change(&|stroke| match resize {
                    Some(resize) => stroke.resized(resize),
                    None => stroke.with_end(*handle == Handle::Start, by, mode.constrain),
                })
            }
            Action::Area(corner) => {
                *corner = position;
                let area = area(drag.from, position);
                let inside = history.objects().filter(|(_, stroke)| {
                    let bounds = stroke.bounds();
                    area.contains(&bounds.origin) && area.contains(&bounds.bottom_right())
                });
                let inside = inside.map(|(id, _)| id);
                let before = drag.before.iter().map(|(id, _)| *id);
                let mut ids: Vec<_> = before.chain(inside).collect();
                ids.sort();
                ids.dedup();
                self.ids = ids;
                Vec::new()
            }
        };
        drag.changed = Some(changed);
        self.revision += 1;
        true
    }

    /// The button has been released. Does nothing if it already was.
    pub fn release(&mut self, history: &mut History) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        match (drag.action, drag.changed) {
            (Action::Move { click: Some(ids) }, None) => self.ids = ids,
            (Action::Move { .. } | Action::Resize(..), Some(changed)) => {
                history.replace(changed, None);
            }
            _ => {}
        }
        self.revision += 1;
    }

    /// The ones in `history`, with the selected ones as they are while dragging.
    pub fn strokes<'a>(
        &'a self,
        history: &'a History,
    ) -> impl Iterator<Item = (StrokeId, &'a Arc<Stroke>)> {
        let changed = self.drag.iter().flat_map(|drag| &drag.changed).flatten();
        // Both are in the same order.
        let mut changed = changed.peekable();
        history.objects().map(move |(id, stroke)| {
            let changed = changed.next_if(|(other, _)| *other == id);
            (id, changed.map_or(stroke, |(_, stroke)| stroke))
        })
    }

    /// The places in [`strokes`](Self::strokes) of the ones that are changing.
    pub fn dragged(&self, history: &History) -> Vec<usize> {
        let Some(Drag {
            changed: Some(changed),
            ..
        }) = &self.drag
        else {
            return Vec::new();
        };
        let is_changed = |id| changed.iter().any(|(other, _)| *other == id);
        let strokes = history.objects().enumerate();
        let changed = strokes.filter(|(_, (id, _))| is_changed(*id));
        changed.map(|(index, _)| index).collect()
    }

    /// The same, but only the ones that are selected.
    pub fn selected<'a>(
        &'a self,
        history: &'a History,
    ) -> impl Iterator<Item = (StrokeId, &'a Arc<Stroke>)> {
        let is_selected = |id: &StrokeId| !self.ids.is_empty() && self.ids.contains(id);
        self.strokes(history).filter(move |(id, _)| is_selected(id))
    }

    /// Around what is selected, if anything.
    pub fn frame(&self, history: &History) -> Option<Frame> {
        Frame::new(self.selected(history).map(|(_, stroke)| &**stroke))
    }

    /// The one being marked with the mouse, as it is painted.
    pub fn area(&self) -> Option<Stroke> {
        let drag = self.drag.as_ref().filter(|drag| drag.changed.is_some())?;
        let Action::Area(corner) = drag.action else {
            return None;
        };
        let area = area(drag.from, corner);
        Some(rectangle(area, accent(), px(1.)).with_fill(Fill::Tinted))
    }
}

/// The topmost one.
pub fn stroke_at(history: &History, position: Point<Pixels>) -> Option<StrokeId> {
    let mut strokes = history.objects().rev();
    let touched = strokes.find(|(_, stroke)| hits(stroke, position));
    touched.map(|(id, _)| id)
}

fn hits(stroke: &Stroke, position: Point<Pixels>) -> bool {
    stroke.is_touched(position, position, REACH)
}

fn area(a: Point<Pixels>, b: Point<Pixels>) -> Bounds<Pixels> {
    let corner = point(a.x.min(b.x), a.y.min(b.y));
    let opposite = point(a.x.max(b.x), a.y.max(b.y));
    Bounds::from_corners(corner, opposite)
}

/// What to drag to change the size of what is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// On the side of the frame in this direction, or in the corner between two of
    /// them: -1 is left or top, 0 halfway and 1 right or bottom.
    Side(i8, i8),
    /// Of a line.
    Start,
    End,
}

/// What shows the selection.
#[derive(Clone, Debug)]
pub struct Frame {
    /// As it is painted. It is not for a line, which only has handles.
    bounds: Option<Bounds<Pixels>>,
    /// What changes size.
    content: Bounds<Pixels>,
    /// Whether there is something that cannot be stretched, such as a text.
    is_proportional: bool,
    /// The width of the narrowest one of those.
    narrowest: Pixels,
    handles: Vec<(Handle, Point<Pixels>)>,
}

impl Frame {
    fn new<'a>(strokes: impl Iterator<Item = &'a Stroke>) -> Option<Self> {
        let strokes: Vec<_> = strokes.collect();
        let union = |bounds: &dyn Fn(&Stroke) -> Bounds<Pixels>| {
            let all = strokes.iter().map(|stroke| bounds(stroke));
            all.reduce(|all, bounds| all.union(&bounds))
        };
        let content = union(&Stroke::content_bounds)?;
        let bounds = union(&Stroke::bounds)?.dilate(PADDING);
        let proportional = strokes.iter().filter(|stroke| stroke.is_proportional());
        let narrowest = proportional
            .map(|stroke| stroke.width())
            .reduce(Pixels::min);

        if let [stroke] = strokes[..]
            && let Some([start, end]) = stroke.ends()
        {
            return Some(Self {
                bounds: None,
                content,
                is_proportional: false,
                narrowest: px(0.),
                handles: vec![(Handle::Start, start), (Handle::End, end)],
            });
        }
        let side = |min: Pixels, max: Pixels, direction: i8| {
            let middle = (min + max) / 2.;
            middle + (max - min) / 2. * f32::from(direction)
        };
        let mut handles = Vec::new();
        for y in [-1, 0, 1] {
            for x in [-1, 0, 1] {
                let is_shown = match (x, y) {
                    (0, 0) => false,
                    (0, _) => narrowest.is_none() && bounds.size.width >= MIN_SIDE,
                    (_, 0) => narrowest.is_none() && bounds.size.height >= MIN_SIDE,
                    _ => true,
                };
                // There is nothing to change in a dot.
                if is_shown && content.size != size(px(0.), px(0.)) {
                    let x_position = side(bounds.left(), bounds.right(), x);
                    let y_position = side(bounds.top(), bounds.bottom(), y);
                    handles.push((Handle::Side(x, y), point(x_position, y_position)));
                }
            }
        }
        Some(Self {
            bounds: Some(bounds),
            content,
            is_proportional: narrowest.is_some(),
            narrowest: narrowest.unwrap_or_default(),
            handles,
        })
    }

    pub fn handle_at(&self, position: Point<Pixels>) -> Option<Handle> {
        let is_near = |at: &Point<Pixels>| {
            let distance = position - *at;
            distance.x.abs() <= HANDLE_REACH && distance.y.abs() <= HANDLE_REACH
        };
        // The last ones are painted above.
        let mut handles = self.handles.iter().rev();
        handles.find(|(_, at)| is_near(at)).map(|(id, _)| *id)
    }

    pub fn contains(&self, position: Point<Pixels>) -> bool {
        self.bounds.is_some_and(|bounds| bounds.contains(&position))
    }

    /// What to do after dragging `handle`. None for the ends of a line.
    fn resize(&self, handle: Handle, by: Point<Pixels>, mode: DragMode) -> Option<Resize> {
        /// Of the letters, or of the circle of a number.
        const MIN_WIDTH: Pixels = px(8.);
        let Handle::Side(x, y) = handle else {
            return None;
        };
        let Bounds { origin, size } = self.content;
        let scale = |length: Pixels, by: Pixels, direction: i8| {
            if length == px(0.) || direction == 0 {
                return None;
            }
            let sides = if mode.from_center { 2. } else { 1. };
            let resized = length + by * f32::from(direction) * sides;
            // It would not be possible to make it large again.
            let shortest = px(1.);
            let resized = if resized.abs() < shortest {
                shortest
            } else {
                resized
            };
            Some(resized / length)
        };
        let mut scales = [scale(size.width, by.x, x), scale(size.height, by.y, y)];
        if self.is_proportional {
            let scale = scales.into_iter().flatten().reduce(f32::max);
            let min = MIN_WIDTH.min(self.narrowest) / self.narrowest;
            scales = [scale.map(|scale| scale.max(min)); 2];
        } else if mode.constrain && x != 0 && y != 0 {
            let largest = scales.into_iter().flatten().map(f32::abs).reduce(f32::max);
            let largest = largest.unwrap_or(1.);
            scales = scales.map(|scale| scale.map(|scale| largest.copysign(scale)));
        }
        let anchor = |origin: Pixels, length: Pixels, direction: i8| match direction {
            _ if mode.from_center => origin + length / 2.,
            1 => origin,
            -1 => origin + length,
            _ => origin + length / 2.,
        };
        Some(Resize {
            anchor: point(
                anchor(origin.x, size.width, x),
                anchor(origin.y, size.height, y),
            ),
            x: scales[0].unwrap_or(1.),
            y: scales[1].unwrap_or(1.),
        })
    }

    /// As it is painted.
    pub fn strokes(&self) -> Vec<Stroke> {
        // It can be seen on both light and dark backgrounds.
        let lines = [(white(), px(3.)), (accent(), px(1.5))];
        let bounds = self.bounds.into_iter();
        let sides =
            bounds.flat_map(|bounds| lines.map(|(color, width)| rectangle(bounds, color, width)));
        let handles = self.handles.iter().flat_map(|(handle, at)| {
            let half = HANDLE_SIZE / 2.;
            let bounds = Bounds::centered_at(*at, size(HANDLE_SIZE, HANDLE_SIZE));
            match handle {
                Handle::Side(..) => [
                    rectangle(bounds, white(), px(1.5)).with_fill(Fill::Solid),
                    rectangle(bounds, accent(), px(1.5)),
                ],
                Handle::Start | Handle::End => [
                    ellipse(bounds.dilate(half / 4.), white(), px(1.5)).with_fill(Fill::Solid),
                    ellipse(bounds.dilate(half / 4.), accent(), px(1.5)),
                ],
            }
        });
        sides.chain(handles).collect()
    }
}

/// What the mouse would do if it were pressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Arrow,
    /// Where a text can be typed.
    Text,
    Move,
    /// Between these two sides or corners.
    LeftRight,
    UpDown,
    TopLeftBottomRight,
    TopRightBottomLeft,
}

impl Cursor {
    /// With the tool to select.
    pub fn at<'a>(
        position: Point<Pixels>,
        frame: Option<&Frame>,
        mut strokes: impl Iterator<Item = &'a Stroke>,
    ) -> Self {
        let handle = frame.and_then(|frame| frame.handle_at(position));
        match handle {
            Some(Handle::Side(0, _)) => Self::UpDown,
            Some(Handle::Side(_, 0)) => Self::LeftRight,
            Some(Handle::Side(x, y)) if x == y => Self::TopLeftBottomRight,
            Some(Handle::Side(..)) => Self::TopRightBottomLeft,
            Some(Handle::Start | Handle::End) => Self::Move,
            None if frame.is_some_and(|frame| frame.contains(position)) => Self::Move,
            None if strokes.any(|stroke| hits(stroke, position)) => Self::Move,
            None => Self::Arrow,
        }
    }
}

fn accent() -> gpui_kit::Hsla {
    hsla(0.59, 1., 0.5, 1.)
}

fn rectangle(bounds: Bounds<Pixels>, color: gpui_kit::Hsla, width: Pixels) -> Stroke {
    shape(Shape::Rectangle, bounds, color, width)
}

fn ellipse(bounds: Bounds<Pixels>, color: gpui_kit::Hsla, width: Pixels) -> Stroke {
    shape(Shape::Ellipse, bounds, color, width)
}

fn shape(shape: Shape, bounds: Bounds<Pixels>, color: gpui_kit::Hsla, width: Pixels) -> Stroke {
    let mut stroke = Stroke::new(shape, bounds.origin, color, width);
    stroke.drag_to(bounds.bottom_right(), Default::default());
    stroke
}

#[cfg(test)]
mod tests {
    use super::{Cursor, Handle, Selection};
    use crate::drawing::history::{History, StrokeId};
    use crate::drawing::stroke::{DragMode, Shape, Stroke};
    use gpui_kit::{Bounds, Pixels, Point, black, point, px, size};

    const PLAIN: DragMode = DragMode {
        constrain: false,
        from_center: false,
        is_moving: false,
    };
    const SHIFT: DragMode = DragMode {
        constrain: true,
        ..PLAIN
    };
    const ALT: DragMode = DragMode {
        from_center: true,
        ..PLAIN
    };

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    fn stroke(shape: Shape, from: (f32, f32), to: (f32, f32)) -> Stroke {
        let mut stroke = Stroke::new(shape, at(from.0, from.1), black(), px(4.));
        stroke.drag_to(at(to.0, to.1), PLAIN);
        stroke
    }

    /// A rectangle and, to its right, another one with a line across it.
    fn history() -> (History, [StrokeId; 3]) {
        let mut history = History::default();
        for (shape, from, to) in [
            (Shape::Rectangle, (100., 100.), (200., 200.)),
            (Shape::Rectangle, (300., 100.), (400., 200.)),
            (Shape::Line, (350., 50.), (350., 250.)),
        ] {
            history.draw(stroke(shape, from, to));
        }
        let ids: Vec<_> = history.objects().map(|(id, _)| id).collect();
        (history, ids.try_into().unwrap())
    }

    fn drag(
        selection: &mut Selection,
        history: &mut History,
        from: (f32, f32),
        to: (f32, f32),
        mode: DragMode,
    ) {
        selection.press(at(from.0, from.1), false, history);
        selection.drag(at(to.0, to.1), mode, history);
        selection.release(history);
    }

    fn click(selection: &mut Selection, history: &mut History, x: f32, y: f32, extend: bool) {
        selection.press(at(x, y), extend, history);
        selection.release(history);
    }

    /// The left, top, right and bottom of one of them.
    fn sides(history: &History, id: StrokeId) -> [f32; 4] {
        let (_, stroke) = history.objects().find(|(other, _)| *other == id).unwrap();
        let bounds = stroke.content_bounds();
        let sides = [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()];
        sides.map(|side| f32::from(side).round())
    }

    #[test]
    fn clicks_choose_the_topmost_one() {
        let (mut history, [left, right, line]) = history();
        let mut selection = Selection::default();
        click(&mut selection, &mut history, 100., 150., false);
        assert_eq!(selection.ids(), [left]);
        click(&mut selection, &mut history, 350., 100., false);
        assert_eq!(selection.ids(), [line], "it is above the rectangle");
        click(&mut selection, &mut history, 300., 150., true);
        assert_eq!(selection.ids(), [line, right]);
        click(&mut selection, &mut history, 350., 60., true);
        assert_eq!(selection.ids(), [right]);
        click(&mut selection, &mut history, 700., 700., false);
        assert!(selection.ids().is_empty());
        history.undo();
        assert_eq!(history.strokes().count(), 2, "choosing is not an edit");
    }

    #[test]
    fn an_area_chooses_what_it_surrounds() {
        let (mut history, [left, right, line]) = history();
        let mut selection = Selection::default();
        let mode = PLAIN;
        drag(&mut selection, &mut history, (420., 90.), (90., 220.), mode);
        assert_eq!(selection.ids(), [left, right], "the line sticks out");
        drag(
            &mut selection,
            &mut history,
            (280., 30.),
            (420., 300.),
            mode,
        );
        assert_eq!(selection.ids(), [right, line]);
        assert!(selection.area().is_none(), "it is over");
    }

    #[test]
    fn dragging_moves_everything_selected_in_one_edit() {
        let (mut history, [left, right, line]) = history();
        let mut selection = Selection::default();
        click(&mut selection, &mut history, 100., 150., false);
        click(&mut selection, &mut history, 300., 150., true);
        selection.press(at(100., 150.), false, &history);
        assert!(!selection.drag(at(101., 151.), PLAIN, &history), "a click");
        for x in [120., 140.] {
            assert!(selection.drag(at(x, 155.), PLAIN, &history));
        }
        assert_eq!(sides(&history, left)[0], 100., "not yet");
        let shown: Vec<_> = selection.strokes(&history).collect();
        assert_eq!(shown[0].1.content_bounds().left(), px(140.));
        selection.release(&mut history);
        assert_eq!(sides(&history, left), [140., 105., 240., 205.]);
        assert_eq!(sides(&history, right), [340., 105., 440., 205.]);
        assert_eq!(sides(&history, line), [350., 50., 350., 250.]);
        history.undo();
        assert_eq!(sides(&history, right), [300., 100., 400., 200.]);

        // One that was not selected comes alone, and only along one axis.
        drag(
            &mut selection,
            &mut history,
            (350., 60.),
            (380., 70.),
            SHIFT,
        );
        assert_eq!(selection.ids(), [line]);
        assert_eq!(sides(&history, line), [380., 50., 380., 250.]);
    }

    #[test]
    fn it_can_be_moved_from_the_inside_of_its_frame() {
        let (mut history, [left, ..]) = history();
        let mut selection = Selection::default();
        click(&mut selection, &mut history, 100., 150., false);
        drag(
            &mut selection,
            &mut history,
            (150., 150.),
            (160., 150.),
            PLAIN,
        );
        assert_eq!(sides(&history, left), [110., 100., 210., 200.]);
        click(&mut selection, &mut history, 160., 150., false);
        assert!(selection.ids().is_empty(), "it was only a click");
    }

    #[test]
    fn the_handles_change_the_size() {
        for (handle, to, mode, expected) in [
            (
                Handle::Side(1, 1),
                (30., 10.),
                PLAIN,
                [100., 100., 230., 210.],
            ),
            (
                Handle::Side(-1, 0),
                (30., 10.),
                PLAIN,
                [130., 100., 200., 200.],
            ),
            (
                Handle::Side(0, -1),
                (0., -50.),
                ALT,
                [100., 50., 200., 250.],
            ),
            (
                Handle::Side(1, 1),
                (30., 10.),
                SHIFT,
                [100., 100., 230., 230.],
            ),
            // To the other side.
            (
                Handle::Side(1, 0),
                (-150., 0.),
                PLAIN,
                [50., 100., 100., 200.],
            ),
        ] {
            let (mut history, [left, ..]) = history();
            let mut selection = Selection::default();
            click(&mut selection, &mut history, 100., 150., false);
            let frame = selection.frame(&history).unwrap();
            let (_, from) = frame.handles.iter().find(|(id, _)| *id == handle).unwrap();
            let from = (f32::from(from.x), f32::from(from.y));
            let to = (from.0 + to.0, from.1 + to.1);
            drag(&mut selection, &mut history, from, to, mode);
            assert_eq!(sides(&history, left), expected, "{handle:?}");
        }
    }

    #[test]
    fn lines_are_changed_by_their_ends() {
        let (mut history, [.., line]) = history();
        let mut selection = Selection::default();
        click(&mut selection, &mut history, 350., 60., false);
        drag(
            &mut selection,
            &mut history,
            (350., 250.),
            (450., 350.),
            PLAIN,
        );
        assert_eq!(sides(&history, line), [350., 50., 450., 350.]);
        drag(
            &mut selection,
            &mut history,
            (450., 350.),
            (545., 260.),
            SHIFT,
        );
        assert_eq!(sides(&history, line)[..2], [350., 50.], "at 45°");
        let [_, _, right, bottom] = sides(&history, line);
        assert_eq!(right - 350., bottom - 50.);
    }

    #[test]
    fn texts_and_numbers_keep_their_proportions() {
        let mut history = History::default();
        let text = Stroke::text(at(100., 100.), black(), px(20.), "ab\ncd".into(), px(50.));
        history.draw(text);
        let mut number = Stroke::new(Shape::Number(1), at(300., 100.), black(), px(40.));
        number.drag_to(at(300., 100.), PLAIN);
        history.draw(number);
        let mut selection = Selection::default();
        let ids: Vec<_> = history.objects().map(|(id, _)| id).collect();
        for (id, width) in [(ids[0], 20.), (ids[1], 40.)] {
            selection.set(vec![id]);
            let before = sides(&history, id);
            let frame = selection.frame(&history).unwrap();
            assert_eq!(frame.handles.len(), 4, "only in the corners");
            let (handle, from) = frame.handles[3];
            assert_eq!(handle, Handle::Side(1, 1));
            let length = before[2] - before[0];
            let from = (f32::from(from.x), f32::from(from.y));
            let to = (from.0 + length, from.1);
            drag(&mut selection, &mut history, from, to, PLAIN);
            let after = sides(&history, id);
            assert_eq!(after[..2], before[..2], "the opposite corner stays");
            assert_eq!(after[2] - after[0], 2. * length);
            let (_, stroke) = selection.selected(&history).next().unwrap();
            assert_eq!(stroke.width(), px(2. * width));

            // There is a limit.
            let to = (from.0 - 900., from.1 - 900.);
            let from = (from.0 + length, from.1 + after[3] - before[3]);
            drag(&mut selection, &mut history, from, to, PLAIN);
            let (_, stroke) = selection.selected(&history).next().unwrap();
            assert_eq!(stroke.width().round(), px(8.));
        }
    }

    #[test]
    fn the_frame_surrounds_what_is_selected() {
        let (mut history, [left, right, _]) = history();
        let mut selection = Selection::default();
        assert!(selection.frame(&history).is_none());
        selection.set(vec![left, right]);
        let frame = selection.frame(&history).unwrap();
        // The lines are 4 pixels wide.
        let expected = Bounds::new(at(92., 92.), size(px(316.), px(116.)));
        assert_eq!(frame.bounds, Some(expected));
        assert_eq!(frame.strokes().len(), 2 + 2 * 8);

        let cursor = |x, y| {
            let strokes = history.strokes().map(|stroke| &**stroke);
            Cursor::at(at(x, y), Some(&frame), strokes)
        };
        assert_eq!(cursor(92., 92.), Cursor::TopLeftBottomRight);
        assert_eq!(cursor(408., 92.), Cursor::TopRightBottomLeft);
        assert_eq!(cursor(92., 150.), Cursor::LeftRight);
        assert_eq!(cursor(250., 208.), Cursor::UpDown);
        assert_eq!(cursor(150., 150.), Cursor::Move);
        assert_eq!(cursor(350., 240.), Cursor::Move, "another stroke");
        assert_eq!(cursor(600., 600.), Cursor::Arrow);

        // What is gone is no longer selected.
        history.undo();
        history.undo();
        selection.update(&history);
        assert_eq!(selection.ids(), [left]);
    }
}
