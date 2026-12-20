//! The outline of a stroke as a polyline, to tell whether the eraser touches
//! it and how much room it takes.

use gpui_kit::{Bounds, Pixels, Point, point, px};

type Vec2 = (f32, f32);

#[derive(Clone)]
pub struct Outline {
    points: Vec<Vec2>,
    min: Vec2,
    max: Vec2,
}

impl Outline {
    pub fn new(points: impl IntoIterator<Item = Point<Pixels>>) -> Self {
        let points: Vec<_> = points.into_iter().map(to_vec2).collect();
        let (mut min, mut max) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        for &(x, y) in &points {
            min = (min.0.min(x), min.1.min(y));
            max = (max.0.max(x), max.1.max(y));
        }
        Self { points, min, max }
    }

    /// Whether the segment from `from` to `to` comes within `distance` of the
    /// outline.
    pub fn is_near(&self, from: Point<Pixels>, to: Point<Pixels>, distance: f32) -> bool {
        let (a, b) = (to_vec2(from), to_vec2(to));
        // Rules out most strokes without going through their points.
        if a.0.max(b.0) < self.min.0 - distance
            || a.0.min(b.0) > self.max.0 + distance
            || a.1.max(b.1) < self.min.1 - distance
            || a.1.min(b.1) > self.max.1 + distance
        {
            return false;
        }
        match self.points[..] {
            [point] => point_to_segment(point, a, b) <= distance,
            _ => self
                .points
                .windows(2)
                .any(|side| segment_to_segment(side[0], side[1], a, b) <= distance),
        }
    }
}

impl Outline {
    /// What its points cover, without any width.
    pub fn bounds(&self) -> Bounds<Pixels> {
        let corner = |(x, y): Vec2| point(px(x), px(y));
        Bounds::from_corners(corner(self.min), corner(self.max))
    }

    /// Whether `point` is inside, if the outline is closed.
    pub fn contains(&self, point: Point<Pixels>) -> bool {
        let (x, y) = to_vec2(point);
        // How many sides there are to the right.
        let crossed = self.points.windows(2).filter(|side| {
            let (a, b) = (side[0], side[1]);
            (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0)
        });
        crossed.count() % 2 == 1
    }
}

fn to_vec2(point: Point<Pixels>) -> Vec2 {
    (point.x.into(), point.y.into())
}

fn segment_to_segment(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> f32 {
    if cross(a, b, c) * cross(a, b, d) < 0. && cross(c, d, a) * cross(c, d, b) < 0. {
        return 0.;
    }
    // If they do not cross, the closest point is always an end of one of them.
    point_to_segment(a, c, d)
        .min(point_to_segment(b, c, d))
        .min(point_to_segment(c, a, b))
        .min(point_to_segment(d, a, b))
}

fn point_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length_squared = dx * dx + dy * dy;
    let t = if length_squared == 0. {
        0.
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / length_squared).clamp(0., 1.)
    };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

/// Which side of the line `a`-`b` the point `p` is on, given by the sign.
fn cross(a: Vec2, b: Vec2, p: Vec2) -> f32 {
    (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
}
