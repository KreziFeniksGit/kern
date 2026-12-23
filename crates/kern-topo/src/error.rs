//! Failures while building or checking a shape.
//!
//! These are library errors: the recipe layer turns them into the JSON error
//! line the judge expects. Nothing here panics or hides a problem.

use kern_math::MathError;

/// Why a shape could not be built or is not a valid solid.
#[derive(Debug, Clone, PartialEq)]
pub enum ShapeError {
    /// A straight edge would have no length, so it has no direction.
    DegenerateEdge,
    /// A coordinate or parameter is not a finite number.
    NotFinite,
    /// The shape has no solid.
    NoSolid,
    /// A solid has no faces.
    EmptyShell,
    /// A face belongs to no shell, or to more than one.
    FreeFace {
        /// The face.
        face: usize,
        /// How many shells name it.
        shells: usize,
    },
    /// An edge is used by a number of faces other than two.
    EdgeUseCount {
        /// The edge.
        edge: usize,
        /// How many times it appears in shell wires.
        uses: usize,
    },
    /// The two uses of an edge do not run in opposite directions.
    EdgeDirection {
        /// The edge.
        edge: usize,
    },
    /// A wire is not closed: one edge ends where the next does not begin.
    WireNotClosed {
        /// The face whose wire is broken.
        face: usize,
        /// The wire index in the face.
        wire: usize,
    },
    /// An edge does not lie on a face that uses it.
    EdgeOffSurface {
        /// The edge.
        edge: usize,
        /// The face.
        face: usize,
        /// The distance found.
        distance: f64,
    },
    /// A face has no outer boundary.
    NoOuterWire {
        /// The face.
        face: usize,
    },
    /// A face does not lie on the boundary of the solid that claims it: the
    /// material is not behind it at the point it covers.
    FaceNotOnBoundary {
        /// The face.
        face: usize,
    },
    /// Two boundary wires of one face touch, leaving a zero-width neck.
    FaceWiresTouch {
        /// The face whose wires meet.
        face: usize,
        /// The first wire index in the face.
        first: usize,
        /// The second wire index in the face.
        second: usize,
        /// How close they come.
        distance: f64,
    },
    /// One boundary wire of a planar face crosses itself.
    FaceWireSelfIntersects {
        /// The face whose wire crosses itself.
        face: usize,
        /// The wire index in the face.
        wire: usize,
        /// The first edge at the crossing.
        first: usize,
        /// The second edge at the crossing.
        second: usize,
        /// How close they come.
        distance: f64,
    },
    /// A face region is empty or reversed (its limits are not increasing).
    BadFaceDomain {
        /// The face.
        face: usize,
    },
    /// An edge's parameter range is empty or not finite.
    BadEdge {
        /// The edge.
        edge: usize,
    },
    /// The boundary integral gave a volume that is not positive and finite.
    BadVolume {
        /// The volume found.
        volume: f64,
    },
    /// The two independent volume sums over the same boundary disagree.
    VolumeSumsDisagree {
        /// The total from the per-solid boundary integral.
        one: f64,
        /// The total from the chart-aware mass pass.
        other: f64,
    },
    /// The face region is one the mass-property integrator does not support.
    UnsupportedFaceDomain {
        /// The face.
        face: usize,
    },
    /// The solid's geometry is outside what this build can describe.
    UnsupportedSolid,
    /// No sampled boundary face had material across it, so no wall was found.
    NoWallFound,
    /// A named operand, surface or surface pair is outside what this build
    /// can describe. The detail says which one, in plain words.
    UnsupportedFeature {
        /// What is not supported yet.
        detail: String,
    },
    /// A boolean removed or kept nothing, so there is no solid to return.
    EmptyResult,
    /// A size, radius or height is outside what the operation can build.
    InvalidParameter {
        /// The parameter name.
        name: &'static str,
        /// The value given.
        value: f64,
        /// What is required, in plain words.
        reason: &'static str,
    },
    /// A sweep profile (a polygon with arcs) cannot be built as given. The
    /// detail names the segment and says what to change.
    BadProfile {
        /// What is wrong, in plain words.
        detail: String,
    },
    /// A sweep path or twist would make the swept solid pass through itself.
    /// The detail names the two runs or faces that meet and what to change.
    BadSweep {
        /// What is wrong, in plain words.
        detail: String,
    },
    /// A thread cannot be cut into the given base with the given values. The
    /// detail says what is wrong and what to change.
    BadThread {
        /// What is wrong, in plain words.
        detail: String,
    },
    /// A draft cannot be built from the base, selected faces and neutral
    /// plane given. The detail says what is wrong and what to change.
    BadDraft {
        /// What is wrong, in plain words.
        detail: String,
    },
    /// The math layer refused a value.
    Math(MathError),
}

impl From<MathError> for ShapeError {
    fn from(error: MathError) -> Self {
        Self::Math(error)
    }
}

impl std::fmt::Display for ShapeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DegenerateEdge => write!(f, "an edge would have zero length"),
            Self::NotFinite => write!(f, "a coordinate is not a finite number"),
            Self::NoSolid => write!(f, "the shape has no solid"),
            Self::EmptyShell => write!(f, "a solid has a shell with no faces"),
            Self::FreeFace { face, shells } => {
                write!(
                    f,
                    "face {face} belongs to {shells} shells; it must belong to exactly one"
                )
            }
            Self::EdgeUseCount { edge, uses } => write!(
                f,
                "edge {edge} is used by {uses} face(s); a closed solid needs exactly 2 faces at every edge"
            ),
            Self::EdgeDirection { edge } => write!(
                f,
                "edge {edge} is walked the same way by both its uses; one must reverse it"
            ),
            Self::WireNotClosed { face, wire } => {
                write!(f, "wire {wire} of face {face} does not close")
            }
            Self::EdgeOffSurface {
                edge,
                face,
                distance,
            } => write!(
                f,
                "edge {edge} lies {distance:.3e} from face {face}; the pieces do not meet"
            ),
            Self::NoOuterWire { face } => write!(f, "face {face} has no outer wire"),
            Self::FaceNotOnBoundary { face } => write!(
                f,
                "face {face} does not lie on the boundary: the material is not behind it"
            ),
            Self::FaceWiresTouch {
                face,
                first,
                second,
                distance,
            } => write!(
                f,
                "wires {first} and {second} of face {face} touch: they come within {distance:.3e}"
            ),
            Self::FaceWireSelfIntersects {
                face,
                wire,
                first,
                second,
                distance,
            } => write!(
                f,
                "wire {wire} of face {face} crosses itself: edges {first} and {second} come within \
                 {distance:.3e}"
            ),
            Self::BadFaceDomain { face } => {
                write!(f, "face {face} has a region that is empty or backwards")
            }
            Self::BadEdge { edge } => {
                write!(f, "edge {edge} has an empty or non-finite parameter range")
            }
            Self::BadVolume { volume } => {
                write!(
                    f,
                    "the boundary encloses volume {volume:.6e}, not a positive solid"
                )
            }
            Self::UnsupportedFaceDomain { face } => {
                write!(
                    f,
                    "face {face} has a region the mass properties cannot integrate"
                )
            }
            Self::VolumeSumsDisagree { one, other } => write!(
                f,
                "the two independent volume sums over the boundary disagree ({one:.12e} and \
                 {other:.12e}); the shape is refused rather than measured"
            ),
            Self::UnsupportedSolid => write!(
                f,
                "this combination of solids or surface pairs has no supported construction \
                 path in this build (usually a boolean where a cone, sphere or torus face \
                 meets another face, or a solid that already carries an exact tangency); \
                 reorder the features (for example cut the curved feature from the stock \
                 before fusing or shelling) or change the size slightly"
            ),
            Self::NoWallFound => write!(
                f,
                "no sampled face had material across it, so no wall could be measured"
            ),
            Self::UnsupportedFeature { detail } => write!(f, "{detail}"),
            Self::EmptyResult => write!(f, "the operation leaves no material"),
            Self::InvalidParameter {
                name,
                value,
                reason,
            } => write!(f, "{name} = {value} is not usable: {reason}"),
            Self::BadProfile { detail } => write!(f, "{detail}"),
            Self::BadSweep { detail } => write!(f, "{detail}"),
            Self::BadThread { detail } => write!(f, "{detail}"),
            Self::BadDraft { detail } => write!(f, "{detail}"),
            Self::Math(error) => write!(f, "math: {error}"),
        }
    }
}

impl std::error::Error for ShapeError {}
