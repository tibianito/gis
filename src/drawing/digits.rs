//! The digits, traced as any other stroke: neither of the two surfaces needs to
//! know about fonts.

use gpui_kit::{Pixels, Point, point};

use crate::drawing::stroke::Tracer;

enum Step {
    Move(f32, f32),
    Line(f32, f32),
    /// The control and the end.
    Curve(f32, f32, f32, f32),
}

use Step::{Curve, Line, Move};

/// In times the height.
const WIDTH: f32 = 0.6;
const GAP: f32 = 0.28;
const THICKNESS: f32 = 0.15;

/// In boxes of [`WIDTH`] × 1, with the origin at the top left.
const DIGITS: [&[Step]; 10] = [
    &[
        Move(0.3, 0.),
        Curve(0.6, 0., 0.6, 0.5),
        Curve(0.6, 1., 0.3, 1.),
        Curve(0., 1., 0., 0.5),
        Curve(0., 0., 0.3, 0.),
    ],
    &[Move(0.1, 0.2), Line(0.36, 0.), Line(0.36, 1.)],
    &[
        Move(0.02, 0.25),
        Curve(0.02, 0., 0.3, 0.),
        Curve(0.58, 0., 0.58, 0.27),
        Curve(0.58, 0.45, 0.36, 0.65),
        Line(0., 1.),
        Line(0.6, 1.),
    ],
    &[
        Move(0.03, 0.14),
        Curve(0.12, 0., 0.3, 0.),
        Curve(0.56, 0., 0.56, 0.24),
        Curve(0.56, 0.47, 0.26, 0.47),
        Curve(0.6, 0.47, 0.6, 0.73),
        Curve(0.6, 1., 0.29, 1.),
        Curve(0.08, 1., 0., 0.84),
    ],
    &[
        Move(0.44, 1.),
        Line(0.44, 0.),
        Line(0., 0.7),
        Line(0.6, 0.7),
    ],
    &[
        Move(0.54, 0.),
        Line(0.1, 0.),
        Line(0.06, 0.46),
        Curve(0.16, 0.37, 0.3, 0.37),
        Curve(0.6, 0.37, 0.6, 0.68),
        Curve(0.6, 1., 0.28, 1.),
        Curve(0.08, 1., 0., 0.85),
    ],
    &[
        Move(0.46, 0.),
        Curve(0., 0.3, 0., 0.68),
        Curve(0., 1., 0.3, 1.),
        Curve(0.6, 1., 0.6, 0.68),
        Curve(0.6, 0.38, 0.3, 0.38),
        Curve(0., 0.38, 0., 0.68),
    ],
    &[Move(0., 0.), Line(0.6, 0.), Line(0.2, 1.)],
    &[
        Move(0.3, 0.46),
        Curve(0.05, 0.46, 0.05, 0.23),
        Curve(0.05, 0., 0.3, 0.),
        Curve(0.55, 0., 0.55, 0.23),
        Curve(0.55, 0.46, 0.3, 0.46),
        Curve(0., 0.46, 0., 0.73),
        Curve(0., 1., 0.3, 1.),
        Curve(0.6, 1., 0.6, 0.73),
        Curve(0.6, 0.46, 0.3, 0.46),
    ],
    // The 6 upside down.
    &[
        Move(0.14, 1.),
        Curve(0.6, 0.7, 0.6, 0.32),
        Curve(0.6, 0., 0.3, 0.),
        Curve(0., 0., 0., 0.32),
        Curve(0., 0.62, 0.3, 0.62),
        Curve(0.6, 0.62, 0.6, 0.32),
    ],
];

/// A number that fits in a circle.
pub struct Digits {
    digits: Vec<usize>,
    width: f32,
    height: Pixels,
}

impl Digits {
    pub fn new(number: u32, diameter: Pixels) -> Self {
        let digits = number.to_string().into_bytes();
        let digits: Vec<_> = digits
            .iter()
            .map(|digit| usize::from(digit - b'0'))
            .collect();
        let count = digits.len() as f32;
        let width = count * WIDTH + (count - 1.) * GAP;
        // The corners stay inside, also when there are many.
        let height = diameter * (0.72 / width.hypot(1.)).min(0.5);
        Self {
            digits,
            width,
            height,
        }
    }

    /// Of the lines.
    pub fn thickness(&self) -> Pixels {
        self.height * THICKNESS
    }

    pub fn trace(&self, center: Point<Pixels>, tracer: &mut impl Tracer) {
        for (i, digit) in self.digits.iter().enumerate() {
            let left = i as f32 * (WIDTH + GAP) - self.width / 2.;
            let at = |x: f32, y: f32| center + point(left + x, y - 0.5).map(|v| self.height * v);
            for step in DIGITS[*digit] {
                match *step {
                    Move(x, y) => tracer.move_to(at(x, y)),
                    Line(x, y) => tracer.line_to(at(x, y)),
                    Curve(control_x, control_y, x, y) => {
                        tracer.curve_to(at(x, y), at(control_x, control_y));
                    }
                }
            }
        }
    }
}
