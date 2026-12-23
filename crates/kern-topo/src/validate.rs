//! The phase-3 validity check: a shape goes to the STEP writer only after this
//! proves it is a closed, consistently oriented solid with positive volume.
//!
//! Ported from OCCT `src/BRepCheck/BRepCheck_Analyzer.cxx`,
//! `BRepCheck_Shell.cxx`, `BRepCheck_Edge.cxx` and the volume gate in
//! `src/BRepGProp/BRepGProp.cxx` (tag V7_8_1). Changed for Rust on 2026-12-14:
//! the checks are explicit passes over the arenas, every failure names the
//! entity, and wire closure, shared-edge use and edge-on-surface are checked
//! in that order.
//!
//! This is the Rust counterpart of the checks the judge runs in OCCT
//! (`BRepCheck_Analyzer`, `BRepGProp`, `BRepClass3d`), in the order that catches
//! the most bugs first: geometry ranges, wire closure, shared-edge use, edge on
//! surface, the material side of every face, and finally the volume.
//!
//! The material-side pass was added after a dome (a sphere cut by a plane, then
//! by a coaxial hole) passed every topological check with two faces on the same
//! sphere that overlapped, and OCCT then read the file as two self-intersecting
//! solids of about three times the volume. A shell can be closed and oriented
//! and still not bound the solid it claims to: each face is checked by stepping
//! just inside and just outside it and asking the solid's own membership.
//!
//! The wire-clearance pass was added after a fillet on the bottom rim of a hole
//! grew its opening until it was tangent to the next hole. The two inner wires
//! of the bottom face then met at one point, leaving a zero-width isthmus: the
//! shell was closed, every edge was used twice, and the volume was right, but
//! OCCT calls the STEP invalid because two boundary wires of one face touch.
//! A pair of inner wires must stay apart by the shape's tolerance. A single
//! point of contact between the outer wire and an inner one is the supported
//! tangent-hole seam (`hole_plate.rs`); a stretch shared by any two wires is a
//! zero-width face and is refused.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use kern_math::Vec3;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use crate::error::ShapeError;
use crate::mass::{
    MassProperties, Moment, mass_properties, mass_properties_cached, solid_volume,
    solid_volume_recording,
};
use crate::shape::{
    Edge, EdgeCurve, Face, FaceDomain, FaceId, FaceSurface, OrientedEdge, Shape, Shell, Wire,
    WireKind,
};

/// The result of a successful check, with the numbers the caller can report.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Validation {
    /// Volume enclosed by the boundary.
    pub volume: f64,
    /// Total area of the faces.
    pub area: f64,
}

/// Check that `shape` is a closed solid and return its mass properties.
pub fn validate(shape: &Shape) -> Result<Validation, ShapeError> {
    Ok(validate_with_mass(shape)?.0)
}

/// The closed-solid check and the mass properties, from one mass pass.
///
/// A caller that needs the mass properties after a successful validation
/// should use this instead of calling [`validate`] and then [`mass_properties`]
/// separately: the validation's cross-check already integrated every face, and
/// integrating them a second time can only repeat the same work and the same
/// answer. This is what a recipe's `measure` does: one boundary check, one
/// full mass check and the cross-check of the two volume sums over the final
/// shape.
pub fn validate_mass(shape: &Shape) -> Result<MassProperties, ShapeError> {
    Ok(validate_with_mass(shape)?.1)
}

/// [`validate_mass`] for a shape read from a file that declares a geometric
/// uncertainty (STEP `UNCERTAINTY_MEASURE_WITH_UNIT`, in millimetres).
///
/// A writer may export a B-spline edge that misses its face by several times
/// the uncertainty its file declares, because a STEP file has no per-edge
/// tolerance record. The import path therefore accepts an edge-on-surface gap
/// up to four times the declared uncertainty on top of the kernel's ordinary
/// tight tolerance. Kernel-built shapes keep the strict tolerance; nothing
/// else about the boundary or mass checks changes.
pub fn validate_mass_with_uncertainty(
    shape: &Shape,
    uncertainty: f64,
) -> Result<MassProperties, ShapeError> {
    Ok(validate_with_mass_and_uncertainty(shape, uncertainty)?.1)
}

///
/// `validate` is this without the returned numbers; `measure` is the topology
/// half plus the mass pass. A caller that needs both (a recipe result has to
/// be validated before it is measured) uses this so the faces are integrated
/// once, not twice.
pub fn validate_with_mass(shape: &Shape) -> Result<(Validation, MassProperties), ShapeError> {
    validate_with_mass_and_uncertainty(shape, 0.0)
}

/// [`validate_with_mass`] with a file-declared geometric uncertainty in
/// millimetres; see [`validate_mass_with_uncertainty`].
pub fn validate_with_mass_and_uncertainty(
    shape: &Shape,
    uncertainty: f64,
) -> Result<(Validation, MassProperties), ShapeError> {
    let mut moments: Vec<Option<(Moment, bool)>> = vec![None; shape.faces().len()];
    let solid_volume = validate_topology_with(shape, Some(&mut moments), uncertainty)?;
    let mass = mass_properties_cached(shape, &moments)?;
    shape.remember_face_areas(
        moments
            .iter()
            .map(|known| known.map(|(moment, _)| moment.area()))
            .collect(),
    );
    // `solid_volume` integrates each solid's faces one by one; `mass_properties`
    // walks the same solids again through the chart-aware path. They are two
    // independent sums of the same material, so a face that one path counted
    // twice (or skipped) shows up here even when both integrands agree with
    // their own cross-checks.
    let scale = 1.0 + solid_volume.abs().max(mass.volume.abs());
    if (solid_volume - mass.volume).abs() > 1e-6 * scale {
        return Err(ShapeError::VolumeSumsDisagree {
            one: solid_volume,
            other: mass.volume,
        });
    }
    Ok((
        Validation {
            volume: mass.volume,
            area: mass.area,
        },
        mass,
    ))
}

/// The closed, consistently oriented, positive-volume checks.
///
/// This is the cheap half of [`validate`]: it walks the topology and the
/// material side of every face, and integrates only each solid's volume (a
/// volume-only pass over the existing face moments). It returns that total
/// material volume. It does not run the
/// independent chart-rule cross-check in [`mass_properties`], so it is the
/// right gate for an intermediate result inside a feature builder. The final
/// recipe result still goes through [`validate`], which runs that cross-check
/// and compares the two volume sums before any number is reported.
pub fn validate_topology(shape: &Shape) -> Result<f64, ShapeError> {
    validate_topology_with(shape, None, 0.0)
}

fn validate_topology_with(
    shape: &Shape,
    mut moments: Option<&mut [Option<(Moment, bool)>]>,
    uncertainty: f64,
) -> Result<f64, ShapeError> {
    if shape.solids().is_empty() {
        return Err(ShapeError::NoSolid);
    }

    for vertex in shape.vertices() {
        if !vertex.point.is_finite() {
            return Err(ShapeError::NotFinite);
        }
    }
    for (id, edge) in shape.edges().iter().enumerate() {
        if !edge.first.is_finite() || !edge.last.is_finite() || edge.last <= edge.first {
            return Err(ShapeError::BadEdge { edge: id });
        }
        if edge.start >= shape.vertices().len() || edge.end >= shape.vertices().len() {
            return Err(ShapeError::BadEdge { edge: id });
        }
    }

    // Every face must belong to exactly one shell, outer or void.
    let mut membership = vec![0_usize; shape.faces().len()];
    for solid in shape.solids() {
        if solid.outer.faces.is_empty() {
            return Err(ShapeError::EmptyShell);
        }
        for shell in std::iter::once(&solid.outer).chain(solid.voids.iter()) {
            if shell.faces.is_empty() {
                return Err(ShapeError::EmptyShell);
            }
            for &face in &shell.faces {
                if face >= shape.faces().len() {
                    return Err(ShapeError::NoOuterWire { face });
                }
                membership[face] += 1;
            }
        }
    }
    for (face, count) in membership.into_iter().enumerate() {
        if count != 1 {
            return Err(ShapeError::FreeFace {
                face,
                shells: count,
            });
        }
    }

    let diag = diagonal(shape);
    let tolerance = (1e-7 * (1.0 + diag)).max(4.0 * uncertainty.max(0.0));
    let mut total_volume = 0.0;
    for solid in shape.solids() {
        check_shell(shape, &solid.outer, tolerance)?;
        for void in &solid.voids {
            check_shell(shape, void, tolerance)?;
        }
        check_material_side(shape, solid, 1e-5 * (1.0 + diag))?;
        let volume = match moments.as_deref_mut() {
            Some(moments) => solid_volume_recording(shape, solid, moments)?,
            None => solid_volume(shape, solid)?,
        };
        if !volume.is_finite() || volume <= 0.0 {
            return Err(ShapeError::BadVolume { volume });
        }
        total_volume += volume;
    }
    Ok(total_volume)
}

/// Every check of [`validate`] that looks at the boundary alone: finite
/// geometry, closed wires, paired edge uses, edges on their faces, wires that
/// stay apart, the material on the inside of every face, and a positive volume.
///
/// The blend engine runs this between two rounding steps. It is the same
/// validity test without the mass integrals' cross-check, which is about the
/// reported numbers rather than the boundary: a blend's intermediate solid is
/// never measured, and the final result still goes through the full
/// [`validate`] before any number or file is produced. This is the boundary
/// half of [`validate_topology`] without the volume it returns.
pub(crate) fn check_boundary(shape: &Shape) -> Result<(), ShapeError> {
    validate_topology(shape).map(|_| ())
}

/// The mass properties of a shape that passed the closed-solid check.
pub fn measure(shape: &Shape) -> Result<MassProperties, ShapeError> {
    validate_topology(shape)?;
    mass_properties(shape)
}

fn diagonal(shape: &Shape) -> f64 {
    let mut min = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut max = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for vertex in shape.vertices() {
        let p = vertex.point;
        min = Vec3::new(min.x.min(p.x), min.y.min(p.y), min.z.min(p.z));
        max = Vec3::new(max.x.max(p.x), max.y.max(p.y), max.z.max(p.z));
    }
    if !(min.is_finite() && max.is_finite()) {
        return 0.0;
    }
    max.distance(min)
}

/// Closure and shared-edge checks for one shell.
fn check_shell(shape: &Shape, shell: &Shell, tolerance: f64) -> Result<(), ShapeError> {
    // uses[edge][0] counts forward walks, uses[edge][1] backward ones. A
    // closed solid walks every shared edge as often one way as the other:
    // the faces on the two sides of an edge pair up, so a count that does not
    // balance (an edge used three times, say) means a face was sewn into the
    // shell twice, and the shape is not the one the operands describe even
    // though every wire on its own is closed. (One face may walk a seam edge
    // once each way, and two faces may meet another pair along a tangent
    // seam, so the rule is balance, not a maximum of two.)
    let mut uses: Vec<[usize; 2]> = vec![[0, 0]; shape.edges().len()];
    for &face_id in &shell.faces {
        let face = shape.face(face_id);
        if !face.wires.iter().any(|wire| wire.outer) {
            return Err(ShapeError::NoOuterWire { face: face_id });
        }
        for (wire_index, wire) in face.wires.iter().enumerate() {
            match &wire.kind {
                WireKind::Vertex(vertex) => {
                    if *vertex >= shape.vertices().len() {
                        return Err(ShapeError::WireNotClosed {
                            face: face_id,
                            wire: wire_index,
                        });
                    }
                    let point = shape.vertex(*vertex).point;
                    check_on_surface(
                        face_id,
                        None,
                        face.surface.project_point(point)?.distance,
                        tolerance,
                    )?;
                }
                WireKind::Edges(edges) => {
                    if edges.is_empty() {
                        return Err(ShapeError::WireNotClosed {
                            face: face_id,
                            wire: wire_index,
                        });
                    }
                    let mut first_start = None;
                    let mut previous_end = None;
                    for oriented in edges {
                        if oriented.edge >= shape.edges().len() {
                            return Err(ShapeError::WireNotClosed {
                                face: face_id,
                                wire: wire_index,
                            });
                        }
                        let edge = shape.edge(oriented.edge);
                        let (start, end) = if oriented.forward {
                            (edge.start, edge.end)
                        } else {
                            (edge.end, edge.start)
                        };
                        if let Some(previous) = previous_end {
                            if previous != start {
                                return Err(ShapeError::WireNotClosed {
                                    face: face_id,
                                    wire: wire_index,
                                });
                            }
                        } else {
                            first_start = Some(start);
                        }
                        previous_end = Some(end);
                        uses[oriented.edge][if oriented.forward { 0 } else { 1 }] += 1;
                        // Three samples along the edge must sit on the face.
                        for t in [edge.first, 0.5 * (edge.first + edge.last), edge.last] {
                            let point = edge.curve.point(t)?;
                            let distance = face.surface.project_point(point)?.distance;
                            check_on_surface(face_id, Some(oriented.edge), distance, tolerance)?;
                        }
                    }
                    if previous_end != first_start {
                        return Err(ShapeError::WireNotClosed {
                            face: face_id,
                            wire: wire_index,
                        });
                    }
                }
            }
        }
    }

    for (edge, [forward, backward]) in uses.into_iter().enumerate() {
        let uses = forward + backward;
        if uses == 0 {
            continue;
        }
        if forward != backward {
            if uses == 2 {
                return Err(ShapeError::EdgeDirection { edge });
            }
            return Err(ShapeError::EdgeUseCount { edge, uses });
        }
    }
    // The wires of one face only meet when they share a point or a stretch.
    // A wall a micrometre or a nanometre wide is a real wall: FreeCAD builds
    // those solids, so the clearance is measured at round-off scale rather
    // than at the face tolerance. Exact tangencies and coincident wires sit
    // far below it.
    let wire_tolerance = 1e-11 * (1.0 + diagonal(shape));
    check_wire_clearance(shape, shell, wire_tolerance)?;
    Ok(())
}

/// Whether a planar face's single boundary wire crosses itself.
///
/// The chart of a plane is the plane itself, so two non-neighbouring edges
/// that meet in space also cross in the chart and leave the face region with a
/// folded boundary. Candidate pairs are swept along the world axis that spans
/// the wire most widely, so a finely faceted outline (a gear profile has
/// thousands of short edges) only compares boxes that overlap along that axis
/// instead of every pair in the wire.
fn check_planar_wire_self_clearance(
    shape: &Shape,
    face_id: usize,
    wire_index: usize,
    edges: &[OrientedEdge],
    tolerance: f64,
) -> Result<(), ShapeError> {
    struct Piece<'a> {
        id: usize,
        edge: &'a Edge,
        /// Position in the wire, kept so the reported pair is in wire order.
        index: usize,
        bounds: (Vec3, Vec3),
    }

    let mut pieces = Vec::with_capacity(edges.len());
    for (index, oriented) in edges.iter().enumerate() {
        let edge = shape.edge(oriented.edge);
        let Ok(bounds) = edge_bounds(edge) else {
            continue;
        };
        pieces.push(Piece {
            id: oriented.edge,
            edge,
            index,
            bounds,
        });
    }
    if pieces.len() < 2 {
        return Ok(());
    }
    let mut low = pieces[0].bounds.0;
    let mut high = pieces[0].bounds.1;
    for piece in pieces.iter().skip(1) {
        let (one_low, one_high) = piece.bounds;
        low = Vec3::new(
            low.x.min(one_low.x),
            low.y.min(one_low.y),
            low.z.min(one_low.z),
        );
        high = Vec3::new(
            high.x.max(one_high.x),
            high.y.max(one_high.y),
            high.z.max(one_high.z),
        );
    }
    let extents = [high.x - low.x, high.y - low.y, high.z - low.z];
    let axis = if extents[1] > extents[0] && extents[1] >= extents[2] {
        1
    } else if extents[2] > extents[0] {
        2
    } else {
        0
    };
    let lower = |bounds: (Vec3, Vec3)| match axis {
        0 => bounds.0.x,
        1 => bounds.0.y,
        _ => bounds.0.z,
    };
    let upper = |bounds: (Vec3, Vec3)| match axis {
        0 => bounds.1.x,
        1 => bounds.1.y,
        _ => bounds.1.z,
    };
    pieces.sort_by(|one, two| lower(one.bounds).total_cmp(&lower(two.bounds)));

    let mut active: Vec<usize> = Vec::new();
    for index in 0..pieces.len() {
        let start = lower(pieces[index].bounds);
        active.retain(|&earlier| upper(pieces[earlier].bounds) + tolerance >= start);
        let current = &pieces[index];
        for &earlier in &active {
            let one = &pieces[earlier];
            if one.id == current.id {
                continue;
            }
            let shares_vertex = one.edge.start == current.edge.start
                || one.edge.start == current.edge.end
                || one.edge.end == current.edge.start
                || one.edge.end == current.edge.end;
            if shares_vertex {
                continue;
            }
            if box_gap(one.bounds, current.bounds) > tolerance {
                continue;
            }
            let distance = edge_edge_distance(one.edge, current.edge)?;
            if distance <= tolerance {
                let (first, second) = if one.index < current.index {
                    (one, current)
                } else {
                    (current, one)
                };
                return Err(ShapeError::FaceWireSelfIntersects {
                    face: face_id,
                    wire: wire_index,
                    first: first.id,
                    second: second.id,
                    distance,
                });
            }
        }
        active.push(index);
    }
    Ok(())
}

/// Boundary wires of one face must not touch.
///
/// The wires trim one face, so a point shared by two holes is a zero-width
/// neck in the region: the solid is not a manifold there and a reader sees the
/// face as self-intersecting. The check asks the exact edge curves for their
/// closest approach, not sampled points, because a tangency has distance zero
/// at one point only and a coarse sampling would step over it. A pair closer
/// than the shape tolerance is reported; a real wall between two holes is far
/// wider than that.
///
/// Two touches have a history this kernel supports and are left alone. A hole
/// tangent to an outside face leaves a zero-width seam that the material-side
/// face walks twice (`tests/hole_plate.rs`); it is a single point of contact
/// with the outer wire. A blend whose trim runs along another wire for a
/// stretch (a fillet that fills a shoulder corner to corner) is *not* that
/// shape: the face between the two wires has no area, so the wires coincide
/// and the pair is refused.
fn check_wire_clearance(shape: &Shape, shell: &Shell, tolerance: f64) -> Result<(), ShapeError> {
    for &face_id in &shell.faces {
        let face = shape.face(face_id);
        // One wire of a planar face cannot cross itself: its chart is the
        // plane, so two non-neighbouring edges that meet in space also cross
        // in the chart and leave the region with a folded boundary no mesher
        // or STEP reader accepts. Periodic faces are skipped because their
        // wire may walk a seam edge twice.
        if matches!(face.surface, FaceSurface::Plane(_)) {
            for (wire_index, wire) in face.wires.iter().enumerate() {
                let WireKind::Edges(edges) = &wire.kind else {
                    continue;
                };
                check_planar_wire_self_clearance(shape, face_id, wire_index, edges, tolerance)?;
            }
        }
        // The exact distance between two wires is expensive to find (a grid, a
        // Newton walk and, for two parallel curves, a golden-section polish).
        // Most pairs of a face's wires are nowhere near each other, so each
        // wire gets a box that holds its whole curve and a pair whose boxes are
        // farther apart than the tolerance is skipped: the distance between the
        // boxes is a lower bound on the distance between the wires. A plate
        // with N holes is N*(N-1)/2 pairs; without this every pair paid for the
        // exact search even when the holes were millimetres apart.
        let bounds: Vec<Option<(Vec3, Vec3)>> = face
            .wires
            .iter()
            .map(|wire| wire_bounds(shape, wire))
            .collect();
        for (first, one) in face.wires.iter().enumerate() {
            for (second, other) in face.wires.iter().enumerate().skip(first + 1) {
                if let (Some(one_box), Some(other_box)) = (bounds[first], bounds[second]) {
                    if box_gap(one_box, other_box) > tolerance {
                        continue;
                    }
                }
                let distance = wire_distance(shape, one, other, tolerance)?;
                if distance > tolerance {
                    continue;
                }
                // A single touch between the outer wire and an inner one is the
                // supported tangent seam. A stretch shared by the two wires is
                // a face of zero width and never valid. Two inner wires that
                // touch at a vertex both own are a represented tangency (two
                // tangent holes meet there, and the contact line splits both
                // circles at that vertex); two that merely graze inside their
                // edges are an unrepresented neck and stay refused.
                let represented_tangent = !one.outer
                    && !other.outer
                    && (wires_share_vertex(shape, one, other)
                        || wires_share_tangent_endpoint(shape, one, other, tolerance)?);
                if ((one.outer || other.outer) || represented_tangent)
                    && !wires_overlap(shape, one, other, tolerance)?
                {
                    continue;
                }
                return Err(ShapeError::FaceWiresTouch {
                    face: face_id,
                    first,
                    second,
                    distance,
                });
            }
        }
    }
    Ok(())
}

/// Whether two wires run through one common vertex, as the outlines of two
/// pockets that touch corner to corner do.
fn wires_share_vertex(shape: &Shape, one: &Wire, other: &Wire) -> bool {
    let (WireKind::Edges(one), WireKind::Edges(other)) = (&one.kind, &other.kind) else {
        return false;
    };
    let ends: std::collections::HashSet<usize> = one
        .iter()
        .map(|oriented| shape.edge(oriented.edge))
        .flat_map(|edge| [edge.start, edge.end])
        .collect();
    other
        .iter()
        .map(|oriented| shape.edge(oriented.edge))
        .any(|edge| ends.contains(&edge.start) || ends.contains(&edge.end))
}

/// Whether two wires have an edge end at a shared point with the same tangent
/// direction there, the represented tangency of two tangent holes.
fn wires_share_tangent_endpoint(
    shape: &Shape,
    one: &Wire,
    other: &Wire,
    tolerance: f64,
) -> Result<bool, ShapeError> {
    fn end_tangents(shape: &Shape, wire: &Wire) -> Result<Vec<(Vec3, Vec3)>, ShapeError> {
        let WireKind::Edges(edges) = &wire.kind else {
            return Ok(Vec::new());
        };
        let mut ends = Vec::with_capacity(2 * edges.len());
        for oriented in edges {
            let edge = shape.edge(oriented.edge);
            for (vertex, parameter) in [(edge.start, edge.first), (edge.end, edge.last)] {
                let point = shape.vertex(vertex).point;
                let (_, derivative) = edge.curve.d1(parameter)?;
                if let Some(tangent) = derivative.normalized() {
                    ends.push((point, tangent));
                }
            }
        }
        Ok(ends)
    }
    let first = end_tangents(shape, one)?;
    let second = end_tangents(shape, other)?;
    for (point, tangent) in &first {
        for (other_point, other_tangent) in &second {
            if point.distance(*other_point) <= tolerance
                && tangent.cross(*other_tangent).norm() <= 1e-6
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// A box that holds the whole of an edge's curve, not just its samples.
///
/// A circle or an ellipse has an exact axis-aligned extent; a line is its two
/// ends; a B-spline lies inside the convex hull of its poles. All are supersets
/// of the edge's piece, which is what makes their distance a lower bound.
fn edge_bounds(edge: &Edge) -> Result<(Vec3, Vec3), ShapeError> {
    /// Low and high of `origin + p*cos(t) + q*sin(t)` over `t` in
    /// `[first, last]`, including the interior extrema of the arc.
    fn arc_axis_bounds(first: f64, last: f64, origin: f64, p: f64, q: f64) -> (f64, f64) {
        let amplitude = p.hypot(q);
        if amplitude == 0.0 {
            return (origin, origin);
        }
        let mut low = origin + p * first.cos() + q * first.sin();
        let mut high = low;
        let mut include = |t: f64| {
            let value = origin + p * t.cos() + q * t.sin();
            low = low.min(value);
            high = high.max(value);
        };
        include(last);
        if last - first >= TAU {
            low = low.min(origin - amplitude);
            high = high.max(origin + amplitude);
            return (low, high);
        }
        // p*cos(t) + q*sin(t) is stationary at atan2(q, p) + k*pi.
        let base = q.atan2(p);
        let first_k = ((first - base) / PI).ceil() as i64;
        let last_k = ((last - base) / PI).floor() as i64;
        for k in first_k..=last_k {
            include(base + k as f64 * PI);
        }
        (low, high)
    }

    /// Tight world-axis bounds of a conic arc `origin + a*cos(t) X + b*sin(t) Y`
    /// over the edge's parameter range.
    fn conic_arc_bounds(
        frame: &kern_math::Frame,
        a: f64,
        b: f64,
        first: f64,
        last: f64,
    ) -> (Vec3, Vec3) {
        let center = frame.origin();
        let x = frame.x();
        let y = frame.y();
        let origins = [center.x, center.y, center.z];
        let ex = [x.x, x.y, x.z];
        let ey = [y.x, y.y, y.z];
        let mut low = [0.0; 3];
        let mut high = [0.0; 3];
        for axis in 0..3 {
            let (one, two) =
                arc_axis_bounds(first, last, origins[axis], a * ex[axis], b * ey[axis]);
            low[axis] = one;
            high[axis] = two;
        }
        (
            Vec3::new(low[0], low[1], low[2]),
            Vec3::new(high[0], high[1], high[2]),
        )
    }

    let (low, high) = match &edge.curve {
        EdgeCurve::Line(line) => {
            let one = line.point(edge.first)?;
            let two = line.point(edge.last)?;
            (
                Vec3::new(one.x.min(two.x), one.y.min(two.y), one.z.min(two.z)),
                Vec3::new(one.x.max(two.x), one.y.max(two.y), one.z.max(two.z)),
            )
        }
        EdgeCurve::Circle(circle) => {
            let r = circle.radius();
            conic_arc_bounds(circle.frame(), r, r, edge.first, edge.last)
        }
        EdgeCurve::Ellipse(ellipse) => {
            let (major, minor) = ellipse.radii();
            conic_arc_bounds(ellipse.frame(), major, minor, edge.first, edge.last)
        }
        EdgeCurve::Hyperbola(_) | EdgeCurve::Parabola(_) => {
            crate::shape::conic_bounds(&edge.curve, edge.first, edge.last)?
        }
        EdgeCurve::BSpline(spline) => {
            let mut low = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
            let mut high = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for pole in spline.poles() {
                low = Vec3::new(low.x.min(pole.x), low.y.min(pole.y), low.z.min(pole.z));
                high = Vec3::new(high.x.max(pole.x), high.y.max(pole.y), high.z.max(pole.z));
            }
            (low, high)
        }
    };
    Ok((low, high))
}

/// A box that holds every piece of one wire.
fn wire_bounds(shape: &Shape, wire: &Wire) -> Option<(Vec3, Vec3)> {
    let mut low = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut high = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut any = false;
    let mut include = |piece_low: Vec3, piece_high: Vec3| {
        any = true;
        low = Vec3::new(
            low.x.min(piece_low.x),
            low.y.min(piece_low.y),
            low.z.min(piece_low.z),
        );
        high = Vec3::new(
            high.x.max(piece_high.x),
            high.y.max(piece_high.y),
            high.z.max(piece_high.z),
        );
    };
    match &wire.kind {
        WireKind::Vertex(vertex) => {
            let point = shape.vertex(*vertex).point;
            include(point, point);
        }
        WireKind::Edges(edges) => {
            for oriented in edges {
                let (piece_low, piece_high) = edge_bounds(shape.edge(oriented.edge)).ok()?;
                include(piece_low, piece_high);
            }
        }
    }
    any.then_some((low, high))
}

/// A box that holds the whole of a face's region, or `None` when no cheap
/// conservative bound is available.
///
/// Bounds come from the surface and its parameter domain, not from the wires:
/// a sphere dome bounded only by its equator circle has no wire above the
/// equator yet reaches the pole. The box only lets a ray skip a face it cannot
/// meet, so it must be a superset of the face; wherever that is not certain
/// (`Trimmed` loops may be chart polygons of curved boundaries, and a plane,
/// cylinder or cone that is a whole surface or a complement is unbounded) the
/// answer is `None` and the face is always visited.
pub(crate) fn face_bounds(_shape: &Shape, face: &Face) -> Option<(Vec3, Vec3)> {
    let (u0, u1, v0, v1) = match &face.domain {
        FaceDomain::Rectangle { u0, u1, v0, v1 } => (*u0, *u1, *v0, *v1),
        FaceDomain::Disk { radius } => (-*radius, *radius, -*radius, *radius),
        FaceDomain::Annulus { outer, .. } => (-*outer, *outer, -*outer, *outer),
        FaceDomain::Polygon { points } => {
            if points.is_empty() {
                return None;
            }
            let mut us = (f64::INFINITY, f64::NEG_INFINITY);
            let mut vs = (f64::INFINITY, f64::NEG_INFINITY);
            for &(u, v) in points {
                us = (us.0.min(u), us.1.max(u));
                vs = (vs.0.min(v), vs.1.max(v));
            }
            (us.0, us.1, vs.0, vs.1)
        }
        // A trimmed face's chart loops are sampled polygons, so they are
        // not a safe box. Its region is still contained in the exact boundary
        // edges (planes, cylinders and cones have no interior coordinate
        // extrema) and, on a sphere or torus, in the whole surface's box.
        FaceDomain::Trimmed { .. } => {
            let mut boxed: Option<(Vec3, Vec3)> = None;
            let mut include = |one: (Vec3, Vec3)| {
                boxed = Some(match boxed {
                    None => one,
                    Some(two) => (
                        Vec3::new(
                            two.0.x.min(one.0.x),
                            two.0.y.min(one.0.y),
                            two.0.z.min(one.0.z),
                        ),
                        Vec3::new(
                            two.1.x.max(one.1.x),
                            two.1.y.max(one.1.y),
                            two.1.z.max(one.1.z),
                        ),
                    ),
                });
            };
            for wire in &face.wires {
                let one = wire_bounds(_shape, wire)?;
                include(one);
            }
            // On a sphere or torus a coordinate can peak in the interior of
            // the face, away from its boundary wires; the exact critical
            // points that lie in the chart domain add that part of the box.
            if let Ok(Some([low, high])) = crate::csg::patch_box(face) {
                include((low, high));
            }
            return boxed;
        }
        FaceDomain::Whole | FaceDomain::Complement { .. } => {
            // A sphere or a torus is bounded as a whole; a plane, cylinder or
            // cone with its whole surface or a complement has no finite bound.
            return match &face.surface {
                FaceSurface::Sphere(sphere) => {
                    let r = Vec3::new(sphere.radius(), sphere.radius(), sphere.radius());
                    let center = sphere.frame().origin();
                    Some((center - r, center + r))
                }
                FaceSurface::Torus(torus) => {
                    let (major, minor) = torus.radii();
                    let r = Vec3::new(major + minor, major + minor, major + minor);
                    let center = torus.frame().origin();
                    Some((center - r, center + r))
                }
                _ => None,
            };
        }
    };
    surface_window_box(&face.surface, Some(((u0, u1), (v0, v1))))
}

/// The least and greatest values of `a cos t + b sin t` over `t` in `[lo, hi]`.
fn trig_range(lo: f64, hi: f64, a: f64, b: f64) -> (f64, f64) {
    let (mut low, mut high) = if hi - lo >= TAU - 1e-12 {
        let radius = a.hypot(b);
        (-radius, radius)
    } else {
        let one = a * lo.cos() + b * lo.sin();
        let two = a * hi.cos() + b * hi.sin();
        (one.min(two), one.max(two))
    };
    if hi - lo < TAU - 1e-12 && a.hypot(b) > 0.0 {
        let turn = b.atan2(a);
        let first = ((lo - turn) / PI).ceil();
        let last = ((hi - turn) / PI).floor();
        let mut k = first;
        while k <= last {
            let t = turn + k * PI;
            let value = a * t.cos() + b * t.sin();
            low = low.min(value);
            high = high.max(value);
            k += 1.0;
        }
    }
    (low, high)
}

/// A conservative world box around the part of a surface a parameter
/// rectangle covers.
///
/// Planes, cylinders and cones are exact boxes of their window corners or end
/// circles. A sphere and a torus are bounded over their exact `(u, v)` window:
/// the trigonometric coordinate ranges are split at the chart's sign changes
/// so no point of the window lies outside the box. A surface with no window
/// has only a whole-surface box for a sphere or torus; a plane, cylinder or
/// cone is unbounded in that parameter and gives `None`.
pub(crate) fn surface_window_box(
    surface: &FaceSurface,
    window: Option<((f64, f64), (f64, f64))>,
) -> Option<(Vec3, Vec3)> {
    let circle_extent = |frame: &kern_math::Frame, a: f64, b: f64| {
        let x = frame.x();
        let y = frame.y();
        Vec3::new(
            (a * x.x).hypot(b * y.x),
            (a * x.y).hypot(b * y.y),
            (a * x.z).hypot(b * y.z),
        )
    };
    let union = |one: (Vec3, Vec3), other: (Vec3, Vec3)| {
        (
            Vec3::new(
                one.0.x.min(other.0.x),
                one.0.y.min(other.0.y),
                one.0.z.min(other.0.z),
            ),
            Vec3::new(
                one.1.x.max(other.1.x),
                one.1.y.max(other.1.y),
                one.1.z.max(other.1.z),
            ),
        )
    };
    match surface {
        FaceSurface::Plane(plane) => {
            let ((u0, u1), (v0, v1)) = window?;
            let frame = plane.frame();
            let mut low = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
            let mut high = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for (u, v) in [(u0, v0), (u0, v1), (u1, v0), (u1, v1)] {
                let point = frame.point(u, v, 0.0);
                low = Vec3::new(low.x.min(point.x), low.y.min(point.y), low.z.min(point.z));
                high = Vec3::new(
                    high.x.max(point.x),
                    high.y.max(point.y),
                    high.z.max(point.z),
                );
            }
            Some((low, high))
        }
        FaceSurface::Cylinder(cylinder) => {
            let ((_, _), (v0, v1)) = window?;
            let frame = cylinder.frame();
            let half = circle_extent(frame, cylinder.radius(), cylinder.radius());
            let one = frame.origin() + frame.z() * v0;
            let two = frame.origin() + frame.z() * v1;
            Some(union((one - half, one + half), (two - half, two + half)))
        }
        FaceSurface::Cone(cone) => {
            let ((_, _), (v0, v1)) = window?;
            let frame = cone.frame();
            let (radius, half_angle) = cone.shape();
            let (sin_angle, cos_angle) = half_angle.sin_cos();
            let r_one = (radius + v0 * sin_angle).abs();
            let r_two = (radius + v1 * sin_angle).abs();
            let r = r_one.max(r_two);
            let half = circle_extent(frame, r, r);
            let one = frame.origin() + frame.z() * (v0 * cos_angle);
            let two = frame.origin() + frame.z() * (v1 * cos_angle);
            Some(union((one - half, one + half), (two - half, two + half)))
        }
        FaceSurface::Sphere(sphere) => {
            let radius = sphere.radius();
            let frame = sphere.frame();
            let center = frame.origin();
            let Some(((u0, u1), (v0, v1))) = window else {
                let r = Vec3::new(radius, radius, radius);
                return Some((center - r, center + r));
            };
            let ex = [frame.x().x, frame.x().y, frame.x().z];
            let ey = [frame.y().x, frame.y().y, frame.y().z];
            let ez = [frame.z().x, frame.z().y, frame.z().z];
            let mut low = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
            let mut high = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for axis in 0..3 {
                let (xa, ya, za) = (ex[axis], ey[axis], ez[axis]);
                let (a_low, a_high) = trig_range(u0, u1, xa, ya);
                // Split the v interval where cos(v) changes sign so the
                // extreme u value is fixed on each piece.
                let mut cuts = vec![v0, v1];
                let mut k = ((v0 - FRAC_PI_2) / PI).ceil();
                while k <= ((v1 - FRAC_PI_2) / PI).floor() {
                    cuts.push(FRAC_PI_2 + k * PI);
                    k += 1.0;
                }
                cuts.sort_by(|a, b| a.total_cmp(b));
                let mut axis_low = f64::INFINITY;
                let mut axis_high = f64::NEG_INFINITY;
                for pair in cuts.windows(2) {
                    let (lo, hi) = (pair[0], pair[1]);
                    if hi - lo <= 1e-15 {
                        continue;
                    }
                    let mid = 0.5 * (lo + hi);
                    let (amp_max, amp_min) = if mid.cos() >= 0.0 {
                        (a_high, a_low)
                    } else {
                        (a_low, a_high)
                    };
                    let (_, max_v) = trig_range(lo, hi, amp_max, za);
                    let (min_v, _) = trig_range(lo, hi, amp_min, za);
                    axis_low = axis_low.min(radius * min_v);
                    axis_high = axis_high.max(radius * max_v);
                }
                let origin = match axis {
                    0 => center.x,
                    1 => center.y,
                    _ => center.z,
                };
                let (slot_low, slot_high) = match axis {
                    0 => (&mut low.x, &mut high.x),
                    1 => (&mut low.y, &mut high.y),
                    _ => (&mut low.z, &mut high.z),
                };
                *slot_low = origin + axis_low;
                *slot_high = origin + axis_high;
            }
            Some((low, high))
        }
        FaceSurface::Torus(torus) => {
            let (major, minor) = torus.radii();
            let frame = torus.frame();
            let center = frame.origin();
            let Some(((u0, u1), (v0, v1))) = window else {
                let r = Vec3::new(major + minor, major + minor, major + minor);
                return Some((center - r, center + r));
            };
            let ex = [frame.x().x, frame.x().y, frame.x().z];
            let ey = [frame.y().x, frame.y().y, frame.y().z];
            let ez = [frame.z().x, frame.z().y, frame.z().z];
            let mut low = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
            let mut high = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for axis in 0..3 {
                let (xa, ya, za) = (ex[axis], ey[axis], ez[axis]);
                let (a_low, a_high) = trig_range(u0, u1, xa, ya);
                // Split v where the radial factor `major + minor cos v`
                // changes sign, so its product with the u amplitude is
                // monotone in the amplitude on each piece.
                let mut cuts = vec![v0, v1];
                let ratio = -major / minor;
                if ratio.abs() <= 1.0 {
                    let base = ratio.acos();
                    let mut k = ((v0 - base) / TAU).ceil();
                    while base + k * TAU <= v1 {
                        let t = base + k * TAU;
                        if t > v0 && t < v1 {
                            cuts.push(t);
                        }
                        k += 1.0;
                    }
                    let mirrored = TAU - base;
                    let mut k = ((v0 - mirrored) / TAU).ceil();
                    while mirrored + k * TAU <= v1 {
                        let t = mirrored + k * TAU;
                        if t > v0 && t < v1 {
                            cuts.push(t);
                        }
                        k += 1.0;
                    }
                }
                cuts.sort_by(|a, b| a.total_cmp(b));
                let mut axis_low = f64::INFINITY;
                let mut axis_high = f64::NEG_INFINITY;
                for pair in cuts.windows(2) {
                    let (lo, hi) = (pair[0], pair[1]);
                    if hi - lo <= 1e-15 {
                        continue;
                    }
                    let mid = 0.5 * (lo + hi);
                    let radial = major + minor * mid.cos();
                    let (amp_max, amp_min) = if radial >= 0.0 {
                        (a_high, a_low)
                    } else {
                        (a_low, a_high)
                    };
                    let (max_low, max_high) = trig_range(lo, hi, minor * amp_max, minor * za);
                    axis_high = axis_high.max(major * amp_max + max_high);
                    axis_low = axis_low.min(major * amp_max + max_low);
                    let (min_low, min_high) = trig_range(lo, hi, minor * amp_min, minor * za);
                    axis_low = axis_low.min(major * amp_min + min_low);
                    axis_high = axis_high.max(major * amp_min + min_high);
                }
                let origin = match axis {
                    0 => center.x,
                    1 => center.y,
                    _ => center.z,
                };
                let (slot_low, slot_high) = match axis {
                    0 => (&mut low.x, &mut high.x),
                    1 => (&mut low.y, &mut high.y),
                    _ => (&mut low.z, &mut high.z),
                };
                *slot_low = origin + axis_low;
                *slot_high = origin + axis_high;
            }
            Some((low, high))
        }
        FaceSurface::BSpline(spline) => {
            // Positive weights put a rational B-spline inside the convex hull
            // of its poles, so the pole box bounds the whole surface.
            let mut low = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
            let mut high = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for row in spline.poles() {
                for &pole in row {
                    low = Vec3::new(low.x.min(pole.x), low.y.min(pole.y), low.z.min(pole.z));
                    high = Vec3::new(high.x.max(pole.x), high.y.max(pole.y), high.z.max(pole.z));
                }
            }
            low.x.is_finite().then_some((low, high))
        }
    }
}

/// The distance between two axis-aligned boxes, zero when they overlap.
fn box_gap(one: (Vec3, Vec3), other: (Vec3, Vec3)) -> f64 {
    let gap = |low_one: f64, high_one: f64, low_other: f64, high_other: f64| {
        (low_one - high_other).max(low_other - high_one).max(0.0)
    };
    let dx = gap(one.0.x, one.1.x, other.0.x, other.1.x);
    let dy = gap(one.0.y, one.1.y, other.0.y, other.1.y);
    let dz = gap(one.0.z, one.1.z, other.0.z, other.1.z);
    dx.hypot(dy).hypot(dz)
}

/// Whether two wires run together along a stretch, not just touch at a point.
///
/// The exact minimum already said they meet. Sampling one wire and asking how
/// much of it stays within the tolerance of the other separates a graze (a
/// fraction of a percent, set by the square root of the tolerance) from a
/// coincident arc (all of it). Both directions are measured, so a short wire
/// that lies on a long one still counts.
fn wires_overlap(
    shape: &Shape,
    one: &Wire,
    other: &Wire,
    tolerance: f64,
) -> Result<bool, ShapeError> {
    let (close, total) = near_counts(shape, one, other, tolerance)?;
    if total > 0 && close >= 3 && close * 50 >= total {
        return Ok(true);
    }
    let (close, total) = near_counts(shape, other, one, tolerance)?;
    Ok(total > 0 && close >= 3 && close * 50 >= total)
}

/// The number of `one`'s samples within `tolerance` of `other`, and the total.
fn near_counts(
    shape: &Shape,
    one: &Wire,
    other: &Wire,
    tolerance: f64,
) -> Result<(usize, usize), ShapeError> {
    const SAMPLES: usize = 64;
    // The exact distance from a sample point to a piece is far more expensive
    // than a box test. A piece whose box is farther than the tolerance from
    // the point cannot be within the tolerance, so only pieces whose boxes
    // reach the point are measured exactly; the count is unchanged because
    // the skipped pieces could never bring the nearest distance down to it.
    let other_pieces: Vec<(Piece, Option<(Vec3, Vec3)>)> = wire_pieces(other)
        .into_iter()
        .map(|piece| (piece, piece_bounds(shape, piece)))
        .collect();
    let mut total = 0_usize;
    let mut close = 0_usize;
    for piece in wire_pieces(one) {
        // Only the pieces whose box reaches this piece's box can be close to
        // one of its samples. A rim with hundreds of arcs then measures each
        // arc against its neighbours instead of the whole rim.
        let own = piece_bounds(shape, piece);
        let reachable: Vec<&(Piece, Option<(Vec3, Vec3)>)> = other_pieces
            .iter()
            .filter(|(_, bounds)| match (own, bounds) {
                (Some(own), Some(bounds)) => box_gap(own, *bounds) <= tolerance,
                _ => true,
            })
            .collect();
        if reachable.is_empty() {
            total += match piece {
                Piece::Point(_) => 1,
                Piece::Edge(_) => SAMPLES - 2,
            };
            continue;
        }
        let mut points = Vec::new();
        match piece {
            Piece::Point(vertex) => points.push(shape.vertex(vertex).point),
            Piece::Edge(edge) => {
                let edge = shape.edge(edge);
                // Endpoint samples at a tangency are already handled by the
                // exact distance check; counting them here made two wires
                // touching at a few shared vertices look like a coincident
                // stretch (`close * 50 >= total`). Sample the interior only.
                for index in 1..SAMPLES - 1 {
                    let t =
                        edge.first + (edge.last - edge.first) * index as f64 / (SAMPLES - 1) as f64;
                    points.push(edge.point(t)?);
                }
            }
        }
        for point in points {
            total += 1;
            for &&(other_piece, bounds) in &reachable {
                if let Some((low, high)) = bounds {
                    if box_gap((point, point), (low, high)) > tolerance {
                        continue;
                    }
                }
                let distance = match other_piece {
                    Piece::Point(vertex) => shape.vertex(vertex).point.distance(point),
                    Piece::Edge(edge) => point_edge_distance(point, shape.edge(edge))?,
                };
                if distance <= tolerance {
                    close += 1;
                    break;
                }
            }
        }
    }
    Ok((close, total))
}

/// The closest approach of two wires of one face, to within `tolerance`:
/// a pair of pieces whose boxes are farther apart than that cannot be the
/// closest pair, so its exact distance is not needed. When the answer is
/// "closer than the tolerance" every remaining pair was measured, so the
/// distance is exact; `INFINITY` means every pair was ruled out that way.
fn wire_distance(
    shape: &Shape,
    one: &Wire,
    other: &Wire,
    tolerance: f64,
) -> Result<f64, ShapeError> {
    let mut best = f64::INFINITY;
    for a in wire_pieces(one) {
        let Some(a_box) = piece_bounds(shape, a) else {
            continue;
        };
        for b in wire_pieces(other) {
            let Some(b_box) = piece_bounds(shape, b) else {
                continue;
            };
            if box_gap(a_box, b_box) > tolerance {
                continue;
            }
            let distance = piece_distance(shape, a, b)?;
            if !distance.is_finite() {
                return Err(ShapeError::NotFinite);
            }
            if distance < best {
                best = distance;
            }
        }
    }
    Ok(best)
}

/// A box that holds one piece of a wire.
fn piece_bounds(shape: &Shape, piece: Piece) -> Option<(Vec3, Vec3)> {
    match piece {
        Piece::Point(vertex) => {
            let point = shape.vertex(vertex).point;
            Some((point, point))
        }
        Piece::Edge(edge) => edge_bounds(shape.edge(edge)).ok(),
    }
}

/// One piece of a wire: a whole edge, or a degenerate point wire.
#[derive(Clone, Copy)]
enum Piece {
    Edge(usize),
    Point(usize),
}

fn wire_pieces(wire: &Wire) -> Vec<Piece> {
    match &wire.kind {
        WireKind::Edges(edges) => edges
            .iter()
            .map(|oriented| Piece::Edge(oriented.edge))
            .collect(),
        WireKind::Vertex(vertex) => vec![Piece::Point(*vertex)],
    }
}

fn piece_distance(shape: &Shape, a: Piece, b: Piece) -> Result<f64, ShapeError> {
    match (a, b) {
        (Piece::Point(one), Piece::Point(two)) => {
            Ok(shape.vertex(one).point.distance(shape.vertex(two).point))
        }
        (Piece::Point(point), Piece::Edge(edge)) => {
            point_edge_distance(shape.vertex(point).point, shape.edge(edge))
        }
        (Piece::Edge(edge), Piece::Point(point)) => {
            point_edge_distance(shape.vertex(point).point, shape.edge(edge))
        }
        (Piece::Edge(one), Piece::Edge(two)) => {
            edge_edge_distance(shape.edge(one), shape.edge(two))
        }
    }
}

/// The closest approach of a point to an edge.
///
/// A coarse sweep of the edge finds the basin of the minimum; a compass search
/// then walks it down to the curve itself. The sweep matters for a closed edge,
/// where a plain descent could start on the far side and stop at a local
/// maximum of the distance to the query.
fn point_edge_distance(point: Vec3, edge: &Edge) -> Result<f64, ShapeError> {
    Ok(point_edge_parameter(point, edge)?.0)
}

/// The closest approach of two straight edges, as a closed-form segment to
/// segment distance.
///
/// A finely faceted planar wire (a gear outline has thousands of short
/// straight edges) asks for the distance of neighbouring, non-touching
/// segments many times; the general grid-and-Newton search costs far more
/// than the geometry needs.
fn line_segment_distance(one: &Edge, other: &Edge) -> Result<f64, ShapeError> {
    let p1 = one.point(one.first)?;
    let p2 = one.point(one.last)?;
    let q1 = other.point(other.first)?;
    let q2 = other.point(other.last)?;
    let d1 = p2 - p1;
    let d2 = q2 - q1;
    let r = p1 - q1;
    let a = d1.norm2();
    let e = d2.norm2();
    let f = d2.dot(r);
    let (s, t);
    if a <= 1e-30 && e <= 1e-30 {
        return Ok(r.norm());
    } else if a <= 1e-30 {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(r);
        if e <= 1e-30 {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut ss = if denom > 1e-30 * a * e {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut tt = (b * ss + f) / e;
            if tt < 0.0 {
                tt = 0.0;
                ss = (-c / a).clamp(0.0, 1.0);
            } else if tt > 1.0 {
                tt = 1.0;
                ss = ((b - c) / a).clamp(0.0, 1.0);
            }
            s = ss;
            t = tt;
        }
    }
    Ok((p1 + d1 * s).distance(q1 + d2 * t))
}

/// The closest approach of two edges, on their exact curves.
///
/// A coarse grid finds the right basin, then Newton on the squared distance
/// walks it down. The closest-point system is singular exactly at a tangency,
/// but the step stays finite there because both the residual and the
/// determinant are second order in the offsets; a golden-section polish over
/// one parameter recovers a double root to full precision when the directions
/// come out parallel.
fn edge_edge_distance(one: &Edge, other: &Edge) -> Result<f64, ShapeError> {
    if matches!(one.curve, EdgeCurve::Line(_)) && matches!(other.curve, EdgeCurve::Line(_)) {
        return line_segment_distance(one, other);
    }
    if let (EdgeCurve::Circle(first), EdgeCurve::Circle(second)) = (&one.curve, &other.curve) {
        if let Some(distance) = parallel_circle_arc_distance(one, first, other, second) {
            return Ok(distance);
        }
    }
    edge_edge_distance_generic(one, other)
}

/// Whether a circle parameter `angle` lies on the arc `[first, last]`.
fn circle_parameter_contains(first: f64, last: f64, angle: f64) -> bool {
    let width = last - first;
    if width >= TAU - 1e-12 {
        return true;
    }
    if width.is_nan() || width <= 0.0 {
        return false;
    }
    let eps = 1e-11 * (1.0 + angle.abs() + first.abs() + last.abs());
    let base = ((first - angle) / TAU).floor();
    for shift in 0..=2 {
        let t = angle + (base + shift as f64) * TAU;
        if t >= first - eps && t <= last + eps {
            return true;
        }
    }
    false
}

/// The closest approach of two circular arcs in parallel planes, exactly.
///
/// Boundary wires on round parts are large and small arcs of parallel
/// circles: hole rims, a disc rim, a bore. When the planes are parallel the
/// squared distance separates into an in-plane part and the plane separation,
/// so the closest pair is one of a few closed-form candidates in the plane:
/// a crossing of the two circles, a radial line through both centres, or an
/// endpoint of one arc projected onto the other circle (or onto its endpoint).
/// A tangent pair (two tangent holes, a hole tangent to the rim) reaches its
/// minimum at a double root where the general Newton walk degenerates, so the
/// closed form also avoids the golden-section polish there. Returns `None`
/// when the inputs are not two positive-radius parallel circles, leaving the
/// generic search to handle them.
fn parallel_circle_arc_distance(
    one: &Edge,
    first: &kern_math::Circle,
    other: &Edge,
    second: &kern_math::Circle,
) -> Option<f64> {
    let (r1, r2) = (first.radius(), second.radius());
    if !(r1.is_finite() && r2.is_finite()) || r1 <= 0.0 || r2 <= 0.0 {
        return None;
    }
    let (a0, a1) = (one.first, one.last);
    let (b0, b1) = (other.first, other.last);
    if !(a0.is_finite() && a1.is_finite() && b0.is_finite() && b1.is_finite()) || a1 < a0 || b1 < b0
    {
        return None;
    }
    let f1 = first.frame();
    let f2 = second.frame();
    let normal = f1.z();
    if normal.cross(f2.z()).norm() > 1e-12 {
        return None;
    }
    let offset = f2.origin() - f1.origin();
    let height = offset.dot(normal);
    let in_plane = offset - normal * height;
    let dx = in_plane.dot(f1.x());
    let dy = in_plane.dot(f1.y());
    // Circle 2's frame in circle 1's plane. The two axes are orthonormal even
    // when the planes face opposite ways (their determinant then flips).
    let ex = (f2.x().dot(f1.x()), f2.x().dot(f1.y()));
    let ey = (f2.y().dot(f1.x()), f2.y().dot(f1.y()));
    let contains_1 = |angle: f64| circle_parameter_contains(a0, a1, angle);
    let contains_2_angle = |angle: f64| circle_parameter_contains(b0, b1, angle);
    let contains_2_point = |p: (f64, f64)| -> bool {
        let qx = p.0 - dx;
        let qy = p.1 - dy;
        let along_x = qx * ex.0 + qy * ex.1;
        let along_y = qx * ey.0 + qy * ey.1;
        contains_2_angle(along_y.atan2(along_x))
    };
    let point_1 = |angle: f64| (r1 * angle.cos(), r1 * angle.sin());
    let point_2 = |parameter: f64| {
        let (sin, cos) = parameter.sin_cos();
        (
            dx + r2 * (cos * ex.0 + sin * ey.0),
            dy + r2 * (cos * ex.1 + sin * ey.1),
        )
    };
    let mut best = f64::INFINITY;
    let mut consider = |p1: (f64, f64), p2: (f64, f64)| {
        let ddx = p1.0 - p2.0;
        let ddy = p1.1 - p2.1;
        let distance = (ddx * ddx + ddy * ddy + height * height).sqrt();
        if distance < best {
            best = distance;
        }
    };
    let ends_1 = [point_1(a0), point_1(a1)];
    let ends_2 = [point_2(b0), point_2(b1)];
    for &p1 in &ends_1 {
        for &p2 in &ends_2 {
            consider(p1, p2);
        }
        let qx = p1.0 - dx;
        let qy = p1.1 - dy;
        let reach = qx.hypot(qy);
        if reach > 0.0 {
            let p2 = (dx + r2 * qx / reach, dy + r2 * qy / reach);
            if contains_2_point(p2) {
                consider(p1, p2);
            }
        }
    }
    for &p2 in &ends_2 {
        let angle = p2.1.atan2(p2.0);
        if contains_1(angle) {
            consider(point_1(angle), p2);
        }
    }
    let centers = dx.hypot(dy);
    if centers > 0.0 {
        let ux = dx / centers;
        let uy = dy / centers;
        for sign_1 in [1.0, -1.0] {
            let p1 = (sign_1 * r1 * ux, sign_1 * r1 * uy);
            if !contains_1(p1.1.atan2(p1.0)) {
                continue;
            }
            for sign_2 in [1.0, -1.0] {
                let p2 = (dx + sign_2 * r2 * ux, dy + sign_2 * r2 * uy);
                if contains_2_point(p2) {
                    consider(p1, p2);
                }
            }
        }
        // Circle crossings: their planar separation is zero, so the distance
        // is the plane separation when both crossing points lie on the arcs.
        let scale = r1 + r2 + centers;
        let eps = 1e-12 * scale.max(1.0);
        if centers <= r1 + r2 + eps && centers + eps >= (r1 - r2).abs() {
            let along = (r1 * r1 - r2 * r2 + centers * centers) / (2.0 * centers);
            let squared = r1 * r1 - along * along;
            let half = if squared > 0.0 { squared.sqrt() } else { 0.0 };
            let base = (along * ux, along * uy);
            for sign in [1.0, -1.0] {
                let p = (base.0 - sign * half * uy, base.1 + sign * half * ux);
                if contains_1(p.1.atan2(p.0)) && contains_2_point(p) {
                    consider(p, p);
                }
            }
        }
    }
    best.is_finite().then_some(best)
}

/// The general closest-approach search for two edges when no closed form
/// applies.
fn edge_edge_distance_generic(one: &Edge, other: &Edge) -> Result<f64, ShapeError> {
    const SAMPLES: usize = 16;
    let (a0, a1) = (one.first, one.last);
    let (b0, b1) = (other.first, other.last);
    let mut best = (f64::INFINITY, a0, b0);
    for i in 0..SAMPLES {
        let ta = a0 + (a1 - a0) * i as f64 / (SAMPLES - 1) as f64;
        let pa = one.point(ta)?;
        for j in 0..SAMPLES {
            let tb = b0 + (b1 - b0) * j as f64 / (SAMPLES - 1) as f64;
            let distance = pa.distance(other.point(tb)?);
            if distance < best.0 {
                best = (distance, ta, tb);
            }
        }
    }
    let mut t = best.1;
    let mut s = best.2;
    let mut distance = best.0;
    for _ in 0..80 {
        let (pa, da, dda) = one.curve.d2(t)?;
        let (pb, db, ddb) = other.curve.d2(s)?;
        let offset = pa - pb;
        let g1 = offset.dot(da);
        let g2 = -offset.dot(db);
        let aa = da.norm2() + offset.dot(dda);
        let bb = -da.dot(db);
        let cc = db.norm2() - offset.dot(ddb);
        let determinant = aa * cc - bb * bb;
        if determinant.abs() <= 1e-30 * aa.abs().max(cc.abs()).max(1.0) {
            break;
        }
        let step_t = (-g1 * cc + bb * g2) / determinant;
        let step_s = (bb * g1 - aa * g2) / determinant;
        if !(step_t.is_finite() && step_s.is_finite()) {
            break;
        }
        if step_t.abs() > 10.0 * (1.0 + t.abs()) || step_s.abs() > 10.0 * (1.0 + s.abs()) {
            break;
        }
        let current = offset.norm2();
        let mut factor = 1.0;
        let mut accepted = false;
        let mut next = (t, s);
        for _ in 0..40 {
            let nt = (t + factor * step_t).clamp(a0, a1);
            let ns = (s + factor * step_s).clamp(b0, b1);
            if (one.point(nt)? - other.point(ns)?).norm2() < current {
                next = (nt, ns);
                accepted = true;
                break;
            }
            factor *= 0.5;
        }
        if !accepted {
            break;
        }
        let movement = (next.0 - t).abs() + (next.1 - s).abs();
        (t, s) = next;
        let found = one.point(t)?.distance(other.point(s)?);
        if found < distance {
            distance = found;
        }
        if movement <= 1e-15 * (1.0 + t.abs() + s.abs()) {
            break;
        }
    }
    // The Newton system degenerates at a graze. When the two tangents are
    // parallel at the closest pair, scan one parameter around it while the
    // other follows the projection: the distance is then one smooth valley and
    // a golden section reaches its bottom.
    let (_, da) = one.curve.d1(t)?;
    let (_, db) = other.curve.d1(s)?;
    if da.cross(db).norm() <= 1e-5 * da.norm() * db.norm() {
        let window = 0.05 * (1.0 + t.abs());
        let lo = (t - window).clamp(a0, a1);
        let hi = (t + window).clamp(a0, a1);
        if hi > lo {
            let shrink = 0.5 * (5.0_f64.sqrt() - 1.0);
            let mut left = lo;
            let mut right = hi;
            let mut c = right - shrink * (right - left);
            let mut d = left + shrink * (right - left);
            let mut fc = edge_distance_at(one, other, c)?.0;
            let mut fd = edge_distance_at(one, other, d)?.0;
            for _ in 0..100 {
                if fc <= fd {
                    right = d;
                    d = c;
                    fd = fc;
                    c = right - shrink * (right - left);
                    fc = edge_distance_at(one, other, c)?.0;
                } else {
                    left = c;
                    c = d;
                    fc = fd;
                    d = left + shrink * (right - left);
                    fd = edge_distance_at(one, other, d)?.0;
                }
            }
            distance = distance.min(fc).min(fd);
        }
    }
    Ok(distance)
}

/// Distance from one point of `one` to `other`, and the point's nearest
/// parameter on `one` is the query. The parameter on `other` follows.
fn edge_distance_at(one: &Edge, other: &Edge, t: f64) -> Result<(f64, f64), ShapeError> {
    let point = one.point(t)?;
    let (distance, s) = point_edge_parameter(point, other)?;
    Ok((distance, s))
}

/// The closest point of an edge to a point, with its parameter.
fn point_edge_parameter(point: Vec3, edge: &Edge) -> Result<(f64, f64), ShapeError> {
    const SAMPLES: usize = 24;
    let (first, last) = (edge.first, edge.last);
    let mut best = (f64::INFINITY, first);
    for index in 0..SAMPLES {
        let t = first + (last - first) * index as f64 / (SAMPLES - 1) as f64;
        let distance = edge.point(t)?.distance(point);
        if distance < best.0 {
            best = (distance, t);
        }
    }
    let mut t = best.1;
    let mut distance = best.0;
    let mut step = (last - first) / SAMPLES as f64;
    for _ in 0..200 {
        let mut improved = false;
        for delta in [step, -step] {
            let candidate = (t + delta).clamp(first, last);
            let found = edge.point(candidate)?.distance(point);
            if found < distance {
                distance = found;
                t = candidate;
                improved = true;
            }
        }
        if !improved {
            step *= 0.5;
        }
        if step <= 1e-14 * (1.0 + first.abs().max(last.abs())) {
            break;
        }
    }
    Ok((distance, t))
}

fn check_on_surface(
    face: FaceId,
    edge: Option<usize>,
    distance: f64,
    tolerance: f64,
) -> Result<(), ShapeError> {
    if !distance.is_finite() || distance > tolerance {
        return Err(ShapeError::EdgeOffSurface {
            edge: edge.unwrap_or(usize::MAX),
            face,
            distance,
        });
    }
    Ok(())
}

/// Check that each face of the solid's boundary has material behind it.
///
/// Every face is sampled at a point of the region it claims (its domain) and
/// the solid's own membership is asked at that point stepped a little along
/// the outward normal, and a little against it. On a boundary the first answer
/// is outside and the second is inside. A face that is doubled, flipped or
/// covering a part of its surface that is not the boundary fails here, even
/// when the shell is closed and every edge is used twice: the dome whose sphere
/// got a north cap and a south-of-the-hole band was one such shell.
fn check_material_side(
    shape: &Shape,
    solid: &crate::shape::Solid,
    offset: f64,
) -> Result<(), ShapeError> {
    // The face boxes are built once per solid and reused for every probe of
    // every face. A ray that misses a face's box cannot meet the face, so the
    // exact ray cast skips it; the hits, and with them the answer, are those
    // the unaccelerated cast would find.
    let classifier = crate::classify::SolidClassifier::new(shape, solid);
    // A face beside a very thin wall (a slot a hair from the side of a box)
    // has material behind it only within that wall's width. The nominal step
    // is far wider than such a wall, so a failed probe is retried at smaller
    // steps; an exact primitive class answers without a tolerance floor, while
    // a shape built by faces needs to stay above its ray-cast resolution.
    let exact = !matches!(solid.class, crate::shape::SolidClass::General);
    let steps: &[f64] = if exact {
        &[1.0, 1e-1, 1e-2, 1e-3, 1e-4, 1e-5, 1e-6, 1e-7, 1e-8, 1e-9]
    } else {
        &[1.0, 1e-1, 1e-2, 1e-3, 1e-4, 1e-5, 1e-6, 1e-7]
    };
    let mut face_ids = Vec::new();
    for shell in std::iter::once(&solid.outer).chain(solid.voids.iter()) {
        face_ids.extend_from_slice(&shell.faces);
    }
    // Each face's probe only reads the unchanged shape and the classifier's
    // read-only indexes, so faces are checked in parallel on large shells. The
    // results are inspected in the original face order, so the first failure
    // is the same face the serial walk would report.
    let check_face = |face_id: usize| -> Result<Option<usize>, ShapeError> {
        let face = shape.face(face_id);
        let samples = face_samples(face, face_id)?;
        let mut any_sample = !samples.is_empty();
        let mut on_boundary = false;
        // A region offers a few points. One of them can land exactly on a seam
        // plane of an earlier boolean, where an operand's own membership test
        // is decided by a comparison of equal numbers and says nothing; the
        // face is accepted when any point puts the material behind it.
        let probe = |(u, v): (f64, f64)| -> Result<bool, ShapeError> {
            let (point, du, dv) = face.surface.d1(u, v)?;
            let Some(normal) = du.cross(dv).normalized() else {
                return Ok(false);
            };
            let outward = if face.same_sense { normal } else { -normal };
            for &step in steps {
                let reach = offset * step;
                let behind = classifier.inside(point - outward * reach)?;
                if !behind {
                    continue;
                }
                let beyond = classifier.inside(point + outward * reach)?;
                if !beyond {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        for (u, v) in samples {
            if probe((u, v))? {
                on_boundary = true;
                break;
            }
        }
        // The ordinary scanline samples settle almost every face. Only when
        // they all fail are the golden-ratio cuts tried, and only then is the
        // triangulated fallback built: triangulating every trimmed face up
        // front cost most of validation on plates with many holes.
        if !on_boundary {
            for (u, v) in face_extra_samples(face) {
                any_sample = true;
                if probe((u, v))? {
                    on_boundary = true;
                    break;
                }
            }
        }
        if !on_boundary {
            if let Some(fallback) = face_fallback_sample(face) {
                any_sample = true;
                on_boundary = probe(fallback)?;
            }
        }
        // The polygon loops in a trimmed domain are chords of curved edges.
        // A sliver thinner than the chord error of its arcs lies between those
        // chords and the true surface boundary, so every polygon sample can
        // fall just outside the solid even though the face is real. Fall back
        // to points a hair inside the analytic boundary wires.
        if !on_boundary {
            for sample in face_boundary_samples(shape, face) {
                any_sample = true;
                if probe(sample)? {
                    on_boundary = true;
                    break;
                }
            }
        }
        if !any_sample {
            // A domain with no interior point to offer (a complement whose
            // chart its loops cover) cannot be probed here; the shell checks
            // still apply to it.
            return Ok(None);
        }
        if !on_boundary {
            return Ok(Some(face_id));
        }
        Ok(None)
    };
    // Starting the worker pool costs more than checking a small shell face
    // by face serially.
    const PARALLEL_MIN_FACES: usize = 32;
    let results: Vec<Result<Option<usize>, ShapeError>> =
        if face_ids.len() >= PARALLEL_MIN_FACES && crate::thread_count() > 1 {
            use rayon::prelude::*;
            face_ids
                .par_iter()
                .map(|&face_id| check_face(face_id))
                .collect()
        } else {
            face_ids
                .iter()
                .map(|&face_id| check_face(face_id))
                .collect()
        };
    for result in results {
        if let Some(face_id) = result? {
            return Err(ShapeError::FaceNotOnBoundary { face: face_id });
        }
    }
    Ok(())
}

/// Points of the region a face claims, in the surface's own parameters.
///
/// The domain is what the face says it covers, and the mass properties are
/// integrated over it, so it is the right place to ask whether the face is on
/// the boundary. A rectangle, disk or annulus has an obvious middle; a polygon
/// or trimmed region is sampled along its widest spans, or at the centre of its
/// largest triangle when the scanline finds no span (and the triangulator does
/// chain the region). A complement (a closed surface less some loops) is
/// sampled at the pole or seam that no loop covers.
fn face_samples(face: &Face, face_id: FaceId) -> Result<Vec<(f64, f64)>, ShapeError> {
    Ok(match &face.domain {
        FaceDomain::Rectangle { u0, u1, v0, v1 } => vec![(0.5 * (u0 + u1), 0.5 * (v0 + v1))],
        FaceDomain::Disk { .. } => vec![(0.0, 0.0)],
        FaceDomain::Annulus { inner, outer } => vec![(0.5 * (inner + outer), 0.0)],
        FaceDomain::Polygon { points } => {
            let mut samples = region_samples(std::slice::from_ref(points));
            let triangles = crate::mass::triangulate_polygon(points)
                .ok_or(ShapeError::BadFaceDomain { face: face_id })?;
            samples.extend(deepest_triangle_centre(&triangles, &[points.as_slice()]));
            samples
        }
        // A trim that leaves a thin rim (the 2 mm frame round a cup's inner
        // opening) is a valid region that the triangulator does not chain;
        // the scanline finds a point on the widest span of the region instead.
        FaceDomain::Trimmed { loops } => region_samples(loops),
        FaceDomain::Complement { loops } => complement_sample(&face.surface, loops)
            .into_iter()
            .collect(),
        // A whole closed surface (a sphere or torus) offers several points so
        // one landing exactly on a tangency point, seam or pole of the shape
        // cannot fail a face whose material really is behind it everywhere else.
        FaceDomain::Whole => vec![(0.0, 0.0), (1.1, 0.3), (2.4, -0.5), (3.7, 0.6), (4.9, -0.4)],
    })
}

/// Extra golden-ratio scanline samples for a face, tried only when its
/// ordinary samples did not put the material behind it.
fn face_extra_samples(face: &Face) -> Vec<(f64, f64)> {
    match &face.domain {
        FaceDomain::Trimmed { loops } => region_golden_samples(loops),
        FaceDomain::Polygon { points } => region_golden_samples(std::slice::from_ref(points)),
        _ => Vec::new(),
    }
}

/// The deepest triangle centre of a trimmed face, kept as a separate fallback.
///
/// A tangent contact can make the widest horizontal bands sit right beside the
/// contact line, where probing either side lands in the vanishing wedge and
/// reads as empty. Offering the middle of the largest triangle catches that,
/// but it needs the region triangulated; only ask for it when the scanline
/// samples did not already accept the face.
fn face_fallback_sample(face: &Face) -> Option<(f64, f64)> {
    let FaceDomain::Trimmed { loops } = &face.domain else {
        return None;
    };
    let triangles = crate::region::triangulate_region(loops)?;
    let outlines: Vec<&[(f64, f64)]> = loops
        .iter()
        .map(|loop_points| loop_points.as_slice())
        .collect();
    deepest_triangle_centre(&triangles, &outlines)
}

/// Chart points a tiny distance to either side of each analytic boundary
/// edge of a trimmed face.
///
/// The middle of an edge lies on the true boundary; stepping along the
/// surface normal to the edge (in the surface tangent plane) puts one point
/// on each side of it. The solid's own material test then accepts the side
/// that holds the face's region. Only asked when the domain's polygon samples
/// failed, so ordinary faces pay nothing.
fn face_boundary_samples(shape: &Shape, face: &Face) -> Vec<(f64, f64)> {
    let mut samples = Vec::new();
    for wire in &face.wires {
        let WireKind::Edges(edges) = &wire.kind else {
            continue;
        };
        for oriented in edges {
            let edge = shape.edge(oriented.edge);
            let middle = 0.5 * (edge.first + edge.last);
            let Ok((point, derivative)) = edge.curve.d1(middle) else {
                continue;
            };
            let Some(tangent) = derivative.normalized() else {
                continue;
            };
            let Ok(projection) = face.surface.project_point(point) else {
                continue;
            };
            let Ok((_, du, dv)) = face.surface.d1(projection.u, projection.v) else {
                continue;
            };
            let Some(normal) = du.cross(dv).normalized() else {
                continue;
            };
            let left = normal.cross(tangent);
            let scale = 1.0 + point.norm();
            let delta = 1e-12 * scale;
            for side in [1.0_f64, -1.0] {
                let query = point + left * (side * delta);
                let Ok(projected) = face.surface.project_point(query) else {
                    continue;
                };
                // The sample must belong to the region the face claims: a
                // wire can no longer bound the domain once a validator test or
                // a caller has replaced it, and a point off that domain says
                // nothing about whether this face is on the boundary.
                let periodic_u = matches!(
                    face.surface,
                    FaceSurface::Cylinder(_)
                        | FaceSurface::Cone(_)
                        | FaceSurface::Sphere(_)
                        | FaceSurface::Torus(_)
                );
                let periodic_v = matches!(face.surface, FaceSurface::Torus(_));
                if projected.distance.is_finite()
                    && projected.distance <= 1e-9 * scale
                    && crate::classify::domain_contains_near(
                        &face.domain,
                        projected.u,
                        projected.v,
                        periodic_u,
                        periodic_v,
                    )
                {
                    samples.push((projected.u, projected.v));
                }
            }
        }
    }
    samples
}

/// The sortable integer with the same order as `f64::total_cmp`.
fn total_order_key(value: f64) -> u64 {
    let bits = value.to_bits();
    if bits & (1_u64 << 63) != 0 {
        !bits
    } else {
        bits ^ (1_u64 << 63)
    }
}

/// The float whose [`total_order_key`] is `key`.
fn from_total_order_key(key: u64) -> f64 {
    let bits = if key & (1_u64 << 63) != 0 {
        key ^ (1_u64 << 63)
    } else {
        !key
    };
    f64::from_bits(bits)
}

/// A few points strictly inside a region bounded by loops.
///
/// The loops are polygons in the surface's chart. A horizontal line crosses
/// them an even number of times where it enters and leaves the region, so the
/// middle of a span between a crossing pair is inside the region and far from
/// every boundary on that line. The rows are taken a few ways through each band
/// of vertex heights, so no row runs along a vertex, and the widest spans come
/// first. More than one point is offered because a single point can lie exactly
/// on a seam plane of an earlier boolean, where the comparison that decides an
/// operand's own membership says nothing.
fn region_samples(loops: &[Vec<(f64, f64)>]) -> Vec<(f64, f64)> {
    region_samples_with(loops, &[0.5, 0.25, 0.75])
}

/// Additional scanline points with golden-ratio cuts of each span.
///
/// The ordinary cuts can all land exactly on the tangent vertices of a
/// highly symmetric boundary (a rim ringed by 200 tangent holes), where the
/// probe sees the point as empty. These points are only tried when the
/// ordinary samples did not place the material behind the face, so every
/// shape that the ordinary samples settle keeps its exact probe order and
/// result.
fn region_golden_samples(loops: &[Vec<(f64, f64)>]) -> Vec<(f64, f64)> {
    region_samples_with(loops, &[0.381_966_011_250_105_1, 0.618_033_988_749_894_9])
}

fn region_samples_with(loops: &[Vec<(f64, f64)>], fractions: &[f64]) -> Vec<(f64, f64)> {
    // Flatten the loops once, keeping each loop's range in the flat vertex
    // list, so the vertices can be visited in height order and addressed by
    // one index.
    let mut flattened: Vec<(f64, f64)> = Vec::new();
    let mut loop_ranges: Vec<(usize, usize)> = Vec::new();
    for points in loops {
        let start = flattened.len();
        flattened.extend_from_slice(points);
        let count = flattened.len() - start;
        if count > 0 {
            loop_ranges.push((start, count));
        }
    }
    if flattened.len() < 3 {
        return Vec::new();
    }
    // Sort every finite vertex height once, carrying the vertex index. The
    // sorted order both builds the deduplicated height list and gives every
    // vertex its band range in a single pass; previously each vertex did two
    // binary searches over the full height list, which on a plate with two
    // hundred sampled holes was a large share of validation time.
    let mut order: Vec<(u64, u32)> = Vec::with_capacity(flattened.len());
    let mut bounds: Vec<(u32, u32)> = vec![(u32::MAX, u32::MAX); flattened.len()];
    for (index, &(_, y)) in flattened.iter().enumerate() {
        if y.is_finite() {
            order.push((total_order_key(y), index as u32));
        }
    }
    order.sort_unstable_by_key(|entry| entry.0);
    let mut heights: Vec<f64> = Vec::with_capacity(order.len());
    let mut group = 0_usize;
    let mut representative = 0.0_f64;
    for &(key, index) in &order {
        let y = from_total_order_key(key);
        if heights.is_empty() || (y - representative).abs() > 1e-12 {
            heights.push(y);
            representative = y;
            group = heights.len() - 1;
        }
        // The lower bound is the group's index either way; the upper bound
        // also counts an exactly equal representative, matching the two
        // `partition_point` answers of the direct search.
        let exact = y == representative;
        let end = if exact { group } else { group + 1 };
        bounds[index as usize] = (group as u32, end as u32);
    }
    if heights.len() < 2 {
        return Vec::new();
    }
    // Flatten the loop edges once. Each row only tests the edges whose height
    // range covers the band the row lies in: with hundreds of sampled vertices
    // per loop and hundreds of distinct heights, rescanning every edge for
    // every row was the bulk of validation time on round parts.
    let bands = heights.len() - 1;
    for bound in &mut bounds {
        if bound.0 != u32::MAX && bound.1 > bands as u32 {
            bound.1 = bands as u32;
        }
    }
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    let mut segments: Vec<(f64, f64, f64, f64)> = Vec::new();
    for &(start, count) in &loop_ranges {
        for k in 0..count {
            let a = flattened[start + k];
            let b = flattened[start + (k + 1) % count];
            let (ba, bb) = (bounds[start + k], bounds[start + (k + 1) % count]);
            let range = if ba.0 == u32::MAX || bb.0 == u32::MAX {
                (0_u32, bands as u32)
            } else if a.1.min(b.1) >= a.1.max(b.1) {
                (0, 0)
            } else if a.1 < b.1 {
                (ba.0, bb.1)
            } else {
                (bb.0, ba.1)
            };
            ranges.push(range);
            segments.push((a.0, a.1, b.0, b.1));
        }
    }
    let band_count = bands;
    // Every edge is active over a contiguous run of bands. The active set is
    // swept band by band with start and end events, so each band only tests
    // the edges crossing it; materialising every (band, edge) pair of the run
    // in flat CSR arrays cost tens of millions of entries on a plate with
    // hundreds of sampled holes and made the setup dominate validation.
    let mut add_starts = vec![0_u32; band_count + 1];
    let mut remove_starts = vec![0_u32; band_count + 1];
    for &(start, end) in &ranges {
        let (start, end) = (start as usize, end as usize);
        if start < end {
            add_starts[start] += 1;
            if end < band_count {
                remove_starts[end] += 1;
            }
        }
    }
    let mut add_total = 0_u32;
    let mut remove_total = 0_u32;
    for band in 0..band_count {
        let add_count = add_starts[band];
        add_starts[band] = add_total;
        add_total += add_count;
        let remove_count = remove_starts[band];
        remove_starts[band] = remove_total;
        remove_total += remove_count;
    }
    add_starts[band_count] = add_total;
    remove_starts[band_count] = remove_total;
    let mut add_cursor = add_starts.clone();
    let mut remove_cursor = remove_starts.clone();
    let mut add_members = vec![0_u32; add_total as usize];
    let mut remove_members = vec![0_u32; remove_total as usize];
    for (index, &(start, end)) in ranges.iter().enumerate() {
        let (start, end) = (start as usize, end as usize);
        if start < end {
            let slot = add_cursor[start] as usize;
            add_members[slot] = index as u32;
            add_cursor[start] += 1;
            if end < band_count {
                let slot = remove_cursor[end] as usize;
                remove_members[slot] = index as u32;
                remove_cursor[end] += 1;
            }
        }
    }
    // Only the best dozen samples are returned, ranked by width times depth.
    // On a plate or flange with two hundred sampled round holes the scanline
    // produces millions of candidates across tens of thousands of bands, and
    // collecting and sorting all of them was the bulk of validation time on
    // such parts. Keeping a small sorted top list (with its insertion order
    // kept stable for equal scores) gives the same first twelve points as
    // sorting everything. If duplicates at the cut-off ever leave fewer than
    // twelve distinct points, the capacity grows and the scan is repeated, so
    // the result is exactly the fully sorted one.
    let (min_x, max_x) = loops
        .iter()
        .flatten()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), point| {
            (low.min(point.0), high.max(point.0))
        });
    let width_bound = if min_x.is_finite() && max_x.is_finite() {
        (max_x - min_x) * (1.0 + 1e-9)
    } else {
        f64::INFINITY
    };
    let mut capacity = 64_usize;
    let mut crossings: Vec<f64> = Vec::new();
    let mut active: Vec<u32> = Vec::new();
    let mut active_slot: Vec<u32> = vec![u32::MAX; segments.len()];
    loop {
        let mut top: Vec<(f64, (f64, f64))> = Vec::with_capacity(capacity + 1);
        let mut truncated = false;
        active.clear();
        active_slot.fill(u32::MAX);
        for (band, pair) in heights.windows(2).enumerate() {
            let remove_first = remove_starts[band] as usize;
            let remove_last = remove_starts[band + 1] as usize;
            for &member in &remove_members[remove_first..remove_last] {
                let slot = active_slot[member as usize];
                let last = active[active.len() - 1];
                active.truncate(active.len() - 1);
                if slot as usize != active.len() {
                    active[slot as usize] = last;
                    active_slot[last as usize] = slot;
                }
                active_slot[member as usize] = u32::MAX;
            }
            let add_first = add_starts[band] as usize;
            let add_last = add_starts[band + 1] as usize;
            for &member in &add_members[add_first..add_last] {
                active_slot[member as usize] = active.len() as u32;
                active.push(member);
            }
            let (low, high) = (pair[0], pair[1]);
            if high <= low {
                continue;
            }
            let depth = high - low;
            // The band cannot contribute a sample wider than the whole region.
            // Skipping a band whose best possible score is below the cut-off
            // only happens on the first pass; the duplicate fallback rescans
            // every band so that a skipped point can still become one of the
            // returned few if the kept ones collapse.
            if capacity == 64 && top.len() == capacity && width_bound * depth < top[capacity - 1].0
            {
                truncated = true;
                continue;
            }
            for fraction in [0.5, 0.25, 0.75] {
                let row = low + depth * fraction;
                crossings.clear();
                for &member in &active {
                    let (ax, ay, bx, by) = segments[member as usize];
                    if (ay > row) != (by > row) {
                        let t = (row - ay) / (by - ay);
                        crossings.push(ax + t * (bx - ax));
                    }
                }
                if crossings.len() < 2 {
                    continue;
                }
                crossings.sort_unstable_by(|a, b| a.total_cmp(b));
                for span in crossings.chunks_exact(2) {
                    let width = span[1] - span[0];
                    if width.is_finite() && width > 0.0 {
                        // The middle first, then the middle of each half: the
                        // middle can sit exactly on a seam plane of an earlier
                        // boolean that crosses the face, the halves do not.
                        //
                        // Rank a sample by the clearance of its cell in both
                        // chart directions, not by its width alone. A chart can
                        // be wide only because the region is a sliver there: the
                        // cone face of a pocket runs right up to the plane it was
                        // cut from, and the first sampled row sits a few
                        // nanometres off that rim. Probing a nanometre either
                        // side of a face's own boundary lands outside the solid
                        // twice, which reads as a face that is not on its
                        // boundary. The band's height is the clearance across
                        // the row, so the product keeps such rows out of the few
                        // samples that are tried.
                        let score = width * depth;
                        for &part in fractions {
                            let point = (span[0] + width * part, row);
                            if top.len() < capacity || score > top[capacity - 1].0 {
                                let position = top.partition_point(|entry| entry.0 >= score);
                                top.insert(position, (score, point));
                                if top.len() > capacity {
                                    top.pop();
                                }
                            } else {
                                // A same-score entry after the cut is later in
                                // the stable order; it can only matter if the
                                // kept entries collapse into duplicates.
                                truncated = true;
                            }
                        }
                    }
                }
            }
        }
        let mut samples: Vec<(f64, f64)> = Vec::new();
        for &(_, point) in &top {
            if samples.len() >= 12 {
                break;
            }
            if samples.iter().any(|&known| {
                (known.0 - point.0).abs() <= 1e-12 && (known.1 - point.1).abs() <= 1e-12
            }) {
                continue;
            }
            samples.push(point);
        }
        if samples.len() >= 12 || !truncated {
            break samples;
        }
        capacity = capacity.saturating_mul(8);
    }
}

/// The centre of the triangle whose centroid lies farthest from every loop
/// edge: a point deep inside the region even when the triangulation is a fan
/// of thin triangles from one corner, whose largest triangle can hug a
/// boundary.
fn deepest_triangle_centre(
    triangles: &[[(f64, f64); 3]],
    loops: &[&[(f64, f64)]],
) -> Option<(f64, f64)> {
    let segment_distance = |point: (f64, f64), a: (f64, f64), b: (f64, f64)| -> f64 {
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let length2 = dx * dx + dy * dy;
        if length2 <= 0.0 || !length2.is_finite() {
            return (point.0 - a.0).hypot(point.1 - a.1);
        }
        let t = (((point.0 - a.0) * dx + (point.1 - a.1) * dy) / length2).clamp(0.0, 1.0);
        (point.0 - (a.0 + t * dx)).hypot(point.1 - (a.1 + t * dy))
    };
    // Every loop edge is one segment. A face with dozens of holes has
    // thousands of edges and thousands of triangles: computing the distance
    // from every triangle centre to every edge was the bulk of validation
    // time. A bounding-box tree answers each nearest-edge query with the same
    // arithmetic on the same candidates, skipping only boxes that are farther
    // than the best distance already found.
    struct Segment {
        a: (f64, f64),
        b: (f64, f64),
        min_x: f64,
        max_x: f64,
        min_y: f64,
        max_y: f64,
    }
    // A selectable entry carries its split keys and segment index together, so
    // median selection partitions contiguous 24-byte records instead of
    // chasing a random segment in the 40-byte segment array for every compare.
    struct Entry {
        mid_x: u64,
        mid_y: u64,
        id: u32,
    }
    struct Node {
        min_x: f64,
        max_x: f64,
        min_y: f64,
        max_y: f64,
        start: usize,
        end: usize,
        left: u32,
        right: u32,
    }
    let mut segments: Vec<Segment> = Vec::new();
    for points in loops {
        let count = points.len();
        if count < 2 {
            continue;
        }
        for k in 0..count {
            let a = points[k];
            let b = points[(k + 1) % count];
            let min_x = a.0.min(b.0);
            let max_x = a.0.max(b.0);
            let min_y = a.1.min(b.1);
            let max_y = a.1.max(b.1);
            segments.push(Segment {
                a,
                b,
                min_x,
                max_x,
                min_y,
                max_y,
            });
        }
    }
    if segments.is_empty() {
        return None;
    }
    let mut order: Vec<Entry> = segments
        .iter()
        .enumerate()
        .map(|(id, segment)| Entry {
            mid_x: total_order_key(0.5 * (segment.min_x + segment.max_x)),
            mid_y: total_order_key(0.5 * (segment.min_y + segment.max_y)),
            id: id as u32,
        })
        .collect();
    let mut nodes: Vec<Node> = Vec::new();
    fn build_node(
        segments: &[Segment],
        order: &mut [Entry],
        offset: usize,
        nodes: &mut Vec<Node>,
    ) -> u32 {
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for entry in order.iter() {
            let segment = &segments[entry.id as usize];
            min_x = min_x.min(segment.min_x);
            max_x = max_x.max(segment.max_x);
            min_y = min_y.min(segment.min_y);
            max_y = max_y.max(segment.max_y);
        }
        let index = nodes.len() as u32;
        nodes.push(Node {
            min_x,
            max_x,
            min_y,
            max_y,
            start: offset,
            end: offset + order.len(),
            left: u32::MAX,
            right: u32::MAX,
        });
        if order.len() <= 8 {
            return index;
        }
        let split_x = (max_x - min_x) >= (max_y - min_y);
        let middle = order.len() / 2;
        // The two halves do not need to be sorted: only the split into two
        // groups matters for the bounding boxes below. Partitioning around
        // the box centre is linear with a cheap key compare; when that cut
        // is very unbalanced, fall back to the index median so the tree depth
        // stays logarithmic. Pruning only skips boxes that cannot beat the
        // best distance, so the query result is independent of the grouping.
        let split_key = total_order_key(if split_x {
            0.5 * (min_x + max_x)
        } else {
            0.5 * (min_y + max_y)
        });
        let key = |entry: &Entry| -> u64 { if split_x { entry.mid_x } else { entry.mid_y } };
        let mut low = 0usize;
        let mut high = order.len();
        while low < high {
            if key(&order[low]) < split_key {
                low += 1;
            } else {
                high -= 1;
                order.swap(low, high);
            }
        }
        let cut = if low >= order.len() / 4 && low <= 3 * order.len() / 4 {
            low
        } else {
            middle
        };
        let (left_slice, right_slice) = order.split_at_mut(cut);
        let left = build_node(segments, left_slice, offset, nodes);
        let right = build_node(segments, right_slice, offset + cut, nodes);
        nodes[index as usize].left = left;
        nodes[index as usize].right = right;
        index
    }
    build_node(&segments, &mut order, 0, &mut nodes);

    let lower_bound = |node: &Node, point: (f64, f64)| -> f64 {
        let dx = if point.0 < node.min_x {
            node.min_x - point.0
        } else if point.0 > node.max_x {
            point.0 - node.max_x
        } else {
            0.0
        };
        let dy = if point.1 < node.min_y {
            node.min_y - point.1
        } else if point.1 > node.max_y {
            point.1 - node.max_y
        } else {
            0.0
        };
        if dx == 0.0 && dy == 0.0 {
            0.0
        } else {
            dx.hypot(dy)
        }
    };
    let nearest = |point: (f64, f64)| -> f64 {
        let mut best = f64::INFINITY;
        let mut stack: Vec<u32> = Vec::with_capacity(64);
        stack.push(0);
        while let Some(node_index) = stack.pop() {
            let node = &nodes[node_index as usize];
            if node.left == u32::MAX {
                for slot in node.start..node.end {
                    let segment = &segments[order[slot].id as usize];
                    let distance = segment_distance(point, segment.a, segment.b);
                    if distance < best {
                        best = distance;
                        if best <= 0.0 {
                            return 0.0;
                        }
                    }
                }
                continue;
            }
            let left = &nodes[node.left as usize];
            let right = &nodes[node.right as usize];
            let left_bound = lower_bound(left, point);
            let right_bound = lower_bound(right, point);
            let limit = best * (1.0 + 1e-9) + 1e-300;
            let visit_left = left_bound <= limit;
            let visit_right = right_bound <= limit;
            if visit_left && visit_right {
                if left_bound < right_bound {
                    stack.push(node.right);
                    stack.push(node.left);
                } else {
                    stack.push(node.left);
                    stack.push(node.right);
                }
            } else if visit_left {
                stack.push(node.left);
            } else if visit_right {
                stack.push(node.right);
            }
        }
        best
    };
    let mut best: Option<(f64, (f64, f64))> = None;
    for triangle in triangles {
        let centre = (
            (triangle[0].0 + triangle[1].0 + triangle[2].0) / 3.0,
            (triangle[0].1 + triangle[1].1 + triangle[2].1) / 3.0,
        );
        if !centre.0.is_finite() || !centre.1.is_finite() {
            continue;
        }
        let clearance = nearest(centre);
        if !clearance.is_finite() {
            continue;
        }
        if best.is_none_or(|(known, _)| clearance > known) {
            best = Some((clearance, centre));
        }
    }
    best.map(|(_, centre)| centre)
}

/// A point of a closed surface that none of the removed loops covers.
///
/// The candidates are places a chart of a sphere or torus always has, away
/// from the poles and the seam where the normal can vanish; a loop that covers
/// every one of them is left unprobed rather than refused, because the loops
/// are only known in the chart and a real face can cover a large part of the
/// surface.
fn complement_sample(surface: &FaceSurface, loops: &[Vec<(f64, f64)>]) -> Option<(f64, f64)> {
    let quarter = std::f64::consts::FRAC_PI_2;
    let half = std::f64::consts::PI;
    let tau = std::f64::consts::TAU;
    let (candidates, periodic_u, periodic_v): (Vec<(f64, f64)>, bool, bool) = match surface {
        FaceSurface::Sphere(_) => {
            let mut grid = Vec::with_capacity(16);
            for u in [0.0, quarter, half, 3.0 * quarter] {
                for v in [0.6, -0.6, 1.3, -1.3] {
                    grid.push((u, v));
                }
            }
            (grid, true, false)
        }
        FaceSurface::Torus(_) => {
            let mut grid = Vec::with_capacity(20);
            for u in [0.0, quarter, half, 3.0 * quarter] {
                for v in [0.0, quarter, -quarter, half, -half] {
                    grid.push((u, v));
                }
            }
            (grid, true, true)
        }
        _ => (
            vec![
                (0.0, 0.0),
                (half, 0.0),
                (quarter, 0.0),
                (3.0 * quarter, 0.0),
            ],
            false,
            false,
        ),
    };
    candidates.into_iter().find(|&(u, v)| {
        // Loops on a closed surface may have been written in a chart turn
        // shifted by whole periods from the canonical one (a torus ribbon cut
        // at one turn, or a loop crossing the branch cut). Check the point in
        // the loop's own turn so a candidate that really lies inside the loop
        // modulo the period is not mistaken for the complement.
        let inside = |loop_points: &Vec<(f64, f64)>| -> bool {
            let mut u0 = f64::INFINITY;
            let mut u1 = f64::NEG_INFINITY;
            let mut v0 = f64::INFINITY;
            let mut v1 = f64::NEG_INFINITY;
            for &(lu, lv) in loop_points {
                u0 = u0.min(lu);
                u1 = u1.max(lu);
                v0 = v0.min(lv);
                v1 = v1.max(lv);
            }
            let center_u = 0.5 * (u0 + u1);
            let center_v = 0.5 * (v0 + v1);
            let base_u = if periodic_u {
                u + tau * ((center_u - u) / tau).round()
            } else {
                u
            };
            let base_v = if periodic_v {
                v + tau * ((center_v - v) / tau).round()
            } else {
                v
            };
            let shifts_u: &[f64] = if periodic_u {
                &[-tau, 0.0, tau]
            } else {
                &[0.0]
            };
            let shifts_v: &[f64] = if periodic_v {
                &[-tau, 0.0, tau]
            } else {
                &[0.0]
            };
            shifts_u.iter().any(|&du| {
                shifts_v.iter().any(|&dv| {
                    let point = [(base_u + du, base_v + dv)];
                    crate::csg::loop_inside(&point, loop_points)
                })
            })
        };
        !loops.iter().any(inside)
    })
}
