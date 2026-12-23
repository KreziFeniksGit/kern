//! What can go wrong in the math layer, in plain words.
//!
//! These errors are about the input data (knots, poles, weights, parameters).
//! Higher layers turn them into the recipe errors the judge expects; the math
//! layer never panics and never invents a result.

/// A problem with the mathematical input.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MathError {
    /// A number is NaN or infinite.
    NotFinite,
    /// An axis or direction was the zero vector, so it has no direction.
    ZeroDirection,
    /// A matrix cannot be inverted (determinant is zero).
    SingularMatrix,
    /// A B-spline degree must be between 1 and 25 (OCCT's limit).
    DegreeOutOfRange {
        /// The degree that was asked for.
        degree: usize,
    },
    /// A curve of this degree needs more poles.
    TooFewPoles {
        /// The degree asked for.
        degree: usize,
        /// The number of poles given.
        poles: usize,
    },
    /// `knots` and `mults` must have the same length: one multiplicity per knot.
    KnotsAndMultiplicitiesDiffer {
        /// Number of knot values.
        knots: usize,
        /// Number of multiplicities.
        mults: usize,
    },
    /// Knot values must be finite and strictly increasing.
    KnotsNotIncreasing {
        /// Position of the knot that breaks the order.
        index: usize,
    },
    /// A knot value may repeat at most `degree + 1` times.
    MultiplicityOutOfRange {
        /// Position of the knot value.
        index: usize,
        /// Multiplicity asked for.
        multiplicity: usize,
        /// Degree of the curve or surface direction.
        degree: usize,
    },
    /// The number of poles does not fit the degree and the knots.
    PoleCountMismatch {
        /// Poles the knots and degree allow.
        expected: usize,
        /// Poles given.
        got: usize,
    },
    /// The weights grid does not have the same shape as the poles.
    WeightCountMismatch {
        /// Weights the poles allow.
        expected: usize,
        /// Weights given.
        got: usize,
    },
    /// NURBS weights must be positive (a zero or negative weight has no meaning).
    NonPositiveWeight {
        /// Position of the weight.
        index: usize,
    },
    /// The first and last knot coincide, so there is no curve or surface to evaluate.
    EmptyDomain,
    /// A surface's poles must form a rectangular grid.
    PoleGridRagged {
        /// Row that has a different length.
        row: usize,
    },
    /// A surface with this degree needs more poles in one direction.
    TooFewPolesInDirection {
        /// Direction: 0 for u, 1 for v.
        direction: usize,
        /// The degree asked for.
        degree: usize,
        /// The number of poles given.
        poles: usize,
    },
    /// The weighted basis sum is zero at this parameter, so the rational
    /// quotient has no value (only possible with unusable weights).
    DegenerateEvaluation,
    /// Too many derivatives were asked for.
    OrderTooHigh {
        /// The order asked for.
        order: usize,
        /// The largest order this layer evaluates.
        max: usize,
    },
    /// A radius was negative; OCCT allows zero but not less.
    NegativeRadius {
        /// The radius that was given.
        radius: f64,
    },
    /// An ellipse needs `0 <= minor <= major`, as in `gp_Elips`.
    InvalidEllipseRadii {
        /// The major radius that was given.
        major: f64,
        /// The minor radius that was given.
        minor: f64,
    },
    /// A cone's half-angle must be between `-pi/2` and `pi/2`, and not zero.
    InvalidConeAngle {
        /// The half-angle that was given, in radians.
        angle: f64,
    },
    /// A point or derivative was asked for at a NaN or infinite parameter.
    NonFiniteParameter {
        /// The parameter that was given.
        value: f64,
    },
}

impl std::fmt::Display for MathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFinite => write!(f, "a number is NaN or infinite"),
            Self::ZeroDirection => write!(
                f,
                "the direction is the zero vector, so it has no direction to use"
            ),
            Self::SingularMatrix => {
                write!(f, "the matrix has determinant zero and cannot be inverted")
            }
            Self::DegreeOutOfRange { degree } => write!(
                f,
                "degree {degree} is outside 1..=25; a B-spline needs a degree between 1 and 25"
            ),
            Self::TooFewPoles { degree, poles } => write!(
                f,
                "degree {degree} needs at least {} poles, {poles} given",
                degree + 1
            ),
            Self::KnotsAndMultiplicitiesDiffer { knots, mults } => write!(
                f,
                "{knots} knot value(s) but {mults} multiplicities; every knot needs one multiplicity"
            ),
            Self::KnotsNotIncreasing { index } => write!(
                f,
                "knot {index} does not increase; knot values must be finite and strictly increasing"
            ),
            Self::MultiplicityOutOfRange {
                index,
                multiplicity,
                degree,
            } => write!(
                f,
                "knot {index} has multiplicity {multiplicity}; for degree {degree} it must be between 1 and {}",
                degree + 1
            ),
            Self::PoleCountMismatch { expected, got } => write!(
                f,
                "the degree and knot multiplicities allow {expected} poles, {got} given"
            ),
            Self::WeightCountMismatch { expected, got } => write!(
                f,
                "{expected} weight(s) expected for the poles, {got} given"
            ),
            Self::NonPositiveWeight { index } => write!(
                f,
                "weight {index} is zero or negative; NURBS weights must be positive"
            ),
            Self::EmptyDomain => write!(
                f,
                "the first and last knot are equal, so there is no interval to evaluate"
            ),
            Self::PoleGridRagged { row } => write!(
                f,
                "pole row {row} has a different number of poles than the first row; the poles must form a grid"
            ),
            Self::TooFewPolesInDirection {
                direction,
                degree,
                poles,
            } => write!(
                f,
                "degree {degree} needs at least {} poles in the {} direction, {poles} given",
                degree + 1,
                if *direction == 0 { "u" } else { "v" }
            ),
            Self::DegenerateEvaluation => write!(
                f,
                "the weights make the denominator zero at this parameter, so there is no value to return"
            ),
            Self::OrderTooHigh { order, max } => write!(
                f,
                "derivative order {order} was asked for; this layer evaluates up to order {max}"
            ),
            Self::NegativeRadius { radius } => {
                write!(f, "a radius cannot be negative, {radius} was given")
            }
            Self::InvalidEllipseRadii { major, minor } => write!(
                f,
                "an ellipse needs 0 <= minor <= major; major {major} and minor {minor} were given"
            ),
            Self::InvalidConeAngle { angle } => write!(
                f,
                "a cone half-angle must be between -{half} and {half} and not zero, {angle} was given",
                half = std::f64::consts::FRAC_PI_2
            ),
            Self::NonFiniteParameter { value } => write!(
                f,
                "the parameter {value} is NaN or infinite, so there is no point to evaluate"
            ),
        }
    }
}

impl std::error::Error for MathError {}
