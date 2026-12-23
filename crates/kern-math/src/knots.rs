//! Knot vectors in the form the recipe carries them: distinct values plus
//! multiplicities (`{"knots": [0.0, 0.5, 1.0], "mults": [3, 1, 3]}` becomes
//! `[0, 0, 0, 0.5, 1, 1, 1]`).
//!
//! OCCT's `TColStd_Array1OfReal` holds the expanded form; this type keeps the
//! compact form and expands it after checking it. Because `mults` repeats a
//! value, the expanded list is never stored in the golden data twice.

use crate::error::MathError;

/// Distinct knot values and how often each one repeats.
#[derive(Debug, Clone, PartialEq)]
pub struct KnotData {
    /// Distinct, strictly increasing knot values.
    pub knots: Vec<f64>,
    /// One multiplicity per knot value, at least 1.
    pub mults: Vec<usize>,
}

impl KnotData {
    /// A knot vector from distinct values and their multiplicities.
    pub fn new(knots: Vec<f64>, mults: Vec<usize>) -> Self {
        Self { knots, mults }
    }

    /// `n_poles + degree + 1`: how many expanded knots a curve with this knot
    /// vector and degree needs.
    pub fn expanded_len(&self) -> usize {
        self.mults.iter().sum()
    }

    /// The expanded knot list, e.g. `[0, 0, 0, 0.5, 1, 1, 1]`.
    ///
    /// Refused: mismatched lengths, non-increasing values, multiplicities
    /// outside `1..=degree + 1`, and NaNs.
    pub fn expand(&self, degree: usize) -> Result<Vec<f64>, MathError> {
        if self.knots.len() != self.mults.len() {
            return Err(MathError::KnotsAndMultiplicitiesDiffer {
                knots: self.knots.len(),
                mults: self.mults.len(),
            });
        }
        let mut expanded = Vec::with_capacity(self.expanded_len());
        let mut previous: Option<f64> = None;
        for (index, (&knot, &multiplicity)) in self.knots.iter().zip(&self.mults).enumerate() {
            if !knot.is_finite() {
                return Err(MathError::KnotsNotIncreasing { index });
            }
            if let Some(previous) = previous {
                if knot <= previous {
                    return Err(MathError::KnotsNotIncreasing { index });
                }
            }
            previous = Some(knot);
            if multiplicity == 0 || multiplicity > degree + 1 {
                return Err(MathError::MultiplicityOutOfRange {
                    index,
                    multiplicity,
                    degree,
                });
            }
            expanded.extend(std::iter::repeat_n(knot, multiplicity));
        }
        Ok(expanded)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn expands_a_clamped_knot_vector() {
        let knots = KnotData::new(vec![0.0, 0.5, 1.0], vec![3, 1, 3]);
        assert_eq!(
            knots.expand(2).unwrap(),
            vec![0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0]
        );
        assert_eq!(knots.expanded_len(), 7);
    }

    #[test]
    fn refuses_knots_that_do_not_increase() {
        let knots = KnotData::new(vec![0.0, 0.5, 0.5], vec![3, 1, 3]);
        assert_eq!(
            knots.expand(2),
            Err(MathError::KnotsNotIncreasing { index: 2 })
        );
    }

    #[test]
    fn refuses_a_multiplicity_above_degree_plus_one() {
        let knots = KnotData::new(vec![0.0, 1.0], vec![4, 3]);
        assert_eq!(
            knots.expand(2),
            Err(MathError::MultiplicityOutOfRange {
                index: 0,
                multiplicity: 4,
                degree: 2
            })
        );
    }

    #[test]
    fn refuses_mismatched_lengths() {
        let knots = KnotData::new(vec![0.0, 1.0], vec![3]);
        assert!(matches!(
            knots.expand(2),
            Err(MathError::KnotsAndMultiplicitiesDiffer { .. })
        ));
    }
}
