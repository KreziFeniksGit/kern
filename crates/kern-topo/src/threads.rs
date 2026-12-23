//! Helical threads built directly as a boundary representation.
//!
//! A thread is the surface of a groove swept along a helix. Kern does not
//! sweep a solid along a helix, so the threaded wall is written out directly:
//! one ribbon per profile segment per turn, clipped to the threaded length,
//! with exact lines for the radial seams and planar ends, shoulders and plain
//! cylinder or bore stretches. A flank or wall is a ruled B-spline ribbon
//! whose angular dependence is a degree-13 non-rational B-spline interpolation
//! of the helix at the Greville abscissae, linear across the profile. A crest
//! segment, and a square groove's root, lie on a cylinder of constant radius
//! and are exact trimmed cylinder faces.
//!
//! The groove profile is the ISO 60 degree V (depth `D`, mouth
//! `2 D / sqrt(3)`) or a square groove `P/2` wide. An external thread cuts the
//! groove inward from the base cylinder radius; an internal thread cuts it
//! outward from the bore radius. The base is read from its faces (one plain
//! cylinder, or a coaxial tube) and the result is built in that frame, so any
//! axis and position work without transforming a B-spline surface later.

use std::collections::{HashMap, HashSet};
use std::f64::consts::TAU;

use kern_math::{
    BSplineCurve, BSplineSurface, Circle, Cylinder, Frame, KnotData, Line, MathError, Plane, Vec3,
};

use crate::error::ShapeError;
use crate::shape::{
    EdgeCurve, EdgeId, FaceDomain, FaceId, FaceSurface, OrientedEdge, Shape, ShapeBuilder, Shell,
    SolidClass, VertexId, Wire, WireKind,
};
use crate::thread_carry::ThreadNote;

/// Which way a thread winds as it advances along the cylinder axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadHand {
    /// Advances counter-clockwise seen from the positive end.
    Right,
    /// Advances clockwise seen from the positive end.
    Left,
}

/// The axial shape of the thread groove.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadProfile {
    /// A 60 degree included-angle V groove.
    Iso,
    /// A square groove `pitch / 2` wide with radial walls.
    Square,
}

/// Cut a thread into a plain cylinder (external) or a tube's bore (internal).
///
/// `length` is the threaded length from the base's low end; `None` threads
/// the whole height. The base must be one cylinder or one coaxial tube along
/// its own axis; any position and axis work.
pub fn make_thread(
    base: &Shape,
    pitch: f64,
    depth: f64,
    length: Option<f64>,
    internal: bool,
    hand: ThreadHand,
    profile: ThreadProfile,
) -> Result<Shape, ShapeError> {
    if !(pitch.is_finite() && depth.is_finite()) {
        return Err(ShapeError::NotFinite);
    }
    if pitch <= 0.0 {
        return Err(bad("the thread pitch must be greater than zero"));
    }
    if depth <= 0.0 {
        return Err(bad("the thread depth must be greater than zero"));
    }
    if let Some(value) = length {
        if !value.is_finite() || value <= 0.0 {
            return Err(bad("the thread length must be greater than zero"));
        }
    }
    let shape = base;
    let base = recognize_base(shape)?;
    let (radius, outer) = match (internal, base.bore) {
        (false, None) => (base.outer, None),
        (false, Some(_)) => {
            return Err(bad(
                "an external thread needs a solid cylinder as its base, but the base is a \
                 tube; use internal: true to thread its bore",
            ));
        }
        (true, Some(bore)) => (bore, Some(base.outer)),
        (true, None) => {
            return Err(bad(
                "an internal thread needs a tube with a bore as its base, but the base is a \
                 plain cylinder; give a hollow base",
            ));
        }
    };
    let scale = 1.0 + base.height + base.outer;
    let mut threaded = length.unwrap_or(base.height);
    if threaded > base.height + 1e-9 * scale {
        return Err(bad(&format!(
            "the thread length {threaded} is longer than the base height {}",
            base.height
        )));
    }
    if threaded > base.height || (base.height - threaded).abs() <= 1e-9 * (1.0 + base.height) {
        threaded = base.height;
    }
    if depth >= radius * (1.0 - 1e-12) {
        return Err(bad(&format!(
            "the thread depth {depth} leaves no core inside radius {radius}; use a depth \
             smaller than the base radius"
        )));
    }
    if let Some(outer) = outer {
        if radius + depth >= outer * (1.0 - 1e-12) || radius + depth >= outer {
            return Err(bad(&format!(
                "the thread depth {depth} reaches or crosses the outer radius {outer} from \
                 bore radius {radius}; use a smaller depth or a thicker tube"
            )));
        }
    }
    let groove = Groove {
        frame: frame_for(&base),
        radius,
        internal,
        pitch,
        depth,
        length: threaded,
        hand,
        profile,
        phase: None,
        turn: None,
    };
    let (mut threaded, groove) = build_groove_in(&groove, base.height, outer)?;
    ThreadNote::attach(&mut threaded, shape, vec![groove]);
    Ok(threaded)
}

/// The most turns a thread may ask for. Each turn adds ribbon faces on both
/// flanks and crest, and build time and memory grow with the turn count; a
/// thread over this limit is refused up front as bad input.
const MAX_THREAD_TURNS: f64 = 500.0;

/// One thread groove: the crest cylinder it is cut into and its helix. Its low
/// end is at the frame's origin.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Groove {
    pub(crate) frame: Frame,
    pub(crate) radius: f64,
    pub(crate) internal: bool,
    pub(crate) pitch: f64,
    pub(crate) depth: f64,
    pub(crate) length: f64,
    hand: ThreadHand,
    profile: ThreadProfile,
    /// The axial profile shift, as a fraction of a pitch, once it is chosen.
    phase: Option<f64>,
    /// The local angle the helix starts from, once it is fixed. A groove that
    /// is built again keeps this angle by turning its frame.
    turn: Option<f64>,
}

impl Groove {
    fn sign(&self) -> f64 {
        match self.hand {
            ThreadHand::Right => 1.0,
            ThreadHand::Left => -1.0,
        }
    }

    /// The same helix in space, kept only from `low` to `high`.
    pub(crate) fn trimmed(&self, low: f64, high: f64) -> Result<Self, ShapeError> {
        let origin = self.frame.origin() + self.frame.z() * low;
        let mut out = self.clone();
        out.frame = Frame::with_x(origin, self.frame.z(), self.frame.x())?;
        out.length = high - low;
        out.turn = self
            .turn
            .map(|turn| turn + self.sign() * TAU * low / self.pitch);
        Ok(out)
    }
}

/// Build a groove again in a bare blank of this height, and return it with the
/// groove as built. An internal groove gets a tube that is thick enough.
pub(crate) fn build_groove(groove: &Groove, height: f64) -> Result<(Shape, Groove), ShapeError> {
    let outer = groove
        .internal
        .then_some(groove.radius + 2.0 * groove.depth + 1.0);
    build_groove_in(groove, height, outer)
}

fn build_groove_in(
    groove: &Groove,
    height: f64,
    outer: Option<f64>,
) -> Result<(Shape, Groove), ShapeError> {
    let Groove {
        radius,
        internal,
        pitch,
        depth,
        profile,
        ..
    } = *groove;
    let mut threaded = groove.length;
    if (height - threaded).abs() <= 1e-9 * (1.0 + height) {
        threaded = height;
    }
    let turns = threaded / pitch;
    if turns > MAX_THREAD_TURNS + 1e-9 {
        return Err(bad(&format!(
            "this thread asks for {turns} turns (length {threaded} at pitch {pitch}),              which is more than the {MAX_THREAD_TURNS}-turn limit; use a coarser pitch or              a shorter thread"
        )));
    }
    let signed_depth = if internal { depth } else { -depth };
    let (mut corners, half_width) = match profile {
        ThreadProfile::Iso => {
            let w = depth / 3.0_f64.sqrt();
            if 2.0 * w >= pitch * (1.0 - 1e-12) {
                return Err(bad(&format!(
                    "an ISO 60 degree groove {depth} deep is {:.6} wide, which does not fit \
                     in pitch {pitch}; use a smaller depth or a larger pitch",
                    2.0 * w
                )));
            }
            (
                vec![(-w, radius), (0.0, radius + signed_depth), (w, radius)],
                w / pitch,
            )
        }
        ThreadProfile::Square => {
            let q = pitch / 4.0;
            (
                vec![
                    (-q, radius),
                    (-q, radius + signed_depth),
                    (q, radius + signed_depth),
                    (q, radius),
                ],
                0.25,
            )
        }
    };
    // A square groove has radial walls whose ribbon seam is a line of constant
    // height. Shift the profile by a fraction of a pitch so no such seam lies
    // exactly in an end plane, where it would be shared by three faces.
    let phase = groove
        .phase
        .unwrap_or_else(|| choose_phase(&corners, pitch, &[0.0, threaded, height]));
    for corner in &mut corners {
        corner.0 += phase * pitch;
    }
    let sign = groove.sign();
    // A partial thread joins a plain cylinder or bore whose seam runs at local
    // angle zero. Rotate the helical pattern about the axis so that the vertex
    // where the groove opening starts at `z = length` falls on local angle
    // zero; then the seam meets an existing vertex of the wavy end loop.
    let partial = (threaded - height).abs() > 1e-9 * (1.0 + height);
    let turn_angle = if partial {
        let start_corner = if sign > 0.0 { corners.len() - 1 } else { 0 };
        let delta = corners[start_corner].0;
        let fraction = (sign * (threaded - delta) / pitch).rem_euclid(1.0);
        -TAU * fraction
    } else {
        0.0
    };
    // A helix that is already fixed in space keeps its place: the frame turns by
    // the difference, and the seam turns with it.
    let mut frame = groove.frame;
    if let Some(fixed) = groove.turn {
        let (sin, cos) = (fixed - turn_angle).sin_cos();
        frame = Frame::with_x(frame.origin(), frame.z(), frame.x() * cos + frame.y() * sin)?;
    }
    let spec = Spec {
        frame,
        height,
        radius,
        outer,
        internal,
        pitch,
        length: threaded,
        sign,
        turn: (turn_angle.cos(), turn_angle.sin()),
        turn_angle,
        corners,
        half_width,
    };
    let mut used = groove.clone();
    used.frame = frame;
    used.length = threaded;
    used.phase = Some(phase);
    used.turn = Some(turn_angle);
    Ok((build(&spec)?, used))
}

fn bad(detail: &str) -> ShapeError {
    ShapeError::BadThread {
        detail: detail.to_string(),
    }
}

/// A fraction of a pitch to shift the profile by. Zero unless the profile has
/// a piece with a constant axial coordinate (a square groove's radial walls),
/// and then chosen so that `k * pitch + phase * pitch + delta` is never one of
/// the `planes` for an integer `k`.
fn choose_phase(corners: &[(f64, f64)], pitch: f64, planes: &[f64]) -> f64 {
    let m = corners.len();
    let mut walls: Vec<f64> = Vec::new();
    for index in 0..m {
        let c0 = corners[index];
        let c1 = if index + 1 < m {
            corners[index + 1]
        } else {
            (corners[0].0 + pitch, corners[0].1)
        };
        if (c1.0 - c0.0).abs() <= 1e-14 * pitch {
            walls.push(c0.0);
        }
    }
    if walls.is_empty() {
        return 0.0;
    }
    let step = 0.173_205_080_756_887_7_f64;
    let mut phase = 0.061_803_398_874_989_5_f64;
    for _ in 0..64 {
        let mut collision = false;
        for &plane in planes {
            for &delta in &walls {
                let fraction = ((plane - delta) / pitch).rem_euclid(1.0);
                let gap = (fraction - phase).abs();
                if gap.min(1.0 - gap) <= 1e-6 {
                    collision = true;
                }
            }
        }
        if !collision {
            return phase;
        }
        phase = (phase + step).fract();
    }
    phase
}

struct BaseInfo {
    /// The outer cylinder's frame: Z is the axis, X a reference radial axis.
    axis_frame: Frame,
    /// Axial coordinate of the low cap in the outer frame.
    low: f64,
    height: f64,
    outer: f64,
    bore: Option<f64>,
}

fn frame_for(base: &BaseInfo) -> Frame {
    // The local frame starts at the low cap and keeps the outer frame's X.
    let origin = base.axis_frame.origin() + base.axis_frame.z() * base.low;
    let x_hint = base.axis_frame.x();
    // `with_x` cannot fail here: x_hint is perpendicular to Z and finite.
    Frame::with_x(origin, base.axis_frame.z(), x_hint).unwrap_or(base.axis_frame)
}

fn recognize_base(shape: &Shape) -> Result<BaseInfo, ShapeError> {
    if shape.solids().len() != 1 {
        return Err(ShapeError::UnsupportedFeature {
            detail: "a thread needs one solid as its base: one plain cylinder for an external \
                     thread or one coaxial tube for an internal thread"
                .to_string(),
        });
    }
    let solid = shape.solid(0);
    if !solid.voids.is_empty() {
        return Err(ShapeError::UnsupportedFeature {
            detail: "a thread cannot be cut into a hollow solid: its base must be one plain \
                     cylinder or one coaxial tube"
                .to_string(),
        });
    }
    let mut cylinders: Vec<Cylinder> = Vec::new();
    let mut planes: Vec<Plane> = Vec::new();
    for &face_id in &solid.outer.faces {
        match &shape.face(face_id).surface {
            FaceSurface::Cylinder(surface) => cylinders.push(*surface),
            FaceSurface::Plane(surface) => planes.push(*surface),
            other => {
                return Err(ShapeError::UnsupportedFeature {
                    detail: format!(
                        "a thread base must be a plain cylinder or a coaxial tube (cylinders \
                         and planar ends); the base has a {} face",
                        other.kind()
                    ),
                });
            }
        }
    }
    let plain = cylinders.len() == 1 && planes.len() == 2;
    let tube = cylinders.len() == 2 && planes.len() == 2;
    if !plain && !tube {
        return Err(ShapeError::UnsupportedFeature {
            detail: format!(
                "a thread base must be one plain cylinder or one coaxial tube with planar \
                 ends; the base has {} cylinder and {} planar faces",
                cylinders.len(),
                planes.len()
            ),
        });
    }
    let outer_index = cylinders
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.radius().total_cmp(&b.1.radius()))
        .map(|(index, _)| index)
        .unwrap_or(0);
    let outer = &cylinders[outer_index];
    let axis_frame = *outer.frame();
    let axis = axis_frame.z();
    let origin = axis_frame.origin();
    let mut scale = 1.0 + outer.radius();
    for cylinder in &cylinders {
        scale = scale.max(1.0 + cylinder.radius());
        if cylinder.frame().z().cross(axis).norm() > 1e-8 {
            return Err(ShapeError::UnsupportedFeature {
                detail: "a thread base must be one cylinder or two coaxial cylinders; the \
                         base has cylinders on different axes"
                    .to_string(),
            });
        }
        let offset = cylinder.frame().origin() - origin;
        let across = offset - axis * axis.dot(offset);
        if across.norm() > 1e-8 * scale {
            return Err(ShapeError::UnsupportedFeature {
                detail: "a thread base must be one cylinder or two coaxial cylinders; the \
                         base has cylinders on different axes"
                    .to_string(),
            });
        }
    }
    let mut positions = Vec::with_capacity(planes.len());
    for plane in &planes {
        if plane.frame().z().cross(axis).norm() > 1e-8 {
            return Err(ShapeError::UnsupportedFeature {
                detail: "a thread base must have flat ends perpendicular to its axis; the \
                         base has a tilted planar face"
                    .to_string(),
            });
        }
        positions.push(axis.dot(plane.frame().origin() - origin));
    }
    positions.sort_by(|a, b| a.total_cmp(b));
    let low = positions[0];
    let high = positions[1];
    let height = high - low;
    scale = scale.max(1.0 + height);
    if !height.is_finite() || height <= 1e-9 * scale {
        return Err(ShapeError::UnsupportedFeature {
            detail: "a thread base must have two ends at different positions along its axis"
                .to_string(),
        });
    }
    let outer_radius = outer.radius();
    let bore = if tube {
        let inner = cylinders
            .iter()
            .map(|cylinder| cylinder.radius())
            .filter(|radius| *radius < outer_radius)
            .fold(f64::INFINITY, f64::min);
        if !inner.is_finite() || outer_radius - inner <= 1e-9 * scale {
            return Err(ShapeError::UnsupportedFeature {
                detail: "a tube for an internal thread needs an inner and an outer radius \
                         that differ"
                    .to_string(),
            });
        }
        Some(inner)
    } else {
        None
    };
    Ok(BaseInfo {
        axis_frame,
        low,
        height,
        outer: outer_radius,
        bore,
    })
}

/// The solved unit-circle control ordinates at the Greville abscissae.
struct CirclePoles {
    greville: [f64; 15],
    x: [f64; 15],
    y: [f64; 15],
}

fn knot_data_u() -> KnotData {
    KnotData::new(vec![0.0, 0.5, 1.0], vec![14, 1, 14])
}

fn knot_data_v() -> KnotData {
    KnotData::new(vec![0.0, 1.0], vec![2, 2])
}

fn circle_poles() -> Result<CirclePoles, ShapeError> {
    let degree = 13;
    let count = 15;
    let expanded = knot_data_u().expand(degree)?;
    let mut greville = [0.0_f64; 15];
    for (index, value) in greville.iter_mut().enumerate() {
        let sum: f64 = expanded[index + 1..index + 1 + degree].iter().sum();
        *value = sum / degree as f64;
    }
    let mut matrix = [[0.0_f64; 15]; 15];
    for (row, &t) in greville.iter().enumerate() {
        let basis = basis_row(&expanded, degree, count, t);
        matrix[row] = basis;
    }
    let mut rhs_x = [0.0_f64; 15];
    for (row, &t) in greville.iter().enumerate() {
        rhs_x[row] = (TAU * t).cos();
    }
    let mut rhs_y = [0.0_f64; 15];
    for (row, &t) in greville.iter().enumerate() {
        rhs_y[row] = (TAU * t).sin();
    }
    let x = solve(&mut matrix, &mut rhs_x)?;
    // The matrix was modified in place; rebuild it for the second right side.
    let mut second = [[0.0_f64; 15]; 15];
    for (row, &t) in greville.iter().enumerate() {
        second[row] = basis_row(&expanded, degree, count, t);
    }
    let y = solve(&mut second, &mut rhs_y)?;
    Ok(CirclePoles { greville, x, y })
}

/// One row of the collocation matrix: the 15 basis values at `t`.
fn basis_row(expanded: &[f64], degree: usize, count: usize, t: f64) -> [f64; 15] {
    let last = count - 1;
    let span = if t >= expanded[last + 1] {
        last
    } else if t <= expanded[degree] {
        degree
    } else {
        let mut low = degree;
        let mut high = last;
        while low < high {
            let mid = (low + high).div_ceil(2);
            if t < expanded[mid] {
                high = mid - 1;
            } else {
                low = mid;
            }
        }
        low
    };
    let mut n = [0.0_f64; 14];
    n[0] = 1.0;
    let mut left = [0.0_f64; 14];
    let mut right = [0.0_f64; 14];
    for j in 1..=degree {
        left[j] = t - expanded[span + 1 - j];
        right[j] = expanded[span + j] - t;
        let mut saved = 0.0;
        for r in 0..j {
            let denominator = right[r + 1] + left[j - r];
            let temp = if denominator == 0.0 {
                0.0
            } else {
                n[r] / denominator
            };
            n[r] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        n[j] = saved;
    }
    let mut full = [0.0_f64; 15];
    let start = span - degree;
    for (offset, &value) in n.iter().enumerate() {
        let index = start + offset;
        if index < count {
            full[index] = value;
        }
    }
    full
}

/// Solve `matrix * answer = rhs` in place by Gaussian elimination with pivot.
fn solve(matrix: &mut [[f64; 15]; 15], rhs: &mut [f64; 15]) -> Result<[f64; 15], ShapeError> {
    for column in 0..15 {
        let mut pivot = column;
        let mut best = matrix[column][column].abs();
        for (row, values) in matrix.iter().enumerate().take(15).skip(column + 1) {
            let value = values[column].abs();
            if value > best {
                best = value;
                pivot = row;
            }
        }
        if best <= 1e-15 {
            return Err(ShapeError::Math(MathError::DegenerateEvaluation));
        }
        if pivot != column {
            matrix.swap(column, pivot);
            rhs.swap(column, pivot);
        }
        let diag = matrix[column][column];
        for row in column + 1..15 {
            let factor = matrix[row][column] / diag;
            if factor == 0.0 {
                continue;
            }
            for k in column..15 {
                matrix[row][k] -= factor * matrix[column][k];
            }
            rhs[row] -= factor * rhs[column];
        }
    }
    let mut answer = [0.0_f64; 15];
    for row in (0..15).rev() {
        let mut sum = rhs[row];
        for k in row + 1..15 {
            sum -= matrix[row][k] * answer[k];
        }
        answer[row] = sum / matrix[row][row];
    }
    Ok(answer)
}

struct Spec {
    frame: Frame,
    height: f64,
    radius: f64,
    outer: Option<f64>,
    internal: bool,
    pitch: f64,
    length: f64,
    sign: f64,
    /// Cosine and sine of the angle between chart `u = 0` and local angle 0.
    turn: (f64, f64),
    /// The same angle in radians: the local angle of chart `u = 0`.
    turn_angle: f64,
    corners: Vec<(f64, f64)>,
    half_width: f64,
}

impl Spec {
    fn m(&self) -> usize {
        self.corners.len()
    }

    /// The `index`-th profile corner of one band; past the last corner the
    /// period repeats one pitch higher.
    fn corner(&self, index: usize) -> (f64, f64) {
        if index < self.corners.len() {
            self.corners[index]
        } else {
            (self.corners[0].0 + self.pitch, self.corners[0].1)
        }
    }

    fn piece(&self, piece: usize) -> ((f64, f64), (f64, f64)) {
        (self.corner(piece), self.corner(piece + 1))
    }

    fn local_world(&self, x: f64, y: f64, z: f64) -> Vec3 {
        self.frame.point(x, y, z)
    }

    /// The world point of a chart radius and angle parameter at height `z`:
    /// chart `u` turns from local angle zero by the pattern's rotation.
    fn turned_world(&self, radius: f64, cx: f64, cy: f64, z: f64) -> Vec3 {
        let (cos, sin) = self.turn;
        self.local_world(
            radius * (cx * cos - cy * sin),
            radius * (cx * sin + cy * cos),
            z,
        )
    }

    fn local_z(&self, point: Vec3) -> f64 {
        let frame = &self.frame;
        frame.z().dot(point - frame.origin())
    }

    fn local_xy(&self, point: Vec3) -> (f64, f64) {
        let frame = &self.frame;
        let offset = point - frame.origin();
        (frame.x().dot(offset), frame.y().dot(offset))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum PlaneMark {
    Bottom,
    Top,
}

impl PlaneMark {
    fn index(self) -> usize {
        match self {
            Self::Bottom => 0,
            Self::Top => 1,
        }
    }

    fn z(self, spec: &Spec) -> f64 {
        match self {
            Self::Bottom => 0.0,
            Self::Top => spec.length,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum EdgeKey {
    Helix {
        band: i64,
        corner: usize,
    },
    Seam {
        band: i64,
        piece: usize,
    },
    Cut {
        band: i64,
        piece: usize,
        plane: PlaneMark,
    },
}

#[derive(Debug, Clone, Copy)]
struct EdgeRecord {
    id: EdgeId,
    start: VertexId,
    end: VertexId,
}

/// The piecewise-linear height `z(u, v)` of a ribbon in its chart square.
fn chart_z(spec: &Spec, band: i64, c0: (f64, f64), c1: (f64, f64), u: f64, v: f64) -> f64 {
    band as f64 * spec.pitch + c0.0 + (c1.0 - c0.0) * v + spec.sign * spec.pitch * u
}

fn clip_half<F: Fn(f64, f64) -> f64>(poly: &[(f64, f64)], eval: F) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    if poly.is_empty() {
        return out;
    }
    let mut previous = poly[poly.len() - 1];
    let mut previous_value = eval(previous.0, previous.1);
    let mut previous_inside = previous_value >= 0.0;
    for &current in poly {
        let current_value = eval(current.0, current.1);
        let current_inside = current_value >= 0.0;
        if current_inside != previous_inside {
            let denominator = previous_value - current_value;
            if denominator != 0.0 {
                let t = (previous_value / denominator).clamp(0.0, 1.0);
                out.push((
                    previous.0 + t * (current.0 - previous.0),
                    previous.1 + t * (current.1 - previous.1),
                ));
            }
        }
        if current_inside {
            out.push(current);
        }
        previous = current;
        previous_value = current_value;
        previous_inside = current_inside;
    }
    out
}

fn clean_polygon(points: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    let mut cleaned: Vec<(f64, f64)> = Vec::with_capacity(points.len());
    for point in points {
        let close = cleaned.last().is_some_and(|last| {
            (last.0 - point.0).abs() <= 1e-12 && (last.1 - point.1).abs() <= 1e-12
        });
        if !close {
            cleaned.push(point);
        }
    }
    while cleaned.len() >= 2 {
        let first = cleaned[0];
        let last = cleaned[cleaned.len() - 1];
        if (first.0 - last.0).abs() <= 1e-12 && (first.1 - last.1).abs() <= 1e-12 {
            cleaned.pop();
        } else {
            break;
        }
    }
    cleaned
}

fn polygon_area(points: &[(f64, f64)]) -> f64 {
    let mut twice = 0.0;
    for index in 0..points.len() {
        let a = points[index];
        let b = points[(index + 1) % points.len()];
        twice += a.0 * b.1 - b.0 * a.1;
    }
    0.5 * twice
}

fn clipped_polygon(spec: &Spec, band: i64, piece: usize) -> Option<Vec<(f64, f64)>> {
    let (c0, c1) = spec.piece(piece);
    let square = vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let lower = clip_half(&square, |u, v| chart_z(spec, band, c0, c1, u, v));
    if lower.is_empty() {
        return None;
    }
    let upper = clip_half(&lower, |u, v| {
        spec.length - chart_z(spec, band, c0, c1, u, v)
    });
    let mut polygon = clean_polygon(upper);
    if polygon.len() < 3 {
        return None;
    }
    let area = polygon_area(&polygon);
    if !area.is_finite() || area.abs() <= 1e-14 {
        return None;
    }
    if area < 0.0 {
        polygon.reverse();
    }
    Some(polygon)
}

fn is_full_square(polygon: &[(f64, f64)]) -> bool {
    if polygon.len() != 4 {
        return false;
    }
    let wanted = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    wanted.iter().all(|target| {
        polygon
            .iter()
            .any(|point| (point.0 - target.0).abs() <= 1e-10 && (point.1 - target.1).abs() <= 1e-10)
    })
}

struct ThreadBuilder<'a> {
    spec: &'a Spec,
    poles: CirclePoles,
    builder: ShapeBuilder,
    edges: HashMap<EdgeKey, EdgeRecord>,
    plane_edges: [HashSet<EdgeId>; 2],
    crest_edges: HashSet<EdgeId>,
    circles: HashMap<(u64, u64), EdgeId>,
    faces: Vec<FaceId>,
}

fn build(spec: &Spec) -> Result<Shape, ShapeError> {
    let poles = circle_poles()?;
    let mut builder = ThreadBuilder {
        spec,
        poles,
        builder: ShapeBuilder::new(),
        edges: HashMap::new(),
        plane_edges: [HashSet::new(), HashSet::new()],
        crest_edges: HashSet::new(),
        circles: HashMap::new(),
        faces: Vec::new(),
    };
    builder.build_ribbons()?;
    builder.build_finishing()?;
    let faces = std::mem::take(&mut builder.faces);
    let mut shape = builder.builder.finish();
    shape.add_solid(Shell { faces }, SolidClass::General);
    Ok(shape)
}

impl ThreadBuilder<'_> {
    /// One vertex per point, merging points that agree to `1e-7` relative.
    ///
    /// The B-spline interpolation of the unit circle has a radial error of a
    /// few times `1e-9`, so a point where a crest cut edge meets the exact
    /// circular arc of a shoulder or seam can sit a few nanometres from the
    /// circle point. That is far below every geometry tolerance, and merging
    /// it here keeps the wires closed on one shared vertex.
    fn vertex(&mut self, point: Vec3) -> VertexId {
        let tolerance = 1e-7 * (1.0 + point.norm());
        let mut best: Option<(f64, VertexId)> = None;
        for (index, vertex) in self.builder.shape().vertices().iter().enumerate() {
            let distance = vertex.point.distance(point);
            if distance <= tolerance && best.is_none_or(|(closest, _)| distance < closest) {
                best = Some((distance, index));
            }
        }
        match best {
            Some((_, index)) => index,
            None => self.builder.vertex_at(point),
        }
    }

    fn ribbon_surface(&self, band: i64, piece: usize) -> Result<BSplineSurface, ShapeError> {
        let spec = self.spec;
        let (c0, c1) = spec.piece(piece);
        let mut poles = Vec::with_capacity(15);
        for index in 0..15 {
            let cx = self.poles.x[index];
            let cy = self.poles.y[index];
            let g = self.poles.greville[index];
            let base = band as f64 * spec.pitch + spec.sign * spec.pitch * g;
            let first = spec.turned_world(c0.1, cx, cy, base + c0.0);
            let second = spec.turned_world(c1.1, cx, cy, base + c1.0);
            poles.push(vec![first, second]);
        }
        let knots_u = knot_data_u();
        let knots_v = knot_data_v();
        Ok(BSplineSurface::new(13, 1, poles, None, &knots_u, &knots_v)?)
    }

    fn helix_curve(&self, band: i64, corner: usize) -> Result<BSplineCurve, ShapeError> {
        let spec = self.spec;
        let (delta, radius) = spec.corner(corner);
        let mut poles = Vec::with_capacity(15);
        for index in 0..15 {
            let cx = self.poles.x[index];
            let cy = self.poles.y[index];
            let g = self.poles.greville[index];
            let z = band as f64 * spec.pitch + delta + spec.sign * spec.pitch * g;
            poles.push(spec.turned_world(radius, cx, cy, z));
        }
        let knots = knot_data_u();
        Ok(BSplineCurve::new(13, poles, None, &knots)?)
    }

    fn ensure_helix(
        &mut self,
        band: i64,
        corner: usize,
        u_low: f64,
        u_high: f64,
        start: VertexId,
        end: VertexId,
    ) -> Result<EdgeId, ShapeError> {
        let key = EdgeKey::Helix { band, corner };
        if let Some(record) = self.edges.get(&key) {
            return Ok(record.id);
        }
        let curve = self.helix_curve(band, corner)?;
        let id = self
            .builder
            .add_edge(EdgeCurve::BSpline(curve), u_low, u_high, start, end);
        self.edges.insert(key, EdgeRecord { id, start, end });
        Ok(id)
    }

    fn ensure_seam(
        &mut self,
        band: i64,
        piece: usize,
        v_low: f64,
        v_high: f64,
        start: VertexId,
        end: VertexId,
    ) -> Result<EdgeId, ShapeError> {
        let key = EdgeKey::Seam { band, piece };
        if let Some(record) = self.edges.get(&key) {
            return Ok(record.id);
        }
        let spec = self.spec;
        let (c0, c1) = spec.piece(piece);
        let (cos, sin) = spec.turn;
        let p0 = spec.local_world(c0.1 * cos, c0.1 * sin, band as f64 * spec.pitch + c0.0);
        let p1 = spec.local_world(c1.1 * cos, c1.1 * sin, band as f64 * spec.pitch + c1.0);
        let length = p0.distance(p1);
        if !length.is_finite() || length <= 0.0 {
            return Err(ShapeError::DegenerateEdge);
        }
        let line = Line::new(p0, p1 - p0)?;
        let id = self.builder.add_edge(
            EdgeCurve::Line(line),
            v_low * length,
            v_high * length,
            start,
            end,
        );
        self.edges.insert(key, EdgeRecord { id, start, end });
        Ok(id)
    }

    fn cut_curve(
        &self,
        surface: &BSplineSurface,
        start: (f64, f64),
        end: (f64, f64),
    ) -> Result<BSplineCurve, ShapeError> {
        let count = 25;
        let mut points = Vec::with_capacity(count);
        for index in 0..count {
            let t = index as f64 / (count - 1) as f64;
            let u = start.0 + (end.0 - start.0) * t;
            let v = start.1 + (end.1 - start.1) * t;
            points.push(surface.point(u, v)?);
        }
        Ok(BSplineCurve::interpolate(&points, 7)?)
    }

    fn ensure_cut(
        &mut self,
        band: i64,
        piece: usize,
        plane: PlaneMark,
        charts: ((f64, f64), (f64, f64)),
        ends: (VertexId, VertexId),
        surface: &BSplineSurface,
    ) -> Result<EdgeId, ShapeError> {
        let key = EdgeKey::Cut { band, piece, plane };
        if let Some(record) = self.edges.get(&key) {
            return Ok(record.id);
        }
        let (start_chart, end_chart) = charts;
        let (start, end) = ends;
        let curve = self.cut_curve(surface, start_chart, end_chart)?;
        let id = self
            .builder
            .add_edge(EdgeCurve::BSpline(curve), 0.0, 1.0, start, end);
        self.edges.insert(key, EdgeRecord { id, start, end });
        Ok(id)
    }

    /// The cut of a constant-radius ribbon with an end plane is an exact
    /// circular arc of that radius.
    fn ensure_cut_arc(
        &mut self,
        band: i64,
        piece: usize,
        plane: PlaneMark,
        radius: f64,
        charts: ((f64, f64), (f64, f64)),
        ends: (VertexId, VertexId),
    ) -> Result<EdgeId, ShapeError> {
        let key = EdgeKey::Cut { band, piece, plane };
        if let Some(record) = self.edges.get(&key) {
            return Ok(record.id);
        }
        let (start_chart, end_chart) = charts;
        let (start, end) = ends;
        let z = plane.z(self.spec);
        let frame = self.plane_frame(z)?;
        let curve = Circle::new(frame, radius)?;
        let first = self.spec.turn_angle + TAU * start_chart.0;
        let last = self.spec.turn_angle + TAU * end_chart.0;
        let id = self
            .builder
            .add_edge(EdgeCurve::Circle(curve), first, last, start, end);
        self.edges.insert(key, EdgeRecord { id, start, end });
        Ok(id)
    }

    fn register_plane_key(&mut self, key: EdgeKey, edge: EdgeId) -> Result<(), ShapeError> {
        match key {
            EdgeKey::Cut { plane, piece, .. } => {
                self.plane_edges[plane.index()].insert(edge);
                if piece + 1 == self.spec.m() {
                    self.crest_edges.insert(edge);
                }
            }
            EdgeKey::Seam { .. } => {
                let record = self.edges[&key];
                let current = self.builder.shape().edge(record.id);
                let p0 = current.curve.point(current.first)?;
                let p1 = current.curve.point(current.last)?;
                let pm = current.curve.point(0.5 * (current.first + current.last))?;
                let z0 = self.spec.local_z(p0);
                let z1 = self.spec.local_z(p1);
                let zm = self.spec.local_z(pm);
                let tolerance =
                    1e-8 * (1.0 + self.spec.height + self.spec.radius + self.spec.pitch);
                if (z1 - z0).abs() <= tolerance && (zm - z0).abs() <= tolerance {
                    if z0.abs() <= tolerance {
                        self.plane_edges[PlaneMark::Bottom.index()].insert(edge);
                    } else if (z0 - self.spec.length).abs() <= tolerance {
                        self.plane_edges[PlaneMark::Top.index()].insert(edge);
                    }
                }
            }
            EdgeKey::Helix { .. } => {}
        }
        Ok(())
    }
}

impl ThreadBuilder<'_> {
    fn build_ribbons(&mut self) -> Result<(), ShapeError> {
        let spec = self.spec;
        let turns = (spec.length / spec.pitch).ceil() as i64 + 3;
        for band in -2..=turns {
            for piece in 0..spec.m() {
                if let Some(polygon) = clipped_polygon(spec, band, piece) {
                    self.add_ribbon_face(band, piece, polygon)?;
                }
            }
        }
        Ok(())
    }

    fn add_ribbon_face(
        &mut self,
        band: i64,
        piece: usize,
        polygon: Vec<(f64, f64)>,
    ) -> Result<(), ShapeError> {
        let spec = self.spec;
        let (c0, c1) = spec.piece(piece);
        // A piece whose two profile corners have the same radius lies on a
        // cylinder: the thread crest, and a square groove's root.
        let cylindrical = (c1.1 - c0.1).abs() <= 1e-14 * (1.0 + spec.radius);
        let cylinder = if cylindrical {
            Some(Cylinder::new(spec.frame, c0.1)?)
        } else {
            None
        };
        let surface = if cylindrical {
            None
        } else {
            Some(self.ribbon_surface(band, piece)?)
        };
        let count = polygon.len();
        let mut vertices = Vec::with_capacity(count);
        for &(u, v) in &polygon {
            let point = if let Some(cylinder) = &cylinder {
                let theta = spec.turn_angle + TAU * u;
                let z = chart_z(spec, band, c0, c1, u, v);
                cylinder.point(theta, z)?
            } else if let Some(surface) = &surface {
                surface.point(u, v)?
            } else {
                return Err(bad("a thread ribbon has no surface"));
            };
            vertices.push(self.vertex(point));
        }
        let sign_band = if spec.sign > 0.0 { 1 } else { -1 };
        let m = spec.m();
        let tol = 1e-11;
        let mut steps: Vec<OrientedEdge> = Vec::with_capacity(count);
        for index in 0..count {
            let next = (index + 1) % count;
            let a = polygon[index];
            let b = polygon[next];
            let va = vertices[index];
            let vb = vertices[next];
            if va == vb {
                continue;
            }
            let on_u0 = a.0.abs() <= tol && b.0.abs() <= tol;
            let on_u1 = (a.0 - 1.0).abs() <= tol && (b.0 - 1.0).abs() <= tol;
            let on_v0 = a.1.abs() <= tol && b.1.abs() <= tol;
            let on_v1 = (a.1 - 1.0).abs() <= tol && (b.1 - 1.0).abs() <= tol;
            let (key, edge) = if on_u0 || on_u1 {
                let seam_band = if on_u0 { band } else { band + sign_band };
                let (v_low, v_high, start, end) = if a.1 <= b.1 {
                    (a.1, b.1, va, vb)
                } else {
                    (b.1, a.1, vb, va)
                };
                let key = EdgeKey::Seam {
                    band: seam_band,
                    piece,
                };
                let id = self.ensure_seam(seam_band, piece, v_low, v_high, start, end)?;
                (key, id)
            } else if on_v0 || on_v1 {
                let (helix_band, corner) = if on_v0 {
                    (band, piece)
                } else if piece + 1 < m {
                    (band, piece + 1)
                } else {
                    (band + 1, 0)
                };
                let (u_low, u_high, start, end) = if a.0 <= b.0 {
                    (a.0, b.0, va, vb)
                } else {
                    (b.0, a.0, vb, va)
                };
                let key = EdgeKey::Helix {
                    band: helix_band,
                    corner,
                };
                let id = self.ensure_helix(helix_band, corner, u_low, u_high, start, end)?;
                (key, id)
            } else {
                let mid_u = 0.5 * (a.0 + b.0);
                let mid_v = 0.5 * (a.1 + b.1);
                let z_mid = chart_z(spec, band, c0, c1, mid_u, mid_v);
                let plane = if z_mid.abs() <= (z_mid - spec.length).abs() {
                    PlaneMark::Bottom
                } else {
                    PlaneMark::Top
                };
                let lex_a_first = a.0 < b.0 || ((a.0 - b.0).abs() <= 1e-14 && a.1 < b.1);
                let (start_chart, end_chart, start, end) = if lex_a_first {
                    (a, b, va, vb)
                } else {
                    (b, a, vb, va)
                };
                let key = EdgeKey::Cut { band, piece, plane };
                let charts = (start_chart, end_chart);
                let ends = (start, end);
                let id = if let Some(cylinder) = &cylinder {
                    self.ensure_cut_arc(band, piece, plane, cylinder.radius(), charts, ends)?
                } else if let Some(surface) = &surface {
                    self.ensure_cut(band, piece, plane, charts, ends, surface)?
                } else {
                    return Err(bad("a thread ribbon has no surface"));
                };
                (key, id)
            };
            let record = self.edges[&key];
            let forward = if record.start == va && record.end == vb {
                true
            } else if record.start == vb && record.end == va {
                false
            } else {
                return Err(bad(
                    "the helical thread surface did not meet itself along a shared edge",
                ));
            };
            self.register_plane_key(key, edge)?;
            steps.push(OrientedEdge { edge, forward });
        }
        let same_sense = !spec.internal;
        let mut wire = steps;
        if !same_sense {
            wire.reverse();
            for step in &mut wire {
                step.forward = !step.forward;
            }
        }
        let (surface_kind, domain) = if let Some(cylinder) = cylinder {
            let chart: Vec<(f64, f64)> = polygon
                .iter()
                .map(|&(u, v)| (spec.turn_angle + TAU * u, chart_z(spec, band, c0, c1, u, v)))
                .collect();
            (
                FaceSurface::Cylinder(cylinder),
                FaceDomain::Trimmed { loops: vec![chart] },
            )
        } else if let Some(surface) = surface {
            let domain = if is_full_square(&polygon) {
                FaceDomain::Rectangle {
                    u0: 0.0,
                    u1: 1.0,
                    v0: 0.0,
                    v1: 1.0,
                }
            } else {
                FaceDomain::Trimmed {
                    loops: vec![polygon],
                }
            };
            (FaceSurface::BSpline(surface), domain)
        } else {
            return Err(bad("a thread ribbon has no surface"));
        };
        let face = self.builder.add_face(
            surface_kind,
            domain,
            same_sense,
            vec![Wire {
                outer: true,
                kind: WireKind::Edges(wire),
            }],
        );
        self.faces.push(face);
        Ok(())
    }
}

struct PlaneLoop {
    steps: Vec<OrientedEdge>,
}

struct LoopSplit {
    groove: Vec<OrientedEdge>,
    crest: Vec<OrientedEdge>,
    theta0: f64,
    width: f64,
}

impl ThreadBuilder<'_> {
    fn step_start(&self, step: OrientedEdge) -> VertexId {
        let edge = self.builder.shape().edge(step.edge);
        if step.forward { edge.start } else { edge.end }
    }

    fn step_end(&self, step: OrientedEdge) -> VertexId {
        let edge = self.builder.shape().edge(step.edge);
        if step.forward { edge.end } else { edge.start }
    }

    fn plane_loop(&self, plane: PlaneMark) -> Result<PlaneLoop, ShapeError> {
        let shape = self.builder.shape();
        let mut adjacency: HashMap<VertexId, Vec<(EdgeId, VertexId)>> = HashMap::new();
        let edge_ids = &self.plane_edges[plane.index()];
        if edge_ids.is_empty() {
            return Err(bad("the thread surface did not meet an end plane"));
        }
        for &edge_id in edge_ids {
            let edge = shape.edge(edge_id);
            if edge.start == edge.end {
                return Err(bad("a thread end loop has a closed edge with no vertex"));
            }
            adjacency
                .entry(edge.start)
                .or_default()
                .push((edge_id, edge.end));
            adjacency
                .entry(edge.end)
                .or_default()
                .push((edge_id, edge.start));
        }
        for uses in adjacency.values() {
            if uses.len() != 2 {
                return Err(bad(
                    "the thread surface did not meet an end plane in one clean closed loop",
                ));
            }
        }
        let start = *adjacency
            .keys()
            .min()
            .ok_or_else(|| bad("the thread end loop is empty"))?;
        let mut steps = Vec::with_capacity(edge_ids.len());
        let mut current = start;
        let mut previous_edge: Option<EdgeId> = None;
        loop {
            let choices = &adjacency[&current];
            let (edge_id, next) = match previous_edge {
                Some(previous) => *choices
                    .iter()
                    .find(|(candidate, _)| *candidate != previous)
                    .ok_or_else(|| bad("the thread end loop stops before it closes"))?,
                None => choices[0],
            };
            let edge = shape.edge(edge_id);
            let forward = edge.start == current;
            steps.push(OrientedEdge {
                edge: edge_id,
                forward,
            });
            current = next;
            previous_edge = Some(edge_id);
            if current == start {
                break;
            }
            if steps.len() > edge_ids.len() {
                return Err(bad("the thread end loop does not close"));
            }
        }
        if steps.len() != edge_ids.len() {
            return Err(bad("the thread end plane has more than one boundary loop"));
        }
        let mut area = 0.0;
        let mut points = Vec::with_capacity(steps.len());
        for step in &steps {
            let point = shape.vertex(self.step_start(*step)).point;
            let (x, y) = self.spec.local_xy(point);
            points.push((x, y));
        }
        for index in 0..points.len() {
            let a = points[index];
            let b = points[(index + 1) % points.len()];
            area += a.0 * b.1 - b.0 * a.1;
        }
        let mut loop_steps = steps;
        if area < 0.0 {
            loop_steps = reverse_steps(&loop_steps);
        }
        Ok(PlaneLoop { steps: loop_steps })
    }

    fn split_loop(&self, loop_: &PlaneLoop) -> Result<LoopSplit, ShapeError> {
        let steps = &loop_.steps;
        let count = steps.len();
        let flags: Vec<bool> = steps
            .iter()
            .map(|step| !self.crest_edges.contains(&step.edge))
            .collect();
        let groove_count = flags.iter().filter(|flag| **flag).count();
        if groove_count == 0 || groove_count == count {
            return Err(bad(
                "the thread end plane does not show one groove opening and one crest",
            ));
        }
        let start = (0..count)
            .find(|&index| flags[index] && !flags[(index + count - 1) % count])
            .ok_or_else(|| bad("the thread groove on an end plane is not one arc"))?;
        let mut groove = Vec::with_capacity(groove_count);
        for offset in 0..groove_count {
            groove.push(steps[(start + offset) % count]);
        }
        let mut crest = Vec::with_capacity(count - groove_count);
        for offset in groove_count..count {
            crest.push(steps[(start + offset) % count]);
        }
        let first_vertex = self.step_start(groove[0]);
        let first_point = self.spec.local_xy(self.builder.point_of(first_vertex));
        let mut theta0 = first_point.1.atan2(first_point.0);
        if theta0 < 0.0 {
            theta0 += TAU;
        }
        // A partial thread is rotated so the groove opening starts at local
        // angle zero; the crest corner comes from an interpolated B-spline
        // circle and misses zero by a few nanoradians. Snap it, or the arc
        // split at the turn boundary makes a sliver edge whose vertices merge.
        let angular_tolerance = 1e-6;
        if theta0 <= angular_tolerance || theta0 >= TAU - angular_tolerance {
            theta0 = 0.0;
        }
        let width = TAU * 2.0 * self.spec.half_width;
        Ok(LoopSplit {
            groove,
            crest,
            theta0,
            width,
        })
    }

    fn dense_steps(
        &self,
        steps: &[OrientedEdge],
        per_edge: usize,
    ) -> Result<Vec<(f64, f64)>, ShapeError> {
        let shape = self.builder.shape();
        let mut points: Vec<(f64, f64)> = Vec::new();
        for step in steps {
            let edge = shape.edge(step.edge);
            let (t0, t1) = if step.forward {
                (edge.first, edge.last)
            } else {
                (edge.last, edge.first)
            };
            for index in 0..per_edge {
                let t = t0 + (t1 - t0) * index as f64 / per_edge as f64;
                let point = edge.curve.point(t)?;
                let xy = self.spec.local_xy(point);
                let duplicate = points.last().is_some_and(|last| {
                    (last.0 - xy.0).abs() <= 1e-11 && (last.1 - xy.1).abs() <= 1e-11
                });
                if !duplicate {
                    points.push(xy);
                }
            }
        }
        while points.len() >= 2 {
            let first = points[0];
            let last = points[points.len() - 1];
            if (first.0 - last.0).abs() <= 1e-11 && (first.1 - last.1).abs() <= 1e-11 {
                points.pop();
            } else {
                break;
            }
        }
        Ok(points)
    }

    fn dense_signed_area(&self, steps: &[OrientedEdge]) -> Result<f64, ShapeError> {
        let points = self.dense_steps(steps, 8)?;
        if points.len() < 3 {
            return Err(bad("a thread end loop encloses no area"));
        }
        let mut twice = 0.0;
        for index in 0..points.len() {
            let a = points[index];
            let b = points[(index + 1) % points.len()];
            twice += a.0 * b.1 - b.0 * a.1;
        }
        Ok(0.5 * twice)
    }

    fn plane_frame(&self, z: f64) -> Result<Frame, ShapeError> {
        let origin = self.spec.frame.point(0.0, 0.0, z);
        Ok(Frame::with_x(
            origin,
            self.spec.frame.z(),
            self.spec.frame.x(),
        )?)
    }

    fn full_circle_edge(&mut self, radius: f64, z: f64) -> Result<EdgeId, ShapeError> {
        let z = if z == 0.0 { 0.0 } else { z };
        let key = (radius.to_bits(), z.to_bits());
        if let Some(&id) = self.circles.get(&key) {
            return Ok(id);
        }
        let frame = self.plane_frame(z)?;
        let curve = Circle::new(frame, radius)?;
        let point = curve.point(0.0)?;
        let vertex = self.vertex(point);
        let id = self
            .builder
            .add_edge(EdgeCurve::Circle(curve), 0.0, TAU, vertex, vertex);
        self.circles.insert(key, id);
        Ok(id)
    }

    fn circle_dense(&self, radius: f64) -> Vec<(f64, f64)> {
        let count = 128;
        (0..count)
            .map(|index| {
                let angle = TAU * index as f64 / count as f64;
                (radius * angle.cos(), radius * angle.sin())
            })
            .collect()
    }

    fn circle_arc_steps(
        &mut self,
        radius: f64,
        z: f64,
        theta0: f64,
        theta1: f64,
    ) -> Result<Vec<OrientedEdge>, ShapeError> {
        let frame = self.plane_frame(z)?;
        let mut bounds = vec![theta0];
        let mut multiple = (theta0 / TAU).floor() as i64 + 1;
        while (multiple as f64) * TAU < theta1 - 1e-12 {
            bounds.push(multiple as f64 * TAU);
            multiple += 1;
        }
        bounds.push(theta1);
        let mut steps = Vec::new();
        for pair in bounds.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if b - a <= 1e-9 {
                continue;
            }
            let curve = Circle::new(frame, radius)?;
            let start = self.vertex(curve.point(a)?);
            let end = self.vertex(curve.point(b)?);
            let id = self
                .builder
                .add_edge(EdgeCurve::Circle(curve), a, b, start, end);
            steps.push(OrientedEdge {
                edge: id,
                forward: true,
            });
        }
        Ok(steps)
    }

    fn circle_chain_with_arc(
        &self,
        crest: &[OrientedEdge],
        arc: &[OrientedEdge],
        radius: f64,
        z: f64,
    ) -> Result<Vec<OrientedEdge>, ShapeError> {
        let mut chain = crest.to_vec();
        chain.extend_from_slice(arc);
        if chain.is_empty() {
            return Err(bad("the thread end circle has no boundary"));
        }
        let scale = 1.0 + self.spec.radius + self.spec.height;
        let seam = self.spec.local_world(radius, 0.0, z);
        let index = chain
            .iter()
            .position(|step| {
                let point = self.builder.point_of(self.step_start(*step));
                point.distance(seam) <= 1e-8 * scale
            })
            .ok_or_else(|| bad("the thread end circle does not pass through its seam"))?;
        let mut rotated = chain;
        rotated.rotate_left(index);
        let first = self.step_start(rotated[0]);
        let last = self.step_end(rotated[rotated.len() - 1]);
        if first != last {
            return Err(bad("the thread end circle does not close at its seam"));
        }
        Ok(rotated)
    }
}

fn reverse_steps(steps: &[OrientedEdge]) -> Vec<OrientedEdge> {
    steps
        .iter()
        .rev()
        .map(|step| OrientedEdge {
            edge: step.edge,
            forward: !step.forward,
        })
        .collect()
}

fn reverse_points(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    points.iter().rev().copied().collect()
}

fn flip_step(step: OrientedEdge) -> OrientedEdge {
    OrientedEdge {
        edge: step.edge,
        forward: !step.forward,
    }
}

impl ThreadBuilder<'_> {
    fn add_plane_face(
        &mut self,
        z: f64,
        same_sense: bool,
        domain: FaceDomain,
        wires: Vec<Wire>,
    ) -> Result<(), ShapeError> {
        let frame = self.plane_frame(z)?;
        let face = self.builder.add_face(
            FaceSurface::Plane(Plane::new(frame)),
            domain,
            same_sense,
            wires,
        );
        self.faces.push(face);
        Ok(())
    }

    fn add_wavy_disk(
        &mut self,
        plane: PlaneMark,
        loop_: &PlaneLoop,
        top: bool,
    ) -> Result<(), ShapeError> {
        let z = plane.z(self.spec);
        let dense = self.dense_steps(&loop_.steps, 24)?;
        if dense.len() < 3 {
            return Err(bad("a thread end cap encloses no area"));
        }
        let wire_steps = if top {
            loop_.steps.clone()
        } else {
            reverse_steps(&loop_.steps)
        };
        let domain = FaceDomain::Trimmed { loops: vec![dense] };
        self.add_plane_face(
            z,
            top,
            domain,
            vec![Wire {
                outer: true,
                kind: WireKind::Edges(wire_steps),
            }],
        )
    }

    fn add_wavy_annulus(
        &mut self,
        plane: PlaneMark,
        loop_: &PlaneLoop,
        outer_radius: f64,
        top: bool,
    ) -> Result<(), ShapeError> {
        let z = plane.z(self.spec);
        let inner_dense = self.dense_steps(&loop_.steps, 24)?;
        if inner_dense.len() < 3 {
            return Err(bad("a thread end annulus has no inner opening"));
        }
        let outer_circle = self.full_circle_edge(outer_radius, z)?;
        let outer_dense = self.circle_dense(outer_radius);
        let domain = FaceDomain::Trimmed {
            loops: vec![outer_dense, reverse_points(&inner_dense)],
        };
        let inner_steps = if top {
            reverse_steps(&loop_.steps)
        } else {
            loop_.steps.clone()
        };
        let outer_wire = Wire {
            outer: true,
            kind: WireKind::Edges(vec![OrientedEdge {
                edge: outer_circle,
                forward: top,
            }]),
        };
        let inner_wire = Wire {
            outer: false,
            kind: WireKind::Edges(inner_steps),
        };
        self.add_plane_face(z, top, domain, vec![outer_wire, inner_wire])
    }

    fn add_top_disk(&mut self, z: f64, radius: f64) -> Result<(), ShapeError> {
        let circle = self.full_circle_edge(radius, z)?;
        self.add_plane_face(
            z,
            true,
            FaceDomain::Disk { radius },
            vec![Wire {
                outer: true,
                kind: WireKind::Edges(vec![OrientedEdge {
                    edge: circle,
                    forward: true,
                }]),
            }],
        )
    }

    fn add_plain_annulus(&mut self, z: f64, inner: f64, outer: f64) -> Result<(), ShapeError> {
        let outer_circle = self.full_circle_edge(outer, z)?;
        let inner_circle = self.full_circle_edge(inner, z)?;
        self.add_plane_face(
            z,
            true,
            FaceDomain::Annulus { inner, outer },
            vec![
                Wire {
                    outer: true,
                    kind: WireKind::Edges(vec![OrientedEdge {
                        edge: outer_circle,
                        forward: true,
                    }]),
                },
                Wire {
                    outer: false,
                    kind: WireKind::Edges(vec![OrientedEdge {
                        edge: inner_circle,
                        forward: false,
                    }]),
                },
            ],
        )
    }

    fn add_full_outer_cylinder(&mut self, height: f64, radius: f64) -> Result<(), ShapeError> {
        let bottom = self.full_circle_edge(radius, 0.0)?;
        let top = self.full_circle_edge(radius, height)?;
        let bottom_vertex = self.builder.shape().edge(bottom).start;
        let top_vertex = self.builder.shape().edge(top).start;
        let seam = self.builder.line_between(bottom_vertex, top_vertex)?;
        let seam_forward = self.builder.shape().edge(seam).start == bottom_vertex;
        let seam_step = OrientedEdge {
            edge: seam,
            forward: seam_forward,
        };
        let wire = vec![
            OrientedEdge {
                edge: bottom,
                forward: true,
            },
            seam_step,
            OrientedEdge {
                edge: top,
                forward: false,
            },
            flip_step(seam_step),
        ];
        let surface = Cylinder::new(self.spec.frame, radius)?;
        let face = self.builder.add_face(
            FaceSurface::Cylinder(surface),
            FaceDomain::Rectangle {
                u0: 0.0,
                u1: TAU,
                v0: 0.0,
                v1: height,
            },
            true,
            vec![Wire {
                outer: true,
                kind: WireKind::Edges(wire),
            }],
        );
        self.faces.push(face);
        Ok(())
    }

    fn add_partial_outer_cylinder(
        &mut self,
        low: f64,
        high: f64,
        radius: f64,
        chain: &[OrientedEdge],
    ) -> Result<(), ShapeError> {
        if chain.is_empty() {
            return Err(bad(
                "the plain cylinder below the thread has no bottom edge",
            ));
        }
        let bottom_vertex = self.step_start(chain[0]);
        if self.step_end(chain[chain.len() - 1]) != bottom_vertex {
            return Err(bad("the thread end circle does not close at the seam"));
        }
        let top = self.full_circle_edge(radius, high)?;
        let top_vertex = self.builder.shape().edge(top).start;
        let seam = self.builder.line_between(bottom_vertex, top_vertex)?;
        let seam_forward = self.builder.shape().edge(seam).start == bottom_vertex;
        let seam_step = OrientedEdge {
            edge: seam,
            forward: seam_forward,
        };
        let mut wire = chain.to_vec();
        wire.push(seam_step);
        wire.push(OrientedEdge {
            edge: top,
            forward: false,
        });
        wire.push(flip_step(seam_step));
        let surface = Cylinder::new(self.spec.frame, radius)?;
        let face = self.builder.add_face(
            FaceSurface::Cylinder(surface),
            FaceDomain::Rectangle {
                u0: 0.0,
                u1: TAU,
                v0: low,
                v1: high,
            },
            true,
            vec![Wire {
                outer: true,
                kind: WireKind::Edges(wire),
            }],
        );
        self.faces.push(face);
        Ok(())
    }

    fn add_partial_bore_cylinder(
        &mut self,
        low: f64,
        high: f64,
        radius: f64,
        chain: &[OrientedEdge],
    ) -> Result<(), ShapeError> {
        if chain.is_empty() {
            return Err(bad("the plain bore above the thread has no bottom edge"));
        }
        let bottom_vertex = self.step_start(chain[0]);
        if self.step_end(chain[chain.len() - 1]) != bottom_vertex {
            return Err(bad("the thread end circle does not close at the seam"));
        }
        let top = self.full_circle_edge(radius, high)?;
        let top_vertex = self.builder.shape().edge(top).start;
        let seam = self.builder.line_between(bottom_vertex, top_vertex)?;
        let seam_forward = self.builder.shape().edge(seam).start == bottom_vertex;
        let seam_step = OrientedEdge {
            edge: seam,
            forward: seam_forward,
        };
        let mut wire = vec![
            seam_step,
            OrientedEdge {
                edge: top,
                forward: true,
            },
            flip_step(seam_step),
        ];
        wire.extend(reverse_steps(chain));
        let surface = Cylinder::new(self.spec.frame, radius)?;
        let face = self.builder.add_face(
            FaceSurface::Cylinder(surface),
            FaceDomain::Rectangle {
                u0: 0.0,
                u1: TAU,
                v0: low,
                v1: high,
            },
            false,
            vec![Wire {
                outer: true,
                kind: WireKind::Edges(wire),
            }],
        );
        self.faces.push(face);
        Ok(())
    }

    fn add_shoulder(
        &mut self,
        plane: PlaneMark,
        split: &LoopSplit,
        arc: &[OrientedEdge],
        internal: bool,
    ) -> Result<(), ShapeError> {
        let mut positive = if internal {
            let mut steps = split.groove.clone();
            steps.extend(reverse_steps(arc));
            steps
        } else {
            let mut steps = arc.to_vec();
            steps.extend(reverse_steps(&split.groove));
            steps
        };
        let area = self.dense_signed_area(&positive)?;
        if area < 0.0 {
            positive = reverse_steps(&positive);
        }
        if area.abs() <= 1e-16 {
            return Err(bad("a thread shoulder encloses no area"));
        }
        let dense = self.dense_steps(&positive, 24)?;
        if dense.len() < 3 {
            return Err(bad("a thread shoulder encloses no area"));
        }
        let domain = FaceDomain::Trimmed { loops: vec![dense] };
        let wire = reverse_steps(&positive);
        self.add_plane_face(
            plane.z(self.spec),
            false,
            domain,
            vec![Wire {
                outer: true,
                kind: WireKind::Edges(wire),
            }],
        )
    }

    fn build_finishing(&mut self) -> Result<(), ShapeError> {
        let spec = self.spec;
        let bottom_loop = self.plane_loop(PlaneMark::Bottom)?;
        let top_loop = self.plane_loop(PlaneMark::Top)?;
        let full = (spec.length - spec.height).abs() <= 1e-9 * (1.0 + spec.height);
        if !spec.internal {
            self.add_wavy_disk(PlaneMark::Bottom, &bottom_loop, false)?;
            if full {
                self.add_wavy_disk(PlaneMark::Top, &top_loop, true)?;
            } else {
                let split = self.split_loop(&top_loop)?;
                let arc = self.circle_arc_steps(
                    spec.radius,
                    spec.length,
                    split.theta0,
                    split.theta0 + split.width,
                )?;
                self.add_shoulder(PlaneMark::Top, &split, &arc, false)?;
                self.add_top_disk(spec.height, spec.radius)?;
                let chain =
                    self.circle_chain_with_arc(&split.crest, &arc, spec.radius, spec.length)?;
                self.add_partial_outer_cylinder(spec.length, spec.height, spec.radius, &chain)?;
            }
        } else {
            let outer = spec
                .outer
                .ok_or_else(|| bad("an internal thread needs an outer radius"))?;
            self.add_full_outer_cylinder(spec.height, outer)?;
            if full {
                self.add_wavy_annulus(PlaneMark::Bottom, &bottom_loop, outer, false)?;
                self.add_wavy_annulus(PlaneMark::Top, &top_loop, outer, true)?;
            } else {
                let split = self.split_loop(&top_loop)?;
                let arc = self.circle_arc_steps(
                    spec.radius,
                    spec.length,
                    split.theta0,
                    split.theta0 + split.width,
                )?;
                self.add_wavy_annulus(PlaneMark::Bottom, &bottom_loop, outer, false)?;
                self.add_plain_annulus(spec.height, spec.radius, outer)?;
                self.add_shoulder(PlaneMark::Top, &split, &arc, true)?;
                let chain =
                    self.circle_chain_with_arc(&split.crest, &arc, spec.radius, spec.length)?;
                self.add_partial_bore_cylinder(spec.length, spec.height, spec.radius, &chain)?;
            }
        }
        Ok(())
    }
}
