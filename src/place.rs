//! Where a window is within a display, so that it can go to the same place on
//! another one, or the next time the app opens.

use gpui_kit::*;
use serde::{Deserialize, Serialize};

/// Which part of the free room there is to its left and above it, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    x: f32,
    y: f32,
}

impl Place {
    /// The one of `window`, which is in `area`.
    pub fn of(window: Bounds<Pixels>, area: Bounds<Pixels>) -> Self {
        let room = room(window.size, area);
        let offset = window.origin - area.origin;
        Self {
            x: offset.x / room.width,
            y: offset.y / room.height,
        }
    }

    /// Where a window of this size goes in `area`. It always ends up inside,
    /// even if it was not.
    pub fn bounds(self, size: Size<Pixels>, area: Bounds<Pixels>) -> Bounds<Pixels> {
        let room = room(size, area);
        let offset = point(
            room.width * self.x.clamp(0., 1.),
            room.height * self.y.clamp(0., 1.),
        );
        Bounds::new(area.origin + offset, size)
    }
}

fn room(window: Size<Pixels>, area: Bounds<Pixels>) -> Size<Pixels> {
    // Never zero, because it is divided by.
    size(
        (area.size.width - window.width).max(px(1.)),
        (area.size.height - window.height).max(px(1.)),
    )
}

#[cfg(test)]
mod tests {
    use super::Place;
    use gpui_kit::{Bounds, Pixels, point, px, size};

    fn area(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    fn go(window: Bounds<Pixels>, from: Bounds<Pixels>, to: Bounds<Pixels>) -> Bounds<Pixels> {
        Place::of(window, from).bounds(window.size, to)
    }

    #[test]
    fn is_the_same_on_another_display() {
        let (left, right) = (area(-1000., 0., 1000., 500.), area(0., 100., 2000., 900.));
        let corner = area(-100., 400., 100., 100.);
        assert_eq!(go(corner, left, right), area(1900., 900., 100., 100.));
        let center = area(-550., 200., 100., 100.);
        assert_eq!(go(center, left, right), area(950., 500., 100., 100.));
        assert_eq!(go(center, left, left), center);
    }

    #[test]
    fn is_never_outside() {
        let display = area(0., 0., 1000., 500.);
        let outside = area(950., -50., 100., 100.);
        assert_eq!(go(outside, display, display), area(900., 0., 100., 100.));
    }
}
