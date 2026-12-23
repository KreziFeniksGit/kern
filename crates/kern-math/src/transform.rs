//! Placements: a rotation and a uniform scale, then a shift.
//!
//! This is the useful part of OCCT's gp_Trsf (a similarity transform):
//! `y = scale * R * x + T`. It keeps exact geometry exact: applying a
//! placement to a plane gives a plane, never a B-spline.

use crate::error::MathError;
use crate::vec::{Mat3, Vec3};

/// A placement `x -> linear * x + translation`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    /// Rotation and uniform scale.
    linear: Mat3,
    /// Shift applied after the linear part.
    translation: Vec3,
}

impl Transform {
    /// Leaves every point where it is.
    pub const IDENTITY: Transform = Transform {
        linear: Mat3::IDENTITY,
        translation: Vec3::ZERO,
    };

    /// Shift by `offset`.
    pub fn translation(offset: Vec3) -> Self {
        Self {
            linear: Mat3::IDENTITY,
            translation: offset,
        }
    }

    /// Turn around `axis` through the origin by `angle_rad` radians.
    pub fn rotation(axis: Vec3, angle_rad: f64) -> Result<Self, MathError> {
        if !axis.is_finite() || !angle_rad.is_finite() {
            return Err(MathError::NotFinite);
        }
        if axis.normalized().is_none() {
            return Err(MathError::ZeroDirection);
        }
        Ok(Self {
            linear: Mat3::rotation(axis, angle_rad),
            translation: Vec3::ZERO,
        })
    }

    /// Turn around the line through `center` along `axis`.
    pub fn rotation_about(axis: Vec3, angle_rad: f64, center: Vec3) -> Result<Self, MathError> {
        let spin = Self::rotation(axis, angle_rad)?;
        let moved_center = spin.apply_vector(center);
        Ok(Self {
            linear: spin.linear,
            translation: center - moved_center,
        })
    }

    /// Scale every distance by `factor` about the origin.
    pub fn uniform_scale(factor: f64) -> Result<Self, MathError> {
        if !factor.is_finite() {
            return Err(MathError::NotFinite);
        }
        if factor == 0.0 {
            return Err(MathError::SingularMatrix);
        }
        let mut linear = Mat3::IDENTITY;
        for row in &mut linear.rows {
            for cell in row {
                *cell *= factor;
            }
        }
        Ok(Self {
            linear,
            translation: Vec3::ZERO,
        })
    }

    /// Reflect across the plane through `origin` with unit normal `normal`.
    ///
    /// This is the one placement whose linear part has a negative
    /// determinant; a B-rep transform must turn the affected chart round when
    /// it is used.
    pub fn reflection(origin: Vec3, normal: Vec3) -> Result<Self, MathError> {
        if !origin.is_finite() || !normal.is_finite() {
            return Err(MathError::NotFinite);
        }
        let normal = normal.normalized().ok_or(MathError::ZeroDirection)?;
        let components = [normal.x, normal.y, normal.z];
        let mut linear = Mat3::IDENTITY;
        for row in 0..3 {
            for column in 0..3 {
                linear.rows[row][column] -= 2.0 * components[row] * components[column];
            }
        }
        let shift = normal * (2.0 * origin.dot(normal));
        Ok(Self {
            linear,
            translation: shift,
        })
    }

    /// Whether this placement turns a shape mirror-image, which reverses the
    /// handedness of every chart.
    pub fn reverses_orientation(&self) -> bool {
        self.linear.determinant() < 0.0
    }

    /// `self` first, then `next`.
    pub fn then(&self, next: &Transform) -> Transform {
        Transform {
            linear: next.linear.multiply(self.linear),
            translation: next.linear.apply(self.translation) + next.translation,
        }
    }

    /// Move a point.
    pub fn apply_point(&self, point: Vec3) -> Vec3 {
        self.linear.apply(point) + self.translation
    }

    /// Move a direction (the shift is not applied).
    pub fn apply_vector(&self, direction: Vec3) -> Vec3 {
        self.linear.apply(direction)
    }

    /// The transform that undoes this one.
    pub fn inverse(&self) -> Result<Transform, MathError> {
        let linear = self.linear.inverse().ok_or(MathError::SingularMatrix)?;
        Ok(Transform {
            linear,
            translation: -linear.apply(self.translation),
        })
    }

    /// Rotation and scale part.
    pub fn linear(&self) -> Mat3 {
        self.linear
    }

    /// Shift part.
    pub fn translation_part(&self) -> Vec3 {
        self.translation
    }

    /// Scale factor (the determinant of the linear part).
    pub fn scale(&self) -> f64 {
        self.linear.determinant().cbrt()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    fn close(a: Vec3, b: Vec3) -> bool {
        a.distance(b) < 1e-12
    }

    #[test]
    fn a_quarter_turn_about_a_point() {
        let turn =
            Transform::rotation_about(Vec3::Z, FRAC_PI_2, Vec3::new(10.0, 0.0, 0.0)).unwrap();
        let turned = turn.apply_point(Vec3::new(11.0, 0.0, 0.0));
        assert!(close(turned, Vec3::new(10.0, 1.0, 0.0)), "{turned}");
        let center = turn.apply_point(Vec3::new(10.0, 0.0, 0.0));
        assert!(close(center, Vec3::new(10.0, 0.0, 0.0)), "{center}");
    }

    #[test]
    fn then_applies_left_to_right() {
        let spin = Transform::rotation(Vec3::Z, FRAC_PI_2).unwrap();
        let shift = Transform::translation(Vec3::new(5.0, 0.0, 0.0));
        let spin_then_shift = spin.then(&shift);
        let point = spin_then_shift.apply_point(Vec3::new(1.0, 0.0, 0.0));
        assert!(close(point, Vec3::new(5.0, 1.0, 0.0)), "{point}");

        let shift_then_spin = shift.then(&spin);
        let point = shift_then_spin.apply_point(Vec3::new(1.0, 0.0, 0.0));
        assert!(close(point, Vec3::new(0.0, 6.0, 0.0)), "{point}");
    }

    #[test]
    fn inverse_undoes_scale_rotation_and_shift() {
        let scale = Transform::uniform_scale(2.5).unwrap();
        let spin = Transform::rotation(Vec3::new(1.0, 1.0, 0.0), 0.9).unwrap();
        let shift = Transform::translation(Vec3::new(-3.0, 4.0, 5.0));
        let placement = shift.then(&spin).then(&scale);
        let back = placement.inverse().unwrap();
        let point = Vec3::new(1.5, -2.0, 0.25);
        assert!(close(back.apply_point(placement.apply_point(point)), point));
    }

    #[test]
    fn a_reflection_mirrors_across_its_plane() {
        let mirror = Transform::reflection(Vec3::new(3.0, 0.0, 0.0), Vec3::X).unwrap();
        assert!(mirror.reverses_orientation());
        assert!(close(
            mirror.apply_point(Vec3::new(5.0, 2.0, -1.0)),
            Vec3::new(1.0, 2.0, -1.0)
        ));
        assert!(close(
            mirror.apply_point(Vec3::new(3.0, 2.0, -1.0)),
            Vec3::new(3.0, 2.0, -1.0)
        ));
        assert!(close(mirror.apply_vector(Vec3::X), -Vec3::X));
        let twice = mirror.then(&mirror);
        let point = Vec3::new(5.0, 2.0, -1.0);
        assert!(close(twice.apply_point(point), point));
        assert!(!twice.reverses_orientation());
    }

    #[test]
    fn a_zero_axis_has_no_rotation() {
        assert_eq!(
            Transform::rotation(Vec3::ZERO, 1.0),
            Err(MathError::ZeroDirection)
        );
    }

    #[test]
    fn a_zero_scale_cannot_be_undone() {
        assert_eq!(
            Transform::uniform_scale(0.0),
            Err(MathError::SingularMatrix)
        );
    }
}
