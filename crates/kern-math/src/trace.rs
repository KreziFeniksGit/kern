//! Seeds and Newton refinement for a numeric surface/surface trace.
//!
//! Ported from the meaning of OCCT `src/IntPatch/IntPatch_PrmPrmIntersection.hxx`
//! and `src/IntPatch/IntPatch_CurvIntSurf.hxx` (tag V7_8_1): a transverse
//! meeting of two surfaces is a curve, and a point of that curve is a solution
//! of `S1(u1, v1) = S2(u2, v2)` found by Newton's method. Changed for Rust on
//! 2026-12-15: the seeds are a grid in both parameter spaces, every seed is
//! pulled onto the intersection to `TRACE_TOLERANCE`, and the sine of the angle
//! between the two normals is carried with the point, so that a crossing and a
//! tangency are told apart instead of being treated as the same thing.
//!
//! A point of the phase-5 sampling contract only has to be within `CONFUSION`
//! of both surfaces. A traced point has to be within `TRACE_TOLERANCE`, a
//! thousand times tighter, because the polyline through these points becomes
//! the edge of a solid: an error here is a gap in the exported shape.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::f64::consts::TAU;

use crate::CONFUSION;
use crate::error::MathError;
use crate::intersect::{SurfaceRef, SurfaceSurfaceHit, polish_surfaces_within, seeds, surface_box};
use crate::vec::Vec3;

/// How far a traced point may be from either surface.
pub const TRACE_TOLERANCE: f64 = 1e-10;

/// The sine of the angle between the two normals at or below which the
/// surfaces touch instead of crossing: there is no direction to march in.
///
/// A tangency is reached, not avoided, by the Newton solve: the distance is
/// quadratic in the distance from the touch, so it stops within `1e-15` of
/// zero while the normal angle is still around `1e-7`. A crossing that is
/// within `1e-4` of parallel is refused as well: an angle that small is not
/// a usable marching direction, and a refusal is honest where a guessed
/// direction is not.
pub const TANGENT_SINE: f64 = 1e-4;

/// How many seed parameters one smooth piece of one parameter direction gets.
const TRACE_SEEDS: usize = 24;

/// Two seeds closer than this fraction of the pair's size are one seed.
const SEED_MERGE: f64 = 1e-3;

/// One marching step, as a fraction of the pair's size.
const TRACE_STEP: f64 = 1.0 / 48.0;

/// How many steps one chain may take before it is called unbounded.
const MAX_CHAIN_STEPS: usize = 2048;

/// How many times one step may be halved before the tracer gives up.
const MAX_STEP_HALVINGS: usize = 12;

/// The largest turn of the intersection tangent one step may make, in radians.
///
/// The chord between two traced points then leaves the true curve by at most a
/// small fraction of the step, which keeps the polyline dense enough for the
/// edge writer even when the pair is much larger than the circle it traces.
const MAX_TURN: f64 = 0.05;

/// The most chains one pair may produce before the tracer refuses the pair.
const MAX_CHAINS: usize = 64;

/// The most traced points one pair may produce before it is refused.
const MAX_TRACED_POINTS: usize = 65536;

/// One closed piece of the intersection: the polyline the tracer walked, with
/// the first point repeated at the end when the walk came back to it.
#[derive(Debug, Clone, PartialEq)]
pub struct Chain {
    /// The traced points in walk order; `points[0] == points[last]` when the
    /// chain is closed.
    pub points: Vec<TracePoint>,
    /// Whether the walk returned to its start.
    pub closed: bool,
}

impl Chain {
    /// The number of line segments in the polyline.
    pub fn segments(&self) -> usize {
        self.points.len().saturating_sub(1)
    }

    /// The length of the polyline.
    pub fn length(&self) -> f64 {
        self.points
            .windows(2)
            .fold(0.0, |sum, pair| sum + pair[0].point.distance(pair[1].point))
    }
}

/// One point where two surfaces meet, with both parameter pairs and the
/// tangency measure.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TracePoint {
    /// The common point.
    pub point: Vec3,
    /// First parameter on the first surface.
    pub u1: f64,
    /// Second parameter on the first surface.
    pub v1: f64,
    /// First parameter on the second surface.
    pub u2: f64,
    /// Second parameter on the second surface.
    pub v2: f64,
    /// The sine of the angle between the two unit normals: zero where the
    /// surfaces are tangent, `1` where they cross at a right angle.
    pub sine: f64,
}

impl TracePoint {
    /// Whether the two surfaces touch here instead of crossing.
    pub fn tangent(&self) -> bool {
        self.sine <= TANGENT_SINE
    }

    /// Whether the two surfaces cross here and the trace has a direction.
    pub fn crossing(&self) -> bool {
        !self.tangent()
    }
}

/// Why a seed could not be produced.
#[derive(Debug, Clone, PartialEq)]
pub enum TraceError {
    /// A surface refused a point or a derivative.
    Math(MathError),
    /// The seed grid met the other surface everywhere it was sampled: the
    /// two surfaces share a region and there is no curve to trace.
    Coincident,
    /// No grid seed reached the intersection.
    NoSeed,
    /// The trace met a place where the surfaces are tangent, or where the
    /// corrector could not follow: a blind spot with no marching direction.
    BlindSpot(Vec3),
    /// The curve did not come back to its start within the step budget: it is
    /// not a bounded closed curve, so the numeric tracer will not claim it.
    Unbounded,
    /// The pair needed more chains or more points than the tracer's budget.
    /// It is refused whole, like a blind spot: a partial answer would be a
    /// partial curve.
    TooManyPoints,
}

impl From<MathError> for TraceError {
    fn from(error: MathError) -> Self {
        Self::Math(error)
    }
}

impl std::fmt::Display for TraceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Math(error) => write!(f, "math: {error}"),
            Self::Coincident => write!(f, "the two surfaces share a region"),
            Self::NoSeed => write!(f, "no seed reached the intersection"),
            Self::BlindSpot(point) => {
                write!(f, "the surfaces are tangent near {point:?}")
            }
            Self::Unbounded => write!(f, "the intersection did not close"),
            Self::TooManyPoints => write!(f, "the intersection exceeds the trace budget"),
        }
    }
}

impl std::error::Error for TraceError {}

/// A parameter box for each surface, wide enough for the other one, and the
/// size of the pair.
struct Boxes {
    a: ((f64, f64), (f64, f64)),
    b: ((f64, f64), (f64, f64)),
    scale: f64,
}

fn boxes(a: SurfaceRef<'_>, b: SurfaceRef<'_>) -> Result<Boxes, MathError> {
    let (center_a, radius_a) = a.extent()?;
    let (center_b, radius_b) = b.extent()?;
    let scale = radius_a.max(radius_b).max(1.0);
    Ok(Boxes {
        a: surface_box(a, center_b, scale),
        b: surface_box(b, center_a, scale),
        scale,
    })
}

/// The unit normal at `(u, v)`, or `None` at a degenerate point.
fn normal_at(surface: SurfaceRef<'_>, u: f64, v: f64) -> Result<Option<Vec3>, MathError> {
    surface.normal(u, v)
}

/// Build a traced point from a polished hit.
fn traced_point(
    a: SurfaceRef<'_>,
    b: SurfaceRef<'_>,
    hit: SurfaceSurfaceHit,
) -> Result<TracePoint, MathError> {
    let first = a.normal(hit.u1, hit.v1)?;
    let second = b.normal(hit.u2, hit.v2)?;
    // A degenerate normal is not a crossing: it is reported as a tangency so
    // the caller refuses the curve instead of marching into a blind spot.
    let sine = match (first, second) {
        (Some(first), Some(second)) => first.cross(second).norm(),
        _ => 0.0,
    };
    Ok(TracePoint {
        point: hit.point,
        u1: hit.u1,
        v1: hit.v1,
        u2: hit.u2,
        v2: hit.v2,
        sine,
    })
}

/// Pull one starting parameter pair onto the intersection, to
/// `TRACE_TOLERANCE`.
///
/// `start` is `[u1, v1, u2, v2]`; the second pair is the projection of the
/// first pair's point onto the second surface when a caller has nothing
/// better. `None` means the seed did not reach the intersection: a tangency
/// usually still reaches it (slowly), a seed far from any meeting does not.
pub fn refine_point(
    a: SurfaceRef<'_>,
    b: SurfaceRef<'_>,
    start: [f64; 4],
) -> Result<Option<TracePoint>, TraceError> {
    let boxed = boxes(a, b)?;
    let Some(hit) = polish_surfaces_within(a, b, boxed.a, boxed.b, start, TRACE_TOLERANCE)? else {
        return Ok(None);
    };
    Ok(Some(traced_point(a, b, hit)?))
}

/// A rectangular window of one surface's own `(u, v)` parameters: the region a
/// face actually occupies, in a form the tracer can compare against.
pub type UvWindow = ((f64, f64), (f64, f64));

/// How far outside a window a parameter may sit and still count as on the
/// face: the solver often lands a rounding error past the edge of a face.
const WINDOW_PAD: f64 = 1e-9;

/// Whether `(u, v)` is inside `window`, with a rounding allowance.
///
/// A window that covers a whole turn may have been unwound past the seam to
/// chart a face whose loops were: raw projections always land in
/// `(-pi, pi]`, so such an angle is compared in the window's own turn. A
/// window narrower than a turn does not wrap: there its edges are real.
fn within(window: Option<UvWindow>, u: f64, v: f64, periodic: bool) -> bool {
    let Some(((u0, u1), (v0, v1))) = window else {
        return true;
    };
    let pad_u = WINDOW_PAD * (u1 - u0).abs().max(1.0);
    let pad_v = WINDOW_PAD * (v1 - v0).abs().max(1.0);
    let u = if periodic && u1 - u0 >= TAU - pad_u {
        u0 + (u - u0).rem_euclid(TAU)
    } else {
        u
    };
    u >= u0 - pad_u && u <= u1 + pad_u && v >= v0 - pad_v && v <= v1 + pad_v
}

/// Every distinct point of the intersection the seed grid reaches.
///
/// The grid is taken in both parameter spaces and each seed is pulled to
/// `TRACE_TOLERANCE`; the projection of a grid point of one surface onto the
/// other only supplies the starting pair. Points that land on the same place
/// merge, and the merged point keeps the smallest normal sine: if any reading
/// of a place says "tangent", the place is tangent.
pub fn seed_points(a: SurfaceRef<'_>, b: SurfaceRef<'_>) -> Result<Vec<TracePoint>, TraceError> {
    seed_points_within(a, b, None, None)
}

/// The seeds of a pair, sampled only where both faces actually live.
///
/// A window is the rectangle of one surface's `(u, v)` that one face occupies.
/// The supporting surfaces of two faces can meet far outside both faces — the
/// extension of a cone meets the extension of another cone or of a plane where
/// neither face exists — and a curve there is no boundary of any solid. A hit
/// outside either window is therefore not a seed, and the grid is walked over
/// the part of each face near the other one, falling back to the whole face
/// when that guess and the face do not overlap at all.
pub fn seed_points_within(
    a: SurfaceRef<'_>,
    b: SurfaceRef<'_>,
    window_a: Option<UvWindow>,
    window_b: Option<UvWindow>,
) -> Result<Vec<TracePoint>, TraceError> {
    let boxed = boxes(a, b)?;
    let merge = SEED_MERGE * boxed.scale;
    let clamp_a = clamp_box(boxed.a, window_a);
    let clamp_b = clamp_box(boxed.b, window_b);

    let mut out: Vec<TracePoint> = Vec::new();
    let mut tried = 0_usize;
    let mut already = 0_usize;
    let sides = [
        (a, b, boxed.a, true, window_a),
        (b, a, boxed.b, false, window_b),
    ];
    for (surface, other, box_uv, first_is_a, window) in sides {
        let Some(sample) = sample_box(box_uv, window) else {
            continue;
        };
        let us = seeds(sample.0, &surface.breaks_u(), TRACE_SEEDS);
        let vs = seeds(sample.1, &surface.breaks_v(), TRACE_SEEDS);
        for &u in &us {
            for &v in &vs {
                tried += 1;
                let point = surface.point(u, v)?;
                let on_other = other.project(point)?;
                if on_other.distance <= CONFUSION {
                    already += 1;
                }
                let start = if first_is_a {
                    [u, v, on_other.u, on_other.v]
                } else {
                    [on_other.u, on_other.v, u, v]
                };
                let Some(hit) =
                    polish_surfaces_within(a, b, clamp_a, clamp_b, start, TRACE_TOLERANCE)?
                else {
                    continue;
                };
                // `traced_point` always reports the first surface in `u1, v1`
                // and the second in `u2, v2`, whichever side the seed came
                // from, so the face windows are checked the same way twice.
                let seed = traced_point(a, b, hit)?;
                if !within(window_a, seed.u1, seed.v1, a.periodic().0)
                    || !within(window_b, seed.u2, seed.v2, b.periodic().0)
                {
                    continue;
                }
                push_seed(&mut out, seed, merge);
            }
        }
    }
    if tried > 0 && already * 10 >= 9 * tried {
        return Err(TraceError::Coincident);
    }
    if out.is_empty() {
        return Err(TraceError::NoSeed);
    }
    Ok(out)
}

/// The part of a parameter box that is inside a window, or `None` when they
/// are disjoint.
fn clip_box(
    box_uv: ((f64, f64), (f64, f64)),
    window: Option<UvWindow>,
) -> Option<((f64, f64), (f64, f64))> {
    let Some(window) = window else {
        return Some(box_uv);
    };
    let u = (box_uv.0.0.max(window.0.0), box_uv.0.1.min(window.0.1));
    let v = (box_uv.1.0.max(window.1.0), box_uv.1.1.min(window.1.1));
    if u.0 >= u.1 || v.0 >= v.1 {
        return None;
    }
    Some((u, v))
}

/// Where to put the sampling grid of one surface.
///
/// The box around the other surface is usually the denser place to look, but it
/// is only a guess from that surface's reference point: on a cone it can sit
/// beside the face entirely. When the guess misses the window, the window is
/// sampled instead, so a face is never left out of the search.
fn sample_box(
    box_uv: ((f64, f64), (f64, f64)),
    window: Option<UvWindow>,
) -> Option<((f64, f64), (f64, f64))> {
    match window {
        None => Some(box_uv),
        Some(window) => Some(clip_box(box_uv, Some(window)).unwrap_or(window)),
    }
}

/// The box a solve may move a parameter inside: the search box, widened to
/// hold the whole face window.
///
/// The solver clamps its steps to this box, so the window must be inside it or
/// a real meeting of the faces could be out of reach. It is deliberately not
/// narrowed to the window: a curve that runs off the edge of a face is clipped
/// later by the material test, and refusing it here would lose the part that
/// is on the face.
fn clamp_box(
    box_uv: ((f64, f64), (f64, f64)),
    window: Option<UvWindow>,
) -> ((f64, f64), (f64, f64)) {
    match window {
        None => box_uv,
        Some(((u0, u1), (v0, v1))) => (
            (box_uv.0.0.min(u0), box_uv.0.1.max(u1)),
            (box_uv.1.0.min(v0), box_uv.1.1.max(v1)),
        ),
    }
}

/// Add `point` unless the same place is already there; keep the smaller sine.
fn push_seed(out: &mut Vec<TracePoint>, point: TracePoint, merge: f64) {
    for known in out.iter_mut() {
        if known.point.distance(point.point) <= merge {
            if point.sine < known.sine {
                // Keep the parameters of the nearer-to-tangent reading too:
                // that is the reading that describes the blind spot.
                *known = point;
            }
            return;
        }
    }
    out.push(point);
}

/// The unit direction of the intersection at `point`: the cross product of the
/// two normals, or `None` where they are parallel.
fn tangent_at(
    a: SurfaceRef<'_>,
    b: SurfaceRef<'_>,
    point: &TracePoint,
) -> Result<Option<Vec3>, MathError> {
    let first = normal_at(a, point.u1, point.v1)?;
    let second = normal_at(b, point.u2, point.v2)?;
    Ok(match (first, second) {
        (Some(first), Some(second)) => first.cross(second).normalized(),
        _ => None,
    })
}

/// One marching step: predict `from + direction * step`, then pull the guess
/// onto both surfaces. The direction at the new point is returned with it.
///
/// The step is halved whenever the corrector fails, whether because the
/// Newton pull did not reach `TRACE_TOLERANCE`, because it landed somewhere
/// the predictor did not ask for, or because the tangent turned too sharply to
/// keep the chord close to the curve. A step that has to shrink past the
/// budget is a blind spot: the tracer refuses rather than take a step it
/// cannot check.
fn advance(
    a: SurfaceRef<'_>,
    b: SurfaceRef<'_>,
    boxed: &Boxes,
    from: &TracePoint,
    direction: Vec3,
    step: f64,
) -> Result<(TracePoint, Vec3), TraceError> {
    let mut length = step;
    for _ in 0..MAX_STEP_HALVINGS {
        let guess = from.point + direction * length;
        let one = a.project(guess)?;
        let two = b.project(guess)?;
        let start = [one.u, one.v, two.u, two.v];
        if let Some(hit) = polish_surfaces_within(a, b, boxed.a, boxed.b, start, TRACE_TOLERANCE)? {
            let point = traced_point(a, b, hit)?;
            // A tangency has no direction to march in.
            if point.tangent() {
                return Err(TraceError::BlindSpot(point.point));
            }
            let Some(next_direction) = tangent_at(a, b, &point)? else {
                return Err(TraceError::BlindSpot(point.point));
            };
            let moved = point.point.distance(from.point);
            let corrected = point.point.distance(guess);
            // The cross product has no sign of its own, so the turn is the
            // angle between the lines, not between oriented vectors.
            let turn = next_direction
                .cross(direction)
                .norm()
                .atan2(next_direction.dot(direction).abs());
            if moved >= 0.25 * length && corrected <= 0.5 * length && turn <= MAX_TURN {
                return Ok((point, next_direction));
            }
        }
        length *= 0.5;
    }
    Err(TraceError::BlindSpot(from.point))
}

/// Walk one chain from `seed`, following the intersection until it closes.
///
/// The first point is repeated at the end of a closed chain, exactly, so the
/// polyline is a loop in the parameter order the edge writer sees. Closure is
/// measured against the walk's own chords, not against the nominal step, so a
/// small loop inside a large pair still closes after one turn.
fn walk(
    a: SurfaceRef<'_>,
    b: SurfaceRef<'_>,
    boxed: &Boxes,
    seed: &TracePoint,
    seed_direction: Vec3,
    step: f64,
) -> Result<Chain, TraceError> {
    let mut direction = seed_direction;
    let mut points = vec![*seed];
    let mut point = *seed;
    let mut travelled = 0.0;
    let mut first_chord = 0.0;
    for _ in 0..MAX_CHAIN_STEPS {
        let (next, next_direction) = advance(a, b, boxed, &point, direction, step)?;
        let chord = point.point.distance(next.point);
        travelled += chord;
        if first_chord == 0.0 {
            first_chord = chord;
        }
        // Back at the start, having gone round: close the loop on the seed
        // itself rather than on the point that stopped a fraction short. Four
        // chords of travel rule out closing on the first few steps, and the
        // catch is one chord, so a nearby place on another branch cannot pass
        // for the start.
        if travelled >= 4.0 * first_chord && next.point.distance(seed.point) <= chord {
            points.push(*seed);
            return Ok(Chain {
                points,
                closed: true,
            });
        }
        // The cross product has no sign of its own: keep the walk going the
        // way it was going.
        direction = if next_direction.dot(direction) < 0.0 {
            next_direction * -1.0
        } else {
            next_direction
        };
        points.push(next);
        point = next;
    }
    Err(TraceError::Unbounded)
}

/// Where an open walk must stay: the two face windows it may not leave, and
/// whether each surface wraps its parameter, so a walk across the seam is not
/// taken for a walk off the face.
#[derive(Debug, Clone, Copy)]
struct Reach {
    windows: (Option<UvWindow>, Option<UvWindow>),
    periodic: (bool, bool),
}

/// Walk one open piece of an intersection from `seed` in one direction until
/// it leaves the faces.
///
/// A hyperbola where a plane parallel to a cone's axis cuts the cone is a real
/// boundary of a solid but it has two loose ends, not a loop: the closed walk
/// never returns to its start and would refuse the pair. The walk stops at the
/// first solved point outside either face window. The step past the edge is
/// wanted: it puts the place where the curve crosses the face boundary inside
/// the walked span, so the crossing splits the curve there instead of lying on
/// its end, and the stub past the edge is dropped later by the material test.
fn walk_open(
    a: SurfaceRef<'_>,
    b: SurfaceRef<'_>,
    boxed: &Boxes,
    seed: &TracePoint,
    seed_direction: Vec3,
    step: f64,
    reach: Reach,
) -> Result<Chain, TraceError> {
    let mut direction = seed_direction;
    let mut points = vec![*seed];
    let mut point = *seed;
    for _ in 0..MAX_CHAIN_STEPS {
        let (next, next_direction) = advance(a, b, boxed, &point, direction, step)?;
        points.push(next);
        if !within(reach.windows.0, next.u1, next.v1, reach.periodic.0)
            || !within(reach.windows.1, next.u2, next.v2, reach.periodic.1)
        {
            return Ok(Chain {
                points,
                closed: false,
            });
        }
        direction = if next_direction.dot(direction) < 0.0 {
            next_direction * -1.0
        } else {
            next_direction
        };
        point = next;
    }
    Err(TraceError::Unbounded)
}

/// Both directions of an open piece, joined at the seed.
///
/// An open piece has no loop to close on, so one seed only finds the half that
/// lies ahead of it. Walking back from the seed as well gives the whole piece
/// between its two loose ends, and a later seed on the same piece is then
/// covered instead of walking the same stretch again.
fn walk_open_chain(
    a: SurfaceRef<'_>,
    b: SurfaceRef<'_>,
    boxed: &Boxes,
    seed: &TracePoint,
    direction: Vec3,
    step: f64,
    reach: Reach,
) -> Result<Chain, TraceError> {
    let forward = walk_open(a, b, boxed, seed, direction, step, reach)?;
    let backward = walk_open(a, b, boxed, seed, direction * -1.0, step, reach)?;
    let mut points: Vec<TracePoint> = backward.points[1..].iter().rev().copied().collect();
    points.extend(forward.points);
    Ok(Chain {
        points,
        closed: false,
    })
}

/// A traced vertex, the marching direction through it, and how close a seed
/// has to be to count as already visited.
#[derive(Debug, Clone, Copy)]
struct Visited {
    point: Vec3,
    direction: Vec3,
    /// Half the longest chord of the chain this vertex belongs to: a seed on
    /// the same chain is at most that far from one of its vertices, and a
    /// separate branch is not swallowed whole just because the pair is large.
    reach: f64,
}

/// Trace every closed piece of the intersection through `seeds`.
///
/// A seed that lies on a chain already walked, with the same tangent, does not
/// start a second chain. A tangent seed means a blind spot, and a blind spot
/// anywhere is refused for the whole pair: a curve that stops short of it
/// would be a partial curve. The refusal is decided at the seeds, which sample
/// both parameter spaces; a tangency that the grid never lands near can in
/// principle be stepped over, and a pair that must not risk that is refused
/// whole rather than guessed at.
pub fn trace_chains(
    a: SurfaceRef<'_>,
    b: SurfaceRef<'_>,
    seeds: &[TracePoint],
) -> Result<Vec<Chain>, TraceError> {
    trace_chains_within(a, b, seeds, None, None)
}

/// `trace_chains` with the face windows the seeds were found in.
///
/// The windows widen the boxes the solver may move a parameter inside, so a
/// walk through a face window is never clamped out of it.
pub fn trace_chains_within(
    a: SurfaceRef<'_>,
    b: SurfaceRef<'_>,
    seeds: &[TracePoint],
    window_a: Option<UvWindow>,
    window_b: Option<UvWindow>,
) -> Result<Vec<Chain>, TraceError> {
    if seeds.is_empty() {
        return Err(TraceError::NoSeed);
    }
    if let Some(blind) = seeds.iter().find(|seed| seed.tangent()) {
        return Err(TraceError::BlindSpot(blind.point));
    }
    let search = boxes(a, b)?;
    let boxed = Boxes {
        a: clamp_box(search.a, window_a),
        b: clamp_box(search.b, window_b),
        scale: search.scale,
    };
    let step = TRACE_STEP * boxed.scale;
    let mut out: Vec<Chain> = Vec::new();
    let mut visited: Vec<Visited> = Vec::new();
    let mut traced = 0_usize;
    // Open pieces already walked, each vertex with the radius that covers a
    // seed sitting anywhere along the piece: a seed on the same hyperbola must
    // not walk it a second time, and the per-chord `reach` below is too small
    // for that because a seed can fall between two of its vertices.
    let mut open: Vec<(Vec3, f64)> = Vec::new();
    let reach = Reach {
        windows: (window_a, window_b),
        periodic: (a.periodic().0, b.periodic().0),
    };
    for seed in seeds {
        let Some(direction) = tangent_at(a, b, seed)? else {
            return Err(TraceError::BlindSpot(seed.point));
        };
        if open
            .iter()
            .any(|(point, reach)| point.distance(seed.point) <= *reach)
        {
            continue;
        }
        // A nearby vertex of another branch can have a different tangent: the
        // seed is only covered when both the place and the direction agree.
        let covered = visited.iter().any(|seen| {
            seen.point.distance(seed.point) <= seen.reach
                && seen.direction.dot(direction).abs() >= 0.99
        });
        if covered {
            continue;
        }
        let chain = match walk(a, b, &boxed, seed, direction, step) {
            Ok(chain) => chain,
            // A loop that never closes is not a broken trace when both faces
            // are bounded: it is an open piece of the intersection, such as a
            // hyperbola, and the part between the face windows is walked as an
            // open chain instead.
            Err(TraceError::Unbounded) if window_a.is_some() && window_b.is_some() => {
                let chain = walk_open_chain(a, b, &boxed, seed, direction, step, reach)?;
                let longest = chain.points.windows(2).fold(0.0_f64, |longest, pair| {
                    longest.max(pair[0].point.distance(pair[1].point))
                });
                let reach = longest.max(32.0 * TRACE_TOLERANCE);
                for point in &chain.points {
                    open.push((point.point, reach));
                }
                chain
            }
            Err(error) => return Err(error),
        };
        let longest = chain.points.windows(2).fold(0.0_f64, |longest, pair| {
            longest.max(pair[0].point.distance(pair[1].point))
        });
        let reach = (0.5 * longest).max(32.0 * TRACE_TOLERANCE);
        for pair in chain.points.windows(2) {
            let direction = (pair[1].point - pair[0].point).normalized();
            if let Some(direction) = direction {
                visited.push(Visited {
                    point: pair[0].point,
                    direction,
                    reach,
                });
            }
        }
        traced += chain.points.len();
        if out.len() >= MAX_CHAINS || traced > MAX_TRACED_POINTS {
            return Err(TraceError::TooManyPoints);
        }
        out.push(chain);
    }
    if out.is_empty() {
        return Err(TraceError::NoSeed);
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::elementary::{Cone, Cylinder, Frame, Plane, Sphere, Surface, Torus};
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI, SQRT_2};

    fn plane(z: f64) -> Surface {
        Surface::Plane(Plane::new(
            Frame::with_x(Vec3::new(0.0, 0.0, z), Vec3::Z, Vec3::X).unwrap(),
        ))
    }

    fn cone(half_angle: f64) -> Surface {
        Surface::Cone(Cone::new(Frame::IDENTITY, 0.0, half_angle).unwrap())
    }

    fn cylinder(frame: Frame, radius: f64) -> Surface {
        Surface::Cylinder(Cylinder::new(frame, radius).unwrap())
    }

    fn torus(major: f64, minor: f64) -> Surface {
        Surface::Torus(Torus::new(Frame::IDENTITY, major, minor).unwrap())
    }

    /// Every seed sits on both surfaces to `TRACE_TOLERANCE`.
    fn assert_on_both(points: &[TracePoint], a: &Surface, b: &Surface, minimum: usize) {
        assert!(
            points.len() >= minimum,
            "only {} seeds were found",
            points.len()
        );
        for point in points {
            let one = a.point(point.u1, point.v1).unwrap();
            let two = b.point(point.u2, point.v2).unwrap();
            assert!(
                point.point.distance(one) <= TRACE_TOLERANCE,
                "seed {:?} is {} from its first surface",
                point,
                point.point.distance(one)
            );
            assert!(
                point.point.distance(two) <= TRACE_TOLERANCE,
                "seed {:?} is {} from its second surface",
                point,
                point.point.distance(two)
            );
            assert!(
                point.sine.is_finite() && (0.0..=1.0 + 1e-12).contains(&point.sine),
                "sine {} is not an angle sine",
                point.sine
            );
        }
    }

    #[test]
    fn a_plane_cuts_a_cone_in_one_circle() {
        let cutting = plane(2.0);
        let cone = cone(FRAC_PI_4);
        let seeds = seed_points(
            SurfaceRef::Elementary(&cone),
            SurfaceRef::Elementary(&cutting),
        )
        .unwrap();
        assert_on_both(&seeds, &cone, &cutting, 8);
        for seed in &seeds {
            assert!((seed.point.z - 2.0).abs() <= 10.0 * TRACE_TOLERANCE);
            let radius = (seed.point.x * seed.point.x + seed.point.y * seed.point.y).sqrt();
            assert!(
                (radius - 2.0).abs() <= 10.0 * TRACE_TOLERANCE,
                "radius {radius}"
            );
            assert!(seed.crossing(), "a cut cone is a crossing, not a tangency");
        }
    }

    #[test]
    fn a_cylinder_cuts_a_cone_in_two_circles() {
        let tube = cylinder(Frame::IDENTITY, 2.0);
        let cone = cone(FRAC_PI_4);
        let seeds =
            seed_points(SurfaceRef::Elementary(&cone), SurfaceRef::Elementary(&tube)).unwrap();
        assert_on_both(&seeds, &cone, &tube, 8);
        let mut above = false;
        let mut below = false;
        for seed in &seeds {
            let radius = (seed.point.x * seed.point.x + seed.point.y * seed.point.y).sqrt();
            assert!(
                (radius - 2.0).abs() <= 10.0 * TRACE_TOLERANCE,
                "radius {radius}"
            );
            // The cone is a double nappe through its apex, so the cylinder at
            // radius 2 meets it in one circle at z = 2 and one at z = -2.
            if (seed.point.z - 2.0).abs() <= 10.0 * TRACE_TOLERANCE {
                above = true;
            } else if (seed.point.z + 2.0).abs() <= 10.0 * TRACE_TOLERANCE {
                below = true;
            } else {
                panic!("seed {:?} is on neither circle", seed.point);
            }
            assert!(seed.crossing());
        }
        assert!(above && below, "one of the two circles was missed");
    }

    #[test]
    fn a_plane_cuts_a_torus_in_two_circles() {
        let cutting = plane(0.0);
        let ring = torus(5.0, 1.0);
        let seeds = seed_points(
            SurfaceRef::Elementary(&ring),
            SurfaceRef::Elementary(&cutting),
        )
        .unwrap();
        assert_on_both(&seeds, &ring, &cutting, 4);
        let mut inner = false;
        let mut outer = false;
        for seed in &seeds {
            let radius = (seed.point.x * seed.point.x + seed.point.y * seed.point.y).sqrt();
            inner |= (radius - 4.0).abs() <= 10.0 * TRACE_TOLERANCE;
            outer |= (radius - 6.0).abs() <= 10.0 * TRACE_TOLERANCE;
            assert!(
                (radius - 4.0).abs() <= 10.0 * TRACE_TOLERANCE
                    || (radius - 6.0).abs() <= 10.0 * TRACE_TOLERANCE,
                "radius {radius}"
            );
            assert!(seed.crossing());
        }
        assert!(inner && outer, "one of the two circles was missed");
    }

    #[test]
    fn two_equal_tori_cross_and_touch_at_four_points() {
        // The same ring twice, the second turned onto the x axis. Their
        // intersection is a closed curve, and the tubes are tangent at
        // (0, 6, 0), (0, -6, 0), (0, 4, 0) and (0, -4, 0): the normals are
        // parallel there, so the curve has four blind spots even though the
        // rest of it crosses. A boolean on this pair would have to be
        // refused, and the seeds must show why.
        let ring = torus(5.0, 1.0);
        let turned = Surface::Torus(
            Torus::new(
                Frame::with_x(Vec3::ZERO, Vec3::X, Vec3::Z).unwrap(),
                5.0,
                1.0,
            )
            .unwrap(),
        );
        let seeds = seed_points(
            SurfaceRef::Elementary(&ring),
            SurfaceRef::Elementary(&turned),
        )
        .unwrap();
        assert_on_both(&seeds, &ring, &turned, 8);
        let tangencies = [
            Vec3::new(0.0, 6.0, 0.0),
            Vec3::new(0.0, -6.0, 0.0),
            Vec3::new(0.0, 4.0, 0.0),
            Vec3::new(0.0, -4.0, 0.0),
        ];
        let mut crossing = 0_usize;
        for seed in &seeds {
            let one = (seed.point.x * seed.point.x + seed.point.y * seed.point.y).sqrt();
            let two = (seed.point.y * seed.point.y + seed.point.z * seed.point.z).sqrt();
            assert!(
                (one - 5.0).abs() <= 1.0 + 10.0 * TRACE_TOLERANCE
                    && (two - 5.0).abs() <= 1.0 + 10.0 * TRACE_TOLERANCE,
                "seed {seed:?} is not in the tube of both"
            );
            if seed.crossing() {
                crossing += 1;
            }
        }
        assert!(crossing >= 8, "only {crossing} crossing seeds");
        // Every seed the grid calls tangent is one of the four touch points.
        let mut found = 0_usize;
        for seed in seeds.iter().filter(|seed| seed.tangent()) {
            assert!(
                tangencies
                    .iter()
                    .any(|point| seed.point.distance(*point) <= 1e-5),
                "seed {:?} is called tangent but is not a touch point",
                seed.point
            );
            found += 1;
        }
        assert!(found > 0, "the grid missed every tangency");
        // Given each touch point exactly, all four read as tangencies: the
        // grid does not have to be exhaustive for the measure to be right.
        for (u, v) in [
            (FRAC_PI_2, PI),
            (FRAC_PI_2, 0.0),
            (-FRAC_PI_2, PI),
            (-FRAC_PI_2, 0.0),
        ] {
            let start = ring.point(u, v).unwrap();
            let projection = turned.project_point(start).unwrap();
            let refined = refine_point(
                SurfaceRef::Elementary(&ring),
                SurfaceRef::Elementary(&turned),
                [u, v, projection.u, projection.v],
            )
            .unwrap()
            .expect("a touch point is on both surfaces");
            assert!(
                refined.tangent(),
                "the touch at {start:?} reads as a crossing, sine {}",
                refined.sine
            );
        }
    }

    #[test]
    fn skew_cylinders_cross() {
        let upright = cylinder(Frame::IDENTITY, 2.0);
        let leaning = cylinder(
            Frame::with_x(Vec3::new(3.0, 0.5, 1.0), Vec3::new(1.0, 1.0, 1.0), Vec3::X).unwrap(),
            1.5,
        );
        let seeds = seed_points(
            SurfaceRef::Elementary(&upright),
            SurfaceRef::Elementary(&leaning),
        )
        .unwrap();
        assert_on_both(&seeds, &upright, &leaning, 4);
        for seed in &seeds {
            let radius = (seed.point.x * seed.point.x + seed.point.y * seed.point.y).sqrt();
            assert!(
                (radius - 2.0).abs() <= 10.0 * TRACE_TOLERANCE,
                "radius {radius}"
            );
            assert!(seed.crossing());
        }
    }

    #[test]
    fn a_plane_that_grazes_a_torus_is_reported_tangent() {
        // z = minor radius: the plane touches the whole top circle and the
        // two normals are parallel along it. There is no direction to march
        // in, so every seed must say so.
        let cutting = plane(1.0);
        let ring = torus(5.0, 1.0);
        let seeds = seed_points(
            SurfaceRef::Elementary(&ring),
            SurfaceRef::Elementary(&cutting),
        )
        .unwrap();
        assert!(
            !seeds.is_empty(),
            "the grazing circle was not seeded at all"
        );
        assert_on_both(&seeds, &ring, &cutting, 1);
        for seed in &seeds {
            assert!(
                seed.tangent(),
                "seed {seed:?} is on the grazing circle but reads as a crossing"
            );
            let radius = (seed.point.x * seed.point.x + seed.point.y * seed.point.y).sqrt();
            assert!((radius - 5.0).abs() <= 1e-6, "radius {radius}");
        }
    }

    #[test]
    fn a_plane_one_thousandth_below_the_grazing_one_is_crossed() {
        // A small true crossing: the normals are close but not parallel, and
        // the trace must not call this a tangency.
        let cutting = plane(1.0 - 1e-3);
        let ring = torus(5.0, 1.0);
        let seeds = seed_points(
            SurfaceRef::Elementary(&ring),
            SurfaceRef::Elementary(&cutting),
        )
        .unwrap();
        assert_on_both(&seeds, &ring, &cutting, 4);
        for seed in &seeds {
            assert!(
                seed.crossing(),
                "a plane below the grazing one is a crossing, sine {}",
                seed.sine
            );
        }
    }

    #[test]
    fn a_cylinder_touching_a_cone_is_a_tangent_point_of_a_crossing_curve() {
        // Cone z = sqrt(x^2 + y^2) (45 degrees, apex at the origin) and the
        // cylinder of radius 1 whose axis runs along y through (0, 0, sqrt 2).
        // Their normals are parallel where the cone's generator at y = 0 is
        // tangent to the cylinder, at (sqrt(1/2), 0, sqrt(1/2)).
        let tube = cylinder(
            Frame::with_x(
                Vec3::new(0.0, 0.0, SQRT_2),
                Vec3::Y,
                Vec3::new(1.0, 0.0, -1.0),
            )
            .unwrap(),
            1.0,
        );
        let cone = cone(FRAC_PI_4);
        let point = Vec3::new(SQRT_2 / 2.0, 0.0, SQRT_2 / 2.0);
        // Parameters of the touching point on each surface: the cone's u is
        // the azimuth (0) and its v is the distance along the generator
        // (sqrt 2 / 2 / sin(45) = 1); the cylinder's u is 0 because its local
        // x points at the touch, and its v is the world y (0).
        let at_touch = refine_point(
            SurfaceRef::Elementary(&cone),
            SurfaceRef::Elementary(&tube),
            [0.0, 1.0, 0.0, 0.0],
        )
        .unwrap()
        .expect("the touching point is on both surfaces");
        assert!(
            at_touch.point.distance(point) <= 1e-6,
            "refined to {:?}, not the touching point {point:?}",
            at_touch.point
        );
        assert!(
            at_touch.tangent(),
            "a touching point must read tangent, sine {}",
            at_touch.sine
        );

        // A seed a little way round the cone, projected onto the cylinder,
        // is an ordinary crossing of the branch that leaves the touch. The
        // touch itself cannot be used as the start of this half of the test:
        // at a tangency the two tangent planes coincide, the four-parameter
        // Gauss-Newton system loses rank, and the solver stops instead of
        // guessing a direction.
        let start_point = cone.point(0.3, 1.0).unwrap();
        let on_tube = tube.project_point(start_point).unwrap();
        let away = refine_point(
            SurfaceRef::Elementary(&cone),
            SurfaceRef::Elementary(&tube),
            [0.3, 1.0, on_tube.u, on_tube.v],
        )
        .unwrap()
        .expect("the seed moves onto the branch");
        assert!(
            away.crossing(),
            "a point away from the touch must read as a crossing, sine {}",
            away.sine
        );
        assert!(
            away.point.distance(point) >= 1e-3,
            "the away seed collapsed onto the touching point"
        );
    }

    #[test]
    fn the_same_torus_twice_is_called_coincident() {
        let first = torus(5.0, 1.0);
        let second = torus(5.0, 1.0);
        let error = seed_points(
            SurfaceRef::Elementary(&first),
            SurfaceRef::Elementary(&second),
        )
        .unwrap_err();
        assert_eq!(error, TraceError::Coincident);
    }

    #[test]
    fn a_torus_far_from_a_plane_has_no_seed() {
        let ring = torus(5.0, 1.0);
        let cutting = plane(50.0);
        let error = seed_points(
            SurfaceRef::Elementary(&ring),
            SurfaceRef::Elementary(&cutting),
        )
        .unwrap_err();
        assert_eq!(error, TraceError::NoSeed);
    }

    /// The seeds of a pair, traced into closed chains, with the checks every
    /// traced point has to pass.
    fn traced(a: &Surface, b: &Surface) -> Vec<Chain> {
        let one = SurfaceRef::Elementary(a);
        let two = SurfaceRef::Elementary(b);
        let seeds = seed_points(one, two).unwrap();
        let chains = trace_chains(one, two, &seeds).unwrap();
        assert!(!chains.is_empty(), "no chain was traced");
        for chain in &chains {
            assert!(chain.closed, "a chain did not close");
            assert!(
                chain.points.len() >= 12,
                "a chain of only {} points",
                chain.points.len()
            );
            let first = chain.points.first().unwrap();
            let last = chain.points.last().unwrap();
            assert!(
                first.point.distance(last.point) == 0.0,
                "a closed chain does not end on its seed"
            );
            for point in &chain.points {
                let on_one = a.point(point.u1, point.v1).unwrap();
                let on_two = b.point(point.u2, point.v2).unwrap();
                assert!(
                    point.point.distance(on_one) <= TRACE_TOLERANCE,
                    "traced point {:?} is {} from its first surface",
                    point.point,
                    point.point.distance(on_one)
                );
                assert!(
                    point.point.distance(on_two) <= TRACE_TOLERANCE,
                    "traced point {:?} is {} from its second surface",
                    point.point,
                    point.point.distance(on_two)
                );
                assert!(point.crossing(), "a traced point is a blind spot");
            }
            // The steps stay within the fixed stride for this pair.
            let step = TRACE_STEP * boxes(one, two).unwrap().scale;
            for pair in chain.points.windows(2) {
                let gap = pair[0].point.distance(pair[1].point);
                assert!(
                    gap <= 2.0 * step,
                    "a marching step of {gap} is far longer than {step}"
                );
            }
        }
        chains
    }

    #[test]
    fn a_cone_and_a_plane_trace_one_circle_of_the_right_length() {
        let cutting = plane(2.0);
        let cone = cone(FRAC_PI_4);
        let chains = traced(&cone, &cutting);
        assert_eq!(chains.len(), 1, "a circle is one chain");
        let chain = &chains[0];
        for point in &chain.points {
            assert!((point.point.z - 2.0).abs() <= TRACE_TOLERANCE);
            let radius = (point.point.x * point.point.x + point.point.y * point.point.y).sqrt();
            assert!((radius - 2.0).abs() <= TRACE_TOLERANCE, "radius {radius}");
        }
        let circumference = 4.0 * std::f64::consts::PI;
        assert!(
            (chain.length() - circumference).abs() <= 1e-2 * circumference,
            "traced a length of {}, not {circumference}",
            chain.length()
        );
    }

    #[test]
    fn a_coaxial_cone_and_cylinder_trace_both_circles() {
        let tube = cylinder(Frame::IDENTITY, 2.0);
        let cone = cone(FRAC_PI_4);
        let chains = traced(&cone, &tube);
        assert_eq!(chains.len(), 2, "a double cone gives one circle per nappe");
        let mut heights: Vec<f64> = chains.iter().map(|chain| chain.points[0].point.z).collect();
        heights.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert!((heights[0] + 2.0).abs() <= TRACE_TOLERANCE);
        assert!((heights[1] - 2.0).abs() <= TRACE_TOLERANCE);
    }

    #[test]
    fn a_plane_cuts_a_torus_into_two_traced_circles() {
        let cutting = plane(0.0);
        let ring = torus(5.0, 1.0);
        let chains = traced(&ring, &cutting);
        assert_eq!(chains.len(), 2, "one chain per circle");
        let mut radii: Vec<f64> = chains
            .iter()
            .map(|chain| {
                let point = chain.points[0].point;
                (point.x * point.x + point.y * point.y).sqrt()
            })
            .collect();
        radii.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert!((radii[0] - 4.0).abs() <= 1e-6, "radius {}", radii[0]);
        assert!((radii[1] - 6.0).abs() <= 1e-6, "radius {}", radii[1]);
    }

    #[test]
    fn two_coaxial_tori_trace_their_two_circles() {
        // In the (r, z) half-plane the tubes are circles of radius 1 about
        // r = 5 and radius 1.5 about r = 4. They cross in two points, so the
        // tori meet in two circles, transversally.
        let ring = torus(5.0, 1.0);
        let other = torus(4.0, 1.5);
        let chains = traced(&ring, &other);
        assert_eq!(chains.len(), 2, "one chain per circle");
        let height = (1.0_f64 - 0.125 * 0.125).sqrt();
        let mut heights: Vec<f64> = chains.iter().map(|chain| chain.points[0].point.z).collect();
        heights.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert!((heights[0] + height).abs() <= 1e-6, "{heights:?}");
        assert!((heights[1] - height).abs() <= 1e-6, "{heights:?}");
        for chain in &chains {
            for point in &chain.points {
                let radius = (point.point.x * point.point.x + point.point.y * point.point.y).sqrt();
                assert!((radius - 5.125).abs() <= 1e-6, "radius {radius}");
                assert!(
                    (point.point.z.abs() - height).abs() <= 1e-6,
                    "{:?}",
                    point.point
                );
            }
        }
    }

    #[test]
    fn skew_cylinders_trace_closed_curves() {
        let upright = cylinder(Frame::IDENTITY, 2.0);
        let leaning = cylinder(
            Frame::with_x(Vec3::new(3.0, 0.5, 1.0), Vec3::new(1.0, 1.0, 1.0), Vec3::X).unwrap(),
            1.5,
        );
        let chains = traced(&upright, &leaning);
        for chain in &chains {
            for point in &chain.points {
                let radius = (point.point.x * point.point.x + point.point.y * point.point.y).sqrt();
                assert!((radius - 2.0).abs() <= TRACE_TOLERANCE);
            }
        }
    }

    #[test]
    fn a_plane_just_below_the_grazing_one_traces_two_near_tangent_circles() {
        // The plane z = 1 grazes the tube at its top circle, where there is no
        // direction to march in. A thousandth lower it crosses the tube twice,
        // on two circles 0.089 apart: both are traced, and both are crossings.
        let near = plane(0.999);
        let ring = torus(5.0, 1.0);
        let chains = traced(&ring, &near);
        assert_eq!(chains.len(), 2, "one chain per circle");
        let offset = (1.0_f64 - 0.999 * 0.999).sqrt();
        let mut radii: Vec<f64> = chains
            .iter()
            .map(|chain| {
                let point = chain.points[0].point;
                (point.x * point.x + point.y * point.y).sqrt()
            })
            .collect();
        radii.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert!((radii[0] - (5.0 - offset)).abs() <= 1e-6, "{radii:?}");
        assert!((radii[1] - (5.0 + offset)).abs() <= 1e-6, "{radii:?}");
        for chain in &chains {
            for point in &chain.points {
                assert!((point.point.z - 0.999).abs() <= 1e-6, "{:?}", point.point);
                assert!(point.crossing());
            }
        }
    }

    #[test]
    fn a_cone_through_a_torus_traces_closed_loops() {
        // A cone with its apex below the ring, opening upwards, cuts the tube
        // in closed curves on both the near and the far side.
        let ring = torus(3.0, 1.0);
        let cutting = Surface::Cone(
            Cone::new(
                Frame::with_x(Vec3::new(0.0, 0.0, -2.0), Vec3::Z, Vec3::X).unwrap(),
                0.0,
                FRAC_PI_4,
            )
            .unwrap(),
        );
        let chains = traced(&cutting, &ring);
        assert!(!chains.is_empty());
    }

    #[test]
    fn two_spheres_trace_their_circle() {
        let one = Surface::Sphere(Sphere::new(Frame::IDENTITY, 5.0).unwrap());
        let two = Surface::Sphere(
            Sphere::new(Frame::new(Vec3::new(4.0, 0.0, 0.0), Vec3::Z).unwrap(), 3.0).unwrap(),
        );
        let chains = traced(&one, &two);
        assert_eq!(chains.len(), 1);
        for point in &chains[0].points {
            // The circle sits where x = (25 - 9 + 16) / 8.
            assert!((point.point.x - 4.0).abs() <= 1e-6, "{:?}", point.point);
        }
    }

    #[test]
    fn a_blind_spot_refuses_the_whole_pair() {
        // The cone and the cylinder touch at one point of an otherwise
        // crossing curve. A seed exactly there is a tangent seed, and the
        // tracer must refuse rather than start a curve it cannot finish.
        let tube = cylinder(
            Frame::with_x(
                Vec3::new(0.0, 0.0, SQRT_2),
                Vec3::Y,
                Vec3::new(1.0, 0.0, -1.0),
            )
            .unwrap(),
            1.0,
        );
        let cone = cone(FRAC_PI_4);
        let touch = refine_point(
            SurfaceRef::Elementary(&cone),
            SurfaceRef::Elementary(&tube),
            [0.0, 1.0, 0.0, 0.0],
        )
        .unwrap()
        .expect("the touching point is on both surfaces");
        assert!(touch.tangent());
        let error = trace_chains(
            SurfaceRef::Elementary(&cone),
            SurfaceRef::Elementary(&tube),
            &[touch],
        )
        .unwrap_err();
        assert!(
            matches!(error, TraceError::BlindSpot(_)),
            "expected a blind spot, got {error}"
        );

        // The same refusal when the tangent seed comes from the grid: two
        // equal tori touch at four points of their intersection.
        let ring = torus(5.0, 1.0);
        let turned = Surface::Torus(
            Torus::new(
                Frame::with_x(Vec3::ZERO, Vec3::X, Vec3::Z).unwrap(),
                5.0,
                1.0,
            )
            .unwrap(),
        );
        let seeds = seed_points(
            SurfaceRef::Elementary(&ring),
            SurfaceRef::Elementary(&turned),
        )
        .unwrap();
        let error = trace_chains(
            SurfaceRef::Elementary(&ring),
            SurfaceRef::Elementary(&turned),
            &seeds,
        )
        .unwrap_err();
        assert!(
            matches!(error, TraceError::BlindSpot(_)),
            "expected a blind spot on two equal tori, got {error}"
        );

        // A plane that grazes the top circle of a torus has no crossing seed
        // at all: every seed is the tangency, and the pair is refused.
        let plain = torus(5.0, 1.0);
        let grazing = plane(1.0);
        let seeds = seed_points(
            SurfaceRef::Elementary(&plain),
            SurfaceRef::Elementary(&grazing),
        )
        .unwrap();
        let error = trace_chains(
            SurfaceRef::Elementary(&plain),
            SurfaceRef::Elementary(&grazing),
            &seeds,
        )
        .unwrap_err();
        assert!(
            matches!(error, TraceError::BlindSpot(_)),
            "expected a blind spot on a grazing plane, got {error}"
        );
    }

    #[test]
    fn a_curve_that_does_not_close_is_refused() {
        // A plane parallel to the axis of a cone cuts it in a hyperbola: no
        // closed piece exists, so the tracer reports rather than pretending.
        let cutting = Surface::Plane(Plane::new(
            Frame::with_x(Vec3::new(2.0, 0.0, 0.0), Vec3::X, Vec3::Y).unwrap(),
        ));
        let cone = cone(FRAC_PI_4);
        let seeds = seed_points(
            SurfaceRef::Elementary(&cone),
            SurfaceRef::Elementary(&cutting),
        )
        .unwrap();
        let error = trace_chains(
            SurfaceRef::Elementary(&cone),
            SurfaceRef::Elementary(&cutting),
            &seeds,
        )
        .unwrap_err();
        assert!(
            matches!(error, TraceError::BlindSpot(_) | TraceError::Unbounded),
            "expected a refusal, got {error}"
        );
    }
}
