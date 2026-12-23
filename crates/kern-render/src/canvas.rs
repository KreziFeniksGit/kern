//! A supersampled RGB canvas: everything is drawn at `SCALE` times the final
//! size and averaged down once, which is the antialiasing.

use crate::font;

/// Samples per final pixel, along each axis.
pub(crate) const SCALE: usize = 2;

pub(crate) type Color = [u8; 3];

pub(crate) struct Canvas {
    pub width: usize,
    pub height: usize,
    samples: Vec<Color>,
}

impl Canvas {
    /// A white canvas of `width` x `height` final pixels.
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            samples: vec![[255; 3]; width * height * SCALE * SCALE],
        }
    }

    /// Set one sample; coordinates are in samples and may be off the canvas.
    pub fn sample(&mut self, x: i64, y: i64, color: Color) {
        let (w, h) = ((self.width * SCALE) as i64, (self.height * SCALE) as i64);
        if (0..w).contains(&x) && (0..h).contains(&y) {
            self.samples[(y * w + x) as usize] = color;
        }
    }

    /// Fill a rectangle given in final pixels.
    pub fn fill(&mut self, x: usize, y: usize, width: usize, height: usize, color: Color) {
        for sy in y * SCALE..(y + height) * SCALE {
            for sx in x * SCALE..(x + width) * SCALE {
                self.sample(sx as i64, sy as i64, color);
            }
        }
    }

    /// A straight stroke between two points in final pixels.
    pub fn line(&mut self, a: (f64, f64), b: (f64, f64), color: Color) {
        let s = SCALE as f64;
        let length = ((b.0 - a.0).hypot(b.1 - a.1) * s * 2.0).ceil().max(1.0);
        let steps = length as usize;
        for k in 0..=steps {
            let t = k as f64 / length;
            let x = ((a.0 + (b.0 - a.0) * t) * s).round() as i64;
            let y = ((a.1 + (b.1 - a.1) * t) * s).round() as i64;
            for dy in -1..1 {
                for dx in -1..1 {
                    self.sample(x + dx, y + dy, color);
                }
            }
        }
    }

    /// An arrow head with its tip at `tip`, pointing along the unit `dir`.
    pub fn arrow(&mut self, tip: (f64, f64), dir: (f64, f64), color: Color) {
        let (length, half) = (10.0, 3.5);
        for k in 0..=28 {
            let across = (k as f64 / 28.0 * 2.0 - 1.0) * half;
            let base = (
                tip.0 - dir.0 * length - dir.1 * across,
                tip.1 - dir.1 * length + dir.0 * across,
            );
            self.line(tip, base, color);
        }
    }

    /// Text with its top left corner at `(x, y)` in final pixels. With
    /// `upward`, the text runs bottom to top from `(x, y)` as its start.
    pub fn text(&mut self, x: f64, y: f64, text: &str, color: Color, upward: bool) {
        let dot = 2 * SCALE as i64;
        let (ox, oy) = ((x * SCALE as f64) as i64, (y * SCALE as f64) as i64);
        for (index, c) in text.chars().enumerate() {
            for (row, bits) in font::glyph(c).iter().enumerate() {
                for column in 0..5 {
                    if bits & (0x10 >> column) == 0 {
                        continue;
                    }
                    let along = (index as i64 * 6 + column) * dot;
                    let down = row as i64 * dot;
                    for i in 0..dot {
                        for j in 0..dot {
                            if upward {
                                self.sample(ox + down + j, oy - along - i, color);
                            } else {
                                self.sample(ox + along + i, oy + down + j, color);
                            }
                        }
                    }
                }
            }
        }
    }

    /// The averaged image, three bytes a pixel.
    pub fn resolve(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.width * self.height * 3);
        let row = self.width * SCALE;
        for y in 0..self.height {
            for x in 0..self.width {
                let mut sum = [0_u32; 3];
                for j in 0..SCALE {
                    for i in 0..SCALE {
                        let sample = self.samples[(y * SCALE + j) * row + x * SCALE + i];
                        for c in 0..3 {
                            sum[c] += u32::from(sample[c]);
                        }
                    }
                }
                for value in sum {
                    out.push((value / (SCALE * SCALE) as u32) as u8);
                }
            }
        }
        out
    }
}

/// The width of a text in final pixels.
pub(crate) fn text_width(text: &str) -> f64 {
    (text.chars().count() * 12).saturating_sub(2) as f64
}
