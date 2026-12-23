//! B-spline and NURBS curves and surfaces: evaluation of points and
//! derivatives, which every later phase needs.
//!
//! Ported from OCCT `src/BSplCLib/BSplCLib.cxx` and
//! `src/BSplSLib/BSplSLib.cxx` (tag V7_8_1):
//! - `BSplCLib::Derivative` builds the poles of the derivative curve;
//! - `BSplCLib::Bohm` / `BSplCLib::Eval` evaluate with the knot-insertion idea.
//!
//! Changed for Rust on 2026-12-14: no Handle/Array1, values returned by value,
//! all input checked once in the constructor, and a zero knot difference gives
//! the zero pole (the convention `BSplCLib::Bohm` uses) instead of a division
//! by zero.
//!
//! The rational step is the quotient rule of Piegl and Tiller, The NURBS Book
//! A4.2 / A4.4: differentiate the homogeneous curve `(w*P, w)`, then divide.
//! That is also what `BSplCLib::RationalDerivatives` does.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use crate::error::MathError;
use crate::knots::KnotData;
use crate::project::SampleCache;
use crate::vec::Vec3;

/// OCCT's largest allowed B-spline degree (BSplCLib::MaxDegree).
pub const MAX_DEGREE: usize = 25;

/// The largest derivative order we evaluate (OCCT's order limit is similar;
/// nothing in the recipe needs more).
pub const MAX_ORDER: usize = 25;

/// A clamped or unclamped B-spline curve, optionally rational (NURBS).
#[derive(Debug, Clone, PartialEq)]
pub struct BSplineCurve {
    degree: usize,
    poles: Vec<Vec3>,
    /// One positive weight per pole, or `None` for a plain B-spline.
    weights: Option<Vec<f64>>,
    /// Expanded knots: `poles.len() + degree + 1` values.
    knots: Vec<f64>,
    /// Interior knots where the tangent may jump (repeated at least `degree`
    /// times), in increasing order. Cached once at construction: projection
    /// scans this list on every query, and a traced spline has thousands of
    /// simple knots that never qualify.
    breaks: Vec<f64>,
}

impl BSplineCurve {
    /// Build a curve and check that the poles, weights and knots fit together.
    pub fn new(
        degree: usize,
        poles: Vec<Vec3>,
        weights: Option<Vec<f64>>,
        knots: &KnotData,
    ) -> Result<Self, MathError> {
        if degree == 0 || degree > MAX_DEGREE {
            return Err(MathError::DegreeOutOfRange { degree });
        }
        if poles.len() < degree + 1 {
            return Err(MathError::TooFewPoles {
                degree,
                poles: poles.len(),
            });
        }
        if poles.iter().any(|pole| !pole.is_finite()) {
            return Err(MathError::NotFinite);
        }
        let expanded = knots.expand(degree)?;
        let allowed = expanded.len().saturating_sub(degree + 1);
        if allowed != poles.len() {
            return Err(MathError::PoleCountMismatch {
                expected: allowed,
                got: poles.len(),
            });
        }
        if let Some(weights) = &weights {
            if weights.len() != poles.len() {
                return Err(MathError::WeightCountMismatch {
                    expected: poles.len(),
                    got: weights.len(),
                });
            }
            if weights.iter().any(|weight| !weight.is_finite()) {
                return Err(MathError::NotFinite);
            }
            if let Some(index) = weights.iter().position(|weight| *weight <= 0.0) {
                return Err(MathError::NonPositiveWeight { index });
            }
        }
        let domain_start = expanded[degree];
        let domain_end = expanded[poles.len()];
        if domain_end <= domain_start {
            return Err(MathError::EmptyDomain);
        }
        let mut breaks = Vec::new();
        let mut index = 0;
        while index < expanded.len() {
            let knot = expanded[index];
            let mut end = index + 1;
            while end < expanded.len() && expanded[end] == knot {
                end += 1;
            }
            if knot > domain_start && knot < domain_end && end - index >= degree {
                breaks.push(knot);
            }
            index = end;
        }
        Ok(Self {
            degree,
            poles,
            weights,
            knots: expanded,
            breaks,
        })
    }

    /// Degree of the curve.
    pub fn degree(&self) -> usize {
        self.degree
    }

    /// Number of poles.
    pub fn pole_count(&self) -> usize {
        self.poles.len()
    }

    /// Whether the curve has weights (a NURBS curve).
    pub fn is_rational(&self) -> bool {
        self.weights.is_some()
    }

    /// The parameter range `[first, last]` the curve is defined on.
    pub fn domain(&self) -> (f64, f64) {
        (self.knots[self.degree], self.knots[self.poles.len()])
    }

    /// The expanded knot vector: every distinct value repeated by its
    /// multiplicity, `poles + degree + 1` values in all.
    pub fn expanded_knots(&self) -> &[f64] {
        &self.knots
    }

    /// Interior knots where the tangent may jump, cached at construction.
    pub fn breaks(&self) -> &[f64] {
        &self.breaks
    }

    /// The control points.
    pub fn poles(&self) -> &[Vec3] {
        &self.poles
    }

    /// The weights, or `None` for a plain B-spline.
    pub fn weights(&self) -> Option<&[f64]> {
        self.weights.as_deref()
    }

    /// The point at parameter `t`. `t` outside the domain is moved to the
    /// nearer end, as OCCT does.
    pub fn point(&self, t: f64) -> Result<Vec3, MathError> {
        let mut out = [Vec3::ZERO; 2];
        self.derivatives_short_into(t, 0, &mut out)?;
        Ok(out[0])
    }

    /// Point (index 0), first derivative (index 1), ... up to `order`.
    ///
    /// A parameter outside the domain is moved to the nearer end.
    ///
    /// The value only involves the `degree + 1` poles of the span that holds
    /// `t`, so the work is the same for a curve with four poles and one with
    /// fifteen thousand. Each derivative level differentiates that window into
    /// the next: the poles are read as homogeneous `(w x, w y, w z, w)` points
    /// first, so a rational curve and a plain one take the same path and the
    /// quotient rule runs once at the end.
    pub fn derivatives(&self, t: f64, order: usize) -> Result<Vec<Vec3>, MathError> {
        if order > MAX_ORDER {
            return Err(MathError::OrderTooHigh {
                order,
                max: MAX_ORDER,
            });
        }
        // Point and first derivative are on every intersection and projection
        // step; a fixed window of poles on the stack keeps those calls out of
        // the allocator. Higher orders are rare and keep the general path.
        if order <= 1 {
            return self.derivatives_short(t, order);
        }
        let (first, last) = self.domain();
        let t = t.clamp(first, last);
        let mut degree = self.degree;
        let mut span = find_span(degree, self.poles.len(), &self.knots, t);
        let mut knots: &[f64] = &self.knots;
        let mut poles: Vec<[f64; 4]> = (0..=degree)
            .map(|offset| {
                let index = span - degree + offset;
                let weight = self.weights.as_ref().map_or(1.0, |weights| weights[index]);
                let pole = self.poles[index];
                [pole.x * weight, pole.y * weight, pole.z * weight, weight]
            })
            .collect();
        let mut values: Vec<[f64; 4]> = Vec::with_capacity(order + 1);
        for level in 0..=order {
            if level > 0 {
                if degree == 0 {
                    values.push([0.0; 4]);
                    continue;
                }
                let scale = degree as f64;
                poles = poles
                    .windows(2)
                    .enumerate()
                    .map(|(offset, pair)| {
                        let denominator =
                            knots[span + offset + 1] - knots[span - degree + offset + 1];
                        if denominator != 0.0 {
                            let factor = scale / denominator;
                            [
                                (pair[1][0] - pair[0][0]) * factor,
                                (pair[1][1] - pair[0][1]) * factor,
                                (pair[1][2] - pair[0][2]) * factor,
                                (pair[1][3] - pair[0][3]) * factor,
                            ]
                        } else {
                            [0.0; 4]
                        }
                    })
                    .collect();
                knots = &knots[1..knots.len() - 1];
                degree -= 1;
                span -= 1;
            }
            let basis = basis_funs(degree, knots, span, t);
            let mut value = [0.0; 4];
            for (offset, weight) in basis.iter().enumerate() {
                let pole = poles[offset];
                for (component, &coordinate) in pole.iter().enumerate() {
                    value[component] += weight * coordinate;
                }
            }
            values.push(value);
        }
        let numerators = values
            .iter()
            .map(|value| Vec3::new(value[0], value[1], value[2]))
            .collect::<Vec<_>>();
        let weights = values.iter().map(|value| value[3]).collect::<Vec<_>>();
        rational_quotient(&numerators, &weights, order)
    }

    /// The point, and the first derivative when `order` is 1, without the
    /// heap scratch the general derivative path uses. Same arithmetic and same
    /// order of operations as `derivatives`, which is what keeps the values
    /// bit-for-bit identical.
    fn derivatives_short(&self, t: f64, order: usize) -> Result<Vec<Vec3>, MathError> {
        let mut out = [Vec3::ZERO; 2];
        self.derivatives_short_into(t, order, &mut out)?;
        Ok(out[..=order].to_vec())
    }

    /// The point and, when `order` is 1, the first derivative, written into
    /// `out` without a heap allocation. Same arithmetic and same order of
    /// operations as `derivatives`, so the values are bit-for-bit identical.
    fn derivatives_short_into(
        &self,
        t: f64,
        order: usize,
        out: &mut [Vec3; 2],
    ) -> Result<(), MathError> {
        if self.degree <= 3 {
            return self.derivatives_short_into_bounded::<4>(t, order, out);
        }
        if self.degree <= 7 {
            return self.derivatives_short_into_bounded::<8>(t, order, out);
        }
        self.derivatives_short_into_bounded::<BASIS_WINDOW>(t, order, out)
    }

    fn derivatives_short_into_bounded<const N: usize>(
        &self,
        t: f64,
        order: usize,
        out: &mut [Vec3; 2],
    ) -> Result<(), MathError> {
        debug_assert!(self.degree < N);
        let (first, last) = self.domain();
        let t = t.clamp(first, last);
        let mut degree = self.degree;
        let mut span = find_span(degree, self.poles.len(), &self.knots, t);
        let mut knots: &[f64] = &self.knots;
        let mut basis = [0.0_f64; N];
        let mut poles = [[0.0_f64; 4]; N];
        for (offset, pole) in poles.iter_mut().enumerate().take(degree + 1) {
            let index = span - degree + offset;
            let weight = self.weights.as_ref().map_or(1.0, |weights| weights[index]);
            let source = self.poles[index];
            *pole = [
                source.x * weight,
                source.y * weight,
                source.z * weight,
                weight,
            ];
        }
        basis_funs_bounded::<N>(degree, knots, span, t, &mut basis);
        let value = blend(&poles, &basis, degree);
        let w0 = value[3];
        if w0 <= 0.0 {
            return Err(MathError::DegenerateEvaluation);
        }
        let point = Vec3::new(value[0], value[1], value[2]) / w0;
        out[0] = point;
        if order == 0 {
            return Ok(());
        }
        // A degree-zero curve has no derivative; the general path yields a zero
        // tangent there, and this matches it.
        if degree == 0 {
            out[1] = Vec3::ZERO;
            return Ok(());
        }
        let scale = degree as f64;
        for offset in 0..degree {
            let denominator = knots[span + offset + 1] - knots[span - degree + offset + 1];
            poles[offset] = if denominator != 0.0 {
                let factor = scale / denominator;
                [
                    (poles[offset + 1][0] - poles[offset][0]) * factor,
                    (poles[offset + 1][1] - poles[offset][1]) * factor,
                    (poles[offset + 1][2] - poles[offset][2]) * factor,
                    (poles[offset + 1][3] - poles[offset][3]) * factor,
                ]
            } else {
                [0.0; 4]
            };
        }
        knots = &knots[1..knots.len() - 1];
        degree -= 1;
        span -= 1;
        basis_funs_bounded::<N>(degree, knots, span, t, &mut basis);
        let derivative = blend(&poles, &basis, degree);
        let tangent =
            (Vec3::new(derivative[0], derivative[1], derivative[2]) - point * derivative[3]) / w0;
        out[1] = tangent;
        Ok(())
    }

    /// Point and first derivative at `t`.
    pub fn d1(&self, t: f64) -> Result<(Vec3, Vec3), MathError> {
        let mut out = [Vec3::ZERO; 2];
        self.derivatives_short_into(t, 1, &mut out)?;
        Ok((out[0], out[1]))
    }

    /// A lower bound on the distance from `query` to the piece `[lo, hi]`,
    /// which must stay inside one knot span; see
    /// [`BSplineSurface::distance_bound`].
    pub(crate) fn distance_bound(&self, lo: f64, hi: f64, query: Vec3) -> f64 {
        let active = active_poles(self.degree, self.poles.len(), &self.knots, (lo, hi));
        box_distance_bound(self.poles[active].iter(), query)
    }

    /// Point, first and second derivative at `t`.
    ///
    /// Runs on the stack with the same arithmetic and the same order of
    /// operations as `derivatives(t, 2)`, so the values are bit-for-bit
    /// identical. The Newton polish of a curve-curve intersection calls this
    /// for every seed and step, where the general path's heap scratch
    /// dominated the trace.
    pub fn d2(&self, t: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        if self.degree <= 3 {
            return self.d2_bounded::<4>(t);
        }
        if self.degree <= 7 {
            return self.d2_bounded::<8>(t);
        }
        self.d2_bounded::<BASIS_WINDOW>(t)
    }

    fn d2_bounded<const N: usize>(&self, t: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        debug_assert!(self.degree < N);
        let (first, last) = self.domain();
        let t = t.clamp(first, last);
        let mut degree = self.degree;
        let mut span = find_span(degree, self.poles.len(), &self.knots, t);
        let mut knots: &[f64] = &self.knots;
        let mut poles = [[0.0_f64; 4]; N];
        for (offset, pole) in poles.iter_mut().enumerate().take(degree + 1) {
            let index = span - degree + offset;
            let weight = self.weights.as_ref().map_or(1.0, |weights| weights[index]);
            let source = self.poles[index];
            *pole = [
                source.x * weight,
                source.y * weight,
                source.z * weight,
                weight,
            ];
        }
        let mut basis = [0.0_f64; N];
        let mut values = [[0.0_f64; 4]; 3];
        for (level, value) in values.iter_mut().enumerate() {
            if level > 0 {
                if degree == 0 {
                    *value = [0.0; 4];
                    continue;
                }
                let scale = degree as f64;
                for offset in 0..degree {
                    let denominator = knots[span + offset + 1] - knots[span - degree + offset + 1];
                    poles[offset] = if denominator != 0.0 {
                        let factor = scale / denominator;
                        [
                            (poles[offset + 1][0] - poles[offset][0]) * factor,
                            (poles[offset + 1][1] - poles[offset][1]) * factor,
                            (poles[offset + 1][2] - poles[offset][2]) * factor,
                            (poles[offset + 1][3] - poles[offset][3]) * factor,
                        ]
                    } else {
                        [0.0; 4]
                    };
                }
                knots = &knots[1..knots.len() - 1];
                degree -= 1;
                span -= 1;
            }
            basis_funs_bounded::<N>(degree, knots, span, t, &mut basis);
            for (offset, weight) in basis.iter().enumerate().take(degree + 1) {
                let pole = poles[offset];
                for (component, &coordinate) in pole.iter().enumerate() {
                    value[component] += weight * coordinate;
                }
            }
        }
        let w0 = values[0][3];
        if w0 <= 0.0 {
            return Err(MathError::DegenerateEvaluation);
        }
        let numerator = |value: [f64; 4]| Vec3::new(value[0], value[1], value[2]);
        let point = (numerator(values[0]) - Vec3::ZERO) / w0;
        let mut sum = Vec3::ZERO;
        let factor = 1.0 * values[1][3];
        if factor != 0.0 {
            sum = sum + point * factor;
        }
        let first_derivative = (numerator(values[1]) - sum) / w0;
        let mut sum = Vec3::ZERO;
        let factor = 2.0 * values[1][3];
        if factor != 0.0 {
            sum = sum + first_derivative * factor;
        }
        let factor = 1.0 * values[2][3];
        if factor != 0.0 {
            sum = sum + point * factor;
        }
        let second_derivative = (numerator(values[2]) - sum) / w0;
        Ok((point, first_derivative, second_derivative))
    }

    /// A clamped non-rational B-spline that passes through `points` at
    /// chord-length parameters, with the averaging knot vector of The NURBS
    /// Book 9.2.1.
    ///
    /// An intersection curve that has no exact conic form is carried by one of
    /// these: the more points are given, the closer the curve is to the points
    /// it interpolates.
    pub fn interpolate(points: &[Vec3], degree: usize) -> Result<Self, MathError> {
        if degree == 0 || degree > MAX_DEGREE {
            return Err(MathError::DegreeOutOfRange { degree });
        }
        if points.len() < degree + 1 {
            return Err(MathError::TooFewPoles {
                degree,
                poles: points.len(),
            });
        }
        if points.iter().any(|point| !point.is_finite()) {
            return Err(MathError::NotFinite);
        }
        let count = points.len();
        // Chord-length parameters, normalized to `[0, 1]`.
        let mut parameters = vec![0.0; count];
        let mut total = 0.0;
        for index in 1..count {
            let step = points[index].distance(points[index - 1]);
            if !step.is_finite() || step <= 0.0 {
                return Err(MathError::DegenerateEvaluation);
            }
            total += step;
            parameters[index] = total;
        }
        if !total.is_finite() || total <= 0.0 {
            return Err(MathError::DegenerateEvaluation);
        }
        for value in &mut parameters {
            *value /= total;
        }
        // Interior knots are the averages of `degree` consecutive parameters.
        let interior = count - degree - 1;
        let mut values = Vec::with_capacity(interior + 2);
        let mut mults = Vec::with_capacity(interior + 2);
        values.push(0.0);
        mults.push(degree + 1);
        for start in 1..=interior {
            let sum: f64 = parameters[start..start + degree].iter().sum();
            values.push(sum / degree as f64);
            mults.push(1);
        }
        values.push(1.0);
        mults.push(degree + 1);
        let knot_data = KnotData::new(values, mults);
        let expanded = knot_data.expand(degree)?;
        // Collocation matrix: `N_j(parameters[i])`. Each row has at most
        // `degree + 1` non-zeros, in columns `span - degree..=span`, and
        // partial pivoting only widens the upper band by the lower bandwidth.
        // Store just that band (each row is `2 * band + 1` wide around the
        // diagonal) instead of a dense `count x count` matrix: a traced loop
        // has around a thousand points, and zeroing a million doubles was the
        // largest cost of interpolating it.
        let band = 4 * degree;
        let width = 2 * band + 1;
        let lower = band;
        let mut matrix = vec![vec![0.0_f64; width]; count];
        let mut row_end = vec![0usize; count];
        let mut basis = [0.0_f64; BASIS_WINDOW];
        for (row, &parameter) in parameters.iter().enumerate() {
            let span = find_span(degree, count, &expanded, parameter);
            basis_funs_bounded::<BASIS_WINDOW>(degree, &expanded, span, parameter, &mut basis);
            for (offset, &value) in basis[..=degree].iter().enumerate() {
                let column = span - degree + offset;
                let Some(slot) = band_offset(row, column, width, lower) else {
                    return Err(MathError::SingularMatrix);
                };
                matrix[row][slot] += value;
            }
            row_end[row] = span;
        }
        // Gaussian elimination with partial pivoting, three right-hand sides.
        let mut rhs: Vec<[f64; 3]> = points
            .iter()
            .map(|point| [point.x, point.y, point.z])
            .collect();
        // A row further than `degree` below the pivot column has a zero
        // there, so partial pivoting only looks inside the lower band.
        for column in 0..count {
            let last_row = (column + degree).min(count - 1);
            let mut pivot = column;
            let mut best = band_read(&matrix, width, lower, column, column).abs();
            for row in (column + 1)..=last_row {
                let value = band_read(&matrix, width, lower, row, column).abs();
                if value >= best {
                    best = value;
                    pivot = row;
                }
            }
            if band_read(&matrix, width, lower, pivot, column).abs() <= 1e-14 {
                return Err(MathError::SingularMatrix);
            }
            if pivot != column {
                // Move the stored band of the two rows across the columns
                // either row can hold.
                let first_column = column.saturating_sub(lower);
                let last_column = (pivot + band).min(count - 1);
                for entry in first_column..=last_column {
                    let one = band_offset(column, entry, width, lower);
                    let two = band_offset(pivot, entry, width, lower);
                    match (one, two) {
                        (Some(one), Some(two)) => {
                            let value = matrix[column][one];
                            matrix[column][one] = matrix[pivot][two];
                            matrix[pivot][two] = value;
                        }
                        (Some(one), None) => {
                            let value = matrix[column][one];
                            matrix[column][one] = 0.0;
                            if value != 0.0 {
                                return Err(MathError::SingularMatrix);
                            }
                        }
                        (None, Some(two)) => {
                            let value = matrix[pivot][two];
                            matrix[pivot][two] = 0.0;
                            if value != 0.0 {
                                return Err(MathError::SingularMatrix);
                            }
                        }
                        (None, None) => {}
                    }
                }
                row_end.swap(pivot, column);
                rhs.swap(pivot, column);
            }
            let diagonal = band_read(&matrix, width, lower, column, column);
            let column_end = row_end[column];
            for row in (column + 1)..=last_row {
                let factor = band_read(&matrix, width, lower, row, column) / diagonal;
                if factor == 0.0 {
                    continue;
                }
                let Some(slot) = band_offset(row, column, width, lower) else {
                    return Err(MathError::SingularMatrix);
                };
                matrix[row][slot] = 0.0;
                for entry in (column + 1)..=column_end {
                    let pivot_entry = band_read(&matrix, width, lower, column, entry);
                    let row_entry = band_read(&matrix, width, lower, row, entry);
                    let Some(slot) = band_offset(row, entry, width, lower) else {
                        return Err(MathError::SingularMatrix);
                    };
                    matrix[row][slot] = row_entry - factor * pivot_entry;
                }
                for slot in 0..3 {
                    rhs[row][slot] -= factor * rhs[column][slot];
                }
                if column_end > row_end[row] {
                    row_end[row] = column_end;
                }
            }
        }
        let mut poles = vec![Vec3::ZERO; count];
        for row in (0..count).rev() {
            let mut value = [rhs[row][0], rhs[row][1], rhs[row][2]];
            for (column, pole) in poles
                .iter()
                .enumerate()
                .take(row_end[row] + 1)
                .skip(row + 1)
            {
                let coefficient = band_read(&matrix, width, lower, row, column);
                if coefficient == 0.0 {
                    continue;
                }
                value[0] -= coefficient * pole.x;
                value[1] -= coefficient * pole.y;
                value[2] -= coefficient * pole.z;
            }
            let diagonal = band_read(&matrix, width, lower, row, row);
            poles[row] = Vec3::new(
                value[0] / diagonal,
                value[1] / diagonal,
                value[2] / diagonal,
            );
        }
        Self::new(degree, poles, None, &knot_data)
    }
}

/// A B-spline or NURBS surface patch.
#[derive(Debug, Clone, PartialEq)]
pub struct BSplineSurface {
    degree_u: usize,
    degree_v: usize,
    /// `poles[u][v]`, a rectangular grid.
    poles: Vec<Vec<Vec3>>,
    /// `weights[u][v]`, one positive weight per pole, or `None`.
    weights: Option<Vec<Vec<f64>>>,
    /// Expanded knots in u: `poles_u.len() + degree_u + 1` values.
    knots_u: Vec<f64>,
    /// Expanded knots in v: `poles_v.len() + degree_v + 1` values.
    knots_v: Vec<f64>,
    /// Samples every projection onto this surface needs, made by the first.
    pub(crate) samples: SampleCache,
}

/// Point and first derivatives of a surface at one parameter pair.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceDerivatives {
    /// `S(u, v)`.
    pub point: Vec3,
    /// `dS/du`.
    pub du: Vec3,
    /// `dS/dv`.
    pub dv: Vec3,
    /// `d2S/dudv`.
    pub duv: Vec3,
    /// `d2S/du2`.
    pub duu: Vec3,
    /// `d2S/dv2`.
    pub dvv: Vec3,
}

impl BSplineSurface {
    /// Build a surface and check the grids and knots.
    pub fn new(
        degree_u: usize,
        degree_v: usize,
        poles: Vec<Vec<Vec3>>,
        weights: Option<Vec<Vec<f64>>>,
        knots_u: &KnotData,
        knots_v: &KnotData,
    ) -> Result<Self, MathError> {
        for degree in [degree_u, degree_v] {
            if degree == 0 || degree > MAX_DEGREE {
                return Err(MathError::DegreeOutOfRange { degree });
            }
        }
        let Some(first_row) = poles.first() else {
            return Err(MathError::TooFewPolesInDirection {
                direction: 0,
                degree: degree_u,
                poles: 0,
            });
        };
        let poles_u = poles.len();
        let poles_v = first_row.len();
        if poles_u < degree_u + 1 {
            return Err(MathError::TooFewPolesInDirection {
                direction: 0,
                degree: degree_u,
                poles: poles_u,
            });
        }
        if poles_v < degree_v + 1 {
            return Err(MathError::TooFewPolesInDirection {
                direction: 1,
                degree: degree_v,
                poles: poles_v,
            });
        }
        for (row, poles_row) in poles.iter().enumerate() {
            if poles_row.len() != poles_v {
                return Err(MathError::PoleGridRagged { row });
            }
            if poles_row.iter().any(|pole| !pole.is_finite()) {
                return Err(MathError::NotFinite);
            }
        }
        let expanded_u = knots_u.expand(degree_u)?;
        let expanded_v = knots_v.expand(degree_v)?;
        let allowed_u = expanded_u.len().saturating_sub(degree_u + 1);
        if allowed_u != poles_u {
            return Err(MathError::PoleCountMismatch {
                expected: allowed_u,
                got: poles_u,
            });
        }
        let allowed_v = expanded_v.len().saturating_sub(degree_v + 1);
        if allowed_v != poles_v {
            return Err(MathError::PoleCountMismatch {
                expected: allowed_v,
                got: poles_v,
            });
        }
        if let Some(weights) = &weights {
            if weights.len() != poles_u || weights.iter().any(|row| row.len() != poles_v) {
                return Err(MathError::WeightCountMismatch {
                    expected: poles_u * poles_v,
                    got: weights.iter().map(Vec::len).sum(),
                });
            }
            for (u, row) in weights.iter().enumerate() {
                for (v, &weight) in row.iter().enumerate() {
                    if !weight.is_finite() {
                        return Err(MathError::NotFinite);
                    }
                    if weight <= 0.0 {
                        return Err(MathError::NonPositiveWeight {
                            index: u * poles_v + v,
                        });
                    }
                }
            }
        }
        if expanded_u[poles_u] <= expanded_u[degree_u] {
            return Err(MathError::EmptyDomain);
        }
        if expanded_v[poles_v] <= expanded_v[degree_v] {
            return Err(MathError::EmptyDomain);
        }
        Ok(Self {
            degree_u,
            degree_v,
            poles,
            weights,
            knots_u: expanded_u,
            knots_v: expanded_v,
            samples: SampleCache::default(),
        })
    }

    /// Degrees `(u, v)`.
    pub fn degrees(&self) -> (usize, usize) {
        (self.degree_u, self.degree_v)
    }

    /// Number of poles `(u, v)`.
    pub fn pole_counts(&self) -> (usize, usize) {
        (self.poles.len(), self.poles[0].len())
    }

    /// Whether the surface has weights (a NURBS surface).
    pub fn is_rational(&self) -> bool {
        self.weights.is_some()
    }

    /// The control points `poles[u][v]`.
    pub fn poles(&self) -> &[Vec<Vec3>] {
        &self.poles
    }

    /// The weights `weights[u][v]`, or `None` for a plain B-spline.
    pub fn weights(&self) -> Option<&[Vec<f64>]> {
        self.weights.as_deref()
    }

    /// The parameter range in u.
    pub fn domain_u(&self) -> (f64, f64) {
        (self.knots_u[self.degree_u], self.knots_u[self.poles.len()])
    }

    /// The parameter range in v.
    pub fn domain_v(&self) -> (f64, f64) {
        (
            self.knots_v[self.degree_v],
            self.knots_v[self.poles[0].len()],
        )
    }

    /// The expanded knot vector in u: every distinct value repeated by its
    /// multiplicity, `poles_u + degree_u + 1` values in all.
    pub fn expanded_knots_u(&self) -> &[f64] {
        &self.knots_u
    }

    /// The expanded knot vector in v: every distinct value repeated by its
    /// multiplicity, `poles_v + degree_v + 1` values in all.
    pub fn expanded_knots_v(&self) -> &[f64] {
        &self.knots_v
    }

    /// The point at `(u, v)`, with parameters clamped to the domain.
    ///
    /// Evaluated straight from the local basis functions and poles, with the
    /// same arithmetic as `derivatives`, without building the four derivative
    /// grids. The grid search of a surface projection asks for the point
    /// thousands of times, and allocating six homogeneous surfaces per call
    /// made that search dominate a trimmed B-spline read.
    pub fn point(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        match self.degree_u.max(self.degree_v) {
            0..=3 => self.point_bounded::<4>(u, v),
            4..=7 => self.point_bounded::<8>(u, v),
            // A cut thread is a degree-13 surface along its helix.
            8..=13 => self.point_bounded::<14>(u, v),
            _ => self.point_bounded::<BASIS_WINDOW>(u, v),
        }
    }

    /// [`Self::point`] with room for degrees below `N`: the same arithmetic,
    /// without clearing tables sized for the highest degree at every call.
    fn point_bounded<const N: usize>(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        let (u_first, u_last) = self.domain_u();
        let (v_first, v_last) = self.domain_v();
        let u = u.clamp(u_first, u_last);
        let v = v.clamp(v_first, v_last);
        let span_u = find_span(self.degree_u, self.poles.len(), &self.knots_u, u);
        let span_v = find_span(self.degree_v, self.poles[0].len(), &self.knots_v, v);
        let mut basis_u = [0.0_f64; N];
        let mut basis_v = [0.0_f64; N];
        basis_funs_bounded(self.degree_u, &self.knots_u, span_u, u, &mut basis_u);
        basis_funs_bounded(self.degree_v, &self.knots_v, span_v, v, &mut basis_v);
        let mut value = [0.0_f64; 4];
        let count_u = self.degree_u + 1;
        let count_v = self.degree_v + 1;
        if let Some(weights) = &self.weights {
            for (i, &weight_u) in basis_u.iter().enumerate().take(count_u) {
                let row = span_u - self.degree_u + i;
                for (j, &basis_vj) in basis_v.iter().enumerate().take(count_v) {
                    let column = span_v - self.degree_v + j;
                    let pole = self.poles[row][column];
                    let weight = weights[row][column];
                    let product = weight_u * basis_vj;
                    value[0] += product * (pole.x * weight);
                    value[1] += product * (pole.y * weight);
                    value[2] += product * (pole.z * weight);
                    value[3] += product * weight;
                }
            }
        } else {
            for (i, &weight_u) in basis_u.iter().enumerate().take(count_u) {
                let row = span_u - self.degree_u + i;
                for (j, &basis_vj) in basis_v.iter().enumerate().take(count_v) {
                    let column = span_v - self.degree_v + j;
                    let pole = self.poles[row][column];
                    let product = weight_u * basis_vj;
                    value[0] += product * pole.x;
                    value[1] += product * pole.y;
                    value[2] += product * pole.z;
                    value[3] += product;
                }
            }
        }
        let w = value[3];
        if w <= 0.0 {
            return Err(MathError::DegenerateEvaluation);
        }
        Ok(Vec3::new(value[0], value[1], value[2]) / w)
    }

    /// The points of the surface at the grid of parameters `us` by `vs`.
    ///
    /// Every value is the same number as `self.point(u, v)`: the basis
    /// functions of each parameter are formed once and reused across the
    /// other direction, but each point still blends its own span poles in the
    /// same order.
    pub(crate) fn grid_points(&self, us: &[f64], vs: &[f64]) -> Result<Vec<Vec<Vec3>>, MathError> {
        let (u_first, u_last) = self.domain_u();
        let (v_first, v_last) = self.domain_v();
        let poles_v = self.poles[0].len();
        let mut columns: Vec<(usize, [f64; MAX_DEGREE + 1])> = Vec::with_capacity(vs.len());
        for &v in vs {
            let v = v.clamp(v_first, v_last);
            let span_v = find_span(self.degree_v, poles_v, &self.knots_v, v);
            let mut basis_v = [0.0_f64; MAX_DEGREE + 1];
            basis_funs_array(self.degree_v, &self.knots_v, span_v, v, &mut basis_v);
            columns.push((span_v, basis_v));
        }
        let mut grid = Vec::with_capacity(us.len());
        for &u in us {
            let u = u.clamp(u_first, u_last);
            let span_u = find_span(self.degree_u, self.poles.len(), &self.knots_u, u);
            let mut basis_u = [0.0_f64; MAX_DEGREE + 1];
            basis_funs_array(self.degree_u, &self.knots_u, span_u, u, &mut basis_u);
            let mut row_values = Vec::with_capacity(vs.len());
            for (span_v, basis_v) in &columns {
                let mut value = [0.0_f64; 4];
                for (i, &weight_u) in basis_u.iter().take(self.degree_u + 1).enumerate() {
                    let row = span_u - self.degree_u + i;
                    for (j, &weight_v) in basis_v.iter().take(self.degree_v + 1).enumerate() {
                        let column = *span_v - self.degree_v + j;
                        let pole = self.poles[row][column];
                        let weight = self.weights.as_ref().map_or(1.0, |grid| grid[row][column]);
                        let homogeneous =
                            [pole.x * weight, pole.y * weight, pole.z * weight, weight];
                        let product = weight_u * weight_v;
                        for (component, &coordinate) in homogeneous.iter().enumerate() {
                            value[component] += product * coordinate;
                        }
                    }
                }
                let w = value[3];
                if w <= 0.0 {
                    return Err(MathError::DegenerateEvaluation);
                }
                row_values.push(Vec3::new(value[0], value[1], value[2]) / w);
            }
            grid.push(row_values);
        }
        Ok(grid)
    }

    /// A lower bound on the distance from `query` to the points `S(u, v)` with
    /// `u` and `v` in ranges that each stay inside one knot span.
    ///
    /// Weights are positive, so those points are convex combinations of the
    /// poles whose basis functions are not zero there and lie in their box.
    pub(crate) fn distance_bound(&self, u: (f64, f64), v: (f64, f64), query: Vec3) -> f64 {
        let rows = active_poles(self.degree_u, self.poles.len(), &self.knots_u, u);
        let columns = active_poles(self.degree_v, self.poles[0].len(), &self.knots_v, v);
        box_distance_bound(
            self.poles[rows]
                .iter()
                .flat_map(|row| row[columns.clone()].iter()),
            query,
        )
    }

    /// An upper bound on the speed `|dS/dt|` along a piece of a patch edge
    /// inside one knot span, or infinity where the edge has no poles of its
    /// own (an end that is not clamped).
    ///
    /// With `c` the middle of the active poles, `B = w (S - c)` and `R` the
    /// largest `|S - c|`, the quotient rule gives
    /// `|S'| <= (|B'| + |w'| R) / w`; `B'` and `w'` are combinations of the
    /// differences of neighbouring poles and weights.
    pub(crate) fn edge_speed(&self, along_u: bool, fixed: f64, piece: (f64, f64)) -> f64 {
        let (degree, count, knots) = if along_u {
            (self.degree_u, self.poles.len(), &self.knots_u)
        } else {
            (self.degree_v, self.poles[0].len(), &self.knots_v)
        };
        let across = if along_u {
            active_poles(
                self.degree_v,
                self.poles[0].len(),
                &self.knots_v,
                (fixed, fixed),
            )
        } else {
            active_poles(
                self.degree_u,
                self.poles.len(),
                &self.knots_u,
                (fixed, fixed),
            )
        };
        if across.start() != across.end() {
            return f64::INFINITY;
        }
        let line = *across.start();
        let place = |index: usize| {
            if along_u {
                (index, line)
            } else {
                (line, index)
            }
        };
        let pole = |index: usize| {
            let (row, column) = place(index);
            let weight = self.weights.as_ref().map_or(1.0, |grid| grid[row][column]);
            (self.poles[row][column], weight)
        };
        let active = active_poles(degree, count, knots, piece);
        let mut center = Vec3::ZERO;
        for index in active.clone() {
            center = center + pole(index).0 / (degree + 1) as f64;
        }
        let (mut radius, mut lightest) = (0.0_f64, f64::INFINITY);
        for index in active.clone() {
            let (point, weight) = pole(index);
            radius = radius.max(point.distance(center));
            lightest = lightest.min(weight);
        }
        let (mut fastest, mut weight_rate) = (0.0_f64, 0.0_f64);
        for index in active.skip(1) {
            let ((from, w_from), (to, w_to)) = (pole(index - 1), pole(index));
            let scale = degree as f64 / (knots[index + degree] - knots[index]);
            let step = (to - center) * w_to - (from - center) * w_from;
            fastest = fastest.max(step.norm() * scale);
            weight_rate = weight_rate.max((w_to - w_from).abs() * scale);
        }
        let bound = (fastest + weight_rate * radius) / lightest;
        if bound.is_finite() {
            bound
        } else {
            f64::INFINITY
        }
    }

    /// Point, `dS/du` and `dS/dv` at `(u, v)`, digit for digit the same values
    /// as `derivatives`, without forming the second derivatives.
    pub fn first_derivatives(&self, u: f64, v: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        match self.degree_u.max(self.degree_v) {
            0..=3 => self.first_derivatives_bounded::<4>(u, v),
            4..=7 => self.first_derivatives_bounded::<8>(u, v),
            // A cut thread is a degree-13 surface along its helix.
            8..=13 => self.first_derivatives_bounded::<14>(u, v),
            _ => self.first_derivatives_bounded::<BASIS_WINDOW>(u, v),
        }
    }

    /// [`Self::first_derivatives`] with room for degrees below `N`: the same arithmetic,
    /// without clearing tables sized for the highest degree at every call.
    fn first_derivatives_bounded<const N: usize>(
        &self,
        u: f64,
        v: f64,
    ) -> Result<(Vec3, Vec3, Vec3), MathError> {
        let (u_first, u_last) = self.domain_u();
        let (v_first, v_last) = self.domain_v();
        let u = u.clamp(u_first, u_last);
        let v = v.clamp(v_first, v_last);
        let span_u = find_span(self.degree_u, self.poles.len(), &self.knots_u, u);
        let span_v = find_span(self.degree_v, self.poles[0].len(), &self.knots_v, v);
        let mut basis_u = [[0.0_f64; N]; 3];
        let mut basis_v = [[0.0_f64; N]; 3];
        basis_derivatives_orders(self.degree_u, &self.knots_u, span_u, u, 1, &mut basis_u);
        basis_derivatives_orders(self.degree_v, &self.knots_v, span_v, v, 1, &mut basis_v);
        if self.weights.is_none() {
            let zero = Vec3::ZERO;
            let mut point = zero;
            let mut du = zero;
            let mut dv = zero;
            for i in 0..=self.degree_u {
                let row = span_u - self.degree_u + i;
                let (nu, dnu) = (basis_u[0][i], basis_u[1][i]);
                for j in 0..=self.degree_v {
                    let column = span_v - self.degree_v + j;
                    let (nv, dnv) = (basis_v[0][j], basis_v[1][j]);
                    let pole = self.poles[row][column];
                    point = point + pole * (nu * nv);
                    du = du + pole * (dnu * nv);
                    dv = dv + pole * (nu * dnv);
                }
            }
            return Ok((point, du, dv));
        }
        let Some(weights) = &self.weights else {
            return Err(MathError::DegenerateEvaluation);
        };
        let mut h = [0.0_f64; 4];
        let mut h_u = [0.0_f64; 4];
        let mut h_v = [0.0_f64; 4];
        for i in 0..=self.degree_u {
            let row = span_u - self.degree_u + i;
            let (nu, dnu) = (basis_u[0][i], basis_u[1][i]);
            for j in 0..=self.degree_v {
                let column = span_v - self.degree_v + j;
                let (nv, dnv) = (basis_v[0][j], basis_v[1][j]);
                let weight = weights[row][column];
                let pole = self.poles[row][column];
                let homogeneous = [pole.x * weight, pole.y * weight, pole.z * weight, weight];
                let (a, b, c) = (nu * nv, dnu * nv, nu * dnv);
                for component in 0..4 {
                    h[component] += homogeneous[component] * a;
                    h_u[component] += homogeneous[component] * b;
                    h_v[component] += homogeneous[component] * c;
                }
            }
        }
        let w = h[3];
        if w <= 0.0 {
            return Err(MathError::DegenerateEvaluation);
        }
        let point = Vec3::new(h[0], h[1], h[2]) / w;
        let du = (Vec3::new(h_u[0], h_u[1], h_u[2]) - point * h_u[3]) / w;
        let dv = (Vec3::new(h_v[0], h_v[1], h_v[2]) - point * h_v[3]) / w;
        Ok((point, du, dv))
    }

    /// Point, `dS/du`, `dS/dv` and the second derivatives at `(u, v)`.
    ///
    /// The basis functions and their derivatives are evaluated on the stack
    /// and the rational quotient rule is applied to the accumulated sums in
    /// place. Rebuilding the homogeneous surface and its five derivative
    /// surfaces on every call made the projection and mass passes of a
    /// trimmed NURBS face allocate hundreds of grids per point.
    pub fn derivatives(&self, u: f64, v: f64) -> Result<SurfaceDerivatives, MathError> {
        match self.degree_u.max(self.degree_v) {
            0..=3 => self.derivatives_bounded::<4>(u, v),
            4..=7 => self.derivatives_bounded::<8>(u, v),
            // A cut thread is a degree-13 surface along its helix.
            8..=13 => self.derivatives_bounded::<14>(u, v),
            _ => self.derivatives_bounded::<BASIS_WINDOW>(u, v),
        }
    }

    /// [`Self::derivatives`] with room for degrees below `N`: the same arithmetic,
    /// without clearing tables sized for the highest degree at every call.
    fn derivatives_bounded<const N: usize>(
        &self,
        u: f64,
        v: f64,
    ) -> Result<SurfaceDerivatives, MathError> {
        let (u_first, u_last) = self.domain_u();
        let (v_first, v_last) = self.domain_v();
        let u = u.clamp(u_first, u_last);
        let v = v.clamp(v_first, v_last);
        let span_u = find_span(self.degree_u, self.poles.len(), &self.knots_u, u);
        let span_v = find_span(self.degree_v, self.poles[0].len(), &self.knots_v, v);
        let mut basis_u = [[0.0_f64; N]; 3];
        let mut basis_v = [[0.0_f64; N]; 3];
        basis_derivatives_array(self.degree_u, &self.knots_u, span_u, u, &mut basis_u);
        basis_derivatives_array(self.degree_v, &self.knots_v, span_v, v, &mut basis_v);
        if self.weights.is_none() {
            let zero = Vec3::ZERO;
            let mut point = zero;
            let mut du = zero;
            let mut dv = zero;
            let mut duu = zero;
            let mut duv = zero;
            let mut dvv = zero;
            for i in 0..=self.degree_u {
                let row = span_u - self.degree_u + i;
                let (nu, dnu, d2nu) = (basis_u[0][i], basis_u[1][i], basis_u[2][i]);
                for j in 0..=self.degree_v {
                    let column = span_v - self.degree_v + j;
                    let (nv, dnv, d2nv) = (basis_v[0][j], basis_v[1][j], basis_v[2][j]);
                    let pole = self.poles[row][column];
                    point = point + pole * (nu * nv);
                    du = du + pole * (dnu * nv);
                    dv = dv + pole * (nu * dnv);
                    duu = duu + pole * (d2nu * nv);
                    duv = duv + pole * (dnu * dnv);
                    dvv = dvv + pole * (nu * d2nv);
                }
            }
            return Ok(SurfaceDerivatives {
                point,
                du,
                dv,
                duv,
                duu,
                dvv,
            });
        }
        let Some(weights) = &self.weights else {
            return Err(MathError::DegenerateEvaluation);
        };
        let mut h = [0.0_f64; 4];
        let mut h_u = [0.0_f64; 4];
        let mut h_v = [0.0_f64; 4];
        let mut h_uu = [0.0_f64; 4];
        let mut h_uv = [0.0_f64; 4];
        let mut h_vv = [0.0_f64; 4];
        for i in 0..=self.degree_u {
            let row = span_u - self.degree_u + i;
            let (nu, dnu, d2nu) = (basis_u[0][i], basis_u[1][i], basis_u[2][i]);
            for j in 0..=self.degree_v {
                let column = span_v - self.degree_v + j;
                let (nv, dnv, d2nv) = (basis_v[0][j], basis_v[1][j], basis_v[2][j]);
                let weight = weights[row][column];
                let pole = self.poles[row][column];
                let homogeneous = [pole.x * weight, pole.y * weight, pole.z * weight, weight];
                let a = nu * nv;
                let b = dnu * nv;
                let c = nu * dnv;
                let d = d2nu * nv;
                let e = dnu * dnv;
                let f = nu * d2nv;
                for component in 0..4 {
                    let value = homogeneous[component];
                    h[component] += value * a;
                    h_u[component] += value * b;
                    h_v[component] += value * c;
                    h_uu[component] += value * d;
                    h_uv[component] += value * e;
                    h_vv[component] += value * f;
                }
            }
        }
        let w = h[3];
        if w <= 0.0 {
            return Err(MathError::DegenerateEvaluation);
        }
        let vector = |point: [f64; 4]| Vec3::new(point[0], point[1], point[2]);
        let point = vector(h) / w;
        let du = (vector(h_u) - point * h_u[3]) / w;
        let dv = (vector(h_v) - point * h_v[3]) / w;
        let duv = (vector(h_uv) - du * h_v[3] - dv * h_u[3] - point * h_uv[3]) / w;
        let duu = (vector(h_uu) - du * (2.0 * h_u[3]) - point * h_uu[3]) / w;
        let dvv = (vector(h_vv) - dv * (2.0 * h_v[3]) - point * h_vv[3]) / w;
        Ok(SurfaceDerivatives {
            point,
            du,
            dv,
            duv,
            duu,
            dvv,
        })
    }

    /// Parameter pairs where a world coordinate of the surface is stationary
    /// in both parameters (both first partial derivatives vanish).
    ///
    /// A coordinate extreme of a face lies either on its boundary curves or
    /// at such a point; `kern_topo`'s exact bounds and the mesher's critical
    /// samples both add these points. Each knot span is sampled on its own,
    /// grid local extrema and sign changes of both partial derivatives seed
    /// a Newton polish of the two stationarity equations, and the results
    /// are deduplicated. The returned parameters are clamped to the surface
    /// domain; points on the domain boundary are harmless (they are surface
    /// points) and the caller filters them by its face domain.
    pub fn coordinate_critical_points(&self) -> Result<Vec<(f64, f64)>, MathError> {
        let (u_first, u_last) = self.domain_u();
        let (v_first, v_last) = self.domain_v();
        if !(u_first.is_finite() && u_last.is_finite() && v_first.is_finite() && v_last.is_finite())
            || u_last <= u_first
            || v_last <= v_first
        {
            return Err(MathError::EmptyDomain);
        }
        let distinct_breaks = |knots: &[f64], lo: f64, hi: f64| -> Vec<f64> {
            let mut out = vec![lo];
            for &knot in knots {
                if knot > lo && knot < hi {
                    let last = *out.last().unwrap_or(&lo);
                    if knot - last > 1e-14 * (1.0 + last.abs().max(knot.abs())) {
                        out.push(knot);
                    }
                }
            }
            if hi - *out.last().unwrap_or(&lo)
                > 1e-14 * (1.0 + hi.abs().max(out.last().copied().unwrap_or(lo).abs()))
            {
                out.push(hi);
            } else if let Some(last) = out.last_mut() {
                *last = hi;
            }
            out
        };
        let u_breaks = distinct_breaks(&self.knots_u, u_first, u_last);
        let v_breaks = distinct_breaks(&self.knots_v, v_first, v_last);
        let grid_steps = |degree: usize| -> usize {
            if degree <= 1 {
                1
            } else {
                (2 * degree).clamp(8, 32)
            }
        };
        let steps_u = grid_steps(self.degree_u);
        let steps_v = grid_steps(self.degree_v);

        #[derive(Clone, Copy)]
        struct Sample {
            value: [f64; 3],
            du: [f64; 3],
            dv: [f64; 3],
        }

        let mut seeds: Vec<(usize, f64, f64)> = Vec::new();
        for u_pair in u_breaks.windows(2) {
            let (ua, ub) = (u_pair[0], u_pair[1]);
            if ub <= ua {
                continue;
            }
            for v_pair in v_breaks.windows(2) {
                let (va, vb) = (v_pair[0], v_pair[1]);
                if vb <= va {
                    continue;
                }
                let columns = steps_v + 1;
                let mut samples: Vec<Sample> = Vec::with_capacity((steps_u + 1) * columns);
                for i in 0..=steps_u {
                    let u = ua + (ub - ua) * i as f64 / steps_u as f64;
                    for j in 0..=steps_v {
                        let v = va + (vb - va) * j as f64 / steps_v as f64;
                        let (point, du, dv) = self.first_derivatives(u, v)?;
                        samples.push(Sample {
                            value: [point.x, point.y, point.z],
                            du: [du.x, du.y, du.z],
                            dv: [dv.x, dv.y, dv.z],
                        });
                    }
                }
                let mut value_min = [f64::INFINITY; 3];
                let mut value_max = [f64::NEG_INFINITY; 3];
                let mut du_span = [0.0_f64; 3];
                let mut dv_span = [0.0_f64; 3];
                for sample in &samples {
                    for axis in 0..3 {
                        value_min[axis] = value_min[axis].min(sample.value[axis]);
                        value_max[axis] = value_max[axis].max(sample.value[axis]);
                        du_span[axis] = du_span[axis].max(sample.du[axis].abs());
                        dv_span[axis] = dv_span[axis].max(sample.dv[axis].abs());
                    }
                }
                for i in 0..=steps_u {
                    let u = ua + (ub - ua) * i as f64 / steps_u as f64;
                    for j in 0..=steps_v {
                        let v = va + (vb - va) * j as f64 / steps_v as f64;
                        let center = &samples[i * columns + j];
                        for axis in 0..3 {
                            let value = center.value[axis];
                            let tolerance = 1e-12
                                * (1.0 + value_min[axis].abs().max(value_max[axis].abs()))
                                + 1e-14 * (value_max[axis] - value_min[axis]).abs();
                            let mut is_max = true;
                            let mut is_min = true;
                            let mut strict = false;
                            for di in -1_i64..=1 {
                                let ni = i as i64 + di;
                                if ni < 0 || ni > steps_u as i64 {
                                    continue;
                                }
                                for dj in -1_i64..=1 {
                                    let nj = j as i64 + dj;
                                    if (di == 0 && dj == 0) || nj < 0 || nj > steps_v as i64 {
                                        continue;
                                    }
                                    let other =
                                        samples[ni as usize * columns + nj as usize].value[axis];
                                    if other > value + tolerance {
                                        is_max = false;
                                    }
                                    if other < value - tolerance {
                                        is_min = false;
                                    }
                                    if (other - value).abs() > tolerance {
                                        strict = true;
                                    }
                                }
                            }
                            if strict && (is_max || is_min) {
                                seeds.push((axis, u, v));
                            }
                            let du_eps = 1e-12 * du_span[axis] + 1e-300;
                            let dv_eps = 1e-12 * dv_span[axis] + 1e-300;
                            if center.du[axis].abs() <= du_eps
                                && center.dv[axis].abs() <= dv_eps
                                && (du_span[axis] > 0.0 || dv_span[axis] > 0.0)
                            {
                                seeds.push((axis, u, v));
                            }
                        }
                    }
                }
                for i in 0..steps_u {
                    for j in 0..steps_v {
                        let corners = [
                            samples[i * columns + j],
                            samples[(i + 1) * columns + j],
                            samples[i * columns + j + 1],
                            samples[(i + 1) * columns + j + 1],
                        ];
                        let u = ua + (ub - ua) * (i as f64 + 0.5) / steps_u as f64;
                        let v = va + (vb - va) * (j as f64 + 0.5) / steps_v as f64;
                        for axis in 0..3 {
                            let du_eps = 1e-12 * du_span[axis] + 1e-300;
                            let dv_eps = 1e-12 * dv_span[axis] + 1e-300;
                            let du_pos = corners.iter().any(|s| s.du[axis] > du_eps);
                            let du_neg = corners.iter().any(|s| s.du[axis] < -du_eps);
                            let dv_pos = corners.iter().any(|s| s.dv[axis] > dv_eps);
                            let dv_neg = corners.iter().any(|s| s.dv[axis] < -dv_eps);
                            if du_pos && du_neg && dv_pos && dv_neg {
                                seeds.push((axis, u, v));
                            }
                        }
                    }
                }
            }
        }
        let param_tolerance =
            1e-9 * (1.0 + u_first.abs().max(u_last.abs()) + v_first.abs().max(v_last.abs()));
        seeds.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(a.1.total_cmp(&b.1))
                .then(a.2.total_cmp(&b.2))
        });
        seeds.dedup_by(|a, b| {
            a.0 == b.0
                && (a.1 - b.1).abs() <= param_tolerance
                && (a.2 - b.2).abs() <= param_tolerance
        });
        let mut out: Vec<(f64, f64)> = Vec::with_capacity(seeds.len());
        for (axis, u, v) in seeds {
            let (pu, pv) =
                polish_coordinate_critical(self, axis, u, v, u_first, u_last, v_first, v_last)?;
            if pu.is_finite()
                && pv.is_finite()
                && !out.iter().any(|&(q, r)| {
                    (q - pu).abs() <= param_tolerance && (r - pv).abs() <= param_tolerance
                })
            {
                out.push((pu, pv));
            }
        }
        Ok(out)
    }
}

/// Newton polish of one coordinate's stationarity equations from a seed.
///
/// The Hessian is the scalar coordinate's own second-derivative matrix; a
/// singular Hessian falls back to a scaled gradient step and every step is
/// line-searched on the gradient norm so a seed outside the basin cannot
/// diverge. The parameter stays inside the surface domain.
#[allow(clippy::too_many_arguments)]
fn polish_coordinate_critical(
    surface: &BSplineSurface,
    axis: usize,
    u0: f64,
    v0: f64,
    u_first: f64,
    u_last: f64,
    v_first: f64,
    v_last: f64,
) -> Result<(f64, f64), MathError> {
    let component = |v: Vec3| match axis {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    };
    let mut u = u0.clamp(u_first, u_last);
    let mut v = v0.clamp(v_first, v_last);
    for _ in 0..40 {
        let d = surface.derivatives(u, v)?;
        let g0 = component(d.du);
        let g1 = component(d.dv);
        let grad = g0.hypot(g1);
        if grad == 0.0 {
            break;
        }
        let a = component(d.duu);
        let b = component(d.duv);
        let c = component(d.dvv);
        let determinant = a * c - b * b;
        let scale = a.abs().max(b.abs()).max(c.abs());
        let (step_u, step_v) = if scale > 0.0 && determinant.abs() > 1e-14 * scale * scale {
            (
                (-g0 * c + g1 * b) / determinant,
                (g0 * b - g1 * a) / determinant,
            )
        } else if scale > 0.0 {
            (-g0 / scale, -g1 / scale)
        } else {
            break;
        };
        if !(step_u.is_finite() && step_v.is_finite()) {
            break;
        }
        let mut factor = 1.0_f64;
        let mut moved = false;
        let mut next_u = u;
        let mut next_v = v;
        for _ in 0..40 {
            let cu = (u + factor * step_u).clamp(u_first, u_last);
            let cv = (v + factor * step_v).clamp(v_first, v_last);
            if cu == u && cv == v {
                factor *= 0.5;
                continue;
            }
            let nd = surface.derivatives(cu, cv)?;
            let ng = component(nd.du).hypot(component(nd.dv));
            if ng.is_finite() && ng < grad {
                next_u = cu;
                next_v = cv;
                moved = true;
                break;
            }
            factor *= 0.5;
        }
        if !moved {
            break;
        }
        let movement = (next_u - u).abs() + (next_v - v).abs();
        u = next_u;
        v = next_v;
        if movement <= 1e-14 * (1.0 + u.abs() + v.abs()) {
            break;
        }
    }
    Ok((u, v))
}

/// The slot of `(row, column)` in a band matrix whose rows are `width` wide
/// with the diagonal at `lower`, or `None` when the entry lies outside the
/// stored band (and is therefore zero).
fn band_offset(row: usize, column: usize, width: usize, lower: usize) -> Option<usize> {
    let offset = row as isize - column as isize + lower as isize;
    if offset >= 0 && (offset as usize) < width {
        Some(offset as usize)
    } else {
        None
    }
}

/// Read a band matrix entry, treating entries outside the stored band as zero.
fn band_read(matrix: &[Vec<f64>], width: usize, lower: usize, row: usize, column: usize) -> f64 {
    band_offset(row, column, width, lower).map_or(0.0, |slot| matrix[row][slot])
}

/// The poles that can have a nonzero basis function on `range`, which lies
/// inside one knot span or is a single parameter.
///
/// At an end of a clamped knot vector only the end pole counts, which is what
/// makes the box of a patch edge tight. The one-hot test is exact: with `t`
/// equal to a knot of full multiplicity every other basis function is zero.
fn active_poles(
    degree: usize,
    poles: usize,
    knots: &[f64],
    range: (f64, f64),
) -> std::ops::RangeInclusive<usize> {
    let (lo, hi) = range;
    if lo == hi {
        if lo == knots[0] && lo == knots[degree] {
            return 0..=0;
        }
        if lo == knots[poles] && lo == knots[poles + degree] {
            return poles - 1..=poles - 1;
        }
    }
    let span = find_span(degree, poles, knots, 0.5 * (lo + hi));
    span - degree..=span
}

/// The distance from `query` to the box of `points`, lowered by far more than
/// the rounding of an evaluated point, so that no computed distance to a point
/// inside the box can be below it.
fn box_distance_bound<'a>(points: impl Iterator<Item = &'a Vec3>, query: Vec3) -> f64 {
    let mut low = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut high = low * -1.0;
    for point in points {
        low = Vec3::new(low.x.min(point.x), low.y.min(point.y), low.z.min(point.z));
        high = Vec3::new(
            high.x.max(point.x),
            high.y.max(point.y),
            high.z.max(point.z),
        );
    }
    let gap = |low: f64, high: f64, at: f64| (low - at).max(at - high).max(0.0);
    let distance = Vec3::new(
        gap(low.x, high.x, query.x),
        gap(low.y, high.y, query.y),
        gap(low.z, high.z, query.z),
    )
    .norm();
    let size = low.norm().max(high.norm()).max(query.norm());
    distance - 1e-11 * (1.0 + size)
}

/// The span `i` with `knots[i] <= t < knots[i + 1]`, in `degree..=poles - 1`.
///
/// At the last knot the last span is returned, as in OCCT and The NURBS Book
/// (FindSpan). Using the last span at the end point is what makes the basis
/// one-hot at a clamped end.
fn find_span(degree: usize, poles: usize, knots: &[f64], t: f64) -> usize {
    let last_pole = poles - 1;
    if t >= knots[last_pole + 1] {
        return last_pole;
    }
    let first_span = degree;
    if t <= knots[first_span] {
        return first_span;
    }
    let mut low = first_span;
    let mut high = last_pole + 1;
    let mut middle = (low + high) / 2;
    while t < knots[middle] || t >= knots[middle + 1] {
        if t < knots[middle] {
            high = middle;
        } else {
            low = middle;
        }
        middle = (low + high) / 2;
    }
    middle
}

/// Basis functions `N_i^degree(t)` for the poles of `span`, in `[0..=degree]`.
///
/// The Cox-de Boor recursion from The NURBS Book A2.2, the shape
/// `BSplCLib::Eval` builds on. A zero denominator happens at repeated knots
/// and that term is zero, so it is skipped.
fn basis_funs(degree: usize, knots: &[f64], span: usize, t: f64) -> Vec<f64> {
    let mut n = vec![0.0; degree + 1];
    let mut left = vec![0.0; degree + 1];
    let mut right = vec![0.0; degree + 1];
    n[0] = 1.0;
    for j in 1..=degree {
        left[j] = t - knots[span + 1 - j];
        right[j] = knots[span + j] - t;
        let mut saved = 0.0;
        for r in 0..j {
            let denominator = right[r + 1] + left[j - r];
            let temp = if denominator != 0.0 {
                n[r] / denominator
            } else {
                0.0
            };
            n[r] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        n[j] = saved;
    }
    n
}

/// The homogeneous combination `sum basis[i] * poles[i]`.
fn blend(poles: &[[f64; 4]], basis: &[f64], degree: usize) -> [f64; 4] {
    let mut value = [0.0_f64; 4];
    for offset in 0..=degree {
        let weight = basis[offset];
        for (component, coordinate) in value.iter_mut().enumerate() {
            *coordinate += weight * poles[offset][component];
        }
    }
    value
}

/// `basis_funs` into a fixed window, for the stack path of `derivatives`.
const BASIS_WINDOW: usize = MAX_DEGREE + 1;

fn basis_funs_array(
    degree: usize,
    knots: &[f64],
    span: usize,
    t: f64,
    n: &mut [f64; MAX_DEGREE + 1],
) {
    basis_funs_bounded::<BASIS_WINDOW>(degree, knots, span, t, n);
}

fn basis_funs_bounded<const N: usize>(
    degree: usize,
    knots: &[f64],
    span: usize,
    t: f64,
    n: &mut [f64; N],
) {
    let mut left = [0.0_f64; N];
    let mut right = [0.0_f64; N];
    n[0] = 1.0;
    for j in 1..=degree {
        left[j] = t - knots[span + 1 - j];
        right[j] = knots[span + j] - t;
        let mut saved = 0.0;
        for r in 0..j {
            let denominator = right[r + 1] + left[j - r];
            let temp = if denominator != 0.0 {
                n[r] / denominator
            } else {
                0.0
            };
            n[r] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        n[j] = saved;
    }
}

/// Basis functions and their first two derivatives at `t` in `span`, by the
/// Cox-de Boor recursion (The NURBS Book A2.3). `ders[k][i]` is the `k`-th
/// derivative of the `i`-th basis function of the span; zero when `k` exceeds
/// the degree. The unnormalised derivatives are scaled at the end by
/// `degree * (degree - 1) * ...`.
fn basis_derivatives_array<const N: usize>(
    degree: usize,
    knots: &[f64],
    span: usize,
    t: f64,
    ders: &mut [[f64; N]; 3],
) {
    basis_derivatives_orders(degree, knots, span, t, 2, ders);
}

/// Basis functions and their derivatives up to `max_order` (at most 2) at
/// `t` in `span`, by the same recurrence as `basis_derivatives_array`.
fn basis_derivatives_orders<const N: usize>(
    degree: usize,
    knots: &[f64],
    span: usize,
    t: f64,
    max_order: usize,
    ders: &mut [[f64; N]; 3],
) {
    let mut ndu = [[0.0_f64; N]; N];
    let mut left = [0.0_f64; N];
    let mut right = [0.0_f64; N];
    ndu[0][0] = 1.0;
    for j in 1..=degree {
        left[j] = t - knots[span + 1 - j];
        right[j] = knots[span + j] - t;
        let mut saved = 0.0;
        for r in 0..j {
            ndu[j][r] = right[r + 1] + left[j - r];
            let temp = if ndu[j][r] != 0.0 {
                ndu[r][j - 1] / ndu[j][r]
            } else {
                0.0
            };
            ndu[r][j] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        ndu[j][j] = saved;
    }
    for j in 0..=degree {
        ders[0][j] = ndu[j][degree];
    }
    let orders = max_order.min(degree);
    let mut a = [[0.0_f64; N]; 2];
    for r in 0..=degree {
        let mut s1 = 0usize;
        let mut s2 = 1usize;
        a[0][0] = 1.0;
        for k in 1..=orders {
            let mut d = 0.0;
            let rk = r as isize - k as isize;
            let pk = degree as isize - k as isize;
            if r >= k {
                a[s2][0] = a[s1][0] / ndu[pk as usize + 1][rk as usize];
                d = a[s2][0] * ndu[rk as usize][pk as usize];
            }
            let j1: isize = if rk >= -1 { 1 } else { -rk };
            let j2: isize = if (r as isize - 1) <= pk {
                k as isize - 1
            } else {
                degree as isize - r as isize
            };
            let mut j = j1;
            while j <= j2 {
                a[s2][j as usize] = (a[s1][j as usize] - a[s1][(j - 1) as usize])
                    / ndu[(pk + 1) as usize][(rk + j) as usize];
                d += a[s2][j as usize] * ndu[(rk + j) as usize][pk as usize];
                j += 1;
            }
            if r as isize <= pk {
                a[s2][k] = -a[s1][k - 1] / ndu[(pk + 1) as usize][r];
                d += a[s2][k] * ndu[r][pk as usize];
            }
            ders[k][r] = d;
            std::mem::swap(&mut s1, &mut s2);
        }
    }
    let mut factor = degree as f64;
    for (k, row) in ders.iter_mut().enumerate().take(orders + 1).skip(1) {
        for entry in row.iter_mut().take(degree + 1) {
            *entry *= factor;
        }
        factor *= (degree - k) as f64;
    }
}

/// Derivatives `C^(0)..C^(order)` from the homogeneous ones (NURBS Book A4.2):
/// `C^(k) = (A^(k) - sum_{i=1..k} binom(k,i) w^(i) C^(k-i)) / w`.
fn rational_quotient(
    numerator: &[Vec3],
    weight: &[f64],
    order: usize,
) -> Result<Vec<Vec3>, MathError> {
    let w0 = weight[0];
    if w0 <= 0.0 {
        return Err(MathError::DegenerateEvaluation);
    }
    let mut result = vec![Vec3::ZERO; order + 1];
    for k in 0..=order {
        let mut sum = Vec3::ZERO;
        for i in 1..=k {
            let factor = binomial(k, i) * weight[i];
            if factor != 0.0 {
                sum = sum + result[k - i] * factor;
            }
        }
        result[k] = (numerator[k] - sum) / w0;
    }
    Ok(result)
}

/// Binomial coefficient `n choose k`; exact in f64 for the small orders used.
fn binomial(n: usize, k: usize) -> f64 {
    if k == 0 || k == n {
        return 1.0;
    }
    let k = k.min(n - k);
    let mut value = 1.0;
    for i in 0..k {
        value = value * (n - i) as f64 / (i + 1) as f64;
    }
    value
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::f64::consts::SQRT_2;

    fn close(a: Vec3, b: Vec3, tolerance: f64) -> bool {
        a.distance(b) <= tolerance * (1.0 + b.norm())
    }

    #[test]
    fn a_degree_one_curve_is_a_line() {
        let poles = vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(4.0, 2.0, 0.0)];
        let curve =
            BSplineCurve::new(1, poles, None, &KnotData::new(vec![0.0, 1.0], vec![2, 2])).unwrap();
        let (point, d1, d2) = curve.d2(0.25).unwrap();
        assert!(close(point, Vec3::new(1.0, 0.5, 0.0), 1e-15));
        assert!(close(d1, Vec3::new(4.0, 2.0, 0.0), 1e-15));
        assert_eq!(d2, Vec3::ZERO);
        assert_eq!(curve.domain(), (0.0, 1.0));
    }

    #[test]
    fn a_quadratic_bezier_matches_de_casteljau() {
        let poles = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 2.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
        ];
        let curve =
            BSplineCurve::new(2, poles, None, &KnotData::new(vec![0.0, 1.0], vec![3, 3])).unwrap();
        // B(1/3) = 4/9 P0 + 4/9 P1 + 1/9 P2
        let point = curve.point(1.0 / 3.0).unwrap();
        assert!(close(point, Vec3::new(2.0 / 3.0, 8.0 / 9.0, 0.0), 1e-15));
        // B'(0) = 2(P1 - P0), B'(1) = 2(P2 - P1)
        assert!(close(
            curve.d1(0.0).unwrap().1,
            Vec3::new(2.0, 4.0, 0.0),
            1e-15
        ));
        let end = curve.d1(1.0).unwrap();
        assert!(close(end.0, Vec3::new(2.0, 0.0, 0.0), 1e-15));
        assert!(close(end.1, Vec3::new(2.0, -4.0, 0.0), 1e-15));
    }

    #[test]
    fn an_interpolating_curve_passes_through_its_points() {
        let count = 33;
        let points: Vec<Vec3> = (0..count)
            .map(|index| {
                let angle = std::f64::consts::TAU * index as f64 / (count - 1) as f64;
                Vec3::new(2.0 + 1.5 * angle.cos(), 1.5 * angle.sin(), 0.0)
            })
            .collect();
        let curve = BSplineCurve::interpolate(&points, 3).unwrap();
        let (first, last) = curve.domain();
        for point in &points {
            let closest = (0..=20000)
                .map(|step| {
                    let t = first + (last - first) * step as f64 / 20000.0;
                    curve.point(t).unwrap().distance(*point)
                })
                .fold(f64::INFINITY, f64::min);
            assert!(closest < 1e-9, "a point is {closest} from the curve");
        }
        // Cubic interpolation of a circle with 32 chords to the turn bulges
        // by about `6e-5` on a radius of 1.5 (the error falls with the fourth
        // power of the chord), so the bound allows that with a margin while
        // still catching a spline that misses the circle altogether.
        let mut worst = 0.0_f64;
        for step in 0..=2000 {
            let t = curve.domain().0 + (curve.domain().1 - curve.domain().0) * step as f64 / 2000.0;
            let point = curve.point(t).unwrap();
            worst = worst.max(((point.x - 2.0).powi(2) + point.y.powi(2)).sqrt() - 1.5);
        }
        assert!(worst.abs() < 1e-4, "deviation {worst}");
    }

    #[test]
    fn the_classic_quarter_circle_keeps_radius_one() {
        let poles = vec![
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ];
        let weights = Some(vec![1.0, SQRT_2 / 2.0, 1.0]);
        let curve = BSplineCurve::new(
            2,
            poles,
            weights,
            &KnotData::new(vec![0.0, 1.0], vec![3, 3]),
        )
        .unwrap();
        for step in 0..=10 {
            let t = step as f64 / 10.0;
            let point = curve.point(t).unwrap();
            assert!((point.norm() - 1.0).abs() < 1e-15, "{t}: {point}");
        }
        let middle = curve.point(0.5).unwrap();
        assert!(close(
            middle,
            Vec3::new(SQRT_2 / 2.0, SQRT_2 / 2.0, 0.0),
            1e-15
        ));
        // dP/dt at the start: 2 * (w1/w0) * (P1 - P0) = (0, sqrt(2), 0).
        let tangent = curve.d1(0.0).unwrap().1;
        assert!(close(tangent, Vec3::new(0.0, SQRT_2, 0.0), 1e-15));
    }

    #[test]
    fn derivatives_agree_with_finite_differences() {
        let poles = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 3.0, -1.0),
            Vec3::new(3.0, -1.0, 2.0),
            Vec3::new(5.0, 2.0, 1.0),
            Vec3::new(6.0, 0.0, 0.0),
        ];
        for weights in [None, Some(vec![1.0, 0.7, 1.4, 0.9, 1.2])] {
            let curve = BSplineCurve::new(
                3,
                poles.clone(),
                weights,
                &KnotData::new(vec![0.0, 0.5, 1.0], vec![4, 1, 4]),
            )
            .unwrap();
            let h = 1e-6;
            for step in 1..20 {
                let t = step as f64 / 20.0;
                // The centred difference is only O(h^2) away from a knot: at a
                // knot of a C2 curve the third derivative jumps and the error
                // becomes O(h). Stay clear of the knots as the golden data does.
                if (t - 0.5).abs() < 0.05 {
                    continue;
                }
                let (_, d1, d2) = curve.d2(t).unwrap();
                let numeric_d1 =
                    (curve.point(t + h).unwrap() - curve.point(t - h).unwrap()) / (2.0 * h);
                let numeric_d2 =
                    (curve.d1(t + h).unwrap().1 - curve.d1(t - h).unwrap().1) / (2.0 * h);
                assert!(
                    close(d1, numeric_d1, 1e-7),
                    "d1 at {t}: {d1} vs {numeric_d1}"
                );
                assert!(
                    close(d2, numeric_d2, 1e-6),
                    "d2 at {t}: {d2} vs {numeric_d2}"
                );
            }
        }
    }

    #[test]
    fn a_bilinear_patch_matches_its_corners() {
        let corners = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 4.0, 0.0),
            Vec3::new(3.0, 0.0, 0.0),
            Vec3::new(3.0, 4.0, 0.0),
        ];
        let poles = vec![vec![corners[0], corners[1]], vec![corners[2], corners[3]]];
        let surface = BSplineSurface::new(
            1,
            1,
            poles,
            None,
            &KnotData::new(vec![0.0, 1.0], vec![2, 2]),
            &KnotData::new(vec![0.0, 1.0], vec![2, 2]),
        )
        .unwrap();
        let values = surface.derivatives(0.25, 0.75).unwrap();
        assert!(close(values.point, Vec3::new(0.75, 3.0, 0.0), 1e-15));
        assert!(close(values.du, Vec3::new(3.0, 0.0, 0.0), 1e-15));
        assert!(close(values.dv, Vec3::new(0.0, 4.0, 0.0), 1e-15));
        assert_eq!(values.duv, Vec3::ZERO);
    }

    #[test]
    fn a_rational_patch_pulls_towards_the_heavy_corner() {
        let poles = vec![
            vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0)],
            vec![Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.2, 1.1, 0.5)],
        ];
        let surface = BSplineSurface::new(
            1,
            1,
            poles,
            Some(vec![vec![1.0, 1.0], vec![1.0, 5.0]]),
            &KnotData::new(vec![0.0, 1.0], vec![2, 2]),
            &KnotData::new(vec![0.0, 1.0], vec![2, 2]),
        )
        .unwrap();
        let middle = surface.point(0.5, 0.5).unwrap();
        let plain = Vec3::new(0.55, 0.525, 0.125);
        assert!(
            middle.distance(Vec3::new(1.2, 1.1, 0.5)) < plain.distance(Vec3::new(1.2, 1.1, 0.5)),
            "weighted result {middle} must be pulled towards the heavy pole"
        );
        let numeric_du = {
            let h = 1e-7;
            (surface.point(0.5 + h, 0.5).unwrap() - surface.point(0.5 - h, 0.5).unwrap())
                / (2.0 * h)
        };
        let values = surface.derivatives(0.5, 0.5).unwrap();
        assert!(
            close(values.du, numeric_du, 1e-5),
            "{} vs {numeric_du}",
            values.du
        );
    }

    #[test]
    fn a_surface_derivative_agrees_with_finite_differences() {
        let poles = (0..4)
            .map(|u| {
                (0..4)
                    .map(|v| {
                        let u = u as f64;
                        let v = v as f64;
                        Vec3::new(u, v, (u * v).sin())
                    })
                    .collect()
            })
            .collect();
        let surface = BSplineSurface::new(
            2,
            2,
            poles,
            None,
            &KnotData::new(vec![0.0, 0.4, 1.0], vec![3, 1, 3]),
            &KnotData::new(vec![0.0, 0.6, 1.0], vec![3, 1, 3]),
        )
        .unwrap();
        let h = 1e-6;
        let values = surface.derivatives(0.3, 0.7).unwrap();
        let du = (surface.point(0.3 + h, 0.7).unwrap() - surface.point(0.3 - h, 0.7).unwrap())
            / (2.0 * h);
        let dv = (surface.point(0.3, 0.7 + h).unwrap() - surface.point(0.3, 0.7 - h).unwrap())
            / (2.0 * h);
        let duv = (surface.derivatives(0.3 + h, 0.7).unwrap().dv
            - surface.derivatives(0.3 - h, 0.7).unwrap().dv)
            / (2.0 * h);
        assert!(close(values.du, du, 1e-6), "{} vs {du}", values.du);
        assert!(close(values.dv, dv, 1e-6), "{} vs {dv}", values.dv);
        assert!(close(values.duv, duv, 1e-6), "{} vs {duv}", values.duv);
    }

    #[test]
    fn bad_input_is_refused_not_panicked_on() {
        assert_eq!(
            BSplineCurve::new(
                0,
                vec![Vec3::ZERO],
                None,
                &KnotData::new(vec![0.0, 1.0], vec![1, 1])
            ),
            Err(MathError::DegreeOutOfRange { degree: 0 })
        );
        assert_eq!(
            BSplineCurve::new(
                3,
                vec![Vec3::ZERO; 2],
                None,
                &KnotData::new(vec![0.0, 1.0], vec![4, 4])
            ),
            Err(MathError::TooFewPoles {
                degree: 3,
                poles: 2
            })
        );
        assert_eq!(
            BSplineCurve::new(
                1,
                vec![Vec3::ZERO; 2],
                Some(vec![-1.0, 1.0]),
                &KnotData::new(vec![0.0, 1.0], vec![2, 2])
            ),
            Err(MathError::NonPositiveWeight { index: 0 })
        );
        assert_eq!(
            BSplineCurve::new(
                1,
                vec![Vec3::ZERO; 3],
                None,
                &KnotData::new(vec![0.0, 1.0], vec![2, 2])
            ),
            Err(MathError::PoleCountMismatch {
                expected: 2,
                got: 3
            })
        );
    }

    #[test]
    fn the_short_derivative_path_matches_the_general_one_exactly() {
        let poles = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 2.0, 0.5),
            Vec3::new(3.0, -1.0, 1.0),
            Vec3::new(4.0, 2.5, -0.5),
            Vec3::new(6.0, 0.0, 2.0),
            Vec3::new(7.0, 3.0, 1.5),
        ];
        let weights = Some(vec![1.0, 0.8, 1.2, 0.9, 1.1, 1.0]);
        let knots = KnotData::new(vec![0.0, 0.25, 0.5, 0.75, 1.0], vec![3, 1, 1, 1, 3]);
        for weights in [None, weights] {
            let curve = BSplineCurve::new(2, poles.clone(), weights, &knots).unwrap();
            assert_short_equals_general(&curve, 40);
        }
    }

    /// A dense interpolant of a wiggly point chain, like the curve a boolean
    /// cut traces: one span per point, which is where the fast path matters.
    #[test]
    fn the_short_derivative_path_matches_on_a_dense_interpolant() {
        let points: Vec<Vec3> = (0..1200)
            .map(|i| {
                let angle = i as f64 * std::f64::consts::TAU / 1200.0;
                let wobble = 1.0 + 1e-4 * (i as f64 * 0.7).sin();
                Vec3::new(
                    10.0 * wobble * angle.cos(),
                    10.0 * wobble * angle.sin(),
                    0.05 * (i as f64 * 0.3).cos(),
                )
            })
            .collect();
        let curve = BSplineCurve::interpolate(&points, 3).unwrap();
        assert_short_equals_general(&curve, 400);
    }

    /// The point and first derivative of `curve` at `samples + 1` evenly
    /// spaced parameters, bit for bit against the general derivative path.
    fn assert_short_equals_general(curve: &BSplineCurve, samples: usize) {
        let (first, last) = curve.domain();
        for i in 0..=samples {
            let t = first + (last - first) * i as f64 / samples as f64;
            let short = curve.derivatives(t, 1).unwrap();
            let general = curve.derivatives(t, 2).unwrap();
            for level in 0..2 {
                for (name, a, b) in [
                    ("x", short[level].x, general[level].x),
                    ("y", short[level].y, general[level].y),
                    ("z", short[level].z, general[level].z),
                ] {
                    assert_eq!(
                        a.to_bits(),
                        b.to_bits(),
                        "{name} level {level} differs at t = {t}: {a:?} vs {b:?}"
                    );
                }
            }
            let (point, tangent) = curve.d1(t).unwrap();
            assert_eq!(point.x.to_bits(), short[0].x.to_bits());
            assert_eq!(tangent.z.to_bits(), short[1].z.to_bits());
        }
    }

    #[test]
    fn a_bumped_patch_reports_its_interior_peak() {
        // A quadratic Bezier patch over the unit square, x = u, y = v and
        // z = 16 u (1 - u) v (1 - v), whose only interior peak is at (0.5, 0.5)
        // with height 1.
        let z = [[0.0, 0.0, 0.0], [0.0, 4.0, 0.0], [0.0, 0.0, 0.0]];
        let x = [0.0, 0.5, 1.0];
        let mut poles = Vec::new();
        for row in 0..3 {
            let mut line = Vec::new();
            for column in 0..3 {
                line.push(Vec3::new(x[row], x[column], z[row][column]));
            }
            poles.push(line);
        }
        let knots = KnotData::new(vec![0.0, 1.0], vec![3, 3]);
        let surface = BSplineSurface::new(
            2,
            2,
            poles,
            None,
            &knots,
            &KnotData::new(vec![0.0, 1.0], vec![3, 3]),
        )
        .unwrap();
        let points = surface.coordinate_critical_points().unwrap();
        assert!(
            points
                .iter()
                .any(|&(u, v)| (u - 0.5).abs() < 1e-9 && (v - 0.5).abs() < 1e-9),
            "interior peak missing from {points:?}"
        );
        let top = surface.point(0.5, 0.5).unwrap();
        assert!((top.z - 1.0).abs() < 1e-12, "peak height {}", top.z);
    }
}
