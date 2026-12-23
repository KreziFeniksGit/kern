//! Points, directions and 3x3 matrices.
//!
//! A point and a direction are the same type here. OCCT separates them
//! (gp_Pnt, gp_Vec, gp_Dir for a guaranteed unit vector); one type with
//! documented meaning per argument is simpler in Rust, and `normalized`
//! returns `None` for the zero vector instead of a fake direction.

use std::fmt;
use std::ops::{Add, Div, Mul, Neg, Sub};

use crate::CONFUSION;

/// A point or direction `(x, y, z)` with double precision.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    /// x component.
    pub x: f64,
    /// y component.
    pub y: f64,
    /// z component.
    pub z: f64,
}

impl Vec3 {
    /// The point `(0, 0, 0)`.
    pub const ZERO: Vec3 = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    /// The direction `(1, 0, 0)`.
    pub const X: Vec3 = Vec3 {
        x: 1.0,
        y: 0.0,
        z: 0.0,
    };

    /// The direction `(0, 1, 0)`.
    pub const Y: Vec3 = Vec3 {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    };

    /// The direction `(0, 0, 1)`.
    pub const Z: Vec3 = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    };

    /// Make a vector from its components.
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// Dot product.
    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    /// Cross product.
    pub fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    /// Euclidean length.
    pub fn norm(self) -> f64 {
        self.dot(self).sqrt()
    }

    /// Squared length (cheaper than `norm` when only comparing).
    pub fn norm2(self) -> f64 {
        self.dot(self)
    }

    /// Distance between two points.
    pub fn distance(self, other: Self) -> f64 {
        (self - other).norm()
    }

    /// Unit vector in the same direction, or `None` when the vector is shorter
    /// than `Confusion` (1e-7) and therefore has no usable direction.
    pub fn normalized(self) -> Option<Self> {
        let length = self.norm();
        if length <= CONFUSION {
            None
        } else {
            Some(self / length)
        }
    }

    /// Compare with `Confusion`: OCCT treats points closer than 1e-7 as one.
    pub fn same_point(self, other: Self) -> bool {
        self.distance(other) <= CONFUSION
    }

    /// A vector of this direction and the given length, or `None` for a zero
    /// direction.
    pub fn scaled_to(self, length: f64) -> Option<Self> {
        self.normalized().map(|unit| unit * length)
    }

    /// Whether every component is finite (no NaN, no infinity).
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }
}

impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}

impl Mul<f64> for Vec3 {
    type Output = Self;
    fn mul(self, factor: f64) -> Self {
        Self::new(self.x * factor, self.y * factor, self.z * factor)
    }
}

impl Div<f64> for Vec3 {
    type Output = Self;
    fn div(self, divisor: f64) -> Self {
        Self::new(self.x / divisor, self.y / divisor, self.z / divisor)
    }
}

impl fmt::Display for Vec3 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({}, {}, {})", self.x, self.y, self.z)
    }
}

/// A 3x3 matrix, row by row. Used for rotations and placements.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat3 {
    /// `rows[r][c]` is row r, column c.
    pub rows: [[f64; 3]; 3],
}

impl Mat3 {
    /// The identity matrix.
    pub const IDENTITY: Mat3 = Mat3 {
        rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    };

    /// Matrix that turns `axis` by `angle` radians (right-hand rule).
    ///
    /// `axis` must be a usable direction; use `Vec3::normalized` first and
    /// report its `None` as a zero axis error.
    pub fn rotation(axis: Vec3, angle: f64) -> Self {
        let n = axis.normalized().unwrap_or(Vec3::Z);
        let (sin, cos) = angle.sin_cos();
        // A right angle is exact geometry, not a number a few ulps from zero:
        // snapping the sine and cosine of exact quarter turns keeps every
        // matrix entry of a coordinate-axis quarter turn exactly 0 or +-1.
        // Without this a 90 degree rotation of a box leaves ~1e-17 tilt in
        // its faces, and booleans of two boxes sharing a face see slivers of
        // zero length where the faces almost coincide.
        let snap = |value: f64| {
            if value.abs() < 1e-14 {
                0.0
            } else if (value.abs() - 1.0).abs() < 1e-14 {
                value.signum()
            } else {
                value
            }
        };
        let sin = snap(sin);
        let cos = snap(cos);
        let one = 1.0 - cos;
        let (x, y, z) = (n.x, n.y, n.z);
        Self {
            rows: [
                [
                    cos + x * x * one,
                    x * y * one - z * sin,
                    x * z * one + y * sin,
                ],
                [
                    y * x * one + z * sin,
                    cos + y * y * one,
                    y * z * one - x * sin,
                ],
                [
                    z * x * one - y * sin,
                    z * y * one + x * sin,
                    cos + z * z * one,
                ],
            ],
        }
    }

    /// Matrix times column vector.
    pub fn apply(self, v: Vec3) -> Vec3 {
        let [r0, r1, r2] = self.rows;
        Vec3::new(
            r0[0] * v.x + r0[1] * v.y + r0[2] * v.z,
            r1[0] * v.x + r1[1] * v.y + r1[2] * v.z,
            r2[0] * v.x + r2[1] * v.y + r2[2] * v.z,
        )
    }

    /// `self * other` (apply `other` first).
    pub fn multiply(self, other: Self) -> Self {
        let mut rows = [[0.0; 3]; 3];
        for (r, row) in rows.iter_mut().enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                *cell = (0..3).map(|k| self.rows[r][k] * other.rows[k][c]).sum();
            }
        }
        Self { rows }
    }

    /// Transpose.
    pub fn transposed(self) -> Self {
        let mut rows = [[0.0; 3]; 3];
        for (r, row) in rows.iter_mut().enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                *cell = self.rows[c][r];
            }
        }
        Self { rows }
    }

    /// Determinant.
    pub fn determinant(self) -> f64 {
        let [a, b, c] = self.rows;
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
    }

    /// Inverse, or `None` for a singular matrix.
    pub fn inverse(self) -> Option<Self> {
        let det = self.determinant();
        if det.abs() <= CONFUSION * CONFUSION {
            return None;
        }
        let inv = 1.0 / det;
        let [a, b, c] = self.rows;
        Some(Self {
            rows: [
                [
                    (b[1] * c[2] - b[2] * c[1]) * inv,
                    (a[2] * c[1] - a[1] * c[2]) * inv,
                    (a[1] * b[2] - a[2] * b[1]) * inv,
                ],
                [
                    (b[2] * c[0] - b[0] * c[2]) * inv,
                    (a[0] * c[2] - a[2] * c[0]) * inv,
                    (a[2] * b[0] - a[0] * b[2]) * inv,
                ],
                [
                    (b[0] * c[1] - b[1] * c[0]) * inv,
                    (a[1] * c[0] - a[0] * c[1]) * inv,
                    (a[0] * b[1] - a[1] * b[0]) * inv,
                ],
            ],
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    #[test]
    fn dot_and_cross_follow_the_textbook() {
        let x = Vec3::new(1.0, 0.0, 0.0);
        let y = Vec3::new(0.0, 1.0, 0.0);
        assert_eq!(x.dot(y), 0.0);
        assert_eq!(x.cross(y), Vec3::Z);
        assert_eq!(y.cross(x), -Vec3::Z);
        assert_eq!(Vec3::new(3.0, 4.0, 0.0).norm(), 5.0);
    }

    #[test]
    fn the_zero_vector_has_no_direction() {
        assert!(Vec3::ZERO.normalized().is_none());
        assert_eq!(
            Vec3::new(0.0, -2.0, 0.0).normalized(),
            Some(Vec3::new(0.0, -1.0, 0.0))
        );
    }

    #[test]
    fn a_quarter_turn_maps_x_to_y() {
        let m = Mat3::rotation(Vec3::Z, FRAC_PI_2);
        let turned = m.apply(Vec3::new(1.0, 0.0, 0.0));
        assert!((turned.x).abs() < 1e-15, "{turned}");
        assert!((turned.y - 1.0).abs() < 1e-15, "{turned}");
        assert!((turned.z).abs() < 1e-15, "{turned}");
    }

    #[test]
    fn rotation_inverse_is_the_transpose() {
        let m = Mat3::rotation(Vec3::new(1.0, 2.0, 3.0), 0.7);
        let back = m.inverse().unwrap().multiply(m);
        for (r, row) in back.rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                let want = if r == c { 1.0 } else { 0.0 };
                assert!((cell - want).abs() < 1e-14, "inverse*matrix = {back:?}");
            }
        }
    }

    #[test]
    fn a_singular_matrix_has_no_inverse() {
        let flat = Mat3 {
            rows: [[1.0, 2.0, 3.0], [2.0, 4.0, 6.0], [1.0, 1.0, 1.0]],
        };
        assert!(flat.inverse().is_none());
    }
}
