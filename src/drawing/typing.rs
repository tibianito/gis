//! A text while it is being typed, either a new one or one that was already there.

use std::ops::Range;
use std::sync::Arc;

use gpui_kit::{
    App, Hsla, Pixels, Point, SharedString, TextRun, WindowTextSystem, font, point, px,
};

use crate::drawing::history::StrokeId;
use crate::drawing::pen::{Pen, PenSetting};
use crate::drawing::selection::DRAG_THRESHOLD;
use crate::drawing::stroke::{FONT, Shape, Stroke, line_height};
use crate::drawing::tools::Tool;

const CARET_WIDTH: Pixels = px(2.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    Up,
    Down,
    /// Of the line.
    Home,
    End,
}

pub struct Typing {
    /// Where the first line starts, halfway up.
    position: Point<Pixels>,
    color: Hsla,
    /// Of the letters.
    size: Pixels,
    content: String,
    /// In bytes, like the other positions here.
    caret: usize,
    /// What an input method is still composing.
    marked: Option<Range<usize>>,
    /// What it was like before, unless it is new.
    original: Option<(StrokeId, Arc<Stroke>)>,
    grab: Option<Grab>,
    /// The text and the caret, as they are painted.
    strokes: [Arc<Stroke>; 2],
}

/// While the button is pressed.
struct Grab {
    mouse: Point<Pixels>,
    /// Where the text was then.
    position: Point<Pixels>,
    is_click: bool,
}

/// What is left of it at the end.
pub enum Typed {
    New(Arc<Stroke>),
    Changed(StrokeId, Arc<Stroke>),
    /// Nothing is left of what it said.
    Erased(StrokeId),
    Same,
}

impl Typing {
    /// The button has been pressed at `position`.
    pub fn new(position: Point<Pixels>, pen: &Pen, measure: &impl Measure) -> Self {
        let ink = Tool::Text.ink(pen);
        let grab = Grab {
            mouse: position,
            position,
            is_click: false,
        };
        Self {
            position,
            color: ink.0,
            size: ink.1,
            content: String::new(),
            caret: 0,
            marked: None,
            original: None,
            grab: Some(grab),
            strokes: strokes(position, ink, "", 0, measure),
        }
    }

    /// Goes on with a finished one, if `stroke` is a text. If the button has been
    /// pressed on it, that is where the caret goes; if not, at the end.
    pub fn resume(
        id: StrokeId,
        stroke: &Arc<Stroke>,
        mouse: Option<Point<Pixels>>,
        measure: &impl Measure,
    ) -> Option<Self> {
        let (position, content) = stroke.as_text()?;
        let grab = |mouse| Grab {
            mouse,
            position,
            is_click: true,
        };
        let (ink, end) = ((stroke.color(), stroke.width()), content.len());
        let mut typing = Self {
            position,
            color: ink.0,
            size: ink.1,
            content: content.to_string(),
            caret: end,
            marked: None,
            original: Some((id, stroke.clone())),
            grab: mouse.map(grab),
            strokes: strokes(position, ink, content, end, measure),
        };
        if let Some(mouse) = mouse {
            typing.caret = typing.index_at(mouse, measure);
            typing.arrange(measure);
        }
        Some(typing)
    }

    /// The finished one it comes from, which is not shown meanwhile.
    pub fn id(&self) -> Option<StrokeId> {
        self.original.as_ref().map(|(id, _)| *id)
    }

    pub fn strokes(&self) -> &[Arc<Stroke>; 2] {
        &self.strokes
    }

    /// Brings [`strokes`](Self::strokes) up to date after any change.
    pub fn arrange(&mut self, measure: &impl Measure) {
        let ink = (self.color, self.size);
        self.strokes = strokes(self.position, ink, &self.content, self.caret, measure);
    }

    pub fn finish(self) -> Typed {
        let [text, _] = self.strokes;
        match self.original {
            None if text.is_empty() => Typed::Same,
            None => Typed::New(text),
            Some((id, _)) if text.is_empty() => Typed::Erased(id),
            Some((_, original))
                if original.as_text() == text.as_text()
                    && original.color() == text.color()
                    && original.width() == text.width() =>
            {
                Typed::Same
            }
            Some((id, _)) => Typed::Changed(id, text),
        }
    }

    pub fn content(&self) -> &str {
        &self.content
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    pub fn unmark(&mut self) {
        self.marked = None;
    }

    /// The mouse has moved with the button pressed, so the text does too. Returns
    /// whether there is any difference.
    pub fn drag(&mut self, mouse: Point<Pixels>) -> bool {
        let Some(grab) = &mut self.grab else {
            return false;
        };
        let by = mouse - grab.mouse;
        grab.is_click &= by.x.abs().max(by.y.abs()) < DRAG_THRESHOLD;
        if grab.is_click {
            return false;
        }
        let position = grab.position + by;
        std::mem::replace(&mut self.position, position) != position
    }

    /// The button has been released.
    pub fn release(&mut self) {
        self.grab = None;
    }

    pub fn set_ink(&mut self, setting: PenSetting, pen: &Pen) {
        let (color, size) = Tool::Text.ink(pen);
        match setting {
            PenSetting::Width => self.size = size,
            PenSetting::Opacity => self.color.a = color.a,
            PenSetting::Color => self.color = color.alpha(self.color.a),
        }
    }

    /// Writes `text` instead of what there is in `range` or, without it, instead of
    /// what was being composed, if anything. Returns where it is.
    pub fn insert(&mut self, range: Option<Range<usize>>, text: &str) -> Range<usize> {
        let range = range.or(self.marked.take());
        let Range { start, end } = range.unwrap_or(self.caret..self.caret);
        let end = self.boundary(end);
        let start = self.boundary(start).min(end);
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = text.replace('\t', "    ");
        let text = text.replace(|letter: char| letter.is_control() && letter != '\n', "");
        self.content.replace_range(start..end, &text);
        self.marked = None;
        self.caret = start + text.len();
        start..self.caret
    }

    /// As [`insert`](Self::insert), but it may still be replaced by the input method.
    /// `caret` is relative to the start of `text`.
    pub fn compose(&mut self, range: Option<Range<usize>>, text: &str, caret: Option<usize>) {
        let range = self.insert(range, text);
        if let Some(caret) = caret {
            self.caret = self.boundary(range.start + caret).min(range.end);
        }
        self.marked = (!range.is_empty()).then_some(range);
    }

    pub fn delete(&mut self, forward: bool) {
        let to = match forward {
            true => self.next(),
            false => self.previous(),
        };
        let range = self.caret.min(to)..self.caret.max(to);
        self.insert(Some(range), "");
    }

    pub fn move_caret(&mut self, to: Move) {
        self.marked = None;
        let line = self.line();
        // In characters.
        let column = self.content[line.start..self.caret].chars().count();
        self.caret = match to {
            Move::Left => self.previous(),
            Move::Right => self.next(),
            Move::Home => line.start,
            Move::End => line.end,
            Move::Up if line.start == 0 => 0,
            Move::Up => {
                let before = &self.content[..line.start - 1];
                let start = before.rfind('\n').map_or(0, |index| index + 1);
                start + offset(&before[start..], column)
            }
            Move::Down if line.end == self.content.len() => line.end,
            Move::Down => {
                let start = line.end + 1;
                let after = &self.content[start..];
                let end = after.find('\n').unwrap_or(after.len());
                start + offset(&after[..end], column)
            }
        };
    }

    /// Between which letters `mouse` is, or the closest place.
    fn index_at(&self, mouse: Point<Pixels>, measure: &impl Measure) -> usize {
        let from = mouse - self.position;
        let row = (from.y / line_height(self.size) + 0.5).max(0.) as usize;
        let last = self.content.matches('\n').count();
        let mut lines = self.content.split('\n');
        let before = lines.by_ref().take(row.min(last));
        let start: usize = before.map(|line| line.len() + 1).sum();
        let line = lines.next().unwrap_or_default();
        let ends = line.char_indices().map(|(index, _)| index);
        let ends = ends.chain([line.len()]);
        let distance = |index: &usize| f32::from((measure(line, *index, self.size) - from.x).abs());
        let closest = ends.min_by(|a, b| distance(a).total_cmp(&distance(b)));
        start + closest.unwrap_or_default()
    }

    /// The line of the caret.
    fn line(&self) -> Range<usize> {
        let (before, after) = self.content.split_at(self.caret);
        let start = before.rfind('\n').map_or(0, |index| index + 1);
        let end = after.find('\n').unwrap_or(after.len());
        start..self.caret + end
    }

    fn previous(&self) -> usize {
        let letter = self.content[..self.caret].chars().next_back();
        self.caret - letter.map_or(0, char::len_utf8)
    }

    fn next(&self) -> usize {
        let letter = self.content[self.caret..].chars().next();
        self.caret + letter.map_or(0, char::len_utf8)
    }

    /// `index`, or the closest one before it that can be used.
    fn boundary(&self, index: usize) -> usize {
        let mut index = index.min(self.content.len());
        while !self.content.is_char_boundary(index) {
            index -= 1;
        }
        index
    }
}

/// Where the character number `column` of `line` starts, or its end.
fn offset(line: &str, column: usize) -> usize {
    let mut offsets = line.char_indices().map(|(index, _)| index);
    offsets.nth(column).unwrap_or(line.len())
}

/// How far to the right the byte `index` of `line` is, with letters of `size`.
pub trait Measure: Fn(&str, usize, Pixels) -> Pixels {}
impl<F: Fn(&str, usize, Pixels) -> Pixels> Measure for F {}

/// With the fonts of the system.
pub fn measure(cx: &App) -> impl Measure + use<> {
    let texts = WindowTextSystem::new(cx.text_system().clone());
    move |line: &str, index: usize, size: Pixels| {
        let run = TextRun {
            len: line.len(),
            font: font(FONT),
            color: Default::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = SharedString::from(line.to_string());
        let layout = texts.layout_line(line, size, &[run], None);
        layout.x_for_index(index)
    }
}

/// The text and the caret.
fn strokes(
    position: Point<Pixels>,
    (color, size): (Hsla, Pixels),
    content: &str,
    caret: usize,
    measure: &impl Measure,
) -> [Arc<Stroke>; 2] {
    let widths = content.split('\n');
    let widths = widths.map(|line| measure(line, line.len(), size));
    let width = widths.fold(px(0.), Pixels::max);
    let text = Stroke::text(position, color, size, content.to_string().into(), width);

    let before = &content[..caret];
    let start = before.rfind('\n').map_or(0, |index| index + 1);
    let line = content[start..].split('\n').next().unwrap_or_default();
    let row = before.matches('\n').count();
    let height = line_height(size);
    let x = measure(line, caret - start, size);
    let middle = position + point(x, height * row as f32);
    let half = point(px(0.), height * 0.45);
    let mut caret = Stroke::new(Shape::Line, middle - half, color, CARET_WIDTH);
    caret.drag_to(middle + half, Default::default());
    [text.into(), caret.into()]
}

#[cfg(test)]
mod tests {
    use super::{Measure, Move, Typed, Typing};
    use crate::drawing::history::{History, StrokeId};
    use crate::drawing::pen::{Pen, PenSetting, Rgb};
    use crate::drawing::stroke::{Stroke, line_height};
    use gpui_kit::{Pixels, point, px};
    use std::sync::Arc;

    /// Every byte is as wide as 10 pixels.
    fn measure() -> impl Measure {
        |_: &str, index: usize, _: Pixels| px(10. * index as f32)
    }

    fn typing(text: &str) -> Typing {
        let mut typing = Typing::new(point(px(0.), px(0.)), &Pen::default(), &measure());
        typing.insert(None, text);
        typing
    }

    #[test]
    fn writes_and_deletes_at_the_caret() {
        let mut typing = typing("ñu");
        typing.move_caret(Move::Left);
        typing.insert(None, "and");
        assert_eq!(typing.content(), "ñandu");
        typing.delete(true);
        assert_eq!(typing.content(), "ñand");
        typing.delete(true);
        typing.move_caret(Move::Home);
        typing.delete(false);
        assert_eq!(typing.content(), "ñand", "there is nothing there");
        typing.move_caret(Move::Right);
        typing.delete(false);
        assert_eq!(typing.content(), "and");
    }

    #[test]
    fn the_caret_goes_from_line_to_line() {
        let mut typing = typing("ñandú\nab\r\ncdefg");
        assert_eq!(typing.content(), "ñandú\nab\ncdefg");
        let mut go = |to, expected: &str| {
            typing.move_caret(to);
            assert_eq!(&typing.content()[typing.caret()..], expected, "{to:?}");
        };
        go(Move::Up, "\ncdefg");
        go(Move::Up, "ndú\nab\ncdefg");
        go(Move::Up, "ñandú\nab\ncdefg");
        go(Move::End, "\nab\ncdefg");
        go(Move::Down, "\ncdefg");
        go(Move::Home, "ab\ncdefg");
        go(Move::Down, "cdefg");
        go(Move::Down, "");
        go(Move::Right, "");
    }

    #[test]
    fn what_is_being_composed_is_replaced() {
        let mut typing = typing("a");
        typing.compose(None, "n", Some(1));
        assert_eq!(typing.marked(), Some(1..2));
        typing.compose(None, "ni", Some(2));
        assert_eq!(typing.content(), "ani");
        typing.insert(None, "你");
        assert_eq!((typing.content(), typing.marked()), ("a你", None));
        // Positions that are not valid do no harm.
        typing.insert(Some(2..99), "!");
        assert_eq!(typing.content(), "a!");
    }

    #[test]
    fn nothing_is_left_of_an_empty_text() {
        for (text, is_empty) in [("", true), (" \n ", true), (" a", false)] {
            let mut typing = typing(text);
            typing.arrange(&measure());
            assert!(!typing.strokes()[1].is_empty(), "the caret");
            let is_same = matches!(typing.finish(), Typed::Same);
            assert_eq!(is_same, is_empty, "{text:?}");
        }
    }

    fn finished(text: &str) -> (StrokeId, Arc<Stroke>) {
        let mut typing = typing(text);
        typing.arrange(&measure());
        let mut history = History::default();
        let Typed::New(stroke) = typing.finish() else {
            panic!("it is a new one");
        };
        history.draw(stroke);
        let (id, stroke) = history.objects().next().unwrap();
        (id, stroke.clone())
    }

    /// With the caret where the mouse is.
    fn resume((id, stroke): &(StrokeId, Arc<Stroke>), x: f32, y: f32) -> Typing {
        let mouse = Some(point(px(x), px(y)));
        Typing::resume(*id, stroke, mouse, &measure()).unwrap()
    }

    #[test]
    fn the_caret_goes_where_the_mouse_is() {
        let text = finished("abc\n\ndefgh");
        let line = f32::from(line_height(text.1.width()));
        for (x, row, expected) in [
            (0., 0., 0),
            (14., 0., 1),
            (16., 0.4, 2),
            (90., 0., 3),
            (50., 1., 4),
            (21., 2., 7),
            (900., 9., 10),
            (-50., -9., 0),
        ] {
            let typing = resume(&text, x, row * line);
            assert_eq!(typing.caret(), expected, "{x} in {row}");
        }
    }

    #[test]
    fn a_finished_text_can_be_changed() {
        let text = finished("abc");
        assert!(matches!(resume(&text, 0., 0.).finish(), Typed::Same));

        let mut typing = resume(&text, 30., 0.);
        typing.insert(None, "d");
        typing.arrange(&measure());
        let Typed::Changed(id, changed) = typing.finish() else {
            panic!("it says something else");
        };
        assert_eq!(id, text.0);
        assert_eq!(changed.as_text().unwrap().1.as_ref(), "abcd");

        let mut typing = resume(&text, 0., 0.);
        let blue = Pen {
            rgb: Rgb::BLUE,
            ..Pen::default()
        };
        typing.set_ink(PenSetting::Color, &blue);
        typing.arrange(&measure());
        assert!(matches!(typing.finish(), Typed::Changed(..)));

        let mut typing = resume(&text, 30., 0.);
        (0..3).for_each(|_| typing.delete(false));
        typing.arrange(&measure());
        assert!(matches!(typing.finish(), Typed::Erased(_)));
    }

    #[test]
    fn dragging_moves_it_until_the_button_is_released() {
        let text = finished("abc");
        let mut typing = resume(&text, 10., 0.);
        assert!(!typing.drag(point(px(11.), px(1.))), "it is a click");
        assert!(typing.drag(point(px(30.), px(5.))));
        typing.release();
        assert!(!typing.drag(point(px(90.), px(90.))));
        typing.arrange(&measure());
        let Typed::Changed(_, moved) = typing.finish() else {
            panic!("it is somewhere else");
        };
        assert_eq!(moved.as_text().unwrap().0, point(px(20.), px(5.)));
    }
}
