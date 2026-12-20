//! What goes around the mouse while the pointer is active, so that others can
//! follow it.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui_kit::{Hsla, Pixels, Point, point, px};
use serde::{Deserialize, Serialize};

use crate::drawing::pen::{Fill, Rgb};
use crate::drawing::stroke::{Shape, Stroke};
use crate::i18n::Texts;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PointerMark {
    #[default]
    None,
    /// A translucent circle.
    Halo,
    Ring,
    /// A dot with a trail.
    Laser,
}

impl PointerMark {
    pub const ALL: [PointerMark; 4] = [
        PointerMark::None,
        PointerMark::Halo,
        PointerMark::Ring,
        PointerMark::Laser,
    ];

    /// Stable identifier, used as the button's `ElementId`.
    pub fn id(self) -> &'static str {
        match self {
            PointerMark::None => "mark-none",
            PointerMark::Halo => "mark-halo",
            PointerMark::Ring => "mark-ring",
            PointerMark::Laser => "mark-laser",
        }
    }

    pub fn label(self, texts: &Texts) -> &'static str {
        match self {
            PointerMark::None => texts.mark_none,
            PointerMark::Halo => texts.mark_halo,
            PointerMark::Ring => texts.mark_ring,
            PointerMark::Laser => texts.mark_laser,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PointerStyle {
    pub mark: PointerMark,
    pub color: Rgb,
    /// The diameter, in pixels. The laser is much smaller than the rest.
    pub size: f32,
    /// Whether it changes while a button is down.
    pub shows_clicks: bool,
}

impl Default for PointerStyle {
    fn default() -> Self {
        Self {
            mark: PointerMark::default(),
            color: Rgb::YELLOW,
            size: 64.,
            shows_clicks: true,
        }
    }
}

impl PointerStyle {
    pub const MIN_SIZE: f32 = 32.;
    pub const MAX_SIZE: f32 = 160.;

    /// The actual diameter.
    pub fn diameter(&self) -> Pixels {
        match self.mark {
            PointerMark::Laser => px(self.size / 4.),
            _ => px(self.size),
        }
    }
}

/// Where the mouse is, and where it has just been.
#[derive(Default)]
pub struct Pointer {
    position: Option<Point<Pixels>>,
    is_pressed: bool,
    /// From oldest to newest.
    trail: VecDeque<(Point<Pixels>, Instant)>,
}

const TRAIL_DURATION: Duration = Duration::from_millis(350);

impl Pointer {
    /// Returns whether there is something new to paint.
    pub fn update(
        &mut self,
        style: &PointerStyle,
        position: Option<Point<Pixels>>,
        is_pressed: bool,
        now: Instant,
    ) -> bool {
        let is_pressed = is_pressed && style.shows_clicks;
        // It gets thinner, and at the end goes away.
        let had_trail = !self.trail.is_empty();
        while let Some((_, since)) = self.trail.front()
            && now.duration_since(*since) > TRAIL_DURATION
        {
            self.trail.pop_front();
        }
        let has_moved = self.position != position;
        if has_moved
            && style.mark == PointerMark::Laser
            && let Some(position) = self.position
        {
            self.trail.push_back((position, now));
        }
        let has_changed = has_moved || self.is_pressed != is_pressed;
        self.position = position;
        self.is_pressed = is_pressed;
        has_changed || had_trail
    }

    /// What to paint, from the bottom up.
    pub fn strokes(&self, style: &PointerStyle, now: Instant) -> Vec<Stroke> {
        let Some(position) = self.position else {
            return Vec::new();
        };
        let color = Hsla::from(style.color);
        let diameter = style.diameter();
        let dot = |diameter, color| Stroke::new(Shape::Freehand, position, color, diameter);
        match style.mark {
            PointerMark::None => Vec::new(),
            PointerMark::Halo if self.is_pressed => vec![dot(diameter * 0.75, color.opacity(0.6))],
            PointerMark::Halo => vec![dot(diameter, color.opacity(0.35))],
            PointerMark::Ring => {
                let (diameter, fill) = match self.is_pressed {
                    true => (diameter * 0.75, Fill::Tinted),
                    false => (diameter, Fill::Empty),
                };
                let width = px(4.);
                let radius = (diameter - width) / 2.;
                let corner = point(radius, radius);
                let ring = Stroke::new(Shape::Ellipse, position - corner, color, width);
                let mut ring = ring.with_fill(fill);
                ring.drag_to(position + corner, Default::default());
                vec![ring]
            }
            PointerMark::Laser => {
                let ends = self.trail.iter().skip(1).map(|(end, _)| *end);
                let ends = ends.chain([position]);
                let trail = self.trail.iter().zip(ends).map(|((start, since), end)| {
                    let age = now.duration_since(*since).as_secs_f32();
                    let left = (1. - age / TRAIL_DURATION.as_secs_f32()).max(0.);
                    let width = (diameter * 0.7 * left).max(px(1.));
                    let mut line = Stroke::new(Shape::Line, *start, color, width);
                    line.drag_to(end, Default::default());
                    line
                });
                let size = if self.is_pressed { 1.6 } else { 1. };
                let glow = dot(diameter * 1.8 * size, color.opacity(0.25));
                trail.chain([glow, dot(diameter * size, color)]).collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Pointer, PointerMark, PointerStyle, TRAIL_DURATION};
    use gpui_kit::{Pixels, Point, point, px};
    use std::time::{Duration, Instant};

    fn style(mark: PointerMark) -> PointerStyle {
        PointerStyle {
            mark,
            ..Default::default()
        }
    }

    fn at(x: f32) -> Option<Point<Pixels>> {
        Some(point(px(x), px(0.)))
    }

    #[test]
    fn only_paints_when_something_changes() {
        let now = Instant::now();
        for mark in [PointerMark::Halo, PointerMark::Ring] {
            let style = style(mark);
            let mut pointer = Pointer::default();
            assert!(pointer.strokes(&style, now).is_empty());
            assert!(pointer.update(&style, at(1.), false, now));
            assert!(!pointer.update(&style, at(1.), false, now));
            assert!(pointer.update(&style, at(2.), false, now));
            assert_eq!(pointer.strokes(&style, now).len(), 1);
            assert!(pointer.update(&style, at(2.), true, now));
            let quiet = PointerStyle {
                shows_clicks: false,
                ..style
            };
            assert!(pointer.update(&quiet, at(2.), true, now), "back to normal");
            assert!(!pointer.update(&quiet, at(2.), false, now));
            assert!(pointer.update(&style, None, false, now));
            assert!(pointer.strokes(&style, now).is_empty());
        }
    }

    #[test]
    fn the_trail_of_the_laser_fades_away() {
        let style = style(PointerMark::Laser);
        let start = Instant::now();
        let mut pointer = Pointer::default();
        for x in 0..10 {
            let now = start + Duration::from_millis(10) * x;
            assert!(pointer.update(&style, at(x as f32 * 20.), false, now));
        }
        let widths = |pointer: &Pointer, now| {
            let strokes = pointer.strokes(&style, now);
            // Without the dot and the light around it.
            let trail = &strokes[..strokes.len() - 2];
            trail.iter().map(|line| line.width()).collect::<Vec<_>>()
        };
        let now = start + Duration::from_millis(90);
        let before = widths(&pointer, now);
        assert_eq!(before.len(), 9);
        assert!(before.is_sorted(), "thinner the older it is");
        let now = now + Duration::from_millis(100);
        assert!(pointer.update(&style, at(180.), false, now));
        assert!(widths(&pointer, now)[8] < before[8]);
        let now = now + TRAIL_DURATION * 2;
        assert!(pointer.update(&style, at(180.), false, now), "to remove it");
        assert!(widths(&pointer, now).is_empty());
        assert!(!pointer.update(&style, at(180.), false, now));
    }
}
