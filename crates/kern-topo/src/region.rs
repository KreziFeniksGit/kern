//! The chart of a trimmed face: its boundary wires mapped to the surface's own
//! parameters, and a triangulation of the region they enclose.
//!
//! Ported from the idea of OCCT `src/BRepMesh/BRepMesh_ShapeTool.cxx` and
//! `BRepTopAdaptor_FClass2d` (tag V7_8_1): a face is a region of its surface,
//! so its wires are classified in the surface's 2D parameter space. Changed for
//! Rust on 2026-12-14: the region is sampled directly from the exact edge
//! curves and ear-clipped, with holes bridged to the outer wire first, because
//! the booleans need one consistent triangulation for both mass properties and
//! the mesh.
//!
//! The samples are exact points of the edge curves; only the chords between
//! them approximate the boundary. That is why a trimmed face's own mass
//! properties are close but not exact, while the STEP file keeps the exact
//! curves and surfaces.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, TAU};

use kern_math::Vec3;

use crate::error::ShapeError;
use crate::shape::{EdgeCurve, FaceDomain, FaceId, FaceSurface, OrientedEdge, Shape, WireKind};

/// Chords per full turn for the general chart loop of a face. A feature that
/// rewrites a curved boundary asks for a finer rate explicitly, because its
/// chart is integrated for the mass properties.
const CHART_LOOP_SAMPLES: f64 = 128.0;

/// The face's wires as closed loops of `(u, v)` points, outer first.
///
/// Points are projected onto the face's surface; a periodic angle is unwrapped
/// along the loop so a circle does not jump by `2 pi` halfway round.
pub fn face_loops(shape: &Shape, face_id: FaceId) -> Result<Vec<Vec<(f64, f64)>>, ShapeError> {
    let face = shape.face(face_id);
    let mut loops = Vec::with_capacity(face.wires.len());
    for wire in &face.wires {
        match &wire.kind {
            WireKind::Vertex(_) => continue,
            WireKind::Edges(edges) => {
                let points = wire_loop(shape, &face.surface, edges, CHART_LOOP_SAMPLES)?;
                if points.len() >= 3 {
                    loops.push(points);
                }
            }
        }
    }
    if loops.is_empty() {
        return Err(ShapeError::BadFaceDomain { face: face_id });
    }
    Ok(normalize_loops(&face.surface, loops))
}

/// How close a loop's unwrapped turn must be to a whole `2 pi` to count as
/// winding about a chart pole. A closed loop projected through a dense traced
/// curve is not sampled exactly at its endpoints, so a few thousandths of a
/// turn are lost; a genuine winding loop is still within a hundredth.
pub const WINDING_TURNS: f64 = 0.02;

/// Whether a sampled loop already contains a chart seam edge: a straight run
/// at constant `u` that changes `v`. A face that wraps the periodic direction
/// stores its own seam (a cylinder or cone side, or a sphere with a meridian
/// cut), and the chart polygon then already closes the region. Such a loop is
/// not a winding cap and must not get a pole seam added on top.
pub fn loop_has_seam(points: &[(f64, f64)]) -> bool {
    if points.len() < 3 {
        return false;
    }
    // A seam edge keeps `u` fixed to rounding error. A smooth loop that turns
    // vertically in the chart (a circle in a plane parallel to the sphere's
    // axis reaches its extreme azimuth there) can have two neighbouring samples
    // with nearly the same `u` without being an edge, so do not take a single
    // short vertical step for a seam.
    let vertical = |a: (f64, f64), b: (f64, f64)| {
        let scale = a.0.abs().max(b.0.abs()).max(1.0);
        (b.0 - a.0).abs() <= 1e-12 * scale && (b.1 - a.1).abs() > 1e-9
    };
    // A curved seam edge (a meridian arc) is sampled densely, so at least two
    // consecutive steps keep the same `u`.
    if points
        .windows(3)
        .any(|triple| vertical(triple[0], triple[1]) && vertical(triple[1], triple[2]))
    {
        return true;
    }
    // A straight seam edge contributes one step, which spans a real part of
    // the loop's v range, not a chord between two samples around an extremum.
    let (low, high) = points
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), point| {
            (low.min(point.1), high.max(point.1))
        });
    let span = high - low;
    points
        .windows(2)
        .any(|pair| vertical(pair[0], pair[1]) && (pair[1].1 - pair[0].1).abs() > 0.05 * span)
}

/// A wire's edges without the out-and-back seam copies a writer adds to cut a
/// closed chart open. An edge the wire walks both forward and backward bounds
/// no region of its own: the two walks cancel in space, so it is not part of
/// the face's trim boundary.
pub fn without_seam_pairs(edges: &[crate::shape::OrientedEdge]) -> Vec<crate::shape::OrientedEdge> {
    use std::collections::HashMap;
    let mut seen: HashMap<crate::shape::EdgeId, [bool; 2]> = HashMap::new();
    for oriented in edges {
        seen.entry(oriented.edge).or_default()[usize::from(oriented.forward)] = true;
    }
    edges
        .iter()
        .filter(|oriented| {
            seen.get(&oriented.edge)
                .is_none_or(|ways| !(ways[0] && ways[1]))
        })
        .copied()
        .collect()
}

/// Whether a sequence of oriented edges is one closed chain in space: each
/// edge ends where the next begins, and the last ends where the first begins.
/// An out-and-back seam removes cleanly only when what is left is such a chain.
pub fn wire_closes(shape: &Shape, edges: &[crate::shape::OrientedEdge]) -> bool {
    if edges.is_empty() {
        return false;
    }
    let mut ends = Vec::with_capacity(edges.len());
    let mut scale = 1.0_f64;
    for oriented in edges {
        let edge = shape.edge(oriented.edge);
        let (t0, t1) = if oriented.forward {
            (edge.first, edge.last)
        } else {
            (edge.last, edge.first)
        };
        let (Ok(start), Ok(end)) = (edge.curve.point(t0), edge.curve.point(t1)) else {
            return false;
        };
        scale = scale.max(start.norm()).max(end.norm());
        ends.push((start, end));
    }
    let tolerance = 1e-6 * scale;
    (0..ends.len()).all(|index| {
        let next = (index + 1) % ends.len();
        ends[index].1.distance(ends[next].0) <= tolerance
    })
}

/// Whether a chart loop winds one whole turn about a pole.
///
/// A tilted circle on a sphere need not be a latitude line, but if the cap it
/// bounds contains a chart pole its unwrapped `u` still ends a turn away from
/// where it began. Its chart polygon is then a thin band whose area says
/// nothing about the region; the loop plus a seam to the pole does.
pub fn loop_winds(points: &[(f64, f64)]) -> bool {
    if points.len() < 3 || loop_has_seam(points) {
        return false;
    }
    let turn = points[points.len() - 1].0 - points[0].0;
    let k = (turn / TAU).round();
    k.abs() == 1.0 && (turn - k * TAU).abs() <= WINDING_TURNS * TAU
}

/// The closed chart region on the material side of a winding loop.
///
/// The loop is open in the unwrapped chart: it starts at `(u0, v0)` and ends
/// at `(u0 + k turn, v0)`. The missing seam runs from the end up (or down) to
/// the pole and back to the start, which closes the region containing that
/// pole. `same_sense` flips which pole holds material, exactly as the wire's
/// orientation is taken against the face's outward normal.
pub fn winding_region(points: &[(f64, f64)], same_sense: bool) -> Option<Vec<(f64, f64)>> {
    if !loop_winds(points) {
        return None;
    }
    let turn = points[points.len() - 1].0 - points[0].0;
    let north = (turn > 0.0) == same_sense;
    let pole = if north { FRAC_PI_2 } else { -FRAC_PI_2 };
    let first = points[0];
    let low = first.0.min(first.0 + turn);
    let high = first.0.max(first.0 + turn);
    let slack = 1e-9 * (1.0 + high.abs());
    let stays_in_window = points
        .iter()
        .all(|point| point.0 >= low - slack && point.0 <= high + slack);
    // A winding boundary is a closed curve on the surface, so its unwrapped
    // chart walk can wander past its own start meridian. Cutting it at that
    // meridian then folds the chart polygon over itself and hides or invents
    // points near the fold. Move the cut to a meridian the boundary crosses
    // exactly once so the one-turn polygon stays simple.
    let boundary = if stays_in_window {
        points.to_vec()
    } else {
        recut_winding_loop(points, turn)?
    };
    let start = boundary[0];
    let end = *boundary.last()?;
    let mut polygon = boundary;
    polygon.push((end.0, pole));
    polygon.push((start.0, pole));
    if signed_area(&polygon) < 0.0 {
        polygon.reverse();
    }
    Some(polygon)
}

/// Re-cut a winding loop open at a meridian it crosses once, in the same
/// winding direction, from `(u_cut, v_cut)` to `(u_cut + turn, v_cut)`.
fn recut_winding_loop(points: &[(f64, f64)], turn: f64) -> Option<Vec<(f64, f64)>> {
    let scale = points
        .iter()
        .map(|point| point.0.abs().max(point.1.abs()))
        .fold(1.0_f64, f64::max);
    let tolerance = 1e-9 * scale;
    let first = points[0];
    let mut vertices = points.to_vec();
    let mut previous = first.0;
    for point in vertices.iter_mut().skip(1) {
        let shift = ((previous - point.0) / TAU).round() * TAU;
        point.0 += shift;
        previous = point.0;
    }
    let closing = (first.0 + turn, first.1);
    if let Some(&last) = vertices.last() {
        if vertices.len() > 2
            && (last.0 - closing.0).abs() <= tolerance
            && (last.1 - closing.1).abs() <= tolerance
        {
            vertices.pop();
        }
    }
    let count = vertices.len();
    if count < 3 {
        return None;
    }
    let direction = turn.signum();
    let crossing = |theta: f64| -> Option<(usize, f64)> {
        let mut found = None;
        let mut crossings = 0usize;
        for index in 0..count {
            let a = vertices[index];
            let b = if index + 1 < count {
                vertices[index + 1]
            } else {
                closing
            };
            let (low, high, forward) = if b.0 >= a.0 {
                (a.0, b.0, true)
            } else {
                (b.0, a.0, false)
            };
            if high - low <= 1e-12 {
                continue;
            }
            let low_j = ((low - theta) / TAU).ceil() as i64;
            let high_j = ((high - theta) / TAU).floor() as i64;
            for j in low_j..=high_j {
                let level = theta + j as f64 * TAU;
                if level > low + 1e-9 && level < high - 1e-9 {
                    crossings += 1;
                    if crossings > 1 || forward != (direction > 0.0) {
                        return None;
                    }
                    found = Some((index, level));
                }
            }
        }
        if crossings == 1 { found } else { None }
    };
    let mut azimuths: Vec<f64> = vertices
        .iter()
        .map(|point| point.0.rem_euclid(TAU))
        .collect();
    azimuths.sort_by(|a, b| a.total_cmp(b));
    let mut gaps: Vec<(f64, f64)> = Vec::with_capacity(count);
    for index in 0..count {
        let low = azimuths[index];
        let high = if index + 1 < count {
            azimuths[index + 1]
        } else {
            azimuths[0] + TAU
        };
        let width = high - low;
        if width > 1e-12 {
            gaps.push((width, (low + 0.5 * width).rem_euclid(TAU)));
        }
    }
    gaps.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut chosen = None;
    for &(_, theta) in &gaps {
        if let Some(found) = crossing(theta) {
            chosen = Some(found);
            break;
        }
    }
    let (edge, level) = chosen?;
    let a = vertices[edge];
    let b = if edge + 1 < count {
        vertices[edge + 1]
    } else {
        closing
    };
    let t = (level - a.0) / (b.0 - a.0);
    let cut_v = a.1 + (b.1 - a.1) * t;
    let mut boundary: Vec<(f64, f64)> = Vec::with_capacity(count + 2);
    boundary.push((level, cut_v));
    let mut previous = level;
    for step in 1..=count {
        let index = (edge + step) % count;
        let vertex = vertices[index];
        let shift = ((previous - vertex.0) / TAU).round() * TAU;
        let u = vertex.0 + shift;
        if u < level.min(level + turn) - tolerance
            || u > level.max(level + turn) + tolerance
            || (u - previous).abs() > std::f64::consts::PI + tolerance
        {
            return None;
        }
        boundary.push((u, vertex.1));
        previous = u;
    }
    let end = (level + turn, cut_v);
    if boundary.last().is_some_and(|&last| {
        (last.0 - end.0).abs() <= tolerance && (last.1 - end.1).abs() <= tolerance
    }) {
        if let Some(last) = boundary.last_mut() {
            *last = end;
        }
    } else {
        boundary.push(end);
    }
    Some(boundary)
}

/// Put a face's chart loops in the order and orientation the triangulator
/// expects: the outer loop first and counter-clockwise, the holes clockwise,
/// and every hole inside the outer loop's `u` window.
fn normalize_loops(surface: &FaceSurface, mut loops: Vec<Vec<(f64, f64)>>) -> Vec<Vec<(f64, f64)>> {
    if loops.is_empty() {
        return loops;
    }
    // Outer first: the loop with the largest absolute area, then reverse every
    // loop so the outer one is counter-clockwise.
    let mut outer_index = 0;
    let mut largest = 0.0_f64;
    for (index, loop_points) in loops.iter().enumerate() {
        let area = signed_area(loop_points).abs();
        if area > largest {
            largest = area;
            outer_index = index;
        }
    }
    if outer_index != 0 {
        loops.swap(0, outer_index);
    }
    if signed_area(&loops[0]) < 0.0 {
        for loop_points in &mut loops {
            loop_points.reverse();
        }
    }
    for loop_points in loops.iter_mut().skip(1) {
        if signed_area(loop_points) > 0.0 {
            loop_points.reverse();
        }
    }
    // On a surface periodic in `u`, a hole's whole-turn offset is arbitrary:
    // the same curve sits at `u + 2 pi k`. Bring each hole into the outer
    // loop's `u` window before the region is triangulated, or the hole looks
    // like it lies beside the face instead of in it.
    if matches!(
        surface,
        FaceSurface::Cylinder(_)
            | FaceSurface::Sphere(_)
            | FaceSurface::Cone(_)
            | FaceSurface::Torus(_)
    ) {
        let (outer_min, outer_max) = u_range(&loops[0]);
        for hole in loops.iter_mut().skip(1) {
            let (hole_min, hole_max) = u_range(hole);
            let shift = (-2..=2)
                .map(|turns| f64::from(turns) * TAU)
                .find(|shift| hole_min + shift >= outer_min && hole_max + shift <= outer_max)
                .unwrap_or_else(|| {
                    let middle = 0.5 * (outer_min + outer_max - hole_min - hole_max);
                    (middle / TAU).round() * TAU
                });
            if shift != 0.0 {
                for point in hole.iter_mut() {
                    point.0 += shift;
                }
            }
        }
    }
    loops
}

/// The smallest and largest `u` of a loop.
fn u_range(points: &[(f64, f64)]) -> (f64, f64) {
    points
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), point| {
            (min.min(point.0), max.max(point.0))
        })
}

/// One wire as a closed loop of `(u, v)` points, sampled at the general chart
/// rate. The reader uses it to choose which wire of a face is the outer one
/// before the face is added.
pub fn face_wire_loop(
    shape: &Shape,
    surface: &FaceSurface,
    edges: &[OrientedEdge],
) -> Result<Vec<(f64, f64)>, ShapeError> {
    wire_loop(shape, surface, edges, CHART_LOOP_SAMPLES)
}

/// One wire as a closed loop of `(u, v)` points, sampled at `per_turn` chords
/// per full turn of a curved edge. A straight edge contributes its two ends.
pub(crate) fn wire_loop(
    shape: &Shape,
    surface: &FaceSurface,
    edges: &[OrientedEdge],
    per_turn: f64,
) -> Result<Vec<(f64, f64)>, ShapeError> {
    let mut points: Vec<(f64, f64)> = Vec::new();
    let mut previous_u: Option<f64> = None;
    let mut previous_v: Option<f64> = None;
    for oriented in edges {
        let edge = shape.edge(oriented.edge);
        let (mut t0, mut t1) = (edge.first, edge.last);
        if !oriented.forward {
            std::mem::swap(&mut t0, &mut t1);
        }
        // A degree-1 B-spline is a polyline between its knots, so sampling
        // exactly at the interior knots inside the trimmed range reproduces
        // the edge with no chord error. Higher-degree splines (and conics,
        // circles) take the uniform chart rate.
        let parameters: Vec<f64> = match &edge.curve {
            EdgeCurve::BSpline(spline) if spline.degree() == 1 => {
                let (low, high) = if t0 <= t1 { (t0, t1) } else { (t1, t0) };
                let inside: Vec<f64> = spline
                    .breaks()
                    .iter()
                    .copied()
                    .filter(|&knot| knot > low && knot < high)
                    .collect();
                let mut values = Vec::with_capacity(inside.len() + 2);
                values.push(t0);
                if t1 >= t0 {
                    values.extend(inside);
                } else {
                    values.extend(inside.into_iter().rev());
                }
                values.push(t1);
                values
            }
            _ => {
                let count = sample_count(&edge.curve, t0, t1, per_turn);
                (0..=count)
                    .map(|k| t0 + (t1 - t0) * (k as f64) / (count as f64))
                    .collect()
            }
        };
        for t in parameters {
            let point = edge.curve.point(t)?;
            let (mut u, v) = chart(surface, point, previous_u, previous_v)?;
            // A sphere's `u` means nothing at its pole: every `u` is the same
            // point, and a projection is free to answer with one that puts the
            // loop on the far side of the seam. The pole belongs to the
            // meridian that reaches it, so it takes that meridian's angle.
            if matches!(surface, FaceSurface::Sphere(_))
                && (v.abs() - std::f64::consts::FRAC_PI_2).abs() <= 1e-9
            {
                if let Some(previous) = previous_u {
                    u = previous;
                }
            }
            previous_u = Some(u);
            previous_v = Some(v);
            if !points.is_empty() && near(points[points.len() - 1], (u, v)) {
                continue;
            }
            points.push((u, v));
        }
    }
    // A closed loop repeats its first point at the end.
    if points.len() >= 2 && near(points[0], points[points.len() - 1]) {
        points.pop();
    }
    Ok(points)
}

/// Triangles of the face's region in the surface's parameters.
///
/// A trimmed face already stores the region it claims, seam edges and all;
/// re-deriving the loops from the wires alone would lose that seam and read a
/// winding cap as the thin band its chart polygon shows. Non-trimmed domains
/// have no stored chart region, so their wires are the authority.
pub fn face_triangles(shape: &Shape, face_id: FaceId) -> Result<Vec<[(f64, f64); 3]>, ShapeError> {
    let face = shape.face(face_id);
    if let FaceDomain::Trimmed { loops } = &face.domain {
        let loops = normalize_loops(&face.surface, loops.clone());
        return triangulate_region(&loops).ok_or(ShapeError::BadFaceDomain { face: face_id });
    }
    let loops = face_loops(shape, face_id)?;
    triangulate_region(&loops).ok_or(ShapeError::BadFaceDomain { face: face_id })
}

/// The face's chart region as normalized loops: outer loop first and
/// counter-clockwise, holes clockwise and brought into the outer loop's `u`
/// window on a surface periodic in `u`. A trimmed face already stores its
/// region, seam edges and all; other domains take their wires.
pub fn face_region_loops(
    shape: &Shape,
    face_id: FaceId,
) -> Result<Vec<Vec<(f64, f64)>>, ShapeError> {
    let face = shape.face(face_id);
    if let FaceDomain::Trimmed { loops } = &face.domain {
        return Ok(normalize_loops(&face.surface, loops.clone()));
    }
    face_loops(shape, face_id)
}

/// Up to `limit` points strictly inside the chart region bounded by `loops`,
/// found by horizontal scans between vertex heights.
///
/// The loops follow the triangulator's convention (outer loop first, holes
/// inside it), so the even-odd rule over all edges gives the material region.
/// A scan sits halfway between two consecutive distinct vertex heights, where
/// no edge endpoint lies, so every crossing is transverse and the middle of an
/// inside interval is strictly inside the region. This answers a region query
/// such as naming a face without ear-clipping all of its holes.
pub fn region_interior_points(loops: &[Vec<(f64, f64)>], limit: usize) -> Vec<(f64, f64)> {
    if limit == 0 || loops.is_empty() {
        return Vec::new();
    }
    let mut heights: Vec<f64> = Vec::new();
    for loop_points in loops {
        for point in loop_points {
            if point.1.is_finite() {
                heights.push(point.1);
            }
        }
    }
    if heights.len() < 3 {
        return Vec::new();
    }
    heights.sort_by(f64::total_cmp);
    heights.dedup();
    if heights.len() < 2 {
        return Vec::new();
    }
    let low = heights[0];
    let high = heights[heights.len() - 1];
    let span = high - low;
    if !span.is_finite() || span <= 0.0 {
        return Vec::new();
    }
    let rows = limit.max(1);
    let mut candidates: Vec<(f64, (f64, f64))> = Vec::new();
    for step in 0..rows {
        let target = low + span * (step as f64 + 0.5) / rows as f64;
        let upper = heights.partition_point(|&value| value <= target);
        let (first, second) = if upper == 0 {
            (heights[0], heights[1])
        } else if upper >= heights.len() {
            (heights[heights.len() - 2], heights[heights.len() - 1])
        } else {
            (heights[upper - 1], heights[upper])
        };
        let y = 0.5 * (first + second);
        let mut crossings: Vec<f64> = Vec::new();
        for loop_points in loops {
            let count = loop_points.len();
            if count < 2 {
                continue;
            }
            for index in 0..count {
                let a = loop_points[index];
                let next = loop_points[(index + 1) % count];
                if (a.1 > y) != (next.1 > y) {
                    let x = a.0 + (y - a.1) * (next.0 - a.0) / (next.1 - a.1);
                    if x.is_finite() {
                        crossings.push(x);
                    }
                }
            }
        }
        crossings.sort_by(f64::total_cmp);
        for pair in crossings.chunks_exact(2) {
            let width = pair[1] - pair[0];
            if width.is_finite() && width > 0.0 {
                candidates.push((width, (0.5 * (pair[0] + pair[1]), y)));
            }
        }
    }
    candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut points: Vec<(f64, f64)> = Vec::new();
    for &(_, point) in &candidates {
        if points.len() >= limit {
            break;
        }
        if points
            .iter()
            .any(|&(u, v)| (u - point.0).abs() <= 1e-12 && (v - point.1).abs() <= 1e-12)
        {
            continue;
        }
        points.push(point);
    }
    points
}

/// Ear-clip a polygon with holes. The outer loop must be counter-clockwise and
/// every hole clockwise; each hole is first bridged to the outer loop.
pub fn triangulate_region(loops: &[Vec<(f64, f64)>]) -> Option<Vec<[(f64, f64); 3]>> {
    let outer = loops.first()?;
    if outer.len() < 3 {
        return None;
    }
    let mut polygon = outer.clone();
    // Which vertices still belong to the outer loop. A bridge may only land on
    // the outer loop, never on an earlier bridge or hole: that keeps every
    // slit attached to the boundary it belongs to.
    let mut on_outer = vec![true; outer.len()];
    for (index, hole) in loops.iter().enumerate().skip(1) {
        if hole.len() < 3 {
            continue;
        }
        bridge_hole(&mut polygon, &mut on_outer, hole, &loops[index + 1..])?;
    }

    crate::mass::triangulate_polygon(&polygon)
}

/// Squared distance below which two vertices count as the same point.
fn shared_tolerance(point: (f64, f64)) -> f64 {
    let scale = point.0.abs().max(point.1.abs()).max(1.0);
    1e-24 * scale * scale
}

/// Splice a hole into the outer polygon along a visible bridge.
///
/// The bridge has to be in the open face: a segment that crosses any edge of
/// the polygon so far, any other edge of the hole, or any edge of a hole that
/// is still to be spliced would make the combined loop self-intersecting and
/// no ear is ever found. Bridging to the nearest point of the outer boundary,
/// splitting an edge when that point is not already a vertex, means no two
/// holes hang off the same corner: a corner shared by several slits makes a
/// pinched loop that ear clipping cannot always untangle.
fn bridge_hole(
    polygon: &mut Vec<(f64, f64)>,
    on_outer: &mut Vec<bool>,
    hole: &[(f64, f64)],
    later: &[Vec<(f64, f64)>],
) -> Option<()> {
    let count = polygon.len();
    // A hole that touches the outer wire at a polygon vertex is spliced in
    // there, with its copy of the shared vertex dropped: a zero-length bridge
    // would leave three coincident vertices and no ear to clip.
    //
    // Matching vertices is a near-coincidence query with a 1e-12 relative
    // radius. Sorting the polygon by x and binary-searching the window keeps
    // the same first (j, then smallest i) match without scanning every vertex
    // of a multi-thousand-point boundary for every point of every hole.
    let mut max_scale = 1.0_f64;
    for &point in polygon.iter().chain(hole.iter()) {
        max_scale = max_scale.max(point.0.abs()).max(point.1.abs());
    }
    let window = 2.0 * 1e-12 * max_scale;
    let mut by_x: Vec<(f64, usize)> = polygon
        .iter()
        .enumerate()
        .map(|(index, &point)| (point.0, index))
        .collect();
    by_x.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for (j, &point) in hole.iter().enumerate() {
        let lo = by_x.partition_point(|&(x, _)| x < point.0 - window);
        let hi = by_x.partition_point(|&(x, _)| x <= point.0 + window);
        let mut found: Option<usize> = None;
        for &(_, i) in &by_x[lo..hi] {
            if found.is_some_and(|best| i >= best) {
                continue;
            }
            let candidate = polygon[i];
            let distance = (candidate.0 - point.0).powi(2) + (candidate.1 - point.1).powi(2);
            if distance.is_finite() && distance <= shared_tolerance(candidate) {
                found = Some(i);
            }
        }
        if let Some(i) = found {
            splice_shared(polygon, on_outer, i, hole, j);
            return Some(());
        }
    }
    // The nearest point of the outer boundary to any point of the hole. The
    // bridge may only attach to the *interior* of an outer edge, at a point
    // that is not already a vertex: a second copy of an existing point gives
    // the loop four edges at that vertex (a pinch), and ear clipping cannot
    // untangle a pinched loop. Clamping the projection to its edge would
    // silently offer an endpoint - an existing vertex - as the nearest foot,
    // so only a genuinely interior projection is a candidate.
    let scale = polygon.iter().fold(1.0_f64, |acc, point| {
        acc.max(point.0.abs()).max(point.1.abs())
    });
    let fresh = 1e-9 * scale;
    // Polygon points indexed on a grid of `fresh` cells, both to reject a
    // foot that lands on an existing vertex and as the local obstacle set for
    // the visibility test below. The old scans were linear in the whole
    // boundary for every candidate; the grid answers the same predicate over
    // a few neighbouring cells.
    let cell = fresh;
    let key_of =
        |x: f64, y: f64| -> (i64, i64) { ((x / cell).floor() as i64, (y / cell).floor() as i64) };
    let mut points_near_vertex: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (index, &point) in polygon.iter().enumerate() {
        points_near_vertex
            .entry(key_of(point.0, point.1))
            .or_default()
            .push(index);
    }
    let foot_on_vertex = |foot: (f64, f64)| -> bool {
        let (fx, fy) = key_of(foot.0, foot.1);
        for dy in -2..=2 {
            for dx in -2..=2 {
                if let Some(indices) = points_near_vertex.get(&(fx + dx, fy + dy)) {
                    for &i in indices {
                        let point = polygon[i];
                        if (point.0 - foot.0).abs() <= fresh && (point.1 - foot.1).abs() <= fresh {
                            return true;
                        }
                    }
                }
            }
        }
        false
    };

    // A spatial grid over every edge the bridge must stay clear of: the
    // polygon so far, the hole being spliced, and the holes yet to come. A
    // segment crosses only the grid cells its box covers, so a visibility
    // query tests the few edges near the bridge instead of the whole boundary.
    struct VisEdge {
        a: (f64, f64),
        b: (f64, f64),
        kind: u8,
        k: usize,
        min_x: f64,
        max_x: f64,
        min_y: f64,
        max_y: f64,
    }
    let make_edge = |kind: u8, k: usize, a: (f64, f64), b: (f64, f64)| VisEdge {
        a,
        b,
        kind,
        k,
        min_x: a.0.min(b.0),
        max_x: a.0.max(b.0),
        min_y: a.1.min(b.1),
        max_y: a.1.max(b.1),
    };
    let mut edges: Vec<VisEdge> = Vec::new();
    for k in 0..count {
        edges.push(make_edge(0, k, polygon[k], polygon[(k + 1) % count]));
    }
    for k in 0..hole.len() {
        edges.push(make_edge(1, k, hole[k], hole[(k + 1) % hole.len()]));
    }
    let mut later_boxes: Vec<Option<(f64, f64, f64, f64)>> = Vec::with_capacity(later.len());
    let mut edge_min_x = f64::INFINITY;
    let mut edge_max_x = f64::NEG_INFINITY;
    let mut edge_min_y = f64::INFINITY;
    let mut edge_max_y = f64::NEG_INFINITY;
    for other in later {
        if other.len() < 2 {
            later_boxes.push(None);
            continue;
        }
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for &point in other {
            min_x = min_x.min(point.0);
            max_x = max_x.max(point.0);
            min_y = min_y.min(point.1);
            max_y = max_y.max(point.1);
        }
        later_boxes.push(Some((min_x, max_x, min_y, max_y)));
        for k in 0..other.len() {
            edges.push(make_edge(2, k, other[k], other[(k + 1) % other.len()]));
        }
    }
    for edge in &edges {
        edge_min_x = edge_min_x.min(edge.min_x);
        edge_max_x = edge_max_x.max(edge.max_x);
        edge_min_y = edge_min_y.min(edge.min_y);
        edge_max_y = edge_max_y.max(edge.max_y);
    }
    if edges.is_empty() {
        return None;
    }
    let side = ((edges.len() as f64).sqrt().ceil() as usize).clamp(1, 128);
    let span = (edge_max_x - edge_min_x).max(edge_max_y - edge_min_y);
    let cell_size = if span.is_finite() && span > 0.0 {
        span / side as f64
    } else {
        1.0
    };
    let cell_x = |x: f64| -> usize {
        ((x - edge_min_x) / cell_size)
            .floor()
            .clamp(0.0, (side - 1) as f64) as usize
    };
    let cell_y = |y: f64| -> usize {
        ((y - edge_min_y) / cell_size)
            .floor()
            .clamp(0.0, (side - 1) as f64) as usize
    };
    let mut grid: Vec<Vec<u32>> = vec![Vec::new(); side * side];
    for (index, edge) in edges.iter().enumerate() {
        let x0 = cell_x(edge.min_x);
        let x1 = cell_x(edge.max_x);
        let y0 = cell_y(edge.min_y);
        let y1 = cell_y(edge.max_y);
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                grid[cy * side + cx].push(index as u32);
            }
        }
    }
    let bridge_visible = |edge_index: usize, j: usize, foot: (f64, f64)| -> bool {
        let b = hole[j];
        let x0 = cell_x(foot.0.min(b.0));
        let x1 = cell_x(foot.0.max(b.0));
        let y0 = cell_y(foot.1.min(b.1));
        let y1 = cell_y(foot.1.max(b.1));
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                for &id in &grid[cy * side + cx] {
                    let edge = &edges[id as usize];
                    match edge.kind {
                        0 if edge.k == edge_index || (edge.k + 1) % count == edge_index => {
                            continue;
                        }
                        1 if edge.k == j || (edge.k + 1) % hole.len() == j => {
                            continue;
                        }
                        _ => {}
                    }
                    if segments_meet(foot, b, edge.a, edge.b) {
                        return false;
                    }
                }
            }
        }
        // Holes that will be spliced in later are still solid obstacles, even
        // though they are not part of the polygon yet.
        for (other, bbox) in later.iter().zip(later_boxes.iter()) {
            let Some((min_x, max_x, min_y, max_y)) = bbox else {
                continue;
            };
            if foot.0 >= *min_x
                && foot.0 <= *max_x
                && foot.1 >= *min_y
                && foot.1 <= *max_y
                && point_in_polygon(foot, other)
            {
                return false;
            }
            if b.0 >= *min_x
                && b.0 <= *max_x
                && b.1 >= *min_y
                && b.1 <= *max_y
                && point_in_polygon(b, other)
            {
                return false;
            }
        }
        true
    };
    let mut best: Option<(f64, usize, usize, (f64, f64))> = None;
    for k in 0..count {
        let v = (k + 1) % count;
        if !on_outer[k] || !on_outer[v] {
            continue;
        }
        let (start, end) = (polygon[k], polygon[v]);
        let edge = (end.0 - start.0, end.1 - start.1);
        let length2 = edge.0 * edge.0 + edge.1 * edge.1;
        if !length2.is_finite() || length2 <= 0.0 {
            continue;
        }
        for (j, &target) in hole.iter().enumerate() {
            let t = ((target.0 - start.0) * edge.0 + (target.1 - start.1) * edge.1) / length2;
            if !(t > 0.0 && t < 1.0) {
                continue;
            }
            let foot = (start.0 + t * edge.0, start.1 + t * edge.1);
            if foot_on_vertex(foot) {
                continue;
            }
            let distance = (foot.0 - target.0).powi(2) + (foot.1 - target.1).powi(2);
            if !distance.is_finite() {
                continue;
            }
            if best.is_some_and(|(known, ..)| known <= distance) {
                continue;
            }
            if !bridge_visible(k, j, foot) {
                continue;
            }
            best = Some((distance, k, j, foot));
        }
    }
    let (distance, k, j, foot) = best?;
    // The list is linear even though the boundary is a ring: when the chosen
    // edge is the one that wraps (`k` is the last point), its continuation to
    // point zero is the implied closing edge, so there is no suffix to copy.
    let after = (k + 1) % count;
    let (tail, tail_mask) = if after == 0 {
        (&polygon[..0], &on_outer[..0])
    } else {
        (&polygon[after..], &on_outer[after..])
    };
    if distance <= shared_tolerance(foot) {
        // The hole touches the middle of an outer edge: split the edge there,
        // then splice the hole without repeating the shared point.
        let mut inserted = Vec::with_capacity(polygon.len() + hole.len() + 2);
        let mut mask = Vec::with_capacity(inserted.capacity());
        inserted.extend_from_slice(&polygon[..=k]);
        mask.extend_from_slice(&on_outer[..=k]);
        inserted.push(foot);
        mask.push(true);
        for step in 1..hole.len() {
            inserted.push(hole[(j + step) % hole.len()]);
            mask.push(false);
        }
        inserted.push(foot);
        mask.push(true);
        inserted.extend_from_slice(tail);
        mask.extend_from_slice(tail_mask);
        *polygon = inserted;
        *on_outer = mask;
        return Some(());
    }
    let mut inserted = Vec::with_capacity(polygon.len() + hole.len() + 2);
    let mut mask = Vec::with_capacity(inserted.capacity());
    inserted.extend_from_slice(&polygon[..=k]);
    mask.extend_from_slice(&on_outer[..=k]);
    inserted.push(foot);
    mask.push(true);
    for step in 0..=hole.len() {
        inserted.push(hole[(j + step) % hole.len()]);
        mask.push(false);
    }
    inserted.push(foot);
    mask.push(true);
    inserted.extend_from_slice(tail);
    mask.extend_from_slice(tail_mask);
    *polygon = inserted;
    *on_outer = mask;
    Some(())
}

/// Splice a hole at a shared boundary vertex `i`, dropping the hole's copy.
fn splice_shared(
    polygon: &mut Vec<(f64, f64)>,
    on_outer: &mut Vec<bool>,
    i: usize,
    hole: &[(f64, f64)],
    j: usize,
) {
    let mut inserted = Vec::with_capacity(polygon.len() + hole.len());
    let mut mask = Vec::with_capacity(inserted.capacity());
    inserted.extend_from_slice(&polygon[..=i]);
    mask.extend_from_slice(&on_outer[..=i]);
    for step in 1..hole.len() {
        inserted.push(hole[(j + step) % hole.len()]);
        mask.push(false);
    }
    inserted.extend_from_slice(&polygon[i..]);
    mask.extend_from_slice(&on_outer[i..]);
    *polygon = inserted;
    *on_outer = mask;
}

/// Whether a point is strictly inside a closed polygon.
fn point_in_polygon(point: (f64, f64), polygon: &[(f64, f64)]) -> bool {
    let mut inside = false;
    for k in 0..polygon.len() {
        let (a, b) = (polygon[k], polygon[(k + 1) % polygon.len()]);
        if (a.1 > point.1) != (b.1 > point.1) {
            let x = a.0 + (point.1 - a.1) * (b.0 - a.0) / (b.1 - a.1);
            if point.0 < x {
                inside = !inside;
            }
        }
    }
    inside
}

/// Whether two segments cross at a point other than a shared endpoint.
pub(crate) fn segments_meet(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> bool {
    // Disjoint bounding boxes cannot meet: skip the four orientation products
    // for the far-apart pairs. The test is exact (strict separation), so a
    // pair it rejects would have returned false from the orientation test too.
    if a.0.max(b.0) < c.0.min(d.0)
        || c.0.max(d.0) < a.0.min(b.0)
        || a.1.max(b.1) < c.1.min(d.1)
        || c.1.max(d.1) < a.1.min(b.1)
    {
        return false;
    }
    let orient = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| {
        (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
    };
    let ab_c = orient(a, b, c);
    let ab_d = orient(a, b, d);
    let cd_a = orient(c, d, a);
    let cd_b = orient(c, d, b);
    if ab_c * ab_d < 0.0 && cd_a * cd_b < 0.0 {
        return true;
    }
    // A touch that is not one of the four endpoints also spoils the bridge.
    let on = |p: (f64, f64), q: (f64, f64), r: (f64, f64), side: f64| {
        side == 0.0
            && p.0.min(q.0) <= r.0
            && r.0 <= p.0.max(q.0)
            && p.1.min(q.1) <= r.1
            && r.1 <= p.1.max(q.1)
    };
    let same = |p: (f64, f64), q: (f64, f64)| p.0 == q.0 && p.1 == q.1;
    (on(a, b, c, ab_c) && !same(c, a) && !same(c, b))
        || (on(a, b, d, ab_d) && !same(d, a) && !same(d, b))
        || (on(c, d, a, cd_a) && !same(a, c) && !same(a, d))
        || (on(c, d, b, cd_b) && !same(b, c) && !same(b, d))
}

/// The surface parameters of `point`, with a periodic `u` (and a torus's
/// periodic `v`) unwrapped next to the previous sample.
fn chart(
    surface: &FaceSurface,
    point: Vec3,
    previous_u: Option<f64>,
    previous_v: Option<f64>,
) -> Result<(f64, f64), ShapeError> {
    let projection = surface.project_point(point)?;
    let mut u = projection.u;
    let mut v = projection.v;
    if matches!(
        surface,
        FaceSurface::Cylinder(_)
            | FaceSurface::Sphere(_)
            | FaceSurface::Cone(_)
            | FaceSurface::Torus(_)
    ) {
        if let Some(previous) = previous_u {
            while u - previous > TAU * 0.5 {
                u -= TAU;
            }
            while previous - u > TAU * 0.5 {
                u += TAU;
            }
        }
    }
    if matches!(surface, FaceSurface::Torus(_)) {
        if let Some(previous) = previous_v {
            while v - previous > TAU * 0.5 {
                v -= TAU;
            }
            while previous - v > TAU * 0.5 {
                v += TAU;
            }
        }
    }
    Ok((u, v))
}

/// How many chords to use for one edge of a face boundary.
fn sample_count(curve: &crate::shape::EdgeCurve, first: f64, last: f64, per_turn: f64) -> usize {
    use crate::shape::EdgeCurve;
    let span = (last - first).abs();
    // A conic's parameter is an angle, so one turn is `TAU`. An interpolating
    // B-spline is chord-length parametrized over `[0, 1]` and built for one
    // edge, so its whole span is one edge of the boundary: it takes the full
    // rate, or it would be sampled by its parameter as if that were an angle
    // and a full loop would get a handful of chords.
    let turns = match curve {
        EdgeCurve::Line(_) => return 1,
        EdgeCurve::Circle(_) | EdgeCurve::Ellipse(_) => span / TAU,
        // A conic's parameter is not an angle, and a hyperbola is unbounded:
        // its trimmed span is already the whole edge. Treat it, like an
        // interpolating B-spline, as one edge and spend the full rate on it.
        EdgeCurve::Hyperbola(_) | EdgeCurve::Parabola(_) | EdgeCurve::BSpline(_) => span,
    };
    let count = (turns * per_turn).ceil();
    if !count.is_finite() {
        return 2;
    }
    (count as usize).clamp(2, 4096)
}

fn near(a: (f64, f64), b: (f64, f64)) -> bool {
    let scale =
        a.0.abs()
            .max(a.1.abs())
            .max(b.0.abs())
            .max(b.1.abs())
            .max(1.0);
    (a.0 - b.0).abs() < 1e-12 * scale && (a.1 - b.1).abs() < 1e-12 * scale
}

/// Which chart angle a torus loop winds one whole turn about.
///
/// `Some(true)` is the tube angle `v`, `Some(false)` the ring angle `u`, and
/// `None` for a loop that neither winds once nor closes without winding. The
/// two angles are periodic, so a loop that winds one of them has no ordinary
/// chart area: as a flat polygon it is a thin sliver at the seam.
fn winding_axis(points: &[(f64, f64)]) -> Option<bool> {
    if points.len() < 3 {
        return None;
    }
    let (first, last) = (points[0], points[points.len() - 1]);
    let du = (last.0 - first.0).abs();
    let dv = (last.1 - first.1).abs();
    let u_turn = (du - TAU).abs() <= 0.05 * TAU;
    let v_turn = (dv - TAU).abs() <= 0.05 * TAU;
    match (u_turn, v_turn) {
        (true, false) => Some(false),
        (false, true) => Some(true),
        _ => None,
    }
}

/// Unwrap a periodic chart angle so neighbouring samples stay within half a
/// turn of each other: a walk that crosses the seam comes back continuous.
fn unwind_winding(mut values: Vec<f64>) -> Vec<f64> {
    for index in 1..values.len() {
        while values[index] - values[index - 1] > 0.5 * TAU {
            values[index] -= TAU;
        }
        while values[index - 1] - values[index] > 0.5 * TAU {
            values[index] += TAU;
        }
    }
    values
}

/// One loop's chart point at a winding coordinate `g`, interpolated between its
/// samples. `points` runs with `winding` increasing over one whole turn. The
/// returned point keeps `g` as its winding coordinate, so both loops of a band
/// land on one common grid and the ribbon between them stays a simple polygon.
fn band_point(points: &[(f64, f64)], winding: &[f64], g: f64, axis_v: bool) -> Option<(f64, f64)> {
    let first = *winding.first()?;
    let last = *winding.last()?;
    if !(first.is_finite() && last.is_finite()) || last <= first || points.len() < 2 {
        return None;
    }
    // `g` is the common grid, so it is kept as the returned winding coordinate;
    // only the interpolation below moves it by whole turns to land inside this
    // loop's own samples.
    let common = g;
    let mut g = g;
    while g < first {
        g += TAU;
    }
    while g > last {
        g -= TAU;
    }
    let g = g.clamp(first, last);
    let after = winding.partition_point(|&value| value <= g);
    let index = after.saturating_sub(1).min(points.len() - 2);
    let span = winding[index + 1] - winding[index];
    let t = if span <= f64::MIN_POSITIVE {
        0.0
    } else {
        ((g - winding[index]) / span).clamp(0.0, 1.0)
    };
    let a = points[index];
    let b = points[index + 1];
    let across = a.0 + (b.0 - a.0) * t;
    let other = a.1 + (b.1 - a.1) * t;
    Some(if axis_v {
        (across, common)
    } else {
        (common, other)
    })
}

/// The ribbon polygon of the band between two torus loops that each wind one
/// whole turn about the same chart angle, and whether the face's material is
/// that band (`true`) or the rest of the torus (`false`).
///
/// A torus face whose kept region is the strip between two loops that go once
/// round the tube (a plane cutting a handle) or once round the axis (a grip
/// notch in a fillet band) has no chart area to read: each loop wraps a
/// periodic direction, so as a flat polygon it is a thin sliver at the seam,
/// not the band. Cutting the chart at one turn turns the strip into an
/// ordinary ribbon - both boundaries over one turn, joined by the two seam
/// edges - which the triangulator, the classifier and the validator can read.
///
/// The material side follows from the way each wire walks: a face keeps its
/// material on the left about its outward normal, and the chart `(u, v)` is
/// positively oriented about the torus's outward normal. Two loops that keep
/// the face towards each other bound a strip; two that keep it away bound its
/// complement.
pub fn torus_strip(loops: &[Vec<(f64, f64)>], same_sense: bool) -> Option<(Vec<(f64, f64)>, bool)> {
    strip_ribbon(loops, same_sense, true)
}

/// The ribbon polygon of the band between two cylinder loops that each wind
/// one whole turn about the cylinder's periodic `u` angle.
///
/// The transverse coordinate is the axial length `v`, which is not periodic:
/// unlike a torus strip there is no tube angle to wrap, so the two graphs only
/// need to stay ordered and may be farther apart than `2 pi` (a tall cylinder
/// cut by two oblique planes).
pub fn periodic_u_strip(
    loops: &[Vec<(f64, f64)>],
    same_sense: bool,
) -> Option<(Vec<(f64, f64)>, bool)> {
    strip_ribbon(loops, same_sense, false)
}

fn strip_ribbon(
    loops: &[Vec<(f64, f64)>],
    same_sense: bool,
    both_angles_periodic: bool,
) -> Option<(Vec<(f64, f64)>, bool)> {
    if loops.len() != 2 || loops.iter().any(|points| points.len() < 3) {
        return None;
    }
    let axis_v = winding_axis(&loops[0])?;
    if winding_axis(&loops[1])? != axis_v {
        return None;
    }
    if axis_v && !both_angles_periodic {
        return None;
    }
    let across = |point: (f64, f64)| if axis_v { point.0 } else { point.1 };
    // The transverse side of the loop the material lies on: moving with `+v`
    // keeps the left at `-u`; moving with `+u` keeps the left at `+v`. A face
    // whose sense is reversed keeps its material on the right of the chart.
    let side = |points: &[(f64, f64)]| -> Option<f64> {
        let first = *points.first()?;
        let last = *points.last()?;
        let turn = if axis_v {
            last.1 - first.1
        } else {
            last.0 - first.0
        };
        let direction = turn.signum();
        let left = if axis_v { -direction } else { direction };
        Some(if same_sense { left } else { -left })
    };
    let side0 = side(&loops[0])?;
    let side1 = side(&loops[1])?;
    // Read each loop as a graph of the transverse angle over one turn of the
    // winding one, in the direction the winding angle increases.
    let prepare = |points: &[(f64, f64)]| {
        let mut walk = points.to_vec();
        let pick = |point: &(f64, f64)| if axis_v { point.1 } else { point.0 };
        let mut winding = unwind_winding(walk.iter().map(pick).collect());
        if winding[winding.len() - 1] < winding[0] {
            walk.reverse();
            winding = unwind_winding(walk.iter().map(pick).collect());
        }
        if winding.windows(2).any(|pair| pair[1] + 1e-9 < pair[0]) {
            return None;
        }
        Some((walk, winding))
    };
    let (walk0, winding0) = prepare(&loops[0])?;
    let (mut walk1, mut winding1) = prepare(&loops[1])?;
    // Both loops sit at the same place on the surface, so only a whole number
    // of turns separates the chart windows `chart_loop` happened to give them.
    let shift = TAU * ((winding0[0] - winding1[0]) / TAU).round();
    if shift != 0.0 {
        for value in &mut winding1 {
            *value += shift;
        }
        for point in &mut walk1 {
            if axis_v {
                point.1 += shift;
            } else {
                point.0 += shift;
            }
        }
    }
    let count = loops
        .iter()
        .map(|points| points.len())
        .max()?
        .clamp(64, 4096);
    let start = winding0[0];
    let mut first = Vec::with_capacity(count + 1);
    let mut second = Vec::with_capacity(count + 1);
    for step in 0..=count {
        let g = start + TAU * step as f64 / count as f64;
        first.push(band_point(&walk0, &winding0, g, axis_v)?);
        second.push(band_point(&walk1, &winding1, g, axis_v)?);
    }
    // The lower side of the band is the one at the smaller transverse angle,
    // and it must stay below the other all the way round: two loops that cross
    // do not bound a strip.
    let low_index = usize::from(across(first[0]) > across(second[0]));
    let (low, high, low_side, high_side) = if low_index == 0 {
        (&first, &second, side0, side1)
    } else {
        (&second, &first, side1, side0)
    };
    let mut lowest = f64::INFINITY;
    let mut highest = f64::NEG_INFINITY;
    for step in 0..=count {
        let low = across(low[step]);
        let high = across(high[step]);
        lowest = lowest.min(low);
        highest = highest.max(high);
        if low >= high - 1e-9 {
            return None;
        }
    }
    if both_angles_periodic && highest - lowest >= TAU {
        return None;
    }
    // Both loops must put the material on the same side of the strip.
    let between = match (low_side > 0.0, high_side < 0.0) {
        (true, true) => true,
        (false, false) if low_side < 0.0 && high_side > 0.0 => false,
        _ => return None,
    };
    let mut polygon = Vec::with_capacity(2 * (count + 1));
    polygon.extend_from_slice(low);
    polygon.extend(high.iter().rev().copied());
    Some((polygon, between))
}

/// Twice the signed area of a polygon; positive when counter-clockwise.
pub fn signed_area(points: &[(f64, f64)]) -> f64 {
    let mut sum = 0.0;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        sum += a.0 * b.1 - b.0 * a.1;
    }
    0.5 * sum
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    #[test]
    fn interior_points_avoid_holes_and_stay_inside_the_outer_loop() {
        let outer = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let hole = vec![(4.0, 4.0), (4.0, 6.0), (6.0, 6.0), (6.0, 4.0)];
        let loops = vec![outer, hole];
        let points = region_interior_points(&loops, 16);
        assert!(!points.is_empty(), "the square ring has interior points");
        assert!(points.len() <= 16);
        for &(u, v) in &points {
            assert!(
                u > 0.0 && u < 10.0 && v > 0.0 && v < 10.0,
                "outside: {u}, {v}"
            );
            assert!(
                !(u > 4.0 && u < 6.0 && v > 4.0 && v < 6.0),
                "inside the hole: {u}, {v}"
            );
        }
        assert!(region_interior_points(&loops, 0).is_empty());
        assert!(region_interior_points(&[], 4).is_empty());
    }

    #[test]
    fn a_winding_loop_that_crosses_its_own_cut_is_recut_where_it_crosses_once() {
        // The boundary starts at `u = 0`, runs a little past a full turn, turns
        // back past its own start meridian and closes at `u = 2 pi`. Cutting it
        // at `u = 0` folds the region over itself; the rebuilt cut must leave a
        // simple polygon that still classifies points modulo a full turn.
        let mut points = vec![(0.0, 0.0)];
        let corners = [
            (0.0, 0.0),
            (7.0, 0.0),
            (7.5, 0.5),
            (7.0, 1.0),
            (5.0, 1.0),
            (TAU, 0.0),
        ];
        for pair in corners.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            for step in 1..=16 {
                let t = step as f64 / 16.0;
                points.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            }
        }
        assert!(loop_winds(&points));
        let polygon = winding_region(&points, true).expect("winding region");
        assert!(signed_area(&polygon) > 0.0);
        let inside = |point: (f64, f64)| {
            let center = polygon.iter().map(|p| p.0).sum::<f64>() / polygon.len() as f64;
            let base = ((center - point.0) / TAU).round();
            [-1.0, 0.0, 1.0].into_iter().any(|offset| {
                let shifted = (point.0 + (base + offset) * TAU, point.1);
                point_in_polygon(shifted, &polygon)
            })
        };
        // On the material side of the curve (the pole half), modulo one turn.
        assert!(inside((0.5, 1.3)));
        assert!(inside((4.0, 0.5)));
        assert!(inside((5.5, 0.3)));
        assert!(inside((5.5, 1.3)));
        assert!(inside((6.5, 1.3)));
        // Between the folded lobes of the boundary the material is on the far
        // side: above the higher pass of the curve only.
        assert!(!inside((0.5, 0.5)));
        assert!(!inside((5.5, 0.8)));
        assert!(!inside((6.5, 0.5)));
        assert!(!inside((4.0, -0.5)));
    }
}
