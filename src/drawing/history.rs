//! History of what has been drawn, with undo and redo.
//!
//! It stores edits, not the result: erasing, clearing and changing a stroke are
//! edits like any other, which is why they can be undone.

use std::sync::Arc;

use crate::drawing::pen::PenSetting;
use crate::drawing::stroke::Stroke;

/// Which stroke it is, also after changing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct StrokeId(usize);

impl StrokeId {
    /// As other apps know it.
    pub fn number(self) -> usize {
        self.0
    }

    pub fn from_number(number: usize) -> Self {
        Self(number)
    }
}

/// Shared with whoever paints it, which may be another thread.
type Object = (StrokeId, Arc<Stroke>);

enum Edit {
    Draw(Vec<Object>),
    /// What these strokes are like from then on.
    Replace(Vec<Object>),
    Erase(Vec<StrokeId>),
    Clear,
}

/// The edits of one of these kinds that follow each other are a single one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Merge {
    Ink(PenSetting),
    Move,
}

#[derive(Default)]
pub struct History {
    done: Vec<Edit>,
    /// Undone edits, with the next one to redo at the end.
    undone: Vec<Edit>,
    /// The visible strokes, in order.
    visible: Vec<Object>,
    /// What the last edit can be merged with.
    merge: Option<Merge>,
    last_id: usize,
    revision: usize,
}

impl History {
    /// Changes whenever the visible strokes may have changed.
    pub fn revision(&self) -> usize {
        self.revision
    }

    /// The visible strokes, from oldest to newest.
    pub fn strokes(&self) -> impl DoubleEndedIterator<Item = &Arc<Stroke>> {
        self.visible.iter().map(|(_, stroke)| stroke)
    }

    /// The same, each one with its identifier.
    pub fn objects(&self) -> impl DoubleEndedIterator<Item = (StrokeId, &Arc<Stroke>)> {
        self.visible.iter().map(|(id, stroke)| (*id, stroke))
    }

    pub fn get(&self, id: StrokeId) -> Option<&Arc<Stroke>> {
        let mut objects = self.objects();
        objects.find_map(|(other, stroke)| (other == id).then_some(stroke))
    }

    /// A spotlight takes the place of the one there was.
    pub fn draw(&mut self, stroke: impl Into<Arc<Stroke>>) {
        self.draw_all([stroke.into()]);
    }

    /// In a single edit. Returns which ones they are.
    pub fn draw_all(&mut self, strokes: impl IntoIterator<Item = Arc<Stroke>>) -> Vec<StrokeId> {
        let objects = strokes.into_iter().map(|stroke| {
            self.last_id += 1;
            (StrokeId(self.last_id), stroke)
        });
        let objects: Vec<_> = objects.collect();
        let ids = objects.iter().map(|(id, _)| *id).collect();
        if !objects.is_empty() {
            self.push(Edit::Draw(objects));
        }
        ids
    }

    /// Changes the strokes with these identifiers, without changing their place among
    /// the others. With `merge`, it is part of the previous edit if it was the same
    /// with the same strokes.
    pub fn replace(&mut self, strokes: Vec<Object>, merge: Option<Merge>) {
        if strokes.is_empty() {
            return;
        }
        let is_same = |last: &[Object]| {
            let pairs = last.iter().zip(&strokes);
            last.len() == strokes.len() && pairs.into_iter().all(|((a, _), (b, _))| a == b)
        };
        match self.done.last_mut() {
            Some(Edit::Replace(last))
                if merge.is_some() && self.merge == merge && is_same(last) =>
            {
                *last = strokes;
                self.changed();
            }
            _ => self.push(Edit::Replace(strokes)),
        }
        self.merge = merge;
    }

    /// The next edit will not be merged with the last one.
    pub fn seal(&mut self) {
        self.merge = None;
    }

    /// Erases the visible strokes that satisfy `is_erased` and returns whether
    /// there were any. With `extend_last` they are added to the previous erase,
    /// so that one eraser pass is undone in a single step.
    pub fn erase(&mut self, is_erased: impl Fn(&Stroke) -> bool, extend_last: bool) -> bool {
        let erased = self.objects().filter(|(_, stroke)| is_erased(stroke));
        let erased: Vec<_> = erased.map(|(id, _)| id).collect();
        match self.done.last_mut() {
            _ if erased.is_empty() => return false,
            Some(Edit::Erase(last)) if extend_last => {
                last.extend(erased);
                self.changed();
            }
            _ => self.push(Edit::Erase(erased)),
        }
        true
    }

    pub fn erase_all(&mut self, ids: &[StrokeId]) {
        if !ids.is_empty() {
            self.push(Edit::Erase(ids.to_vec()));
        }
    }

    pub fn can_clear(&self) -> bool {
        !self.visible.is_empty()
    }

    pub fn clear(&mut self) {
        if self.can_clear() {
            self.push(Edit::Clear);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    pub fn undo(&mut self) {
        self.undone.extend(self.done.pop());
        self.seal();
        self.changed();
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    pub fn redo(&mut self) {
        self.done.extend(self.undone.pop());
        self.seal();
        self.changed();
    }

    fn push(&mut self, edit: Edit) {
        apply(&edit, &mut self.visible);
        self.done.push(edit);
        self.undone.clear();
        self.seal();
        self.revision += 1;
    }

    /// All over again.
    fn changed(&mut self) {
        self.visible.clear();
        for edit in &self.done {
            apply(edit, &mut self.visible);
        }
        self.revision += 1;
    }
}

fn apply(edit: &Edit, visible: &mut Vec<Object>) {
    match edit {
        Edit::Draw(drawn) => {
            if drawn.iter().any(|(_, stroke)| stroke.is_spotlight()) {
                visible.retain(|(_, stroke)| !stroke.is_spotlight());
            }
            visible.extend(drawn.iter().cloned());
        }
        Edit::Replace(changed) => {
            for (id, stroke) in changed {
                // Identifiers are in order, as nothing changes place.
                if let Ok(index) = visible.binary_search_by_key(id, |(id, _)| *id) {
                    visible[index].1 = stroke.clone();
                }
            }
        }
        Edit::Erase(erased) => visible.retain(|(id, _)| !erased.contains(id)),
        Edit::Clear => visible.clear(),
    }
}

#[cfg(test)]
mod tests {
    use super::{History, Merge};
    use crate::drawing::pen::Area;
    use crate::drawing::stroke::{Shape, Stroke};
    use gpui_kit::{black, point, px};

    fn history(strokes: usize) -> History {
        let mut history = History::default();
        for _ in 0..strokes {
            draw(&mut history);
        }
        history
    }

    fn draw(history: &mut History) {
        let start = point(px(0.), px(0.));
        history.draw(Stroke::new(Shape::Freehand, start, black(), px(4.)));
    }

    #[test]
    fn undoes_and_redoes_stroke_by_stroke() {
        let mut history = history(2);
        history.undo();
        assert_eq!(history.strokes().count(), 1);
        history.undo();
        assert_eq!(history.strokes().count(), 0);
        assert!(!history.can_undo());

        history.redo();
        history.redo();
        assert_eq!(history.strokes().count(), 2);
        assert!(!history.can_redo());
    }

    #[test]
    fn clear_can_be_undone() {
        let mut history = history(3);
        history.clear();
        assert_eq!(history.strokes().count(), 0);
        history.undo();
        assert_eq!(history.strokes().count(), 3);
    }

    #[test]
    fn clearing_with_nothing_visible_is_not_an_edit() {
        let mut history = history(1);
        history.clear();
        history.clear();
        history.undo();
        assert_eq!(history.strokes().count(), 1);
    }

    #[test]
    fn drawing_discards_the_redo_history() {
        let mut history = history(2);
        history.undo();
        draw(&mut history);
        assert!(!history.can_redo());
        assert_eq!(history.strokes().count(), 2);
    }

    #[test]
    fn undo_and_redo_do_nothing_without_history() {
        let mut history = history(0);
        history.undo();
        history.redo();
        history.clear();
        assert!(!history.can_undo() && !history.can_redo());
    }

    #[test]
    fn there_is_only_one_spotlight() {
        let spotlight = |x| {
            let corner = point(px(x), px(0.));
            let shape = Shape::Spotlight(Area::Rectangle);
            Stroke::new(shape, corner, black(), px(2.))
        };
        let mut history = history(1);
        history.draw(spotlight(0.));
        draw(&mut history);
        history.draw(spotlight(10.));
        assert_eq!(history.strokes().count(), 3);
        assert!(history.strokes().last().unwrap().is_spotlight());
        history.undo();
        let spotlights = history.strokes().map(|stroke| stroke.is_spotlight());
        assert_eq!(spotlights.collect::<Vec<_>>(), [false, true, false]);
    }

    #[test]
    fn an_eraser_pass_is_undone_in_one_step() {
        let mut history = History::default();
        for x in [0., 10., 20.] {
            let start = point(px(x), px(0.));
            history.draw(Stroke::new(Shape::Freehand, start, black(), px(4.)));
        }
        let at = |x: f32| {
            let position = point(px(x), px(0.));
            move |stroke: &Stroke| stroke.is_touched(position, position, px(1.))
        };

        assert!(history.erase(at(0.), false));
        assert!(!history.erase(at(0.), true), "it was already erased");
        assert!(history.erase(at(20.), true));
        assert_eq!(history.strokes().count(), 1);
        history.undo();
        assert_eq!(history.strokes().count(), 3);
        history.redo();
        assert_eq!(history.strokes().count(), 1);

        assert!(history.erase(at(10.), false));
        assert!(!history.can_clear());
        history.undo();
        assert_eq!(history.strokes().count(), 1);
    }

    #[test]
    fn strokes_change_without_changing_place() {
        let mut history = history(3);
        let width = |history: &History| {
            let widths = history.strokes().map(|stroke| f32::from(stroke.width()));
            widths.collect::<Vec<_>>()
        };
        let id = history.objects().nth(1).unwrap().0;
        let change = |history: &mut History, width: f32, merge| {
            let start = point(px(0.), px(0.));
            let stroke = Stroke::new(Shape::Freehand, start, black(), px(width));
            history.replace(vec![(id, stroke.into())], merge);
        };
        change(&mut history, 1., None);
        change(&mut history, 2., None);
        assert_eq!(width(&history), [4., 2., 4.]);
        history.undo();
        assert_eq!(width(&history), [4., 1., 4.]);

        // The ones in a row count as one, until something else happens.
        for new in [5., 6., 7.] {
            change(&mut history, new, Some(Merge::Move));
        }
        history.seal();
        change(&mut history, 8., Some(Merge::Move));
        assert_eq!(width(&history), [4., 8., 4.]);
        history.undo();
        assert_eq!(width(&history), [4., 7., 4.]);
        history.undo();
        assert_eq!(width(&history), [4., 1., 4.]);
        history.redo();
        change(&mut history, 9., Some(Merge::Move));
        history.undo();
        assert_eq!(
            width(&history),
            [4., 7., 4.],
            "not with one that was redone"
        );

        history.erase_all(&[id]);
        assert_eq!(width(&history), [4., 4.]);
        history.undo();
        assert_eq!(width(&history), [4., 7., 4.]);
    }
}
