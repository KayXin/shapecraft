//! What a 3D mouse's HID reports say.
//!
//! The first byte is the report's id. 1 holds X, Y, Z and 2 Rx, Ry, Rz, each three little-endian 16-bit numbers of
//! about −350..350; newer models send all six in report 1. 3 is one bit per button. X points right, Y towards the
//! person and Z down, turns right-handed about them (HID Usage Tables, 4.2 Axis Usages).

use crate::Axes;

/// 3Dconnexion's devices under Logitech's vendor id (from the public USB id list).
pub const LOGITECH_3D: [u16; 11] = [0xc603, 0xc605, 0xc606, 0xc621, 0xc623, 0xc625, 0xc626, 0xc627, 0xc628, 0xc629, 0xc62b];

/// The bigger models, whose first two buttons are Menu and Fit instead of left and right.
const MENU_FIRST: [u16; 6] = [0xc629, 0xc62b, 0xc631, 0xc632, 0xc633, 0xc638];

/// An axis pushed all the way.
const FULL: f64 = 350.0;

/// A puck off its rest reports many times a second; silence this long means it's gone.
pub const HOLD_S: f64 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// The left one: zoom to fit.
    Fit,
    /// The right one: the standard views.
    Views,
    /// Any other, by its number.
    Other(u8),
}

impl Button {
    pub(crate) fn from_index(i: u8, menu_first: bool) -> Self {
        match (i, menu_first) {
            (0, false) | (1, true) => Self::Fit,
            (1, false) | (0, true) => Self::Views,
            _ => Self::Other(i),
        }
    }
}

/// What one report changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Read {
    pub axes: Option<Axes>,
    /// Buttons that went down with it.
    pub pressed: Vec<Button>,
}

/// One device's reports, in the order they come.
#[derive(Clone, Debug, Default)]
pub struct Decoder {
    axes: Axes,
    buttons: u32,
    /// Turns come in reports of their own, so the rest of a long report 1 is padding (Windows pads them all to the longest).
    separate: bool,
    menu_first: bool,
}

/// Three axes at `at`, 1 = all the way.
fn triple(bytes: &[u8], at: usize) -> Option<[f64; 3]> {
    let b = bytes.get(at..at + 6)?;
    let v = |i: usize| (f64::from(i16::from_le_bytes([b[i], b[i + 1]])) / FULL).clamp(-1.0, 1.0);
    Some([v(0), v(2), v(4)])
}

/// Right, towards the person, down → right, up, towards the person.
fn upright([x, y, z]: [f64; 3]) -> [f64; 3] {
    [x, -z, y]
}

impl Decoder {
    pub fn new(product: u16) -> Self {
        Self { menu_first: MENU_FIRST.contains(&product), ..Self::default() }
    }

    /// Reads one report, id first. Ones it doesn't know, and ones too short to be whole, change nothing.
    pub fn read(&mut self, bytes: &[u8]) -> Read {
        let mut out = Read::default();
        if bytes.len() > 64 {
            return out;
        }
        match bytes.first() {
            Some(1) => {
                let Some(slide) = triple(bytes, 1) else { return out };
                self.axes.slide = upright(slide);
                if !self.separate
                    && let Some(turn) = triple(bytes, 7)
                {
                    self.axes.turn = upright(turn);
                }
                out.axes = Some(self.axes);
            }
            Some(2) => {
                let Some(turn) = triple(bytes, 1) else { return out };
                self.separate = true;
                self.axes.turn = upright(turn);
                out.axes = Some(self.axes);
            }
            Some(3) if bytes.len() > 1 => {
                let now = bytes[1..].iter().take(4).enumerate().fold(0u32, |all, (i, b)| all | u32::from(*b) << (8 * i));
                let down = now & !self.buttons;
                self.buttons = now;
                out.pressed = (0u8..32).filter(|i| down >> i & 1 == 1).map(|i| Button::from_index(i, self.menu_first)).collect();
            }
            _ => {}
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axes_report(id: u8, v: &[i16]) -> Vec<u8> {
        std::iter::once(id).chain(v.iter().flat_map(|v| v.to_le_bytes())).collect()
    }

    #[test]
    fn slides_and_turns_in_reports_of_their_own() {
        let mut d = Decoder::new(0xc635);
        // Pushed right, away from the person and lifted, halfway.
        let a = d.read(&axes_report(1, &[175, -175, -175])).axes;
        assert_eq!(a, Some(Axes { slide: [0.5, 0.5, -0.5], turn: [0.0; 3] }));
        // The turn comes on its own, the push standing.
        let a = d.read(&axes_report(2, &[-350, 0, 175])).axes;
        assert_eq!(a, Some(Axes { slide: [0.5, 0.5, -0.5], turn: [-1.0, -0.5, 0.0] }));
        let a = d.read(&axes_report(1, &[0, 0, 0])).axes;
        assert_eq!(a, Some(Axes { slide: [0.0; 3], turn: [-1.0, -0.5, 0.0] }));
        let a = d.read(&axes_report(2, &[0, 0, 0])).axes;
        assert_eq!(a, Some(Axes::default()));
    }

    #[test]
    fn all_six_in_one_report() {
        let mut d = Decoder::new(0xc62e);
        let a = d.read(&axes_report(1, &[350, 175, 0, 0, 175, -350])).axes;
        assert_eq!(a, Some(Axes { slide: [1.0, 0.0, 0.5], turn: [0.0, 1.0, 0.5] }));
        assert_eq!(d.read(&axes_report(1, &[0; 6])).axes, Some(Axes::default()));
    }

    /// Windows hands every report over as long as the device's longest: the zeros after a push aren't a turn let go.
    #[test]
    fn padding_is_not_a_turn() {
        let mut d = Decoder::new(0xc635);
        d.read(&axes_report(2, &[0, 0, 350]));
        let a = d.read(&axes_report(1, &[350, 0, 0, 0, 0, 0])).axes;
        assert_eq!(a, Some(Axes { slide: [1.0, 0.0, 0.0], turn: [0.0, -1.0, 0.0] }));
    }

    #[test]
    fn past_full_is_full() {
        let a = Decoder::default().read(&axes_report(1, &[i16::MAX, i16::MIN, 1400])).axes;
        assert_eq!(a, Some(Axes { slide: [1.0, -1.0, -1.0], turn: [0.0; 3] }));
    }

    #[test]
    fn garbage_changes_nothing() {
        let mut d = Decoder::default();
        let held = d.read(&axes_report(1, &[350, 0, 0])).axes;
        let long = vec![1u8; 65];
        let bad: [&[u8]; 9] = [&[], &[1], &[1, 2, 3, 4, 5, 6], &[2, 0, 0], &[3], &[0; 13], &[0x17, 50, 0], &[255; 64], &long];
        for b in bad {
            assert_eq!(d.read(b), Read::default(), "{b:?}");
        }
        // Between a whole push and a whole pair, the odd bytes aren't an axis.
        let a = d.read(&[1, 0x5e, 1, 0, 0, 0, 0, 9, 9]).axes;
        assert_eq!(a, held);
    }

    /// Every id with every length and a few fills: always finite, never past full, never a panic.
    #[test]
    fn whatever_comes_in_stays_in_range() {
        let mut d = Decoder::default();
        for id in 0..=255u8 {
            for len in 0..=80usize {
                for fill in [0u8, 1, 0x7f, 0x80, 0xff] {
                    let mut b = vec![fill; len];
                    if let Some(first) = b.first_mut() {
                        *first = id;
                    }
                    if let Some(a) = d.read(&b).axes {
                        assert!(a.slide.iter().chain(&a.turn).all(|v| v.abs() <= 1.0));
                    }
                }
            }
        }
    }

    #[test]
    fn buttons_count_when_they_go_down() {
        let mut d = Decoder::new(0xc635);
        assert_eq!(d.read(&[3, 1, 0]).pressed, vec![Button::Fit]);
        assert_eq!(d.read(&[3, 1, 0]).pressed, vec![], "still held");
        assert_eq!(d.read(&[3, 3, 0]).pressed, vec![Button::Views]);
        assert_eq!(d.read(&[3, 0, 0]).pressed, vec![]);
        assert_eq!(d.read(&[3, 3]).pressed, vec![Button::Fit, Button::Views]);
        assert_eq!(d.read(&[3, 0, 0, 0, 0x80, 0xff]).pressed, vec![Button::Other(31)]);
        assert_eq!(d.read(&[3, 0]).axes, None);
    }

    #[test]
    fn the_big_models_have_menu_and_fit_first() {
        let mut d = Decoder::new(0xc62b);
        assert_eq!(d.read(&[3, 1]).pressed, vec![Button::Views]);
        assert_eq!(d.read(&[3, 2]).pressed, vec![Button::Fit]);
        assert_eq!(d.read(&[3, 4]).pressed, vec![Button::Other(2)]);
    }
}
