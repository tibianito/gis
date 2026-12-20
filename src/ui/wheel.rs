//! Turns GPUI's scroll events into notches of the mouse wheel.

use gpui_kit::{Pixels, ScrollDelta, px};

/// How far to scroll on a touchpad for it to count as a notch.
const NOTCH: Pixels = px(40.);

#[derive(Default)]
pub struct Wheel {
    /// What has been scrolled without reaching a whole notch.
    rest: Pixels,
}

impl Wheel {
    /// How many there are in `delta`, away from the user if positive.
    pub fn notches(&mut self, delta: ScrollDelta) -> i32 {
        // With Shift, some systems scroll sideways.
        match delta {
            // How many lines there are in a notch depends on the system
            // settings.
            ScrollDelta::Lines(lines) => {
                let lines = if lines.y == 0. { lines.x } else { lines.y };
                if lines == 0. {
                    0
                } else {
                    lines.signum() as i32
                }
            }
            ScrollDelta::Pixels(pixels) => {
                self.rest += if pixels.y == px(0.) {
                    pixels.x
                } else {
                    pixels.y
                };
                let notches = (self.rest / NOTCH).trunc();
                self.rest -= NOTCH * notches;
                notches as i32
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Wheel;
    use gpui_kit::{ScrollDelta, point, px};

    #[test]
    fn a_wheel_event_is_one_notch() {
        let mut wheel = Wheel::default();
        let mut scroll = |x, y| wheel.notches(ScrollDelta::Lines(point(x, y)));
        assert_eq!(scroll(0., 3.), 1);
        assert_eq!(scroll(0., -3.), -1);
        assert_eq!(scroll(-3., 0.), -1);
        assert_eq!(scroll(0., 0.), 0);
    }

    #[test]
    fn a_touchpad_adds_up_to_a_notch() {
        let mut wheel = Wheel::default();
        let mut scroll = |y| wheel.notches(ScrollDelta::Pixels(point(px(0.), px(y))));
        assert_eq!([scroll(25.), scroll(25.), scroll(25.)], [0, 1, 0]);
        assert_eq!([scroll(-25.), scroll(-100.)], [0, -2]);
    }
}
