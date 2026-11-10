// SPDX-License-Identifier: GPL-3.0-or-later
//! The color picker's arithmetic: a pixel from a screen copy, the magnified
//! patch around it, and the color written as HEX, RGB or HSL.

/// Pixels either side of the one under the pointer in the magnifier.
pub const LOUPE_RADIUS: usize = 5;
/// Colors kept in the history.
pub const HISTORY: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Format {
    #[default]
    Hex,
    Rgb,
    Hsl,
}

impl Format {
    pub fn from_index(index: u8) -> Self {
        match index {
            1 => Format::Rgb,
            2 => Format::Hsl,
            _ => Format::Hex,
        }
    }

    pub fn index(self) -> u8 {
        self as u8
    }

    pub fn next(self) -> Self {
        Format::from_index((self.index() + 1) % 3)
    }
}

impl Rgb {
    pub fn hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn rgb(self) -> String {
        format!("rgb({}, {}, {})", self.r, self.g, self.b)
    }

    /// Hue in degrees, saturation and lightness in percent, rounded.
    pub fn hsl_parts(self) -> (u32, u32, u32) {
        let (r, g, b) = (
            f64::from(self.r) / 255.0,
            f64::from(self.g) / 255.0,
            f64::from(self.b) / 255.0,
        );
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let l = (max + min) / 2.0;
        let d = max - min;
        if d == 0.0 {
            return (0, 0, (l * 100.0).round() as u32);
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs());
        let h = if max == r {
            60.0 * ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / d + 2.0)
        } else {
            60.0 * ((r - g) / d + 4.0)
        };
        (
            (h.round() as u32) % 360,
            (s * 100.0).round() as u32,
            (l * 100.0).round() as u32,
        )
    }

    pub fn hsl(self) -> String {
        let (h, s, l) = self.hsl_parts();
        format!("hsl({h}, {s}%, {l}%)")
    }

    pub fn text(self, format: Format) -> String {
        match format {
            Format::Hex => self.hex(),
            Format::Rgb => self.rgb(),
            Format::Hsl => self.hsl(),
        }
    }

    /// "#3A7BD5" back to a color, for the history.
    pub fn parse_hex(text: &str) -> Option<Self> {
        let digits = text.trim().strip_prefix('#')?;
        if digits.len() != 6 || !digits.is_ascii() {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
        Some(Rgb {
            r: byte(0)?,
            g: byte(2)?,
            b: byte(4)?,
        })
    }

    /// Dark text reads on it (for labels drawn on the swatch).
    pub fn is_light(self) -> bool {
        let luma =
            0.299 * f64::from(self.r) + 0.587 * f64::from(self.g) + 0.114 * f64::from(self.b);
        luma > 150.0
    }
}

/// A copy of the screen: top-down rows of BGRA pixels.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub bgra: Vec<u8>,
}

impl Frame {
    /// The pixel at (x, y), clamped to the frame.
    pub fn at(&self, x: i64, y: i64) -> Rgb {
        if self.width == 0 || self.height == 0 {
            return Rgb::default();
        }
        let x = x.clamp(0, self.width as i64 - 1) as usize;
        let y = y.clamp(0, self.height as i64 - 1) as usize;
        let i = (y * self.width + x) * 4;
        match self.bgra.get(i..i + 3) {
            Some([b, g, r]) => Rgb {
                r: *r,
                g: *g,
                b: *b,
            },
            _ => Rgb::default(),
        }
    }

    /// The square of pixels around (x, y), row by row, for the magnifier;
    /// past an edge the edge repeats.
    pub fn loupe(&self, x: i64, y: i64) -> Vec<Rgb> {
        let r = LOUPE_RADIUS as i64;
        (-r..=r)
            .flat_map(|dy| (-r..=r).map(move |dx| (dx, dy)))
            .map(|(dx, dy)| self.at(x + dx, y + dy))
            .collect()
    }
}

/// The history with `hex` first, without repeats, at most [`HISTORY`].
pub fn remember(history: &[String], hex: &str) -> Vec<String> {
    let mut list = vec![hex.to_string()];
    list.extend(
        history
            .iter()
            .filter(|h| !h.eq_ignore_ascii_case(hex))
            .cloned(),
    );
    list.truncate(HISTORY);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_write_three_ways() {
        let blue = Rgb {
            r: 0x3A,
            g: 0x7B,
            b: 0xD5,
        };
        assert_eq!(blue.hex(), "#3A7BD5");
        assert_eq!(blue.rgb(), "rgb(58, 123, 213)");
        assert_eq!(blue.hsl(), "hsl(215, 65%, 53%)");
        assert_eq!(Rgb { r: 255, g: 0, b: 0 }.hsl(), "hsl(0, 100%, 50%)");
        assert_eq!(
            Rgb {
                r: 128,
                g: 128,
                b: 128
            }
            .hsl(),
            "hsl(0, 0%, 50%)"
        );
        assert_eq!(Rgb::parse_hex("#3a7bd5"), Some(blue));
        assert_eq!(Rgb::parse_hex("3A7BD5"), None);
        assert_eq!(Format::Hsl.next(), Format::Hex);
        assert!(
            Rgb {
                r: 250,
                g: 250,
                b: 240
            }
            .is_light()
                && !blue.is_light()
        );
    }

    #[test]
    fn the_loupe_reads_around_the_pointer() {
        // 3x2: red green blue / white black gray.
        let px = |r: u8, g: u8, b: u8| [b, g, r, 255];
        let bgra = [
            px(255, 0, 0),
            px(0, 255, 0),
            px(0, 0, 255),
            px(255, 255, 255),
            px(0, 0, 0),
            px(128, 128, 128),
        ]
        .concat();
        let frame = Frame {
            width: 3,
            height: 2,
            bgra,
        };
        assert_eq!(frame.at(1, 0), Rgb { r: 0, g: 255, b: 0 });
        assert_eq!(
            frame.at(-5, 9),
            Rgb {
                r: 255,
                g: 255,
                b: 255
            },
            "clamped"
        );
        let loupe = frame.loupe(2, 1);
        let side = 2 * LOUPE_RADIUS + 1;
        assert_eq!(loupe.len(), side * side);
        assert_eq!(
            loupe[side * LOUPE_RADIUS + LOUPE_RADIUS],
            Rgb {
                r: 128,
                g: 128,
                b: 128
            }
        );
        assert_eq!(Frame::default().at(0, 0), Rgb::default());
    }

    #[test]
    fn history_keeps_the_newest_once() {
        let old: Vec<String> = (0..HISTORY).map(|i| format!("#00000{}", i % 10)).collect();
        let list = remember(&old, "#000003");
        assert_eq!(list[0], "#000003");
        assert_eq!(list.iter().filter(|h| *h == "#000003").count(), 1);
        assert_eq!(list.len(), HISTORY);
    }
}
