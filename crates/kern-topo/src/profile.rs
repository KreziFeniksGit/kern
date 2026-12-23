//! Sweeps of a profile made of straight segments and circular arcs: a slot, a
//! D-shape or a rounded outline extruded along its normal, or a profile with a
//! round groove revolved a full turn.
//!
//! Ported from the meaning of OCCT `src/BRepPrimAPI/BRepPrimAPI_MakePrism.hxx`
//! and `BRepPrimAPI_MakeRevol.hxx` (tag V7_8_1), which sweep a face whose wire
//! may hold `GC_MakeArcOfCircle` arcs (an arc through three points). Changed
//! for Rust on 2026-12-16: the profile is checked in its own plane first (arc
//! construction, crossings, the side of the axis), then every face is built
//! from exact geometry: a line extrudes to a plane and an arc to a cylinder; a
//! line revolves to a plane, cylinder or cone and an arc to a sphere or torus.
//! Faces whose boundary is not a parameter rectangle (the caps of a prism) keep
//! their exact edges and get a trimmed region, which the mass properties
//! integrate along those exact edges.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::f64::consts::{PI, TAU};
use std::ops::Range;

use kern_math::{
    BSplineCurve, BSplineSurface, Circle, Cone, Cylinder, Frame, KnotData, Plane, Sphere, Torus,
    Vec3,
};

use crate::error::ShapeError;
use crate::region::face_loops;
use crate::shape::{
    EdgeCurve, EdgeId, FaceDomain, FaceSurface, OrientedEdge, ProfileIndex, ProfileSegment, Shape,
    ShapeBuilder, Shell, SolidClass, VertexId, Wire, WireKind,
};

/// One segment of a profile in its own 2D plane.
#[derive(Debug, Clone, Copy)]
enum Seg {
    Line {
        a: (f64, f64),
        b: (f64, f64),
    },
    Arc {
        a: (f64, f64),
        b: (f64, f64),
        center: (f64, f64),
        radius: f64,
        /// Angle of `a` about the centre.
        start: f64,
        /// Signed sweep from `a` to `b`: positive counter-clockwise.
        sweep: f64,
    },
}

impl Seg {
    fn a(&self) -> (f64, f64) {
        match self {
            Seg::Line { a, .. } | Seg::Arc { a, .. } => *a,
        }
    }

    fn reversed(self) -> Seg {
        match self {
            Seg::Line { a, b } => Seg::Line { a: b, b: a },
            Seg::Arc {
                a,
                b,
                center,
                radius,
                start,
                sweep,
            } => Seg::Arc {
                a: b,
                b: a,
                center,
                radius,
                start: start + sweep,
                sweep: -sweep,
            },
        }
    }

    /// Twice the signed area this segment adds by Green's theorem.
    fn twice_area(&self) -> f64 {
        match *self {
            Seg::Line { a, b } => a.0 * b.1 - b.0 * a.1,
            Seg::Arc {
                a,
                b,
                center,
                radius,
                sweep,
                ..
            } => center.0 * (b.1 - a.1) - center.1 * (b.0 - a.0) + radius * radius * sweep,
        }
    }
}

/// A 2D cross product.
fn cross2(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

fn sub2(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0 - b.0, a.1 - b.1)
}

fn dist2(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn bad(detail: String) -> ShapeError {
    ShapeError::BadProfile { detail }
}

/// The arc from `a` through `m` to `b`, or why it cannot be one.
fn arc_through(
    a: (f64, f64),
    m: (f64, f64),
    b: (f64, f64),
    index: usize,
    tolerance: f64,
) -> Result<Seg, ShapeError> {
    if dist2(a, m) <= tolerance || dist2(m, b) <= tolerance {
        return Err(bad(format!(
            "segment {index} (from corner {index}): the arc_through point lies on one of \
             the segment's ends; give a point strictly between them on the arc"
        )));
    }
    if dist2(a, b) <= tolerance {
        return Err(bad(format!(
            "segment {index} (from corner {index}): the arc starts and ends at the same \
             corner; a full circle needs two corners and two arcs"
        )));
    }
    let ab = sub2(b, a);
    let am = sub2(m, a);
    let det = 2.0 * cross2(am, ab);
    let scale = dist2(a, b).max(dist2(a, m)).max(dist2(m, b));
    if det.abs() <= 1e-9 * scale * scale {
        return Err(bad(format!(
            "segment {index} (from corner {index}): the arc_through point is on the \
             straight line between the corners, so it makes no arc; leave it out for a \
             straight segment or move it off the line"
        )));
    }
    // Circumcentre of a, m, b relative to a.
    let am2 = am.0 * am.0 + am.1 * am.1;
    let ab2 = ab.0 * ab.0 + ab.1 * ab.1;
    let cx = (ab.1 * am2 - am.1 * ab2) / det;
    let cy = (am.0 * ab2 - ab.0 * am2) / det;
    let center = (a.0 + cx, a.1 + cy);
    let radius = cx.hypot(cy);
    let angle = |p: (f64, f64)| (p.1 - center.1).atan2(p.0 - center.0);
    let start = angle(a);
    let ccw = |p: (f64, f64)| (angle(p) - start).rem_euclid(TAU);
    let to_end = ccw(b);
    let to_mid = ccw(m);
    let sweep = if to_mid < to_end {
        to_end
    } else {
        to_end - TAU
    };
    if !(radius.is_finite() && sweep.is_finite()) {
        return Err(ShapeError::NotFinite);
    }
    Ok(Seg::Arc {
        a,
        b,
        center,
        radius,
        start,
        sweep,
    })
}

/// Whether the angle `phi` lies on the arc, within `slack` radians.
fn on_arc(start: f64, sweep: f64, phi: f64, slack: f64) -> bool {
    let along = if sweep >= 0.0 {
        (phi - start).rem_euclid(TAU)
    } else {
        (start - phi).rem_euclid(TAU)
    };
    along <= sweep.abs() + slack || along >= TAU - slack
}

/// Points where two segments meet (a few, not all of an overlap).
fn crossings(s: &Seg, t: &Seg, tolerance: f64) -> Vec<(f64, f64)> {
    match (*s, *t) {
        (Seg::Line { a, b }, Seg::Line { a: c, b: d }) => {
            let r = sub2(b, a);
            let q = sub2(d, c);
            let denom = cross2(r, q);
            let length = (r.0.hypot(r.1)).max(q.0.hypot(q.1));
            if denom.abs() <= 1e-12 * length * length {
                // Parallel: they meet only if collinear and overlapping.
                if cross2(sub2(c, a), r).abs() > tolerance * r.0.hypot(r.1) {
                    return Vec::new();
                }
                let rr = r.0 * r.0 + r.1 * r.1;
                let mut out = Vec::new();
                for (p, from_t) in [(c, true), (d, true), (a, false), (b, false)] {
                    let inside = if from_t {
                        let k = (sub2(p, a).0 * r.0 + sub2(p, a).1 * r.1) / rr;
                        (0.0..=1.0).contains(&k)
                    } else {
                        let qq = q.0 * q.0 + q.1 * q.1;
                        let k = (sub2(p, c).0 * q.0 + sub2(p, c).1 * q.1) / qq;
                        (0.0..=1.0).contains(&k)
                    };
                    if inside {
                        out.push(p);
                    }
                }
                // Collinear overlap: add the midpoint of the shared stretch,
                // which is never a shared corner.
                if out.len() >= 2 {
                    out.push(((out[0].0 + out[1].0) * 0.5, (out[0].1 + out[1].1) * 0.5));
                }
                return out;
            }
            let ac = sub2(c, a);
            let k = cross2(ac, q) / denom;
            let l = cross2(ac, r) / denom;
            let slack_k = tolerance / r.0.hypot(r.1);
            let slack_l = tolerance / q.0.hypot(q.1);
            if k >= -slack_k && k <= 1.0 + slack_k && l >= -slack_l && l <= 1.0 + slack_l {
                vec![(a.0 + k * r.0, a.1 + k * r.1)]
            } else {
                Vec::new()
            }
        }
        (Seg::Line { a, b }, arc @ Seg::Arc { .. })
        | (arc @ Seg::Arc { .. }, Seg::Line { a, b }) => {
            let Seg::Arc {
                center,
                radius,
                start,
                sweep,
                ..
            } = arc
            else {
                return Vec::new();
            };
            let d = sub2(b, a);
            let f = sub2(a, center);
            let qa = d.0 * d.0 + d.1 * d.1;
            let qb = 2.0 * (f.0 * d.0 + f.1 * d.1);
            let qc = f.0 * f.0 + f.1 * f.1 - radius * radius;
            let mut disc = qb * qb - 4.0 * qa * qc;
            // A line that grazes the circle within tolerance touches it.
            let length = qa.sqrt();
            let graze = 4.0 * qa * (2.0 * radius * tolerance);
            if disc < 0.0 {
                if disc > -graze {
                    disc = 0.0;
                } else {
                    return Vec::new();
                }
            }
            let root = disc.sqrt();
            let slack = tolerance / length;
            let angle_slack = tolerance / radius;
            let mut out = Vec::new();
            for k in [(-qb - root) / (2.0 * qa), (-qb + root) / (2.0 * qa)] {
                if k < -slack || k > 1.0 + slack {
                    continue;
                }
                let p = (a.0 + k * d.0, a.1 + k * d.1);
                let phi = (p.1 - center.1).atan2(p.0 - center.0);
                if on_arc(start, sweep, phi, angle_slack) {
                    out.push(p);
                }
            }
            out
        }
        (
            Seg::Arc {
                center: c1,
                radius: r1,
                start: s1,
                sweep: w1,
                ..
            },
            Seg::Arc {
                center: c2,
                radius: r2,
                start: s2,
                sweep: w2,
                ..
            },
        ) => {
            let d = dist2(c1, c2);
            if d <= tolerance && (r1 - r2).abs() <= tolerance {
                // The same circle: they overlap if either one's middle or
                // ends lie on the other.
                let mut out = Vec::new();
                for (start, sweep, other_start, other_sweep) in [(s1, w1, s2, w2), (s2, w2, s1, w1)]
                {
                    let middle = start + 0.5 * sweep;
                    if on_arc(other_start, other_sweep, middle, tolerance / r1) {
                        out.push((c1.0 + r1 * middle.cos(), c1.1 + r1 * middle.sin()));
                    }
                }
                return out;
            }
            if d <= tolerance {
                return Vec::new();
            }
            if d > r1 + r2 + tolerance || d < (r1 - r2).abs() - tolerance {
                return Vec::new();
            }
            let along = (d * d + r1 * r1 - r2 * r2) / (2.0 * d);
            let h = (r1 * r1 - along * along).max(0.0).sqrt();
            let e = ((c2.0 - c1.0) / d, (c2.1 - c1.1) / d);
            let base = (c1.0 + along * e.0, c1.1 + along * e.1);
            let mut out = Vec::new();
            for sign in [-1.0, 1.0] {
                let p = (base.0 - sign * h * e.1, base.1 + sign * h * e.0);
                let phi1 = (p.1 - c1.1).atan2(p.0 - c1.0);
                let phi2 = (p.1 - c2.1).atan2(p.0 - c2.0);
                if on_arc(s1, w1, phi1, tolerance / r1) && on_arc(s2, w2, phi2, tolerance / r2) {
                    out.push(p);
                }
                if h == 0.0 {
                    break;
                }
            }
            out
        }
    }
}

/// Refuse a profile whose segments cross or touch anywhere but at the corner
/// two neighbours share.
///
/// The segments are swept along x and only pairs whose boxes overlap are
/// tested with the exact crossing routine. A gear outline has thousands of
/// short chords; checking every pair took O(n^2) time before this sweep.
fn check_simple(segments: &[Seg], tolerance: f64) -> Result<(), ShapeError> {
    let count = segments.len();
    if count < 2 {
        return Ok(());
    }
    // A segment's padded bounding box; two segments can only meet if their
    // boxes overlap. Sweeping along x keeps a finely sampled outline (a gear
    // flank has thousands of chords) from comparing every pair.
    let pad = 4.0 * tolerance;
    let bounds: Vec<(f64, f64, f64, f64)> = segments
        .iter()
        .map(|segment| match *segment {
            Seg::Line { a, b } => (
                a.0.min(b.0) - pad,
                a.0.max(b.0) + pad,
                a.1.min(b.1) - pad,
                a.1.max(b.1) + pad,
            ),
            Seg::Arc {
                a,
                b,
                center,
                radius,
                start,
                sweep,
            } => {
                let (mut x0, mut x1) = (a.0.min(b.0), a.0.max(b.0));
                let (mut y0, mut y1) = (a.1.min(b.1), a.1.max(b.1));
                for (angle, (cos, sin)) in [
                    (0.0, (1.0, 0.0)),
                    (PI, (-1.0, 0.0)),
                    (0.5 * PI, (0.0, 1.0)),
                    (1.5 * PI, (0.0, -1.0)),
                ] {
                    if on_arc(start, sweep, angle, 1e-12) {
                        let x = center.0 + radius * cos;
                        let y = center.1 + radius * sin;
                        x0 = x0.min(x);
                        x1 = x1.max(x);
                        y0 = y0.min(y);
                        y1 = y1.max(y);
                    }
                }
                (x0 - pad, x1 + pad, y0 - pad, y1 + pad)
            }
        })
        .collect();
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_unstable_by(|&a, &b| bounds[a].0.total_cmp(&bounds[b].0));
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for (position, &i) in order.iter().enumerate() {
        let one = bounds[i];
        for &j in &order[position + 1..] {
            let two = bounds[j];
            if two.0 > one.1 {
                break;
            }
            if two.2 <= one.3 && one.2 <= two.3 {
                pairs.push((i.min(j), i.max(j)));
            }
        }
    }
    pairs.sort_unstable();
    for (i, j) in pairs {
        let next_of_i = (i + 1) % count == j;
        let next_of_j = (j + 1) % count == i;
        let mut shared: Vec<(f64, f64)> = Vec::new();
        if next_of_i {
            shared.push(segments[j].a());
        }
        if next_of_j {
            shared.push(segments[i].a());
        }
        for point in crossings(&segments[i], &segments[j], tolerance) {
            let at_corner = shared
                .iter()
                .any(|corner| dist2(*corner, point) <= 1e3 * tolerance);
            if !at_corner {
                return Err(bad(format!(
                    "segment {i} and segment {j} of the profile cross or touch near \
                     ({:.6}, {:.6}) in the profile's plane; a profile must be one \
                     simple closed outline. Segment k runs from corner k to the next \
                     corner (counting corners from 0)",
                    point.0, point.1
                )));
            }
        }
    }
    Ok(())
}

/// Corners and arcs read from the recipe, as 3D points.
struct Planar {
    /// The profile's plane: origin, unit normal.
    origin: Vec3,
    normal: Vec3,
}

fn extent(points: &[Vec3]) -> f64 {
    let mut scale = 1.0_f64;
    for point in points {
        scale = scale
            .max(point.x.abs())
            .max(point.y.abs())
            .max(point.z.abs());
    }
    scale
}

/// Drop a repeated closing corner, keeping the arc that leads to it.
fn close_profile(corners: &[Vec3], through: &[Option<Vec3>]) -> (Vec<Vec3>, Vec<Option<Vec3>>) {
    let mut corners = corners.to_vec();
    let mut through = through.to_vec();
    through.resize(corners.len(), None);
    if corners.len() >= 3 {
        let first = corners[0];
        let last = corners[corners.len() - 1];
        if last.distance(first) <= 1e-12 * (1.0 + first.norm())
            && through[through.len() - 1].is_none()
        {
            corners.pop();
            through.pop();
        }
    }
    (corners, through)
}

/// Check the input and find the profile's plane.
fn plane_of(corners: &[Vec3], through: &[Option<Vec3>]) -> Result<Planar, ShapeError> {
    if corners.len() < 2 {
        return Err(bad(format!(
            "the profile has {} corner(s); it needs at least 2 corners (with arcs) or 3 \
             (without)",
            corners.len()
        )));
    }
    if corners.len() == 2 && through.iter().all(Option::is_none) {
        return Err(bad(
            "two corners joined by straight segments enclose no area; make one segment an arc"
                .to_string(),
        ));
    }
    let mut loop_points = Vec::with_capacity(2 * corners.len());
    for (i, corner) in corners.iter().enumerate() {
        loop_points.push(*corner);
        if let Some(point) = through[i] {
            loop_points.push(point);
        }
    }
    for point in &loop_points {
        if !point.is_finite() {
            return Err(ShapeError::NotFinite);
        }
    }
    let mut area = Vec3::ZERO;
    for i in 0..loop_points.len() {
        area = area + loop_points[i].cross(loop_points[(i + 1) % loop_points.len()]);
    }
    let normal = area.normalized().ok_or_else(|| {
        bad("the profile's corners and arc points lie on one line, so it has no plane".to_string())
    })?;
    let origin = corners[0];
    let tolerance = 1e-7 * extent(&loop_points);
    for (i, corner) in corners.iter().enumerate() {
        if (*corner - origin).dot(normal).abs() > tolerance {
            return Err(bad(format!(
                "corner {i} is off the plane of the other profile points by {:.3e}; every \
                 corner and arc_through point must lie in one plane",
                (*corner - origin).dot(normal).abs()
            )));
        }
        if let Some(point) = through[i] {
            if (point - origin).dot(normal).abs() > tolerance {
                return Err(bad(format!(
                    "the arc_through point of segment {i} is off the profile's plane by \
                     {:.3e}; every corner and arc_through point must lie in one plane",
                    (point - origin).dot(normal).abs()
                )));
            }
        }
    }
    Ok(Planar { origin, normal })
}

/// The segments in a 2D frame, counter-clockwise, after every check, and
/// whether the input order had to be reversed to make it counter-clockwise.
fn segments_in(
    corners: &[Vec3],
    through: &[Option<Vec3>],
    origin: Vec3,
    x: Vec3,
    y: Vec3,
) -> Result<(Vec<Seg>, bool), ShapeError> {
    let to2 = |p: Vec3| {
        let offset = p - origin;
        (offset.dot(x), offset.dot(y))
    };
    let mut all = corners.to_vec();
    all.extend(through.iter().flatten().copied());
    let tolerance = 1e-9 * extent(&all);
    let count = corners.len();
    let mut segments = Vec::with_capacity(count);
    for i in 0..count {
        let a = to2(corners[i]);
        let b = to2(corners[(i + 1) % count]);
        match through[i] {
            None => {
                if dist2(a, b) <= tolerance {
                    return Err(bad(format!(
                        "segment {i}: corner {i} and corner {} are the same point; remove one",
                        (i + 1) % count
                    )));
                }
                segments.push(Seg::Line { a, b });
            }
            Some(point) => segments.push(arc_through(a, to2(point), b, i, tolerance)?),
        }
    }
    check_simple(&segments, tolerance)?;
    let twice: f64 = segments.iter().map(Seg::twice_area).sum();
    if twice.abs() <= 1e-12 * extent(&all) * extent(&all) {
        return Err(bad("the profile encloses no area".to_string()));
    }
    let reversed = twice < 0.0;
    if reversed {
        segments.reverse();
        segments = segments.into_iter().map(Seg::reversed).collect();
    }
    Ok((segments, reversed))
}

/// One run of the loop's segments: a single line or arc, or a chain of
/// consecutive straight segments emitted as one degree-1 B-spline.
#[derive(Debug, Clone, Copy)]
struct Piece {
    /// First segment index in the run.
    start: usize,
    /// One past the last segment index in the run.
    end: usize,
    /// Whether the run is one degree-1 B-spline edge and face instead of one
    /// edge per straight segment.
    spline: bool,
}

/// Check that every requested chain is a non-empty, ordered, non-overlapping
/// run of straight segments.
fn checked_chains(
    segments: &[Seg],
    chains: &[Range<usize>],
) -> Result<Vec<Range<usize>>, ShapeError> {
    let count = segments.len();
    let mut previous_end = 0usize;
    let mut out = Vec::with_capacity(chains.len());
    for chain in chains {
        if chain.start >= chain.end || chain.end > count {
            return Err(bad(format!(
                "the chain {}..{} is not a non-empty run of profile segments within 0..{count}",
                chain.start, chain.end
            )));
        }
        if chain.start < previous_end {
            return Err(bad(format!(
                "the chain {}..{} overlaps or precedes the previous chain that ends at \
                 segment {previous_end}; give chains in order without overlap",
                chain.start, chain.end
            )));
        }
        for index in chain.clone() {
            if !matches!(segments[index], Seg::Line { .. }) {
                return Err(bad(format!(
                    "the chain {}..{} contains segment {index}, which is an arc; a B-spline \
                     chain holds only straight segments",
                    chain.start, chain.end
                )));
            }
        }
        previous_end = chain.end;
        out.push(chain.clone());
    }
    Ok(out)
}

/// Split a loop's segments into pieces: every chain is one piece, every other
/// segment is its own piece.
fn pieces_of(segments: &[Seg], chains: &[Range<usize>]) -> Vec<Piece> {
    let mut pieces = Vec::with_capacity(segments.len());
    let mut next_chain = chains.iter().peekable();
    let mut index = 0;
    while index < segments.len() {
        if let Some(chain) = next_chain.peek() {
            if chain.start == index {
                pieces.push(Piece {
                    start: chain.start,
                    end: chain.end,
                    spline: true,
                });
                index = chain.end;
                next_chain.next();
                continue;
            }
        }
        pieces.push(Piece {
            start: index,
            end: index + 1,
            spline: false,
        });
        index += 1;
    }
    pieces
}

/// Clamped degree-1 knots on `[0, segments]` with one unit span per segment:
/// pole `i` sits at parameter `i`.
fn unit_clamped_knots(segments: usize) -> KnotData {
    let count = segments + 1;
    let values: Vec<f64> = (0..count).map(|index| index as f64).collect();
    let mut mults = vec![1usize; count];
    mults[0] = 2;
    mults[count - 1] = 2;
    KnotData::new(values, mults)
}

/// The 2D corners of one chain piece in traversal order.
fn chain_points(segments: &[Seg], piece: Piece) -> Vec<(f64, f64)> {
    let mut points = Vec::with_capacity(piece.end - piece.start + 1);
    for segment in &segments[piece.start..piece.end] {
        points.push(segment.a());
    }
    if let Seg::Line { b, .. } = segments[piece.end - 1] {
        points.push(b);
    }
    points
}

/// One edge per piece between `vertices[i]` and `vertices[i + 1]`, in the
/// plane `frame` (2D coordinates are along its X and Y).
fn piece_edges(
    builder: &mut ShapeBuilder,
    segments: &[Seg],
    pieces: &[Piece],
    vertices: &[VertexId],
    frame: &Frame,
) -> Result<Vec<OrientedEdge>, ShapeError> {
    let count = pieces.len();
    let mut edges = Vec::with_capacity(count);
    for (i, &piece) in pieces.iter().enumerate() {
        let (from, to) = (vertices[i], vertices[(i + 1) % count]);
        if piece.spline {
            let points = chain_points(segments, piece);
            let poles: Vec<Vec3> = points
                .iter()
                .map(|&(x, y)| frame.point(x, y, 0.0))
                .collect();
            let spans = piece.end - piece.start;
            let curve = BSplineCurve::new(1, poles, None, &unit_clamped_knots(spans))
                .map_err(ShapeError::Math)?;
            let edge = builder.add_edge(EdgeCurve::BSpline(curve), 0.0, spans as f64, from, to);
            edges.push(OrientedEdge {
                edge,
                forward: true,
            });
            continue;
        }
        match segments[piece.start] {
            Seg::Line { .. } => edges.push(builder.line_walk(from, to)?),
            Seg::Arc {
                center,
                radius,
                start,
                sweep,
                ..
            } => {
                let center3 = frame.point(center.0, center.1, 0.0);
                let toward = frame.x() * start.cos() + frame.y() * start.sin();
                let axis = if sweep > 0.0 { frame.z() } else { -frame.z() };
                let circle = Circle::new(Frame::with_x(center3, axis, toward)?, radius)?;
                let edge = builder.add_edge(EdgeCurve::Circle(circle), 0.0, sweep.abs(), from, to);
                edges.push(OrientedEdge {
                    edge,
                    forward: true,
                });
            }
        }
    }
    Ok(edges)
}

/// A planar face bounded by exact edges, with its region read from them.
fn trimmed_plane(
    builder: &mut ShapeBuilder,
    frame: Frame,
    wires: Vec<Wire>,
) -> Result<usize, ShapeError> {
    let face = builder.add_face(
        FaceSurface::Plane(Plane::new(frame)),
        FaceDomain::Whole,
        true,
        wires,
    );
    let loops = face_loops(builder.shape(), face)?;
    builder.set_face_domain(face, FaceDomain::Trimmed { loops });
    Ok(face)
}

/// Extrude a closed planar profile of lines and arcs along `vector`.
///
/// `through[i]`, when set, makes the segment from `corners[i]` to the next
/// corner an arc through that point. The vector must be square to the
/// profile's plane, because an arc extruded at a slant is an elliptic cylinder,
/// which this build does not make.
pub fn make_prism_profile(
    corners: &[Vec3],
    through: &[Option<Vec3>],
    vector: Vec3,
) -> Result<Shape, ShapeError> {
    make_prism_profile_loops(corners, through, &[], &[], vector)
}

/// Extrude a closed planar profile where runs of consecutive straight
/// segments are merged into degree-1 B-spline curves and ruled B-spline faces.
///
/// `chains` names, in input order, the segment ranges `start..end` (segments
/// leaving corner `i` for `i in start..end`, counted after a repeated closing
/// corner has been dropped) to emit as one B-spline edge and one B-spline wall
/// face each. A chain must hold only straight segments; arcs and every segment
/// outside a chain keep their exact plane or cylinder face. The swept shape is
/// the same piecewise-linear and circular solid, with far fewer faces and
/// edges. The solid's stored profile keeps every segment, so membership tests
/// stay exact.
pub fn make_prism_profile_chained(
    corners: &[Vec3],
    through: &[Option<Vec3>],
    chains: &[Range<usize>],
    vector: Vec3,
) -> Result<Shape, ShapeError> {
    make_prism_profile_loops(corners, through, chains, &[], vector)
}

/// Extrude a closed planar profile that has one round through-hole.
///
/// The hole is a second closed outline in the same plane, inside the outer
/// outline. The result is one solid bounded by the outer wall, the hole wall
/// and two cap faces with an inner wire, so no boolean cut is needed. This is
/// how the `gear` operation puts a bore through a profile with hundreds of
/// flank faces: cutting that prism made the boolean split every flank.
pub fn make_prism_profile_hole(
    corners: &[Vec3],
    through: &[Option<Vec3>],
    hole_corners: &[Vec3],
    hole_through: &[Option<Vec3>],
    vector: Vec3,
) -> Result<Shape, ShapeError> {
    make_prism_profile_loops(
        corners,
        through,
        &[],
        &[(hole_corners, hole_through)],
        vector,
    )
}

/// [`make_prism_profile_hole`] with the straight-segment chains of
/// [`make_prism_profile_chained`] on the outer outline.
pub fn make_prism_profile_hole_chained(
    corners: &[Vec3],
    through: &[Option<Vec3>],
    chains: &[Range<usize>],
    hole_corners: &[Vec3],
    hole_through: &[Option<Vec3>],
    vector: Vec3,
) -> Result<Shape, ShapeError> {
    make_prism_profile_loops(
        corners,
        through,
        chains,
        &[(hole_corners, hole_through)],
        vector,
    )
}

/// Build the wall faces of one closed loop and return the bottom and top edge
/// rings, in loop order.
#[allow(clippy::too_many_arguments)]
fn build_loop_faces(
    builder: &mut ShapeBuilder,
    segments: &[Seg],
    pieces: &[Piece],
    base: &Frame,
    top_frame: &Frame,
    along: Vec3,
    height: f64,
    faces: &mut Vec<usize>,
) -> Result<(Vec<OrientedEdge>, Vec<OrientedEdge>), ShapeError> {
    let bottom: Vec<VertexId> = pieces
        .iter()
        .map(|piece| {
            let a = segments[piece.start].a();
            builder.add_vertex(base.point(a.0, a.1, 0.0))
        })
        .collect();
    let top: Vec<VertexId> = pieces
        .iter()
        .map(|piece| {
            let a = segments[piece.start].a();
            builder.add_vertex(top_frame.point(a.0, a.1, 0.0))
        })
        .collect();
    let bottom_edges = piece_edges(builder, segments, pieces, &bottom, base)?;
    let top_edges = piece_edges(builder, segments, pieces, &top, top_frame)?;

    let count = pieces.len();
    for i in 0..count {
        let j = (i + 1) % count;
        let piece = pieces[i];
        let up_j = builder.line_walk(bottom[j], top[j])?;
        let down_i = builder.line_walk(top[i], bottom[i])?;
        let top_back = OrientedEdge {
            edge: top_edges[i].edge,
            forward: !top_edges[i].forward,
        };
        let wire = vec![bottom_edges[i], up_j, top_back, down_i];
        if piece.spline {
            // A ruled degree-1 surface over the chain polyline: u runs along
            // the loop (pole i at parameter i) and v runs from base to top on
            // [0, 1]. Its natural normal is the loop tangent crossed with the
            // extrusion direction, which points out of the material on an
            // outer loop and into the hole on a clockwise hole loop.
            let points = chain_points(segments, piece);
            let poles: Vec<Vec<Vec3>> = points
                .iter()
                .map(|&(x, y)| vec![base.point(x, y, 0.0), top_frame.point(x, y, 0.0)])
                .collect();
            let spans = piece.end - piece.start;
            let spline = BSplineSurface::new(
                1,
                1,
                poles,
                None,
                &unit_clamped_knots(spans),
                &KnotData::new(vec![0.0, 1.0], vec![2, 2]),
            )
            .map_err(ShapeError::Math)?;
            faces.push(builder.add_face(
                FaceSurface::BSpline(spline),
                FaceDomain::Rectangle {
                    u0: 0.0,
                    u1: spans as f64,
                    v0: 0.0,
                    v1: 1.0,
                },
                true,
                vec![Wire {
                    outer: true,
                    kind: WireKind::Edges(wire),
                }],
            ));
            continue;
        }
        let face = match segments[piece.start] {
            Seg::Line { a, b } => {
                let pa = base.point(a.0, a.1, 0.0);
                let pb = base.point(b.0, b.1, 0.0);
                let outward = (pb - pa)
                    .cross(along)
                    .normalized()
                    .ok_or(ShapeError::DegenerateEdge)?;
                let frame = Frame::with_x(pa, outward, pb - pa)?;
                let length = pa.distance(pb);
                builder.add_face(
                    FaceSurface::Plane(Plane::new(frame)),
                    FaceDomain::Polygon {
                        points: vec![(0.0, 0.0), (length, 0.0), (length, height), (0.0, height)],
                    },
                    true,
                    vec![Wire {
                        outer: true,
                        kind: WireKind::Edges(wire),
                    }],
                )
            }
            Seg::Arc {
                center,
                radius,
                start,
                sweep,
                ..
            } => {
                // u runs counter-clockwise about the vector. The seam u = 0
                // is put where no arc of this circle runs, so the face never
                // straddles it and no boundary line lies on it.
                let low = if sweep > 0.0 { start } else { start + sweep };
                let seam = seam_angle(segments, center, radius);
                let toward = base.x() * seam.cos() + base.y() * seam.sin();
                let frame = Frame::with_x(base.point(center.0, center.1, 0.0), along, toward)?;
                let mut u0 = (low - seam).rem_euclid(TAU);
                if TAU - u0 <= 1e-12 {
                    u0 = 0.0;
                }
                // A counter-clockwise arc of a counter-clockwise outline
                // bulges outwards, so the cylinder's own normal is outward.
                // A clockwise loop (a hole) has the opposite sweep and faces
                // into the hole.
                builder.add_face(
                    FaceSurface::Cylinder(Cylinder::new(frame, radius)?),
                    FaceDomain::Rectangle {
                        u0,
                        u1: u0 + sweep.abs(),
                        v0: 0.0,
                        v1: height,
                    },
                    sweep > 0.0,
                    vec![Wire {
                        outer: true,
                        kind: WireKind::Edges(wire),
                    }],
                )
            }
        };
        faces.push(face);
    }
    Ok((bottom_edges, top_edges))
}

/// Reverse a closed edge ring: both the order and every edge's direction.
fn reverse_edges(edges: &[OrientedEdge]) -> Vec<OrientedEdge> {
    edges
        .iter()
        .rev()
        .map(|edge| OrientedEdge {
            edge: edge.edge,
            forward: !edge.forward,
        })
        .collect()
}

/// The shared builder for [`make_prism_profile`], its chained variant and
/// [`make_prism_profile_hole`].
fn make_prism_profile_loops(
    corners: &[Vec3],
    through: &[Option<Vec3>],
    chains: &[Range<usize>],
    holes: &[(&[Vec3], &[Option<Vec3>])],
    vector: Vec3,
) -> Result<Shape, ShapeError> {
    let (corners, through) = close_profile(corners, through);
    let planar = plane_of(&corners, &through)?;
    let height = vector.norm();
    if !vector.is_finite() || height == 0.0 {
        return Err(ShapeError::InvalidParameter {
            name: "vector",
            value: height,
            reason: "the extrusion needs a finite, non-zero vector",
        });
    }
    let along = vector * (1.0 / height);
    let cosine = along.dot(planar.normal).abs();
    if cosine <= 1e-12 {
        return Err(ShapeError::InvalidParameter {
            name: "vector",
            value: along.dot(planar.normal),
            reason: "the extrusion must leave the polygon's plane",
        });
    }
    if (1.0 - cosine) > 1e-12 {
        return Err(ShapeError::UnsupportedFeature {
            detail: "a profile with arcs is only extruded square to its plane (an arc \
                     swept at a slant makes an elliptic cylinder, not built yet); make \
                     'vector' parallel to the profile's normal"
                .to_string(),
        });
    }
    // The profile frame: Z along the extrusion, so counter-clockwise in 2D is
    // counter-clockwise about the vector.
    let base = Frame::new(planar.origin, along)?;
    let (outer_segments, outer_reversed) =
        segments_in(&corners, &through, planar.origin, base.x(), base.y())?;
    // Chains name segments in the input order. When the input loop runs
    // clockwise the segments were reversed; segment `i` becomes segment
    // `count - 1 - i`, so mirror the chain ranges first (in reverse order,
    // since the list is reversed too), then validate them against the
    // segments they now cover.
    let segment_count = outer_segments.len();
    let outer_chains: Vec<Range<usize>> = if outer_reversed {
        let mut mapped = Vec::with_capacity(chains.len());
        for chain in chains.iter().rev() {
            if chain.start >= chain.end || chain.end > segment_count {
                return Err(bad(format!(
                    "the chain {}..{} is not a non-empty run of profile segments within \
                     0..{segment_count}",
                    chain.start, chain.end
                )));
            }
            mapped.push((segment_count - chain.end)..(segment_count - chain.start));
        }
        checked_chains(&outer_segments, &mapped)?
    } else {
        checked_chains(&outer_segments, chains)?
    };
    let outer_pieces = pieces_of(&outer_segments, &outer_chains);
    let top_frame = Frame::with_x(planar.origin + vector, along, base.x())?;
    let mut stored_segments: Vec<ProfileSegment> =
        outer_segments.iter().map(stored_segment).collect();

    let mut builder = ShapeBuilder::new();
    let mut faces = Vec::with_capacity(outer_pieces.len() + 2);
    let (outer_bottom, outer_top) = build_loop_faces(
        &mut builder,
        &outer_segments,
        &outer_pieces,
        &base,
        &top_frame,
        along,
        height,
        &mut faces,
    )?;
    let mut bottom_wires = vec![Wire {
        outer: true,
        kind: WireKind::Edges(reverse_edges(&outer_bottom)),
    }];
    let mut top_wires = vec![Wire {
        outer: true,
        kind: WireKind::Edges(outer_top),
    }];

    for &(hole_corners, hole_through) in holes {
        let (hole_corners, hole_through) = close_profile(hole_corners, hole_through);
        let hole_planar = plane_of(&hole_corners, &hole_through)?;
        let hole_cosine = hole_planar.normal.dot(planar.normal).abs();
        if hole_cosine < 1.0 - 1e-9 {
            return Err(bad(
                "a hole is not parallel to the profile's plane; keep every hole in the same \
                 plane as the outer outline"
                    .to_string(),
            ));
        }
        let mut points = hole_corners.clone();
        points.extend(hole_through.iter().flatten().copied());
        let offset = points
            .iter()
            .map(|point| (*point - planar.origin).dot(planar.normal).abs())
            .fold(0.0_f64, f64::max);
        if offset > 1e-7 * extent(&points) {
            return Err(bad(
                "a hole is off the profile's plane; keep every hole in the same plane as the \
                 outer outline"
                    .to_string(),
            ));
        }
        // A hole winds the other way, so its wall faces the hole rather than
        // away from it. `segments_in` always returns a counter-clockwise loop;
        // reverse it back to clockwise.
        let (mut hole_segments, _) = segments_in(
            &hole_corners,
            &hole_through,
            planar.origin,
            base.x(),
            base.y(),
        )?;
        hole_segments.reverse();
        hole_segments = hole_segments.into_iter().map(Seg::reversed).collect();
        stored_segments.extend(hole_segments.iter().map(stored_segment));
        let hole_pieces: Vec<Piece> = (0..hole_segments.len())
            .map(|index| Piece {
                start: index,
                end: index + 1,
                spline: false,
            })
            .collect();
        let (hole_bottom, hole_top) = build_loop_faces(
            &mut builder,
            &hole_segments,
            &hole_pieces,
            &base,
            &top_frame,
            along,
            height,
            &mut faces,
        )?;
        bottom_wires.push(Wire {
            outer: false,
            kind: WireKind::Edges(reverse_edges(&hole_bottom)),
        });
        top_wires.push(Wire {
            outer: false,
            kind: WireKind::Edges(hole_top),
        });
    }

    let bottom_frame = Frame::with_x(planar.origin, -along, base.x())?;
    faces.push(trimmed_plane(&mut builder, bottom_frame, bottom_wires)?);
    faces.push(trimmed_plane(&mut builder, top_frame, top_wires)?);

    let mut shape = builder.finish();
    let index = std::sync::Arc::new(ProfileIndex::new(&stored_segments));
    shape.add_solid(
        Shell { faces },
        SolidClass::ProfilePrism {
            frame: base,
            height,
            segments: stored_segments,
            index,
        },
    );
    Ok(shape)
}

/// The stored form of one profile segment for exact membership tests.
fn stored_segment(segment: &Seg) -> ProfileSegment {
    match *segment {
        Seg::Line { a, b } => ProfileSegment::Line { a, b },
        Seg::Arc {
            a,
            b,
            center,
            radius,
            start,
            sweep,
        } => ProfileSegment::Arc {
            a,
            b,
            center,
            radius,
            start,
            sweep,
        },
    }
}

/// The angle (in the profile frame) for the seam of the cylinder that the arcs
/// on circle `(center, radius)` sweep: the middle of the widest stretch of the
/// circle no arc covers, or, when the arcs cover the whole circle, the start of
/// one of them (a corner between two faces of that same cylinder).
fn seam_angle(segments: &[Seg], center: (f64, f64), radius: f64) -> f64 {
    let tolerance = 1e-9 * (radius + center.0.abs() + center.1.abs());
    let mut spans: Vec<(f64, f64)> = segments
        .iter()
        .filter_map(|segment| match *segment {
            Seg::Arc {
                center: c,
                radius: r,
                start,
                sweep,
                ..
            } if dist2(c, center) <= tolerance && (r - radius).abs() <= tolerance => {
                let low = if sweep > 0.0 { start } else { start + sweep };
                Some((low.rem_euclid(TAU), sweep.abs()))
            }
            _ => None,
        })
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let Some(&(first, _)) = spans.first() else {
        return 0.0;
    };
    let mut best = (0.0_f64, first);
    for (index, &(low, width)) in spans.iter().enumerate() {
        let end = low + width;
        let next = match spans.get(index + 1) {
            Some(&(next_low, _)) => next_low,
            None => first + TAU,
        };
        let gap = next - end;
        if gap > best.0 {
            best = (gap, end + 0.5 * gap);
        }
    }
    if best.0 <= 1e-9 { first } else { best.1 }
}

/// Revolve a closed planar profile of lines and arcs a full turn about the
/// axis through `at` along `dir`.
///
/// A line sweeps a plane, cylinder or cone; an arc centred on the axis sweeps
/// a sphere band and any other arc a torus band, as long as the arc itself
/// stays off the axis or only touches it at a point (a horn torus).
pub fn make_revolve_profile(
    corners: &[Vec3],
    through: &[Option<Vec3>],
    at: Vec3,
    dir: Vec3,
    angle_deg: f64,
) -> Result<Shape, ShapeError> {
    let (corners, through) = close_profile(corners, through);
    if !at.is_finite() {
        return Err(ShapeError::NotFinite);
    }
    let dir = dir.normalized().ok_or(ShapeError::InvalidParameter {
        name: "dir",
        value: dir.norm(),
        reason: "the revolve axis needs a finite, non-zero direction",
    })?;
    if !dir.is_finite() {
        return Err(ShapeError::NotFinite);
    }
    if !angle_deg.is_finite() || angle_deg <= 0.0 || angle_deg > 360.0 {
        return Err(ShapeError::InvalidParameter {
            name: "angle_deg",
            value: angle_deg,
            reason: "the angle must be greater than zero and at most 360 degrees",
        });
    }
    let planar = plane_of(&corners, &through)?;
    let normal = planar.normal;
    let mut all = corners.clone();
    all.extend(through.iter().flatten().copied());
    let scale = extent(&all);
    if normal.dot(dir).abs() > 1e-7 {
        return Err(ShapeError::InvalidParameter {
            name: "polygon",
            value: normal.dot(dir),
            reason: "the polygon must lie in a plane that contains the revolve axis",
        });
    }
    if (at - planar.origin).dot(normal).abs() > 1e-7 * scale {
        return Err(ShapeError::InvalidParameter {
            name: "polygon",
            value: (at - planar.origin).dot(normal),
            reason: "the polygon's plane must contain the revolve axis",
        });
    }
    let mut radial = normal
        .cross(dir)
        .normalized()
        .ok_or(ShapeError::DegenerateEdge)?;
    if corners.iter().all(|point| (*point - at).dot(radial) <= 0.0) {
        radial = -radial;
    }
    let tolerance = 1e-9 * scale;
    // 2D coordinates: x is the distance from the axis, y the height on it.
    let (segments, _) = segments_in(&corners, &through, at, radial, dir)?;
    for (i, segment) in segments.iter().enumerate() {
        let lowest = match *segment {
            Seg::Line { a, b } => a.0.min(b.0),
            Seg::Arc {
                a,
                b,
                center,
                radius,
                start,
                sweep,
            } => {
                if on_arc(start, sweep, PI, 0.0) {
                    center.0 - radius
                } else {
                    a.0.min(b.0)
                }
            }
        };
        if lowest < -tolerance {
            return Err(bad(format!(
                "segment {i} of the profile crosses the revolve axis (it reaches {lowest:.6} \
                 on the other side); the profile must stay on one side of the axis"
            )));
        }
    }
    if (angle_deg - 360.0).abs() > 1e-12 {
        return make_revolve_profile_partial(
            &segments,
            at,
            dir,
            radial,
            angle_deg.to_radians(),
            tolerance,
        );
    }

    let frame_at = |height: f64| Frame::with_x(at + dir * height, dir, radial);
    let mut builder = ShapeBuilder::new();
    let count = segments.len();
    let mut vertices = Vec::with_capacity(count);
    let mut circles: Vec<Option<EdgeId>> = Vec::with_capacity(count);
    for segment in &segments {
        let (r, z) = segment.a();
        let r = r.max(0.0);
        let point = at + dir * z + radial * r;
        if r > tolerance {
            let frame = frame_at(z)?;
            let circle = Circle::new(frame, r)?;
            let vertex = builder.add_vertex(point);
            let edge = builder.add_edge(EdgeCurve::Circle(circle), 0.0, TAU, vertex, vertex);
            vertices.push(vertex);
            circles.push(Some(edge));
        } else {
            vertices.push(builder.add_vertex(point));
            circles.push(None);
        }
    }

    let mut faces = Vec::with_capacity(count);
    for (i, segment) in segments.iter().enumerate() {
        let j = (i + 1) % count;
        let (ri, zi) = segment.a();
        let (rj, zj) = segments[j].a();
        match *segment {
            Seg::Line { .. } => {
                if ri <= tolerance && rj <= tolerance {
                    // On the axis: sweeps nothing.
                    continue;
                }
                if (zi - zj).abs() <= tolerance {
                    let (inner, outer) = if ri <= rj { (ri, rj) } else { (rj, ri) };
                    let surface = FaceSurface::Plane(Plane::new(frame_at(zi)?));
                    let domain = if inner <= tolerance {
                        FaceDomain::Disk { radius: outer }
                    } else {
                        FaceDomain::Annulus { inner, outer }
                    };
                    let outer_edge =
                        circles[if ri >= rj { i } else { j }].ok_or(ShapeError::DegenerateEdge)?;
                    let mut natural = vec![vec![OrientedEdge {
                        edge: outer_edge,
                        forward: true,
                    }]];
                    if inner > tolerance {
                        let inner_edge = circles[if ri >= rj { j } else { i }]
                            .ok_or(ShapeError::DegenerateEdge)?;
                        natural.push(vec![OrientedEdge {
                            edge: inner_edge,
                            forward: false,
                        }]);
                    }
                    // Outward is to the right of travel: (dz, -dr).
                    let outward = dir * (-(rj - ri));
                    let same = dir.dot(outward) > 0.0;
                    faces.push(add_face(&mut builder, surface, domain, same, natural));
                    continue;
                }
                let (low, high) = if zi < zj { (i, j) } else { (j, i) };
                let (rl, zl) = segments[low].a();
                let (rh, zh) = segments[high].a();
                let base = frame_at(zl)?;
                let surface = if (rh - rl).abs() <= tolerance {
                    FaceSurface::Cylinder(Cylinder::new(base, rl.max(0.0))?)
                } else {
                    FaceSurface::Cone(Cone::new(base, rl.max(0.0), (rh - rl).atan2(zh - zl))?)
                };
                let slant = (zh - zl).hypot(rh - rl);
                let domain = FaceDomain::Rectangle {
                    u0: 0.0,
                    u1: TAU,
                    v0: 0.0,
                    v1: slant,
                };
                let seam = builder.line_walk(vertices[low], vertices[high])?;
                let natural = band_wire(circles[low], seam, circles[high]);
                let outward = radial * (zj - zi) + dir * (-(rj - ri));
                let same = natural_dot(&surface, 0.5 * slant, outward)? > 0.0;
                faces.push(add_face(&mut builder, surface, domain, same, vec![natural]));
            }
            Seg::Arc {
                center,
                radius,
                start,
                sweep,
                ..
            } => {
                let (rc, zc) = center;
                let frame = frame_at(zc)?;
                let (surface, v_a, v_b) = if rc.abs() <= tolerance {
                    let latitude = |r: f64, z: f64| (z - zc).atan2(r.max(0.0));
                    (
                        FaceSurface::Sphere(Sphere::new(frame, radius)?),
                        latitude(ri, zi),
                        latitude(rj, zj),
                    )
                } else {
                    // The arc segment itself stays off the axis (or touches it
                    // at a point, a horn torus); only the supporting circle
                    // may cross the axis, and the face covers just the band
                    // the arc sweeps.
                    let v_a = start.rem_euclid(TAU);
                    (
                        FaceSurface::Torus(Torus::new(frame, rc, radius)?),
                        v_a,
                        v_a + sweep,
                    )
                };
                let (low, high, v0, v1) = if v_a < v_b {
                    (i, j, v_a, v_b)
                } else {
                    (j, i, v_b, v_a)
                };
                if v1 - v0 <= 1e-12 {
                    return Err(ShapeError::DegenerateEdge);
                }
                // The seam: the arc itself in the profile plane, with its
                // parameter equal to the surface's v.
                let seam_centre = if rc.abs() <= tolerance { 0.0 } else { rc };
                let seam_frame = Frame::with_x(
                    at + dir * zc + radial * seam_centre,
                    radial.cross(dir),
                    radial,
                )?;
                let seam_circle = Circle::new(seam_frame, radius)?;
                let seam = builder.add_edge(
                    EdgeCurve::Circle(seam_circle),
                    v0,
                    v1,
                    vertices[low],
                    vertices[high],
                );
                let natural = band_wire(
                    circles[low],
                    OrientedEdge {
                        edge: seam,
                        forward: true,
                    },
                    circles[high],
                );
                let domain = FaceDomain::Rectangle {
                    u0: 0.0,
                    u1: TAU,
                    v0,
                    v1,
                };
                // Outward is away from the centre on a counter-clockwise arc.
                let middle = start + 0.5 * sweep;
                let away = radial * middle.cos() + dir * middle.sin();
                let outward = if sweep > 0.0 { away } else { -away };
                let same = natural_dot(&surface, 0.5 * (v0 + v1), outward)? > 0.0;
                faces.push(add_face(&mut builder, surface, domain, same, vec![natural]));
            }
        }
    }

    // Axis corners swept by nothing (the profile edge that lies on the axis)
    // are not part of the solid; keep them out of the shape so inspect and
    // STEP export do not report free vertices.
    builder.prune_unused();
    let mut shape = builder.finish();
    shape.add_solid(Shell { faces }, SolidClass::General);
    Ok(shape)
}

/// The boundary of a plane sector in the plane's own `(u, v)` parameters.
/// Only validation samples this loop; the mass integrates the exact wires.
fn sector_loop(outer: f64, inner: f64, angle: f64) -> Vec<(f64, f64)> {
    const SEGMENTS: usize = 48;
    let mut points = Vec::with_capacity(2 * SEGMENTS + 2);
    for step in 0..=SEGMENTS {
        let phi = angle * step as f64 / SEGMENTS as f64;
        points.push((outer * phi.cos(), outer * phi.sin()));
    }
    points.push((inner * angle.cos(), inner * angle.sin()));
    if inner > 0.0 {
        for step in (0..SEGMENTS).rev() {
            let phi = angle * step as f64 / SEGMENTS as f64;
            points.push((inner * phi.cos(), inner * phi.sin()));
        }
    }
    points
}

/// Revolve a closed profile of lines and arcs through `angle` radians, less
/// than a full turn: the same swept surfaces as the full turn, cut off at
/// azimuth zero and `angle` and closed by plane copies of the profile.
fn make_revolve_profile_partial(
    segments: &[Seg],
    at: Vec3,
    dir: Vec3,
    radial: Vec3,
    angle: f64,
    tolerance: f64,
) -> Result<Shape, ShapeError> {
    let count = segments.len();
    let tangent = dir.cross(radial);
    let end_radial = radial * angle.cos() + tangent * angle.sin();
    let end_tangent = tangent * angle.cos() - radial * angle.sin();
    let cap0 = Frame::with_x(at, -tangent, radial)?;
    let cap1 = Frame::with_x(at, end_tangent, end_radial)?;
    let point_at = |r: f64, z: f64, phi: f64| {
        let radius = r.max(0.0);
        at + dir * z + radial * (radius * phi.cos()) + tangent * (radius * phi.sin())
    };
    let frame_at = |height: f64| Frame::with_x(at + dir * height, dir, radial);

    let mut builder = ShapeBuilder::new();
    let mut start = Vec::with_capacity(count);
    let mut end = Vec::with_capacity(count);
    for segment in segments {
        let (r, z) = segment.a();
        start.push(builder.vertex_at(point_at(r, z, 0.0)));
        end.push(builder.vertex_at(point_at(r, z, angle)));
    }
    // Each profile corner off the axis sweeps a partial circle about the axis.
    let mut corner_arcs: Vec<Option<EdgeId>> = Vec::with_capacity(count);
    for (i, segment) in segments.iter().enumerate() {
        let (r, z) = segment.a();
        let radius = r.max(0.0);
        if radius > tolerance {
            let frame = frame_at(z)?;
            let circle = Circle::new(frame, radius)?;
            corner_arcs.push(Some(builder.add_edge(
                EdgeCurve::Circle(circle),
                0.0,
                angle,
                start[i],
                end[i],
            )));
        } else {
            corner_arcs.push(None);
        }
    }

    // One exact edge per profile segment at each end of the sweep, shared by
    // the swept face and the plane cap that closes it. Each runs from the
    // segment's first corner to its second in the profile's own order.
    let mut profile_start = Vec::with_capacity(count);
    let mut profile_end = Vec::with_capacity(count);
    for (i, segment) in segments.iter().enumerate() {
        let j = (i + 1) % count;
        match *segment {
            Seg::Line { .. } => {
                profile_start.push(builder.line_walk(start[i], start[j])?);
                profile_end.push(builder.line_walk(end[i], end[j])?);
            }
            Seg::Arc {
                center,
                radius,
                start: arc_start,
                sweep,
                ..
            } => {
                let start_center = at + dir * center.1 + radial * center.0;
                let start_toward = radial * arc_start.cos() + dir * arc_start.sin();
                let start_axis = if sweep > 0.0 {
                    radial.cross(dir)
                } else {
                    radial.cross(dir) * -1.0
                };
                let start_circle = Circle::new(
                    Frame::with_x(start_center, start_axis, start_toward)?,
                    radius,
                )?;
                let start_edge = builder.add_edge(
                    EdgeCurve::Circle(start_circle),
                    0.0,
                    sweep.abs(),
                    start[i],
                    start[j],
                );
                profile_start.push(OrientedEdge {
                    edge: start_edge,
                    forward: true,
                });

                let end_center = at + dir * center.1 + end_radial * center.0;
                let end_toward = end_radial * arc_start.cos() + dir * arc_start.sin();
                let end_axis = if sweep > 0.0 {
                    end_radial.cross(dir)
                } else {
                    end_radial.cross(dir) * -1.0
                };
                let end_circle =
                    Circle::new(Frame::with_x(end_center, end_axis, end_toward)?, radius)?;
                let end_edge = builder.add_edge(
                    EdgeCurve::Circle(end_circle),
                    0.0,
                    sweep.abs(),
                    end[i],
                    end[j],
                );
                profile_end.push(OrientedEdge {
                    edge: end_edge,
                    forward: true,
                });
            }
        }
    }

    let mut faces = Vec::with_capacity(count + 2);
    for (i, segment) in segments.iter().enumerate() {
        let j = (i + 1) % count;
        let (ri, zi) = segment.a();
        let (rj, zj) = segments[j].a();
        match *segment {
            Seg::Line { .. } => {
                if ri <= tolerance && rj <= tolerance {
                    continue;
                }
                if (zi - zj).abs() <= tolerance {
                    let (outer, inner) = if ri >= rj { (i, j) } else { (j, i) };
                    let frame = frame_at(zi)?;
                    let surface = FaceSurface::Plane(Plane::new(frame));
                    let mut edges = Vec::with_capacity(4);
                    if let Some(edge) = corner_arcs[outer] {
                        edges.push(OrientedEdge {
                            edge,
                            forward: true,
                        });
                    }
                    let mut end_line = profile_end[i];
                    if outer != i {
                        end_line.forward = !end_line.forward;
                    }
                    edges.push(end_line);
                    if let Some(edge) = corner_arcs[inner] {
                        edges.push(OrientedEdge {
                            edge,
                            forward: false,
                        });
                    }
                    let mut start_line = profile_start[i];
                    if inner != i {
                        start_line.forward = !start_line.forward;
                    }
                    edges.push(start_line);
                    let domain = FaceDomain::Trimmed {
                        loops: vec![sector_loop(ri.max(rj), ri.min(rj), angle)],
                    };
                    // Outward is to the right of travel: (dz, -dr).
                    let outward = dir * (-(rj - ri));
                    let same = dir.dot(outward) > 0.0;
                    faces.push(add_face(&mut builder, surface, domain, same, vec![edges]));
                    continue;
                }
                let (low, high) = if zi < zj { (i, j) } else { (j, i) };
                let (rl, zl) = segments[low].a();
                let (rh, zh) = segments[high].a();
                let base = frame_at(zl)?;
                let surface = if (rh - rl).abs() <= tolerance {
                    FaceSurface::Cylinder(Cylinder::new(base, rl.max(0.0))?)
                } else {
                    FaceSurface::Cone(Cone::new(base, rl.max(0.0), (rh - rl).atan2(zh - zl))?)
                };
                let slant = (zh - zl).hypot(rh - rl);
                let domain = FaceDomain::Rectangle {
                    u0: 0.0,
                    u1: angle,
                    v0: 0.0,
                    v1: slant,
                };
                let mut start_seam = profile_start[i];
                let mut end_seam = profile_end[i];
                if low != i {
                    start_seam.forward = !start_seam.forward;
                    end_seam.forward = !end_seam.forward;
                }
                let mut edges = Vec::with_capacity(4);
                if let Some(edge) = corner_arcs[low] {
                    edges.push(OrientedEdge {
                        edge,
                        forward: true,
                    });
                }
                edges.push(end_seam);
                if let Some(edge) = corner_arcs[high] {
                    edges.push(OrientedEdge {
                        edge,
                        forward: false,
                    });
                }
                edges.push(OrientedEdge {
                    edge: start_seam.edge,
                    forward: !start_seam.forward,
                });
                let outward = radial * (zj - zi) + dir * (-(rj - ri));
                let same = natural_dot(&surface, 0.5 * slant, outward)? > 0.0;
                faces.push(add_face(&mut builder, surface, domain, same, vec![edges]));
            }
            Seg::Arc {
                center,
                radius,
                start: arc_start,
                sweep,
                ..
            } => {
                let (rc, zc) = center;
                let frame = frame_at(zc)?;
                let (surface, v_a, v_b) = if rc.abs() <= tolerance {
                    let latitude = |r: f64, z: f64| (z - zc).atan2(r.max(0.0));
                    (
                        FaceSurface::Sphere(Sphere::new(frame, radius)?),
                        latitude(ri, zi),
                        latitude(rj, zj),
                    )
                } else {
                    // The arc segment itself stays off the axis (or touches it
                    // at a point, a horn torus); only the supporting circle
                    // may cross the axis, and the face covers just the band
                    // the arc sweeps.
                    let v_a = arc_start.rem_euclid(TAU);
                    (
                        FaceSurface::Torus(Torus::new(frame, rc, radius)?),
                        v_a,
                        v_a + sweep,
                    )
                };
                let (low, high, v0, v1) = if v_a < v_b {
                    (i, j, v_a, v_b)
                } else {
                    (j, i, v_b, v_a)
                };
                if v1 - v0 <= 1e-12 {
                    return Err(ShapeError::DegenerateEdge);
                }
                let mut seam_start = profile_start[i];
                let mut seam_end = profile_end[i];
                if low != i {
                    seam_start.forward = !seam_start.forward;
                    seam_end.forward = !seam_end.forward;
                }
                let mut edges = Vec::with_capacity(4);
                if let Some(edge) = corner_arcs[low] {
                    edges.push(OrientedEdge {
                        edge,
                        forward: true,
                    });
                }
                edges.push(seam_end);
                if let Some(edge) = corner_arcs[high] {
                    edges.push(OrientedEdge {
                        edge,
                        forward: false,
                    });
                }
                edges.push(OrientedEdge {
                    edge: seam_start.edge,
                    forward: !seam_start.forward,
                });
                let domain = FaceDomain::Rectangle {
                    u0: 0.0,
                    u1: angle,
                    v0,
                    v1,
                };
                let middle = arc_start + 0.5 * sweep;
                let away = radial * middle.cos() + dir * middle.sin();
                let outward = if sweep > 0.0 { away } else { -away };
                let same = natural_dot(&surface, 0.5 * (v0 + v1), outward)? > 0.0;
                faces.push(add_face(&mut builder, surface, domain, same, vec![edges]));
            }
        }
    }

    // The two plane copies of the profile at azimuth zero and `angle`. Their
    // Z axes point outwards along the sweep, so the wires run counter-clockwise
    // in their own charts.
    faces.push(trimmed_plane(
        &mut builder,
        cap0,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(profile_start),
        }],
    )?);
    let mut cap1_wire = Vec::with_capacity(count);
    for step in 0..count {
        let a = (count - step) % count;
        let b = (a + count - 1) % count;
        let mut edge = profile_end[b];
        edge.forward = !edge.forward;
        cap1_wire.push(edge);
    }
    faces.push(trimmed_plane(
        &mut builder,
        cap1,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(cap1_wire),
        }],
    )?);

    let mut shape = builder.finish();
    shape.add_solid(Shell { faces }, SolidClass::General);
    Ok(shape)
}

/// The wire of a band swept by one segment, counter-clockwise in the surface's
/// `(u, v)`: the lower circle, the seam up, the upper circle back, the seam down.
///
/// The seam is oriented from the lower circle to the upper one: a straight edge
/// is stored from the lower vertex id to the higher one, which is not always
/// the direction the wire needs.
fn band_wire(low: Option<EdgeId>, seam: OrientedEdge, high: Option<EdgeId>) -> Vec<OrientedEdge> {
    let mut edges = Vec::with_capacity(4);
    if let Some(circle) = low {
        edges.push(OrientedEdge {
            edge: circle,
            forward: true,
        });
    }
    edges.push(seam);
    if let Some(circle) = high {
        edges.push(OrientedEdge {
            edge: circle,
            forward: false,
        });
    }
    edges.push(OrientedEdge {
        edge: seam.edge,
        forward: !seam.forward,
    });
    edges
}

/// The surface's own normal at `u = 0`, `v`, dotted with `outward`.
fn natural_dot(surface: &FaceSurface, v: f64, outward: Vec3) -> Result<f64, ShapeError> {
    let (_, du, dv) = surface.d1(0.0, v)?;
    Ok(du.cross(dv).dot(outward))
}

/// Add a revolved face, reversing its natural wires when its normal is inward.
fn add_face(
    builder: &mut ShapeBuilder,
    surface: FaceSurface,
    domain: FaceDomain,
    same_sense: bool,
    natural: Vec<Vec<OrientedEdge>>,
) -> usize {
    let wires = natural
        .into_iter()
        .enumerate()
        .map(|(index, mut edges)| {
            if !same_sense {
                edges.reverse();
                for edge in &mut edges {
                    edge.forward = !edge.forward;
                }
            }
            Wire {
                outer: index == 0,
                kind: WireKind::Edges(edges),
            }
        })
        .collect();
    builder.add_face(surface, domain, same_sense, wires)
}
