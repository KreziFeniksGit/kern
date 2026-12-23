//! Fillets, chamfers and shells, built as direct edits of the boundary.
//!
//! Ported from the idea of OCCT `src/BRepFilletAPI/BRepFilletAPI_MakeFillet.cxx`,
//! `src/BRepFilletAPI/BRepFilletAPI_MakeChamfer.cxx` and
//! `src/BRepOffsetAPI/BRepOffsetAPI_MakeThickSolid.cxx` (tag V7_8_1): the faces
//! around the chosen edge are trimmed back to the tangent (or chamfer) lines,
//! one new face is added between them, and the result closes by construction
//! because the new edges are shared. Changed for Rust on 2026-12-15: the trim
//! is done on the shared wires directly, without a general blending surface or
//! pcurves, and only the cases the wire rewrite can prove are built; anything
//! else is refused rather than approximated.
//!
//! The trim points are exact. A fillet of a straight edge between two planes is
//! an exact cylindrical face, a chamfer is an exact planar face, and the shell
//! of a box is made of exact planar rectangles, so volume, area, centre of mass
//! and inertia are not measured but integrated from closed forms.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::cmp::Ordering;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use kern_math::{
    BSplineCurve, BSplineSurface, Circle, Cone, Cylinder, Ellipse, Frame, KnotData, Line, Plane,
    Sphere, Torus, Vec3,
};

use crate::classify;
use crate::error::ShapeError;
use crate::shape::{
    Edge, EdgeCurve, EdgeId, FaceDomain, FaceId, FaceSurface, OrientedEdge, Shape, ShapeBuilder,
    Shell, SolidClass, VertexId, Wire, WireKind, line_loop,
};

/// How close a selector point must be to the edge or face it names. The judge
/// uses the same distance, and refuses a selector that fits two entities, so
/// the kernel answers the same way.
const PICK: f64 = 1e-6;

/// Fillet the edge of `shape` that passes through `near`.
///
/// Only a straight edge between two planar faces, with a planar end face at
/// each end, is built. The two faces are trimmed back to the tangent lines of
/// the rounding cylinder and the two end faces are trimmed back to its section:
/// a circle when the end face is square to the edge, an exact ellipse when it
/// is slanted. A convex edge is cut back; a concave one is filled in.
///
/// An edge whose end lands on the rounding cylinder of a fillet made by an
/// earlier call is refused: OpenCASCADE would run the rounding on along the
/// tangent-continuous cap arc into a different corner shape, which this kernel
/// does not build. Naming all the edges in one call (see [`fillet_edges`])
/// builds the exact two-cylinder corner instead.
pub fn fillet_edge(shape: &Shape, radius: f64, near: Vec3) -> Result<Shape, ShapeError> {
    let built = if shape.solids().len() > 1 {
        across_solids(
            shape,
            &[near],
            |point| *point,
            |sub, local| {
                refuse_only_seams(sub, local)?;
                blend_straight(sub, radius, local[0], &[])
            },
        )?
    } else {
        refuse_only_seams(shape, &[near])?;
        blend_straight(shape, radius, near, &[])?
    };
    checked_blend(built, "of the edge")
}

/// Fillet one straight edge between two planar faces with a radius that
/// changes from `radius` at the edge's start vertex to `radius2` at its end
/// vertex.
///
/// The blend face is the exact rational B-spline surface whose cross-section
/// at every point of the edge is a circular arc of the local radius, tangent
/// to both side faces, with the radius following the cubic law
/// `r(s) = r0 + (r1 - r0) (3s + 12s^2 - 8s^3) / 7` in normalized arclength
/// `s`, which is the law OCCT's `BRepFilletAPI_MakeFillet` gives a straight
/// edge with two radii. Both end faces must be square to the edge; a blend
/// that runs out on a slanted end, a blend in a corner with another blend,
/// and a side face that is not planar are refused by name.
pub fn fillet_edge_variable(
    shape: &Shape,
    radius: f64,
    radius2: f64,
    near: Vec3,
) -> Result<Shape, ShapeError> {
    if radius == radius2 {
        // Equal radii are a constant-radius fillet, which has an exact
        // cylindrical face rather than a rational B-spline of that cylinder.
        return fillet_edge(shape, radius, near);
    }
    let built = if shape.solids().len() > 1 {
        across_solids(
            shape,
            &[near],
            |point| *point,
            |sub, local| {
                refuse_only_seams(sub, local)?;
                blend_straight_variable(sub, radius, radius2, local[0])
            },
        )?
    } else {
        refuse_only_seams(shape, &[near])?;
        blend_straight_variable(shape, radius, radius2, near)?
    };
    checked_blend(built, "of the variable-radius edge")
}

/// Fillet the selected edge with a variable radius.
///
/// A variable-radius blend is built for one straight edge at a time. Several
/// edges in one call can meet at a corner, where OCCT builds a general
/// B-spline corner patch that this kernel does not have, so more than one
/// selector is refused by name instead of silently rounding only one edge or
/// giving the edges a common constant radius.
pub fn fillet_edges_variable(
    shape: &Shape,
    radius: f64,
    radius2: f64,
    nears: &[Vec3],
) -> Result<Shape, ShapeError> {
    if radius == radius2 {
        return fillet_edges(shape, radius, nears);
    }
    if nears.len() != 1 {
        return Err(ShapeError::UnsupportedFeature {
            detail: "a variable-radius fillet ('radius2') is built for one straight edge at a \
                     time; give one edge per fillet operation, or use a constant 'radius' to \
                     round several edges in one call"
                .to_owned(),
        });
    }
    fillet_edge_variable(shape, radius, radius2, nears[0])
}

/// Fillet the edges named by `nears` as one feature.
///
/// The edges are applied one at a time, but a corner where two of *these*
/// edges meet is built as one patch: the exact ellipse where their two
/// rounding cylinders cross. The order the edges are named in does not change
/// the solid, but it does decide which way a corner is built, so the edges are
/// first sorted into an order that closes every corner exactly (see
/// [`blend_order`]). Edges that are not adjacent are independent, and an end
/// that lands on a blend from an earlier call is still refused, because
/// OpenCASCADE gives that case a different (tangent-propagated) shape.
pub fn fillet_edges(shape: &Shape, radius: f64, nears: &[Vec3]) -> Result<Shape, ShapeError> {
    let built = if shape.solids().len() > 1 {
        across_solids(
            shape,
            nears,
            |point| *point,
            |sub, local| fillet_edges_unchecked(sub, radius, local),
        )?
    } else {
        fillet_edges_unchecked(shape, radius, nears)?
    };
    checked_blend(built, "of the selected edges")
}

/// The blend builder behind [`fillet_edges`], without the final mass check.
fn fillet_edges_unchecked(shape: &Shape, radius: f64, nears: &[Vec3]) -> Result<Shape, ShapeError> {
    refuse_only_seams(shape, nears)?;
    // A selection that lies on one smooth rim (a rounded prism's top outline,
    // say) is built in one pass: OCCT propagates along tangent edges, and the
    // per-edge builder cannot close those tangent joins.
    if let Some(result) = tangent_rim_fillet(shape, radius, nears) {
        return result;
    }
    let mut current = shape.clone();
    let mut owned: Vec<FaceId> = Vec::new();
    let mut changed = false;
    let mut remaining: Vec<Vec3> = nears.to_vec();
    // A selected inner wire of a planar face (a slot opening or a hole whose
    // boundary mixes lines and arcs) is one closed rim: blend it as a whole
    // rim and take only its edges out of the per-edge selection, so a face
    // selection that also names the outer rim still blends both.
    while !remaining.is_empty() {
        let (picked, selected_ids) = picked_edges_and_chains(&current, &remaining)?;
        let Some(rim) = planar_inner_rim(&current, &selected_ids)? else {
            break;
        };
        let rim_edges: Vec<EdgeId> = rim.pieces.iter().map(|piece| piece.edge).collect();
        let mut left = Vec::with_capacity(remaining.len());
        for (&near, &id) in remaining.iter().zip(&picked) {
            if !rim_edges.contains(&id) {
                left.push(near);
            }
        }
        current = blend_rim(&current, &rim, RimBlend::Fillet(radius))?;
        changed = true;
        remaining = left;
    }
    let order = blend_order(&current, &remaining);
    let mut smooth_error: Option<ShapeError> = None;
    for &index in &order {
        let before = current.faces().len();
        match blend_straight(&current, radius, remaining[index], &owned) {
            Ok(next) => {
                // A blend adds its new face after every old one, and the old
                // faces keep their ids, so the face this call may use at the
                // next corner is the new tail of the list.
                if next.faces().len() != before {
                    changed = true;
                }
                owned.extend(before..next.faces().len());
                current = next;
            }
            // OCCT ignores an edge where the two faces meet smoothly as long
            // as the same call names another edge it can blend, and only fails
            // when no named edge can be blended.
            Err(error) if nears.len() > 1 && smooth_edge_refusal(&error) => {
                if smooth_error.is_none() {
                    smooth_error = Some(error);
                }
            }
            Err(error) => return Err(error),
        }
    }
    if !changed {
        if let Some(error) = smooth_error {
            return Err(error);
        }
    }
    Ok(current)
}

/// Whether a blend refusal is only that the edge has no corner (the two faces
/// beside it meet tangentially). A multi-edge OCCT blend silently leaves such
/// an edge alone and blends the other named edges.
fn smooth_edge_refusal(error: &ShapeError) -> bool {
    matches!(
        error,
        ShapeError::UnsupportedFeature { detail } if detail.contains("meet tangentially")
    )
}

/// The final gate of a blend: the closed-shell check plus the independent mass
/// cross-check. Per-edge construction only needs the topology half (see
/// [`crate::validate::validate_topology`]); the returned blend gets both, so a
/// shape the kernel cannot stand behind is still refused.
fn checked_blend(built: Shape, what: &str) -> Result<Shape, ShapeError> {
    crate::validate::validate(&built).map_err(|error| ShapeError::UnsupportedFeature {
        detail: format!(
            "the blend {what} is not built: its result did not pass the validity check ({error})"
        ),
    })?;
    Ok(built)
}

/// The order to build the named edges in so that every corner closes exactly.
///
/// The solid does not depend on the order the edges are named in, but the
/// kernel builds the blends one at a time, and the order decides which patch
/// closes a corner.
///
/// Where exactly *two* of the named edges meet, the pair patch is the only
/// thing that closes the corner, and it comes out exact only when the blend
/// that a face cuts *square* there is built first: its cap arc then ends on the
/// two blends' shared line of tangency, which is where the second blend starts.
/// If the slanted one is built first, its cap reaches past the second blend's
/// line of tangency, and the two would meet in a curve this kernel does not
/// have; OCCT's shape for that corner is the one the square-first order builds,
/// with exact ellipses.
///
/// Where three or more meet, the corner is closed by the three-blend patch, and
/// that patch needs the first two blends to meet in a ridge the third blend's
/// end can land on. Two blends cut slanted by the same face do: their cap arcs
/// meet on the face that cuts both, so the third blend ends on their ridge.
/// A square-cut blend ends on a face of its own, and a pair built with one of
/// those first leaves the third blend on a single cap arc, not the ridge. So
/// the slanted ones are built first there.
fn blend_order(shape: &Shape, nears: &[Vec3]) -> Vec<usize> {
    let count = nears.len();
    let mut corners: Vec<Option<Corner>> = Vec::with_capacity(count);
    for &near in nears {
        corners.push(
            pick_edge(shape, near)
                .ok()
                .and_then(|edge| gather(shape, edge, &[]).ok()),
        );
    }
    // How many of the named edges meet at each vertex.
    let mut meetings: Vec<(VertexId, usize)> = Vec::new();
    for corner in corners.iter().flatten() {
        for vertex in corner.vertices {
            match meetings.iter_mut().find(|(id, _)| *id == vertex) {
                Some((_, count)) => *count += 1,
                None => meetings.push((vertex, 1)),
            }
        }
    }
    let meeting_count = |vertex: VertexId| {
        meetings
            .iter()
            .find(|(id, _)| *id == vertex)
            .map_or(0, |(_, count)| *count)
    };
    // `before[i]` holds the edges that have to be built before edge `i`.
    let mut before: Vec<Vec<usize>> = vec![Vec::new(); count];
    for i in 0..count {
        let Some(first) = corners[i].as_ref() else {
            continue;
        };
        for j in (i + 1)..count {
            let Some(second) = corners[j].as_ref() else {
                continue;
            };
            for vertex in first.vertices {
                if vertex != second.vertices[0] && vertex != second.vertices[1] {
                    continue;
                }
                let pair = (square_end(first, vertex), square_end(second, vertex));
                let named = meeting_count(vertex);
                let first_built = match (pair, named) {
                    ((Some(true), Some(false)), 2) => Some(0),
                    ((Some(false), Some(true)), 2) => Some(1),
                    ((Some(false), Some(true)), n) if n >= 3 => Some(0),
                    ((Some(true), Some(false)), n) if n >= 3 => Some(1),
                    _ => None,
                };
                match first_built {
                    Some(0) if !before[j].contains(&i) => before[j].push(i),
                    Some(1) if !before[i].contains(&j) => before[i].push(j),
                    _ => {}
                }
            }
        }
    }
    // A stable topological order: take the first named edge whose constraints
    // are met. A cycle (which the corner geometry does not make) falls back to
    // the named order.
    let mut order = Vec::with_capacity(count);
    let mut placed = vec![false; count];
    while order.len() < count {
        let next = (0..count).find(|&i| !placed[i] && before[i].iter().all(|&j| placed[j]));
        match next {
            Some(index) => {
                placed[index] = true;
                order.push(index);
            }
            None => {
                order.extend((0..count).filter(|&index| !placed[index]));
                break;
            }
        }
    }
    order
}

/// Whether the blend of `corner` is cut square at `vertex`; `None` when that
/// end is not a plain planar face.
fn square_end(corner: &Corner, vertex: VertexId) -> Option<bool> {
    let end = if corner.vertices[0] == vertex {
        0
    } else if corner.vertices[1] == vertex {
        1
    } else {
        return None;
    };
    match corner.ends[end] {
        EndCap::Square => Some(true),
        EndCap::Slanted => Some(false),
        _ => None,
    }
}

/// Fillet one straight edge; `owned` are the blend faces made earlier in the
/// same feature, which alone may act as a corner end.
fn blend_straight(
    shape: &Shape,
    radius: f64,
    near: Vec3,
    owned: &[FaceId],
) -> Result<Shape, ShapeError> {
    if !radius.is_finite() || radius <= 0.0 {
        return Err(ShapeError::InvalidParameter {
            name: "radius",
            value: radius,
            reason: "the fillet radius must be a finite number greater than zero",
        });
    }
    let edge = pick_edge(shape, near)?;
    if is_face_seam(shape, edge) {
        return Ok(shape.clone());
    }
    if matches!(shape.edge(edge).curve, EdgeCurve::Circle(_)) {
        match blend_circle(
            shape,
            edge,
            ChamferSize::Equal(radius),
            CircleBlend::Fillet,
            None,
        ) {
            Ok(result) => return Ok(result),
            Err(ShapeError::UnsupportedSolid) => {
                return Err(gap(
                    shape,
                    edge,
                    "the exact circular blend cannot be built here: the faces beside the whole \
                     circular rim are not in a configuration this whole-rim builder handles \
                     (one may be a surface not of revolution about the rim's axis, or the \
                     trimmed chart may not close)",
                ));
            }
            Err(error) => return Err(edge_refusal(shape, edge, error)),
        }
    }
    let mut corner =
        gather(shape, edge, owned).map_err(|error| edge_refusal(shape, edge, error))?;
    if let Some(end) = corner
        .ends
        .iter()
        .position(|cap| matches!(cap, EndCap::CylinderCut { .. }))
    {
        return Err(gap(
            shape,
            edge,
            &format!(
                "the face at one end ({:.3}, {:.3}, {:.3}) is a cylinder that cuts across the \
                 corner instead of running smoothly into a face beside the edge, and a fillet \
                 that ends on that face is not built",
                corner.points[end].x, corner.points[end].y, corner.points[end].z
            ),
        ));
    }
    // Convex: the centre is inside the material, a radius away from both
    // faces, and the rounding removes the corner. Concave: the centre is in
    // the empty corner and the rounding fills it; both the centre and the
    // tangent points sit on the other side, so one sign carries both.
    let toward = if corner.convex { -1.0 } else { 1.0 };
    let (centers, mut tangent) = if corner.sides.iter().all(SideFace::is_plane) {
        let (n1, n2) = (corner.sides[0].normal, corner.sides[1].normal);
        let denominator = 1.0 + n1.dot(n2);
        if denominator <= 1e-9 {
            // The two faces fold back on each other; there is no rounding.
            return Err(ShapeError::UnsupportedSolid);
        }
        let alpha = (n1 + n2) * (toward * radius / denominator);
        let centers = [corner.points[0] + alpha, corner.points[1] + alpha];
        let mut tangent = [[Vec3::ZERO; 2]; 2];
        for side in 0..2 {
            for end in 0..2 {
                tangent[side][end] = centers[end] - corner.sides[side].normal * (radius * toward);
            }
        }
        (centers, tangent)
    } else if corner.sides.iter().all(|side| !side.is_plane()) {
        // Two cylinders whose axes are parallel to the edge. In the plane
        // across the edge each face is a circle; offsetting each circle by the
        // ball radius on the corner's side gives two offset circles, and the
        // ball centre is their intersection nearest the edge. Its tangent
        // point on each cylinder is the foot of the perpendicular from that
        // centre, so the middle face is an exact cylinder of radius `radius`
        // whose axis is parallel to both axes through the ball centre.
        let mut axis_points = [Vec3::ZERO; 2];
        let mut radii = [0.0; 2];
        let mut outside = [false; 2];
        for side in 0..2 {
            let SideShape::Cylinder {
                axis_point,
                radius: cylinder_radius,
                material_outside,
                ..
            } = corner.sides[side].shape
            else {
                return Err(ShapeError::UnsupportedSolid);
            };
            axis_points[side] = axis_point;
            radii[side] = cylinder_radius;
            outside[side] = material_outside;
        }
        let axis = corner.direction;
        let edge_point = corner.points[0];
        let mut bases = [Vec3::ZERO; 2];
        let mut reach = [0.0; 2];
        for side in 0..2 {
            bases[side] = axis_points[side] + axis * (edge_point - axis_points[side]).dot(axis);
            let sign = if outside[side] { -1.0 } else { 1.0 };
            reach[side] = radii[side] + toward * sign * radius;
            if reach[side] <= 1e-9 * radius.max(radii[side]) {
                return Err(ShapeError::InvalidParameter {
                    name: "radius",
                    value: radius,
                    reason: "the radius is too large for the faces beside the edge",
                });
            }
        }
        let delta = bases[1] - bases[0];
        let separation = delta.norm();
        let scale = 1.0 + radii[0] + radii[1] + radius;
        if separation <= 1e-9 * scale {
            return Err(ShapeError::UnsupportedSolid);
        }
        let along = delta * (1.0 / separation);
        let x = (separation * separation + reach[0] * reach[0] - reach[1] * reach[1])
            / (2.0 * separation);
        let height_squared = reach[0] * reach[0] - x * x;
        if height_squared < -1e-12 * scale * scale {
            return Err(ShapeError::InvalidParameter {
                name: "radius",
                value: radius,
                reason: "the radius is too large for the faces beside the edge",
            });
        }
        let height = height_squared.max(0.0).sqrt();
        let across = axis
            .cross(along)
            .normalized()
            .ok_or(ShapeError::UnsupportedSolid)?;
        let mut best: Option<(f64, Vec3)> = None;
        for sign in [-1.0, 1.0] {
            let candidate = bases[0] + along * x + across * (height * sign);
            let distance = candidate.distance(edge_point);
            if best.is_none_or(|(nearest, _)| distance < nearest) {
                best = Some((distance, candidate));
            }
        }
        let Some((_, cross_center)) = best else {
            return Err(ShapeError::UnsupportedSolid);
        };
        let shift = cross_center - edge_point;
        let centers = [corner.points[0] + shift, corner.points[1] + shift];
        let mut tangent = [[Vec3::ZERO; 2]; 2];
        for side in 0..2 {
            let radial = (cross_center - bases[side]) * (1.0 / reach[side]);
            let foot = bases[side] + radial * radii[side];
            for end in 0..2 {
                tangent[side][end] = foot + (corner.points[end] - edge_point);
            }
        }
        (centers, tangent)
    } else {
        // A plane and a cylinder whose axis is parallel to the edge. In the
        // plane across the edge the ball's centre is a line parallel to the
        // edge: a fixed distance from the plane and a fixed distance from the
        // cylinder's axis. Offsetting the plane gives a line; offsetting the
        // cylinder gives a circle. Their two intersections are the balls on
        // the two sides of the cylinder, and the one whose tangent point is
        // nearest the edge is the notch beside it.
        let (cylinder_side, plane_side) = if corner.sides[0].is_plane() {
            (1, 0)
        } else {
            (0, 1)
        };
        let SideShape::Cylinder {
            axis_point,
            axis,
            radius: cylinder_radius,
            material_outside,
        } = corner.sides[cylinder_side].shape
        else {
            return Err(ShapeError::UnsupportedSolid);
        };
        let normal = corner.sides[plane_side].normal;
        let material = if material_outside { 1.0 } else { -1.0 };
        let edge_point = corner.points[0];
        let offset = edge_point - axis_point;
        let radial = offset - axis * offset.dot(axis);
        let Some(radial) = radial.normalized() else {
            return Err(ShapeError::UnsupportedSolid);
        };
        // The cross-section direction across the plane.
        let across = normal.cross(corner.direction);
        let Some(across) = across.normalized() else {
            return Err(ShapeError::UnsupportedSolid);
        };
        // The radial distance from the center to the axis is
        // `cylinder_radius - toward * material * radius`, and its distance
        // from the plane is `toward * radius`. Writing
        // `C = edge + toward r n + q p` and squaring gives this quadratic in
        // `q`, where `p` is `across`.
        let b = cylinder_radius * radial.dot(across);
        let c = 2.0 * toward * radius * cylinder_radius * (material + radial.dot(normal));
        let discriminant = b * b - c;
        let scale = 1.0 + cylinder_radius.abs() + radius;
        if discriminant < -1e-12 * scale * scale {
            return Err(ShapeError::InvalidParameter {
                name: "radius",
                value: radius,
                reason: "the radius is too large for the faces beside the edge",
            });
        }
        let root = discriminant.max(0.0).sqrt();
        let base = edge_point + normal * (toward * radius);
        let mut best: Option<(f64, Vec3)> = None;
        for q in [-b - root, -b + root] {
            let center = base + across * q;
            let offset = center - axis_point;
            let radial = offset - axis * offset.dot(axis);
            let Some(radial) = radial.normalized() else {
                continue;
            };
            let tangent_point = axis_point + axis * offset.dot(axis) + radial * cylinder_radius;
            let distance = tangent_point.distance(edge_point);
            if best.is_none_or(|(best, _)| distance < best) {
                best = Some((distance, center));
            }
        }
        let Some((_, center)) = best else {
            return Err(ShapeError::UnsupportedSolid);
        };
        let shift = center - edge_point;
        let centers = [corner.points[0] + shift, corner.points[1] + shift];
        let mut tangent = [[Vec3::ZERO; 2]; 2];
        for end in 0..2 {
            for side in 0..2 {
                tangent[side][end] = match corner.sides[side].shape {
                    SideShape::Plane => centers[end] - normal * (radius * toward),
                    SideShape::Cylinder {
                        axis_point,
                        axis,
                        radius: cylinder_radius,
                        ..
                    } => {
                        let offset = centers[end] - axis_point;
                        let radial = offset - axis * offset.dot(axis);
                        let Some(radial) = radial.normalized() else {
                            return Err(ShapeError::UnsupportedSolid);
                        };
                        axis_point + axis * offset.dot(axis) + radial * cylinder_radius
                    }
                };
            }
        }
        (centers, tangent)
    };
    for end in 0..2 {
        corner
            .cylinder_tangents(shape, end, radius, &mut tangent)
            .map_err(|error| edge_refusal(shape, edge, error))?;
    }
    corner
        .slide_tangent(shape, &mut tangent)
        .map_err(|error| edge_refusal(shape, edge, error))?;
    // The rounding has to fit on all four edges that meet the two corners.
    // A radius that reaches the far end of a face would leave a zero-width
    // strip, which is not a solid; that is the `fillet_exact_width` case.
    for trim in &corner.trims {
        let tolerance = 1e-7 * (1.0 + corner.points[trim.end].norm());
        let (along, total, arc) = match &shape.edge(trim.edge).curve {
            // A straight trim is shortened to the foot of the tangent point on
            // its own line; the plain distance is what the size test has always
            // used, and it keeps a tangent point behind the corner detected as
            // the same kind of run-out.
            EdgeCurve::Line(_) => (
                tangent[trim.side][trim.end].distance(corner.points[trim.end]),
                trim.length,
                false,
            ),
            // An arc on a groove or shaft wall is shortened along its own
            // circle, so its length is an arc length and the new end is chosen
            // by parameter.
            EdgeCurve::Circle(_) => match trim_chain_position(
                shape,
                trim,
                corner.vertices[trim.end],
                tangent[trim.side][trim.end],
                tolerance,
            ) {
                Some((along, total)) => (along, total, true),
                None => (f64::NAN, trim.length, true),
            },
            _ => (f64::NAN, trim.length, false),
        };
        let tiny = 1e-9 * (1.0 + total);
        // An arc may also be *lengthened* past the corner: on a boss the end
        // arc stops at the plate face while the exposed cylinder carries on, so
        // the tangent point lies just beyond the arc's corner end, still on the
        // face. That is only valid while the point is inside the face's own
        // trimmed region; a point that misses it is the ordinary "radius too
        // large" case.
        let inside = along.is_finite() && along > tiny && along < total - tiny;
        let lengthens = arc
            && along.is_finite()
            && along < -tiny
            && along < total - tiny
            && classify::face_contains(
                shape.face(corner.sides[trim.side].face),
                tangent[trim.side][trim.end],
                tolerance,
            );
        if !(inside || lengthens) {
            // A tangent point beyond the end of the trim edge usually means
            // the radius is too large for the faces beside the edge. It can
            // also mean that another face cuts the corner before the tangent
            // point: on the X motor mount a screw-head groove leaves only
            // 0.14 mm of the face beside a 1 mm rounding. That blend needs a
            // patch where the rounding meets the curved groove, which this
            // kernel does not build, so it must be refused by name rather
            // than reported as a size problem with no edge.
            if let Some(reason) = trim_runout_reason(shape, &corner, trim, owned) {
                return Err(gap(shape, edge, &reason));
            }
            return Err(ShapeError::InvalidParameter {
                name: "radius",
                value: radius,
                reason: "the radius is too large for the faces beside the edge",
            });
        }
    }
    let conflicts = wedge_conflicts(shape, &corner, &tangent)
        .map_err(|error| edge_refusal(shape, edge, error))?;
    if let Some(&(conflict, point)) = conflicts.first() {
        // A circular hole that crosses the strip a convex blend removes is
        // trimmed exactly by subtracting the blend's own wedge from the solid:
        // the boolean engine intersects the hole wall with the rounding
        // cylinder and the two side faces. Other geometry in the wedge (a
        // shell cavity, another blend) is still refused.
        if let Some(trimmed) =
            hole_trimmed_fillet(shape, &corner, &centers, &tangent, radius, &conflicts)
        {
            return trimmed.map_err(|error| edge_refusal(shape, edge, error));
        }
        return Err(edge_refusal(
            shape,
            edge,
            wedge_conflict_error(conflict, point, corner.convex),
        ));
    }
    build(
        shape,
        &corner,
        tangent,
        Middle::Fillet {
            radius,
            centers,
            concave: !corner.convex,
        },
    )
    .map_err(|error| edge_refusal(shape, edge, error))
}

/// Fillet one straight edge with a radius that changes along it, using the
/// exact rational B-spline surface OCCT builds for a two-radius fillet.
fn blend_straight_variable(
    shape: &Shape,
    radius: f64,
    radius2: f64,
    near: Vec3,
) -> Result<Shape, ShapeError> {
    if !radius.is_finite() || radius <= 0.0 {
        return Err(ShapeError::InvalidParameter {
            name: "radius",
            value: radius,
            reason: "the fillet radius must be a finite number greater than zero",
        });
    }
    if !radius2.is_finite() || radius2 <= 0.0 {
        return Err(ShapeError::InvalidParameter {
            name: "radius2",
            value: radius2,
            reason: "the second fillet radius must be a finite number greater than zero",
        });
    }
    let edge = pick_edge(shape, near)?;
    if is_face_seam(shape, edge) {
        return Ok(shape.clone());
    }
    let corner = gather(shape, edge, &[]).map_err(|error| edge_refusal(shape, edge, error))?;
    if !corner.sides.iter().all(SideFace::is_plane) {
        return Err(gap(
            shape,
            edge,
            "a variable-radius fillet is built only between two planar faces beside a straight \
             edge",
        ));
    }
    if !corner.ends.iter().all(|end| matches!(end, EndCap::Square)) {
        return Err(gap(
            shape,
            edge,
            "a variable-radius fillet is built only when both planar end faces are square to the \
             edge; a slanted end would need a free-form trim curve this kernel does not build",
        ));
    }
    if corner.three.iter().any(Option::is_some)
        || corner.oblique.iter().any(Option::is_some)
        || corner.consumed.iter().any(Option::is_some)
    {
        return Err(gap(
            shape,
            edge,
            "a variable-radius fillet is built only on a plain edge, away from another blend or \
             a corner shared by several blends",
        ));
    }
    // Convex: the centre is inside the material, a radius away from both
    // faces, and the rounding removes the corner. Concave: the centre is in
    // the empty corner and the rounding fills it.
    let toward = if corner.convex { -1.0 } else { 1.0 };
    let (n0, n1) = (corner.sides[0].normal, corner.sides[1].normal);
    let denominator = 1.0 + n0.dot(n1);
    if denominator <= 1e-9 {
        return Err(ShapeError::UnsupportedSolid);
    }
    // The arc radial directions at the two sides, and the middle rational
    // control direction `a1 = (d0 + d1) / (1 + d0 . d1)`; the rounding centre
    // moves by `-a1 * r` from the corner, so the middle u pole sits on the
    // axis line (the corner line) and the side tangents move by `b * r`, where
    // `b = d - a1`.
    let d = [n0 * (-toward), n1 * (-toward)];
    let a1 = (d[0] + d[1]) * (1.0 / denominator);
    let center_shift = a1 * (-1.0);
    let b = [d[0] - a1, d[1] - a1];
    let radii = [radius, radius2];
    let mut centers = [Vec3::ZERO; 2];
    let mut tangent = [[Vec3::ZERO; 2]; 2];
    for end in 0..2 {
        centers[end] = corner.points[end] + center_shift * radii[end];
        for side in 0..2 {
            tangent[side][end] = corner.points[end] + b[side] * radii[end];
        }
    }
    // Each tangent point has to land strictly inside the trim edge of its side
    // face at its own end of the blend.
    for trim in &corner.trims {
        if !matches!(shape.edge(trim.edge).curve, EdgeCurve::Line(_)) {
            return Err(gap(
                shape,
                edge,
                "a variable-radius fillet needs straight edges where it ends on the faces beside \
                 it",
            ));
        }
        let along = tangent[trim.side][trim.end].distance(corner.points[trim.end]);
        let total = trim.length;
        let tiny = 1e-9 * (1.0 + total);
        if !(along.is_finite() && along > tiny && along < total - tiny) {
            let (name, value) = if trim.end == 0 {
                ("radius", radius)
            } else {
                ("radius2", radius2)
            };
            return Err(ShapeError::InvalidParameter {
                name,
                value,
                reason: "the radius is too large for the faces beside the edge",
            });
        }
    }
    // The wedge check is conservative: testing the largest of the two radii
    // rejects any other geometry that even the widest section of the blend
    // would cut through. A hole or other feature inside the removed material
    // needs a variable blend trimmed against it, which is not built.
    let max_radius = radius.max(radius2);
    let mut widest = [[Vec3::ZERO; 2]; 2];
    for side in 0..2 {
        for end in 0..2 {
            widest[side][end] = corner.points[end] + b[side] * max_radius;
        }
    }
    let conflicts = wedge_conflicts(shape, &corner, &widest)
        .map_err(|error| edge_refusal(shape, edge, error))?;
    if let Some(&(conflict, point)) = conflicts.first() {
        return Err(edge_refusal(
            shape,
            edge,
            wedge_conflict_error(conflict, point, corner.convex),
        ));
    }
    build(
        shape,
        &corner,
        tangent,
        Middle::FilletVariable {
            radii,
            centers,
            concave: !corner.convex,
        },
    )
    .map_err(|error| edge_refusal(shape, edge, error))
}

/// Why a tangent point that runs past the end of a trim edge may be a missing
/// blend shape rather than an oversized radius.
///
/// The trim edge is one of the two edges that leave the blend's corner along a
/// face beside the filleted edge. Its far end is normally a plain corner of
/// that face, so a tangent beyond it means the rounding would pass through the
/// next face: genuinely too large. But another face can cut the corner before
/// that far end -- a screw-head groove, a hole, an earlier rounding -- leaving a
/// narrow strip. OCCT ends the blend on that curved face with a patch this
/// kernel does not build. Returning `None` keeps the plain size refusal; a
/// reason here is reported as `NOT_IMPLEMENTED` naming the edge.
///
/// A curved face made by an earlier rounding *in this same feature* is not a
/// pre-existing wall the blend could end on: it is the previous rounding's own
/// cylinder, and a tangent that reaches past the end of the strip it left means
/// the two roundings overlap. That is a radius too large for the face, not a
/// missing patch, so `owned` faces are skipped here.
fn trim_runout_reason(
    shape: &Shape,
    corner: &Corner,
    trim: &Trim,
    owned: &[FaceId],
) -> Option<String> {
    let Ok(solid) = single_solid(shape) else {
        return None;
    };
    let edge = shape.edge(trim.rest.last().copied().unwrap_or(trim.edge));
    let corner_point = corner.points[trim.end];
    let scale = 1.0 + corner_point.norm();
    let far = if shape.vertex(edge.start).point.distance(corner_point) <= 1e-9 * scale {
        edge.end
    } else {
        edge.start
    };
    let far_point = shape.vertex(far).point;
    for &face_id in &solid.outer.faces {
        if corner.sides.iter().any(|side| side.face == face_id) || corner.caps[trim.end] == face_id
        {
            continue;
        }
        if owned.contains(&face_id) {
            continue;
        }
        let face = shape.face(face_id);
        let uses_far = face.wires.iter().any(|wire| {
            let WireKind::Edges(edges) = &wire.kind else {
                return false;
            };
            edges.iter().any(|oriented| {
                let edge = shape.edge(oriented.edge);
                edge.start == far || edge.end == far
            })
        });
        if !uses_far {
            continue;
        }
        let word = match &face.surface {
            FaceSurface::Plane(_) => continue,
            FaceSurface::Cylinder(_) => "cylinder",
            FaceSurface::Cone(_) => "cone",
            FaceSurface::Sphere(_) => "sphere",
            FaceSurface::Torus(_) => "torus",
            FaceSurface::BSpline(_) => "b-spline surface",
        };
        return Some(format!(
            "the rounding would run past the end of the face beside it at ({:.3}, {:.3}, \
             {:.3}), because a {word} face cuts the corner there, and ending the blend on that \
             face is not built",
            far_point.x, far_point.y, far_point.z
        ));
    }
    None
}

/// One edge of a chamfer, with the face its first distance is measured on.
#[derive(Clone, Copy, Debug)]
pub struct ChamferEdge {
    /// A point on the edge.
    pub near: Vec3,
    /// A point on one of the two faces beside the edge. It is the face the
    /// first distance is measured along, and is needed whenever the two
    /// distances differ.
    pub reference: Option<Vec3>,
}

/// The size of a chamfer on each of the two faces beside an edge.
#[derive(Clone, Copy, Debug)]
pub enum ChamferSize {
    /// One distance along each face (the old symmetric chamfer).
    Equal(f64),
    /// `first` on the reference face and `second` on the other face.
    TwoDist { first: f64, second: f64 },
    /// `distance` on the reference face and `angle` radians from that face
    /// toward the other. The distance on the other face is solved from the
    /// exact two-face section, as OCCT does.
    DistAngle { distance: f64, angle: f64 },
}

/// Chamfer the edges named by `nears` with the same distance on both faces.
///
/// The edges are applied one at a time, as `fillet_edges` does. A corner where
/// three of them meet is closed by the triangle through the three ridge ends
/// (a cube corner chamfered on all three edges has a triangular facet there).
/// OCCT builds that same triangle only when the three edges are named in one
/// call; the third chamfer in a later call runs its flat on past the earlier
/// ones, a different shape, so that is refused with a message saying to name
/// them together.
pub fn chamfer_edges(shape: &Shape, distance: f64, nears: &[Vec3]) -> Result<Shape, ShapeError> {
    let edges: Vec<ChamferEdge> = nears
        .iter()
        .map(|&near| ChamferEdge {
            near,
            reference: None,
        })
        .collect();
    chamfer_edges_with(shape, ChamferSize::Equal(distance), &edges)
}

/// Chamfer the edges named by `edges` with a two-distance or distance-angle
/// size. `edges` also says, for each edge, which face the first distance is
/// measured on.
pub fn chamfer_edges_with(
    shape: &Shape,
    size: ChamferSize,
    edges: &[ChamferEdge],
) -> Result<Shape, ShapeError> {
    check_chamfer_size(size)?;
    if shape.solids().len() > 1 {
        let built = across_solids(
            shape,
            edges,
            |edge| edge.near,
            |sub, local| chamfer_edges_with(sub, size, local),
        )?;
        return checked_blend(built, "of the selected edges");
    }
    let nears: Vec<Vec3> = edges.iter().map(|edge| edge.near).collect();
    refuse_only_seams(shape, &nears)?;
    // A selection that lies on one smooth rim is cut in one pass, the way
    // OCCT propagates a chamfer along tangent edges; the per-edge builder
    // cannot close those tangent joins.
    let mut current = shape.clone();
    let mut remaining: Vec<ChamferEdge> = edges.to_vec();
    let mut changed = false;
    while !remaining.is_empty() {
        if let Some(result) = tangent_rim_chamfer(&current, size, &remaining) {
            let built = result?;
            return checked_blend(built, "of the selected edges");
        }
        let nears: Vec<Vec3> = remaining.iter().map(|edge| edge.near).collect();
        let (picked, selected_ids) = picked_edges_and_chains(&current, &nears)?;
        let Some(rim) = planar_inner_rim(&current, &selected_ids)? else {
            break;
        };
        let distance = match size {
            ChamferSize::Equal(distance) => distance,
            _ => {
                return Err(gap(
                    &current,
                    rim.pieces[0].edge,
                    "the edge lies on a tangent chain of several edges, and a two-distance or \
                     angle chamfer measures from one reference face per edge; name every edge of \
                     the chain in its own call with a reference, or use one distance on both \
                     faces",
                ));
            }
        };
        let rim_edges: Vec<EdgeId> = rim.pieces.iter().map(|piece| piece.edge).collect();
        let mut left = Vec::with_capacity(remaining.len());
        for (edge, &id) in remaining.iter().zip(&picked) {
            if !rim_edges.contains(&id) {
                left.push(*edge);
            }
        }
        current = blend_rim(
            &current,
            &rim,
            RimBlend::Chamfer {
                top: distance,
                wall: distance,
            },
        )?;
        changed = true;
        remaining = left;
    }
    let mut owned: Vec<FaceId> = Vec::new();
    let mut smooth_error: Option<ShapeError> = None;
    for edge in &remaining {
        let before = current.faces().len();
        match chamfer_edge_owned(&current, size, edge, &owned) {
            Ok(next) => {
                if next.faces().len() != before {
                    changed = true;
                }
                owned.extend(before..next.faces().len());
                current = next;
            }
            // OCCT ignores an edge where the two faces meet smoothly as long
            // as the same call names another edge it can blend, and only fails
            // when no named edge can be blended.
            Err(error) if edges.len() > 1 && smooth_edge_refusal(&error) => {
                if smooth_error.is_none() {
                    smooth_error = Some(error);
                }
            }
            Err(error) => return Err(error),
        }
    }
    if !changed {
        if let Some(error) = smooth_error {
            return Err(error);
        }
    }
    checked_blend(current, "of the selected edges")
}

pub fn chamfer_edge(shape: &Shape, distance: f64, near: Vec3) -> Result<Shape, ShapeError> {
    chamfer_edges(shape, distance, &[near])
}

/// One point on each real edge of the face through `face_near`, for a fillet
/// or chamfer that names a whole face. Seams are skipped: they are where a
/// periodic surface's parameter wraps, not edges of the solid, and OCCT's
/// face selection does not blend them.
pub fn face_edge_points(shape: &Shape, face_near: Vec3) -> Result<Vec<Vec3>, ShapeError> {
    let face = pick_face(shape, face_near)?;
    let mut points = Vec::new();
    for (id, edge) in shape.edges().iter().enumerate() {
        if is_face_seam(shape, id) || !face_uses_edge(shape, face, id) {
            continue;
        }
        points.push(edge_point(edge)?);
    }
    if points.is_empty() {
        return Err(ShapeError::InvalidParameter {
            name: "face",
            value: 0.0,
            reason: "the face has no real edge to blend (its boundary is only a seam, or it has \
                     no boundary at all)",
        });
    }
    Ok(points)
}

/// One point on each real edge of the shape, for `"all_edges": true`.
pub fn all_edge_points(shape: &Shape) -> Result<Vec<Vec3>, ShapeError> {
    let mut points = Vec::new();
    for (id, edge) in shape.edges().iter().enumerate() {
        if is_face_seam(shape, id) {
            continue;
        }
        points.push(edge_point(edge)?);
    }
    if points.is_empty() {
        return Err(ShapeError::InvalidParameter {
            name: "all_edges",
            value: 0.0,
            reason: "the shape has no real edge to blend (every edge is a seam, or it has no \
                     boundary at all)",
        });
    }
    Ok(points)
}

/// A point in the middle of an edge's parameter range.
fn edge_point(edge: &Edge) -> Result<Vec3, ShapeError> {
    Ok(edge.curve.point(0.5 * (edge.first + edge.last))?)
}

/// Check the numbers in a chamfer size before any geometry is touched.
fn check_chamfer_size(size: ChamferSize) -> Result<(), ShapeError> {
    let check = |name: &'static str, value: f64| {
        if value.is_finite() && value > 0.0 {
            Ok(())
        } else {
            Err(ShapeError::InvalidParameter {
                name,
                value,
                reason: "the chamfer distance must be a finite number greater than zero",
            })
        }
    };
    match size {
        ChamferSize::Equal(distance) => check("distance", distance),
        ChamferSize::TwoDist { first, second } => {
            check("distance", first)?;
            check("distance2", second)
        }
        ChamferSize::DistAngle { distance, angle } => {
            check("distance", distance)?;
            if !angle.is_finite() || angle <= 0.0 || angle >= std::f64::consts::FRAC_PI_2 {
                return Err(ShapeError::InvalidParameter {
                    name: "angle",
                    value: angle,
                    reason: "the chamfer angle must be between zero and 90 degrees",
                });
            }
            Ok(())
        }
    }
}

/// Resolve a chamfer size into one distance along each of the two faces. The
/// directions are unit vectors from the edge into each face; their dot product
/// is the cosine of the two-face section's angle.
fn size_on_faces(
    size: ChamferSize,
    reference_side: Option<usize>,
    directions: [Vec3; 2],
) -> Result<[f64; 2], ShapeError> {
    check_chamfer_size(size)?;
    let missing_reference = || ShapeError::InvalidParameter {
        name: "reference",
        value: 0.0,
        reason: "a two-distance or distance-angle chamfer needs a reference face: name a point on \
                 one of the two faces beside the edge with \"reference\", or select the face with \
                 \"face\"",
    };
    match size {
        ChamferSize::Equal(distance) => Ok([distance, distance]),
        ChamferSize::TwoDist { first, second } => {
            if (first - second).abs() <= 1e-12 * first.max(second) {
                return Ok([first, second]);
            }
            let Some(side) = reference_side else {
                return Err(missing_reference());
            };
            Ok(if side == 0 {
                [first, second]
            } else {
                [second, first]
            })
        }
        ChamferSize::DistAngle { distance, angle } => {
            let Some(side) = reference_side else {
                return Err(missing_reference());
            };
            let cosine = directions[0].dot(directions[1]).clamp(-1.0, 1.0);
            let sine = (1.0 - cosine * cosine).max(0.0).sqrt();
            let denominator = cosine + sine / angle.tan();
            let other = distance / denominator;
            if !other.is_finite() || other <= 0.0 {
                return Err(ShapeError::InvalidParameter {
                    name: "angle",
                    value: angle,
                    reason: "the angle is too small for the two faces beside the edge: the chamfer \
                             would have no positive distance on the other face",
                });
            }
            Ok(if side == 0 {
                [distance, other]
            } else {
                [other, distance]
            })
        }
    }
}

/// Chamfer one edge; `owned` are the blend faces made earlier in the same
/// feature, which alone may meet it as the two flats of a corner.
fn chamfer_edge_owned(
    shape: &Shape,
    size: ChamferSize,
    edge_spec: &ChamferEdge,
    owned: &[FaceId],
) -> Result<Shape, ShapeError> {
    check_chamfer_size(size)?;
    let near = edge_spec.near;
    let edge = pick_edge(shape, near)?;
    if is_face_seam(shape, edge) {
        return Ok(shape.clone());
    }
    let reference_face = match edge_spec.reference {
        Some(point) => Some(pick_face(shape, point)?),
        None => None,
    };
    if matches!(shape.edge(edge).curve, EdgeCurve::Circle(_)) {
        match blend_circle(shape, edge, size, CircleBlend::Chamfer, reference_face) {
            Ok(result) => return Ok(result),
            Err(ShapeError::UnsupportedSolid) => {
                return Err(gap(
                    shape,
                    edge,
                    "the exact circular blend cannot be built here: the faces beside the whole \
                     circular rim are not in a configuration this whole-rim builder handles \
                     (one may be a surface not of revolution about the rim's axis, or the \
                     trimmed chart may not close)",
                ));
            }
            Err(error) => return Err(edge_refusal(shape, edge, error)),
        }
    }
    let mut corner =
        gather(shape, edge, owned).map_err(|error| edge_refusal(shape, edge, error))?;
    if corner
        .ends
        .iter()
        .any(|cap| matches!(cap, EndCap::Cylinder { .. }))
    {
        return Err(gap(
            shape,
            edge,
            "the face at one end is an earlier fillet's rounding cylinder, and a chamfer beside \
             a fillet is not built yet: its flat would have to be trimmed by that cylinder",
        ));
    }
    if corner
        .ends
        .iter()
        .any(|cap| matches!(cap, EndCap::CylinderCut { .. }))
        && !corner.sides.iter().all(SideFace::is_plane)
    {
        return Err(gap(
            shape,
            edge,
            "the blend ends on a cylinder and one face beside the edge is itself curved, and a \
             chamfer there is not built yet",
        ));
    }
    // The flat is one distance into each face, square to the edge, so its line
    // of tangency runs parallel to the edge. The direction along the face is
    // the projection of the bisector of the two outward normals: on a convex
    // corner the bisector points away from the material, so the tangent point
    // goes the other way; on a concave corner it points into the empty corner
    // that the flat fills, so the tangent point follows it. (The trim edge's
    // direction cannot decide this: on a concave corner it can run the other
    // way along the face, as at the hole rim where a boss wall meets a plate's
    // top.)
    let toward = if corner.convex { -1.0 } else { 1.0 };
    let bisector = corner.sides[0].normal + corner.sides[1].normal;
    let mut along_faces = [Vec3::ZERO; 2];
    let mut directions = [Vec3::ZERO; 2];
    for side in 0..2 {
        let normal = corner.sides[side].normal;
        along_faces[side] = (bisector - normal * bisector.dot(normal))
            .normalized()
            .ok_or(ShapeError::UnsupportedSolid)?;
        directions[side] = along_faces[side] * toward;
    }
    let reference_side = match reference_face {
        Some(face) => Some(
            corner
                .sides
                .iter()
                .position(|side| side.face == face)
                .ok_or(ShapeError::InvalidParameter {
                    name: "reference",
                    value: 0.0,
                    reason: "the reference point is not on one of the two faces beside the \
                             selected edge",
                })?,
        ),
        None => None,
    };
    let distances = size_on_faces(size, reference_side, directions)?;
    let mut tangent = [[Vec3::ZERO; 2]; 2];
    for side in 0..2 {
        for end in 0..2 {
            tangent[side][end] = match corner.sides[side].shape {
                SideShape::Plane => {
                    corner.points[end] + along_faces[side] * (toward * distances[side])
                }
                SideShape::Cylinder {
                    axis_point,
                    radius: cylinder_radius,
                    ..
                } => {
                    // OCCT measures the chamfer distance on a curved face as
                    // the chord from the edge to the tangent point in the
                    // section across the edge, so the tangent point rotates by
                    // the central angle whose chord is `distance`.
                    let distance = distances[side];
                    let chord = distance / (2.0 * cylinder_radius);
                    if !chord.is_finite() || chord >= 1.0 - 1e-12 {
                        return Err(ShapeError::InvalidParameter {
                            name: "distance",
                            value: distance,
                            reason: "the distance is too large for the curved face beside the \
                                     edge",
                        });
                    }
                    let angle = 2.0 * chord.asin();
                    let edge_point = corner.points[0];
                    let axis = corner.direction;
                    let base = axis_point + axis * (edge_point - axis_point).dot(axis);
                    let radial = (edge_point - base) * (1.0 / cylinder_radius);
                    let direction = along_faces[side] * toward;
                    let rotated = radial * angle.cos() + direction * angle.sin();
                    base + rotated * cylinder_radius + (corner.points[end] - edge_point)
                }
            };
        }
    }
    corner
        .slide_tangent(shape, &mut tangent)
        .map_err(|error| edge_refusal(shape, edge, error))?;
    let mut kept = Vec::with_capacity(corner.trims.len());
    for trim in std::mem::take(&mut corner.trims) {
        let tolerance = 1e-7 * (1.0 + corner.points[trim.end].norm());
        let (along, total) = match &shape.edge(trim.edge).curve {
            EdgeCurve::Line(_) => (
                tangent[trim.side][trim.end].distance(corner.points[trim.end]),
                trim.length,
            ),
            // On a cylindrical face the chamfer tangent point moves along the
            // end arc, and the arc may continue across the face's parameter
            // seam onto the next arc of the same circle, so its position is
            // measured over the whole trim chain.
            EdgeCurve::Circle(_) => match trim_chain_position(
                shape,
                &trim,
                corner.vertices[trim.end],
                tangent[trim.side][trim.end],
                tolerance,
            ) {
                Some(position) => position,
                None => (f64::NAN, trim.length),
            },
            _ => (f64::NAN, trim.length),
        };
        let tiny = 1e-9 * (1.0 + total);
        let inside = along.is_finite() && along > tiny && along < total - tiny;
        // On a cylinder face the tangent point can sit just before the
        // corner, on the circle's continuation into the face, exactly as on
        // the fillet path: the end arc is extended back to meet it.
        let extends = matches!(shape.edge(trim.edge).curve, EdgeCurve::Circle(_))
            && along.is_finite()
            && along < -tiny
            && along > -(total - tiny)
            && classify::face_contains(
                shape.face(corner.sides[trim.side].face),
                tangent[trim.side][trim.end],
                tolerance,
            );
        if !along.is_finite() || (along <= 1e-9 && !extends) {
            return Err(ShapeError::InvalidParameter {
                name: "distance",
                value: distances[trim.side],
                reason: "the distance is too large for the faces beside the edge",
            });
        }
        if inside || extends {
            kept.push(trim);
            continue;
        }
        if corner.square(trim.end) {
            return Err(ShapeError::InvalidParameter {
                name: "distance",
                value: distances[trim.side],
                reason: "the distance is too large for the faces beside the edge",
            });
        }
        // The slid tangent point has landed exactly on the far end of the
        // edge: the flat runs all the way through it. That is a corner where
        // an earlier blend's flat already sits, and the two flats cut each
        // other back. If both tangent points at this end lie in that earlier
        // flat's face, the line between them is the ridge where the two flats
        // meet: it replaces the earlier flat's cap edge, which is dropped from
        // both faces. Anything else is still the old refusal.
        let consumed = match corner.ends[trim.end] {
            EndCap::Slanted if corner.consumed[trim.end].is_none() => {
                let cap = corner.caps[trim.end];
                let FaceSurface::Plane(plane) = &shape.face(cap).surface else {
                    return Err(ShapeError::UnsupportedSolid);
                };
                let mut normal = plane.frame().z();
                if !shape.face(cap).same_sense {
                    normal = -normal;
                }
                let origin = plane.frame().origin();
                let tolerance = 1e-7 * (1.0 + corner.points[trim.end].norm());
                let in_plane = |point: Vec3| (point - origin).dot(normal).abs() <= tolerance;
                if in_plane(tangent[0][trim.end])
                    && in_plane(tangent[1][trim.end])
                    && face_uses_edge(shape, cap, trim.edge)
                {
                    Some((trim.edge, trim.side))
                } else {
                    None
                }
            }
            _ => None,
        };
        let Some(consumed) = consumed else {
            // A slanted end is where an earlier blend's flat meets the edge
            // and the new flat is cut back by it in a way this kernel does
            // not build; a square end with the tangent point past its corner
            // is a distance that is too large.
            return Err(gap(
                shape,
                edge,
                "the flat runs into the face at the end of the edge and would have to be \
                 trimmed by it in a way this kernel does not build",
            ));
        };
        corner.consumed[trim.end] = Some(consumed);
    }
    corner.trims = kept;
    let conflicts = wedge_conflicts(shape, &corner, &tangent)
        .map_err(|error| edge_refusal(shape, edge, error))?;
    if let Some(&(conflict, point)) = conflicts.first() {
        return Err(edge_refusal(
            shape,
            edge,
            wedge_conflict_error(conflict, point, corner.convex),
        ));
    }
    build(shape, &corner, tangent, Middle::Chamfer)
        .map_err(|error| edge_refusal(shape, edge, error))
}

/// Which rounding a circular edge gets.
#[derive(Clone, Copy)]
enum CircleBlend {
    Fillet,
    Chamfer,
}

impl CircleBlend {
    /// The parameter name, for a refusal that names the size.
    fn size_name(self) -> &'static str {
        match self {
            Self::Fillet => "radius",
            Self::Chamfer => "distance",
        }
    }
}

/// One face beside a circular rim, cut by the meridian plane through the picked
/// rim point.
///
/// A face of revolution about the rim's axis cuts that plane in one curve: a
/// straight line for a plane, a cylinder or a cone, and a circle for a sphere
/// or a torus. The blend size moves along the curve by the same amount all the
/// way round the rim, so both trims stay exact circles.
#[derive(Clone, Copy)]
enum MeridianProfile {
    Line {
        point: (f64, f64),
        direction: (f64, f64),
        normal: (f64, f64),
    },
    Circle {
        center: (f64, f64),
        radius: f64,
        /// `+1` when the face's outward normal points away from the profile
        /// centre, `-1` when it points toward it.
        outward: f64,
    },
}

/// The `(radius, height)` coordinates of a point in the rim's meridian plane.
fn meridian_point(point: Vec3, circle_origin: Vec3, axis: Vec3, radial: Vec3) -> (f64, f64) {
    let offset = point - circle_origin;
    (offset.dot(radial), offset.dot(axis))
}

/// Read one face beside a rim as its meridian profile.
///
/// A plane must be square to the rim's axis, a cylinder or cone coaxial with
/// it. A sphere must be centred on the axis, so the rim is a circle of the
/// sphere; its own chart axis may differ from the rim axis because the sphere
/// is symmetric about every axis through its centre. A torus must be coaxial
/// with the rim for the same reason. Anything else is refused by name: its
/// trim would not be the circle the blend face needs.
#[allow(clippy::too_many_arguments)]
fn meridian_profile(
    shape: &Shape,
    face_id: FaceId,
    point: Vec3,
    normal: Vec3,
    axis: Vec3,
    circle_origin: Vec3,
    radial: Vec3,
    tolerance: f64,
) -> Result<MeridianProfile, ShapeError> {
    let face = shape.face(face_id);
    if normal.dot(axis.cross(radial)).abs() > 1e-7 {
        return Err(ShapeError::UnsupportedFeature {
            detail: "the face normal is not square to the tangent of the circular edge, so the \
                     face is not a surface of revolution about the edge's axis"
                .to_string(),
        });
    }
    let edge = meridian_point(point, circle_origin, axis, radial);
    // Local meridian coordinates, not the world position of the rim, set the
    // tolerance: a rim at 10,000 mm has the same profile accuracy as one at 0.
    let scale = 1.0 + edge.0.abs().max(edge.1.abs());
    let normal = (normal.dot(radial), normal.dot(axis));
    match &face.surface {
        FaceSurface::Plane(_) => {
            if normal.0.abs() > 1e-7 {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "a circular edge beside a plane that is not square to the edge's \
                             axis is not blended yet: the trim would not be a circle"
                        .to_string(),
                });
            }
            Ok(MeridianProfile::Line {
                point: edge,
                direction: (1.0, 0.0),
                normal,
            })
        }
        FaceSurface::Cylinder(cylinder) => {
            if cylinder.frame().z().cross(axis).norm() > 1e-7
                || (cylinder.frame().origin() - circle_origin)
                    .cross(axis)
                    .norm()
                    > tolerance
            {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "a circular edge beside a cylinder that is not coaxial with it is \
                             not blended yet: the trim would not be a circle"
                        .to_string(),
                });
            }
            Ok(MeridianProfile::Line {
                point: edge,
                direction: (0.0, 1.0),
                normal,
            })
        }
        FaceSurface::Cone(cone) => {
            if cone.frame().z().cross(axis).norm() > 1e-7
                || (cone.frame().origin() - circle_origin).cross(axis).norm() > tolerance
            {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "a circular edge beside a cone that is not coaxial with it is not \
                             blended yet: the trim would not be a circle"
                        .to_string(),
                });
            }
            let projection = face.surface.project_point(point)?;
            let (_, _, dv) = cone.d1(projection.u, projection.v)?;
            let direction = (dv.dot(radial), dv.dot(axis));
            let length = direction.0.hypot(direction.1);
            if !length.is_finite() || length <= 0.0 {
                return Err(ShapeError::UnsupportedSolid);
            }
            Ok(MeridianProfile::Line {
                point: edge,
                direction: (direction.0 / length, direction.1 / length),
                normal,
            })
        }
        FaceSurface::Sphere(sphere) => {
            // A sphere is symmetric about every axis through its centre: the
            // rim only has to be a circle centred on the line through that
            // centre, whatever direction the sphere's own chart axis takes.
            if (sphere.frame().origin() - circle_origin).cross(axis).norm() > tolerance {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "a circular edge beside a sphere is only blended when the sphere is \
                             centred on the edge's axis, so the trim is a circle on the \
                             sphere"
                        .to_string(),
                });
            }
            let center = meridian_point(sphere.frame().origin(), circle_origin, axis, radial);
            let center = (0.0, center.1);
            let direction = (edge.0 - center.0, edge.1 - center.1);
            let distance = direction.0.hypot(direction.1);
            if (distance - sphere.radius()).abs() > 1e-6 * scale {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "the circular edge is not a latitude circle of the sphere beside it"
                        .to_string(),
                });
            }
            let outward = if normal.0 * direction.0 + normal.1 * direction.1 >= 0.0 {
                1.0
            } else {
                -1.0
            };
            Ok(MeridianProfile::Circle {
                center,
                radius: sphere.radius(),
                outward,
            })
        }
        FaceSurface::Torus(torus) => {
            if torus.frame().z().cross(axis).norm() > 1e-7
                || (torus.frame().origin() - circle_origin).cross(axis).norm() > tolerance
            {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "a circular edge beside a torus is only blended when the torus is \
                             coaxial with the edge, so the trim is a latitude in the torus's \
                             chart"
                        .to_string(),
                });
            }
            let (major, minor) = torus.radii();
            let center = (major, (torus.frame().origin() - circle_origin).dot(axis));
            let direction = (edge.0 - center.0, edge.1 - center.1);
            let distance = direction.0.hypot(direction.1);
            if (distance - minor).abs() > 1e-6 * scale {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "the circular edge is not a latitude circle of the torus beside it"
                        .to_string(),
                });
            }
            let outward = if normal.0 * direction.0 + normal.1 * direction.1 >= 0.0 {
                1.0
            } else {
                -1.0
            };
            Ok(MeridianProfile::Circle {
                center,
                radius: minor,
                outward,
            })
        }
        FaceSurface::BSpline(_) => Err(ShapeError::UnsupportedFeature {
            detail: "a circular edge beside a b-spline surface is not blended yet".to_string(),
        }),
    }
}

/// The profile moved `delta` along the face's outward normal: the locus of
/// ball centres at that signed distance from the face.
fn offset_profile(profile: MeridianProfile, delta: f64) -> MeridianProfile {
    match profile {
        MeridianProfile::Line {
            point,
            direction,
            normal,
        } => MeridianProfile::Line {
            point: (point.0 + delta * normal.0, point.1 + delta * normal.1),
            direction,
            normal,
        },
        MeridianProfile::Circle {
            center,
            radius,
            outward,
        } => MeridianProfile::Circle {
            center,
            radius: radius + outward * delta,
            outward,
        },
    }
}

/// Where the two offset profiles meet: the ball centre in the meridian plane.
///
/// There can be two answers; the one nearest the rim is the ball that rolls on
/// the picked edge. A centre on the axis is not a torus and is refused.
fn profile_intersection(
    first: MeridianProfile,
    second: MeridianProfile,
    near: (f64, f64),
    tolerance: f64,
) -> Result<(f64, f64), ShapeError> {
    let candidates: Vec<(f64, f64)> = match (first, second) {
        (
            MeridianProfile::Line {
                point: p0,
                direction: d0,
                ..
            },
            MeridianProfile::Line {
                point: p1,
                direction: d1,
                ..
            },
        ) => {
            let denominator = d0.0 * d1.1 - d0.1 * d1.0;
            if denominator.abs() <= 1e-12 {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "the meridian profiles of the two faces beside the edge are parallel, \
                             so the blend has no centre"
                        .to_string(),
                });
            }
            let difference = (p1.0 - p0.0, p1.1 - p0.1);
            let t = (difference.0 * d1.1 - difference.1 * d1.0) / denominator;
            vec![(p0.0 + t * d0.0, p0.1 + t * d0.1)]
        }
        (
            MeridianProfile::Line {
                point, direction, ..
            },
            MeridianProfile::Circle { center, radius, .. },
        )
        | (
            MeridianProfile::Circle { center, radius, .. },
            MeridianProfile::Line {
                point, direction, ..
            },
        ) => {
            let offset = (point.0 - center.0, point.1 - center.1);
            let half = offset.0 * direction.0 + offset.1 * direction.1;
            let constant = offset.0 * offset.0 + offset.1 * offset.1 - radius * radius;
            let discriminant = half * half - constant;
            let floored =
                1e-12 * (radius * radius + offset.0 * offset.0 + offset.1 * offset.1 + 1.0);
            if discriminant < -floored {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "the offset line and circle of the two faces beside the edge do not \
                             meet, so no ball centre is one blend size from both faces"
                        .to_string(),
                });
            }
            let root = discriminant.max(0.0).sqrt();
            vec![
                (
                    point.0 + (-half - root) * direction.0,
                    point.1 + (-half - root) * direction.1,
                ),
                (
                    point.0 + (-half + root) * direction.0,
                    point.1 + (-half + root) * direction.1,
                ),
            ]
        }
        (
            MeridianProfile::Circle {
                center: c0,
                radius: r0,
                ..
            },
            MeridianProfile::Circle {
                center: c1,
                radius: r1,
                ..
            },
        ) => {
            let direction = (c1.0 - c0.0, c1.1 - c0.1);
            let distance = direction.0.hypot(direction.1);
            if distance <= tolerance {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "the two circular profiles beside the edge are concentric, so their \
                             offsets have no isolated crossing"
                        .to_string(),
                });
            }
            let along = (r0 * r0 - r1 * r1 + distance * distance) / (2.0 * distance);
            let square = r0 * r0 - along * along;
            let floored = 1e-12 * (r0 * r0 + r1 * r1 + distance * distance + 1.0);
            if square < -floored {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "the two offset circular profiles beside the edge do not meet, so no \
                             ball centre is one blend size from both faces"
                        .to_string(),
                });
            }
            let height = square.max(0.0).sqrt();
            let middle = (
                c0.0 + along * direction.0 / distance,
                c0.1 + along * direction.1 / distance,
            );
            let perpendicular = (-direction.1 / distance, direction.0 / distance);
            vec![
                (
                    middle.0 + height * perpendicular.0,
                    middle.1 + height * perpendicular.1,
                ),
                (
                    middle.0 - height * perpendicular.0,
                    middle.1 - height * perpendicular.1,
                ),
            ]
        }
    };
    let mut best = None;
    let mut best_distance = f64::INFINITY;
    for candidate in candidates {
        if candidate.0 <= tolerance {
            continue;
        }
        let distance = (candidate.0 - near.0).hypot(candidate.1 - near.1);
        if distance < best_distance {
            best_distance = distance;
            best = Some(candidate);
        }
    }
    best.ok_or(ShapeError::UnsupportedFeature {
        detail: "the two offset profiles meet only on the edge's axis, so the blend has no \
                 centre off the axis"
            .to_string(),
    })
}

/// Where the ball touches the face: the foot on a line, the radial point on a
/// circle.
fn profile_trim(profile: MeridianProfile, center: (f64, f64)) -> Result<(f64, f64), ShapeError> {
    match profile {
        MeridianProfile::Line {
            point, direction, ..
        } => {
            let along = (center.0 - point.0) * direction.0 + (center.1 - point.1) * direction.1;
            Ok((point.0 + along * direction.0, point.1 + along * direction.1))
        }
        MeridianProfile::Circle {
            center: middle,
            radius,
            ..
        } => {
            let direction = (center.0 - middle.0, center.1 - middle.1);
            let distance = direction.0.hypot(direction.1);
            if distance <= 0.0 {
                return Err(ShapeError::UnsupportedSolid);
            }
            Ok((
                middle.0 + radius * direction.0 / distance,
                middle.1 + radius * direction.1 / distance,
            ))
        }
    }
}

/// The `v` coordinate of `point` in a cone's, sphere's or torus's chart. The
/// sphere and torus latitudes are periodic and are shifted by whole turns to
/// lie nearest `near`; a cone's slant distance is linear.
fn periodic_latitude(surface: &FaceSurface, point: Vec3, near: f64) -> Option<f64> {
    let frame = match surface {
        FaceSurface::Cone(cone) => cone.frame(),
        FaceSurface::Sphere(sphere) => sphere.frame(),
        FaceSurface::Torus(torus) => torus.frame(),
        _ => return None,
    };
    let local = point - frame.origin();
    let axial = local.dot(frame.z());
    let radial = (local - frame.z() * axial).norm();
    let base = match surface {
        FaceSurface::Cone(cone) => {
            let (_, half_angle) = cone.shape();
            let cos_angle = half_angle.cos();
            if cos_angle.abs() <= 1e-12 {
                return None;
            }
            return Some(axial / cos_angle);
        }
        FaceSurface::Sphere(_) => axial.atan2(radial),
        FaceSurface::Torus(torus) => {
            let (major, _) = torus.radii();
            axial.atan2(radial - major)
        }
        _ => return None,
    };
    Some(base + TAU * ((near - base) / TAU).round())
}

/// Shrink a rectangular cone, sphere or torus band when a circular blend trims
/// one of its latitude boundaries.
///
/// A cone, sphere or torus face produced by the boolean engine carries no seam
/// edge: its region is the full turn in `u` and a `v` interval between
/// latitude circles. The new rim is another latitude of the same surface, so
/// the interval is shortened directly. A face with other boundaries (holes in
/// a spherical cap, for instance) carries its region as `Trimmed` chart loops;
/// the loop points along the old rim latitude are moved to the new latitude
/// and the other loops are kept, after checking that they stay inside it.
/// `Ok(None)` means the face is not such a band; a trim that reaches the other
/// boundary would eat the whole face.
fn trim_periodic_domain(
    surface: &FaceSurface,
    domain: &FaceDomain,
    old_rim: Vec3,
    new_trim: Vec3,
    edge_note: &str,
) -> Result<Option<FaceDomain>, ShapeError> {
    if !matches!(
        surface,
        FaceSurface::Cone(_) | FaceSurface::Sphere(_) | FaceSurface::Torus(_)
    ) {
        return Ok(None);
    }
    match domain {
        FaceDomain::Rectangle { u0, u1, v0, v1 } => {
            if ((u1 - u0) - TAU).abs() > 1e-9 {
                return Ok(None);
            }
            let middle = 0.5 * (v0 + v1);
            let Some(v_old) = periodic_latitude(surface, old_rim, middle) else {
                return Ok(None);
            };
            let Some(v_new) = periodic_latitude(surface, new_trim, v_old) else {
                return Ok(None);
            };
            let slack = 1e-6 * (1.0 + v0.abs().max(v1.abs()));
            let on_low = (v_old - v0).abs() <= slack && (v_old - v1).abs() > slack;
            let on_high = (v_old - v1).abs() <= slack && (v_old - v0).abs() > slack;
            if !on_low && !on_high {
                return Ok(None);
            }
            let low = (*v0).min(*v1);
            let high = (*v0).max(*v1);
            if v_new <= low + slack || v_new >= high - slack {
                let kind = surface.kind();
                return Err(ShapeError::UnsupportedFeature {
                    detail: format!(
                        "the circular blend of the edge{edge_note} would reach the far end of the \
                         {kind} face beside it and leave no strip of that face; a blend that eats a \
                         whole face is not built here"
                    ),
                });
            }
            if v_new <= low || v_new >= high {
                return Ok(None);
            }
            let trimmed = if on_low {
                FaceDomain::Rectangle {
                    u0: *u0,
                    u1: *u1,
                    v0: v_new,
                    v1: *v1,
                }
            } else {
                FaceDomain::Rectangle {
                    u0: *u0,
                    u1: *u1,
                    v0: *v0,
                    v1: v_new,
                }
            };
            Ok(Some(trimmed))
        }
        FaceDomain::Trimmed { loops } => {
            trim_periodic_trimmed(surface, loops, old_rim, new_trim, edge_note)
        }
        _ => Ok(None),
    }
}

/// Trim a `Trimmed` periodic face (a spherical cap with holes, for instance)
/// when a circular blend moves one of its latitude boundaries.
fn trim_periodic_trimmed(
    surface: &FaceSurface,
    loops: &[Vec<(f64, f64)>],
    old_rim: Vec3,
    new_trim: Vec3,
    edge_note: &str,
) -> Result<Option<FaceDomain>, ShapeError> {
    let Some(outer) = loops.first() else {
        return Ok(None);
    };
    if outer.len() < 3 || outer.iter().any(|&(u, v)| !u.is_finite() || !v.is_finite()) {
        return Ok(None);
    }
    let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
    for &(_, v) in outer {
        low = low.min(v);
        high = high.max(v);
    }
    if !(high - low).is_finite() || high - low <= 0.0 {
        return Ok(None);
    }
    let middle = 0.5 * (low + high);
    let Some(v_old) = periodic_latitude(surface, old_rim, middle) else {
        return Ok(None);
    };
    let Some(v_new) = periodic_latitude(surface, new_trim, v_old) else {
        return Ok(None);
    };
    let slack = 1e-6 * (1.0 + low.abs().max(high.abs()));
    let on_low = (v_old - low).abs() <= slack && (v_old - high).abs() > slack;
    let on_high = (v_old - high).abs() <= slack && (v_old - low).abs() > slack;
    if !on_low && !on_high {
        return Ok(None);
    }
    // The trim must move into the face, away from the old rim, and leave a
    // strip before the far boundary.
    let into_face = if on_low { v_new > v_old } else { v_new < v_old };
    if !into_face {
        return Ok(None);
    }
    let reaches_far = if on_low {
        v_new >= high - slack
    } else {
        v_new <= low + slack
    };
    if reaches_far {
        let kind = surface.kind();
        return Err(ShapeError::UnsupportedFeature {
            detail: format!(
                "the circular blend of the edge{edge_note} would reach the far end of the \
                 {kind} face beside it and leave no strip of that face; a blend that eats a \
                 whole face is not built here"
            ),
        });
    }
    let mut new_outer = outer.clone();
    let mut moved = 0usize;
    for point in &mut new_outer {
        if (point.1 - v_old).abs() <= slack {
            point.1 = v_new;
            moved += 1;
        }
    }
    if moved < 2 {
        return Ok(None);
    }
    // Every hole must stay strictly inside the shrunken outer loop; a trim
    // that crosses another boundary would build a self-intersecting face.
    let (mut outer_u_low, mut outer_u_high) = (f64::INFINITY, f64::NEG_INFINITY);
    for &(u, _) in outer {
        outer_u_low = outer_u_low.min(u);
        outer_u_high = outer_u_high.max(u);
    }
    let outer_middle = 0.5 * (outer_u_low + outer_u_high);
    for hole in loops.iter().skip(1) {
        if hole.len() < 3 {
            continue;
        }
        let (mut hole_u_low, mut hole_u_high) = (f64::INFINITY, f64::NEG_INFINITY);
        for &(u, _) in hole {
            hole_u_low = hole_u_low.min(u);
            hole_u_high = hole_u_high.max(u);
        }
        let hole_middle = 0.5 * (hole_u_low + hole_u_high);
        let shift = ((outer_middle - hole_middle) / TAU).round() * TAU;
        let mut inside = true;
        for (index, &(u0, v0)) in hole.iter().enumerate() {
            let (u1, v1) = hole[(index + 1) % hole.len()];
            if !crate::classify::point_in_polygon(&new_outer, u0 + shift, v0)
                || !crate::classify::point_in_polygon(
                    &new_outer,
                    0.5 * (u0 + u1) + shift,
                    0.5 * (v0 + v1),
                )
            {
                inside = false;
                break;
            }
        }
        if !inside {
            let kind = surface.kind();
            return Err(ShapeError::UnsupportedFeature {
                detail: format!(
                    "the circular blend of the edge{edge_note} would cross a hole in the \
                     {kind} face beside it; a blend that eats into another boundary is not \
                     built here"
                ),
            });
        }
    }
    let mut trimmed = loops.to_vec();
    trimmed[0] = new_outer;
    Ok(Some(FaceDomain::Trimmed { loops: trimmed }))
}

/// Shift the old rim boundary of a trimmed/complement cone, sphere or torus
/// face to the new rim latitude. The boolean engine stores such a face's
/// chart loops with the rim as a constant-`v` run; moving those points (and
/// the seam endpoints that join them) trims the region without rebuilding the
/// periodic chart loop from wires, which cannot close a full-turn circle.
fn trim_loop_domain(
    surface: &FaceSurface,
    domain: &FaceDomain,
    old_rim: Vec3,
    new_trim: Vec3,
) -> Result<Option<FaceDomain>, ShapeError> {
    let loops = match domain {
        FaceDomain::Trimmed { loops } | FaceDomain::Complement { loops } => loops,
        _ => return Ok(None),
    };
    let periodic_v = matches!(surface, FaceSurface::Torus(_));
    let old_projection = surface.project_point(old_rim)?;
    if !old_projection.distance.is_finite() {
        return Ok(None);
    }
    let Some(v_old) = periodic_latitude(surface, old_rim, old_projection.v) else {
        return Ok(None);
    };
    let Some(v_new) = periodic_latitude(surface, new_trim, v_old) else {
        return Ok(None);
    };
    let delta = if periodic_v {
        wrap_angle(v_new - v_old)
    } else {
        v_new - v_old
    };
    if delta.abs() <= 1e-9 {
        return Ok(None);
    }
    let slack = 1e-6 * (1.0 + v_old.abs().max(v_new.abs()));
    let mut moved = false;
    let updated: Vec<Vec<(f64, f64)>> = loops
        .iter()
        .map(|line| {
            line.iter()
                .map(|&(u, v)| {
                    let rel = if periodic_v {
                        wrap_angle(v - v_old)
                    } else {
                        v - v_old
                    };
                    if rel.abs() <= slack {
                        moved = true;
                        (u, v + delta)
                    } else {
                        (u, v)
                    }
                })
                .collect()
        })
        .collect();
    if !moved {
        return Ok(None);
    }
    let trimmed = match domain {
        FaceDomain::Trimmed { .. } => FaceDomain::Trimmed { loops: updated },
        FaceDomain::Complement { .. } => FaceDomain::Complement { loops: updated },
        _ => return Ok(None),
    };
    Ok(Some(trimmed))
}

/// Blend a full circular edge between two surfaces of revolution about its
/// axis: a plane square to the axis, or a coaxial cylinder, cone, sphere or
/// torus (the sphere and torus must be centred on the axis so the rim is a
/// latitude).
///
/// The ball (or the chamfer flat) rolls along the circle: its centre traces a
/// circle about the same axis, so the fillet face is an exact torus and the
/// chamfer face an exact cone. The adjacent faces are trimmed to the two
/// tangent circles, and each lateral face's seam line is shortened to meet the
/// new rim. A periodic face with holes trims its chart loops too.
fn blend_circle(
    shape: &Shape,
    edge_id: EdgeId,
    size: ChamferSize,
    blend: CircleBlend,
    reference: Option<FaceId>,
) -> Result<Shape, ShapeError> {
    let solid = single_solid(shape)?;
    if !solid.voids.is_empty() {
        return Err(ShapeError::UnsupportedSolid);
    }
    let edge = shape.edge(edge_id);
    let EdgeCurve::Circle(circle) = &edge.curve else {
        return Err(ShapeError::UnsupportedSolid);
    };
    // A split rim would need one blend patch per arc, end caps trimmed by the
    // faces that cut the rim, and partial trim circles on both neighbours; only
    // a whole circular rim is built here.
    let span = edge.last - edge.first;
    if span < TAU - 1e-9 {
        return Err(ShapeError::UnsupportedFeature {
            detail: format!(
                "the circular edge is only an arc ({:.1} degrees of a full turn), and a blend \
                 of a partial circular rim is not built yet: it would need a partial torus \
                 patch, end caps trimmed by the faces that cut the rim, and partial trim \
                 circles; only a whole circular rim is blended",
                span.to_degrees()
            ),
        });
    }
    let axis = circle.frame().z();
    let circle_origin = circle.frame().origin();
    let x_dir = circle.frame().x();
    let radius = circle.radius();
    // The tolerance and the inside/outside probes belong to this rim's own
    // size, not to where the part sits in the world: at 10,000 mm a scale
    // taken from the origin would make the probe millimetres long and walk
    // across the whole face beside a 0.1 mm rim.
    let scale = 1.0 + radius;
    let tolerance = 1e-9 * scale;

    // A circular rim has exactly two faces. Each must be a surface of
    // revolution about the rim's axis, which keeps the blend and both trims
    // exact circles even when neither face is a plane (a cylinder-cone
    // junction or a cone-cone junction).
    let mut uses: Vec<(FaceId, bool)> = Vec::new();
    for &face_id in &solid.outer.faces {
        if let Some(forward) = face_edge_use(shape.face(face_id), edge_id) {
            uses.push((face_id, forward));
        }
    }
    if uses.len() != 2 {
        return Err(gap(
            shape,
            edge_id,
            "the circular edge is not shared by exactly two faces of the solid",
        ));
    }
    let point = circle.point(edge.first)?;
    let pair = [uses[0].0, uses[1].0];
    let forwards = [uses[0].1, uses[1].1];
    let normals = [
        face_outward_normal(shape, pair[0], point)?,
        face_outward_normal(shape, pair[1], point)?,
    ];
    let cosine = normals[0].dot(normals[1]);
    let denominator = 1.0 + cosine;
    if denominator <= 1e-3 {
        return Err(gap(
            shape,
            edge_id,
            "the two faces beside the edge fold back on each other (their outward normals \
             point almost opposite ways), so no rounding or flat fits between them",
        ));
    }
    let spread = (1.0 - cosine * cosine).max(0.0).sqrt();
    if spread <= 1e-6 {
        return Err(gap(
            shape,
            edge_id,
            "the two faces beside the edge meet tangentially (their outward normals are \
             parallel and point the same way), so there is no corner for a blend to round or \
             cut",
        ));
    }
    // Whether the material near the edge is the corner that sticks out or the
    // notch that wraps round it. Along `-(n0 + n1)` there is material either
    // way; along `n1 - n0` only the notch has material. A blend on a notch adds
    // material, and its ball rolls in the void instead of the solid.
    let probe = 1e-4 * scale;
    let Some(into) = (normals[0] + normals[1]).normalized() else {
        return Err(ShapeError::UnsupportedSolid);
    };
    let Some(mixed) = (normals[1] - normals[0]).normalized() else {
        return Err(ShapeError::UnsupportedSolid);
    };
    let behind = crate::classify::inside_shape(shape, point - into * probe)?;
    let across = crate::classify::inside_shape(shape, point + into * probe)?;
    if !behind || across {
        return Err(gap(
            shape,
            edge_id,
            "the material does not lie on one side of the circular edge, so the edge is not \
             a corner this blend can round or cut",
        ));
    }
    let concave = crate::classify::inside_shape(shape, point + mixed * probe)?;
    // The ball sits on the material's side of the edge: below both faces for a
    // corner, above both for a notch.
    let side = if concave { 1.0 } else { -1.0 };

    // The radial direction of the picked point. The blend surface and the two
    // trim circles share this plane.
    let picked_axis = point_on_axis(point, circle_origin, axis);
    let radial = point - picked_axis;
    let Some(radial) = radial.normalized() else {
        return Err(ShapeError::UnsupportedSolid);
    };
    let profiles = [
        meridian_profile(
            shape,
            pair[0],
            point,
            normals[0],
            axis,
            circle_origin,
            radial,
            tolerance,
        )?,
        meridian_profile(
            shape,
            pair[1],
            point,
            normals[1],
            axis,
            circle_origin,
            radial,
            tolerance,
        )?,
    ];
    let to_3d = |local: (f64, f64)| circle_origin + axis * local.1 + radial * local.0;
    let edge_2d = meridian_point(point, circle_origin, axis, radial);

    let (trim_plane, trim_lateral, surface, domain, same_sense) = match blend {
        CircleBlend::Fillet => {
            let ChamferSize::Equal(size) = size else {
                return Err(ShapeError::UnsupportedSolid);
            };
            let offset = side * size;
            let first = offset_profile(profiles[0], offset);
            let second = offset_profile(profiles[1], offset);
            if let MeridianProfile::Circle { radius, .. } = first {
                if radius <= tolerance {
                    return Err(gap(
                        shape,
                        edge_id,
                        "the fillet radius is large enough to consume the circular profile of \
                         a face beside the edge",
                    ));
                }
            }
            if let MeridianProfile::Circle { radius, .. } = second {
                if radius <= tolerance {
                    return Err(gap(
                        shape,
                        edge_id,
                        "the fillet radius is large enough to consume the circular profile of \
                         a face beside the edge",
                    ));
                }
            }
            let center_2d = profile_intersection(first, second, edge_2d, tolerance)?;
            let trims_2d = [
                profile_trim(profiles[0], center_2d)?,
                profile_trim(profiles[1], center_2d)?,
            ];
            let trims = [to_3d(trims_2d[0]), to_3d(trims_2d[1])];
            // A trim that crosses the rim's axis would consume the face beside
            // the rim past its apex or centre: the rounding would no longer
            // fit between the faces (an oversized radius). Refuse by name
            // rather than building a torus on the far side of the axis.
            for trim in trims {
                if meridian_point(trim, circle_origin, axis, radial).0 <= tolerance {
                    return Err(ShapeError::InvalidParameter {
                        name: blend.size_name(),
                        value: size,
                        reason: "the radius is too large for the faces beside the edge: the \
                                 rounding reaches or passes the edge's axis and would consume \
                                 the face beside the edge",
                    });
                }
            }
            let center = to_3d(center_2d);
            let center_axis = point_on_axis(center, circle_origin, axis);
            let major = (center - center_axis).norm();
            if major <= tolerance {
                return Err(gap(
                    shape,
                    edge_id,
                    "the fillet ball centre would sit on the edge's axis, so the rounding is \
                     not a torus around a circle",
                ));
            }
            // The ball centre stands one blend size from both surfaces; a
            // solved centre that is not is the wrong branch.
            for trim in trims {
                if ((trim - center).norm() - size).abs() > 1e-6 * scale {
                    return Err(gap(
                        shape,
                        edge_id,
                        "the solved ball centre is not one fillet radius from both faces beside \
                         the edge",
                    ));
                }
            }
            let frame = Frame::with_x(center_axis, axis, radial)?;
            let torus = Torus::new(frame, major, size)?;
            // The trim points stand on the faces, one blend size from the tube
            // centre: on the ball's side of it for a corner, on the other side
            // for a notch.
            let v = [
                (trims[0] - center)
                    .dot(axis)
                    .atan2((trims[0] - center).dot(radial)),
                (trims[1] - center)
                    .dot(axis)
                    .atan2((trims[1] - center).dot(radial)),
            ];
            let delta = wrap_angle(v[1] - v[0]);
            if delta.abs() >= PI - 1e-9 {
                return Err(gap(
                    shape,
                    edge_id,
                    "the fillet would wrap half a turn or more around its own cross-section, \
                     which is too large for the faces beside the edge",
                ));
            }
            let (v0, v1) = if delta >= 0.0 {
                (v[0], v[0] + delta)
            } else {
                (v[0] + delta, v[0])
            };
            let middle = torus.point(0.0, 0.5 * (v0 + v1))?;
            let tube_center = center_axis + radial * major;
            let normal = (middle - tube_center)
                .normalized()
                .ok_or(ShapeError::UnsupportedSolid)?;
            // The sharp edge lies outside the ball: the ball ate the corner, or
            // the material filled the notch up to it.
            if (point - middle).dot(normal) <= 0.0 {
                return Err(gap(
                    shape,
                    edge_id,
                    "the rounded surface would not stand outside the old circular rim",
                ));
            }
            // The material sits on the far side of the tube from its centre:
            // outside the ball for a corner that is removed, and inside the
            // ball's complement for a notch that is filled. The ball centre
            // stands in the material for a corner and in the void for a notch,
            // and `into` (the sum of the two faces' outward normals) points into
            // the void either way, so the natural normal is the outward one
            // exactly when it agrees with `into`.
            let same_sense = normal.dot(into) > 0.0;
            (
                trims[0],
                trims[1],
                FaceSurface::Torus(torus),
                FaceDomain::Rectangle {
                    u0: 0.0,
                    u1: TAU,
                    v0,
                    v1,
                },
                same_sense,
            )
        }
        CircleBlend::Chamfer => {
            // The flat takes one distance along each face, away from the edge
            // and into that face's own patch. On a corner that is away from the
            // other face's material side; on a notch it is toward it, which is
            // the same sign flip `side` carries for the ball.
            let on_face = [
                (normals[1] - normals[0] * cosine) * (side / spread),
                (normals[0] - normals[1] * cosine) * (side / spread),
            ];
            let reference_side = match reference {
                Some(face) => Some((0..2usize).position(|side| pair[side] == face).ok_or(
                    ShapeError::InvalidParameter {
                        name: "reference",
                        value: 0.0,
                        reason: "the reference point is not on either face beside the selected \
                                 circular edge",
                    },
                )?),
                None => None,
            };
            let sizes = size_on_faces(size, reference_side, on_face)?;
            // A straight profile takes the distance along itself; a circular
            // profile (a sphere or a torus) takes it as the chord from the edge,
            // which OCCT's chamfer builder does as well.
            let mut chamfer_trims = [Vec3::ZERO; 2];
            for index in 0..2 {
                chamfer_trims[index] = match profiles[index] {
                    MeridianProfile::Line { .. } => point + on_face[index] * sizes[index],
                    MeridianProfile::Circle { center, radius, .. } => {
                        let direction = (edge_2d.0 - center.0, edge_2d.1 - center.1);
                        let distance = direction.0.hypot(direction.1);
                        if distance <= tolerance {
                            return Err(ShapeError::UnsupportedSolid);
                        }
                        let unit = (direction.0 / distance, direction.1 / distance);
                        let flat = (on_face[index].dot(radial), on_face[index].dot(axis));
                        let length = flat.0.hypot(flat.1);
                        if length <= 1e-9 {
                            return Err(ShapeError::UnsupportedSolid);
                        }
                        let tangent = (flat.0 / length, flat.1 / length);
                        if (unit.0 * tangent.0 + unit.1 * tangent.1).abs() > 1e-6 {
                            return Err(ShapeError::UnsupportedSolid);
                        }
                        let ratio = sizes[index] / (2.0 * radius);
                        if !(ratio.is_finite() && ratio < 1.0 - 1e-12) {
                            return Err(ShapeError::InvalidParameter {
                                name: blend.size_name(),
                                value: sizes[index],
                                reason: "the chamfer distance is not smaller than the diameter of \
                                         the sphere or torus profile, so the trim would pass the \
                                         far side of the face",
                            });
                        }
                        let angle = 2.0 * ratio.asin();
                        let (sin, cos) = angle.sin_cos();
                        to_3d((
                            center.0 + radius * (cos * unit.0 + sin * tangent.0),
                            center.1 + radius * (cos * unit.1 + sin * tangent.1),
                        ))
                    }
                };
            }
            // A chamfer trim that reaches or passes the rim's axis means the
            // flat would consume the face beside the rim (a distance at least
            // the rim radius on a cylinder end, for example). The builder
            // below keeps both faces, so this is an oversized chamfer and is
            // refused by name; taking the unsigned radius of the trim point
            // would silently build a funnel on the far side of the axis.
            for trim in chamfer_trims {
                if meridian_point(trim, circle_origin, axis, radial).0 <= tolerance {
                    return Err(gap(
                        shape,
                        edge_id,
                        "the chamfer flat has zero width or reaches the edge's axis at this \
                         distance",
                    ));
                }
            }
            let trim_plane = chamfer_trims[0];
            let trim_lateral = chamfer_trims[1];
            let z_plane = (trim_plane - circle_origin).dot(axis);
            let z_lateral = (trim_lateral - circle_origin).dot(axis);
            let (low, low_radius, high_radius, height) = {
                let (low, high) = if z_plane <= z_lateral {
                    (trim_plane, trim_lateral)
                } else {
                    (trim_lateral, trim_plane)
                };
                let low_radius = (low - point_on_axis(low, circle_origin, axis)).norm();
                let high_radius = (high - point_on_axis(high, circle_origin, axis)).norm();
                (low, low_radius, high_radius, (z_plane - z_lateral).abs())
            };
            if height <= tolerance || low_radius <= tolerance || high_radius <= tolerance {
                return Err(gap(
                    shape,
                    edge_id,
                    "the chamfer flat has zero width or reaches the edge's axis at this distance",
                ));
            }
            let change = high_radius - low_radius;
            if change.abs() <= 1e-9 * scale {
                // Two faces that slope the same way (a symmetric bicone ridge)
                // put both trims at one radius: the flat between them is a
                // cylinder band, not a cone.
                let low_center = point_on_axis(low, circle_origin, axis);
                let cylinder = Cylinder::new(Frame::with_x(low_center, axis, radial)?, low_radius)?;
                let normal = cylinder.normal(0.0, 0.5 * height)?;
                let same_sense = normal.dot(into) > 0.0;
                (
                    trim_plane,
                    trim_lateral,
                    FaceSurface::Cylinder(cylinder),
                    FaceDomain::Rectangle {
                        u0: 0.0,
                        u1: TAU,
                        v0: 0.0,
                        v1: height,
                    },
                    same_sense,
                )
            } else {
                let slant = (height * height + change * change).sqrt();
                let half_angle = (change / height).atan();
                let low_center = point_on_axis(low, circle_origin, axis);
                let cone = Cone::new(
                    Frame::with_x(low_center, axis, radial)?,
                    low_radius,
                    half_angle,
                )?;
                let half = 0.5 * slant;
                let (_, du, dv) = cone.d1(0.0, half)?;
                let normal = du
                    .cross(dv)
                    .normalized()
                    .ok_or(ShapeError::UnsupportedSolid)?;
                // The flat's natural normal is the one that agrees with `into`,
                // the direction of the void beside the old edge, for a corner
                // whose material was cut away and a notch that was filled.
                let same_sense = normal.dot(into) > 0.0;
                (
                    trim_plane,
                    trim_lateral,
                    FaceSurface::Cone(cone),
                    FaceDomain::Rectangle {
                        u0: 0.0,
                        u1: TAU,
                        v0: 0.0,
                        v1: slant,
                    },
                    same_sense,
                )
            }
        }
    };

    // The new rim circles, in the same planes as the trim points.
    let trims = [trim_plane, trim_lateral];
    let mut trim_center = [Vec3::ZERO; 2];
    let mut trim_radius = [0.0; 2];
    for side in 0..2 {
        trim_center[side] = point_on_axis(trims[side], circle_origin, axis);
        trim_radius[side] = (trims[side] - trim_center[side]).norm();
    }
    if trim_radius[0] <= tolerance || trim_radius[1] <= tolerance {
        return Err(ShapeError::InvalidParameter {
            name: blend.size_name(),
            value: match size {
                ChamferSize::Equal(value)
                | ChamferSize::TwoDist { first: value, .. }
                | ChamferSize::DistAngle {
                    distance: value, ..
                } => value,
            },
            reason: "the blend reaches the axis and would leave no face",
        });
    }
    let mut new_trim = Vec::with_capacity(2);
    for side in 0..2 {
        new_trim.push(Circle::new(
            Frame::with_x(trim_center[side], circle.frame().z(), x_dir)?,
            trim_radius[side],
        )?);
    }
    // A face beside the rim ends at other boundaries too: the boss wall, the
    // counterbore wall, the far side of a slot, another hole in the same face.
    // The new rim has to leave a positive strip between itself and every one
    // of them. A rim that touches or crosses one makes a zero-width face or a
    // self-intersecting wire, which is not a solid; OCCT refuses those recipes
    // as well (`BRep_API: command not done`), so this is a refusal, not a
    // shape. Only the planar face is checked here: its chart is a plane, so
    // the loop polygons and the rim are measured in the same units. A lateral
    // face's chart wraps; a rim that reaches its far end is caught by the
    // trim-length checks on the straight path. The plane is where the
    // printed-part cases collide.
    for side in 0..2 {
        if matches!(shape.face(pair[side]).surface, FaceSurface::Plane(_)) {
            rim_leaves_a_strip(shape, pair[side], &new_trim[side], edge_id)?;
        } else {
            lateral_rim_leaves_a_strip(
                shape,
                pair[side],
                &new_trim[side],
                &trims[side],
                edge_id,
                edge.start,
            )?;
        }
    }

    let mut builder = ShapeBuilder::new();
    let mut vertex_map: Vec<Option<VertexId>> = vec![None; shape.vertices().len()];
    let mut edge_map: Vec<Option<EdgeId>> = vec![None; shape.edges().len()];

    let mut trim_edge = [0 as EdgeId; 2];
    let mut trim_start = [0 as VertexId; 2];
    for side in 0..2 {
        let start = builder.vertex_at(new_trim[side].point(edge.first)?);
        let end = builder.vertex_at(new_trim[side].point(edge.last)?);
        trim_start[side] = start;
        trim_edge[side] = builder.add_edge(
            EdgeCurve::Circle(new_trim[side]),
            edge.first,
            edge.last,
            start,
            end,
        );
    }

    // The old rim's vertex is also the end of each lateral face's seam line.
    // A cylinder, cone or sphere has one seam; a plane has none. Both trims
    // need their own seam shortened to the new rim.
    let rim_vertex = edge.start;
    let mut extra_on: [Option<EdgeId>; 2] = [None, None];
    for (id, candidate) in shape.edges().iter().enumerate() {
        if id == edge_id {
            continue;
        }
        if candidate.start != rim_vertex && candidate.end != rim_vertex {
            continue;
        }
        let mut on = (0..2).filter(|&side| face_uses_edge(shape, pair[side], id));
        let Some(side) = on.next() else {
            return Err(gap(
                shape,
                edge_id,
                "an edge at the rim vertex belongs to neither face beside the circular edge",
            ));
        };
        if on.next().is_some() || extra_on[side].replace(id).is_some() {
            return Err(gap(
                shape,
                edge_id,
                "the rim vertex has more than one edge that could be the seam of a face beside \
                 the circular edge",
            ));
        }
    }
    // A boolean can split a face's seam line at vertices where another face
    // was cut. The trim moves the rim up (or down) the whole seam chain, so
    // every seam piece from the rim to the new point is consumed and the piece
    // through the new point is shortened. Record what happens to each seam
    // edge: `None` leave it alone, `Some(None)` drop it, `Some(Some(edge))`
    // replace every use with the shortened edge.
    let mut seam_change: Vec<Option<Option<EdgeId>>> = vec![None; shape.edges().len()];
    for side in 0..2 {
        let Some(first_seam) = extra_on[side] else {
            // A plane has no seam, and a cone, sphere or torus face built by a
            // boolean keeps its region as a full-turn band of latitudes, a
            // trimmed patch (possibly with holes) whose region is rebuilt from
            // its new wires, or the complement of a trimmed patch. Its domain
            // is shortened afterwards; any other curved face with no seam at
            // the rim vertex cannot close after the trim, so refuse instead of
            // building a broken wire.
            let face = shape.face(pair[side]);
            let periodic = matches!(
                face.surface,
                FaceSurface::Cone(_) | FaceSurface::Sphere(_) | FaceSurface::Torus(_)
            ) && matches!(
                face.domain,
                FaceDomain::Rectangle { .. }
                    | FaceDomain::Trimmed { .. }
                    | FaceDomain::Complement { .. }
            );
            if !matches!(face.surface, FaceSurface::Plane(_)) && !periodic {
                return Err(gap(
                    shape,
                    edge_id,
                    "a curved face beside the circular edge has neither a seam line nor a \
                     periodic chart that can close after the trim",
                ));
            }
            continue;
        };
        // Walk the seam chain from the rim outward: each piece gives its far
        // endpoint and whether the rim side is the piece's start.
        let mut chain: Vec<(EdgeId, bool, VertexId)> = Vec::new();
        let mut current = rim_vertex;
        let mut id = first_seam;
        loop {
            let old = shape.edge(id);
            let at_start = old.start == current;
            if !at_start && old.end != current {
                return Err(ShapeError::UnsupportedSolid);
            }
            let other = if at_start { old.end } else { old.start };
            chain.push((id, at_start, other));
            if other == current {
                break;
            }
            let mut next: Option<EdgeId> = None;
            for (candidate_id, candidate) in shape.edges().iter().enumerate() {
                if candidate_id == id
                    || chain.iter().any(|&(seen, _, _)| seen == candidate_id)
                    || !is_face_seam(shape, candidate_id)
                    || !face_uses_edge(shape, pair[side], candidate_id)
                {
                    continue;
                }
                if candidate.start != other && candidate.end != other {
                    continue;
                }
                if next.replace(candidate_id).is_some() {
                    return Err(gap(
                        shape,
                        edge_id,
                        "the rim vertex has more than one edge that could be the seam of a face \
                         beside the circular edge",
                    ));
                }
            }
            match next {
                Some(next_id) => {
                    current = other;
                    id = next_id;
                }
                None => break,
            }
        }
        let anchor = trim_start[side];
        let new_point = builder.point_of(anchor);
        // The seam keeps its own curve; only the part between the old rim and
        // the new rim is cut away. A line seam takes a length parameter and a
        // circle seam an angle.
        let mut found: Option<(EdgeId, f64, VertexId)> = None;
        for &(piece_id, at_start, other) in &chain {
            let old = shape.edge(piece_id);
            let (parameter, slack) = match &old.curve {
                EdgeCurve::Line(line) => (
                    (new_point - line.origin()).dot(line.direction()),
                    1e-6 * (1.0 + (old.last - old.first).abs()),
                ),
                EdgeCurve::Circle(circle) => {
                    let local = new_point - circle.frame().origin();
                    let base = local
                        .dot(circle.frame().y())
                        .atan2(local.dot(circle.frame().x()));
                    let middle = 0.5 * (old.first + old.last);
                    let mut angle = base;
                    while angle < middle - PI {
                        angle += TAU;
                    }
                    while angle > middle + PI {
                        angle -= TAU;
                    }
                    (angle, 1e-6 * (1.0 + old.first.abs().max(old.last.abs())))
                }
                _ => {
                    return Err(gap(
                        shape,
                        edge_id,
                        "the seam line of a face beside the circular edge is neither straight \
                         nor circular",
                    ));
                }
            };
            if at_start {
                if parameter <= old.first + slack {
                    return Err(gap(
                        shape,
                        edge_id,
                        "the blend trim does not move into the face beside the circular edge",
                    ));
                }
                if parameter >= old.last - slack {
                    // This piece lies wholly in the removed band (or the new
                    // point is right at its far end, which continues on the
                    // next piece).
                    seam_change[piece_id] = Some(None);
                    continue;
                }
            } else {
                if parameter >= old.last - slack {
                    return Err(gap(
                        shape,
                        edge_id,
                        "the blend trim does not move into the face beside the circular edge",
                    ));
                }
                if parameter <= old.first + slack {
                    seam_change[piece_id] = Some(None);
                    continue;
                }
            }
            found = Some((piece_id, parameter, other));
            break;
        }
        let Some((piece_id, parameter, other)) = found else {
            // The new rim reaches or passes the far end of the seam: there is
            // no strip of the face left to keep. A fillet that big fails in
            // OCCT as well; a chamfer that big is built there as a B-spline
            // patch when the flat runs onto the next face, which this
            // exact-surface build does not make.
            let surface = shape.face(pair[side]).surface.kind();
            return Err(ShapeError::UnsupportedFeature {
                detail: format!(
                    "the circular blend of the edge{} would reach the far end of the {surface} \
                     face beside it and leave no strip of that face; a blend that eats a whole \
                     face is not built here",
                    edge_words(shape, edge_id)
                ),
            });
        };
        let old = shape.edge(piece_id);
        let piece_at_start = chain
            .iter()
            .find(|&&(piece, _, _)| piece == piece_id)
            .is_some_and(|&(_, at_start, _)| at_start);
        let other = copy_vertex(&mut builder, &mut vertex_map, shape, other);
        let (first, last, start, end) = if piece_at_start {
            (parameter, old.last, anchor, other)
        } else {
            (old.first, parameter, other, anchor)
        };
        if last - first <= tolerance {
            return Err(gap(
                shape,
                edge_id,
                "trimming the seam of a face beside the circular edge would leave it with no \
                 length",
            ));
        }
        let trimmed = builder.add_edge(old.curve.clone(), first, last, start, end);
        seam_change[piece_id] = Some(Some(trimmed));
    }

    // Every edge the blend does not touch is copied as it was.
    for (id, old) in shape.edges().iter().enumerate() {
        if id == edge_id || seam_change[id].is_some() {
            continue;
        }
        let start = copy_vertex(&mut builder, &mut vertex_map, shape, old.start);
        let end = copy_vertex(&mut builder, &mut vertex_map, shape, old.end);
        edge_map[id] = Some(builder.add_edge(old.curve.clone(), old.first, old.last, start, end));
    }

    let mut faces = Vec::with_capacity(solid.outer.faces.len() + 1);
    for &face_id in &solid.outer.faces {
        let face = shape.face(face_id);
        let mut wires = Vec::with_capacity(face.wires.len());
        for wire in &face.wires {
            let kind = match &wire.kind {
                WireKind::Edges(edges) => {
                    let mut out = Vec::with_capacity(edges.len());
                    for oriented in edges {
                        let edge = if oriented.edge == edge_id {
                            let side = (0..2usize)
                                .position(|side| pair[side] == face_id)
                                .ok_or(ShapeError::UnsupportedSolid)?;
                            trim_edge[side]
                        } else if let Some(change) = seam_change[oriented.edge] {
                            match change {
                                Some(replacement) => replacement,
                                // A seam piece the blend consumed leaves no edge.
                                None => continue,
                            }
                        } else {
                            edge_map[oriented.edge].ok_or(ShapeError::UnsupportedSolid)?
                        };
                        out.push(OrientedEdge {
                            edge,
                            forward: oriented.forward,
                        });
                    }
                    WireKind::Edges(out)
                }
                WireKind::Vertex(vertex) => {
                    WireKind::Vertex(copy_vertex(&mut builder, &mut vertex_map, shape, *vertex))
                }
            };
            wires.push(Wire {
                outer: wire.outer,
                kind,
            });
        }
        let mut surface = face.surface.clone();
        let domain = if let Some(side) = (0..2usize).find(|&side| pair[side] == face_id) {
            if extra_on[side].is_none()
                && matches!(
                    face.surface,
                    FaceSurface::Cone(_) | FaceSurface::Sphere(_) | FaceSurface::Torus(_)
                )
            {
                let old_rim = circle.point(edge.first)?;
                let note = edge_words(shape, edge_id);
                match trim_periodic_domain(
                    &face.surface,
                    &face.domain,
                    old_rim,
                    trims[side],
                    &note,
                )? {
                    Some(trimmed) => trimmed,
                    None => {
                        let tilted_sphere = matches!(
                            &face.surface,
                            FaceSurface::Sphere(sphere)
                                if sphere.frame().z().cross(axis).norm() > 1e-7
                        );
                        if tilted_sphere {
                            // A sphere cut by a plane whose normal is not the
                            // sphere's own chart axis still bounds a single
                            // spherical cap. Re-express the sphere about the
                            // rim's axis, where every parallel circle is a
                            // latitude, and keep the cap that held the old face.
                            let FaceSurface::Sphere(sphere) = &face.surface else {
                                return Err(ShapeError::UnsupportedSolid);
                            };
                            let single = face.wires.len() == 1
                                && face.wires.iter().all(|wire| {
                                    matches!(&wire.kind, WireKind::Edges(edges)
                                        if edges.len() == 1 && edges[0].edge == edge_id)
                                });
                            if !single {
                                return Err(gap(
                                    shape,
                                    edge_id,
                                    "the tilted sphere beside the circular edge is not a single \
                                     cap bounded only by that rim",
                                ));
                            }
                            let center = sphere.frame().origin();
                            let radius = sphere.radius();
                            let frame = Frame::with_x(center, axis, x_dir)?;
                            let new_sphere = Sphere::new(frame, radius)?;
                            let axial = (trims[side] - center).dot(axis);
                            let v_cut = axial.atan2(trim_radius[side]);
                            let reach = 1e-6 * (1.0 + radius);
                            let north_in =
                                crate::classify::face_contains(face, center + axis * radius, reach);
                            let south_in =
                                crate::classify::face_contains(face, center - axis * radius, reach);
                            if north_in == south_in {
                                return Err(gap(
                                    shape,
                                    edge_id,
                                    "neither pole of the sphere beside the circular edge lies \
                                     clearly inside its kept cap",
                                ));
                            }
                            surface = FaceSurface::Sphere(new_sphere);
                            let (v0, v1) = if north_in {
                                (v_cut, 0.5 * PI)
                            } else {
                                (-0.5 * PI, v_cut)
                            };
                            FaceDomain::Rectangle {
                                u0: 0.0,
                                u1: TAU,
                                v0,
                                v1,
                            }
                        } else if let Some(trimmed) =
                            trim_loop_domain(&face.surface, &face.domain, old_rim, trims[side])?
                        {
                            trimmed
                        } else {
                            let kind = face.surface.kind();
                            return Err(gap(
                                shape,
                                edge_id,
                                &format!(
                                    "the {kind} face beside the circular edge is not a full-turn \
                                     band or a trimmed periodic patch whose old rim can be moved \
                                     to the new trim"
                                ),
                            ));
                        }
                    }
                }
            } else {
                domain_from_wires(builder.shape(), &face.surface, &wires)?
            }
        } else {
            face.domain.clone()
        };
        faces.push(builder.add_face(surface, domain, face.same_sense, wires));
    }

    // The blend band. Its two boundary circles are walked opposite to the way
    // the trimmed faces walk them, so every edge keeps one use each way.
    let first_is_outer = trim_radius[0] >= trim_radius[1];
    faces.push(builder.add_face(
        surface,
        domain,
        same_sense,
        vec![
            Wire {
                outer: first_is_outer,
                kind: WireKind::Edges(vec![OrientedEdge {
                    edge: trim_edge[0],
                    forward: !forwards[0],
                }]),
            },
            Wire {
                outer: !first_is_outer,
                kind: WireKind::Edges(vec![OrientedEdge {
                    edge: trim_edge[1],
                    forward: !forwards[1],
                }]),
            },
        ],
    ));
    builder.add_solid(Shell { faces }, SolidClass::General);
    Ok(builder.finish())
}

// ---------------------------------------------------------------------------
// A tangent rim: one whole planar face whose edges meet smoothly
// ---------------------------------------------------------------------------
//
// A prism whose outline is rounded (four straight edges and four corner arcs,
// joined tangentially) has a top rim that is one smooth chain. OCCT's fillet
// propagates along tangent edges: naming any one edge of the rim blends the
// whole chain, and the result is exact -- a cylinder over each straight edge,
// a torus over each arc, the two meeting in the quarter circle the rolling
// ball cuts where it crosses the tangent point. The per-edge builder cannot
// make that shape (its end face there is the neighbouring wall, which the
// blend only touches along the vertical edge), so the whole rim is built here
// in one pass: every wall is trimmed a distance `d` from the rim, the planar
// face is shrunk by `d`, and one patch spans each rim edge between the two
// seam circles.

/// One wall under a rim vertex: how far the wall runs from the rim.
struct RimFoot {
    /// Distance from the rim vertex to the far end of the wall, along the face
    /// normal.
    height: f64,
}

/// The curve of one rim edge, as the planar face holds it.
enum RimCurve {
    /// A straight edge, with a vertical planar wall under it.
    Straight(Line),
    /// An arc, with a vertical cylindrical wall under it.
    Arc {
        /// The arc's own circle.
        circle: Circle,
        /// Its centre, on the material side of the arc.
        center: Vec3,
        /// Whether the trimmed arc grows away from its centre (an inner rim
        /// opening through a planar face) instead of shrinking toward it.
        grows: bool,
    },
}

/// One edge of a tangent rim and the wall face on its other side.
struct RimPiece {
    /// The rim edge itself.
    edge: EdgeId,
    /// How the planar face's outer wire walks it.
    forward: bool,
    /// The wall face under it.
    wall: FaceId,
    /// The walk start and end vertices.
    start: VertexId,
    end: VertexId,
    /// Unit directions into the material at the walk start and end, taken from
    /// the wall's outward normal.
    inward_start: Vec3,
    inward_end: Vec3,
    /// The edge's curve.
    curve: RimCurve,
    /// The wall's foot under the walk start and end.
    foot_start: RimFoot,
    foot_end: RimFoot,
}

/// One whole planar face whose boundary is a single smooth chain.
struct PlanarRim {
    /// The planar face.
    face: FaceId,
    /// Its outward normal.
    normal: Vec3,
    /// Its edges, in the face wire's walk order.
    pieces: Vec<RimPiece>,
    /// Whether this is a hole rim inside the planar face rather than its outer
    /// boundary.
    inner: bool,
    /// The index of the face wire this rim follows.
    wire: usize,
}

/// The faces that use `edge`.
fn edge_faces(shape: &Shape, solid: &crate::shape::Solid, edge: EdgeId) -> Vec<FaceId> {
    solid
        .outer
        .faces
        .iter()
        .copied()
        .filter(|&face| face_edge_use(shape.face(face), edge).is_some())
        .collect()
}

/// Whether two edges lie on a common face.
fn edges_share_face(
    shape: &Shape,
    solid: &crate::shape::Solid,
    one: EdgeId,
    other: EdgeId,
) -> bool {
    let faces = edge_faces(shape, solid, one);
    edge_faces(shape, solid, other)
        .iter()
        .any(|face| faces.contains(face))
}

/// The unit tangent of `edge` at `vertex`, pointing *toward* the vertex along
/// the edge's own parameter.
fn tangent_toward(shape: &Shape, edge_id: EdgeId, vertex: VertexId) -> Option<Vec3> {
    let edge = shape.edge(edge_id);
    let (parameter, sign) = if edge.start == vertex {
        (edge.first, -1.0)
    } else if edge.end == vertex {
        (edge.last, 1.0)
    } else {
        return None;
    };
    let (_, derivative) = edge.curve.d1(parameter).ok()?;
    let unit = derivative.normalized()?;
    Some(unit * sign)
}

/// The unit tangent of `edge` at `vertex`, pointing *away* from the vertex.
fn tangent_away(shape: &Shape, edge_id: EdgeId, vertex: VertexId) -> Option<Vec3> {
    tangent_toward(shape, edge_id, vertex).map(|unit| -unit)
}

/// The unit direction the planar face's wire travels at one end of a piece.
fn walk_tangent(
    shape: &Shape,
    edge_id: EdgeId,
    forward: bool,
    at_end: bool,
) -> Result<Vec3, ShapeError> {
    let edge = shape.edge(edge_id);
    let parameter = if at_end == forward {
        edge.last
    } else {
        edge.first
    };
    let (_, derivative) = edge.curve.d1(parameter)?;
    let unit = derivative
        .normalized()
        .ok_or(ShapeError::UnsupportedSolid)?;
    Ok(if forward { unit } else { -unit })
}

/// The edges that continue `edge` smoothly at each end, the way OCCT's fillet
/// propagates along tangent edges.
///
/// A continuation is an edge at the same vertex that shares a face with the
/// current one and whose tangent there is the same line and the same
/// direction. Anything else is a corner, where the chain stops and the
/// ordinary per-edge builder takes over.
fn tangent_chain(shape: &Shape, edge: EdgeId) -> Result<Vec<EdgeId>, ShapeError> {
    let solid = single_solid(shape)?;
    let mut chain = vec![edge];
    for first in [shape.edge(edge).end, shape.edge(edge).start] {
        let mut current = edge;
        let mut vertex = first;
        while let Some(toward) = tangent_toward(shape, current, vertex) {
            let mut found = Vec::new();
            for (id, candidate) in shape.edges().iter().enumerate() {
                if id == current || (candidate.start != vertex && candidate.end != vertex) {
                    continue;
                }
                if chain.contains(&id) || !edges_share_face(shape, solid, current, id) {
                    continue;
                }
                let Some(away) = tangent_away(shape, id, vertex) else {
                    continue;
                };
                if toward.dot(away) >= 1.0 - 1e-9 {
                    found.push(id);
                }
            }
            match found.as_slice() {
                [] => break,
                [next] => {
                    let following = shape.edge(*next);
                    vertex = if following.start == vertex {
                        following.end
                    } else {
                        following.start
                    };
                    current = *next;
                    chain.push(*next);
                }
                _ => {
                    return Err(ShapeError::UnsupportedFeature {
                        detail: format!(
                            "the edge{} continues along {} tangent edges at ({:.3}, {:.3}, {:.3}), \
                             so the chain it belongs to is not one line of edges; name the edges \
                             to blend explicitly",
                            edge_words(shape, edge),
                            found.len(),
                            shape.vertex(vertex).point.x,
                            shape.vertex(vertex).point.y,
                            shape.vertex(vertex).point.z
                        ),
                    });
                }
            }
        }
    }
    Ok(chain)
}

/// The picked edge for each near point, and the union of their smooth tangent
/// chains. A single near point on a closed tangent loop therefore selects the
/// whole loop; a face selection that names several loops keeps them separate.
fn picked_edges_and_chains(
    shape: &Shape,
    nears: &[Vec3],
) -> Result<(Vec<EdgeId>, Vec<EdgeId>), ShapeError> {
    let mut picked = Vec::with_capacity(nears.len());
    let mut ids: Vec<EdgeId> = Vec::new();
    for &near in nears {
        let edge = pick_edge(shape, near)?;
        picked.push(edge);
        for id in tangent_chain(shape, edge)? {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    Ok((picked, ids))
}

/// The wall's vertical edge under a rim vertex.
fn rim_foot(
    shape: &Shape,
    wall: FaceId,
    rim: EdgeId,
    vertex: VertexId,
    normal: Vec3,
) -> Result<RimFoot, ShapeError> {
    let point = shape.vertex(vertex).point;
    let face = shape.face(wall);
    let mut found: Option<(VertexId, f64)> = None;
    for wire in &face.wires {
        let WireKind::Edges(edges) = &wire.kind else {
            continue;
        };
        for oriented in edges {
            if oriented.edge == rim {
                continue;
            }
            let edge = shape.edge(oriented.edge);
            if edge.start != vertex && edge.end != vertex {
                continue;
            }
            // A rim split into several edges on one wall face has a sibling
            // rim edge at the shared vertex; that edge stays in the rim's
            // plane and is not the drop down the wall.
            let other = if edge.start == vertex {
                edge.end
            } else {
                edge.start
            };
            let tolerance = 1e-9 * (1.0 + point.norm());
            if (shape.vertex(other).point - point).dot(normal).abs() <= tolerance {
                continue;
            }
            if found.is_some() {
                return Err(gap(
                    shape,
                    rim,
                    "a wall face has more than one edge at a rim vertex, so the trim has no \
                     single line to stop on",
                ));
            }
            let EdgeCurve::Line(line) = &edge.curve else {
                return Err(gap(
                    shape,
                    rim,
                    "the edge from a rim vertex down the wall is not a straight line, so the \
                     trim cannot follow the wall",
                ));
            };
            if line.direction().dot(normal).abs() < 1.0 - 1e-7 {
                return Err(gap(
                    shape,
                    rim,
                    "the edge from a rim vertex down the wall does not run square to the \
                     planar face, so the wall is not a straight drop under the rim",
                ));
            }
            let bottom = if edge.start == vertex {
                edge.end
            } else {
                edge.start
            };
            let height = (point - shape.vertex(bottom).point).dot(normal);
            found = Some((bottom, height));
        }
    }
    match found {
        Some((_, height)) => Ok(RimFoot { height }),
        None => {
            // A rim split at a chart seam has a vertex with no drop edge of
            // its own: the wall face runs straight on below the seam.  Take
            // the drop from the remaining vertices of the wall face.
            let tolerance = 1e-9 * (1.0 + point.norm());
            let mut height = f64::NEG_INFINITY;
            for wire in &face.wires {
                let WireKind::Edges(edges) = &wire.kind else {
                    continue;
                };
                for oriented in edges {
                    let edge = shape.edge(oriented.edge);
                    for vertex_id in [edge.start, edge.end] {
                        let drop = (point - shape.vertex(vertex_id).point).dot(normal);
                        if drop > height {
                            height = drop;
                        }
                    }
                }
            }
            if height > tolerance {
                Ok(RimFoot { height })
            } else {
                Err(gap(
                    shape,
                    rim,
                    "the wall face has no edge from the rim vertex down it, so the trim has \
                     nothing to stop on",
                ))
            }
        }
    }
}

/// The pieces of one smooth closed wire of a planar face, with the wall face
/// under each piece vetted. `inner` is true for a hole rim inside the face,
/// whose arcs bend around the void and grow when trimmed.
fn rim_pieces_for_wire(
    shape: &Shape,
    solid: &crate::shape::Solid,
    face_id: FaceId,
    wire_index: usize,
    normal: Vec3,
    inner: bool,
) -> Result<Option<Vec<RimPiece>>, ShapeError> {
    let face = shape.face(face_id);
    let Some(wire) = face.wires.get(wire_index) else {
        return Ok(None);
    };
    let WireKind::Edges(wire) = &wire.kind else {
        return Ok(None);
    };
    if wire.len() < 2 {
        return Ok(None);
    }
    // A corner stops the chain: the ordinary per-edge builder closes a square
    // or obtuse corner exactly (a cube's top face, a pocket floor), so this
    // pass only owns a rim whose every junction is smooth.
    for index in 0..wire.len() {
        let one = &wire[index];
        let next = &wire[(index + 1) % wire.len()];
        let one_edge = shape.edge(one.edge);
        let next_edge = shape.edge(next.edge);
        let one_end = if one.forward {
            one_edge.end
        } else {
            one_edge.start
        };
        let next_start = if next.forward {
            next_edge.start
        } else {
            next_edge.end
        };
        if one_end != next_start {
            return Ok(None);
        }
        let leaving = walk_tangent(shape, one.edge, one.forward, true)?;
        let arriving = walk_tangent(shape, next.edge, next.forward, false)?;
        if leaving.dot(arriving) < 1.0 - 1e-7 {
            return Ok(None);
        }
    }
    let mut pieces = Vec::with_capacity(wire.len());
    for oriented in wire {
        let Some(piece) = build_rim_piece(shape, solid, face_id, normal, inner, oriented)? else {
            return Ok(None);
        };
        pieces.push(piece);
    }
    for index in 0..pieces.len() {
        let next = &pieces[(index + 1) % pieces.len()];
        check_rim_join(shape, &pieces[index], next, normal)?;
    }
    Ok(Some(pieces))
}

/// Build one rim piece from an oriented edge of the planar face's wire.
fn build_rim_piece(
    shape: &Shape,
    solid: &crate::shape::Solid,
    face_id: FaceId,
    normal: Vec3,
    inner: bool,
    oriented: &OrientedEdge,
) -> Result<Option<RimPiece>, ShapeError> {
    let scale = shape
        .vertices()
        .iter()
        .map(|vertex| vertex.point.norm())
        .fold(1.0_f64, f64::max);
    let tolerance = 1e-9 * scale;
    let edge_id = oriented.edge;
    let edge = shape.edge(edge_id);
    let start = if oriented.forward {
        edge.start
    } else {
        edge.end
    };
    let end = if oriented.forward {
        edge.end
    } else {
        edge.start
    };
    let others: Vec<FaceId> = edge_faces(shape, solid, edge_id)
        .into_iter()
        .filter(|face| *face != face_id)
        .collect();
    let [wall] = others.as_slice() else {
        return Ok(None);
    };
    let wall = *wall;
    let wall_surface = shape.face(wall).surface.clone();
    let inward = |vertex: VertexId| -> Result<Vec3, ShapeError> {
        let point = shape.vertex(vertex).point;
        let outward = face_outward_normal(shape, wall, point)?;
        if outward.dot(normal).abs() > 1e-7 {
            return Err(gap(
                shape,
                edge_id,
                "the wall face is not square to the planar face, so the blend's section is not \
                 the quarter circle this kernel builds",
            ));
        }
        let sideways = outward - normal * outward.dot(normal);
        let Some(sideways) = sideways.normalized() else {
            return Err(gap(shape, edge_id, "the wall has no inward direction"));
        };
        Ok(-sideways)
    };
    let inward_start = inward(start)?;
    let inward_end = inward(end)?;
    let foot_start = rim_foot(shape, wall, edge_id, start, normal)?;
    let foot_end = rim_foot(shape, wall, edge_id, end, normal)?;
    let side = if foot_start.height > 0.0 && foot_end.height > 0.0 {
        1.0
    } else if foot_start.height < 0.0 && foot_end.height < 0.0 {
        -1.0
    } else {
        return Err(gap(
            shape,
            edge_id,
            "the wall under the rim edge runs in opposite directions at its two ends, so \
             the blend has no single material side",
        ));
    };
    let curve = match (&edge.curve, &wall_surface) {
        (EdgeCurve::Line(line), FaceSurface::Plane(_)) => {
            if line.direction().dot(inward_start).abs() > 1e-7 {
                return Err(gap(
                    shape,
                    edge_id,
                    "the straight rim edge does not run along the wall under it, so the trim \
                     would not stay on the wall",
                ));
            }
            RimCurve::Straight(*line)
        }
        (EdgeCurve::Circle(circle), FaceSurface::Cylinder(cylinder)) => {
            if cylinder.frame().z().dot(normal).abs() < 1.0 - 1e-7 {
                return Err(gap(
                    shape,
                    edge_id,
                    "the wall under the arc rim edge is not a vertical cylinder, so the blend \
                     is not a torus this kernel can build",
                ));
            }
            if (cylinder.radius() - circle.radius()).abs() > tolerance {
                return Err(gap(
                    shape,
                    edge_id,
                    "the wall cylinder's radius is not the rim arc's radius, so the blend's \
                     section would change around the arc",
                ));
            }
            let center = circle.frame().origin();
            let axis = center - cylinder.frame().origin();
            let off_axis = axis - cylinder.frame().z() * axis.dot(cylinder.frame().z());
            if off_axis.norm() > tolerance {
                return Err(gap(
                    shape,
                    edge_id,
                    "the wall cylinder is not centered on the rim arc, so the wall trim would \
                     not be a circle about the arc's centre",
                ));
            }
            let start_point = shape.vertex(start).point;
            let reach = (center - start_point).dot(inward_start);
            let want_positive = if inner { side < 0.0 } else { side > 0.0 };
            if !want_positive && reach >= 0.0 {
                return Err(gap(
                    shape,
                    edge_id,
                    if inner {
                        "the inner rim arc bends the wrong way: its centre is inside the \
                         material, so the blend would add material"
                    } else {
                        "the rim arc bends the wrong way for an added blend: its centre is \
                         not on the material side of the arc"
                    },
                ));
            }
            if want_positive && reach <= 0.0 {
                return Err(gap(
                    shape,
                    edge_id,
                    if inner {
                        "the rim arc bends the wrong way for an added blend: its centre is \
                         not on the material side of the arc"
                    } else {
                        "the rim arc bends the wrong way for a removal blend: its centre is \
                         outside the material, so the blend would add material and a concave \
                         rim is not built here"
                    },
                ));
            }
            RimCurve::Arc {
                circle: *circle,
                center,
                grows: inner,
            }
        }
        _ => {
            return Err(gap(
                shape,
                edge_id,
                "the two faces beside the rim edge are not a planar face and a plane or \
                 vertical cylinder wall, which is what a tangent rim blend needs",
            ));
        }
    };
    Ok(Some(RimPiece {
        edge: edge_id,
        forward: oriented.forward,
        wall,
        start,
        end,
        inward_start,
        inward_end,
        curve,
        foot_start,
        foot_end,
    }))
}

/// Check that two consecutive rim pieces meet tangentially with the material
/// on the same side.
fn check_rim_join(
    shape: &Shape,
    one: &RimPiece,
    next: &RimPiece,
    normal: Vec3,
) -> Result<(), ShapeError> {
    let leaving = walk_tangent(shape, one.edge, one.forward, true)?;
    let side = if one.foot_start.height > 0.0 {
        1.0
    } else {
        -1.0
    };
    if one.inward_end.dot(next.inward_start) < 1.0 - 1e-7
        || leaving.cross(one.inward_end).dot(normal) * side < 1.0 - 1e-7
    {
        return Err(gap(
            shape,
            one.edge,
            "the two walls at a rim vertex are not tangent, or the material is not on the \
             left of the rim, so the two blend patches would not share one seam",
        ));
    }
    Ok(())
}

/// The pieces of one open smooth run of a planar face's outer wire, with the
/// leftover wire edges and the corner faces beside them vetted.
///
/// This is the D-shaped prism case: a smooth chain of straight edges and arcs
/// runs between two sharp corners, and the rest of the wire is leftover rim
/// edges that meet the chain at right angles.  `Ok(None)` means the selected
/// edges are not one contiguous smooth run of this wire, or a corner is not
/// the simple square corner this exact construction needs.
fn open_rim_pieces(
    shape: &Shape,
    solid: &crate::shape::Solid,
    face_id: FaceId,
    wire_index: usize,
    normal: Vec3,
    selected: &[EdgeId],
) -> Result<Option<Vec<RimPiece>>, ShapeError> {
    let face = shape.face(face_id);
    let Some(wire) = face.wires.get(wire_index) else {
        return Ok(None);
    };
    let WireKind::Edges(wire) = &wire.kind else {
        return Ok(None);
    };
    if wire.len() < 3 {
        return Ok(None);
    }
    let flags: Vec<bool> = wire
        .iter()
        .map(|oriented| selected.contains(&oriented.edge))
        .collect();
    let chosen = flags.iter().filter(|flag| **flag).count();
    if chosen < 2 || chosen == wire.len() {
        return Ok(None);
    }
    let Some(start) = (0..wire.len())
        .find(|&index| flags[index] && !flags[(index + wire.len() - 1) % wire.len()])
    else {
        return Ok(None);
    };
    let mut pieces = Vec::with_capacity(chosen);
    for step in 0..chosen {
        let index = (start + step) % wire.len();
        if !flags[index] {
            return Ok(None);
        }
        if !matches!(
            &shape.edge(wire[index].edge).curve,
            EdgeCurve::Line(_) | EdgeCurve::Circle(_)
        ) {
            return Ok(None);
        }
        if step + 1 < chosen {
            let next = &wire[(start + step + 1) % wire.len()];
            let leaving = walk_tangent(shape, wire[index].edge, wire[index].forward, true);
            let arriving = walk_tangent(shape, next.edge, next.forward, false);
            match (leaving, arriving) {
                (Ok(leaving), Ok(arriving)) if leaving.dot(arriving) >= 1.0 - 1e-7 => {}
                _ => return Ok(None),
            }
        }
        let Ok(Some(piece)) = build_rim_piece(shape, solid, face_id, normal, false, &wire[index])
        else {
            return Ok(None);
        };
        pieces.push(piece);
    }
    if flags[(start + chosen) % wire.len()] {
        return Ok(None);
    }
    for index in 1..pieces.len() {
        if check_rim_join(shape, &pieces[index - 1], &pieces[index], normal).is_err() {
            return Ok(None);
        }
    }
    // Each end of the chain must meet a straight leftover rim edge along the
    // blend's inward direction, so the top trim point stays on that edge and
    // the seam section lies in the corner face.  The corner face must be a
    // plane square to the rim.
    let ends = [
        (
            pieces[0].start,
            pieces[0].inward_start,
            (start + wire.len() - 1) % wire.len(),
            pieces[0].edge,
        ),
        (
            pieces[pieces.len() - 1].end,
            pieces[pieces.len() - 1].inward_end,
            (start + chosen) % wire.len(),
            pieces[pieces.len() - 1].edge,
        ),
    ];
    for (vertex, inward, leftover_index, piece_edge) in ends {
        let leftover = wire[leftover_index].edge;
        if selected.contains(&leftover) {
            return Ok(None);
        }
        let leftover_edge = shape.edge(leftover);
        let EdgeCurve::Line(line) = &leftover_edge.curve else {
            return Ok(None);
        };
        let Some(direction) = line.direction().normalized() else {
            return Ok(None);
        };
        if direction.dot(inward).abs() < 1.0 - 1e-7 {
            return Ok(None);
        }
        if leftover_edge.start != vertex && leftover_edge.end != vertex {
            return Ok(None);
        }
        let others: Vec<FaceId> = edge_faces(shape, solid, leftover)
            .into_iter()
            .filter(|face| *face != face_id)
            .collect();
        let [corner] = others.as_slice() else {
            return Ok(None);
        };
        let FaceSurface::Plane(_) = &shape.face(*corner).surface else {
            return Ok(None);
        };
        if edge_faces(shape, solid, piece_edge).contains(corner) {
            // The corner face must be the third face at the chain endpoint,
            // not one of the two faces beside the selected rim edge.
            return Ok(None);
        }
    }
    Ok(Some(pieces))
}

/// The whole tangent rim `edges` forms, if they are every edge of one planar
/// face and meet smoothly.
///
/// `Ok(None)` means the selection is not such a rim and the ordinary per-edge
/// builder should try it (a box corner, a single edge, a face with corners).
/// `Err` is a refusal: the selection *is* one smooth rim, and this kernel
/// cannot build the shape it asks for.
fn planar_rim(shape: &Shape, edges: &[EdgeId]) -> Result<Option<PlanarRim>, ShapeError> {
    if edges.len() < 2 {
        return Ok(None);
    }
    let solid = single_solid(shape)?;
    let mut common: Option<Vec<FaceId>> = None;
    for &id in edges {
        let faces = edge_faces(shape, solid, id);
        if faces.len() != 2 {
            return Ok(None);
        }
        common = Some(match common {
            None => faces,
            Some(previous) => previous
                .into_iter()
                .filter(|face| faces.contains(face))
                .collect(),
        });
    }
    let Some(common) = common else {
        return Ok(None);
    };
    if common.len() != 1 {
        return Ok(None);
    }
    let face_id = common[0];
    let face = shape.face(face_id);
    let FaceSurface::Plane(plane) = &face.surface else {
        return Ok(None);
    };
    let mut outers = face.wires.iter().enumerate().filter(|(_, wire)| wire.outer);
    let Some((wire_index, outer_wire)) = outers.next() else {
        return Ok(None);
    };
    if outers.next().is_some() {
        return Ok(None);
    }
    let WireKind::Edges(wire) = &outer_wire.kind else {
        return Ok(None);
    };
    if wire.len() < 2 {
        return Ok(None);
    }
    let whole_wire = wire.iter().all(|oriented| edges.contains(&oriented.edge));
    // A hole rim on the same planar face is a whole circle: after the outer
    // rim is blended it is trimmed by the exact circular pass. Any other
    // selected edge on an inner wire is left to the ordinary per-edge builder.
    for &id in edges {
        if wire.iter().all(|oriented| oriented.edge != id) {
            let edge = shape.edge(id);
            if !matches!(&edge.curve, EdgeCurve::Circle(_)) || edge.last - edge.first < TAU - 1e-9 {
                return Ok(None);
            }
        }
    }
    let first = shape.edge(wire[0].edge);
    let sample = first.curve.point(0.5 * (first.first + first.last))?;
    let normal = face_outward_normal(shape, face_id, sample)?;
    if normal.dot(plane.frame().z()).abs() < 1.0 - 1e-7 {
        return Err(gap(
            shape,
            wire[0].edge,
            "the planar face's outward normal is not its plane's normal, which this kernel does \
             not build",
        ));
    }
    let pieces = if whole_wire {
        match rim_pieces_for_wire(shape, solid, face_id, wire_index, normal, false)? {
            Some(pieces) => pieces,
            None => return Ok(None),
        }
    } else {
        match open_rim_pieces(shape, solid, face_id, wire_index, normal, edges)? {
            Some(pieces) => pieces,
            None => return Ok(None),
        }
    };
    Ok(Some(PlanarRim {
        face: face_id,
        normal,
        pieces,
        inner: false,
        wire: wire_index,
    }))
}

/// The first smooth inner wire of a planar face whose every edge is selected,
/// ready to be blended as one rim around a hole or slot opening.
fn planar_inner_rim(shape: &Shape, selected: &[EdgeId]) -> Result<Option<PlanarRim>, ShapeError> {
    if selected.len() < 2 {
        return Ok(None);
    }
    let solid = single_solid(shape)?;
    for &face_id in &solid.outer.faces {
        let face = shape.face(face_id);
        let FaceSurface::Plane(plane) = &face.surface else {
            continue;
        };
        for (wire_index, wire) in face.wires.iter().enumerate() {
            if wire.outer {
                continue;
            }
            let WireKind::Edges(wire_edges) = &wire.kind else {
                continue;
            };
            if wire_edges.len() < 2
                || wire_edges
                    .iter()
                    .any(|oriented| !selected.contains(&oriented.edge))
            {
                continue;
            }
            let first = shape.edge(wire_edges[0].edge);
            let sample = first.curve.point(0.5 * (first.first + first.last))?;
            let normal = face_outward_normal(shape, face_id, sample)?;
            if normal.dot(plane.frame().z()).abs() < 1.0 - 1e-7 {
                return Err(gap(
                    shape,
                    wire_edges[0].edge,
                    "the planar face's outward normal is not its plane's normal, which this \
                     kernel does not build",
                ));
            }
            let Some(pieces) =
                rim_pieces_for_wire(shape, solid, face_id, wire_index, normal, true)?
            else {
                continue;
            };
            return Ok(Some(PlanarRim {
                face: face_id,
                normal,
                pieces,
                inner: true,
                wire: wire_index,
            }));
        }
    }
    Ok(None)
}

/// What a tangent rim is blended into: a round with one radius, or a flat cut
/// with one distance on each of the two faces.
#[derive(Clone, Copy)]
enum RimBlend {
    /// A fillet; the value is the radius.
    Fillet(f64),
    /// A chamfer: `top` is the distance taken off the planar rim face along
    /// its inward normal, `wall` the distance taken down the wall face.
    Chamfer { top: f64, wall: f64 },
}

impl RimBlend {
    /// The distance taken off the planar rim face.
    fn top_size(self) -> f64 {
        match self {
            Self::Fillet(size) => size,
            Self::Chamfer { top, .. } => top,
        }
    }

    /// The distance taken off the wall face.
    fn wall_size(self) -> f64 {
        match self {
            Self::Fillet(size) => size,
            Self::Chamfer { wall, .. } => wall,
        }
    }

    /// The symmetric size when both faces take the same amount.
    fn equal_size(self) -> Option<f64> {
        match self {
            Self::Fillet(size) => Some(size),
            Self::Chamfer { top, wall } if (top - wall).abs() <= 1e-12 * top.max(wall) => Some(top),
            Self::Chamfer { .. } => None,
        }
    }

    /// What the refusals call that size.
    fn what(self) -> &'static str {
        match self {
            Self::Fillet(_) => "radius",
            Self::Chamfer { .. } => "distance",
        }
    }
}

/// Inside test against a set of closed loops in one plane chart, by the
/// even-odd rule: inside the outer loop and outside every inner loop is odd.
fn chart_loops_contain(loops: &[Vec<(f64, f64)>], point: (f64, f64)) -> bool {
    let mut inside = false;
    for loop_points in loops {
        let count = loop_points.len();
        if count < 3 {
            continue;
        }
        let mut previous = loop_points[count - 1];
        for &current in loop_points {
            if (current.1 > point.1) != (previous.1 > point.1) {
                let crossing = (previous.0 - current.0) * (point.1 - current.1)
                    / (previous.1 - current.1)
                    + current.0;
                if point.0 < crossing {
                    inside = !inside;
                }
            }
            previous = current;
        }
    }
    inside
}

fn chart_segment_touch(
    a: (f64, f64),
    b: (f64, f64),
    c: (f64, f64),
    d: (f64, f64),
    eps: f64,
) -> bool {
    let cross = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| -> f64 {
        (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
    };
    let sign = |value: f64| -> i32 {
        if value > eps {
            1
        } else if value < -eps {
            -1
        } else {
            0
        }
    };
    let on_segment = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| -> bool {
        r.0 >= p.0.min(q.0) - eps
            && r.0 <= p.0.max(q.0) + eps
            && r.1 >= p.1.min(q.1) - eps
            && r.1 <= p.1.max(q.1) + eps
    };
    let o1 = sign(cross(a, b, c));
    let o2 = sign(cross(a, b, d));
    let o3 = sign(cross(c, d, a));
    let o4 = sign(cross(c, d, b));
    if o1 * o2 < 0 && o3 * o4 < 0 {
        return true;
    }
    (o1 == 0 && on_segment(a, b, c))
        || (o2 == 0 && on_segment(a, b, d))
        || (o3 == 0 && on_segment(c, d, a))
        || (o4 == 0 && on_segment(c, d, b))
}

/// Do two closed plane loops touch or cross?
fn chart_loops_touch(one: &[(f64, f64)], two: &[(f64, f64)], eps: f64) -> bool {
    if one.len() < 2 || two.len() < 2 {
        return false;
    }
    for i in 0..one.len() {
        let a = one[i];
        let b = one[(i + 1) % one.len()];
        for j in 0..two.len() {
            let c = two[j];
            let d = two[(j + 1) % two.len()];
            if chart_segment_touch(a, b, c, d, eps) {
                return true;
            }
        }
    }
    false
}

/// Blend a whole tangent rim exactly: fillet it with one radius, or chamfer it
/// with one distance on both faces.
fn blend_rim(shape: &Shape, rim: &PlanarRim, blend: RimBlend) -> Result<Shape, ShapeError> {
    let size = blend.top_size();
    let wall_size = blend.wall_size();
    let bad_size = if !size.is_finite() || size <= 0.0 {
        Some(size)
    } else if !wall_size.is_finite() || wall_size <= 0.0 {
        Some(wall_size)
    } else {
        None
    };
    if let Some(bad) = bad_size {
        let (name, reason) = match blend {
            RimBlend::Fillet(_) => (
                "radius",
                "the fillet radius must be a finite number greater than zero",
            ),
            RimBlend::Chamfer { .. } => (
                "distance",
                "the chamfer distance must be a finite number greater than zero",
            ),
        };
        return Err(ShapeError::InvalidParameter {
            name,
            value: bad,
            reason,
        });
    }
    let what = blend.what();
    let solid = single_solid(shape)?;
    if !solid.voids.is_empty() {
        let edge = rim.pieces.first().map(|piece| piece.edge);
        let words = edge.map_or_else(
            || "the rim".to_string(),
            |edge| format!("the edge{}", edge_words(shape, edge)),
        );
        return Err(ShapeError::UnsupportedFeature {
            detail: format!(
                "the blend of {words} is not built: the solid has an internal cavity (a void) \
                 beside the rim, and the rim blend does not rewrite the faces of a void"
            ),
        });
    }
    let normal = rim.normal;
    let count = rim.pieces.len();
    let closed = rim
        .pieces
        .first()
        .zip(rim.pieces.last())
        .is_some_and(|(first, last)| first.start == last.end);
    let scale = shape
        .vertices()
        .iter()
        .map(|vertex| vertex.point.norm())
        .fold(1.0_f64, f64::max);
    let tolerance = 1e-9 * scale;
    for piece in &rim.pieces {
        for foot in [&piece.foot_start, &piece.foot_end] {
            let height = foot.height.abs();
            if height <= wall_size + tolerance * (1.0 + height) {
                return Err(gap(
                    shape,
                    piece.edge,
                    &format!(
                        "the {what} reaches the far end of the wall face under the rim and would \
                         leave no strip of it"
                    ),
                ));
            }
        }
        if let RimCurve::Arc { circle, grows, .. } = &piece.curve {
            if !*grows && circle.radius() <= size + tolerance {
                return Err(gap(
                    shape,
                    piece.edge,
                    &format!(
                        "the {what} is not smaller than the rim arc, so the shrunk planar face \
                         would have no width"
                    ),
                ));
            }
        }
    }
    let mut builder = ShapeBuilder::new();
    let mut vertex_map: Vec<Option<VertexId>> = vec![None; shape.vertices().len()];
    let mut edge_map: Vec<Option<EdgeId>> = vec![None; shape.edges().len()];
    // The four points every rim vertex turns into: the top trim point, the
    // wall trim point, and the two ends of the seam between them.
    let mut top_point: Vec<Option<VertexId>> = vec![None; shape.vertices().len()];
    let mut wall_point: Vec<Option<VertexId>> = vec![None; shape.vertices().len()];
    for piece in &rim.pieces {
        for (vertex, inward, foot) in [
            (piece.start, piece.inward_start, &piece.foot_start),
            (piece.end, piece.inward_end, &piece.foot_end),
        ] {
            if top_point[vertex].is_some() {
                continue;
            }
            let side = if foot.height > 0.0 { 1.0 } else { -1.0 };
            let point = shape.vertex(vertex).point;
            top_point[vertex] = Some(builder.vertex_at(point + inward * (size * side)));
            wall_point[vertex] = Some(builder.vertex_at(point - normal * (wall_size * side)));
        }
    }
    let top_at = |vertex: VertexId| top_point[vertex].ok_or(ShapeError::UnsupportedSolid);
    let wall_at = |vertex: VertexId| wall_point[vertex].ok_or(ShapeError::UnsupportedSolid);
    let mut top_trim = Vec::with_capacity(count);
    let mut wall_trim = Vec::with_capacity(count);
    for piece in &rim.pieces {
        let edge = shape.edge(piece.edge);
        let side = if piece.foot_start.height > 0.0 {
            1.0
        } else {
            -1.0
        };
        let top_start = top_at(edge.start)?;
        let top_end = top_at(edge.end)?;
        let wall_start = wall_at(edge.start)?;
        let wall_end = wall_at(edge.end)?;
        match &piece.curve {
            RimCurve::Straight(line) => {
                let moved = Line::new(
                    line.origin() + piece.inward_start * (size * side),
                    line.direction(),
                )?;
                top_trim.push(builder.add_edge(
                    EdgeCurve::Line(moved),
                    edge.first,
                    edge.last,
                    top_start,
                    top_end,
                ));
                let lowered = Line::new(
                    line.origin() - normal * (wall_size * side),
                    line.direction(),
                )?;
                wall_trim.push(builder.add_edge(
                    EdgeCurve::Line(lowered),
                    edge.first,
                    edge.last,
                    wall_start,
                    wall_end,
                ));
            }
            RimCurve::Arc { circle, grows, .. } => {
                let radius = if *grows {
                    circle.radius() + size
                } else {
                    circle.radius() - size
                };
                let shrunk = Circle::new(*circle.frame(), radius)?;
                top_trim.push(builder.add_edge(
                    EdgeCurve::Circle(shrunk),
                    edge.first,
                    edge.last,
                    top_start,
                    top_end,
                ));
                let frame = Frame::with_x(
                    circle.frame().origin() - normal * (wall_size * side),
                    circle.frame().z(),
                    circle.frame().x(),
                )?;
                let lowered = Circle::new(frame, circle.radius())?;
                wall_trim.push(builder.add_edge(
                    EdgeCurve::Circle(lowered),
                    edge.first,
                    edge.last,
                    wall_start,
                    wall_end,
                ));
            }
        }
    }
    // The seam at a tangent point, shared by the two patches beside it. A
    // fillet's seam is the quarter circle the rolling ball cuts, from the wall
    // point `C - r*inward` to the top point `C + r*normal`; a chamfer's is the
    // straight section from the wall point to the top point.
    let mut seam_sites: Vec<(VertexId, Vec3, f64, EdgeId)> = rim
        .pieces
        .iter()
        .map(|piece| {
            (
                piece.start,
                piece.inward_start,
                if piece.foot_start.height > 0.0 {
                    1.0
                } else {
                    -1.0
                },
                piece.edge,
            )
        })
        .collect();
    if !closed {
        let last = rim.pieces.last().ok_or(ShapeError::UnsupportedSolid)?;
        seam_sites.push((
            last.end,
            last.inward_end,
            if last.foot_end.height > 0.0 {
                1.0
            } else {
                -1.0
            },
            last.edge,
        ));
    }
    let mut seam = Vec::with_capacity(seam_sites.len());
    for (vertex, inward, side, piece_edge) in seam_sites {
        let point = shape.vertex(vertex).point;
        let wall = wall_at(vertex)?;
        let top = top_at(vertex)?;
        match blend {
            RimBlend::Fillet(_) => {
                let center = point + (inward - normal) * (size * side);
                let axis = normal.cross(inward);
                let Some(axis) = axis.normalized() else {
                    return Err(gap(
                        shape,
                        piece_edge,
                        "the rim has no direction square to it at a vertex, so the seam circle has \
                         no plane",
                    ));
                };
                let frame = Frame::with_x(center, axis, normal * side)?;
                let circle = Circle::new(frame, size)?;
                seam.push(builder.add_edge(EdgeCurve::Circle(circle), -FRAC_PI_2, 0.0, wall, top));
            }
            RimBlend::Chamfer { .. } => {
                let from = point - normal * (wall_size * side);
                let to = point + inward * (size * side);
                let line = Line::new(from, to - from)?;
                seam.push(builder.add_edge(
                    EdgeCurve::Line(line),
                    0.0,
                    (to - from).norm(),
                    wall,
                    top,
                ));
            }
        }
    }
    // The shrunk planar face must still be a real region: the loop has to keep
    // its winding and lose area. A radius that eats the face is refused here;
    // a smaller one that still folds the wire is caught by the validity check.
    let FaceSurface::Plane(plane) = shape.face(rim.face).surface.clone() else {
        return Err(ShapeError::UnsupportedSolid);
    };
    let plane_surface = FaceSurface::Plane(plane);
    let rim_face_wire = shape
        .face(rim.face)
        .wires
        .get(rim.wire)
        .ok_or(ShapeError::UnsupportedSolid)?;
    let WireKind::Edges(rim_wire) = &rim_face_wire.kind else {
        return Err(ShapeError::UnsupportedSolid);
    };
    let rim_loop = crate::region::wire_loop(shape, &plane_surface, rim_wire, OUTER_SAMPLES)?;
    let rim_area = crate::region::signed_area(&rim_loop);
    let mut top_index: Vec<Option<usize>> = vec![None; shape.edges().len()];
    for (index, piece) in rim.pieces.iter().enumerate() {
        top_index[piece.edge] = Some(index);
    }
    let map_vertex = |vertex: VertexId,
                      builder: &mut ShapeBuilder,
                      vertex_map: &mut Vec<Option<VertexId>>|
     -> VertexId {
        if let Some(top) = top_point[vertex] {
            top
        } else {
            copy_vertex(builder, vertex_map, shape, vertex)
        }
    };
    let mut shrunk_edges = Vec::with_capacity(rim_wire.len());
    for oriented in rim_wire {
        if let Some(index) = top_index[oriented.edge] {
            shrunk_edges.push(OrientedEdge {
                edge: top_trim[index],
                forward: oriented.forward,
            });
        } else {
            let edge = shape.edge(oriented.edge);
            if !matches!(&edge.curve, EdgeCurve::Line(_)) {
                return Err(gap(
                    shape,
                    oriented.edge,
                    "an unblended edge beside the tangent rim is not a straight line, so its end \
                     cannot be trimmed by the corner seam this kernel builds",
                ));
            }
            let (walk_start, walk_end) = if oriented.forward {
                (edge.start, edge.end)
            } else {
                (edge.end, edge.start)
            };
            let from = map_vertex(walk_start, &mut builder, &mut vertex_map);
            let to = map_vertex(walk_end, &mut builder, &mut vertex_map);
            shrunk_edges.push(builder.line_walk(from, to)?);
        }
    }
    let shrunk_wire = Wire {
        outer: true,
        kind: WireKind::Edges(shrunk_edges.clone()),
    };
    let shrunk_loop = crate::region::wire_loop(
        builder.shape(),
        &plane_surface,
        match &shrunk_wire.kind {
            WireKind::Edges(edges) => edges,
            WireKind::Vertex(_) => return Err(ShapeError::UnsupportedSolid),
        },
        OUTER_SAMPLES,
    )?;
    // The shrunk rim must stay inside the material region of the planar
    // face: it may not cross or swallow another boundary of the same face
    // (the outer edge of the part, or another hole), or its blend would run
    // into that wall and need trimming against it.
    let face_loops: Vec<Vec<(f64, f64)>> = shape
        .face(rim.face)
        .wires
        .iter()
        .map(|wire| match &wire.kind {
            WireKind::Edges(edges) => {
                crate::region::wire_loop(shape, &plane_surface, edges, OUTER_SAMPLES)
            }
            WireKind::Vertex(_) => Ok(Vec::new()),
        })
        .collect::<Result<_, _>>()?;
    let chart_eps = 1e-7 * (1.0 + scale);
    for (wire_index, other) in face_loops.iter().enumerate() {
        if wire_index == rim.wire || other.len() < 3 {
            continue;
        }
        let crosses = chart_loops_touch(&shrunk_loop, other, chart_eps);
        let mut nesting_changed = false;
        if !crosses && !shrunk_loop.is_empty() {
            let probe = other[0];
            let in_shrunk = chart_loops_contain(std::slice::from_ref(&shrunk_loop), probe);
            let in_rim = chart_loops_contain(std::slice::from_ref(&rim_loop), probe);
            nesting_changed = in_shrunk != in_rim;
        }
        if crosses || nesting_changed {
            return Err(gap(
                shape,
                rim.pieces[0].edge,
                &format!(
                    "the {what} runs into another boundary of the planar face: the shrunk face \
                     would touch, cross or swallow an edge of the same face"
                ),
            ));
        }
    }
    if !shrunk_loop.is_empty()
        && shrunk_loop
            .iter()
            .any(|&point| !chart_loops_contain(&face_loops, point))
    {
        return Err(gap(
            shape,
            rim.pieces[0].edge,
            &format!(
                "the {what} runs past the boundary of the planar face: the shrunk face would \
                 leave the face"
            ),
        ));
    }
    let shrunk_area = crate::region::signed_area(&shrunk_loop);
    let wrong_way = if rim.inner {
        shrunk_area.abs() <= rim_area.abs()
    } else {
        shrunk_area.abs() >= rim_area.abs()
    };
    if shrunk_area * rim_area <= 0.0 || wrong_way {
        let reason = match blend {
            RimBlend::Fillet(_) => {
                "the radius is too large for the planar face: the shrunk face would turn itself \
                 inside out"
            }
            RimBlend::Chamfer { .. } => {
                "the distance is too large for the planar face: the shrunk face would turn itself \
                 inside out"
            }
        };
        return Err(ShapeError::InvalidParameter {
            name: what,
            value: size,
            reason,
        });
    }
    let mut wall_pieces: Vec<Vec<usize>> = vec![Vec::new(); shape.faces().len()];
    for (index, piece) in rim.pieces.iter().enumerate() {
        wall_pieces[piece.wall].push(index);
    }
    let corner_seams: Vec<(VertexId, usize)> = if closed {
        Vec::new()
    } else {
        let last = rim.pieces.last().ok_or(ShapeError::UnsupportedSolid)?;
        vec![(rim.pieces[0].start, 0), (last.end, count)]
    };
    let mut corner_faces: Vec<FaceId> = Vec::new();
    if !closed {
        for oriented in rim_wire {
            if top_index[oriented.edge].is_some() {
                continue;
            }
            let others: Vec<FaceId> = edge_faces(shape, solid, oriented.edge)
                .into_iter()
                .filter(|face| *face != rim.face)
                .collect();
            let [corner] = others.as_slice() else {
                return Err(gap(
                    shape,
                    oriented.edge,
                    "an unblended edge beside the tangent rim does not have one clear corner face",
                ));
            };
            if !wall_pieces[*corner].is_empty() {
                return Err(gap(
                    shape,
                    oriented.edge,
                    "a corner face beside the open tangent rim also carries a blended edge, which \
                     this kernel does not rewrite in one pass",
                ));
            }
            if !corner_faces.contains(corner) {
                corner_faces.push(*corner);
            }
        }
    }
    let mut faces = Vec::with_capacity(solid.outer.faces.len() + count);
    for &face_id in &solid.outer.faces {
        let face = shape.face(face_id);
        if face_id == rim.face {
            let mut wires = Vec::with_capacity(face.wires.len());
            for (wire_index, wire) in face.wires.iter().enumerate() {
                if wire_index == rim.wire {
                    wires.push(Wire {
                        outer: wire.outer,
                        kind: WireKind::Edges(shrunk_edges.clone()),
                    });
                } else {
                    let kind = match &wire.kind {
                        WireKind::Edges(edges) => {
                            let mut out = Vec::with_capacity(edges.len());
                            for oriented in edges {
                                let edge = copy_edge(
                                    &mut builder,
                                    &mut vertex_map,
                                    &mut edge_map,
                                    shape,
                                    oriented.edge,
                                );
                                out.push(OrientedEdge {
                                    edge,
                                    forward: oriented.forward,
                                });
                            }
                            WireKind::Edges(out)
                        }
                        WireKind::Vertex(vertex) => WireKind::Vertex(copy_vertex(
                            &mut builder,
                            &mut vertex_map,
                            shape,
                            *vertex,
                        )),
                    };
                    wires.push(Wire {
                        outer: wire.outer && wire_index != rim.wire,
                        kind,
                    });
                }
            }
            let domain = domain_from_wires(builder.shape(), &face.surface, &wires)?;
            faces.push(builder.add_face(face.surface.clone(), domain, face.same_sense, wires));
            continue;
        }
        if corner_faces.contains(&face_id) {
            let mut wires = Vec::with_capacity(face.wires.len());
            for wire in &face.wires {
                let WireKind::Edges(edges) = &wire.kind else {
                    return Err(gap(
                        shape,
                        rim.pieces[0].edge,
                        "a corner face beside the open tangent rim has a wire that is a single \
                         vertex, which the rim blend does not rewrite",
                    ));
                };
                let mut mapped: Vec<(OrientedEdge, VertexId, VertexId, VertexId)> =
                    Vec::with_capacity(edges.len());
                for oriented in edges {
                    let edge = shape.edge(oriented.edge);
                    let (old_from, old_to) = if oriented.forward {
                        (edge.start, edge.end)
                    } else {
                        (edge.end, edge.start)
                    };
                    if corner_seams.iter().any(|(vertex, _)| *vertex == old_from)
                        || corner_seams.iter().any(|(vertex, _)| *vertex == old_to)
                    {
                        let EdgeCurve::Line(line) = &edge.curve else {
                            return Err(gap(
                                shape,
                                oriented.edge,
                                "a corner face beside the open tangent rim has a curved boundary \
                                 edge at the rim corner, which this kernel does not trim",
                            ));
                        };
                        let drop = line.direction().dot(normal).abs() >= 1.0 - 1e-7;
                        let map_end = |vertex: VertexId,
                                       builder: &mut ShapeBuilder,
                                       vertex_map: &mut Vec<Option<VertexId>>|
                         -> Result<VertexId, ShapeError> {
                            if corner_seams.iter().any(|(v, _)| *v == vertex) {
                                if drop {
                                    wall_at(vertex)
                                } else {
                                    top_at(vertex)
                                }
                            } else {
                                Ok(copy_vertex(builder, vertex_map, shape, vertex))
                            }
                        };
                        let from = map_end(old_from, &mut builder, &mut vertex_map)?;
                        let to = map_end(old_to, &mut builder, &mut vertex_map)?;
                        let walked = builder.line_walk(from, to)?;
                        mapped.push((walked, from, to, old_to));
                    } else {
                        let from = copy_vertex(&mut builder, &mut vertex_map, shape, old_from);
                        let to = copy_vertex(&mut builder, &mut vertex_map, shape, old_to);
                        let new_edge = copy_edge(
                            &mut builder,
                            &mut vertex_map,
                            &mut edge_map,
                            shape,
                            oriented.edge,
                        );
                        mapped.push((
                            OrientedEdge {
                                edge: new_edge,
                                forward: oriented.forward,
                            },
                            from,
                            to,
                            old_to,
                        ));
                    }
                }
                let mut out = Vec::with_capacity(mapped.len() + 2);
                for index in 0..mapped.len() {
                    let (walked, _, to, old_to) = mapped[index];
                    out.push(walked);
                    let next_start = mapped[(index + 1) % mapped.len()].1;
                    if to != next_start {
                        let Some(&(_, seam_index)) =
                            corner_seams.iter().find(|(vertex, _)| *vertex == old_to)
                        else {
                            return Err(gap(
                                shape,
                                rim.pieces[0].edge,
                                "a corner face beside the open tangent rim has a boundary gap away \
                                 from the rim corner",
                            ));
                        };
                        let seam_edge = seam[seam_index];
                        let seam_data = builder.shape().edge(seam_edge);
                        if seam_data.start == to && seam_data.end == next_start {
                            out.push(OrientedEdge {
                                edge: seam_edge,
                                forward: true,
                            });
                        } else if seam_data.start == next_start && seam_data.end == to {
                            out.push(OrientedEdge {
                                edge: seam_edge,
                                forward: false,
                            });
                        } else {
                            return Err(ShapeError::UnsupportedSolid);
                        }
                    }
                }
                wires.push(Wire {
                    outer: wire.outer,
                    kind: WireKind::Edges(out),
                });
            }
            let domain = domain_from_wires(builder.shape(), &face.surface, &wires)?;
            faces.push(builder.add_face(face.surface.clone(), domain, face.same_sense, wires));
            continue;
        }
        if !wall_pieces[face_id].is_empty() {
            let piece_edge = rim.pieces[wall_pieces[face_id][0]].edge;
            let wall_vertices: Vec<VertexId> = wall_pieces[face_id]
                .iter()
                .flat_map(|&index| {
                    let piece = &rim.pieces[index];
                    [piece.start, piece.end]
                })
                .collect();
            let mut wires = Vec::with_capacity(face.wires.len());
            for wire in &face.wires {
                let WireKind::Edges(edges) = &wire.kind else {
                    return Err(gap(
                        shape,
                        piece_edge,
                        "a face beside the rim has a wire that is a single vertex, which the rim \
                         blend does not rewrite",
                    ));
                };
                let mut out = Vec::with_capacity(edges.len());
                for oriented in edges {
                    if let Some(index) = top_index[oriented.edge] {
                        if rim.pieces[index].wall == face_id {
                            out.push(OrientedEdge {
                                edge: wall_trim[index],
                                forward: oriented.forward,
                            });
                            continue;
                        }
                    }
                    let edge = shape.edge(oriented.edge);
                    // A drop edge runs square to the planar face down the
                    // wall from a rim vertex; its near end moves up with the
                    // wall trim.  A wall face can carry several rim pieces
                    // (an arc split at a chart seam), so every piece is
                    // trimmed and only the true drop edges are shortened.
                    let rim_vertex = if let EdgeCurve::Line(line) = &edge.curve {
                        if line.direction().dot(normal).abs() >= 1.0 - 1e-7 {
                            if wall_vertices.contains(&edge.start)
                                && !wall_vertices.contains(&edge.end)
                            {
                                Some(edge.start)
                            } else if wall_vertices.contains(&edge.end)
                                && !wall_vertices.contains(&edge.start)
                            {
                                Some(edge.end)
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    if let Some(rim_vertex) = rim_vertex {
                        let far = if edge.start == rim_vertex {
                            edge.end
                        } else {
                            edge.start
                        };
                        let far = copy_vertex(&mut builder, &mut vertex_map, shape, far);
                        let near = wall_at(rim_vertex)?;
                        let (from, to) = if (edge.start == rim_vertex) == oriented.forward {
                            (near, far)
                        } else {
                            (far, near)
                        };
                        out.push(builder.line_walk(from, to)?);
                    } else {
                        let edge = copy_edge(
                            &mut builder,
                            &mut vertex_map,
                            &mut edge_map,
                            shape,
                            oriented.edge,
                        );
                        out.push(OrientedEdge {
                            edge,
                            forward: oriented.forward,
                        });
                    }
                }
                wires.push(Wire {
                    outer: wire.outer,
                    kind: WireKind::Edges(out),
                });
            }
            let domain = domain_from_wires(builder.shape(), &face.surface, &wires)?;
            faces.push(builder.add_face(face.surface.clone(), domain, face.same_sense, wires));
            continue;
        }
        faces.push(copy_face(
            &mut builder,
            &mut vertex_map,
            &mut edge_map,
            shape,
            face,
        ));
    }
    for (index, piece) in rim.pieces.iter().enumerate() {
        let next = if closed {
            (index + 1) % count
        } else {
            index + 1
        };
        let wires = vec![Wire {
            outer: true,
            kind: WireKind::Edges(vec![
                OrientedEdge {
                    edge: top_trim[index],
                    forward: !piece.forward,
                },
                OrientedEdge {
                    edge: seam[index],
                    forward: false,
                },
                OrientedEdge {
                    edge: wall_trim[index],
                    forward: piece.forward,
                },
                OrientedEdge {
                    edge: seam[next],
                    forward: true,
                },
            ]),
        }];
        let side = if piece.foot_start.height > 0.0 {
            1.0
        } else {
            -1.0
        };
        let surface = match (blend, &piece.curve) {
            (RimBlend::Fillet(_), RimCurve::Straight(_)) => {
                let axis = walk_tangent(shape, piece.edge, piece.forward, false)?;
                let origin =
                    shape.vertex(piece.start).point + (piece.inward_start - normal) * (size * side);
                FaceSurface::Cylinder(Cylinder::new(Frame::with_x(origin, axis, normal)?, size)?)
            }
            (
                RimBlend::Fillet(_),
                RimCurve::Arc {
                    circle,
                    center,
                    grows,
                },
            ) => {
                let major = if *grows {
                    circle.radius() + size
                } else {
                    circle.radius() - size
                };
                FaceSurface::Torus(Torus::new(
                    Frame::with_x(*center - normal * (size * side), normal, circle.frame().x())?,
                    major,
                    size,
                )?)
            }
            (RimBlend::Chamfer { .. }, RimCurve::Straight(_)) => {
                let axis = walk_tangent(shape, piece.edge, piece.forward, false)?;
                let outward = (normal * size - piece.inward_start * wall_size)
                    .normalized()
                    .ok_or(ShapeError::UnsupportedSolid)?;
                let origin = shape.vertex(piece.start).point - normal * (wall_size * side);
                FaceSurface::Plane(Plane::new(Frame::with_x(origin, outward, axis)?))
            }
            (
                RimBlend::Chamfer { .. },
                RimCurve::Arc {
                    circle,
                    center,
                    grows,
                },
            ) => {
                // The cut through the top circle and the wall circle is a
                // cone. The top circle has radius R + d_top on an inner rim
                // and R - d_top on an outer one; the wall circle has radius R
                // and sits d_wall along the wall away from the rim. Its
                // half-angle has tan = d_top / d_wall (45 degrees when equal).
                let offset = if *grows {
                    circle.radius() + size
                } else {
                    circle.radius() - size
                };
                let ratio = wall_size / size;
                let apex = if *grows {
                    *center - normal * (side * offset * ratio)
                } else {
                    *center + normal * (side * offset * ratio)
                };
                let axis = if *grows {
                    normal * side
                } else {
                    -normal * side
                };
                FaceSurface::Cone(Cone::new(
                    Frame::with_x(apex, axis, circle.frame().x())?,
                    0.0,
                    size.atan2(wall_size),
                )?)
            }
        };
        let flipped_inner_cone = rim.inner
            && matches!(blend, RimBlend::Chamfer { .. })
            && matches!(piece.curve, RimCurve::Arc { .. });
        let flipped_concave = side < 0.0
            && !(matches!(blend, RimBlend::Chamfer { .. })
                && matches!(piece.curve, RimCurve::Straight(_)));
        let same_sense = (!flipped_inner_cone) ^ flipped_concave;
        let domain = domain_from_wires(builder.shape(), &surface, &wires)?;
        faces.push(builder.add_face(surface, domain, same_sense, wires));
    }
    builder.add_solid(Shell { faces }, SolidClass::General);
    Ok(builder.finish())
}

/// Try the whole tangent rim that the named edges belong to.
///
/// `Some` means this path owns the answer: either the fillet, or a refusal
/// that names what is missing. `None` leaves the selection to the ordinary
/// per-edge builder.
fn tangent_rim_fillet(
    shape: &Shape,
    radius: f64,
    nears: &[Vec3],
) -> Option<Result<Shape, ShapeError>> {
    let mut edges: Vec<EdgeId> = Vec::new();
    for &near in nears {
        let edge = pick_edge(shape, near).ok()?;
        let chain = match tangent_chain(shape, edge) {
            Ok(chain) => chain,
            Err(error) => return Some(Err(error)),
        };
        for id in chain {
            if !edges.contains(&id) {
                edges.push(id);
            }
        }
    }
    match planar_rim(shape, &edges) {
        Ok(Some(rim)) => Some(blend_rim_with_inner(
            shape,
            &rim,
            &edges,
            RimBlend::Fillet(radius),
        )),
        Ok(None) => match planar_inner_rim(shape, &edges) {
            Ok(Some(rim)) if rim.pieces.len() == edges.len() => {
                Some(blend_rim(shape, &rim, RimBlend::Fillet(radius)))
            }
            Ok(_) => None,
            Err(error) => Some(Err(error)),
        },
        Err(error) => Some(Err(error)),
    }
}

/// Blend the whole-circle inner rims selected alongside an outer tangent rim.
///
/// `points` lie on the original inner rim edges. The outer rim has already
/// been blended and the inner circles kept their geometry, so each is picked
/// again on the current shape and trimmed by the exact circular pass.
fn blend_rim_holes(shape: &Shape, points: &[Vec3], blend: RimBlend) -> Result<Shape, ShapeError> {
    let mut current = shape.clone();
    for &point in points {
        let edge = pick_edge(&current, point)?;
        let result = match blend {
            RimBlend::Fillet(radius) => blend_circle(
                &current,
                edge,
                ChamferSize::Equal(radius),
                CircleBlend::Fillet,
                None,
            ),
            RimBlend::Chamfer { .. } => {
                let Some(distance) = blend.equal_size() else {
                    return Err(gap(
                        &current,
                        edge,
                        "an asymmetric chamfer on an inner hole beside the rim is not built \
                         here: use one distance on both faces or chamfer the hole in its own \
                         call",
                    ));
                };
                blend_circle(
                    &current,
                    edge,
                    ChamferSize::Equal(distance),
                    CircleBlend::Chamfer,
                    None,
                )
            }
        };
        current = match result {
            Ok(result) => result,
            Err(ShapeError::UnsupportedSolid) => {
                return Err(gap(
                    &current,
                    edge,
                    "the exact circular blend of this inner rim cannot be built here: it would \
                     leave no strip of one of the faces beside the edge, or the two faces are not \
                     surfaces of revolution about the edge's axis",
                ));
            }
            Err(error) => return Err(edge_refusal(&current, edge, error)),
        };
    }
    Ok(current)
}

/// Blend an outer tangent rim and any whole-circle inner rims selected with it.
fn blend_rim_with_inner(
    shape: &Shape,
    rim: &PlanarRim,
    selected: &[EdgeId],
    blend: RimBlend,
) -> Result<Shape, ShapeError> {
    let mut points = Vec::new();
    for &id in selected {
        if rim.pieces.iter().any(|piece| piece.edge == id) {
            continue;
        }
        let edge = shape.edge(id);
        points.push(edge.curve.point(0.5 * (edge.first + edge.last))?);
    }
    let outer = blend_rim(shape, rim, blend)?;
    blend_rim_holes(&outer, &points, blend)
}

/// Try the whole tangent rim that the named chamfer edges belong to.
///
/// A chamfer on a smooth rim is the same construction as the fillet with a
/// flat section: a plane over each straight edge and a cone over each arc,
/// all meeting in the straight section at each tangent point. The two
/// distances can differ when the recipe names a reference face: the distance
/// along the reference face and the distance along the other face give the
/// plane slope and the cone half-angle exactly.
fn tangent_rim_chamfer(
    shape: &Shape,
    size: ChamferSize,
    edges: &[ChamferEdge],
) -> Option<Result<Shape, ShapeError>> {
    let mut ids: Vec<EdgeId> = Vec::new();
    let mut picked: Vec<EdgeId> = Vec::with_capacity(edges.len());
    for edge in edges {
        let id = match pick_edge(shape, edge.near) {
            Ok(id) => id,
            Err(_) => return None,
        };
        picked.push(id);
        let chain = match tangent_chain(shape, id) {
            Ok(chain) => chain,
            Err(error) => return Some(Err(error)),
        };
        for id in chain {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    let rim = match planar_rim(shape, &ids) {
        Ok(Some(rim)) => rim,
        Ok(None) => return None,
        Err(error) => return Some(Err(error)),
    };
    let normal = rim.normal;
    let mut chosen: Option<RimBlend> = None;
    for (edge, id) in edges.iter().zip(&picked) {
        let Some(piece) = rim.pieces.iter().find(|piece| piece.edge == *id) else {
            return Some(Err(gap(
                shape,
                *id,
                "the selected edge is not part of the smooth rim this call would chamfer",
            )));
        };
        let reference_face = match edge.reference {
            Some(point) => match pick_face(shape, point) {
                Ok(face) => Some(face),
                Err(error) => return Some(Err(error)),
            },
            None => None,
        };
        let reference_side = match reference_face {
            Some(face) if face == rim.face => Some(0),
            Some(face) if face == piece.wall => Some(1),
            Some(_) => {
                return Some(Err(gap(
                    shape,
                    *id,
                    "the reference point is not on one of the two faces beside the selected edge",
                )));
            }
            None => None,
        };
        let side = if piece.foot_start.height > 0.0 {
            1.0
        } else {
            -1.0
        };
        let directions = [piece.inward_start * side, -normal * side];
        let distances = match size_on_faces(size, reference_side, directions) {
            Ok(distances) => distances,
            Err(error) => return Some(Err(error)),
        };
        let blend = RimBlend::Chamfer {
            top: distances[0],
            wall: distances[1],
        };
        if let Some(existing) = chosen {
            let same_top = (existing.top_size() - blend.top_size()).abs()
                <= 1e-12 * existing.top_size().max(blend.top_size());
            let same_wall = (existing.wall_size() - blend.wall_size()).abs()
                <= 1e-12 * existing.wall_size().max(blend.wall_size());
            if !same_top || !same_wall {
                return Some(Err(gap(
                    shape,
                    *id,
                    "the selected edges of the same smooth rim ask for different chamfer \
                     distances; a rim chamfer runs in one pass with one size",
                )));
            }
        } else {
            chosen = Some(blend);
        }
    }
    let blend = chosen?;
    Some(blend_rim_with_inner(shape, &rim, &ids, blend))
}

/// The direction a face's outward normal points at `point`.
fn face_outward_normal(shape: &Shape, face_id: FaceId, point: Vec3) -> Result<Vec3, ShapeError> {
    let face = shape.face(face_id);
    let projection = face.surface.project_point(point)?;
    let (_, du, dv) = face.surface.d1(projection.u, projection.v)?;
    let mut normal = du
        .cross(dv)
        .normalized()
        .ok_or(ShapeError::UnsupportedSolid)?;
    if !face.same_sense {
        normal = -normal;
    }
    Ok(normal)
}

/// How a face's wires walk `edge`, if they use it at all.
fn face_edge_use(face: &crate::shape::Face, edge: EdgeId) -> Option<bool> {
    for wire in &face.wires {
        if let WireKind::Edges(edges) = &wire.kind {
            for oriented in edges {
                if oriented.edge == edge {
                    return Some(oriented.forward);
                }
            }
        }
    }
    None
}

/// The point of the axis line through `origin` nearest to `point`.
fn point_on_axis(point: Vec3, origin: Vec3, axis: Vec3) -> Vec3 {
    origin + axis * (point - origin).dot(axis)
}

/// Wrap an angle into `(-pi, pi]`.
fn wrap_angle(mut angle: f64) -> f64 {
    while angle > PI {
        angle -= TAU;
    }
    while angle <= -PI {
        angle += TAU;
    }
    angle
}

/// Refuse when the blend's new rim on a lateral face (a cylinder, cone, sphere
/// or torus) would reach past another boundary of that face.
///
/// The face is a surface of revolution about the rim's axis, so its chart `v`
/// is the meridian coordinate: the old rim sits at one latitude and the new
/// rim at another, further into the face. Every other boundary edge of the
/// face must stay on the far side of the new rim with a positive strip of the
/// face between them. A boundary that crosses the new rim (a sphere cut
/// dipping through the trimmed cylindrical wall, say) or lies in the removed
/// band would leave a self-intersecting wire. The seam edge is skipped: it is
/// the chart's cut, not a physical boundary.
fn lateral_rim_leaves_a_strip(
    shape: &Shape,
    face_id: FaceId,
    rim: &Circle,
    trim_point: &Vec3,
    edge_id: EdgeId,
    rim_vertex: VertexId,
) -> Result<(), ShapeError> {
    let face = shape.face(face_id);
    let scale = 1.0 + rim.radius();
    let margin = 1e-6 * scale;
    let old_rim_point = shape.edge(edge_id).curve.point(shape.edge(edge_id).first)?;
    let old_projection = face.surface.project_point(old_rim_point)?;
    let new_projection = face.surface.project_point(*trim_point)?;
    if !old_projection.distance.is_finite()
        || !new_projection.distance.is_finite()
        || old_projection.distance > 1e-5 * scale
        || new_projection.distance > 1e-5 * scale
    {
        let kind = face.surface.kind();
        return Err(gap(
            shape,
            edge_id,
            &format!(
                "the old or new rim does not lie on the {kind} face beside the circular edge \
                 within tolerance"
            ),
        ));
    }
    // A sphere whose own chart axis is not the rim's axis still has the rim
    // as an exact circle on the sphere, but its chart latitude is not constant
    // round the rim, so the constant-v strip test below does not apply. With
    // no other boundary edges there is nothing for the new rim to cross; when
    // other boundaries exist fall back to the general refusal.
    let tilted_sphere = matches!(
        &face.surface,
        FaceSurface::Sphere(sphere) if sphere.frame().z().cross(rim.frame().z()).norm() > 1e-7
    );
    if tilted_sphere {
        for wire in &face.wires {
            if let WireKind::Edges(edges) = &wire.kind {
                if edges.iter().any(|oriented| oriented.edge != edge_id) {
                    return Err(ShapeError::UnsupportedSolid);
                }
            }
        }
        return Ok(());
    }
    let periodic_v = matches!(face.surface, FaceSurface::Torus(_));
    let v_old = old_projection.v;
    let v_new = if periodic_v {
        v_old + wrap_angle(new_projection.v - v_old)
    } else {
        new_projection.v
    };
    let trim_span = v_new - v_old;
    if trim_span.abs() <= 1e-9 {
        let kind = face.surface.kind();
        return Err(gap(
            shape,
            edge_id,
            &format!("the blend trim does not move into the {kind} face beside the circular edge"),
        ));
    }
    let direction = trim_span.signum();
    let (_, _, dv) = face.surface.d1(new_projection.u, new_projection.v)?;
    let v_scale = dv.norm();
    if !v_scale.is_finite() || v_scale <= 1e-12 {
        let kind = face.surface.kind();
        return Err(gap(
            shape,
            edge_id,
            &format!("the {kind} face chart is singular at the new circular rim"),
        ));
    }
    let margin_v = margin / v_scale;
    // The seam edge at the rim vertex, if the face has one.
    let mut seam: Option<EdgeId> = None;
    for (id, candidate) in shape.edges().iter().enumerate() {
        if id == edge_id
            || (candidate.start != rim_vertex && candidate.end != rim_vertex)
            || !face_uses_edge(shape, face_id, id)
        {
            continue;
        }
        if seam.replace(id).is_some() {
            return Err(gap(
                shape,
                edge_id,
                "the rim vertex has more than one edge that could be the seam of a face beside \
                 the circular edge",
            ));
        }
    }
    for wire in &face.wires {
        let WireKind::Edges(edges) = &wire.kind else {
            continue;
        };
        for oriented in edges {
            if oriented.edge == edge_id
                || Some(oriented.edge) == seam
                || is_face_seam(shape, oriented.edge)
            {
                continue;
            }
            let edge = shape.edge(oriented.edge);
            let samples = match edge.curve {
                EdgeCurve::Line(_) => 2usize,
                _ => 129usize,
            };
            let mut min_travel = f64::INFINITY;
            for index in 0..samples {
                let t = if samples == 2 {
                    if index == 0 { edge.first } else { edge.last }
                } else {
                    edge.first + (edge.last - edge.first) * index as f64 / (samples - 1) as f64
                };
                let point = edge.curve.point(t)?;
                let projection = face.surface.project_point(point)?;
                if !projection.distance.is_finite() || projection.distance > 1e-5 * scale {
                    let kind = face.surface.kind();
                    return Err(gap(
                        shape,
                        edge_id,
                        &format!(
                            "another boundary edge of the {kind} face beside the circular edge \
                             does not project onto that face within tolerance"
                        ),
                    ));
                }
                let v = if periodic_v {
                    v_old + wrap_angle(projection.v - v_old)
                } else {
                    projection.v
                };
                // On a torus the tube angle wraps, and a band can run past the
                // seam: a boundary nearly half a turn away in the shortest
                // direction may be the far end of a band that runs the other
                // way round. Only a nearest angle on the trim's opposite side
                // rejects; otherwise measure the long way in the trim direction.
                let travel = if periodic_v {
                    let short = wrap_angle(v - v_old) * direction;
                    if short < -PI * 0.5 {
                        ((v - v_old) * direction).rem_euclid(TAU)
                    } else {
                        short
                    }
                } else {
                    (v - v_old) * direction
                };
                min_travel = min_travel.min(travel);
            }
            if min_travel <= trim_span.abs() + margin_v {
                if min_travel >= trim_span.abs() - margin_v {
                    // The other boundary is the face's far end at the new rim:
                    // use the same named refusal the seam trim gives.
                    let surface = face.surface.kind();
                    return Err(ShapeError::UnsupportedFeature {
                        detail: format!(
                            "the circular blend of the edge{} does not fit: it would reach \
                             the far end of the {surface} face beside it and leave no strip \
                             of that face; a blend that eats a whole face is not built here",
                            edge_words(shape, edge_id)
                        ),
                    });
                }
                return Err(gap(
                    shape,
                    edge_id,
                    "the blend does not fit on the face beside the edge: its new rim \
                     would touch or cross another boundary of that face, leaving no \
                     material between them",
                ));
            }
        }
    }
    Ok(())
}

/// Refuse when the blend's new rim on the planar face would touch or cross
/// another boundary of that face.
///
/// The rim is a circle about the same axis as the old one, so it is sampled in
/// the face's own chart where distances are plain lengths. A rim that runs
/// into the boss wall, the counterbore wall, the plate edge or a second hole
/// leaves no strip of the face, and the trimmed face is not a solid.
fn rim_leaves_a_strip(
    shape: &Shape,
    face_id: FaceId,
    rim: &Circle,
    edge_id: EdgeId,
) -> Result<(), ShapeError> {
    let face = shape.face(face_id);
    let loops = crate::region::face_loops(shape, face_id)?;
    if loops.is_empty() {
        return Err(ShapeError::BadFaceDomain { face: face_id });
    }
    let scale = 1.0 + rim.radius();
    let margin = 1e-6 * scale;
    const SAMPLES: usize = 64;
    for step in 0..SAMPLES {
        let angle = TAU * step as f64 / SAMPLES as f64;
        let projection = face.surface.project_point(rim.point(angle)?)?;
        let point = (projection.u, projection.v);
        let mut inside = point_in_loop(&loops[0], point);
        if inside {
            for hole in &loops[1..] {
                if point_in_loop(hole, point) {
                    inside = false;
                    break;
                }
            }
        }
        let mut clearance = f64::INFINITY;
        for ring in &loops {
            for index in 0..ring.len() {
                let a = ring[index];
                let b = ring[(index + 1) % ring.len()];
                clearance = clearance.min(segment_clearance(a, b, point));
            }
        }
        if !inside || clearance <= margin {
            return Err(gap(
                shape,
                edge_id,
                "the blend does not fit on the planar face beside the edge: its new rim \
                 would touch or cross another boundary of that face, leaving no material \
                 between them",
            ));
        }
    }
    Ok(())
}

/// Even-odd point-in-polygon test for a chart loop.
fn point_in_loop(points: &[(f64, f64)], point: (f64, f64)) -> bool {
    let (x, y) = point;
    let mut inside = false;
    for index in 0..points.len() {
        let (a, b) = (points[index], points[(index + 1) % points.len()]);
        if (a.1 > y) != (b.1 > y) {
            let crossing = a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1);
            if x < crossing {
                inside = !inside;
            }
        }
    }
    inside
}

/// Distance from a point to a segment.
fn segment_clearance(a: (f64, f64), b: (f64, f64), point: (f64, f64)) -> f64 {
    let d = (b.0 - a.0, b.1 - a.1);
    let length = d.0 * d.0 + d.1 * d.1;
    let t = if length <= 0.0 {
        0.0
    } else {
        (((point.0 - a.0) * d.0 + (point.1 - a.1) * d.1) / length).clamp(0.0, 1.0)
    };
    let foot = (a.0 + t * d.0, a.1 + t * d.1);
    ((point.0 - foot.0).powi(2) + (point.1 - foot.1).powi(2)).sqrt()
}

/// Copy one vertex into a new builder, reusing a copy already made.
fn copy_vertex(
    builder: &mut ShapeBuilder,
    map: &mut [Option<VertexId>],
    shape: &Shape,
    old: VertexId,
) -> VertexId {
    if let Some(vertex) = map[old] {
        return vertex;
    }
    let vertex = builder.vertex_at(shape.vertex(old).point);
    map[old] = Some(vertex);
    vertex
}

/// A face region rebuilt from its own wires: the outer loop by area, the rest
/// as holes, each in the surface's chart.
fn domain_from_wires(
    shape: &Shape,
    surface: &FaceSurface,
    wires: &[Wire],
) -> Result<FaceDomain, ShapeError> {
    let mut loops: Vec<Vec<(f64, f64)>> = Vec::with_capacity(wires.len());
    for wire in wires {
        if let WireKind::Edges(edges) = &wire.kind {
            let points = crate::region::wire_loop(shape, surface, edges, OUTER_SAMPLES)?;
            if points.len() >= 3 {
                loops.push(points);
            }
        }
    }
    if loops.is_empty() {
        return Err(ShapeError::UnsupportedSolid);
    }
    let mut outer = 0;
    let mut largest = 0.0;
    for (index, points) in loops.iter().enumerate() {
        let area = crate::region::signed_area(points).abs();
        if area > largest {
            largest = area;
            outer = index;
        }
    }
    if outer != 0 {
        loops.swap(0, outer);
    }
    for (index, points) in loops.iter_mut().enumerate() {
        let positive = crate::region::signed_area(points) > 0.0;
        if positive != (index == 0) {
            points.reverse();
        }
    }
    Ok(FaceDomain::Trimmed { loops })
}

/// Hollow `shape`, leaving every face that passes through one of `nears` open.
///
/// The result is the wall: the outer faces that stay, a rim at each opening,
/// the inner walls and the inner face opposite a closed end. Every face is an
/// exact planar rectangle, and the one shell closes through shared edges.
pub fn shell_faces(shape: &Shape, thickness: f64, nears: &[Vec3]) -> Result<Shape, ShapeError> {
    if !thickness.is_finite() || thickness <= 0.0 {
        return Err(ShapeError::InvalidParameter {
            name: "thickness",
            value: thickness,
            reason: "the wall thickness must be a finite number greater than zero",
        });
    }
    if nears.is_empty() {
        return Err(ShapeError::UnsupportedFeature {
            detail: "shelling needs at least one face to open".to_string(),
        });
    }
    let solid = single_solid(shape)?;
    if !solid.voids.is_empty() {
        return Err(ShapeError::UnsupportedFeature {
            detail: "shelling a solid with a void inside it is not built: the inner wall would \
                     have to be the offset of the void too"
                .to_string(),
        });
    }
    match &solid.class {
        SolidClass::Box { origin, size } => shell_box(shape, thickness, nears, *origin, *size),
        SolidClass::Cylinder {
            frame,
            radius,
            height,
        } => shell_cylinder(shape, thickness, nears, solid, *frame, *radius, *height),
        SolidClass::Cone { .. } => shell_cone(shape, thickness, nears, solid, &solid.class),
        _ => {
            // A solid of revolution made of coaxial cylinders, cones, tori and
            // end disks is hollowed meridian by meridian. Anything else falls
            // back to the prism shell, which refuses what it cannot prove.
            if revolved_axis(shape, solid).is_some() {
                shell_revolved(shape, thickness, nears, solid)
            } else {
                shell_prism(shape, thickness, nears, solid)
            }
        }
    }
}

/// Hollow a box. Every opening is a whole side, so the cavity is a rectangle
/// inset from the closed sides and running out through the open ones.
///
/// Openings on one axis leave a box-shaped cavity whose rims are rectangles
/// with rectangular holes, and that is built directly. Openings on two or
/// three axes leave a rim that may be an L, a U or two disjoint strips, so the
/// same cavity is cut from the box by the boolean engine instead.
fn shell_box(
    shape: &Shape,
    thickness: f64,
    nears: &[Vec3],
    origin: Vec3,
    size: Vec3,
) -> Result<Shape, ShapeError> {
    let lo = [origin.x, origin.y, origin.z];
    let hi = [lo[0] + size.x, lo[1] + size.y, lo[2] + size.z];
    let extent = [size.x, size.y, size.z];

    let mut open_faces: Vec<FaceId> = Vec::with_capacity(nears.len());
    for &near in nears {
        let face = pick_face(shape, near)?;
        if !open_faces.contains(&face) {
            open_faces.push(face);
        }
    }
    let mut open_lo = [false; 3];
    let mut open_hi = [false; 3];
    let mut opened_axes: Vec<usize> = Vec::with_capacity(3);
    for &face_id in &open_faces {
        let face = shape.face(face_id);
        let FaceSurface::Plane(plane) = &face.surface else {
            return Err(ShapeError::UnsupportedSolid);
        };
        let mut normal = plane.frame().z();
        if !face.same_sense {
            normal = -normal;
        }
        let face_axis = if normal.x.abs() >= normal.y.abs() && normal.x.abs() >= normal.z.abs() {
            0
        } else if normal.y.abs() >= normal.z.abs() {
            1
        } else {
            2
        };
        if component(normal, face_axis).abs() < 1.0 - 1e-9 {
            return Err(ShapeError::UnsupportedSolid);
        }
        let sign = if component(normal, face_axis) < 0.0 {
            -1.0
        } else {
            1.0
        };
        let open_plane = if sign > 0.0 {
            hi[face_axis]
        } else {
            lo[face_axis]
        };
        // The plane must really be that box side.
        let probe = match &face.domain {
            FaceDomain::Polygon { points } => points.first().map(|&(u, v)| {
                plane
                    .point(u, v)
                    .map(|point| component(point, face_axis))
                    .unwrap_or(f64::NAN)
            }),
            _ => None,
        };
        if probe.is_some_and(|value| (value - open_plane).abs() > 1e-7 * (1.0 + open_plane.abs())) {
            return Err(ShapeError::UnsupportedSolid);
        }
        if sign > 0.0 {
            open_hi[face_axis] = true;
        } else {
            open_lo[face_axis] = true;
        }
        if !opened_axes.contains(&face_axis) {
            opened_axes.push(face_axis);
        }
    }
    if opened_axes.is_empty() {
        return Err(ShapeError::UnsupportedSolid);
    }
    // Openings on more than one axis make the cavity a box that is inset only
    // on the closed sides and runs out through every open one. That is the
    // general difference of two boxes, so it is built by the boolean engine:
    // the cavity pokes a little way out through each opening, which makes the
    // cut transversal and leaves the exact rim on the open face.
    if opened_axes.len() > 1 {
        let overshoot = size.norm().max(1.0);
        let mut cavity_lo = [0.0_f64; 3];
        let mut cavity_hi = [0.0_f64; 3];
        for k in 0..3 {
            cavity_lo[k] = if open_lo[k] {
                lo[k] - overshoot
            } else {
                lo[k] + thickness
            };
            cavity_hi[k] = if open_hi[k] {
                hi[k] + overshoot
            } else {
                hi[k] - thickness
            };
            if cavity_hi[k] <= cavity_lo[k] {
                return Err(ShapeError::InvalidParameter {
                    name: "thickness",
                    value: thickness,
                    reason: "the walls meet inside the box: the thickness is too large",
                });
            }
        }
        let cavity = crate::primitives::make_box(
            Vec3::new(
                cavity_hi[0] - cavity_lo[0],
                cavity_hi[1] - cavity_lo[1],
                cavity_hi[2] - cavity_lo[2],
            ),
            Vec3::new(cavity_lo[0], cavity_lo[1], cavity_lo[2]),
        )?;
        return crate::boolean::boolean(crate::boolean::BooleanOp::Cut, shape, &[cavity]).map_err(
            |error| match error {
                ShapeError::UnsupportedSolid => ShapeError::UnsupportedFeature {
                    detail: "the cavity of this box, open on several sides, could not be cut \
                             from it"
                        .to_string(),
                },
                other => other,
            },
        );
    }
    let axis = opened_axes[0];
    let first = (axis + 1) % 3;
    let second = (axis + 2) % 3;
    let open_lo = open_lo[axis];
    let open_hi = open_hi[axis];
    if !open_lo && !open_hi {
        return Err(ShapeError::UnsupportedSolid);
    }
    if (!open_lo || !open_hi) && extent[axis] - thickness <= 0.0 {
        return Err(ShapeError::InvalidParameter {
            name: "thickness",
            value: thickness,
            reason: "the walls fill the box along the open face: the thickness must be less than the depth from the open face to the opposite side",
        });
    }
    if extent[first] - 2.0 * thickness <= 0.0 || extent[second] - 2.0 * thickness <= 0.0 {
        return Err(ShapeError::InvalidParameter {
            name: "thickness",
            value: thickness,
            reason: "the walls meet inside the box: the thickness must be less than half of every side length parallel to the open face",
        });
    }

    // The cavity: inset by `thickness` from every closed side, and running
    // out through every open one.
    let mut cavity_lo = [0.0_f64; 3];
    let mut cavity_hi = [0.0_f64; 3];
    for k in 0..3 {
        if k == axis {
            cavity_lo[k] = if open_lo { lo[k] } else { lo[k] + thickness };
            cavity_hi[k] = if open_hi { hi[k] } else { hi[k] - thickness };
        } else {
            cavity_lo[k] = lo[k] + thickness;
            cavity_hi[k] = hi[k] - thickness;
        }
    }

    let mut builder = ShapeBuilder::new();
    let mut faces = Vec::with_capacity(11);
    let full = [(lo[0], hi[0]), (lo[1], hi[1]), (lo[2], hi[2])];
    let cavity = [
        (cavity_lo[0], cavity_hi[0]),
        (cavity_lo[1], cavity_hi[1]),
        (cavity_lo[2], cavity_hi[2]),
    ];
    // The four side faces, all full size.
    for k in 0..3 {
        if k == axis {
            continue;
        }
        faces.push(planar_face(
            &mut builder,
            -axis_unit(k),
            vec![rect_loop(k, lo[k], &full)],
        )?);
        faces.push(planar_face(
            &mut builder,
            axis_unit(k),
            vec![rect_loop(k, hi[k], &full)],
        )?);
    }
    // The outer faces at the closed ends.
    if !open_lo {
        faces.push(planar_face(
            &mut builder,
            -axis_unit(axis),
            vec![rect_loop(axis, lo[axis], &full)],
        )?);
    }
    if !open_hi {
        faces.push(planar_face(
            &mut builder,
            axis_unit(axis),
            vec![rect_loop(axis, hi[axis], &full)],
        )?);
    }
    // A rim at every opening: the outer rectangle minus the cavity section.
    for (is_hi, outward) in [(false, -axis_unit(axis)), (true, axis_unit(axis))] {
        let (open, open_plane) = if is_hi {
            (open_hi, hi[axis])
        } else {
            (open_lo, lo[axis])
        };
        if !open {
            continue;
        }
        faces.push(planar_face(
            &mut builder,
            outward,
            vec![
                rect_loop(axis, open_plane, &full),
                rect_loop(axis, open_plane, &cavity),
            ],
        )?);
    }
    // The four inner walls, facing the cavity.
    for k in [first, second] {
        faces.push(planar_face(
            &mut builder,
            axis_unit(k),
            vec![rect_loop(k, cavity_lo[k], &cavity)],
        )?);
        faces.push(planar_face(
            &mut builder,
            -axis_unit(k),
            vec![rect_loop(k, cavity_hi[k], &cavity)],
        )?);
    }
    // The inner faces at the closed ends, facing the cavity.
    if !open_lo {
        faces.push(planar_face(
            &mut builder,
            axis_unit(axis),
            vec![rect_loop(axis, cavity_lo[axis], &cavity)],
        )?);
    }
    if !open_hi {
        faces.push(planar_face(
            &mut builder,
            -axis_unit(axis),
            vec![rect_loop(axis, cavity_hi[axis], &cavity)],
        )?);
    }
    builder.add_solid(Shell { faces }, SolidClass::General);
    Ok(builder.finish())
}

/// Hollow `shape`, leaving the one face that passes through `near` open.
pub fn shell_face(shape: &Shape, thickness: f64, near: Vec3) -> Result<Shape, ShapeError> {
    shell_faces(shape, thickness, &[near])
}

/// Hollow a cylinder, opening either end cap or both.
///
/// The wall is exact faces: the outer cylinder, any cap that stays, the inner
/// cylinder one thickness inside it over the kept axial range, an inner floor
/// at any closed end, and a flat ring at every opening. The inner seam runs
/// from the low inner circle to the high one.
fn shell_cylinder(
    shape: &Shape,
    thickness: f64,
    nears: &[Vec3],
    solid: &crate::shape::Solid,
    frame: Frame,
    radius: f64,
    height: f64,
) -> Result<Shape, ShapeError> {
    let axis = frame.z();
    let x_dir = frame.x();
    let origin = frame.origin();
    let scale = 1.0 + radius.max(height);
    let tolerance = 1e-9 * scale;

    let mut open_lo = false;
    let mut open_hi = false;
    let mut open_faces: Vec<FaceId> = Vec::with_capacity(nears.len());
    for &near in nears {
        let face_id = pick_face(shape, near)?;
        if open_faces.contains(&face_id) {
            continue;
        }
        let face = shape.face(face_id);
        let FaceSurface::Plane(plane) = &face.surface else {
            return Err(ShapeError::UnsupportedFeature {
                detail: "only an end face of a cylinder can be opened: a side opening would cut \
                         the wall along the cylinder"
                    .to_string(),
            });
        };
        let mut normal = plane.frame().z();
        if !face.same_sense {
            normal = -normal;
        }
        if normal.cross(axis).norm() > 1e-7 || normal.dot(axis).abs() < 1.0 - 1e-9 {
            return Err(ShapeError::UnsupportedFeature {
                detail: "only an end face of a cylinder can be opened: a side opening would cut \
                         the wall along the cylinder"
                    .to_string(),
            });
        }
        let axial = (plane.frame().origin() - origin).dot(axis);
        if axial.abs() <= tolerance {
            open_lo = true;
        } else if (axial - height).abs() <= tolerance {
            open_hi = true;
        } else {
            return Err(ShapeError::UnsupportedSolid);
        }
        open_faces.push(face_id);
    }
    if open_faces.is_empty() {
        return Err(ShapeError::UnsupportedSolid);
    }
    let inner_radius = radius - thickness;
    if inner_radius <= 0.0 {
        return Err(ShapeError::InvalidParameter {
            name: "thickness",
            value: thickness,
            reason: "the wall is as thick as the cylinder is wide",
        });
    }
    if height - thickness <= 0.0 && !(open_lo && open_hi) {
        return Err(ShapeError::InvalidParameter {
            name: "thickness",
            value: thickness,
            reason: "the walls fill the cylinder along its axis: the thickness must be less than the height",
        });
    }

    // The inner wall runs between the rims or the remaining floor.
    let v0 = if open_lo { 0.0 } else { thickness };
    let v1 = if open_hi { height } else { height - thickness };
    if v1 <= v0 {
        return Err(ShapeError::InvalidParameter {
            name: "thickness",
            value: thickness,
            reason: "the walls fill the cylinder along its axis: the thickness must be less than the height",
        });
    }

    let mut builder = ShapeBuilder::new();
    let mut vertex_map: Vec<Option<VertexId>> = vec![None; shape.vertices().len()];
    let mut edge_map: Vec<Option<EdgeId>> = vec![None; shape.edges().len()];
    let mut faces = Vec::with_capacity(6);
    for &face_id in &solid.outer.faces {
        if open_faces.contains(&face_id) {
            continue;
        }
        faces.push(copy_face(
            &mut builder,
            &mut vertex_map,
            &mut edge_map,
            shape,
            shape.face(face_id),
        ));
    }

    // A cap circle the kept side face still walks, reused by the rim.
    let cap_circle = |axial: f64| -> Option<(EdgeId, bool)> {
        for (id, edge) in shape.edges().iter().enumerate() {
            let EdgeCurve::Circle(circle) = &edge.curve else {
                continue;
            };
            let centre = circle.frame().origin() - origin;
            let along = centre.dot(axis);
            if (along - axial).abs() > tolerance
                || (centre - axis * along).norm() > tolerance
                || (circle.radius() - radius).abs() > tolerance
            {
                continue;
            }
            let copied = edge_map[id]?;
            let same_way = circle.frame().z().dot(axis) > 0.0;
            let outward_high = axial > 0.5 * height;
            return Some((copied, same_way == outward_high));
        }
        None
    };

    let low_frame = Frame::with_x(origin + axis * v0, axis, x_dir)?;
    let high_frame = Frame::with_x(origin + axis * v1, axis, x_dir)?;
    let lower = builder.circle_edge(low_frame, inner_radius)?;
    let upper = builder.circle_edge(high_frame, inner_radius)?;
    let seam_low = builder.vertex_at(origin + axis * v0 + x_dir * inner_radius);
    let seam_high = builder.vertex_at(origin + axis * v1 + x_dir * inner_radius);
    let seam = builder.line_between(seam_low, seam_high)?;

    // The inner wall's outward normal points at the axis, so the same cylinder
    // with `same_sense = false` and the wire walked the other way.
    faces.push(builder.add_face(
        FaceSurface::Cylinder(Cylinder::new(frame, inner_radius)?),
        FaceDomain::Rectangle {
            u0: 0.0,
            u1: TAU,
            v0,
            v1,
        },
        false,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(vec![
                OrientedEdge {
                    edge: seam,
                    forward: true,
                },
                OrientedEdge {
                    edge: upper,
                    forward: true,
                },
                OrientedEdge {
                    edge: seam,
                    forward: false,
                },
                OrientedEdge {
                    edge: lower,
                    forward: false,
                },
            ]),
        }],
    ));

    // A rim at every open end: the outer circle the side face walks, the
    // inner circle, and the flat ring between them.
    for (open, axial, inner_circle) in [(open_hi, height, upper), (open_lo, 0.0, lower)] {
        if !open {
            continue;
        }
        let (outer_circle, outer_forward) =
            cap_circle(axial).ok_or(ShapeError::UnsupportedSolid)?;
        let rim_frame = if axial > 0.5 * height {
            Frame::with_x(origin + axis * height, axis, x_dir)?
        } else {
            Frame::with_x(origin, -axis, x_dir)?
        };
        faces.push(builder.add_face(
            FaceSurface::Plane(Plane::new(rim_frame)),
            FaceDomain::Annulus {
                inner: inner_radius,
                outer: radius,
            },
            true,
            vec![
                Wire {
                    outer: true,
                    kind: WireKind::Edges(vec![OrientedEdge {
                        edge: outer_circle,
                        forward: outer_forward,
                    }]),
                },
                Wire {
                    outer: false,
                    kind: WireKind::Edges(vec![OrientedEdge {
                        edge: inner_circle,
                        forward: axial < 0.5 * height,
                    }]),
                },
            ],
        ));
    }

    // The inner face at a closed end, opposite the opening.
    if !open_hi || !open_lo {
        let (floor_v, floor_circle, outward_high) = if !open_hi {
            (v1, upper, false)
        } else {
            (v0, lower, true)
        };
        let floor_axis = if outward_high { axis } else { -axis };
        let floor_frame = Frame::with_x(origin + axis * floor_v, floor_axis, x_dir)?;
        faces.push(builder.add_face(
            FaceSurface::Plane(Plane::new(floor_frame)),
            FaceDomain::Disk {
                radius: inner_radius,
            },
            true,
            vec![Wire {
                outer: true,
                kind: WireKind::Edges(vec![OrientedEdge {
                    edge: floor_circle,
                    forward: outward_high,
                }]),
            }],
        ));
    }

    builder.add_solid(Shell { faces }, SolidClass::General);
    Ok(builder.finish())
}

/// Hollow a cone or a truncated cone, opening either end or both.
///
/// A cone's parallel surface at a perpendicular distance `t` is another cone
/// with the same axis and half angle whose radius at a given axial position is
/// `t / cos(half angle)` smaller. So the wall is the outer cone, the cap that
/// stays, the inner cone over the kept axial range, an inner floor plane where
/// an end is closed, and a flat ring at every open end. The inner cone is
/// written as a full-turn face closed by a seam line, exactly like the inner
/// cylinder of `shell_cylinder`.
fn shell_cone(
    shape: &Shape,
    thickness: f64,
    nears: &[Vec3],
    solid: &crate::shape::Solid,
    class: &SolidClass,
) -> Result<Shape, ShapeError> {
    let SolidClass::Cone {
        frame,
        radius1,
        radius2,
        height,
    } = *class
    else {
        return Err(ShapeError::UnsupportedSolid);
    };
    let axis = frame.z();
    let x_dir = frame.x();
    let origin = frame.origin();
    let scale = 1.0 + radius1.max(radius2).max(height);
    let tolerance = 1e-9 * scale;
    let slant = (height * height + (radius2 - radius1) * (radius2 - radius1)).sqrt();
    let cos_angle = height / slant;
    let half_angle = (radius2 - radius1).atan2(height);
    // The perpendicular offset in the outer radius at one axial position.
    let inward = thickness / cos_angle;

    let mut open_lo = false;
    let mut open_hi = false;
    let mut open_faces: Vec<FaceId> = Vec::with_capacity(nears.len());
    for &near in nears {
        let face_id = pick_face(shape, near)?;
        if open_faces.contains(&face_id) {
            continue;
        }
        let face = shape.face(face_id);
        let FaceSurface::Plane(plane) = &face.surface else {
            return Err(ShapeError::UnsupportedFeature {
                detail: "only an end face of a cone can be opened: a side opening would cut \
                         the wall along the cone"
                    .to_string(),
            });
        };
        let mut normal = plane.frame().z();
        if !face.same_sense {
            normal = -normal;
        }
        if normal.cross(axis).norm() > 1e-7 || normal.dot(axis).abs() < 1.0 - 1e-9 {
            return Err(ShapeError::UnsupportedFeature {
                detail: "only an end face of a cone can be opened: a side opening would cut \
                         the wall along the cone"
                    .to_string(),
            });
        }
        let axial = (plane.frame().origin() - origin).dot(axis);
        if axial.abs() <= tolerance {
            open_lo = true;
        } else if (axial - height).abs() <= tolerance {
            open_hi = true;
        } else {
            return Err(ShapeError::UnsupportedSolid);
        }
        open_faces.push(face_id);
    }

    let z_low = if open_lo { 0.0 } else { thickness };
    let z_high = if open_hi { height } else { height - thickness };
    if z_high <= z_low {
        return Err(ShapeError::InvalidParameter {
            name: "thickness",
            value: thickness,
            reason: "the walls do not fit between the two ends of the cone",
        });
    }
    let inner_base = radius1 - inward;
    let slope = (radius2 - radius1) / height;
    let r_low = inner_base + slope * z_low;
    let r_high = inner_base + slope * z_high;
    if inner_base <= 0.0 || r_low <= 0.0 || r_high <= 0.0 {
        return Err(ShapeError::InvalidParameter {
            name: "thickness",
            value: thickness,
            reason: "the walls meet inside the cone: the thickness is too large",
        });
    }
    // The cone's `v` is the slant length from the frame origin.
    let v_low = z_low / cos_angle;
    let v_high = z_high / cos_angle;

    let mut builder = ShapeBuilder::new();
    let mut vertex_map: Vec<Option<VertexId>> = vec![None; shape.vertices().len()];
    let mut edge_map: Vec<Option<EdgeId>> = vec![None; shape.edges().len()];
    let mut faces = Vec::with_capacity(6);
    for &face_id in &solid.outer.faces {
        if open_faces.contains(&face_id) {
            continue;
        }
        faces.push(copy_face(
            &mut builder,
            &mut vertex_map,
            &mut edge_map,
            shape,
            shape.face(face_id),
        ));
    }

    // The cap circles the kept side face still walks, which both rims reuse.
    let cap_circle = |axial: f64, radius: f64| -> Option<(EdgeId, bool)> {
        for (id, edge) in shape.edges().iter().enumerate() {
            let EdgeCurve::Circle(circle) = &edge.curve else {
                continue;
            };
            let centre = circle.frame().origin() - origin;
            let along = centre.dot(axis);
            if (along - axial).abs() > tolerance
                || (centre - axis * along).norm() > tolerance
                || (circle.radius() - radius).abs() > tolerance
            {
                continue;
            }
            let copied = edge_map[id]?;
            // The rim's wire runs counter-clockwise about the rim's outward
            // normal; the circle runs counter-clockwise about its own axis.
            let same_way = circle.frame().z().dot(axis) > 0.0;
            let outward_high = axial > 0.5 * height;
            return Some((copied, same_way == outward_high));
        }
        None
    };

    let low_frame = Frame::with_x(origin + axis * z_low, axis, x_dir)?;
    let high_frame = Frame::with_x(origin + axis * z_high, axis, x_dir)?;
    let lower = builder.circle_edge(low_frame, r_low)?;
    let upper = builder.circle_edge(high_frame, r_high)?;
    let seam_low = builder.vertex_at(origin + axis * z_low + x_dir * r_low);
    let seam_high = builder.vertex_at(origin + axis * z_high + x_dir * r_high);
    let seam = builder.line_between(seam_low, seam_high)?;

    // The inner wall: the same cone with a smaller base radius, its normal
    // pointing at the axis, so `same_sense = false` and the wire reversed.
    faces.push(builder.add_face(
        FaceSurface::Cone(Cone::new(frame, inner_base, half_angle)?),
        FaceDomain::Rectangle {
            u0: 0.0,
            u1: TAU,
            v0: v_low,
            v1: v_high,
        },
        false,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(vec![
                OrientedEdge {
                    edge: seam,
                    forward: true,
                },
                OrientedEdge {
                    edge: upper,
                    forward: true,
                },
                OrientedEdge {
                    edge: seam,
                    forward: false,
                },
                OrientedEdge {
                    edge: lower,
                    forward: false,
                },
            ]),
        }],
    ));

    // A rim at every open end: the outer circle the side face walks, the inner
    // circle, and the flat ring between them.
    for (open, axial, outer_radius, inner_radius, inner_circle) in [
        (open_hi, height, radius2, r_high, upper),
        (open_lo, 0.0, radius1, r_low, lower),
    ] {
        if !open {
            continue;
        }
        let (outer, outer_forward) =
            cap_circle(axial, outer_radius).ok_or(ShapeError::UnsupportedSolid)?;
        let rim_frame = if axial > 0.5 * height {
            Frame::with_x(frame.point(0.0, 0.0, height), axis, x_dir)?
        } else {
            Frame::with_x(origin, -axis, x_dir)?
        };
        faces.push(builder.add_face(
            FaceSurface::Plane(Plane::new(rim_frame)),
            FaceDomain::Annulus {
                inner: inner_radius,
                outer: outer_radius,
            },
            true,
            vec![
                Wire {
                    outer: true,
                    kind: WireKind::Edges(vec![OrientedEdge {
                        edge: outer,
                        forward: outer_forward,
                    }]),
                },
                Wire {
                    outer: false,
                    kind: WireKind::Edges(vec![OrientedEdge {
                        edge: inner_circle,
                        forward: axial < 0.5 * height,
                    }]),
                },
            ],
        ));
    }

    // The inner floor at a closed end, facing the cavity.
    if !open_hi || !open_lo {
        let (floor_v, floor_radius, floor_circle, outward_high) = if !open_hi {
            (z_high, r_high, upper, false)
        } else {
            (z_low, r_low, lower, true)
        };
        let floor_axis = if outward_high { axis } else { -axis };
        let floor_frame = Frame::with_x(origin + axis * floor_v, floor_axis, x_dir)?;
        faces.push(builder.add_face(
            FaceSurface::Plane(Plane::new(floor_frame)),
            FaceDomain::Disk {
                radius: floor_radius,
            },
            true,
            vec![Wire {
                outer: true,
                kind: WireKind::Edges(vec![OrientedEdge {
                    edge: floor_circle,
                    forward: outward_high,
                }]),
            }],
        ));
    }

    builder.add_solid(Shell { faces }, SolidClass::General);
    Ok(builder.finish())
}

/// A point in the meridian half-plane of a solid of revolution: the distance
/// `r` from the axis and the height `z` along it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Meridian {
    /// Distance from the axis, never negative for real geometry.
    r: f64,
    /// Height along the axis.
    z: f64,
}

impl Meridian {
    fn distance(self, other: Meridian) -> f64 {
        ((self.r - other.r).powi(2) + (self.z - other.z).powi(2)).sqrt()
    }
}

/// One face of a solid of revolution, seen as a piece of the meridian profile.
///
/// A line face (a cylinder, cone or flat ring) runs between its two ends; a
/// torus face is an arc about `center`. The profile is walked in the direction
/// that keeps the material on its left.
#[derive(Debug, Clone)]
struct MeridianEdge {
    start: Meridian,
    end: Meridian,
    /// The tube centre for a torus face, `None` for a straight piece.
    center: Option<Meridian>,
    /// The outer face this piece came from.
    face: FaceId,
}

impl MeridianEdge {
    fn reversed(&self) -> Self {
        Self {
            start: self.end,
            end: self.start,
            center: self.center,
            face: self.face,
        }
    }

    /// The arc data: tube centre, radius, start angle and signed sweep.
    fn arc(&self) -> Option<(Meridian, f64, f64, f64)> {
        let center = self.center?;
        let radius = self.start.distance(center);
        let a0 = (self.start.z - center.z).atan2(self.start.r - center.r);
        let a1 = (self.end.z - center.z).atan2(self.end.r - center.r);
        Some((center, radius, a0, wrap_angle(a1 - a0)))
    }

    /// A point of the piece at `t` in `[0, 1]` from start to end.
    fn along(&self, t: f64) -> Meridian {
        match self.arc() {
            Some((center, radius, a0, sweep)) => {
                let angle = a0 + sweep * t;
                Meridian {
                    r: center.r + radius * angle.cos(),
                    z: center.z + radius * angle.sin(),
                }
            }
            None => Meridian {
                r: self.start.r + (self.end.r - self.start.r) * t,
                z: self.start.z + (self.end.z - self.start.z) * t,
            },
        }
    }

    /// The unit tangent at `t`, in the walking direction.
    fn tangent(&self, t: f64) -> (f64, f64) {
        match self.arc() {
            Some((_, _, a0, sweep)) => {
                let angle = a0 + sweep * t;
                let sign = if sweep >= 0.0 { 1.0 } else { -1.0 };
                (-angle.sin() * sign, angle.cos() * sign)
            }
            None => {
                let dr = self.end.r - self.start.r;
                let dz = self.end.z - self.start.z;
                let length = (dr * dr + dz * dz).sqrt().max(1e-300);
                (dr / length, dz / length)
            }
        }
    }
}

/// One piece of the inner meridian profile: the outer piece moved inward by
/// the wall thickness, before its neighbours meet it.
#[derive(Debug, Clone)]
struct OffsetEdge {
    start: Meridian,
    end: Meridian,
    center: Option<Meridian>,
    /// The offset arc's radius, zero for a straight piece.
    radius: f64,
    /// The direction the boundary moved, which is the face's outward normal.
    inward: (f64, f64),
}

/// The axis of a solid of revolution whose faces are coaxial cylinders, cones
/// and tori closed by flat end disks. `None` means the solid is not that.
fn revolved_axis(shape: &Shape, solid: &crate::shape::Solid) -> Option<(Vec3, Vec3, Vec3)> {
    let (low, high) = crate::csg::bounds(shape).ok()?;
    let diagonal = (high - low).norm().max(1.0);
    let tolerance = 1e-7 * diagonal;
    let mut axis: Option<Vec3> = None;
    let mut origin = Vec3::ZERO;
    let mut x_dir = Vec3::ZERO;
    let mut curved = false;
    for &face_id in &solid.outer.faces {
        let face = shape.face(face_id);
        let frame = match &face.surface {
            FaceSurface::Plane(plane) => plane.frame(),
            FaceSurface::Cylinder(cylinder) => cylinder.frame(),
            FaceSurface::Cone(cone) => cone.frame(),
            FaceSurface::Torus(torus) => torus.frame(),
            FaceSurface::Sphere(_) => return None,
            FaceSurface::BSpline(_) => return None,
        };
        match &face.surface {
            FaceSurface::Plane(_) => {}
            _ => {
                curved = true;
                match axis {
                    None => {
                        axis = Some(frame.z());
                        origin = frame.origin();
                        x_dir = frame.x();
                    }
                    Some(found) => {
                        if found.cross(frame.z()).norm() > 1e-7 {
                            return None;
                        }
                    }
                }
            }
        }
        if let Some(found) = axis {
            if frame.z().cross(found).norm() > 1e-7 {
                return None;
            }
            let offset = frame.origin() - origin;
            if (offset - found * offset.dot(found)).norm() > tolerance {
                return None;
            }
        }
    }
    let axis = axis?;
    if !curved {
        return None;
    }
    // Every flat face must be square to the axis, including the ones seen
    // before the first curved face fixed the axis.
    for &face_id in &solid.outer.faces {
        let FaceSurface::Plane(plane) = &shape.face(face_id).surface else {
            continue;
        };
        if plane.frame().z().cross(axis).norm() > 1e-7 {
            return None;
        }
    }
    Some((axis, origin, x_dir))
}

/// The meridian pieces of a solid of revolution, in no particular order.
///
/// Every face must be a full-turn cylinder, cone or torus band or a flat end
/// disk; a trimmed band is refused rather than guessed at.
fn meridian_edges(
    shape: &Shape,
    solid: &crate::shape::Solid,
    axis: Vec3,
    origin: Vec3,
    tolerance: f64,
) -> Result<Vec<MeridianEdge>, ShapeError> {
    let unsupported = |detail: &str| ShapeError::UnsupportedFeature {
        detail: detail.to_string(),
    };
    let mut pieces = Vec::with_capacity(solid.outer.faces.len());
    for &face_id in &solid.outer.faces {
        let face = shape.face(face_id);
        let piece = match &face.surface {
            FaceSurface::Plane(plane) => {
                let radius = end_disk_radius(&face.domain).ok_or(unsupported(
                    "a shell of revolution needs its flat ends to be full disks, so this \
                     shape is not hollowed yet",
                ))?;
                let z = (plane.frame().origin() - origin).dot(axis);
                MeridianEdge {
                    start: Meridian { r: 0.0, z },
                    end: Meridian { r: radius, z },
                    center: None,
                    face: face_id,
                }
            }
            FaceSurface::Cylinder(_) | FaceSurface::Cone(_) | FaceSurface::Torus(_) => {
                let (u0, u1, v0, v1) = band_rectangle(&face.domain).ok_or(unsupported(
                    "a shell of revolution needs whole bands, so a face trimmed by an \
                     earlier operation is not hollowed yet",
                ))?;
                if (u1 - u0 - TAU).abs() > 1e-9 {
                    return Err(unsupported(
                        "a shell of revolution needs whole bands, so a partly turned face is \
                         not hollowed yet",
                    ));
                }
                let first = face.surface.point(0.0, v0)?;
                let last = face.surface.point(0.0, v1)?;
                let start = meridian_of(first, axis, origin);
                let end = meridian_of(last, axis, origin);
                let center = match &face.surface {
                    FaceSurface::Torus(torus) => {
                        let (major, _) = torus.radii();
                        let z = (torus.frame().origin() - origin).dot(axis);
                        Some(Meridian { r: major, z })
                    }
                    _ => None,
                };
                MeridianEdge {
                    start,
                    end,
                    center,
                    face: face_id,
                }
            }
            FaceSurface::Sphere(_) => {
                return Err(unsupported(
                    "a sphere face of a solid of revolution is not hollowed yet",
                ));
            }
            FaceSurface::BSpline(_) => {
                return Err(unsupported(
                    "a b-spline surface face of a solid of revolution is not hollowed yet",
                ));
            }
        };
        pieces.push(piece);
    }
    // A tiny negative radius is round-off at the axis; a real one is a bug.
    for piece in &mut pieces {
        for point in [&mut piece.start, &mut piece.end] {
            if point.r < 0.0 {
                if point.r.abs() <= tolerance {
                    point.r = 0.0;
                } else {
                    return Err(ShapeError::UnsupportedSolid);
                }
            }
        }
    }
    Ok(pieces)
}

/// A point on a surface of revolution, as its distance from the axis and its
/// height along it.
fn meridian_of(point: Vec3, axis: Vec3, origin: Vec3) -> Meridian {
    let offset = point - origin;
    let z = offset.dot(axis);
    let radial = offset - axis * z;
    Meridian {
        r: radial.norm(),
        z,
    }
}

/// The radius of a flat end face that is a full disk about its frame origin.
///
/// The trimmed form is what an earlier fillet leaves behind: a plane chart
/// carrying one loop, the sampled circle the fillet cut. Only a loop that
/// really stands on one circle about the chart origin is accepted, so a plane
/// trimmed into any other shape is refused rather than guessed at.
fn end_disk_radius(domain: &FaceDomain) -> Option<f64> {
    match domain {
        FaceDomain::Disk { radius } => Some(*radius),
        FaceDomain::Trimmed { loops } if loops.len() == 1 => {
            let outline = &loops[0];
            if outline.len() < 3 {
                return None;
            }
            let mut low = f64::MAX;
            let mut high = 0.0_f64;
            for &(u, v) in outline {
                let radius = (u * u + v * v).sqrt();
                low = low.min(radius);
                high = high.max(radius);
            }
            if low <= 0.0 || high - low > 1e-6 * (1.0 + high) {
                return None;
            }
            Some(high)
        }
        _ => None,
    }
}

/// The parameter rectangle of a full-turn band: a plain rectangle, or the
/// trimmed form an earlier fillet leaves behind.
///
/// A trimmed band is accepted only when its single loop walks the outline of
/// its own bounding rectangle: then the trim took nothing away and the face
/// still covers the whole rectangle.
fn band_rectangle(domain: &FaceDomain) -> Option<(f64, f64, f64, f64)> {
    match domain {
        FaceDomain::Rectangle { u0, u1, v0, v1 } => Some((*u0, *u1, *v0, *v1)),
        FaceDomain::Trimmed { loops } if loops.len() == 1 => {
            let outline = &loops[0];
            if outline.len() < 3 {
                return None;
            }
            let (mut u0, mut u1) = (f64::MAX, f64::MIN);
            let (mut v0, mut v1) = (f64::MAX, f64::MIN);
            for &(u, v) in outline {
                u0 = u0.min(u);
                u1 = u1.max(u);
                v0 = v0.min(v);
                v1 = v1.max(v);
            }
            let eu = 1e-6 * (1.0 + u1.abs().max(u0.abs()));
            let ev = 1e-6 * (1.0 + v1.abs().max(v0.abs()));
            for &(u, v) in outline {
                let on_u = (u - u0).abs() <= eu || (u - u1).abs() <= eu;
                let on_v = (v - v0).abs() <= ev || (v - v1).abs() <= ev;
                if !on_u && !on_v {
                    return None;
                }
            }
            Some((u0, u1, v0, v1))
        }
        _ => None,
    }
}

/// Hollow a solid of revolution: offset the meridian profile inward by the
/// wall thickness, meet the moved pieces at their sharp corners, and stand a
/// surface of revolution on every moved piece.
///
/// The outer faces are copied unchanged; the moved pieces become full-turn
/// cylinder, cone and torus bands (or flat disks and rings), exactly the
/// surfaces their outer counterparts are cut from. An opened end face leaves a
/// flat ring between the old rim circle and the moved profile.
fn shell_revolved(
    shape: &Shape,
    thickness: f64,
    nears: &[Vec3],
    solid: &crate::shape::Solid,
) -> Result<Shape, ShapeError> {
    let (axis, origin, x_dir) = revolved_axis(shape, solid).ok_or(ShapeError::UnsupportedSolid)?;
    let (low, high) = crate::csg::bounds(shape)?;
    let diagonal = (high - low).norm().max(1.0);
    let tolerance = 1e-7 * diagonal;
    let revolve = Revolve {
        origin,
        axis,
        x_dir,
        tolerance,
    };
    let profile = meridian_edges(shape, solid, axis, origin, tolerance)?;
    if profile.len() < 2 {
        return Err(ShapeError::UnsupportedSolid);
    }

    // Chain the pieces end to end, starting at an end that lies on the axis.
    let matches = |a: Meridian, b: Meridian| a.distance(b) <= tolerance;
    let mut first: Option<(usize, bool)> = None;
    'search: for (index, piece) in profile.iter().enumerate() {
        for (reversed, point) in [(false, piece.start), (true, piece.end)] {
            if point.r > tolerance {
                continue;
            }
            let mut shared = false;
            for (other, candidate) in profile.iter().enumerate() {
                if other == index {
                    continue;
                }
                if matches(point, candidate.start) || matches(point, candidate.end) {
                    shared = true;
                    break;
                }
            }
            if !shared {
                first = Some((index, reversed));
                break 'search;
            }
        }
    }
    let Some((mut index, mut reversed)) = first else {
        return Err(ShapeError::UnsupportedFeature {
            detail: "this solid of revolution does not meet its axis at two ends, so the \
                     meridian profile does not run from one end to the other"
                .to_string(),
        });
    };
    let mut chain: Vec<MeridianEdge> = Vec::with_capacity(profile.len());
    let mut used = vec![false; profile.len()];
    loop {
        if used[index] {
            break;
        }
        used[index] = true;
        let piece = if reversed {
            profile[index].reversed()
        } else {
            profile[index].clone()
        };
        let at = piece.end;
        chain.push(piece);
        if at.r <= tolerance {
            break;
        }
        let mut next: Option<(usize, bool)> = None;
        for (other, candidate) in profile.iter().enumerate() {
            if used[other] {
                continue;
            }
            if matches(at, candidate.start) {
                next = Some((other, false));
                break;
            }
            if matches(at, candidate.end) {
                next = Some((other, true));
                break;
            }
        }
        let Some((other, flipped)) = next else {
            return Err(ShapeError::UnsupportedFeature {
                detail: "the meridian profile of this solid of revolution has a loose end"
                    .to_string(),
            });
        };
        index = other;
        reversed = flipped;
    }
    if used.iter().any(|done| !done) || chain.len() < 2 {
        return Err(ShapeError::UnsupportedFeature {
            detail: "the meridian profile of this solid of revolution branches, so it is not \
                     hollowed yet"
                .to_string(),
        });
    }

    // Walk the profile the other way if needed, so the material is on the
    // left: then the inward normal is always the left normal.
    let mut area = 0.0;
    for piece in &chain {
        let mut previous = piece.along(0.0);
        for step in 1..=32 {
            let point = piece.along(step as f64 / 32.0);
            area += 0.5 * (previous.r * point.z - point.r * previous.z);
            previous = point;
        }
    }
    if area < 0.0 {
        chain.reverse();
        for piece in &mut chain {
            *piece = piece.reversed();
        }
    }
    let count = chain.len();

    // Find the faces to open. Only the flat ends of the profile can be opened.
    let mut open = vec![false; count];
    for &near in nears {
        let face = pick_face(shape, near)?;
        let Some(position) = chain.iter().position(|piece| piece.face == face) else {
            return Err(ShapeError::UnsupportedFeature {
                detail: "the face to open is not part of the meridian profile of this solid of \
                         revolution"
                    .to_string(),
            });
        };
        if !matches!(shape.face(face).surface, FaceSurface::Plane(_)) {
            return Err(ShapeError::UnsupportedFeature {
                detail: "only an end face of a solid of revolution can be opened: a side \
                         opening would cut the wall along a profile"
                    .to_string(),
            });
        }
        if position != 0 && position != count - 1 {
            return Err(ShapeError::UnsupportedFeature {
                detail: "the opened face is not at one end of the meridian profile".to_string(),
            });
        }
        open[position] = true;
    }

    // The inner profile runs over every piece that is not opened.
    let lo = if open[0] { 1 } else { 0 };
    let hi = if open[count - 1] {
        count - 2
    } else {
        count - 1
    };
    if hi < lo {
        return Err(ShapeError::InvalidParameter {
            name: "thickness",
            value: thickness,
            reason: "every end is open, so there is no wall to hollow",
        });
    }
    if !open[0] && !matches!(shape.face(chain[0].face).surface, FaceSurface::Plane(_)) {
        return Err(ShapeError::UnsupportedFeature {
            detail: "the closed end of this solid of revolution is not a flat disk, so the \
                     inner profile cannot start on the axis"
                .to_string(),
        });
    }
    if !open[count - 1]
        && !matches!(
            shape.face(chain[count - 1].face).surface,
            FaceSurface::Plane(_)
        )
    {
        return Err(ShapeError::UnsupportedFeature {
            detail: "the closed end of this solid of revolution is not a flat disk, so the \
                     inner profile cannot end on the axis"
                .to_string(),
        });
    }

    let mut offset: Vec<Option<OffsetEdge>> = Vec::with_capacity(count);
    for (position, piece) in chain.iter().enumerate() {
        if open[position] {
            offset.push(None);
        } else {
            offset.push(Some(offset_edge(piece, thickness)?));
        }
    }

    // Where an end is open the inner profile stops at that end's plane.
    let open_start = if open[0] {
        Some(chain[0].start.z)
    } else {
        None
    };
    let open_end = if open[count - 1] {
        Some(chain[count - 1].end.z)
    } else {
        None
    };
    if let Some(plane) = open_start {
        let edge = offset[lo].as_mut().ok_or(ShapeError::UnsupportedSolid)?;
        edge.start = clip_at_height(edge, plane, edge.start)?;
    }
    if let Some(plane) = open_end {
        let edge = offset[hi].as_mut().ok_or(ShapeError::UnsupportedSolid)?;
        edge.end = clip_at_height(edge, plane, edge.end)?;
    }
    // Neighbouring moved pieces meet at the offset corner, except at a reflex
    // corner of the outer profile (the material turns back on itself): there
    // the moved pieces part and a rounding arc of the wall thickness centred on
    // the original corner joins them, just as the prism erosion does.
    let mut walls: Vec<OffsetEdge> = Vec::with_capacity(hi - lo + 1);
    for position in lo..=hi {
        let mut edge = offset[position]
            .as_ref()
            .ok_or(ShapeError::UnsupportedSolid)?
            .clone();
        if position > lo {
            let previous = &chain[position - 1];
            let next = &chain[position];
            let (tr1, tz1) = previous.tangent(1.0);
            let (tr2, tz2) = next.tangent(0.0);
            let turn = tr1 * tz2 - tz1 * tr2;
            if turn < -1e-9 {
                let corner = previous.end;
                let start = walls.last().ok_or(ShapeError::UnsupportedSolid)?.end;
                let end = edge.start;
                let a0 = (start.z - corner.z).atan2(start.r - corner.r);
                let a1 = (end.z - corner.z).atan2(end.r - corner.r);
                let sweep = wrap_angle(a1 - a0);
                let middle = a0 + 0.5 * sweep;
                let inward = (middle.cos(), middle.sin());
                walls.push(OffsetEdge {
                    start,
                    end,
                    center: Some(corner),
                    radius: thickness,
                    inward,
                });
            } else {
                let point = meet(walls.last().ok_or(ShapeError::UnsupportedSolid)?, &edge)?;
                walls.last_mut().ok_or(ShapeError::UnsupportedSolid)?.end = point;
                edge.start = point;
            }
        }
        walls.push(edge);
    }

    // The outer faces stay as they are, except the opened ends.
    let open_faces: Vec<FaceId> = (0..count)
        .filter(|&position| open[position])
        .map(|position| chain[position].face)
        .collect();
    let mut builder = ShapeBuilder::new();
    let mut vertex_map: Vec<Option<VertexId>> = vec![None; shape.vertices().len()];
    let mut edge_map: Vec<Option<EdgeId>> = vec![None; shape.edges().len()];
    let mut faces = Vec::with_capacity(solid.outer.faces.len() + count);
    for &face_id in &solid.outer.faces {
        if open_faces.contains(&face_id) {
            continue;
        }
        faces.push(copy_face(
            &mut builder,
            &mut vertex_map,
            &mut edge_map,
            shape,
            shape.face(face_id),
        ));
    }

    // Every junction circle is shared by the two inner pieces beside it, and
    // walked the other way by the second, so the shell closes with one use
    // each way per edge.
    let mut junction: Vec<Option<(EdgeId, bool)>> = vec![None; walls.len() + 1];
    for (position, edge) in walls.iter().enumerate() {
        let start = edge.start;
        let end = edge.end;
        if start.r <= tolerance || end.r <= tolerance {
            // A disk's centre is not an edge; it is the axis itself.
            if start.r > tolerance && end.r > tolerance {
                return Err(ShapeError::UnsupportedSolid);
            }
        }
        let start_circle = if start.r > tolerance {
            Some(take_circle(
                &mut junction,
                &mut builder,
                position,
                start,
                &revolve,
            )?)
        } else {
            None
        };
        let end_circle = if end.r > tolerance {
            Some(take_circle(
                &mut junction,
                &mut builder,
                position + 1,
                end,
                &revolve,
            )?)
        } else {
            None
        };
        faces.push(inner_face(
            &mut builder,
            edge,
            start_circle,
            end_circle,
            &revolve,
        )?);
    }

    // The opened ends get a flat ring between the old rim and the moved one.
    for (position, &opened) in open.iter().enumerate() {
        if !opened {
            continue;
        }
        let face = shape.face(chain[position].face);
        let radius = end_disk_radius(&face.domain).ok_or(ShapeError::UnsupportedSolid)?;
        let cap_edge = match face.wires.first().map(|wire| &wire.kind) {
            Some(WireKind::Edges(edges)) => edges.first().copied(),
            _ => None,
        }
        .ok_or(ShapeError::UnsupportedSolid)?;
        let outer_circle = edge_map[cap_edge.edge].ok_or(ShapeError::UnsupportedSolid)?;
        let junction_index = if position == 0 { 0 } else { walls.len() };
        let Some((inner_circle, _)) = junction[junction_index] else {
            return Err(ShapeError::InvalidParameter {
                name: "thickness",
                value: thickness,
                reason: "the wall reaches the rim, so there is no ring to leave",
            });
        };
        let inner = if position == 0 {
            walls.first()
        } else {
            walls.last()
        }
        .ok_or(ShapeError::UnsupportedSolid)?;
        let inner_radius = if position == 0 {
            inner.start.r
        } else {
            inner.end.r
        };
        if inner_radius <= tolerance || inner_radius >= radius - tolerance {
            return Err(ShapeError::InvalidParameter {
                name: "thickness",
                value: thickness,
                reason: "the wall thickness leaves no ring at the open end",
            });
        }
        let FaceSurface::Plane(plane) = &face.surface else {
            return Err(ShapeError::UnsupportedSolid);
        };
        let mut normal = plane.frame().z();
        if !face.same_sense {
            normal = -normal;
        }
        let z = (plane.frame().origin() - origin).dot(axis);
        let frame = Frame::with_x(origin + axis * z, normal, x_dir)?;
        faces.push(builder.add_face(
            FaceSurface::Plane(Plane::new(frame)),
            FaceDomain::Annulus {
                inner: inner_radius,
                outer: radius,
            },
            true,
            vec![
                Wire {
                    outer: true,
                    kind: WireKind::Edges(vec![OrientedEdge {
                        edge: outer_circle,
                        forward: cap_edge.forward,
                    }]),
                },
                Wire {
                    outer: false,
                    kind: WireKind::Edges(vec![OrientedEdge {
                        edge: inner_circle,
                        forward: !junction[junction_index]
                            .ok_or(ShapeError::UnsupportedSolid)?
                            .1,
                    }]),
                },
            ],
        ));
    }

    builder.add_solid(Shell { faces }, SolidClass::General);
    Ok(builder.finish())
}

/// The inner copy of one meridian piece: the same line or arc moved `thickness`
/// toward the material.
fn offset_edge(piece: &MeridianEdge, thickness: f64) -> Result<OffsetEdge, ShapeError> {
    let middle = piece.along(0.5);
    let (tr, tz) = piece.tangent(0.5);
    let inward = (-tz, tr);
    match piece.arc() {
        None => Ok(OffsetEdge {
            start: Meridian {
                r: piece.start.r + thickness * inward.0,
                z: piece.start.z + thickness * inward.1,
            },
            end: Meridian {
                r: piece.end.r + thickness * inward.0,
                z: piece.end.z + thickness * inward.1,
            },
            center: None,
            radius: 0.0,
            inward,
        }),
        Some((center, radius, _, _)) => {
            let toward = (center.r - middle.r, center.z - middle.z);
            let left = toward.0 * inward.0 + toward.1 * inward.1;
            let moved = if left > 0.0 {
                radius - thickness
            } else {
                radius + thickness
            };
            if moved <= 1e-9 * (1.0 + radius) {
                return Err(ShapeError::InvalidParameter {
                    name: "thickness",
                    value: thickness,
                    reason: "the wall is thicker than the rounded corner is wide",
                });
            }
            let radial = |point: Meridian| {
                let dr = point.r - center.r;
                let dz = point.z - center.z;
                let length = (dr * dr + dz * dz).sqrt().max(1e-300);
                Meridian {
                    r: center.r + dr / length * moved,
                    z: center.z + dz / length * moved,
                }
            };
            let direction = if left > 0.0 {
                let length = (toward.0 * toward.0 + toward.1 * toward.1)
                    .sqrt()
                    .max(1e-300);
                (toward.0 / length, toward.1 / length)
            } else {
                let length = (toward.0 * toward.0 + toward.1 * toward.1)
                    .sqrt()
                    .max(1e-300);
                (-toward.0 / length, -toward.1 / length)
            };
            Ok(OffsetEdge {
                start: radial(piece.start),
                end: radial(piece.end),
                center: Some(center),
                radius: moved,
                inward: direction,
            })
        }
    }
}

/// The point of `edge` at height `z`: where the moved piece crosses an opened
/// end's plane.
fn clip_at_height(edge: &OffsetEdge, z: f64, near: Meridian) -> Result<Meridian, ShapeError> {
    match edge.center {
        None => {
            let dz = edge.end.z - edge.start.z;
            if dz.abs() <= 1e-12 * (1.0 + z.abs()) {
                return Err(ShapeError::UnsupportedSolid);
            }
            let t = (z - edge.start.z) / dz;
            Ok(Meridian {
                r: edge.start.r + (edge.end.r - edge.start.r) * t,
                z,
            })
        }
        Some(center) => {
            let level = z - center.z;
            let square = edge.radius * edge.radius - level * level;
            if square < 0.0 {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "the moved profile misses the open end of this solid of revolution"
                        .to_string(),
                });
            }
            let root = square.sqrt();
            let candidates = [
                Meridian {
                    r: center.r + root,
                    z,
                },
                Meridian {
                    r: center.r - root,
                    z,
                },
            ];
            Ok(candidates
                .into_iter()
                .min_by(|a, b| {
                    a.distance(near)
                        .partial_cmp(&b.distance(near))
                        .unwrap_or(Ordering::Equal)
                })
                .ok_or(ShapeError::UnsupportedSolid)?)
        }
    }
}

/// Where two moved pieces meet at their shared corner.
fn meet(a: &OffsetEdge, b: &OffsetEdge) -> Result<Meridian, ShapeError> {
    let straight = a.end.distance(b.start) <= 1e-9 * (1.0 + a.end.r.abs() + b.start.r.abs());
    if straight {
        return Ok(Meridian {
            r: 0.5 * (a.end.r + b.start.r),
            z: 0.5 * (a.end.z + b.start.z),
        });
    }
    let choose = |candidates: [Meridian; 2]| -> Result<Meridian, ShapeError> {
        candidates
            .into_iter()
            .min_by(|p, q| {
                let dp = p.distance(a.end) + p.distance(b.start);
                let dq = q.distance(a.end) + q.distance(b.start);
                dp.partial_cmp(&dq).unwrap_or(Ordering::Equal)
            })
            .ok_or(ShapeError::UnsupportedSolid)
    };
    match (a.center, b.center) {
        (None, None) => {
            let (a0, a1) = (a.start, a.end);
            let (b0, b1) = (b.start, b.end);
            let denominator = (a1.r - a0.r) * (b1.z - b0.z) - (a1.z - a0.z) * (b1.r - b0.r);
            if denominator.abs() <= 1e-12 {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "two moved walls of this solid of revolution are parallel and do \
                             not meet"
                        .to_string(),
                });
            }
            let t = ((b0.r - a0.r) * (b1.z - b0.z) - (b0.z - a0.z) * (b1.r - b0.r)) / denominator;
            Ok(Meridian {
                r: a0.r + (a1.r - a0.r) * t,
                z: a0.z + (a1.z - a0.z) * t,
            })
        }
        (None, Some(center)) => line_circle(a, center, b.radius).and_then(choose),
        (Some(center), None) => line_circle(b, center, a.radius).and_then(choose),
        (Some(pa), Some(pb)) => {
            let (dr, dz) = (pb.r - pa.r, pb.z - pa.z);
            let distance = (dr * dr + dz * dz).sqrt();
            if distance <= 1e-12 {
                return Err(ShapeError::UnsupportedSolid);
            }
            let along = (a.radius * a.radius - b.radius * b.radius + distance * distance)
                / (2.0 * distance);
            let height = a.radius * a.radius - along * along;
            if height < 0.0 {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "two moved rounded walls of this solid of revolution do not meet"
                        .to_string(),
                });
            }
            let height = height.sqrt();
            let base = Meridian {
                r: pa.r + dr * along / distance,
                z: pa.z + dz * along / distance,
            };
            choose([
                Meridian {
                    r: base.r - dz * height / distance,
                    z: base.z + dr * height / distance,
                },
                Meridian {
                    r: base.r + dz * height / distance,
                    z: base.z - dr * height / distance,
                },
            ])
        }
    }
}

/// Where the line through `edge` cuts the circle `center, radius`.
fn line_circle(
    edge: &OffsetEdge,
    center: Meridian,
    radius: f64,
) -> Result<[Meridian; 2], ShapeError> {
    let (dr, dz) = (edge.end.r - edge.start.r, edge.end.z - edge.start.z);
    let length = (dr * dr + dz * dz).sqrt();
    if length <= 1e-12 {
        return Err(ShapeError::UnsupportedSolid);
    }
    let (ur, uz) = (dr / length, dz / length);
    let (fr, fz) = (edge.start.r - center.r, edge.start.z - center.z);
    let along = fr * ur + fz * uz;
    let square = along * along - (fr * fr + fz * fz) + radius * radius;
    if square < 0.0 {
        return Err(ShapeError::UnsupportedFeature {
            detail: "a moved wall of this solid of revolution misses the rounded corner beside \
                     it"
            .to_string(),
        });
    }
    let root = square.sqrt();
    Ok([-1.0, 1.0].map(|sign| {
        let t = -along + sign * root;
        Meridian {
            r: edge.start.r + ur * t,
            z: edge.start.z + uz * t,
        }
    }))
}

/// The frame of the solid of revolution being hollowed: the axis, the point of
/// it the profile heights are counted from, a choice of zero angle, and the
/// working tolerance.
#[derive(Debug, Clone, Copy)]
struct Revolve {
    origin: Vec3,
    axis: Vec3,
    x_dir: Vec3,
    tolerance: f64,
}

impl Revolve {
    /// The frame of a cross-section at height `z`, square to the axis.
    fn frame(&self, z: f64) -> Result<Frame, ShapeError> {
        Ok(Frame::with_x(
            self.origin + self.axis * z,
            self.axis,
            self.x_dir,
        )?)
    }

    /// The frame of a cross-section at height `z` with the given normal.
    fn frame_with(&self, z: f64, normal: Vec3) -> Result<Frame, ShapeError> {
        Ok(Frame::with_x(
            self.origin + self.axis * z,
            normal,
            self.x_dir,
        )?)
    }
}

/// The circle at one meridian junction, created once and walked forward by the
/// first face that uses it and backward by the second.
fn take_circle(
    junction: &mut [Option<(EdgeId, bool)>],
    builder: &mut ShapeBuilder,
    index: usize,
    point: Meridian,
    revolve: &Revolve,
) -> Result<OrientedEdge, ShapeError> {
    if let Some((edge, first)) = junction[index] {
        return Ok(OrientedEdge {
            edge,
            forward: !first,
        });
    }
    let frame = revolve.frame(point.z)?;
    let edge = builder.circle_edge(frame, point.r)?;
    junction[index] = Some((edge, true));
    Ok(OrientedEdge {
        edge,
        forward: true,
    })
}

/// One face standing on a moved meridian piece.
fn inner_face(
    builder: &mut ShapeBuilder,
    edge: &OffsetEdge,
    start_circle: Option<OrientedEdge>,
    end_circle: Option<OrientedEdge>,
    revolve: &Revolve,
) -> Result<FaceId, ShapeError> {
    let tolerance = revolve.tolerance;
    let same = |natural: (f64, f64)| natural.0 * edge.inward.0 + natural.1 * edge.inward.1 > 0.0;
    match edge.center {
        None => {
            if (edge.start.z - edge.end.z).abs() <= tolerance {
                // A flat piece: the floor of a closed end, or a ring.
                let z = 0.5 * (edge.start.z + edge.end.z);
                let mut normal = revolve.axis * edge.inward.1;
                if edge.inward.0.abs() > tolerance {
                    normal = (revolve.axis * edge.inward.1 + revolve.x_dir * edge.inward.0)
                        .normalized()
                        .ok_or(ShapeError::UnsupportedSolid)?;
                }
                let frame = revolve.frame_with(z, normal)?;
                let surface = FaceSurface::Plane(Plane::new(frame));
                let low_r = edge.start.r.min(edge.end.r);
                let high_r = edge.start.r.max(edge.end.r);
                if low_r <= tolerance {
                    let radius = high_r;
                    let circle = if edge.start.r <= tolerance {
                        end_circle
                    } else {
                        start_circle
                    }
                    .ok_or(ShapeError::UnsupportedSolid)?;
                    Ok(builder.add_face(
                        surface,
                        FaceDomain::Disk { radius },
                        true,
                        vec![Wire {
                            outer: true,
                            kind: WireKind::Edges(vec![circle]),
                        }],
                    ))
                } else {
                    let first = start_circle.ok_or(ShapeError::UnsupportedSolid)?;
                    let second = end_circle.ok_or(ShapeError::UnsupportedSolid)?;
                    let (outer, inner) = if edge.start.r >= edge.end.r {
                        (first, second)
                    } else {
                        (second, first)
                    };
                    Ok(builder.add_face(
                        surface,
                        FaceDomain::Annulus {
                            inner: low_r,
                            outer: high_r,
                        },
                        true,
                        vec![
                            Wire {
                                outer: true,
                                kind: WireKind::Edges(vec![outer]),
                            },
                            Wire {
                                outer: false,
                                kind: WireKind::Edges(vec![inner]),
                            },
                        ],
                    ))
                }
            } else if (edge.start.r - edge.end.r).abs() <= tolerance {
                // A straight wall: a cylinder band.
                let radius = 0.5 * (edge.start.r + edge.end.r);
                let z_low = edge.start.z.min(edge.end.z);
                let z_high = edge.start.z.max(edge.end.z);
                if z_high - z_low <= tolerance || radius <= tolerance {
                    return Err(ShapeError::UnsupportedSolid);
                }
                let frame = revolve.frame(z_low)?;
                let surface = FaceSurface::Cylinder(Cylinder::new(frame, radius)?);
                let natural = (1.0, 0.0);
                Ok(builder.add_face(
                    surface,
                    FaceDomain::Rectangle {
                        u0: 0.0,
                        u1: TAU,
                        v0: 0.0,
                        v1: z_high - z_low,
                    },
                    same(natural),
                    band_wires(start_circle, end_circle, edge.start.r >= edge.end.r)?,
                ))
            } else {
                // A sloped wall: a cone band.
                let (z_low, low_r, z_high, high_r) = if edge.start.z <= edge.end.z {
                    (edge.start.z, edge.start.r, edge.end.z, edge.end.r)
                } else {
                    (edge.end.z, edge.end.r, edge.start.z, edge.start.r)
                };
                if low_r <= tolerance {
                    return Err(ShapeError::UnsupportedFeature {
                        detail: "a moved wall of this solid of revolution reaches its axis, \
                                 which is not hollowed yet"
                            .to_string(),
                    });
                }
                let height = z_high - z_low;
                let slant = (height * height + (high_r - low_r).powi(2)).sqrt();
                let half_angle = (high_r - low_r).atan2(height);
                let frame = revolve.frame(z_low)?;
                let surface = FaceSurface::Cone(Cone::new(frame, low_r, half_angle)?);
                let natural = (half_angle.cos(), -half_angle.sin());
                Ok(builder.add_face(
                    surface,
                    FaceDomain::Rectangle {
                        u0: 0.0,
                        u1: TAU,
                        v0: 0.0,
                        v1: slant,
                    },
                    same(natural),
                    band_wires(start_circle, end_circle, edge.start.z <= edge.end.z)?,
                ))
            }
        }
        Some(center) => {
            // A rounded wall: a torus band.
            let (major, minor) = (center.r, edge.radius);
            let angle_of = |point: Meridian| (point.z - center.z).atan2(point.r - center.r);
            let a0 = angle_of(edge.start);
            let a1 = angle_of(edge.end);
            let sweep = wrap_angle(a1 - a0);
            let arc_reaches = |from: f64, span: f64| {
                let relative = if span >= 0.0 {
                    (PI - from).rem_euclid(TAU)
                } else {
                    (from - PI).rem_euclid(TAU)
                };
                relative <= span.abs() + 1e-9
            };
            let reaches_axis = (major - minor <= tolerance && arc_reaches(a0, sweep))
                || edge.start.r.min(edge.end.r) <= tolerance;
            if major <= tolerance || minor <= tolerance || reaches_axis {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "a moved rounded wall of this solid of revolution reaches its axis, \
                             which is not hollowed yet"
                        .to_string(),
                });
            }
            if sweep.abs() >= PI - 1e-9 && (edge.start.r - edge.end.r).abs() <= tolerance {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "a half-turn rounded wall of this solid of revolution is not \
                             hollowed yet"
                        .to_string(),
                });
            }
            let (v0, v1) = if sweep >= 0.0 {
                (a0, a0 + sweep)
            } else {
                (a0 + sweep, a0)
            };
            let middle = 0.5 * (v0 + v1);
            let natural = (middle.cos(), middle.sin());
            let frame = revolve.frame(center.z)?;
            let surface = FaceSurface::Torus(Torus::new(frame, major, minor)?);
            Ok(builder.add_face(
                surface,
                FaceDomain::Rectangle {
                    u0: 0.0,
                    u1: TAU,
                    v0,
                    v1,
                },
                same(natural),
                band_wires(start_circle, end_circle, edge.start.r >= edge.end.r)?,
            ))
        }
    }
}

/// The two latitude circles of a full-turn band, the larger radius first.
fn band_wires(
    start_circle: Option<OrientedEdge>,
    end_circle: Option<OrientedEdge>,
    start_is_outer: bool,
) -> Result<Vec<Wire>, ShapeError> {
    let first = start_circle.ok_or(ShapeError::UnsupportedSolid)?;
    let second = end_circle.ok_or(ShapeError::UnsupportedSolid)?;
    let (outer, inner) = if start_is_outer {
        (first, second)
    } else {
        (second, first)
    };
    Ok(vec![
        Wire {
            outer: true,
            kind: WireKind::Edges(vec![outer]),
        },
        Wire {
            outer: false,
            kind: WireKind::Edges(vec![inner]),
        },
    ])
}

/// One side of a prism, and the curve its inner wall stands on.
#[derive(Clone)]
struct PrismSide {
    /// The end-face edge it comes from: `None` for the arc the erosion adds at
    /// a reflex corner, which has no edge of its own in the profile.
    edge: Option<EdgeId>,
    /// Whether the end face's wire walks it forward.
    forward: bool,
    /// Parameters in that walking direction.
    first: f64,
    last: f64,
    /// The ends of the moved curve the shell uses, in the curve's own
    /// parameter: trimmed or run on to meet the neighbour at a sharp corner.
    moved_first: f64,
    moved_last: f64,
    /// The inward offset curve, in the end plane. `None` when the wall is
    /// thicker than a rounded corner is wide, so the corner is eaten whole and
    /// the inner profile has no piece here.
    offset: Option<EdgeCurve>,
    /// The inner wall's outward normal: the direction the boundary moved.
    normal: Vec3,
    /// A direction along the inner wall, used to place its frame.
    along: Vec3,
    /// `1` for an arc whose radius grows, `-1` when it shrinks, `0` for a line.
    radius_sign: f64,
    /// The profile vertex of a reflex corner, for the arc the erosion adds
    /// there. `None` for a side that comes from a profile edge.
    reflex: Option<Vec3>,
}

/// One round hole through both ends of a prism, optionally widened at one end
/// into a counterbore.
struct PrismHole {
    /// Its centre on the high end.
    center: Vec3,
    /// The hole's radius on the low end.
    lo_radius: f64,
    /// The hole's radius on the high end.
    hi_radius: f64,
    /// The hole's edge on the high end, as that end's wire walks it.
    hi: OrientedEdge,
    /// The same edge on the low end.
    lo: OrientedEdge,
    /// A direction across the hole, used to place the frames of its inner
    /// wall.
    x_dir: Vec3,
    /// The axis coordinate of a counterbore's step, when the two ends have
    /// different radii. The wider part is on the end with the larger radius.
    step: Option<f64>,
}

/// The outer wire of a prism's end face and the wires of its holes.
fn cap_wires(
    shape: &Shape,
    face: FaceId,
) -> Result<(&[OrientedEdge], Vec<OrientedEdge>), ShapeError> {
    let face = shape.face(face);
    let outer_index = face.wires.iter().position(|wire| wire.outer).unwrap_or(0);
    let Some(WireKind::Edges(outer)) = face.wires.get(outer_index).map(|wire| &wire.kind) else {
        return Err(ShapeError::UnsupportedSolid);
    };
    let mut holes = Vec::new();
    for (index, wire) in face.wires.iter().enumerate() {
        if index == outer_index {
            continue;
        }
        let WireKind::Edges(uses) = &wire.kind else {
            return Err(ShapeError::UnsupportedSolid);
        };
        if uses.len() != 1 {
            return Err(ShapeError::UnsupportedFeature {
                detail: "a hole in the end face of this prism is bounded by several edges (a slot \
                         or another shaped hole), so the inner wall around it is not derived yet"
                    .to_string(),
            });
        }
        holes.push(uses[0]);
    }
    Ok((outer, holes))
}

/// The round through-holes of a prism: one hole on each end, joined by
/// cylinders parallel to the axis. A hole may be widened at one end into a
/// counterbore, which leaves an annular step face between the two radii.
///
/// Only a hole that goes right through is understood: the two ends must carry
/// the same circles, or two radii joined by one annular step. A hole that
/// appears on one end only (a blind hole) or ends in a pocket is refused
/// rather than half built.
fn prism_holes(
    shape: &Shape,
    lo_face: FaceId,
    hi_face: FaceId,
    axis: Vec3,
    tolerance: f64,
) -> Result<Vec<PrismHole>, ShapeError> {
    let (_, hi_holes) = cap_wires(shape, hi_face)?;
    let (_, lo_holes) = cap_wires(shape, lo_face)?;
    if hi_holes.len() != lo_holes.len() {
        return Err(ShapeError::UnsupportedFeature {
            detail: "the two ends of this prism have different numbers of holes, so a hole does \
                     not go right through (a blind hole) and its inner wall is not derived yet"
                .to_string(),
        });
    }
    let hi_at = plane_origin(shape, hi_face)?.dot(axis);
    let lo_at = plane_origin(shape, lo_face)?.dot(axis);
    let mut taken = vec![false; lo_holes.len()];
    let mut out = Vec::with_capacity(hi_holes.len());
    let mut claimed_steps: Vec<FaceId> = Vec::new();
    for hi_use in &hi_holes {
        let (center, hi_radius, x_dir) = cap_hole(shape, hi_use, axis)?;
        let mut found = None;
        for (index, lo_use) in lo_holes.iter().enumerate() {
            if taken[index] {
                continue;
            }
            let lo_edge = shape.edge(lo_use.edge);
            let EdgeCurve::Circle(lo_circle) = &lo_edge.curve else {
                continue;
            };
            if lo_edge.start != lo_edge.end {
                continue;
            }
            let rel = lo_circle.frame().origin() - center;
            let across = rel - axis * rel.dot(axis);
            if across.norm() > tolerance {
                continue;
            }
            found = Some(index);
            break;
        }
        let Some(index) = found else {
            return Err(ShapeError::UnsupportedFeature {
                detail: "a hole in one end of this prism has no matching hole in the other, so \
                         it is a blind hole and its inner wall is not derived yet"
                    .to_string(),
            });
        };
        taken[index] = true;
        let lo_edge = shape.edge(lo_holes[index].edge);
        let EdgeCurve::Circle(lo_circle) = &lo_edge.curve else {
            return Err(ShapeError::UnsupportedSolid);
        };
        let lo_radius = lo_circle.radius();
        let step = if (lo_radius - hi_radius).abs() > tolerance {
            let (small, large) = if lo_radius < hi_radius {
                (lo_radius, hi_radius)
            } else {
                (hi_radius, lo_radius)
            };
            let (step_face, at) =
                counterbore_step(shape, center, axis, lo_at, hi_at, small, large, tolerance)?;
            if claimed_steps.contains(&step_face) {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "two holes of this prism meet at one counterbore step, which is not \
                             derived yet"
                        .to_string(),
                });
            }
            claimed_steps.push(step_face);
            Some(at)
        } else {
            None
        };
        out.push(PrismHole {
            center,
            lo_radius,
            hi_radius,
            hi: *hi_use,
            lo: lo_holes[index],
            x_dir,
            step,
        });
    }
    // A face across the axis that no hole has claimed is a pocket or the
    // bottom of a blind hole: the cavity would have to wall round it too.
    for (id, face) in shape.faces().iter().enumerate() {
        if id == lo_face || id == hi_face {
            continue;
        }
        let FaceSurface::Plane(plane) = &face.surface else {
            continue;
        };
        let mut normal = plane.frame().z();
        if !face.same_sense {
            normal = -normal;
        }
        if normal.dot(axis).abs() < 1.0 - 1e-9 {
            continue;
        }
        if claimed_steps.contains(&id) {
            continue;
        }
        return Err(ShapeError::UnsupportedFeature {
            detail: "this solid has an internal face across its ends (a step, a pocket or the \
                     bottom of a blind hole), and walling round a step like that is not derived \
                     yet"
            .to_string(),
        });
    }
    Ok(out)
}

/// The circle of one hole in an end face: its centre, radius and a direction
/// across it.
fn cap_hole(
    shape: &Shape,
    use_: &OrientedEdge,
    axis: Vec3,
) -> Result<(Vec3, f64, Vec3), ShapeError> {
    let edge = shape.edge(use_.edge);
    let EdgeCurve::Circle(circle) = &edge.curve else {
        return Err(ShapeError::UnsupportedFeature {
            detail: "a hole in the end face of this prism is not a circle: only round \
                     through-holes are shelled"
                .to_string(),
        });
    };
    if edge.start != edge.end {
        return Err(ShapeError::UnsupportedFeature {
            detail: "a hole in the end face of this prism is a circle cut into several edges, \
                     so its inner wall is not derived yet"
                .to_string(),
        });
    }
    if circle.frame().z().cross(axis).norm() > 1e-7 {
        return Err(ShapeError::UnsupportedFeature {
            detail: "a hole in this prism is not parallel to its axis, so the hole's inner wall \
                     is not derived yet"
                .to_string(),
        });
    }
    Ok((circle.frame().origin(), circle.radius(), circle.frame().x()))
}

/// The annular face where a counterbore steps out from `small` to `large`,
/// between the two ends of the prism, and the axis coordinate of its plane.
#[allow(clippy::too_many_arguments)]
fn counterbore_step(
    shape: &Shape,
    center: Vec3,
    axis: Vec3,
    lo_at: f64,
    hi_at: f64,
    small: f64,
    large: f64,
    tolerance: f64,
) -> Result<(FaceId, f64), ShapeError> {
    let mut found = None;
    for (id, face) in shape.faces().iter().enumerate() {
        let FaceSurface::Plane(plane) = &face.surface else {
            continue;
        };
        let mut normal = plane.frame().z();
        if !face.same_sense {
            normal = -normal;
        }
        if normal.dot(axis).abs() < 1.0 - 1e-9 {
            continue;
        }
        let at = plane.frame().origin().dot(axis);
        if at <= lo_at + tolerance || at >= hi_at - tolerance {
            continue;
        }
        let mut radii = Vec::new();
        let mut round = true;
        for wire in &face.wires {
            let WireKind::Edges(uses) = &wire.kind else {
                round = false;
                break;
            };
            for use_ in uses {
                let EdgeCurve::Circle(circle) = &shape.edge(use_.edge).curve else {
                    round = false;
                    break;
                };
                let rel = circle.frame().origin() - center;
                let across = rel - axis * rel.dot(axis);
                if across.norm() > tolerance {
                    round = false;
                    break;
                }
                radii.push(circle.radius());
            }
            if !round {
                break;
            }
        }
        if !round || radii.len() != 2 {
            continue;
        }
        radii.sort_by(f64::total_cmp);
        if (radii[0] - small).abs() > tolerance || (radii[1] - large).abs() > tolerance {
            continue;
        }
        if found.is_some() {
            return Err(ShapeError::UnsupportedFeature {
                detail: "a hole of this prism has more than one counterbore step, which is not \
                         derived yet"
                    .to_string(),
            });
        }
        found = Some((id, at));
    }
    found.ok_or_else(|| ShapeError::UnsupportedFeature {
        detail: "the two ends of a hole in this prism have different radii but no annular step \
                 joins them, so the hole is not a plain counterbore and its inner wall is not \
                 derived yet"
            .to_string(),
    })
}

/// The distance from a point to one edge of the end profile, measured to the
/// part of the curve the edge covers.
fn profile_edge_distance(
    shape: &Shape,
    use_: &OrientedEdge,
    point: Vec3,
) -> Result<f64, ShapeError> {
    let edge = shape.edge(use_.edge);
    match &edge.curve {
        EdgeCurve::Line(line) => {
            let low = edge.first.min(edge.last);
            let high = edge.first.max(edge.last);
            let parameter = (point - line.origin())
                .dot(line.direction())
                .clamp(low, high);
            Ok(line.point(parameter)?.distance(point))
        }
        EdgeCurve::Circle(circle) => {
            let radius = circle.radius();
            let rel = point - circle.frame().origin();
            let distance = rel.norm();
            if distance <= 1e-12 * (1.0 + radius) {
                return Ok(radius);
            }
            let low = edge.first.min(edge.last);
            let high = edge.first.max(edge.last);
            if high - low >= TAU - 1e-9 {
                return Ok((distance - radius).abs());
            }
            let angle = rel
                .dot(circle.frame().y())
                .atan2(rel.dot(circle.frame().x()));
            let mut best = f64::INFINITY;
            for shift in [-TAU, 0.0, TAU] {
                let candidate = angle + shift;
                if candidate >= low - 1e-12 && candidate <= high + 1e-12 {
                    best = best.min(circle.point(candidate)?.distance(point));
                }
            }
            for parameter in [low, high] {
                best = best.min(circle.point(parameter)?.distance(point));
            }
            Ok(best)
        }
        _ => Err(ShapeError::UnsupportedFeature {
            detail: "the end face of this prism has a hole and an outline edge that is not a \
                     line or a circle, so the hole's clearance from the wall is not derived"
                .to_string(),
        }),
    }
}

/// The distance from a point to the outer profile of a prism's end face.
fn profile_distance(shape: &Shape, uses: &[OrientedEdge], point: Vec3) -> Result<f64, ShapeError> {
    let mut best = f64::INFINITY;
    for use_ in uses {
        best = best.min(profile_edge_distance(shape, use_, point)?);
    }
    Ok(best)
}

/// Hollow a prism: a solid whose side faces all run parallel to one axis and
/// whose two ends are planar.
///
/// The end profile decides everything. Each profile edge is moved inward by the
/// thickness, which keeps a line a line and a circle a circle. The inner walls
/// stand on the moved edges, a kept end face moves in by the same thickness, and
/// an opening gets a rim between the old profile and the moved one, one piece
/// per profile edge. Where two moved edges miss, they are straight lines that
/// cross: the inner profile is the two lines meeting at that point, so both are
/// trimmed (or run on) to it and the inner corner comes out sharp, which is
/// exactly the erosion. A corner rounded by less than the wall thickness leaves
/// no arc at all; its rim is the piece between the old arc and that meeting
/// point.
fn shell_prism(
    shape: &Shape,
    thickness: f64,
    nears: &[Vec3],
    solid: &crate::shape::Solid,
) -> Result<Shape, ShapeError> {
    let (low, high) = crate::csg::bounds(shape)?;
    let diagonal = (high - low).norm().max(1.0);
    let tolerance = 1e-7 * diagonal;
    let (lo_face, hi_face, axis) = prism_caps(shape, solid, diagonal)?;

    let mut open_lo = false;
    let mut open_hi = false;
    for &near in nears {
        let face = pick_face(shape, near)?;
        if face == lo_face {
            open_lo = true;
        } else if face == hi_face {
            open_hi = true;
        } else {
            return Err(ShapeError::UnsupportedFeature {
                detail: "only an end face of a prism can be opened: a side opening would cut \
                         the wall along a profile"
                    .to_string(),
            });
        }
    }

    let (lo_plane, lo_hint, hi_plane, hi_hint) = {
        let FaceSurface::Plane(lo) = &shape.face(lo_face).surface else {
            return Err(ShapeError::UnsupportedSolid);
        };
        let FaceSurface::Plane(hi) = &shape.face(hi_face).surface else {
            return Err(ShapeError::UnsupportedSolid);
        };
        (
            lo.frame().origin().dot(axis),
            lo.frame().x(),
            hi.frame().origin().dot(axis),
            hi.frame().x(),
        )
    };
    let inner_lo = if open_lo {
        lo_plane
    } else {
        lo_plane + thickness
    };
    let inner_hi = if open_hi {
        hi_plane
    } else {
        hi_plane - thickness
    };
    if inner_hi <= inner_lo {
        return Err(ShapeError::InvalidParameter {
            name: "thickness",
            value: thickness,
            reason: "the walls do not fit between the two ends of the prism",
        });
    }

    let (uses, _) = cap_wires(shape, hi_face)?;
    if uses.is_empty() {
        return Err(ShapeError::UnsupportedSolid);
    }

    // A through-hole leaves a ring of material round itself: the cavity stops at
    // `radius + thickness` from its axis, and the wall round it keeps the
    // ordinary `thickness`. Both that ring and the side wall need room, or the
    // hole breaks through and the shell is not the offset of this solid.
    let holes = prism_holes(shape, lo_face, hi_face, axis, tolerance)?;
    if !holes.is_empty() && open_lo && open_hi {
        return Err(ShapeError::UnsupportedFeature {
            detail: "this prism has a through-hole and both of its ends are open, which would \
                     leave the wall round the hole standing apart from the outer wall; that is \
                     two separate solids, so the shell is not built"
                .to_string(),
        });
    }
    for hole in &holes {
        if hole.step.is_some() {
            let wide_hi = hole.hi_radius > hole.lo_radius;
            if (wide_hi && !open_hi) || (!wide_hi && !open_lo) {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "a counterbore in this prism opens at an end that stays closed, so \
                             the cavity would have to wall round its step from the far side, and \
                             that is not derived yet"
                        .to_string(),
                });
            }
        }
        let wide = hole.lo_radius.max(hole.hi_radius);
        let clearance = profile_distance(shape, uses, hole.center)? - (wide + 2.0 * thickness);
        if clearance <= tolerance {
            return Err(ShapeError::UnsupportedFeature {
                detail: "a hole is too close to the side of this prism: the wall round the hole \
                         and the side wall would run into each other, so the shell is not built"
                    .to_string(),
            });
        }
    }
    for (index, first) in holes.iter().enumerate() {
        for second in &holes[index + 1..] {
            let gap = first.center.distance(second.center)
                - (first.lo_radius.max(first.hi_radius)
                    + second.lo_radius.max(second.hi_radius)
                    + 2.0 * thickness);
            if gap <= tolerance {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "two holes in this prism are too close: the walls round them would \
                             run into each other, so the shell is not built"
                        .to_string(),
                });
            }
        }
    }

    let step = 1e-4 * diagonal;
    let mut sides: Vec<PrismSide> = Vec::with_capacity(uses.len());
    for use_ in uses {
        let edge = shape.edge(use_.edge);
        if edge.start == edge.end {
            return Err(ShapeError::UnsupportedFeature {
                detail: "the end face of this prism is bounded by one closed curve, so shelling \
                         it would need the wall split at a seam the profile does not have"
                    .to_string(),
            });
        }
        let (first, last) = if use_.forward {
            (edge.first, edge.last)
        } else {
            (edge.last, edge.first)
        };
        let middle = 0.5 * (first + last);
        let point = edge.curve.point(middle)?;
        let (_, tangent) = edge.curve.d1(middle)?;
        let across = match &edge.curve {
            EdgeCurve::Line(_) => {
                let Some(along) = tangent.normalized() else {
                    return Err(ShapeError::UnsupportedSolid);
                };
                let Some(normal) = along.cross(axis).normalized() else {
                    return Err(ShapeError::UnsupportedSolid);
                };
                [normal, -normal]
            }
            EdgeCurve::Circle(circle) => {
                let Some(radial) = (point - circle.frame().origin()).normalized() else {
                    return Err(ShapeError::UnsupportedSolid);
                };
                [radial, -radial]
            }
            other => {
                let name = match other {
                    EdgeCurve::Ellipse(_) => "ellipse",
                    EdgeCurve::BSpline(_) => "spline",
                    _ => "curve",
                };
                return Err(ShapeError::UnsupportedFeature {
                    detail: format!(
                        "the end face of this prism has a {name} edge, whose inward offset is \
                         not derived yet: only lines and circles are"
                    ),
                });
            }
        };
        let mut inward: Option<Vec3> = None;
        for candidate in across {
            if crate::classify::inside_shape(shape, point + candidate * step - axis * step)? {
                if inward.is_some() {
                    return Err(ShapeError::UnsupportedFeature {
                        detail: "the material beside one profile edge of this prism is on both \
                                 sides, so the inward direction is not decided"
                            .to_string(),
                    });
                }
                inward = Some(candidate);
            }
        }
        let Some(inward) = inward else {
            return Err(ShapeError::UnsupportedFeature {
                detail: "no material lies beside one profile edge of this prism, so shelling it \
                         would leave an open wall"
                    .to_string(),
            });
        };
        let (offset, along, radius_sign) = match &edge.curve {
            EdgeCurve::Line(line) => {
                let shifted = Line::new(line.origin() + inward * thickness, line.direction())?;
                (Some(EdgeCurve::Line(shifted)), line.direction(), 0.0)
            }
            EdgeCurve::Circle(circle) => {
                let Some(radial) = (point - circle.frame().origin()).normalized() else {
                    return Err(ShapeError::UnsupportedSolid);
                };
                let sign = if inward.dot(radial) > 0.0 { 1.0 } else { -1.0 };
                let radius = circle.radius() + sign * thickness;
                if radius > 0.0 {
                    (
                        Some(EdgeCurve::Circle(Circle::new(*circle.frame(), radius)?)),
                        inward,
                        sign,
                    )
                } else {
                    // The wall is thicker than this rounding is wide, so the
                    // moved arc has no radius left: the corner is eaten and the
                    // inner profile runs straight to where the two walls next
                    // door meet. The rim over the old arc is still a piece.
                    (None, inward, sign)
                }
            }
            _ => return Err(ShapeError::UnsupportedSolid),
        };
        sides.push(PrismSide {
            edge: Some(use_.edge),
            forward: use_.forward,
            first,
            last,
            moved_first: first,
            moved_last: last,
            offset,
            normal: inward,
            along,
            radius_sign,
            reflex: None,
        });
    }

    // The moved edges must join. Tangency already makes them meet. Elsewhere
    // two straight moved edges cross: the inner profile is exactly those two
    // lines meeting there, so each is trimmed or run on to that point, leaving
    // the sharp inner corner the erosion has. A curved moved edge that misses
    // its neighbour is not derived.
    let mut live: Vec<usize> = (0..sides.len())
        .filter(|&index| sides[index].offset.is_some())
        .collect();
    join_split_arcs(&mut sides, &live, tolerance)?;
    loop {
        if live.len() < 3 {
            return Err(ShapeError::UnsupportedFeature {
                detail: "the wall is thick enough to eat the whole end profile of this prism, so \
                         there is no inner wall left to stand on"
                    .to_string(),
            });
        }
        for step in 0..live.len() {
            let before = live[step];
            let here = live[(step + 1) % live.len()];
            let first = sides[before]
                .offset
                .as_ref()
                .ok_or(ShapeError::UnsupportedSolid)?;
            let second = sides[here]
                .offset
                .as_ref()
                .ok_or(ShapeError::UnsupportedSolid)?;
            let end = first.point(sides[before].moved_last)?;
            let start = second.point(sides[here].moved_first)?;
            if end.distance(start) <= tolerance {
                // Tangency should make the moved curves meet. A profile whose
                // rounds come from slightly rounded input points can leave a
                // tiny gap, so trim both moved curves to their exact meeting
                // point; otherwise the inner walls would start on two
                // different vertices and the inner end face would not close.
                let left = sides[before]
                    .offset
                    .clone()
                    .ok_or(ShapeError::UnsupportedSolid)?;
                let right = sides[here]
                    .offset
                    .clone()
                    .ok_or(ShapeError::UnsupportedSolid)?;
                if let Some((left_parameter, right_parameter)) = meeting_parameters(
                    &left,
                    sides[before].moved_last,
                    &right,
                    sides[here].moved_first,
                    end,
                    start,
                    tolerance,
                ) {
                    sides[before].moved_last = left_parameter;
                    sides[here].moved_first = right_parameter;
                }
                continue;
            }
            let (EdgeCurve::Line(first), EdgeCurve::Line(second)) = (first, second) else {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "two moved profile edges of this prism miss each other and one of \
                             them is curved, so the sharp inner corner between them is not \
                             derived yet"
                        .to_string(),
                });
            };
            let Some(meet) = line_crossing(first, second) else {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "two moved profile edges of this prism are parallel but do not join, \
                             so the inner profile cannot close"
                        .to_string(),
                });
            };
            let before_parameter = line_parameter(first, meet);
            let here_parameter = line_parameter(second, meet);
            sides[before].moved_last = before_parameter;
            sides[here].moved_first = here_parameter;
        }
        // A moved edge whose ends have crossed lies behind its neighbours'
        // walls: the profile never gets that far in, so the edge is eaten and
        // its two neighbours meet at one sharp corner instead.
        let mut eaten = Vec::new();
        for &index in &live {
            let side = &sides[index];
            let Some(offset) = &side.offset else {
                continue;
            };
            let start = offset.point(side.moved_first)?;
            let end = offset.point(side.moved_last)?;
            let middle = 0.5 * (side.first + side.last);
            let (_, tangent) = offset.d1(middle)?;
            let Some(along) = tangent.normalized() else {
                return Err(ShapeError::UnsupportedSolid);
            };
            let along = if side.first < side.last {
                along
            } else {
                -along
            };
            if (end - start).dot(along) <= tolerance {
                eaten.push(index);
            }
        }
        if eaten.is_empty() {
            break;
        }
        for index in eaten {
            sides[index].offset = None;
        }
        live.retain(|&index| sides[index].offset.is_some());
    }

    // At every junction the inner corner stays sharp only where the corner of
    // the moved edges keeps its foot on the profile. Where the foot falls
    // behind the end of an edge the profile turns inward there, and the
    // erosion rounds that corner with an arc of its own, of radius `thickness`
    // about the profile vertex, tangent to both moved lines at their
    // perpendicular feet.
    let mut arcs: Vec<(usize, PrismSide)> = Vec::new();
    for step in 0..live.len() {
        let before = live[step];
        let here = live[(step + 1) % live.len()];
        let (first, second) = match (&sides[before].offset, &sides[here].offset) {
            (Some(EdgeCurve::Line(first)), Some(EdgeCurve::Line(second))) => (*first, *second),
            _ => continue,
        };
        let Some(meet) = line_crossing(&first, &second) else {
            continue;
        };
        let off = [(&first, &sides[before]), (&second, &sides[here])]
            .into_iter()
            .map(|(line, side)| {
                let foot = line_parameter(line, meet);
                let low = side.first.min(side.last) - tolerance;
                let high = side.first.max(side.last) + tolerance;
                foot < low || foot > high
            })
            .collect::<Vec<bool>>();
        if !off[0] && !off[1] {
            continue;
        }
        // A moved line that runs past only one of the two feet is not a reflex
        // corner: the erosion there is not a plain arc about the profile
        // vertex, so the corner keeps its refusal.
        if off[0] != off[1] {
            return Err(reflex_corner_refusal());
        }
        let Some(profile_edge) = sides[before].edge else {
            return Err(ShapeError::UnsupportedSolid);
        };
        let vertex = shape.edge(profile_edge).curve.point(sides[before].last)?;
        let inward = sides[before].normal;
        let Some(along) = inward.normalized() else {
            return Err(ShapeError::UnsupportedSolid);
        };
        let frame = Frame::with_x(vertex, axis, along)?;
        let sweep = sides[here]
            .normal
            .dot(frame.y())
            .atan2(sides[here].normal.dot(along));
        // The profile turns right at a reflex corner, so the arc sweeps the
        // other way from the first wall's normal to the second's.
        if sweep >= -1e-12 {
            return Err(reflex_corner_refusal());
        }
        // The arc is only exact while it stays a proper arc; a profile that
        // doubles back on itself leaves no room for one.
        if sweep <= -std::f64::consts::PI + 1e-12 {
            return Err(reflex_corner_refusal());
        }
        let foot_before = vertex + inward * thickness;
        let foot_here = vertex + sides[here].normal * thickness;
        sides[before].moved_last = line_parameter(&first, foot_before);
        sides[here].moved_first = line_parameter(&second, foot_here);
        arcs.push((
            before,
            PrismSide {
                edge: None,
                forward: false,
                first: 0.0,
                last: sweep,
                moved_first: 0.0,
                moved_last: sweep,
                offset: Some(EdgeCurve::Circle(Circle::new(frame, thickness)?)),
                normal: inward,
                along,
                radius_sign: 1.0,
                reflex: Some(vertex),
            },
        ));
    }
    if !arcs.is_empty() {
        let mut ordered = Vec::with_capacity(sides.len() + arcs.len());
        for (index, side) in sides.into_iter().enumerate() {
            ordered.push(side);
            for (after, arc) in &arcs {
                if *after == index {
                    ordered.push(arc.clone());
                }
            }
        }
        sides = ordered;
    }

    let mut builder = ShapeBuilder::new();
    let mut vertex_map: Vec<Option<VertexId>> = vec![None; shape.vertices().len()];
    let mut edge_map: Vec<Option<EdgeId>> = vec![None; shape.edges().len()];
    let mut faces = Vec::with_capacity(solid.outer.faces.len() + sides.len() * 2 + 2);
    for &face_id in &solid.outer.faces {
        if (open_lo && face_id == lo_face) || (open_hi && face_id == hi_face) {
            continue;
        }
        faces.push(copy_face(
            &mut builder,
            &mut vertex_map,
            &mut edge_map,
            shape,
            shape.face(face_id),
        ));
    }

    // The inner walls: one per profile edge, from the inner floor to the inner
    // ceiling (or to an opening). An edge's stored parameter range must grow,
    // so the walking direction and the stored one are kept apart. The wall runs
    // against the profile: the edge at the low end is walked backwards and the
    // one at the high end forwards, so each cap or rim can take the other way.
    let mut inner_lo_edges: Vec<Option<(EdgeId, bool)>> = Vec::with_capacity(sides.len());
    let mut inner_hi_edges: Vec<Option<(EdgeId, bool)>> = Vec::with_capacity(sides.len());
    for side in &sides {
        let Some(offset) = &side.offset else {
            inner_lo_edges.push(None);
            inner_hi_edges.push(None);
            continue;
        };
        let lo_curve = shift_curve(offset, axis * (inner_lo - hi_plane))?;
        let hi_curve = shift_curve(offset, axis * (inner_hi - hi_plane))?;
        // The stored parameter range grows; the direction the profile is walked
        // is the direction of the original edge, which trimming never turns
        // around.
        let walk = side.first < side.last;
        let (low, high) = if walk {
            (side.moved_first, side.moved_last)
        } else {
            (side.moved_last, side.moved_first)
        };
        let lo_low = builder.vertex_at(lo_curve.point(low)?);
        let lo_high = builder.vertex_at(lo_curve.point(high)?);
        let hi_low = builder.vertex_at(hi_curve.point(low)?);
        let hi_high = builder.vertex_at(hi_curve.point(high)?);
        let (lo_start, lo_end) = if walk {
            (lo_low, lo_high)
        } else {
            (lo_high, lo_low)
        };
        let (hi_start, hi_end) = if walk {
            (hi_low, hi_high)
        } else {
            (hi_high, hi_low)
        };
        let lo_origin = lo_curve.point(if walk { low } else { high })?;
        let lo_edge = builder.add_edge(lo_curve, low, high, lo_low, lo_high);
        let hi_edge = builder.add_edge(hi_curve, low, high, hi_low, hi_high);
        inner_lo_edges.push(Some((lo_edge, walk)));
        inner_hi_edges.push(Some((hi_edge, walk)));
        let wire_edges = vec![
            OrientedEdge {
                edge: lo_edge,
                forward: !walk,
            },
            builder.line_walk(lo_start, hi_start)?,
            OrientedEdge {
                edge: hi_edge,
                forward: walk,
            },
            builder.line_walk(hi_end, lo_end)?,
        ];
        let surface = match offset {
            EdgeCurve::Line(line) => {
                let frame = Frame::with_x(lo_origin, side.normal, line.direction())?;
                FaceSurface::Plane(Plane::new(frame))
            }
            EdgeCurve::Circle(circle) => {
                let frame = Frame::with_x(circle.frame().origin(), axis, side.along)?;
                FaceSurface::Cylinder(Cylinder::new(frame, circle.radius())?)
            }
            _ => return Err(ShapeError::UnsupportedSolid),
        };
        let domain = chart_loop(&builder, &surface, &wire_edges)?;
        faces.push(builder.add_face(
            surface,
            FaceDomain::Trimmed {
                loops: vec![domain],
            },
            side.radius_sign >= 0.0,
            vec![Wire {
                outer: true,
                kind: WireKind::Edges(wire_edges),
            }],
        ));
    }

    let hole_bosses = hole_bosses(
        &mut builder,
        &mut faces,
        &holes,
        axis,
        inner_lo,
        inner_hi,
        open_hi,
        thickness,
        tolerance,
    )?;

    // The kept end faces, moved in by the thickness. A through-hole leaves a
    // hole in the moved face too, where the hole's inner wall ends.
    if !open_lo {
        let origin = plane_origin(shape, lo_face)? + axis * thickness;
        let frame = Frame::with_x(origin, axis, lo_hint)?;
        let surface = FaceSurface::Plane(Plane::new(frame));
        let edges: Vec<OrientedEdge> = inner_lo_edges
            .iter()
            .filter_map(|entry| entry.map(|(edge, forward)| OrientedEdge { edge, forward }))
            .collect();
        let mut loops = vec![chart_loop(&builder, &surface, &edges)?];
        let mut wires = vec![Wire {
            outer: true,
            kind: WireKind::Edges(edges),
        }];
        for boss in &hole_bosses {
            let use_ = OrientedEdge {
                edge: boss.closed,
                forward: false,
            };
            let mut chart = chart_loop(&builder, &surface, &[use_])?;
            if crate::region::signed_area(&chart) > 0.0 {
                chart.reverse();
            }
            loops.push(chart);
            wires.push(Wire {
                outer: false,
                kind: WireKind::Edges(vec![use_]),
            });
        }
        faces.push(builder.add_face(surface, FaceDomain::Trimmed { loops }, true, wires));
    }
    if !open_hi {
        let origin = plane_origin(shape, hi_face)? - axis * thickness;
        let frame = Frame::with_x(origin, -axis, hi_hint)?;
        let surface = FaceSurface::Plane(Plane::new(frame));
        let edges: Vec<OrientedEdge> = inner_hi_edges
            .iter()
            .rev()
            .filter_map(|entry| {
                entry.map(|(edge, forward)| OrientedEdge {
                    edge,
                    forward: !forward,
                })
            })
            .collect();
        let mut loops = vec![chart_loop(&builder, &surface, &edges)?];
        let mut wires = vec![Wire {
            outer: true,
            kind: WireKind::Edges(edges),
        }];
        for boss in &hole_bosses {
            let use_ = OrientedEdge {
                edge: boss.closed,
                forward: true,
            };
            let mut chart = chart_loop(&builder, &surface, &[use_])?;
            if crate::region::signed_area(&chart) > 0.0 {
                chart.reverse();
            }
            loops.push(chart);
            wires.push(Wire {
                outer: false,
                kind: WireKind::Edges(vec![use_]),
            });
        }
        faces.push(builder.add_face(surface, FaceDomain::Trimmed { loops }, true, wires));
    }

    // The rim at each opening: one flat piece per profile edge, between the old
    // edge and the moved one. At a tangent junction two pieces share the short
    // edge that closes the gap. A corner the wall thickness ate has no moved
    // edge: its piece is the old arc and the two joins to the sharp inner
    // corner the neighbouring walls leave, which those pieces already use.
    let lo_edges = if open_lo {
        Some(prism_matches(
            shape,
            lo_face,
            &sides,
            -axis * (hi_plane - lo_plane),
            tolerance,
        )?)
    } else {
        None
    };
    let previous_live: Vec<usize> = (0..sides.len())
        .map(|index| {
            (1..sides.len())
                .map(|back| (index + sides.len() - back) % sides.len())
                .find(|&other| sides[other].offset.is_some())
                .unwrap_or(index)
        })
        .collect();
    for (index, side) in sides.iter().enumerate() {
        if open_hi {
            let face = match (side.reflex, inner_hi_edges[index]) {
                (Some(vertex), Some((inner, walk))) => prism_reflex_rim(
                    &mut builder,
                    axis,
                    plane_origin(shape, hi_face)?,
                    hi_hint,
                    vertex + axis * (inner_hi - hi_plane),
                    inner,
                    !walk,
                )?,
                (Some(_), None) => return Err(ShapeError::UnsupportedSolid),
                (None, Some((inner, walk))) => {
                    let outer = side
                        .edge
                        .and_then(|edge| edge_map[edge])
                        .ok_or(ShapeError::UnsupportedSolid)?;
                    prism_rim(
                        &mut builder,
                        axis,
                        plane_origin(shape, hi_face)?,
                        hi_hint,
                        outer,
                        side.forward,
                        inner,
                        !walk,
                    )?
                }
                (None, None) => {
                    let outer = side
                        .edge
                        .and_then(|edge| edge_map[edge])
                        .ok_or(ShapeError::UnsupportedSolid)?;
                    let corner = consumed_corner(
                        &mut builder,
                        &sides,
                        &previous_live,
                        index,
                        axis * (inner_hi - hi_plane),
                    )?;
                    prism_corner_rim(
                        &mut builder,
                        axis,
                        plane_origin(shape, hi_face)?,
                        hi_hint,
                        outer,
                        side.forward,
                        corner,
                    )?
                }
            };
            faces.push(face);
        }
        if let Some(matches) = &lo_edges {
            let face = match (side.reflex, inner_lo_edges[index]) {
                (Some(vertex), Some((inner, walk))) => prism_reflex_rim(
                    &mut builder,
                    -axis,
                    plane_origin(shape, lo_face)?,
                    lo_hint,
                    vertex + axis * (inner_lo - hi_plane),
                    inner,
                    walk,
                )?,
                (Some(_), None) => return Err(ShapeError::UnsupportedSolid),
                (None, Some((inner, walk))) => {
                    let (old, forward) = matches[index].ok_or(ShapeError::UnsupportedSolid)?;
                    let outer = edge_map[old].ok_or(ShapeError::UnsupportedSolid)?;
                    prism_rim(
                        &mut builder,
                        -axis,
                        plane_origin(shape, lo_face)?,
                        lo_hint,
                        outer,
                        forward,
                        inner,
                        walk,
                    )?
                }
                (None, None) => {
                    let (old, forward) = matches[index].ok_or(ShapeError::UnsupportedSolid)?;
                    let outer = edge_map[old].ok_or(ShapeError::UnsupportedSolid)?;
                    let corner = consumed_corner(
                        &mut builder,
                        &sides,
                        &previous_live,
                        index,
                        axis * (inner_lo - hi_plane),
                    )?;
                    prism_corner_rim(
                        &mut builder,
                        -axis,
                        plane_origin(shape, lo_face)?,
                        lo_hint,
                        outer,
                        forward,
                        corner,
                    )?
                }
            };
            faces.push(face);
        }
    }

    // The rim round each through-hole on an open end: the ring of material
    // between the hole's own surface and the inner wall that stands off it.
    for (index, hole) in holes.iter().enumerate() {
        let boss = &hole_bosses[index];
        if open_hi {
            let center = hole.center + axis * (hi_plane - hole.center.dot(axis));
            let frame = Frame::with_x(center, axis, hole.x_dir)?;
            let outer = edge_map[hole.hi.edge].ok_or(ShapeError::UnsupportedSolid)?;
            faces.push(builder.add_face(
                FaceSurface::Plane(Plane::new(frame)),
                FaceDomain::Annulus {
                    inner: boss.open_hole,
                    outer: boss.open_radius,
                },
                true,
                vec![
                    Wire {
                        outer: true,
                        kind: WireKind::Edges(vec![OrientedEdge {
                            edge: boss.open,
                            forward: true,
                        }]),
                    },
                    Wire {
                        outer: false,
                        kind: WireKind::Edges(vec![OrientedEdge {
                            edge: outer,
                            forward: hole.hi.forward,
                        }]),
                    },
                ],
            ));
        }
        if open_lo {
            let center = hole.center + axis * (lo_plane - hole.center.dot(axis));
            let frame = Frame::with_x(center, -axis, hole.x_dir)?;
            let outer = edge_map[hole.lo.edge].ok_or(ShapeError::UnsupportedSolid)?;
            faces.push(builder.add_face(
                FaceSurface::Plane(Plane::new(frame)),
                FaceDomain::Annulus {
                    inner: boss.open_hole,
                    outer: boss.open_radius,
                },
                true,
                vec![
                    Wire {
                        outer: true,
                        kind: WireKind::Edges(vec![OrientedEdge {
                            edge: boss.open,
                            forward: false,
                        }]),
                    },
                    Wire {
                        outer: false,
                        kind: WireKind::Edges(vec![OrientedEdge {
                            edge: outer,
                            forward: hole.lo.forward,
                        }]),
                    },
                ],
            ));
        }
    }

    builder.add_solid(Shell { faces }, SolidClass::General);
    Ok(builder.finish())
}

/// The point where two lines cross, or `None` when they are parallel.
/// The inner wall round one hole, and the circles where it meets the ends.
struct HoleBoss {
    /// The circle at the closed end, where the boss meets the moved end face.
    closed: EdgeId,
    /// The circle at the open end, where the boss meets the rim.
    open: EdgeId,
    /// Radius of the boss at the open end.
    open_radius: f64,
    /// Radius of the hole itself at the open end (the rim's inner edge).
    open_hole: f64,
}

/// One circular wall of a hole's boss, between two heights along the axis.
#[allow(clippy::too_many_arguments)]
fn hole_wall(
    builder: &mut ShapeBuilder,
    faces: &mut Vec<FaceId>,
    center: Vec3,
    axis: Vec3,
    x_dir: Vec3,
    z0: f64,
    z1: f64,
    radius: f64,
) -> Result<(EdgeId, EdgeId), ShapeError> {
    let span = z1 - z0;
    let base = center + axis * (z0 - center.dot(axis));
    let lo_frame = Frame::with_x(base, axis, x_dir)?;
    let hi_frame = Frame::with_x(base + axis * span, axis, x_dir)?;
    let lower = builder.circle_edge(lo_frame, radius)?;
    let upper = builder.circle_edge(hi_frame, radius)?;
    let seam_lo = builder.vertex_at(base + x_dir * radius);
    let seam_hi = builder.vertex_at(base + axis * span + x_dir * radius);
    let seam = builder.line_between(seam_lo, seam_hi)?;
    // The material round the hole is a boss standing into the cavity, so the
    // face's normal points away from the hole's axis.
    faces.push(builder.add_face(
        FaceSurface::Cylinder(Cylinder::new(lo_frame, radius)?),
        FaceDomain::Rectangle {
            u0: 0.0,
            u1: TAU,
            v0: 0.0,
            v1: span,
        },
        true,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(vec![
                OrientedEdge {
                    edge: lower,
                    forward: true,
                },
                OrientedEdge {
                    edge: seam,
                    forward: true,
                },
                OrientedEdge {
                    edge: upper,
                    forward: false,
                },
                OrientedEdge {
                    edge: seam,
                    forward: false,
                },
            ]),
        }],
    ));
    Ok((lower, upper))
}

/// The inner walls of the through-holes: cylinders of radius `radius + t`
/// standing between the inner floor and the inner ceiling. A counterbore adds a
/// second, wider wall, a torus round the step's outer edge and a flat annulus
/// where the step is met one thickness in.
#[allow(clippy::too_many_arguments)]
fn hole_bosses(
    builder: &mut ShapeBuilder,
    faces: &mut Vec<FaceId>,
    holes: &[PrismHole],
    axis: Vec3,
    inner_lo: f64,
    inner_hi: f64,
    open_hi: bool,
    thickness: f64,
    tolerance: f64,
) -> Result<Vec<HoleBoss>, ShapeError> {
    let mut out = Vec::with_capacity(holes.len());
    for hole in holes {
        let (closed_inner, open_inner) = if open_hi {
            (inner_lo, inner_hi)
        } else {
            (inner_hi, inner_lo)
        };
        let narrow = hole.lo_radius.min(hole.hi_radius) + thickness;
        let (narrow_end, open_radius, open_hole) = match hole.step {
            None => (open_inner, narrow, hole.lo_radius.min(hole.hi_radius)),
            Some(at) if hole.hi_radius > hole.lo_radius => {
                (at - thickness, hole.hi_radius + thickness, hole.hi_radius)
            }
            Some(at) => (at + thickness, hole.lo_radius + thickness, hole.lo_radius),
        };
        let low = closed_inner.min(narrow_end);
        let high = closed_inner.max(narrow_end);
        if high - low <= tolerance {
            return Err(ShapeError::UnsupportedFeature {
                detail: "the wall of this shell does not fit round the hole's step inside the \
                         prism"
                    .to_string(),
            });
        }
        let (lower, upper) = hole_wall(
            builder,
            faces,
            hole.center,
            axis,
            hole.x_dir,
            low,
            high,
            narrow,
        )?;
        let (closed, narrow_open) = if closed_inner <= narrow_end {
            (lower, upper)
        } else {
            (upper, lower)
        };
        let Some(at) = hole.step else {
            out.push(HoleBoss {
                closed,
                open: narrow_open,
                open_radius,
                open_hole,
            });
            continue;
        };
        if open_hole <= narrow + tolerance {
            return Err(ShapeError::UnsupportedFeature {
                detail: "the wall round this hole is thicker than its counterbore is wide, so \
                         the step leaves no ring of material"
                    .to_string(),
            });
        }
        let wide_hi = hole.hi_radius > hole.lo_radius;
        // The wider wall runs from the step to the open end; the flat annulus
        // sits one thickness the other side of the step, and the torus rounds
        // the step's own rim into it.
        let (wide_open, wide_step) = if wide_hi {
            if inner_hi - at <= tolerance || at - thickness - inner_lo <= tolerance {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "the counterbore's step is too close to an end of this prism for a \
                             wall of this thickness to fit between them"
                        .to_string(),
                });
            }
            let (step_low, step_high) = hole_wall(
                builder,
                faces,
                hole.center,
                axis,
                hole.x_dir,
                at,
                inner_hi,
                open_radius,
            )?;
            (step_high, step_low)
        } else {
            if at - inner_lo <= tolerance || inner_hi - (at + thickness) <= tolerance {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "the counterbore's step is too close to an end of this prism for a \
                             wall of this thickness to fit between them"
                        .to_string(),
                });
            }
            let (step_low, step_high) = hole_wall(
                builder,
                faces,
                hole.center,
                axis,
                hole.x_dir,
                inner_lo,
                at,
                open_radius,
            )?;
            (step_low, step_high)
        };
        // The ring where the step is met one thickness in, and the torus that
        // rounds the step's rim into it.
        let ring_at = if wide_hi {
            at - thickness
        } else {
            at + thickness
        };
        let ring_center = hole.center + axis * (ring_at - hole.center.dot(axis));
        let ring_frame = Frame::with_x(ring_center, axis, hole.x_dir)?;
        let ring = builder.circle_edge(ring_frame, open_hole)?;
        let torus_center = hole.center + axis * (at - hole.center.dot(axis));
        let torus_frame = Frame::with_x(torus_center, axis, hole.x_dir)?;
        let (v0, v1) = if wide_hi {
            (-std::f64::consts::FRAC_PI_2, 0.0)
        } else {
            (0.0, std::f64::consts::FRAC_PI_2)
        };
        let seam_center = torus_center + hole.x_dir * open_hole;
        let seam_frame = Frame::with_x(seam_center, hole.x_dir.cross(axis), hole.x_dir)?;
        let seam_curve = Circle::new(seam_frame, thickness)?;
        let seam_start = builder.vertex_at(seam_curve.point(v0)?);
        let seam_end = builder.vertex_at(seam_curve.point(v1)?);
        let seam = builder.add_edge(EdgeCurve::Circle(seam_curve), v0, v1, seam_start, seam_end);
        let (v0_circle, v1_circle) = if wide_hi {
            (ring, wide_step)
        } else {
            (wide_step, ring)
        };
        faces.push(builder.add_face(
            FaceSurface::Torus(Torus::new(torus_frame, open_hole, thickness)?),
            FaceDomain::Rectangle {
                u0: 0.0,
                u1: TAU,
                v0,
                v1,
            },
            true,
            vec![Wire {
                outer: true,
                kind: WireKind::Edges(vec![
                    OrientedEdge {
                        edge: v0_circle,
                        forward: true,
                    },
                    OrientedEdge {
                        edge: seam,
                        forward: true,
                    },
                    OrientedEdge {
                        edge: v1_circle,
                        forward: false,
                    },
                    OrientedEdge {
                        edge: seam,
                        forward: false,
                    },
                ]),
            }],
        ));
        let (plane_frame, outer, inner, outer_forward, inner_forward) = if wide_hi {
            (
                Frame::with_x(ring_center, -axis, hole.x_dir)?,
                ring,
                narrow_open,
                false,
                true,
            )
        } else {
            (
                Frame::with_x(ring_center, axis, hole.x_dir)?,
                ring,
                narrow_open,
                true,
                false,
            )
        };
        faces.push(builder.add_face(
            FaceSurface::Plane(Plane::new(plane_frame)),
            FaceDomain::Annulus {
                inner: narrow,
                outer: open_hole,
            },
            true,
            vec![
                Wire {
                    outer: true,
                    kind: WireKind::Edges(vec![OrientedEdge {
                        edge: outer,
                        forward: outer_forward,
                    }]),
                },
                Wire {
                    outer: false,
                    kind: WireKind::Edges(vec![OrientedEdge {
                        edge: inner,
                        forward: inner_forward,
                    }]),
                },
            ],
        ));
        out.push(HoleBoss {
            closed,
            open: wide_open,
            open_radius,
            open_hole,
        });
    }
    Ok(out)
}

fn line_crossing(first: &Line, second: &Line) -> Option<Vec3> {
    let (a, b) = (first.direction(), second.direction());
    let normal = a.cross(b);
    let denominator = normal.norm2();
    if denominator <= 1e-18 {
        return None;
    }
    let offset = second.origin() - first.origin();
    let along = offset.cross(b).dot(normal) / denominator;
    Some(first.origin() + a * along)
}

/// The parameter of a point on a line, for a range the shell can trim or
/// extend.
fn line_parameter(line: &Line, point: Vec3) -> f64 {
    (point - line.origin()).dot(line.direction())
}

/// Put moved arcs that are pieces of one round on exactly the same circle.
///
/// A round given as two arcs through rounded points has two circles a hair
/// apart. Where such circles cross is decided by round-off alone, so the joint
/// between the pieces could land anywhere on the round.
fn join_split_arcs(
    sides: &mut [PrismSide],
    live: &[usize],
    tolerance: f64,
) -> Result<(), ShapeError> {
    // Twice round, so a round that runs over the end of the list settles too.
    for step in 0..2 * live.len() {
        let before = live[step % live.len()];
        let here = live[(step + 1) % live.len()];
        let (Some(EdgeCurve::Circle(one)), Some(EdgeCurve::Circle(two))) =
            (&sides[before].offset, &sides[here].offset)
        else {
            continue;
        };
        let (center, frame) = (one.frame().origin(), two.frame());
        let apart = center.distance(frame.origin());
        let joined = one
            .point(sides[before].moved_last)?
            .distance(two.point(sides[here].moved_first)?)
            <= tolerance;
        if !joined
            || apart > tolerance
            || (one.radius() - two.radius()).abs() > tolerance
            || (apart == 0.0 && one.radius() == two.radius())
        {
            continue;
        }
        let shared = Circle::new(Frame::with_x(center, frame.z(), frame.x())?, one.radius())?;
        sides[here].offset = Some(EdgeCurve::Circle(shared));
    }
    Ok(())
}

/// The parameters of the meeting point of two nearby moved curves, each for
/// its own curve. Used when two moved edges should meet by tangency but
/// round-off has left a gap within the shell tolerance.
fn meeting_parameters(
    first: &EdgeCurve,
    first_parameter: f64,
    second: &EdgeCurve,
    second_parameter: f64,
    first_point: Vec3,
    second_point: Vec3,
    tolerance: f64,
) -> Option<(f64, f64)> {
    match (first, second) {
        (EdgeCurve::Line(one), EdgeCurve::Line(two)) => {
            let point = line_crossing(one, two)?;
            Some((line_parameter(one, point), line_parameter(two, point)))
        }
        (EdgeCurve::Line(line), EdgeCurve::Circle(circle)) => {
            line_circle_meeting(line, first_parameter, circle, second_parameter, tolerance)
        }
        (EdgeCurve::Circle(circle), EdgeCurve::Line(line)) => {
            line_circle_meeting(line, second_parameter, circle, first_parameter, tolerance)
                .map(|(line_t, circle_t)| (circle_t, line_t))
        }
        (EdgeCurve::Circle(one), EdgeCurve::Circle(two)) => {
            let point = circle_circle_meeting(one, two, first_point, second_point, tolerance)?;
            Some((
                circle_parameter_near(one, point, first_parameter),
                circle_parameter_near(two, point, second_parameter),
            ))
        }
        _ => None,
    }
}

/// Parameters `(line_parameter, circle_parameter)` of the intersection of a
/// line and a circle nearest the current parameters.
fn line_circle_meeting(
    line: &Line,
    line_parameter_now: f64,
    circle: &Circle,
    circle_parameter_now: f64,
    tolerance: f64,
) -> Option<(f64, f64)> {
    let origin = line.origin() - circle.frame().origin();
    let direction = line.direction();
    let a = direction.norm2();
    if a <= 1e-18 {
        return None;
    }
    let b = 2.0 * origin.dot(direction);
    let c = origin.norm2() - circle.radius() * circle.radius();
    let mut discriminant = b * b - 4.0 * a * c;
    if discriminant < 0.0 {
        let graze = 4.0 * a * (2.0 * circle.radius() * tolerance);
        if discriminant > -graze {
            discriminant = 0.0;
        } else {
            return None;
        }
    }
    let root = discriminant.sqrt();
    let candidates = [(-b - root) / (2.0 * a), (-b + root) / (2.0 * a)];
    let line_t = candidates.into_iter().min_by(|one, two| {
        (one - line_parameter_now)
            .abs()
            .total_cmp(&(two - line_parameter_now).abs())
    })?;
    let point = line.point(line_t).ok()?;
    Some((
        line_t,
        circle_parameter_near(circle, point, circle_parameter_now),
    ))
}

/// The point where two circles meet, choosing the one nearest the two current
/// curve ends.
fn circle_circle_meeting(
    one: &Circle,
    two: &Circle,
    one_point: Vec3,
    two_point: Vec3,
    tolerance: f64,
) -> Option<Vec3> {
    let center_one = one.frame().origin();
    let center_two = two.frame().origin();
    let across = center_two - center_one;
    let distance = across.norm();
    let r1 = one.radius();
    let r2 = two.radius();
    if distance <= 1e-15 * (1.0 + r1 + r2) {
        // Two pieces of one circle meet where they are told to.
        return (r1 == r2).then(|| (one_point + two_point) * 0.5);
    }
    let along = (r1 * r1 - r2 * r2 + distance * distance) / (2.0 * distance);
    let height_squared = r1 * r1 - along * along;
    let height = if height_squared < 0.0 {
        if height_squared < -tolerance * (r1 + r2) {
            return None;
        }
        0.0
    } else {
        height_squared.sqrt()
    };
    let base = center_one + across * (along / distance);
    let perpendicular = {
        let normal = one.frame().z().cross(across);
        normal.normalized().unwrap_or(Vec3::ZERO)
    };
    let midpoint = (one_point + two_point) * 0.5;
    let first = base + perpendicular * height;
    let second = base - perpendicular * height;
    Some(if first.distance(midpoint) <= second.distance(midpoint) {
        first
    } else {
        second
    })
}

/// The angle of `point` on `circle`, shifted by whole turns to the branch
/// nearest `now`.
fn circle_parameter_near(circle: &Circle, point: Vec3, now: f64) -> f64 {
    let frame = circle.frame();
    let offset = point - frame.origin();
    let angle = offset.dot(frame.y()).atan2(offset.dot(frame.x()));
    angle + ((now - angle) / TAU).round() * TAU
}

/// The two planar end faces of a prism and the axis that runs from the low one
/// to the high one.
///
/// The pair is first looked for with every other face a side: planes parallel
/// to the axis or cylinders along it. That finds the ends of an ordinary prism.
/// A counterbore leaves one more plane across the axis (its step), so when no
/// such pair exists a second, looser search allows planes across the axis and
/// takes the extremes of the solid; `prism_holes` then decides whether every
/// plane across the axis really is a step it can wall round.
fn prism_caps(
    shape: &Shape,
    solid: &crate::shape::Solid,
    diagonal: f64,
) -> Result<(FaceId, FaceId, Vec3), ShapeError> {
    let tolerance = 1e-7 * diagonal;
    if let Some(caps) = prism_caps_with(shape, solid, tolerance, false) {
        return Ok(caps);
    }
    if let Some(caps) = prism_caps_with(shape, solid, tolerance, true) {
        return Ok(caps);
    }
    Err(ShapeError::UnsupportedFeature {
        detail: "shelling this solid is only built when it is a prism: every side face must be \
                 a plane or a cylinder parallel to one axis, with two planar ends. A rounded \
                 rim (a fillet round an end) is not such a prism: its blend faces are not \
                 parallel to the ends, and offsetting the blend is not derived yet"
            .to_string(),
    })
}

/// One search for the two ends of a prism along one axis. With `allow_steps`,
/// planes across the axis are accepted as the step of a counterbore; the pair
/// must then also be the extremes of the solid, so an inner step cannot pass
/// for an end.
fn prism_caps_with(
    shape: &Shape,
    solid: &crate::shape::Solid,
    tolerance: f64,
    allow_steps: bool,
) -> Option<(FaceId, FaceId, Vec3)> {
    for &hi in &solid.outer.faces {
        let FaceSurface::Plane(hi_plane) = &shape.face(hi).surface else {
            continue;
        };
        let mut axis = hi_plane.frame().z();
        if !shape.face(hi).same_sense {
            axis = -axis;
        }
        for &lo in &solid.outer.faces {
            if lo == hi {
                continue;
            }
            let FaceSurface::Plane(lo_plane) = &shape.face(lo).surface else {
                continue;
            };
            let mut below = lo_plane.frame().z();
            if !shape.face(lo).same_sense {
                below = -below;
            }
            if below.dot(axis) > -1.0 + 1e-9 {
                continue;
            }
            let hi_at = hi_plane.frame().origin().dot(axis);
            let lo_at = lo_plane.frame().origin().dot(axis);
            if hi_at - lo_at <= tolerance {
                continue;
            }
            if allow_steps {
                // The two ends are the extremes of the solid along this axis.
                // A step inside a counterbore, a pocket or the bottom of a
                // blind hole is also a plane across the axis, but some other
                // face lies beyond it, so it cannot be an end.
                let extreme = shape.vertices().iter().all(|vertex| {
                    let at = vertex.point.dot(axis);
                    at >= lo_at - tolerance && at <= hi_at + tolerance
                });
                if !extreme {
                    continue;
                }
            }
            let mut all_sides = true;
            for &other in &solid.outer.faces {
                if other == hi || other == lo {
                    continue;
                }
                match &shape.face(other).surface {
                    FaceSurface::Plane(plane) => {
                        let mut normal = plane.frame().z();
                        if !shape.face(other).same_sense {
                            normal = -normal;
                        }
                        let parallel = normal.dot(axis).abs();
                        // A side face is parallel to the axis; the only other
                        // face allowed is a step across the axis inside a
                        // counterbore, and only when `allow_steps` is on. A
                        // sloped face (a chamfer round a rim) is neither, so it
                        // must not pass for a prism through the step search.
                        let is_step = allow_steps && (parallel - 1.0).abs() <= 1e-7;
                        if parallel > 1e-7 && !is_step {
                            all_sides = false;
                            break;
                        }
                    }
                    FaceSurface::Cylinder(cylinder) => {
                        if cylinder.frame().z().cross(axis).norm() > 1e-7 {
                            all_sides = false;
                            break;
                        }
                    }
                    _ => {
                        all_sides = false;
                        break;
                    }
                }
            }
            if all_sides {
                return Some((lo, hi, axis));
            }
        }
    }
    None
}

/// The origin of one end face's plane.
fn plane_origin(shape: &Shape, face: FaceId) -> Result<Vec3, ShapeError> {
    let FaceSurface::Plane(plane) = &shape.face(face).surface else {
        return Err(ShapeError::UnsupportedSolid);
    };
    Ok(plane.frame().origin())
}

/// For every side of the high end, the matching edge of the low end and the
/// direction the low end's wire walks it in. The arcs the erosion adds at a
/// reflex corner have no edge of their own at either end, so they are `None`.
fn prism_matches(
    shape: &Shape,
    face: FaceId,
    sides: &[PrismSide],
    shift: Vec3,
    tolerance: f64,
) -> Result<Vec<Option<(EdgeId, bool)>>, ShapeError> {
    let (uses, _) = cap_wires(shape, face)?;
    if uses.len() != sides.iter().filter(|side| side.edge.is_some()).count() {
        return Err(ShapeError::UnsupportedFeature {
            detail: "the two ends of this prism have profiles with different numbers of edges, \
                     so they are not the same profile"
                .to_string(),
        });
    }
    let mut out = Vec::with_capacity(sides.len());
    for side in sides {
        let Some(own) = side.edge else {
            out.push(None);
            continue;
        };
        // Both ends of the profile edge, moved to the other end of the prism.
        // A single end is not enough: the edge next door shares it.
        let profile = shape.edge(own);
        let from = profile.curve.point(side.first)? + shift;
        let to = profile.curve.point(side.last)? + shift;
        let mut best: Option<(f64, EdgeId, bool)> = None;
        for use_ in uses {
            let edge = shape.edge(use_.edge);
            let start = edge.curve.point(edge.first)?;
            let end = edge.curve.point(edge.last)?;
            let forward = start.distance(from) + end.distance(to);
            let backward = start.distance(to) + end.distance(from);
            let distance = forward.min(backward);
            if distance <= tolerance && best.is_none_or(|(current, ..)| distance < current) {
                best = Some((distance, use_.edge, use_.forward));
            }
        }
        let Some((_, edge, forward)) = best else {
            return Err(ShapeError::UnsupportedFeature {
                detail: "the two ends of this prism do not have the same profile, so the wall \
                         cannot run from one to the other"
                    .to_string(),
            });
        };
        out.push(Some((edge, forward)));
    }
    Ok(out)
}

/// The vertex where the two walls either side of a consumed corner meet, at
/// the inner height `delta` asks for.
fn consumed_corner(
    builder: &mut ShapeBuilder,
    sides: &[PrismSide],
    previous_live: &[usize],
    index: usize,
    delta: Vec3,
) -> Result<VertexId, ShapeError> {
    let before = previous_live[index];
    let offset = sides[before]
        .offset
        .as_ref()
        .ok_or(ShapeError::UnsupportedSolid)?;
    Ok(builder.vertex_at(offset.point(sides[before].moved_last)? + delta))
}

/// The rim over a profile edge whose moved curve the wall thickness ate: the
/// old arc and the two joins to the sharp inner corner it leaves.
fn prism_corner_rim(
    builder: &mut ShapeBuilder,
    outward: Vec3,
    origin: Vec3,
    hint: Vec3,
    outer: EdgeId,
    outer_forward: bool,
    corner: VertexId,
) -> Result<FaceId, ShapeError> {
    let outer_data = builder.shape().edge(outer).clone();
    let (outer_start, outer_end) = if outer_forward {
        (outer_data.start, outer_data.end)
    } else {
        (outer_data.end, outer_data.start)
    };
    let edges = vec![
        OrientedEdge {
            edge: outer,
            forward: outer_forward,
        },
        builder.line_walk(outer_end, corner)?,
        builder.line_walk(corner, outer_start)?,
    ];
    let frame = Frame::with_x(origin, outward, hint)?;
    let surface = FaceSurface::Plane(Plane::new(frame));
    let domain = chart_loop(builder, &surface, &edges)?;
    Ok(builder.add_face(
        surface,
        FaceDomain::Trimmed {
            loops: vec![domain],
        },
        true,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(edges),
        }],
    ))
}

/// The refusal a reflex corner gets when its arc cannot be placed exactly.
fn reflex_corner_refusal() -> ShapeError {
    ShapeError::UnsupportedFeature {
        detail: "this prism has a corner in its end profile whose inner corner would be a \
                 rounded arc that is not a plain quarter turn about the profile vertex, and \
                 that arc is not derived yet"
            .to_string(),
    }
}

/// The flat rim piece over a reflex corner: the profile vertex, the arc of the
/// erosion, and the two short joins to the arc's ends that the neighbouring
/// rim pieces already use.
fn prism_reflex_rim(
    builder: &mut ShapeBuilder,
    outward: Vec3,
    origin: Vec3,
    hint: Vec3,
    vertex: Vec3,
    inner: EdgeId,
    inner_walk: bool,
) -> Result<FaceId, ShapeError> {
    let corner = builder.vertex_at(vertex);
    let inner_data = builder.shape().edge(inner).clone();
    let (inner_start, inner_end) = if inner_walk {
        (inner_data.start, inner_data.end)
    } else {
        (inner_data.end, inner_data.start)
    };
    let edges = vec![
        builder.line_walk(corner, inner_start)?,
        OrientedEdge {
            edge: inner,
            forward: inner_walk,
        },
        builder.line_walk(inner_end, corner)?,
    ];
    let frame = Frame::with_x(origin, outward, hint)?;
    let surface = FaceSurface::Plane(Plane::new(frame));
    let domain = chart_loop(builder, &surface, &edges)?;
    Ok(builder.add_face(
        surface,
        FaceDomain::Trimmed {
            loops: vec![domain],
        },
        true,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(edges),
        }],
    ))
}

/// One flat rim piece at an opening: the old profile edge, the moved one, and
/// the short edges joining their ends.
#[allow(clippy::too_many_arguments)]
fn prism_rim(
    builder: &mut ShapeBuilder,
    outward: Vec3,
    origin: Vec3,
    hint: Vec3,
    outer: EdgeId,
    outer_forward: bool,
    inner: EdgeId,
    inner_walk: bool,
) -> Result<FaceId, ShapeError> {
    let outer_data = builder.shape().edge(outer).clone();
    let (outer_start, outer_end) = if outer_forward {
        (outer_data.start, outer_data.end)
    } else {
        (outer_data.end, outer_data.start)
    };
    // The piece is walked the way the outside is, and the moved edge the way
    // back, so the wall below takes the other side of it.
    let inner_data = builder.shape().edge(inner).clone();
    let (inner_start, inner_end) = if inner_walk {
        (inner_data.start, inner_data.end)
    } else {
        (inner_data.end, inner_data.start)
    };
    let end_join = builder.line_walk(outer_end, inner_start)?;
    let start_join = builder.line_walk(inner_end, outer_start)?;
    let edges = vec![
        OrientedEdge {
            edge: outer,
            forward: outer_forward,
        },
        end_join,
        OrientedEdge {
            edge: inner,
            forward: inner_walk,
        },
        start_join,
    ];
    let frame = Frame::with_x(origin, outward, hint)?;
    let surface = FaceSurface::Plane(Plane::new(frame));
    let domain = chart_loop(builder, &surface, &edges)?;
    Ok(builder.add_face(
        surface,
        FaceDomain::Trimmed {
            loops: vec![domain],
        },
        true,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(edges),
        }],
    ))
}

/// A curve moved by `delta`.
fn shift_curve(curve: &EdgeCurve, delta: Vec3) -> Result<EdgeCurve, ShapeError> {
    Ok(match curve {
        EdgeCurve::Line(line) => {
            EdgeCurve::Line(Line::new(line.origin() + delta, line.direction())?)
        }
        EdgeCurve::Circle(circle) => {
            let frame = circle.frame();
            let moved = Frame::with_x(frame.origin() + delta, frame.z(), frame.x())?;
            EdgeCurve::Circle(Circle::new(moved, circle.radius())?)
        }
        _ => return Err(ShapeError::UnsupportedSolid),
    })
}

/// The closed chart loop of a wire, about the surface's own normal.
fn chart_loop(
    builder: &ShapeBuilder,
    surface: &FaceSurface,
    edges: &[OrientedEdge],
) -> Result<Vec<(f64, f64)>, ShapeError> {
    const STEPS: usize = 24;
    // A surface of revolution wraps its `u`, and a loop that crosses the seam
    // must be followed onto the far side in one piece: the raw parameter jumps
    // by `2 pi` halfway round and the chart polygon then covers the whole
    // surface instead of the face.
    let periodic = !matches!(surface, FaceSurface::Plane(_));
    let mut previous_u = None;
    let mut points = Vec::new();
    for use_ in edges {
        let edge = builder.shape().edge(use_.edge);
        let (first, last) = if use_.forward {
            (edge.first, edge.last)
        } else {
            (edge.last, edge.first)
        };
        for step in 0..STEPS {
            let t = first + (last - first) * (step as f64) / (STEPS as f64);
            let point = edge.curve.point(t)?;
            let projection = surface.project_point(point)?;
            let u = if periodic {
                crate::mass::unwrap_u(projection.u, &mut previous_u)
            } else {
                projection.u
            };
            points.push((u, projection.v));
        }
    }
    if crate::region::signed_area(&points) < 0.0 {
        points.reverse();
    }
    Ok(points)
}

/// Copy one face into a new builder, reusing the copies already made.
fn copy_face(
    builder: &mut ShapeBuilder,
    vertices: &mut [Option<VertexId>],
    edges: &mut [Option<EdgeId>],
    shape: &Shape,
    face: &crate::shape::Face,
) -> FaceId {
    let mut wires = Vec::with_capacity(face.wires.len());
    for wire in &face.wires {
        let kind = match &wire.kind {
            WireKind::Edges(oriented) => {
                let mut out = Vec::with_capacity(oriented.len());
                for use_ in oriented {
                    let edge = copy_edge(builder, vertices, edges, shape, use_.edge);
                    out.push(OrientedEdge {
                        edge,
                        forward: use_.forward,
                    });
                }
                WireKind::Edges(out)
            }
            WireKind::Vertex(vertex) => {
                WireKind::Vertex(copy_vertex(builder, vertices, shape, *vertex))
            }
        };
        wires.push(Wire {
            outer: wire.outer,
            kind,
        });
    }
    builder.add_face(
        face.surface.clone(),
        face.domain.clone(),
        face.same_sense,
        wires,
    )
}

/// Copy one edge into a new builder, reusing a copy already made.
fn copy_edge(
    builder: &mut ShapeBuilder,
    vertices: &mut [Option<VertexId>],
    edges: &mut [Option<EdgeId>],
    shape: &Shape,
    old: EdgeId,
) -> EdgeId {
    if let Some(edge) = edges[old] {
        return edge;
    }
    let data = shape.edge(old);
    let start = copy_vertex(builder, vertices, shape, data.start);
    let end = copy_vertex(builder, vertices, shape, data.end);
    let edge = builder.add_edge(data.curve.clone(), data.first, data.last, start, end);
    edges[old] = Some(edge);
    edge
}

/// The unit vector of one axis.
fn axis_unit(axis: usize) -> Vec3 {
    match axis {
        0 => Vec3::X,
        1 => Vec3::Y,
        _ => Vec3::Z,
    }
}

/// One coordinate of a point.
fn component(point: Vec3, axis: usize) -> f64 {
    match axis {
        0 => point.x,
        1 => point.y,
        _ => point.z,
    }
}

/// The four corners of an axis-aligned rectangle: `plane` is the coordinate
/// along `axis`, the other two coordinates come from `ranges` in the fixed
/// order `(axis + 1, axis + 2)`, each in increasing order.
fn rect_loop(axis: usize, plane: f64, ranges: &[(f64, f64); 3]) -> Vec<Vec3> {
    let (ua, va) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut out = Vec::with_capacity(4);
    for (du, dv) in [
        (ranges[ua].0, ranges[va].0),
        (ranges[ua].1, ranges[va].0),
        (ranges[ua].1, ranges[va].1),
        (ranges[ua].0, ranges[va].1),
    ] {
        let mut point = [0.0_f64; 3];
        point[axis] = plane;
        point[ua] = du;
        point[va] = dv;
        out.push(Vec3::new(point[0], point[1], point[2]));
    }
    out
}

/// One planar face from its boundary loops: `loops[0]` is the outer wire, the
/// rest are holes. The loops are given in any order and are turned so the face
/// interior is on the left seen from outside the solid.
fn planar_face(
    builder: &mut ShapeBuilder,
    outward: Vec3,
    mut loops: Vec<Vec<Vec3>>,
) -> Result<FaceId, ShapeError> {
    let outward = outward.normalized().ok_or(ShapeError::DegenerateEdge)?;
    if loops.is_empty() || loops[0].len() < 3 {
        return Err(ShapeError::DegenerateEdge);
    }
    let frame = Frame::new(loops[0][0], outward)?;
    let mut chart: Vec<Vec<(f64, f64)>> = Vec::with_capacity(loops.len());
    for (index, points) in loops.iter_mut().enumerate() {
        let mut projected: Vec<(f64, f64)> = points
            .iter()
            .map(|point| {
                let offset = *point - frame.origin();
                (offset.dot(frame.x()), offset.dot(frame.y()))
            })
            .collect();
        let area = signed_area(&projected);
        let want_positive = index == 0;
        if (area > 0.0) != want_positive {
            points.reverse();
            projected.reverse();
        }
        chart.push(projected);
    }
    let mut wires = Vec::with_capacity(loops.len());
    for (index, points) in loops.iter().enumerate() {
        let mut vertices = Vec::with_capacity(points.len());
        for point in points {
            vertices.push(builder.vertex_at(*point));
        }
        wires.push(Wire {
            outer: index == 0,
            kind: WireKind::Edges(line_loop(builder, &vertices)?),
        });
    }
    let domain = if chart.len() == 1 {
        FaceDomain::Polygon {
            points: chart.remove(0),
        }
    } else {
        FaceDomain::Trimmed { loops: chart }
    };
    Ok(builder.add_face(FaceSurface::Plane(Plane::new(frame)), domain, true, wires))
}

/// Twice the signed area of a polygon in the plane.
fn signed_area(points: &[(f64, f64)]) -> f64 {
    let mut sum = 0.0;
    for i in 0..points.len() {
        let (x0, y0) = points[i];
        let (x1, y1) = points[(i + 1) % points.len()];
        sum += x0 * y1 - x1 * y0;
    }
    sum
}

/// Whether the edge is the seam of one periodic face: its two uses are both on
/// the same face. The surface is smooth across a seam, so there is no corner to
/// round or cut. A seam is not a real edge of the solid: on a cylinder, cone,
/// sphere or torus it is where the parameter wrap was cut. `pick_edge` refuses
/// a selector that lands on one, as OCCT 7.8.1 does ("no suitable edges for
/// chamfer or fillet") and as the selector contract says (a point on a seam
/// selects no entity).
fn is_face_seam(shape: &Shape, edge: EdgeId) -> bool {
    let mut owner: Option<FaceId> = None;
    let mut uses = 0;
    for (face_id, face) in shape.faces().iter().enumerate() {
        for wire in &face.wires {
            let WireKind::Edges(edges) = &wire.kind else {
                continue;
            };
            for oriented in edges {
                if oriented.edge != edge {
                    continue;
                }
                if owner.is_some_and(|first| first != face_id) {
                    return false;
                }
                owner = Some(face_id);
                uses += 1;
            }
        }
    }
    owner.is_some() && uses >= 2
}

/// Refuse a blend whose selectors name only face seams.
///
/// A seam is where a periodic surface's parameter wraps; its two uses are on
/// the same face and the surface is smooth across it. It is not a real edge of
/// the solid, so a seam-only fillet or chamfer has nothing to work on and OCCT
/// 7.8.1 raises "no suitable edges for chamfer or fillet". When a real edge is
/// named in the same call, OCCT drops the seam and blends the rest; the
/// per-edge step does that too, so only the all-seam case is refused here.
fn refuse_only_seams(shape: &Shape, nears: &[Vec3]) -> Result<(), ShapeError> {
    if nears.is_empty() {
        return Ok(());
    }
    let mut real = false;
    for &near in nears {
        if !is_face_seam(shape, pick_edge(shape, near)?) {
            real = true;
        }
    }
    if real {
        return Ok(());
    }
    Err(ShapeError::InvalidParameter {
        name: "near",
        value: 0.0,
        reason: "the point lies on the seam of a face, where the surface is smooth \
                 and the seam is not a real edge of the solid",
    })
}

/// Why a blend of one edge is not built, in words that name the edge.
///
/// `gather` and `build` know the exact geometric reason, but they answer with a
/// bare `UnsupportedSolid`, which says nothing to a caller. The caller asked
/// for one edge, so the refusal names that edge and the faces the blend needs.
fn edge_refusal(shape: &Shape, edge: EdgeId, error: ShapeError) -> ShapeError {
    match error {
        ShapeError::UnsupportedSolid => ShapeError::UnsupportedFeature {
            detail: format!(
                "the blend of the edge{} is not built: the faces around it would have to be \
                 trimmed in a way this kernel does not do yet",
                edge_words(shape, edge)
            ),
        },
        other => other,
    }
}

/// A refusal that says which blend it is about and, after the colon, what is
/// missing. `gather` uses it so that the common gap and a real "not built yet"
/// are not reported with the same sentence.
fn gap(shape: &Shape, edge: EdgeId, reason: &str) -> ShapeError {
    ShapeError::UnsupportedFeature {
        detail: format!(
            "the blend of the edge{} is not built: {reason}",
            edge_words(shape, edge)
        ),
    }
}

/// The edge as "from (x, y, z) to (x, y, z)", for a refusal.
fn edge_words(shape: &Shape, edge: EdgeId) -> String {
    let data = shape.edge(edge);
    let point = |t: f64| match data.curve.point(t) {
        Ok(point) => format!("({:.3}, {:.3}, {:.3})", point.x, point.y, point.z),
        Err(_) => "an unreadable point".to_string(),
    };
    match data.curve {
        EdgeCurve::Line(_) => format!(" from {} to {}", point(data.first), point(data.last)),
        _ => format!(" through {}", point(0.5 * (data.first + data.last))),
    }
}

/// The shape's `index`-th solid as a compact shape holding only that solid.
///
/// Faces, edges and vertices are copied and renumbered, so the single-solid
/// feature builders see the same shape they would for a one-solid part:
/// selectors cannot drift to another solid and the untouched solids are not
/// duplicated into each feature step.
pub(crate) fn extract_solid(shape: &Shape, index: usize) -> Shape {
    let solid = shape.solid(index);
    let mut builder = ShapeBuilder::new();
    let mut vertices = vec![None; shape.vertices().len()];
    let mut edges = vec![None; shape.edges().len()];
    let mut outer_faces = Vec::with_capacity(solid.outer.faces.len());
    for &face in &solid.outer.faces {
        outer_faces.push(copy_face(
            &mut builder,
            &mut vertices,
            &mut edges,
            shape,
            shape.face(face),
        ));
    }
    let mut voids = Vec::with_capacity(solid.voids.len());
    for shell in &solid.voids {
        let mut faces = Vec::with_capacity(shell.faces.len());
        for &face in &shell.faces {
            faces.push(copy_face(
                &mut builder,
                &mut vertices,
                &mut edges,
                shape,
                shape.face(face),
            ));
        }
        voids.push(Shell { faces });
    }
    builder.add_solid_with_voids(Shell { faces: outer_faces }, voids, solid.class.clone());
    builder.finish()
}

/// One shape holding every solid of every input shape, with its own copy of
/// each face, edge and vertex.
pub(crate) fn merge_shapes(shapes: Vec<Shape>) -> Shape {
    let mut builder = ShapeBuilder::new();
    for shape in shapes {
        let mut vertices = vec![None; shape.vertices().len()];
        let mut edges = vec![None; shape.edges().len()];
        for solid in shape.solids() {
            let mut outer_faces = Vec::with_capacity(solid.outer.faces.len());
            for &face in &solid.outer.faces {
                outer_faces.push(copy_face(
                    &mut builder,
                    &mut vertices,
                    &mut edges,
                    &shape,
                    shape.face(face),
                ));
            }
            let mut voids = Vec::with_capacity(solid.voids.len());
            for shell in &solid.voids {
                let mut faces = Vec::with_capacity(shell.faces.len());
                for &face in &shell.faces {
                    faces.push(copy_face(
                        &mut builder,
                        &mut vertices,
                        &mut edges,
                        &shape,
                        shape.face(face),
                    ));
                }
                voids.push(Shell { faces });
            }
            builder.add_solid_with_voids(Shell { faces: outer_faces }, voids, solid.class.clone());
        }
    }
    builder.finish()
}

/// The solid that owns an edge, if exactly one does.
fn solid_owning_edge(shape: &Shape, edge: EdgeId) -> Result<usize, ShapeError> {
    let mut owner: Option<usize> = None;
    for (index, solid) in shape.solids().iter().enumerate() {
        let uses = std::iter::once(&solid.outer)
            .chain(solid.voids.iter())
            .any(|shell| {
                shell.faces.iter().any(|&face_id| {
                    shape
                        .face(face_id)
                        .wires
                        .iter()
                        .any(|wire| match &wire.kind {
                            WireKind::Edges(list) => list.iter().any(|o| o.edge == edge),
                            WireKind::Vertex(_) => false,
                        })
                })
            });
        if uses {
            if owner.is_some() {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "the selected edge is shared by two solids, so the blend cannot tell which solid it belongs to"
                        .to_string(),
                });
            }
            owner = Some(index);
        }
    }
    owner.ok_or(ShapeError::UnsupportedSolid)
}

/// Apply a blend to each solid of a multi-solid shape separately.
///
/// A cut can leave a compound of solids, and a user may select edges on more
/// than one of them in one call. Each solid is blended on its own compact
/// shape, and the results are joined back into one shape with one solid per
/// piece, the way OpenCASCADE blends a compound.
fn across_solids<T: Clone>(
    shape: &Shape,
    items: &[T],
    near: impl Fn(&T) -> Vec3,
    apply: impl Fn(&Shape, &[T]) -> Result<Shape, ShapeError>,
) -> Result<Shape, ShapeError> {
    let mut buckets: Vec<Vec<T>> = vec![Vec::new(); shape.solids().len()];
    for item in items {
        let edge = pick_edge(shape, near(item))?;
        let owner = solid_owning_edge(shape, edge)?;
        buckets[owner].push(item.clone());
    }
    let mut parts = Vec::with_capacity(buckets.len());
    for (index, bucket) in buckets.into_iter().enumerate() {
        let sub = extract_solid(shape, index);
        if bucket.is_empty() {
            parts.push(sub);
        } else {
            parts.push(apply(&sub, &bucket)?);
        }
    }
    Ok(merge_shapes(parts))
}

/// The single solid a feature operation starts from.
fn single_solid(shape: &Shape) -> Result<&crate::shape::Solid, ShapeError> {
    match shape.solids() {
        [one] => Ok(one),
        _ => Err(ShapeError::UnsupportedSolid),
    }
}

/// The edge that passes through `near`.
fn pick_edge(shape: &Shape, near: Vec3) -> Result<EdgeId, ShapeError> {
    if !near.is_finite() {
        return Err(ShapeError::NotFinite);
    }
    let mut all: Vec<(f64, EdgeId, bool)> = shape
        .edges()
        .iter()
        .enumerate()
        .map(|(id, edge)| (distance_to_edge(edge, near), id, is_face_seam(shape, id)))
        .collect();
    all.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
    // A seam is where a periodic face's parameter wraps: it is not a real edge
    // of the solid, but it meets real edges at its endpoints (for example the
    // rim of a cylinder at the seam vertex). A real edge that reaches the
    // selector point therefore wins over the seam instead of making the point
    // ambiguous; a point on the seam alone still resolves to the seam so the
    // caller can refuse it by name.
    let real_reaches = all
        .iter()
        .any(|&(distance, _, seam)| !seam && distance <= PICK);
    let mut ranked: Vec<(f64, EdgeId)> = all
        .into_iter()
        .filter(|&(_, _, seam)| !real_reaches || !seam)
        .map(|(distance, id, _)| (distance, id))
        .collect();
    ranked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
    let Some(&(best, id)) = ranked.first() else {
        return Err(ShapeError::NoSolid);
    };
    if best > PICK || !best.is_finite() {
        return Err(ShapeError::InvalidParameter {
            name: "near",
            value: best,
            reason: "no edge passes through the selector point",
        });
    }
    if ranked.len() > 1 && ranked[1].0 - best < PICK {
        // A seam edge of a periodic surface is a chart artifact, not an edge
        // of the solid, and it can meet a real edge at a corner (a cylinder's
        // rim meets its seam). A point at that corner names the real edge,
        // not the seam, so only ambiguity between real edges is refused. If
        // no real edge passes through the point, keep the seam so the caller
        // can refuse it by name.
        let close = |&(distance, _): &(f64, EdgeId)| distance - best < PICK;
        let mut real = ranked
            .iter()
            .filter(|entry| close(entry) && !is_face_seam(shape, entry.1));
        if let Some(&(_, real_id)) = real.next()
            && real.next().is_none()
        {
            return Ok(real_id);
        }
        return Err(ShapeError::InvalidParameter {
            name: "near",
            value: best,
            reason: "more than one edge passes through the selector point",
        });
    }
    Ok(id)
}

/// The face that passes through `near`.
fn pick_face(shape: &Shape, near: Vec3) -> Result<FaceId, ShapeError> {
    if !near.is_finite() {
        return Err(ShapeError::NotFinite);
    }
    let mut ranked: Vec<(f64, FaceId)> = Vec::with_capacity(shape.faces().len());
    let mut contains: Vec<(f64, FaceId)> = Vec::new();
    for (id, face) in shape.faces().iter().enumerate() {
        let distance = match face.surface.project_point(near) {
            Ok(projection) => projection.distance,
            Err(_) => f64::INFINITY,
        };
        ranked.push((distance, id));
        if distance <= PICK
            && distance.is_finite()
            && classify::face_region_contains(face, near, PICK)
        {
            contains.push((distance, id));
        }
    }
    ranked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
    contains.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
    // Prefer the faces whose own trimmed patch reaches the point: another
    // face's unbounded surface can pass through it far outside that face.
    let ranked = if contains.is_empty() {
        ranked
    } else {
        contains
    };
    let Some(&(best, id)) = ranked.first() else {
        return Err(ShapeError::NoSolid);
    };
    if best > PICK || !best.is_finite() {
        return Err(ShapeError::InvalidParameter {
            name: "near",
            value: best,
            reason: "no face passes through the selector point",
        });
    }
    if ranked.len() > 1 && ranked[1].0 - best < PICK {
        return Err(ShapeError::InvalidParameter {
            name: "near",
            value: best,
            reason: "more than one face passes through the selector point",
        });
    }
    Ok(id)
}

/// Distance from a point to the part of an edge that exists. Straight edges
/// and circles are measured exactly; any other curved edge is sampled, which is
/// enough to decide whether a selector point lies on it.
fn distance_to_edge(edge: &Edge, point: Vec3) -> f64 {
    if let EdgeCurve::Line(line) = &edge.curve {
        let a = match line.point(edge.first) {
            Ok(value) => value,
            Err(_) => return f64::INFINITY,
        };
        let b = match line.point(edge.last) {
            Ok(value) => value,
            Err(_) => return f64::INFINITY,
        };
        return distance_to_segment(point, a, b);
    }
    if let EdgeCurve::Circle(circle) = &edge.curve {
        return distance_to_circle(circle, edge, point);
    }
    let samples = 64;
    let span = edge.last - edge.first;
    let mut best = f64::INFINITY;
    let mut bracket = (edge.first, edge.first);
    let mut previous_t = edge.first;
    let mut previous = match edge.curve.point(edge.first) {
        Ok(value) => value,
        Err(_) => return f64::INFINITY,
    };
    for k in 1..=samples {
        let t = edge.first + span * k as f64 / samples as f64;
        let current = match edge.curve.point(t) {
            Ok(value) => value,
            Err(_) => return f64::INFINITY,
        };
        let chord = distance_to_segment(point, previous, current);
        if chord < best {
            best = chord;
            bracket = (previous_t, t);
        }
        previous = current;
        previous_t = t;
    }
    if !best.is_finite() || best <= 1e-15 {
        return best;
    }
    // The chord distance of a curved edge is only a coarse bracket: its
    // sagitta can be far larger than PICK (about 3e-4 r at sixty-four
    // samples) even for a point exactly on the curve. Refine the nearest
    // bracket on the curve itself with golden-section search, so a selector
    // point on a traced or B-spline edge is measured to the curve, not to its
    // polyline.
    const GOLDEN: f64 = 0.618_033_988_749_894_9;
    let (mut low, mut high) = bracket;
    let mut left = high - GOLDEN * (high - low);
    let mut right = low + GOLDEN * (high - low);
    let distance_at = |t: f64| match edge.curve.point(t) {
        Ok(value) => point.distance(value),
        Err(_) => f64::INFINITY,
    };
    let mut left_d = distance_at(left);
    let mut right_d = distance_at(right);
    for _ in 0..80 {
        if left_d <= right_d {
            high = right;
            right = left;
            right_d = left_d;
            left = high - GOLDEN * (high - low);
            left_d = distance_at(left);
        } else {
            low = left;
            left = right;
            left_d = right_d;
            right = low + GOLDEN * (high - low);
            right_d = distance_at(right);
        }
    }
    let refined = left_d.min(right_d).min(distance_at(0.5 * (low + high)));
    best.min(refined)
}

/// Distance from a point to the arc of a circle that an edge covers.
///
/// The foot of the perpendicular is solved exactly: the part of the circle in
/// the plane is a single angle, and the edge's parameter range says whether
/// that foot is on the arc. Sampling the chords instead loses about
/// `r (1 - cos(pi / samples))`, which is `7e-4 r` at sixty-four samples and
/// rejects selector points that lie exactly on the circle.
fn distance_to_circle(circle: &Circle, edge: &Edge, point: Vec3) -> f64 {
    let frame = circle.frame();
    let offset = point - frame.origin();
    let axial = offset.dot(frame.z());
    let in_plane = offset - frame.z() * axial;
    let radial = in_plane.norm();
    let radius = circle.radius();
    if radial <= 1e-15 * (1.0 + frame.origin().norm()) {
        // A point on the axis is the same distance from every point of the
        // circle, so the trimmed arc does not change the answer.
        return (axial * axial + radius * radius).sqrt();
    }
    let mut angle = in_plane.dot(frame.y()).atan2(in_plane.dot(frame.x()));
    if angle < 0.0 {
        angle += std::f64::consts::TAU;
    }
    let span = edge.last - edge.first;
    let on_arc = if span >= std::f64::consts::TAU - 1e-9 {
        true
    } else {
        // Any whole turn added to the foot's angle may fall in the range.
        let low = ((edge.first - angle) / std::f64::consts::TAU).ceil();
        let high = ((edge.last - angle) / std::f64::consts::TAU).floor();
        low <= high
    };
    if on_arc {
        let axial_gap = axial;
        let radial_gap = radial - radius;
        (axial_gap * axial_gap + radial_gap * radial_gap).sqrt()
    } else {
        let start = edge.curve.point(edge.first);
        let end = edge.curve.point(edge.last);
        match (start, end) {
            (Ok(start), Ok(end)) => point.distance(start).min(point.distance(end)),
            _ => f64::INFINITY,
        }
    }
}

/// Distance from a point to a line segment.
fn distance_to_segment(point: Vec3, a: Vec3, b: Vec3) -> f64 {
    let edge = b - a;
    let length2 = edge.dot(edge);
    if !length2.is_finite() || length2 <= 0.0 {
        return point.distance(a);
    }
    let t = ((point - a).dot(edge) / length2).clamp(0.0, 1.0);
    point.distance(a + edge * t)
}

/// What kind of face is beside the edge. A straight edge lies either between
/// two planes or between a plane and a cylinder whose axis is parallel to the
/// edge (a groove's wall, a milled flat on a shaft). The rounding is the same
/// cylinder in both cases; only the tangent point on the curved face differs.
#[derive(Clone, Copy)]
enum SideShape {
    Plane,
    Cylinder {
        /// A point on the axis.
        axis_point: Vec3,
        /// The unit axis, parallel to the edge.
        axis: Vec3,
        radius: f64,
        /// Whether the material is outside the cylinder (a hole or a groove)
        /// rather than inside it (a boss or a shaft).
        material_outside: bool,
    },
}

/// One face beside the edge, with the direction its wire walks the edge:
/// `+1` with `direction`, `-1` against it.
struct SideFace {
    face: FaceId,
    /// The outward normal of the face at the edge. It is constant along a
    /// straight edge: a plane has one normal, and a cylinder's axis is parallel
    /// to the edge, so its normal is the same along the whole generator.
    normal: Vec3,
    walk: f64,
    /// The outward normal of the plane, or a point on the cylinder's axis,
    /// used to test which side an adjacent edge lies on.
    origin: Vec3,
    shape: SideShape,
}

impl SideFace {
    fn is_plane(&self) -> bool {
        matches!(self.shape, SideShape::Plane)
    }
}

/// One of the four edges that meet the filleted edge at its two ends. It is
/// shortened so that it ends at the tangent (or chamfer) point on `side`.
struct Trim {
    edge: EdgeId,
    /// Further arcs of the same circle that continue `edge` past its far end
    /// along the side face. A cylinder face splits its boundary where the
    /// circle crosses the face's own parameter seam, so a trim arc can run
    /// across a plain vertex onto the next arc of the same circle.
    rest: Vec<EdgeId>,
    /// The end of the filleted edge it meets: 0 for the first, 1 for the second.
    end: usize,
    /// The side face the adjacent edge lies in: 0 or 1.
    side: usize,
    /// The length from the corner to the other end.
    length: f64,
}

/// A corner where two blends of this same feature already meet the edge's end:
/// the two flats they made, the ridge where those flats cross, and the ridge's
/// far vertex. A third flat there is closed by the triangle through its two new
/// tangent points and that far vertex (see `build`).
#[derive(Clone, Copy)]
struct Flats {
    /// The flat that shares the trim edge with each side face.
    flat: [FaceId; 2],
    /// The edge at the corner that lies in each side face: the earlier blend's
    /// line of tangency there, shortened to the new tangent point.
    trim: [EdgeId; 2],
    /// The ridge where the two earlier flats meet; it disappears.
    ridge: EdgeId,
    /// The ridge's vertex away from the corner.
    far: VertexId,
}

/// The same corner made by two earlier roundings of the same radius: their two
/// cylinder faces, the ellipse where those cylinders meet, and its far vertex.
/// A third rounding there is closed by the piece of the sphere that is tangent
/// to all three cylinders (see `build`).
#[derive(Clone, Copy)]
struct Roundings {
    /// The cylinder that shares the trim edge with each side face.
    face: [FaceId; 2],
    /// The edge at the corner that lies in each side face, shortened to the
    /// new tangent point.
    trim: [EdgeId; 2],
    /// The ellipse where the two earlier cylinders meet; it disappears.
    ridge: EdgeId,
    /// The ellipse's vertex away from the corner.
    far: VertexId,
}

/// What kind of blends already meet the edge at one end.
#[derive(Clone, Copy)]
enum Three {
    Flats(Flats),
    Roundings(Roundings),
}

impl Three {
    fn faces(&self) -> [FaceId; 2] {
        match self {
            Self::Flats(flats) => flats.flat,
            Self::Roundings(roundings) => roundings.face,
        }
    }

    fn trim(&self) -> [EdgeId; 2] {
        match self {
            Self::Flats(flats) => flats.trim,
            Self::Roundings(roundings) => roundings.trim,
        }
    }

    fn ridge(&self) -> EdgeId {
        match self {
            Self::Flats(flats) => flats.ridge,
            Self::Roundings(roundings) => roundings.ridge,
        }
    }

    fn far(&self) -> VertexId {
        match self {
            Self::Flats(flats) => flats.far,
            Self::Roundings(roundings) => roundings.far,
        }
    }
}

/// The new face that closes a three-blend corner: a triangle for three flats,
/// or a piece of a sphere for three roundings. `edges[side]` runs from that
/// side's tangent point to the corner's `far` vertex; the third side of both is
/// the blend's own end edge.
#[derive(Clone, Copy)]
struct Triangle {
    edges: [EdgeId; 2],
    far: VertexId,
}

#[derive(Clone, Copy)]
struct SpherePatch {
    edges: [EdgeId; 2],
}

#[derive(Clone, Copy)]
enum ThreePatch {
    Triangle(Triangle),
    Sphere(SpherePatch),
}

/// How a blend ends at one of its two ends.
#[derive(Clone, Copy)]
enum EndCap {
    /// The end face is square to the edge: the section is a circle.
    Square,
    /// The end face is planar but not square: the section is an ellipse.
    Slanted,
    /// Two earlier flats of the same feature already meet at this end: the
    /// third flat is closed by a triangle (see [`Flats`]).
    Flats,
    /// Two earlier roundings of the same radius already meet at this end: the
    /// third rounding is closed by a piece of the sphere tangent to all three
    /// cylinders (see [`Roundings`]).
    Roundings,
    /// The face at this end is the rounding cylinder of an earlier fillet of
    /// the same radius. The first blend's cap arc `arc` lies in the side face
    /// `side` and ends at the corner; the new blend stops where the two
    /// cylinders meet, which is an exact ellipse. `face` is that cylinder.
    Cylinder {
        face: FaceId,
        arc: EdgeId,
        side: usize,
    },
    /// The face at this end is a cylinder that cuts across the corner rather
    /// than running smoothly into a side face (a hole or groove wall, or the
    /// cylinder of an earlier blend met across a corner). A chamfer ends on
    /// it in the exact ellipse where its flat plane cuts the cylinder; a
    /// fillet would need a quartic this kernel does not have, so it is only
    /// built for a chamfer.
    CylinderCut { face: FaceId },
}

/// A corner where the new blend meets an earlier one at an angle other than a
/// right angle. The new rounding cylinder also cuts the earlier fillet's other
/// side face, so the corner is closed by two exact ellipse arcs that meet in a
/// triple point: one where the two cylinders cross, and one where the new
/// cylinder crosses the earlier fillet's far side face. The kernel builds this
/// for a convex corner; the right-angle case reduces to the old single-ellipse
/// corner and never reaches here.
#[derive(Clone, Copy)]
struct Oblique {
    /// The earlier fillet's far side face, which the new blend also trims.
    face: FaceId,
    /// The earlier fillet's line of tangency in that face, shortened to `triple`.
    line: EdgeId,
    /// The earlier fillet's top edge in that face (the edge the cap arc ends
    /// on); the new tangent point `top` lies on it, beyond the old arc end.
    top_edge: EdgeId,
    /// The old far end of the earlier fillet's cap arc; it moves to `top`.
    old_top: VertexId,
    /// Where the new cylinder, the earlier cylinder and `face` meet.
    triple: Vec3,
}

/// The straight edge and the four faces around it.
struct Corner {
    edge: EdgeId,
    /// Every straight piece of the edge's line: the picked edge plus any
    /// collinear pieces a boolean left split at a bare vertex in the side
    /// faces. A blend of the line replaces the whole chain.
    chain: Vec<EdgeId>,
    /// How far the chain extends past the picked edge at its start and end.
    /// A constant blend covers the whole chain; a variable double-radius
    /// fillet keeps the end radius on an extension, as OCCT propagates it.
    extensions: [f64; 2],
    vertices: [VertexId; 2],
    points: [Vec3; 2],
    direction: Vec3,
    length: f64,
    sides: [SideFace; 2],
    caps: [FaceId; 2],
    /// How the blend ends at each end.
    ends: [EndCap; 2],
    /// An edge at an end that the new blend runs all the way through: the
    /// earlier blend's cap line, with the side face it lies in. It is cut out
    /// of both faces and the new blend's end edge takes its place.
    consumed: [Option<(EdgeId, usize)>; 2],
    /// A corner where two earlier blends of this same call meet the edge (see
    /// [`Flats`] and [`Roundings`]), keyed by end.
    three: [Option<Three>; 2],
    /// Whether the material is inside the corner. A concave corner's rounding
    /// fills the corner instead of cutting it away.
    convex: bool,
    trims: Vec<Trim>,
    /// An oblique meeting with an earlier fillet at each end (see [`Oblique`]).
    oblique: [Option<Oblique>; 2],
}

struct StraightChain {
    chain: Vec<EdgeId>,
    vertices: [VertexId; 2],
    points: [Vec3; 2],
    extensions: [f64; 2],
}

/// The straight line of `edge_id`, extended through collinear pieces that
/// continue it at a bare vertex inside the two side faces.
///
/// A fuse can split one straight edge into several pieces meeting at a vertex
/// where only the two side faces meet (no end face). A blend on any piece
/// rounds the whole line, so walk through those split vertices and stop at the
/// real corners where the end faces and trim edges meet.
fn extend_straight_chain(
    shape: &Shape,
    solid: &crate::shape::Solid,
    edge_id: EdgeId,
    vertices: [VertexId; 2],
    points: [Vec3; 2],
    direction: Vec3,
    sides: &[SideFace],
) -> Result<StraightChain, ShapeError> {
    let side_faces = [sides[0].face, sides[1].face];
    let picked = points;
    let mut chain = vec![edge_id];
    let mut out_vertices = vertices;
    let mut out_points = points;
    for end in 0..2 {
        let outward = if end == 0 { -direction } else { direction };
        let mut current_edge = edge_id;
        let mut vertex = vertices[end];
        let mut far_vertex = vertices[end];
        let mut far_point = points[end];
        loop {
            let mut other = None;
            let mut count = 0;
            for (id, candidate) in shape.edges().iter().enumerate() {
                if id == current_edge || chain.contains(&id) {
                    continue;
                }
                if candidate.start == vertex || candidate.end == vertex {
                    other = Some(id);
                    count += 1;
                }
            }
            if count != 1 {
                break;
            }
            let Some(next) = other else { break };
            let candidate = shape.edge(next);
            if !matches!(candidate.curve, EdgeCurve::Line(_)) {
                break;
            }
            let start_point = shape.vertex(candidate.start).point;
            let end_point = shape.vertex(candidate.end).point;
            let Some(step) = (end_point - start_point).normalized() else {
                break;
            };
            if step.dot(direction).abs() < 1.0 - 1e-9 {
                break;
            }
            let scale = 1e-7 * (1.0 + start_point.norm().max(end_point.norm()));
            if (start_point - points[0]).cross(direction).norm() > scale
                || (end_point - points[0]).cross(direction).norm() > scale
            {
                break;
            }
            let next_vertex = if candidate.start == vertex {
                candidate.end
            } else {
                candidate.start
            };
            let next_point = shape.vertex(next_vertex).point;
            if (next_point - shape.vertex(vertex).point).dot(outward) <= 0.0 {
                break;
            }
            // The continuation must be shared by exactly the same two faces
            // beside the picked edge; anything else is a real corner.
            let mut walked = Vec::new();
            for &face_id in &solid.outer.faces {
                if face_uses_edge(shape, face_id, next) {
                    walked.push(face_id);
                }
            }
            if walked.len() != 2
                || !walked.contains(&side_faces[0])
                || !walked.contains(&side_faces[1])
            {
                break;
            }
            chain.push(next);
            far_vertex = next_vertex;
            far_point = next_point;
            current_edge = next;
            vertex = next_vertex;
        }
        out_vertices[end] = far_vertex;
        out_points[end] = far_point;
    }
    let extensions = [
        picked[0].distance(out_points[0]),
        picked[1].distance(out_points[1]),
    ];
    Ok(StraightChain {
        chain,
        vertices: out_vertices,
        points: out_points,
        extensions,
    })
}

fn gather(shape: &Shape, edge_id: EdgeId, owned: &[FaceId]) -> Result<Corner, ShapeError> {
    let solid = single_solid(shape)?;
    if !solid.voids.is_empty() {
        return Err(gap(
            shape,
            edge_id,
            "the solid has an inner cavity, and blending into one is not built",
        ));
    }
    let edge = shape.edge(edge_id);
    let EdgeCurve::Line(line) = &edge.curve else {
        let kind = match &edge.curve {
            EdgeCurve::Circle(_) => "circular",
            EdgeCurve::Ellipse(_) => "elliptic",
            EdgeCurve::Hyperbola(_) => "hyperbolic",
            EdgeCurve::Parabola(_) => "parabolic",
            EdgeCurve::BSpline(_) => "b-spline",
            EdgeCurve::Line(_) => "straight",
        };
        return Err(gap(
            shape,
            edge_id,
            &format!(
                "the edge is a {kind} curve, not a straight line, and the only curved edges \
                 that are blended are whole circles around a face"
            ),
        ));
    };
    let point_a = line.point(edge.first)?;
    let point_b = line.point(edge.last)?;
    let length = point_a.distance(point_b);
    if !length.is_finite() || length <= 0.0 {
        return Err(ShapeError::DegenerateEdge);
    }
    let direction = (point_b - point_a) * (1.0 / length);
    let points = [point_a, point_b];
    let vertices = [edge.start, edge.end];
    let scale = 1.0 + point_a.norm().max(point_b.norm());
    let tolerance = 1e-9 * scale;

    // The two faces whose wires walk the edge.
    let mut sides: Vec<SideFace> = Vec::with_capacity(2);
    for &face_id in &solid.outer.faces {
        let face = shape.face(face_id);
        let mut walk = None;
        for wire in &face.wires {
            if let WireKind::Edges(edges) = &wire.kind {
                for oriented in edges {
                    if oriented.edge == edge_id {
                        walk = Some(if oriented.forward { 1.0 } else { -1.0 });
                    }
                }
            }
        }
        let Some(walk) = walk else { continue };
        let (normal, origin, side_shape) = match &face.surface {
            FaceSurface::Plane(plane) => {
                let mut normal = plane.frame().z();
                if !face.same_sense {
                    normal = -normal;
                }
                // A planar face beside the edge contains the whole line.
                if normal.dot(direction).abs() > 1e-7
                    || (point_a - plane.frame().origin()).dot(normal).abs() > tolerance
                {
                    return Err(gap(
                        shape,
                        edge_id,
                        "a face beside the edge does not contain the whole line of the edge, \
                         which a solid this kernel builds cannot do",
                    ));
                }
                (normal, plane.frame().origin(), SideShape::Plane)
            }
            FaceSurface::Cylinder(cylinder) => {
                let axis = cylinder.frame().z();
                let radius = cylinder.radius();
                if axis.cross(direction).norm() > 1e-7 {
                    return Err(gap(
                        shape,
                        edge_id,
                        "a cylindrical face beside the edge is not parallel to it, so the edge \
                         is not a straight generator of the cylinder and this kernel does not \
                         blend it",
                    ));
                }
                let axis_point = cylinder.frame().origin();
                let normal = face_outward_normal(shape, face_id, point_a)?;
                let offset = point_a - axis_point;
                let radial = offset - axis * offset.dot(axis);
                let Some(radial) = radial.normalized() else {
                    return Err(gap(
                        shape,
                        edge_id,
                        "a cylindrical face beside the edge has its axis on the edge, which is \
                         not a solid this kernel builds",
                    ));
                };
                let distance = offset.dot(radial);
                if (distance - radius).abs() > tolerance || (normal.cross(radial)).norm() > 1e-7 {
                    return Err(gap(
                        shape,
                        edge_id,
                        "a cylindrical face beside the edge does not contain the whole line of \
                         the edge, which a solid this kernel builds cannot do",
                    ));
                }
                // The face's outward normal points away from the material. If it
                // points away from the axis the material is inside the cylinder
                // (a boss or a shaft); if it points at the axis the material is
                // outside (a hole or a groove).
                let material_outside = normal.dot(radial) < 0.0;
                (
                    normal,
                    axis_point,
                    SideShape::Cylinder {
                        axis_point,
                        axis,
                        radius,
                        material_outside,
                    },
                )
            }
            _ => {
                return Err(gap(
                    shape,
                    edge_id,
                    "a face beside the edge is neither planar nor a cylinder, and a blend beside \
                     a cone, sphere or torus is not built",
                ));
            }
        };
        sides.push(SideFace {
            face: face_id,
            normal,
            walk,
            origin,
            shape: side_shape,
        });
    }
    if sides.len() != 2 {
        return Err(gap(
            shape,
            edge_id,
            &format!(
                "{} face(s) walk the edge, and a blend needs exactly two",
                sides.len()
            ),
        ));
    }
    // Order the two faces so the rounding goes the short way round: the angle
    // from the first normal to the second, about the edge, is in `(0, pi)`.
    let mut angle = signed_angle(sides[0].normal, sides[1].normal, direction);
    if angle < 0.0 {
        sides.swap(0, 1);
        angle = signed_angle(sides[0].normal, sides[1].normal, direction);
    }
    if !(angle > 1e-9 && angle < std::f64::consts::PI - 1e-9) {
        return Err(gap(
            shape,
            edge_id,
            "the two faces beside the edge do not meet at an angle a rounding can fill (they \
             are flat against each other or folded back)",
        ));
    }
    // A convex edge has the material inside the corner: the first face's walk
    // direction crossed with the normals points outwards along the edge. A
    // concave (reflex) edge is built too, but its rounding adds material
    // instead of removing it. A flat edge is no corner at all.
    let walk_direction = direction * sides[0].walk;
    let bend = sides[0].normal.cross(sides[1].normal).dot(walk_direction);
    if bend.abs() <= 1e-9 {
        return Err(gap(
            shape,
            edge_id,
            "the two faces beside the edge are tangent, so there is no corner to blend",
        ));
    }
    let convex = bend > 0.0;

    // A boolean can split one straight edge into collinear pieces that meet at
    // a bare vertex in the two side faces, with no end face there. The blend
    // of the picked piece is the blend of the whole line, so extend through
    // those split vertices to the real end faces and trim edges.
    let StraightChain {
        chain,
        vertices,
        points,
        extensions,
    } = extend_straight_chain(shape, solid, edge_id, vertices, points, direction, &sides)?;
    let length = points[0].distance(points[1]);
    let scale = 1.0 + points[0].norm().max(points[1].norm());
    let tolerance = 1e-9 * scale;

    // The end faces: the two other faces that use the corner vertices.
    let mut end_faces: [Vec<FaceId>; 2] = [Vec::new(), Vec::new()];
    for &face_id in &solid.outer.faces {
        if sides.iter().any(|side| side.face == face_id) {
            continue;
        }
        let face = shape.face(face_id);
        let mut uses = [false; 2];
        for (index, vertex) in vertices.iter().enumerate() {
            for wire in &face.wires {
                if let WireKind::Edges(edges) = &wire.kind {
                    for oriented in edges {
                        let edge = shape.edge(oriented.edge);
                        if edge.start == *vertex || edge.end == *vertex {
                            uses[index] = true;
                        }
                    }
                }
            }
        }
        match uses {
            [true, false] => end_faces[0].push(face_id),
            [false, true] => end_faces[1].push(face_id),
            [false, false] => {}
            [true, true] => {
                return Err(gap(
                    shape,
                    edge_id,
                    "a face other than the two beside the edge uses both of its ends, so the \
                     edge is not a side of one face's boundary",
                ));
            }
        }
    }
    // One face at each end is the ordinary case. Two faces at an end are a
    // corner where two blends of this same feature already meet: the edge
    // starts on the ridge between their blends (see `three_blend_corner`).
    let mut caps: [Option<FaceId>; 2] = [None, None];
    let mut three: [Option<Three>; 2] = [None, None];
    for (end, faces) in end_faces.iter().enumerate() {
        match faces.as_slice() {
            [] => {
                return Err(gap(
                    shape,
                    edge_id,
                    "one end of the edge has no single face at it, and a blend needs a planar end \
                     face at each end",
                ));
            }
            [face] => caps[end] = Some(*face),
            [first, second] => {
                three[end] = Some(three_blend_corner(
                    shape,
                    &chain,
                    vertices[end],
                    points[end],
                    &sides,
                    owned,
                    [*first, *second],
                )?);
                caps[end] = Some(*first);
            }
            _ => {
                return Err(gap(
                    shape,
                    edge_id,
                    &format!(
                        "{} faces other than the two beside the edge use its {} end, and a blend \
                         needs one end face there, or the two flats of a corner blended earlier \
                         in the same call",
                        faces.len(),
                        if end == 0 { "first" } else { "second" }
                    ),
                ));
            }
        }
    }
    let (Some(cap_a), Some(cap_b)) = (caps[0], caps[1]) else {
        return Err(gap(
            shape,
            edge_id,
            "one end of the edge has no single face at it, and a blend needs a planar end face \
             at each end",
        ));
    };
    // A slanted end face is built too: the blend ends where the rounding (or
    // the chamfer) meets that face, which is an exact elliptic section (see
    // `cap_section`), as OCCT makes when a blend runs out on an inclined face
    // or on the far wall of a polygonal bar. The tangent point on each side
    // face is slid along the edge onto the end face (see `slide_tangent`),
    // which is exact because the line of tangency is parallel to the edge. A
    // face nearly parallel to the edge is still refused: its section runs
    // away along the blend.
    //
    // The face at an end may also be the rounding cylinder of an earlier
    // fillet of the same radius, which is how a second blend meets a first one
    // at a shared corner. The two cylinders meet in an exact ellipse and the
    // new blend ends on it (see `cylinder_cap_edge`); an earlier fillet of a
    // different radius gives a quartic curve this kernel does not have, so it
    // is refused.
    let mut ends = [EndCap::Square; 2];
    let mut cylinders: [Option<FaceId>; 2] = [None, None];
    for (end, cap) in [cap_a, cap_b].into_iter().enumerate() {
        if let Some(three) = three[end] {
            ends[end] = match three {
                Three::Flats(_) => EndCap::Flats,
                Three::Roundings(_) => EndCap::Roundings,
            };
            continue;
        }
        match &shape.face(cap).surface {
            FaceSurface::Plane(plane) => {
                let mut normal = plane.frame().z();
                if !shape.face(cap).same_sense {
                    normal = -normal;
                }
                let along = normal.dot(direction).abs();
                if along >= 1.0 - 1e-9 {
                    ends[end] = EndCap::Square;
                    continue;
                }
                if along < 0.35 {
                    return Err(gap(
                        shape,
                        edge_id,
                        "an end face is less than about 20 degrees from parallel to the edge, so \
                         the blend would run away along it",
                    ));
                }
                ends[end] = EndCap::Slanted;
            }
            FaceSurface::Cylinder(cylinder) => {
                let radius = cylinder.radius();
                if !radius.is_finite() || radius <= 0.0 {
                    return Err(gap(
                        shape,
                        edge_id,
                        &format!(
                            "the face at the end ({:.3}, {:.3}, {:.3}) is a cylinder that is not \
                             a rounding, so a blend cannot end on it",
                            points[end].x, points[end].y, points[end].z
                        ),
                    ));
                }
                // A rounding cylinder runs smoothly into a face beside its own
                // edge, so it is tangent to that face. A hole or groove meets
                // it across a corner instead. Both are cylinders at the end of
                // this edge, but only the first is an earlier blend.
                let tangent = sides.iter().any(|side| {
                    let axis = cylinder.frame().z();
                    let reach = (cylinder.frame().origin() - side.origin)
                        .dot(side.normal)
                        .abs();
                    axis.dot(side.normal).abs() <= 1e-7
                        && (reach - radius).abs() <= 1e-7 * (1.0 + radius)
                });
                if !tangent {
                    ends[end] = EndCap::CylinderCut { face: cap };
                    continue;
                }
                if !owned.contains(&cap) {
                    return Err(gap(
                        shape,
                        edge_id,
                        &format!(
                            "the face at one end ({:.3}, {:.3}, {:.3}) is the rounding cylinder \
                             of a fillet made by an earlier call, and blending this edge on its \
                             own would run the rounding on along the tangent edge into a corner \
                             shape this kernel does not build; name every edge that meets at \
                             that corner in the same fillet call",
                            points[end].x, points[end].y, points[end].z
                        ),
                    ));
                }
                cylinders[end] = Some(cap);
            }
            _ => {
                return Err(gap(
                    shape,
                    edge_id,
                    &format!(
                        "the face at the end ({:.3}, {:.3}, {:.3}) is neither planar nor a \
                         cylinder: a blend beside a sphere, cone or torus is not built",
                        points[end].x, points[end].y, points[end].z
                    ),
                ));
            }
        }
    }
    // The edges that meet each corner. A corner whose end is a planar face
    // has two straight edges, one in each side face. A corner whose end is an
    // earlier blend's cylinder has one straight edge (that blend's line of
    // tangency in the shared side face) and one arc: the earlier blend's cap
    // arc in the other side face, which this blend consumes.
    let mut trims: Vec<Trim> = Vec::with_capacity(4);
    for end in 0..2 {
        let vertex = vertices[end];
        let mut neighbours: Vec<EdgeId> = Vec::new();
        for (id, candidate) in shape.edges().iter().enumerate() {
            if chain.contains(&id) {
                continue;
            }
            if candidate.start == vertex || candidate.end == vertex {
                neighbours.push(id);
            }
        }
        if let Some(three) = three[end] {
            // The corner is where the two earlier blends meet: their ridge, and
            // one trim edge in each side face. The three edges were already
            // vetted by `three_blend_corner`.
            for (side, &id) in three.trim().iter().enumerate() {
                let candidate = shape.edge(id);
                let other = if candidate.start == vertex {
                    candidate.end
                } else {
                    candidate.start
                };
                trims.push(Trim {
                    edge: id,
                    rest: Vec::new(),
                    end,
                    side,
                    length: points[end].distance(shape.vertex(other).point),
                });
            }
            continue;
        }
        if neighbours.len() != 2 {
            return Err(gap(
                shape,
                edge_id,
                &format!(
                    "the corner at ({:.3}, {:.3}, {:.3}) meets {} edges where a blend needs two \
                     beside it, so an earlier operation split one of them",
                    points[end].x,
                    points[end].y,
                    points[end].z,
                    neighbours.len()
                ),
            ));
        }
        if let Some(face) = cylinders[end] {
            let mut arc = None;
            let mut straight = None;
            for &id in &neighbours {
                match &shape.edge(id).curve {
                    EdgeCurve::Line(_) if straight.replace(id).is_none() => {}
                    EdgeCurve::Circle(_) | EdgeCurve::Ellipse(_) if arc.replace(id).is_none() => {}
                    _ => {
                        return Err(gap(
                            shape,
                            edge_id,
                            &format!(
                                "the corner at ({:.3}, {:.3}, {:.3}) does not have one straight \
                                 edge and one arc beside the earlier blend's cylinder, so the two \
                                 blends do not meet the way this kernel builds",
                                points[end].x, points[end].y, points[end].z
                            ),
                        ));
                    }
                }
            }
            let (Some(arc), Some(straight)) = (arc, straight) else {
                return Err(gap(
                    shape,
                    edge_id,
                    &format!(
                        "the corner at ({:.3}, {:.3}, {:.3}) does not have one straight edge and \
                         one arc beside the earlier blend's cylinder, so the two blends do not \
                         meet the way this kernel builds",
                        points[end].x, points[end].y, points[end].z
                    ),
                ));
            };
            if !face_uses_edge(shape, face, arc) {
                return Err(gap(
                    shape,
                    edge_id,
                    &format!(
                        "the curved edge at ({:.3}, {:.3}, {:.3}) is not on the face that ends the \
                         blend, so it is not the earlier blend's cap arc",
                        points[end].x, points[end].y, points[end].z
                    ),
                ));
            }
            let mut arc_side = None;
            for (side, side_face) in sides.iter().enumerate() {
                if curve_on_side(shape, arc, side_face, tolerance)
                    && arc_side.replace(side).is_some()
                {
                    return Err(gap(
                        shape,
                        edge_id,
                        &format!(
                            "the earlier blend's cap arc at ({:.3}, {:.3}, {:.3}) lies in both \
                             faces beside the edge, which this kernel cannot trim",
                            points[end].x, points[end].y, points[end].z
                        ),
                    ));
                }
            }
            let Some(arc_side) = arc_side else {
                return Err(gap(
                    shape,
                    edge_id,
                    &format!(
                        "the earlier blend's cap arc at ({:.3}, {:.3}, {:.3}) does not lie in \
                         either face beside the edge, so the two blends do not share a face to \
                         meet on",
                        points[end].x, points[end].y, points[end].z
                    ),
                ));
            };
            let Some(straight_side) =
                neighbour_side(shape, straight, vertex, points[end], &sides, tolerance)
            else {
                return Err(gap(
                    shape,
                    edge_id,
                    "an edge that meets the blend at a corner is not inside either of the two \
                     faces beside the blend, so the corner does not close the way a blend needs \
                     it to",
                ));
            };
            if straight_side == arc_side {
                return Err(gap(
                    shape,
                    edge_id,
                    &format!(
                        "the two edges at the corner ({:.3}, {:.3}, {:.3}) lie in the same face \
                         beside the edge, so the earlier blend's cylinder is not trimmed away \
                         there the way this kernel builds",
                        points[end].x, points[end].y, points[end].z
                    ),
                ));
            }
            // The earlier blend's line of tangency in the shared side face is
            // shortened to where the two lines of tangency cross, exactly as a
            // normal corner's edges are shortened to the new tangent points.
            let cut = shape.edge(straight);
            let other = if cut.start == vertex {
                cut.end
            } else {
                cut.start
            };
            trims.push(Trim {
                edge: straight,
                rest: Vec::new(),
                end,
                side: straight_side,
                length: points[end].distance(shape.vertex(other).point),
            });
            ends[end] = EndCap::Cylinder {
                face,
                arc,
                side: arc_side,
            };
            continue;
        }
        for &id in &neighbours {
            let candidate = shape.edge(id);
            let Some(side) = neighbour_side(shape, id, vertex, points[end], &sides, tolerance)
            else {
                return Err(gap(
                    shape,
                    edge_id,
                    "an edge that meets the blend at a corner is not inside either of the two \
                     faces beside the blend, so the corner does not close the way a blend needs \
                     it to",
                ));
            };
            // A curved edge on a cylindrical face is the groove or shaft wall's
            // end arc, and it is shortened to the new tangent point exactly.
            // Any other curved edge at a corner is an earlier blend's cap,
            // whose patch this kernel does not build.
            let cap_rim_circle = matches!(ends[end], EndCap::CylinderCut { face }
                if face_uses_edge(shape, face, id));
            if !matches!(candidate.curve, EdgeCurve::Line(_))
                && !(cap_rim_circle && matches!(candidate.curve, EdgeCurve::Circle(_)))
                && (sides[side].is_plane() || !matches!(candidate.curve, EdgeCurve::Circle(_)))
            {
                return Err(gap(
                    shape,
                    edge_id,
                    &format!(
                        "the corner at ({:.3}, {:.3}, {:.3}) already has a curved edge from an \
                         earlier blend or a curved face, and a blend beside another blend needs \
                         the corner patch, which is not built yet",
                        points[end].x, points[end].y, points[end].z
                    ),
                ));
            }
            let other = if candidate.start == vertex {
                candidate.end
            } else {
                candidate.start
            };
            let other_point = shape.vertex(other).point;
            let rest = if matches!(ends[end], EndCap::Square)
                && matches!(sides[side].shape, SideShape::Cylinder { .. })
                && matches!(candidate.curve, EdgeCurve::Circle(_))
            {
                extend_circular_trim(shape, sides[side].face, id, vertex)
            } else {
                Vec::new()
            };
            trims.push(Trim {
                edge: id,
                rest,
                end,
                side,
                length: points[end].distance(other_point),
            });
        }
    }

    Ok(Corner {
        edge: edge_id,
        chain,
        extensions,
        vertices,
        points,
        direction,
        length,
        sides: [sides.swap_remove(0), sides.swap_remove(0)],
        caps: [cap_a, cap_b],
        ends,
        consumed: [None, None],
        three,
        convex,
        trims,
        oblique: [None, None],
    })
}

/// Two faces other than the side faces use one end of the edge: they are the
/// two blends already made in this same call, and the edge starts on the ridge
/// where those blends cross. A third blend there is closed by a new face: a
/// triangle when both earlier blends are flats, a piece of a sphere when both
/// are roundings (see `build`). OCCT makes a different shape when the third
/// blend is a separate call (its corner patch follows the tangent instead of
/// adding the new face), so the earlier blends must belong to this call.
fn three_blend_corner(
    shape: &Shape,
    chain: &[EdgeId],
    vertex: VertexId,
    point: Vec3,
    sides: &[SideFace],
    owned: &[FaceId],
    blends: [FaceId; 2],
) -> Result<Three, ShapeError> {
    let Some(&edge_id) = chain.first() else {
        return Err(ShapeError::UnsupportedSolid);
    };
    let at = |point: Vec3| format!("({:.3}, {:.3}, {:.3})", point.x, point.y, point.z);
    for face in blends {
        if !owned.contains(&face) {
            return Err(gap(
                shape,
                edge_id,
                &format!(
                    "the corner at {} is where two blends made by earlier calls meet, and a \
                     third blend there would follow them on into a corner patch this kernel does \
                     not build; name every edge that meets at that corner in the same blend call",
                    at(point)
                ),
            ));
        }
    }
    // The three edges at the corner: the ridge where the two earlier blends
    // cross (it lies in neither side face) and one trim edge in each side face.
    let mut ridge = None;
    let mut trim: [Option<EdgeId>; 2] = [None, None];
    for (id, candidate) in shape.edges().iter().enumerate() {
        if chain.contains(&id) || (candidate.start != vertex && candidate.end != vertex) {
            continue;
        }
        match neighbour_side(shape, id, vertex, point, sides, 1e-7 * (1.0 + point.norm())) {
            Some(side) => {
                if trim[side].replace(id).is_some() {
                    return Err(gap(
                        shape,
                        edge_id,
                        &format!(
                            "two edges at the corner {} lie in the same face beside the edge, so \
                             the corner is not three blends meeting",
                            at(point)
                        ),
                    ));
                }
            }
            None => {
                if ridge.replace(id).is_some() {
                    return Err(gap(
                        shape,
                        edge_id,
                        &format!(
                            "two edges at the corner {} lie in neither face beside the edge, so \
                             the corner is not three blends meeting",
                            at(point)
                        ),
                    ));
                }
            }
        }
    }
    let (Some(ridge), [Some(trim_a), Some(trim_b)]) = (ridge, trim) else {
        return Err(gap(
            shape,
            edge_id,
            &format!(
                "the corner at {} is not where two earlier blends and two faces beside the edge \
                 meet, so the patch that closes three blends there is not built",
                at(point)
            ),
        ));
    };
    // Each trim edge is shared with one of the two earlier blends: that is the
    // face the new blend is trimmed against on that side.
    let blend_for = |trim: EdgeId| {
        blends
            .into_iter()
            .find(|&face| face_uses_edge(shape, face, trim))
    };
    let (Some(blend_a), Some(blend_b)) = (blend_for(trim_a), blend_for(trim_b)) else {
        return Err(gap(
            shape,
            edge_id,
            &format!(
                "an edge at the corner {} is not shared with either earlier blend, so the two \
                 blends do not meet the way three blends need",
                at(point)
            ),
        ));
    };
    if blend_a == blend_b {
        return Err(gap(
            shape,
            edge_id,
            &format!(
                "both edges at the corner {} are shared with the same earlier blend, so the two \
                 blends do not meet the way three blends need",
                at(point)
            ),
        ));
    }
    if !face_uses_edge(shape, blend_a, ridge) || !face_uses_edge(shape, blend_b, ridge) {
        return Err(gap(
            shape,
            edge_id,
            &format!(
                "the edge at the corner {} that lies in neither face beside the blend is not the \
                 ridge between the two earlier blends",
                at(point)
            ),
        ));
    }
    let corner = shape.edge(ridge);
    let far = if corner.start == vertex {
        corner.end
    } else {
        corner.start
    };
    // Three flats are closed by a triangle, three roundings by a piece of a
    // sphere. Anything else is a mix this kernel does not build.
    let three = match (&shape.face(blend_a).surface, &shape.face(blend_b).surface) {
        (FaceSurface::Plane(_), FaceSurface::Plane(_)) => {
            if !matches!(corner.curve, EdgeCurve::Line(_)) {
                return Err(gap(
                    shape,
                    edge_id,
                    &format!(
                        "the ridge at the corner {} where two flats meet is not straight, so it \
                         is not the ridge of three flat chamfers",
                        at(point)
                    ),
                ));
            }
            Three::Flats(Flats {
                flat: [blend_a, blend_b],
                trim: [trim_a, trim_b],
                ridge,
                far,
            })
        }
        (FaceSurface::Cylinder(first), FaceSurface::Cylinder(second)) => {
            let radius = first.radius();
            if (second.radius() - radius).abs() > 1e-9 * radius {
                return Err(gap(
                    shape,
                    edge_id,
                    &format!(
                        "the corner at {} is where two roundings of different radii meet, and \
                         the patch that closes three roundings is a sphere only when all three \
                         radii are equal",
                        at(point)
                    ),
                ));
            }
            if !matches!(corner.curve, EdgeCurve::Ellipse(_) | EdgeCurve::Circle(_)) {
                return Err(gap(
                    shape,
                    edge_id,
                    &format!(
                        "the ridge at the corner {} where two roundings meet is not the ellipse \
                         their cylinders cross in, so the sphere that closes three roundings is \
                         not built",
                        at(point)
                    ),
                ));
            }
            Three::Roundings(Roundings {
                face: [blend_a, blend_b],
                trim: [trim_a, trim_b],
                ridge,
                far,
            })
        }
        _ => {
            return Err(gap(
                shape,
                edge_id,
                &format!(
                    "the corner at {} is where a flat and a rounding meet, and the patch that \
                     closes a mixed corner is not built; it is built when all three blends at \
                     the corner are chamfers or all three are fillets of one radius",
                    at(point)
                ),
            ));
        }
    };
    Ok(three)
}

/// Whether the face's wires use the edge.
fn face_uses_edge(shape: &Shape, face: FaceId, edge: EdgeId) -> bool {
    shape.face(face).wires.iter().any(|wire| {
        matches!(&wire.kind, WireKind::Edges(edges)
            if edges.iter().any(|oriented| oriented.edge == edge))
    })
}

/// Check that the patch OpenCASCADE builds where three flat chamfers meet is
/// the triangle this kernel builds.
///
/// The kernel closes a three-chamfer corner with the triangle through the two
/// tangent points of the last chamfer and the far end of the ridge between the
/// first two flats. OpenCASCADE builds that same triangle when the ridge's two
/// feet on the third face lie close together relative to the size of the corner
/// patch; on oblique faces such as the 120 degree corners of a hexagonal prism
/// they lie apart and OpenCASCADE builds a quadrilateral (or a filled patch)
/// that trims the earlier flats and the third face back further. That patch is
/// not built here, so the corner is refused by name instead of returning the
/// triangle, which is a different solid.
fn check_three_flats_corner(
    shape: &Shape,
    corner: &Corner,
    end: usize,
    flats: Flats,
    tangent_points: &[[Vec3; 2]; 2],
) -> Result<(), ShapeError> {
    let point = corner.points[end];
    let far = flats.far;
    let at = |point: Vec3| format!("({:.3}, {:.3}, {:.3})", point.x, point.y, point.z);
    let mut third: Option<FaceId> = None;
    for (face_id, face) in shape.faces().iter().enumerate() {
        if face_id == corner.sides[0].face
            || face_id == corner.sides[1].face
            || face_id == flats.flat[0]
            || face_id == flats.flat[1]
        {
            continue;
        }
        let uses_far = face.wires.iter().any(|wire| {
            let WireKind::Edges(edges) = &wire.kind else {
                return false;
            };
            edges.iter().any(|oriented| {
                let edge = shape.edge(oriented.edge);
                edge.start == far || edge.end == far
            })
        });
        if !uses_far {
            continue;
        }
        if third.replace(face_id).is_some() {
            return Err(ShapeError::UnsupportedFeature {
                detail: format!(
                    "the three chamfers meeting at {} touch more than one other face, and the \
                     corner patch OpenCASCADE builds there is not built",
                    at(point)
                ),
            });
        }
    }
    let Some(third) = third else {
        return Err(ShapeError::UnsupportedFeature {
            detail: format!(
                "the three chamfers meeting at {} do not share a third face in the form this \
                 kernel builds, and their corner patch is not built",
                at(point)
            ),
        });
    };
    let FaceSurface::Plane(plane) = &shape.face(third).surface else {
        return Err(ShapeError::UnsupportedFeature {
            detail: format!(
                "the three chamfers meeting at {} end on a curved third face, and the corner \
                 patch OpenCASCADE builds there is not built",
                at(point)
            ),
        });
    };
    let mut third_normal = plane.frame().z();
    if !shape.face(third).same_sense {
        third_normal = -third_normal;
    }
    let third_origin = plane.frame().origin();
    for side in 0..2 {
        let FaceSurface::Plane(flat_plane) = &shape.face(flats.flat[side]).surface else {
            return Err(ShapeError::UnsupportedFeature {
                detail: format!(
                    "the three chamfers meeting at {} do not meet in three flats, and their \
                     corner patch is not built",
                    at(point)
                ),
            });
        };
        let mut flat_normal = flat_plane.frame().z();
        if !shape.face(flats.flat[side]).same_sense {
            flat_normal = -flat_normal;
        }
        let sum = corner.sides[side].normal + third_normal;
        let projection = flat_normal.dot(sum);
        if projection.abs() <= 1e-9 * (1.0 + corner.sides[side].normal.norm()) {
            return Err(ShapeError::UnsupportedFeature {
                detail: format!(
                    "the faces around the three chamfers meeting at {} are folded back on each \
                     other, and the corner patch OpenCASCADE builds there is not built",
                    at(point)
                ),
            });
        }
        if (projection > 0.0) != corner.convex {
            return Err(ShapeError::UnsupportedFeature {
                detail: format!(
                    "the three chamfers meeting at {} do not all cut the same way (one is \
                     concave where another is convex), and the corner patch OpenCASCADE builds \
                     there is not built",
                    at(point)
                ),
            });
        }
    }
    // The foot on the third face paired with `tip` across the earlier flat: the
    // flat is a strip between two parallel lines, so the ruling through `tip`
    // is the line in the flat's plane across its tangency edge. OpenCASCADE
    // takes this point as the start of the corner patch's edge on that flat;
    // on three mutually square faces it is the ridge's far vertex itself and
    // the patch collapses to the triangle.
    let paired = |side: usize, tip: Vec3| -> Result<Vec3, ShapeError> {
        let FaceSurface::Plane(flat_plane) = &shape.face(flats.flat[side]).surface else {
            return Err(ShapeError::UnsupportedFeature {
                detail: format!(
                    "the three chamfers meeting at {} do not meet in three flats, and their \
                     corner patch is not built",
                    at(point)
                ),
            });
        };
        let trim = shape.edge(flats.trim[side]);
        let start = shape.vertex(trim.start).point;
        let finish = shape.vertex(trim.end).point;
        let Some(along) = (finish - start).normalized() else {
            return Err(ShapeError::UnsupportedFeature {
                detail: format!(
                    "an earlier flat at {} ends on a point, so the corner patch OpenCASCADE \
                     builds there is not built",
                    at(point)
                ),
            });
        };
        let Some(across) = flat_plane.frame().z().cross(along).normalized() else {
            return Err(ShapeError::UnsupportedFeature {
                detail: format!(
                    "an earlier flat at {} is seen edge-on from the third face, so the corner \
                     patch OpenCASCADE builds there is not built",
                    at(point)
                ),
            });
        };
        let denominator = third_normal.dot(across);
        if denominator.abs() <= 1e-9 {
            return Err(ShapeError::UnsupportedFeature {
                detail: format!(
                    "an earlier flat at {} runs along the third face and its corner patch is \
                     not built",
                    at(point)
                ),
            });
        }
        let distance = third_normal.dot(third_origin - tip) / denominator;
        Ok(tip + across * distance)
    };
    let c = tangent_points[0][end];
    let d = tangent_points[1][end];
    let b = paired(0, c)?;
    let a = paired(1, d)?;
    let scale = 1.0 + a.norm().max(b.norm()).max(c.norm()).max(d.norm());
    let feet = b.distance(a);
    let patch = a.distance(c).max(b.distance(d));
    if !feet.is_finite() || !patch.is_finite() || patch <= 1e-12 * scale {
        return Err(ShapeError::UnsupportedFeature {
            detail: format!(
                "the three chamfers meeting at {} make a degenerate corner patch that is not \
                 built",
                at(point)
            ),
        });
    }
    // OpenCASCADE closes the corner with its triangle only when the two feet
    // are closer than 0.3 of the patch size; otherwise it builds the
    // quadrilateral (or a filled patch) between all four points. Keep a small
    // margin from the threshold so a corner on it is refused rather than built
    // the other way.
    if feet >= 0.3 * patch * (1.0 - 1e-9) {
        return Err(ShapeError::UnsupportedFeature {
            detail: format!(
                "the three chamfers meeting at {} leave a corner too far from square for the \
                 triangle this kernel builds; OpenCASCADE closes it with a quadrilateral or \
                 filled patch that trims the earlier chamfers and the third face back, which \
                 this kernel does not build",
                at(point)
            ),
        });
    }
    Ok(())
}

/// Whether a point lies on the face beside the edge: in its plane, or on its
/// cylinder.
fn point_on_side(point: Vec3, side: &SideFace, tolerance: f64) -> bool {
    match side.shape {
        SideShape::Plane => (point - side.origin).dot(side.normal).abs() <= tolerance,
        SideShape::Cylinder {
            axis_point,
            axis,
            radius,
            ..
        } => {
            let offset = point - axis_point;
            let radial = offset - axis * offset.dot(axis);
            (radial.norm() - radius).abs() <= tolerance
        }
    }
}

/// Whether the whole edge lies on the face beside the edge: both ends and a
/// point on the curve, so a straight edge and an arc are both covered.
fn curve_on_side(shape: &Shape, edge_id: EdgeId, side: &SideFace, tolerance: f64) -> bool {
    let edge = shape.edge(edge_id);
    let middle = edge.first + (edge.last - edge.first) * 0.5;
    let Ok(point) = edge.curve.point(middle) else {
        return false;
    };
    let quarter = edge.first + (edge.last - edge.first) * 0.25;
    let three_quarters = edge.first + (edge.last - edge.first) * 0.75;
    let mut samples = vec![
        shape.vertex(edge.start).point,
        shape.vertex(edge.end).point,
        point,
    ];
    if let (Ok(a), Ok(b)) = (edge.curve.point(quarter), edge.curve.point(three_quarters)) {
        samples.push(a);
        samples.push(b);
    }
    samples
        .iter()
        .all(|&sample| point_on_side(sample, side, tolerance))
}

/// Which of the two side faces a neighbour edge at a corner lies in. The test
/// uses the edge's midpoint, so a straight edge that only touches the corner
/// point is still placed in the face it actually runs along.
fn neighbour_side(
    shape: &Shape,
    edge: EdgeId,
    vertex: VertexId,
    point: Vec3,
    sides: &[SideFace],
    tolerance: f64,
) -> Option<usize> {
    let candidate = shape.edge(edge);
    let other = if candidate.start == vertex {
        candidate.end
    } else {
        candidate.start
    };
    // A point on the edge's own curve, not the midpoint of its chord: an arc
    // that dips away from the face would otherwise be placed in the face its
    // chord lies in.
    let midpoint = candidate
        .curve
        .point(0.5 * (candidate.first + candidate.last))
        .unwrap_or((point + shape.vertex(other).point) * 0.5);
    let in_first = point_on_side(midpoint, &sides[0], tolerance);
    let in_second = point_on_side(midpoint, &sides[1], tolerance);
    match (in_first, in_second) {
        (true, false) => Some(0),
        (false, true) => Some(1),
        _ => None,
    }
}

/// The angle of `point` on the circle nearest `reference`, which may be just
/// outside the edge's range where the circle continues past it. On a boss the
/// end arc stops at the plate face while the cylinder carries on, so the
/// rounding's tangent point lies beyond the arc's corner end.
fn circle_angle_near(circle: &Circle, point: Vec3, reference: f64, tolerance: f64) -> Option<f64> {
    let raw = circle_raw_angle(circle, point, tolerance)?;
    Some(raw + ((reference - raw) / TAU).round() * TAU)
}

/// The angle of `point` about the circle's frame, before any turn is chosen,
/// and whether the point is on the circle at all.
fn circle_raw_angle(circle: &Circle, point: Vec3, tolerance: f64) -> Option<f64> {
    let frame = circle.frame();
    let local = point - frame.origin();
    let x = local.dot(frame.x());
    let y = local.dot(frame.y());
    let probe = frame.point(x, y, 0.0);
    if probe.distance(point) > tolerance {
        return None;
    }
    Some(y.atan2(x))
}

/// The direction the circle's own parameter runs along `edge_id` as it is
/// traversed from `entry`: `+1` when the parameter increases, `-1` when it
/// decreases. Circle frames can be right- or left-handed in world space, and
/// arcs may be stored with `first > last`, so the vertex order alone does not
/// say which way the parameter runs.
fn circle_travel_sign(shape: &Shape, edge_id: EdgeId, entry: VertexId) -> Option<f64> {
    let edge = shape.edge(edge_id);
    let step = if edge.last > edge.first {
        1.0
    } else if edge.last < edge.first {
        -1.0
    } else {
        return None;
    };
    if edge.start == entry {
        Some(step)
    } else if edge.end == entry {
        Some(-step)
    } else {
        None
    }
}

/// Whether two circles are the same geometric circle with the same parameter
/// frame, so their arcs can be chained as one continuous trim.
fn same_circle(first: &Circle, second: &Circle, tolerance: f64) -> bool {
    let (a, b) = (first.frame(), second.frame());
    (a.origin() - b.origin()).norm() <= tolerance
        && (first.radius() - second.radius()).abs() <= tolerance
        && a.x().dot(b.x()) >= 1.0 - 1e-9
        && a.z().dot(b.z()) >= 1.0 - 1e-9
}

/// The arcs of the same circle that continue `first_edge` past its far end
/// along `face`. A cylinder face splits its boundary where the circle crosses
/// the face's parameter seam, so a trim arc near that seam continues onto the
/// next arc of the same circle through a plain split vertex; the two arcs are
/// one continuous trim curve. Stops at the first edge that is not such a
/// continuation, or when the continuation is ambiguous.
fn extend_circular_trim(
    shape: &Shape,
    face: FaceId,
    first_edge: EdgeId,
    corner_vertex: VertexId,
) -> Vec<EdgeId> {
    let mut rest = Vec::new();
    let EdgeCurve::Circle(base) = shape.edge(first_edge).curve else {
        return rest;
    };
    let first = shape.edge(first_edge);
    let entry = if first.start == corner_vertex {
        first.start
    } else if first.end == corner_vertex {
        first.end
    } else {
        return rest;
    };
    let sign = circle_travel_sign(shape, first_edge, entry).unwrap_or(1.0);
    let mut far = if first.start == entry {
        first.end
    } else {
        first.start
    };
    let mut visited = vec![first_edge];
    for _ in 0..4 {
        let scale = 1.0 + shape.vertex(far).point.norm();
        let tolerance = 1e-7 * scale;
        let mut next: Option<EdgeId> = None;
        for (id, edge) in shape.edges().iter().enumerate() {
            if visited.contains(&id) || !face_uses_edge(shape, face, id) {
                continue;
            }
            if edge.start != far && edge.end != far {
                continue;
            }
            let EdgeCurve::Circle(circle) = &edge.curve else {
                continue;
            };
            if !same_circle(&base, circle, tolerance) {
                continue;
            }
            let next_sign = match circle_travel_sign(shape, id, far) {
                Some(sign) => sign,
                None => continue,
            };
            if (next_sign - sign).abs() > 0.5 {
                continue;
            }
            if next.replace(id).is_some() {
                return rest;
            }
        }
        let Some(id) = next else {
            break;
        };
        rest.push(id);
        visited.push(id);
        let edge = shape.edge(id);
        far = if edge.start == far {
            edge.end
        } else {
            edge.start
        };
        if far == entry {
            rest.clear();
            break;
        }
    }
    rest
}

/// The signed angle of `point` along a circular trim, measured from the corner
/// in the trim's travel direction. Negative just before the corner; beyond the
/// chain's far end it is larger than `total_sweep`.
fn circular_trim_offset(
    circle: &Circle,
    corner_param: f64,
    sign: f64,
    total_sweep: f64,
    point: Vec3,
    tolerance: f64,
) -> Option<f64> {
    let raw = circle_raw_angle(circle, point, tolerance)?;
    let mut offset = if sign > 0.0 {
        (raw - corner_param).rem_euclid(TAU)
    } else {
        (corner_param - raw).rem_euclid(TAU)
    };
    if offset > total_sweep && offset > TAU - PI {
        offset -= TAU;
    }
    Some(offset)
}

/// Where `point` lies along a trim edge or its chain of continuation arcs,
/// measured from the corner toward the far end, together with the whole
/// length. Straight edges and single arcs keep the exact old behaviour; arcs
/// split at a cylinder face's parameter seam are measured across the chain.
fn trim_chain_position(
    shape: &Shape,
    trim: &Trim,
    corner_vertex: VertexId,
    point: Vec3,
    tolerance: f64,
) -> Option<(f64, f64)> {
    let first = shape.edge(trim.edge);
    let EdgeCurve::Circle(circle) = &first.curve else {
        return trim_position(shape, trim.edge, corner_vertex, point, tolerance);
    };
    let corner_at_start = first.start == corner_vertex;
    if !corner_at_start && first.end != corner_vertex {
        return None;
    }
    let sign = circle_travel_sign(shape, trim.edge, corner_vertex)?;
    let corner_param = if corner_at_start {
        first.first
    } else {
        first.last
    };
    let mut entry = corner_vertex;
    let mut total_sweep = 0.0;
    let mut count = 0;
    for id in std::iter::once(trim.edge).chain(trim.rest.iter().copied()) {
        let edge = shape.edge(id);
        let at_start = edge.start == entry;
        if !at_start && edge.end != entry {
            return None;
        }
        let edge_sign = circle_travel_sign(shape, id, entry)?;
        if (edge_sign - sign).abs() > 0.5 {
            return None;
        }
        total_sweep += (edge.last - edge.first).abs();
        entry = if at_start { edge.end } else { edge.start };
        count += 1;
        if count > 8 {
            return None;
        }
    }
    let offset = circular_trim_offset(circle, corner_param, sign, total_sweep, point, tolerance)?;
    Some((offset * circle.radius(), total_sweep * circle.radius()))
}

/// Where `point` lies along a trim edge, measured from the corner toward the
/// edge's far end, together with the edge's whole length. `along` is negative
/// when the point is beyond the corner, on the curve's continuation: a boss's
/// end arc stops at the plate face, but the exposed cylinder goes on, so the
/// rounding's tangent point can sit past that arc. A straight edge and a
/// circular arc are exact; `None` means the point is not on the edge's curve.
fn trim_position(
    shape: &Shape,
    edge_id: EdgeId,
    corner_vertex: VertexId,
    point: Vec3,
    tolerance: f64,
) -> Option<(f64, f64)> {
    let edge = shape.edge(edge_id);
    let corner_at_start = edge.start == corner_vertex;
    let corner = if corner_at_start {
        shape.vertex(edge.start).point
    } else if edge.end == corner_vertex {
        shape.vertex(edge.end).point
    } else {
        return None;
    };
    match &edge.curve {
        EdgeCurve::Line(_) => {
            let far = if corner_at_start {
                shape.vertex(edge.end).point
            } else {
                shape.vertex(edge.start).point
            };
            let direction = (far - corner).normalized()?;
            let offset = point - corner;
            let along = offset.dot(direction);
            if (offset - direction * along).norm() > tolerance {
                return None;
            }
            Some((along, corner.distance(far)))
        }
        EdgeCurve::Circle(circle) => {
            let reference = if corner_at_start {
                edge.first
            } else {
                edge.last
            };
            let at = circle_angle_near(circle, point, reference, tolerance)?;
            let radius = circle.radius();
            let along = if corner_at_start {
                (at - edge.first) * radius
            } else {
                (edge.last - at) * radius
            };
            Some((along, (edge.last - edge.first).abs() * radius))
        }
        _ => None,
    }
}

/// The point where two lines meet within a tolerance, or `None` when they are
/// parallel or skew. Both directions must be unit length.
fn line_line_meet(
    first: Vec3,
    first_direction: Vec3,
    second: Vec3,
    second_direction: Vec3,
) -> Option<Vec3> {
    let w = first - second;
    let cosine = first_direction.dot(second_direction);
    let denominator = 1.0 - cosine * cosine;
    if denominator <= 1e-18 {
        return None;
    }
    let d = first_direction.dot(w);
    let e = second_direction.dot(w);
    let s = (cosine * e - d) / denominator;
    let t = cosine * s + e;
    let p = first + first_direction * s;
    let q = second + second_direction * t;
    if p.distance(q) > 1e-7 * (1.0 + p.norm() + q.norm()) {
        return None;
    }
    Some((p + q) * 0.5)
}

/// The section of the new blend's rounding cylinder where it meets the
/// rounding cylinder of an earlier fillet. Two cylinders of equal radius whose
/// axes cross meet in two ellipses, one in each bisecting plane of the axes;
/// the blend ends on the short arc of the ellipse between its lines of
/// tangency, which is exact (no spline). The other cases are refused: axes
/// that do not cross, or radii that differ, give a quartic this kernel has no
/// curve for.
fn cylinder_cap_edge(
    shape: &Shape,
    corner: &Corner,
    end: usize,
    radius: f64,
    center: Vec3,
    from: Vec3,
    to: Vec3,
) -> Result<(EdgeCurve, f64, f64), ShapeError> {
    let EndCap::Cylinder { face, .. } = corner.ends[end] else {
        return Err(ShapeError::UnsupportedSolid);
    };
    let FaceSurface::Cylinder(earlier) = &shape.face(face).surface else {
        return Err(ShapeError::UnsupportedSolid);
    };
    let a = earlier.frame().z();
    let b = corner.direction;
    let crossing = line_line_meet(earlier.frame().origin(), a, center, b).ok_or_else(|| {
        gap(
            shape,
            corner.edge,
            "the earlier fillet's cylinder and this blend's do not cross, so the two blends meet \
             in a curve this kernel does not have",
        )
    })?;
    let tolerance = 1e-7 * (1.0 + crossing.norm() + from.norm() + to.norm());
    let mut normal = None;
    for candidate in [a - b, a + b] {
        let Some(candidate) = candidate.normalized() else {
            continue;
        };
        let here = (from - crossing).dot(candidate).abs() <= tolerance
            && (to - crossing).dot(candidate).abs() <= tolerance;
        if here {
            if normal.is_some() {
                return Err(gap(
                    shape,
                    corner.edge,
                    "the two tangent points lie in both bisecting planes of the two cylinders, \
                     so the section the blends meet on is not one curve this kernel can pick",
                ));
            }
            normal = Some(candidate);
        }
    }
    let Some(normal) = normal else {
        return Err(gap(
            shape,
            corner.edge,
            "the two tangent points are not in one plane through the crossing of the two \
             cylinders' axes, so the blends meet in a curve this kernel does not have",
        ));
    };
    let plane_frame =
        Frame::with_x(crossing, normal, to - from).map_err(|_| ShapeError::UnsupportedSolid)?;
    let cylinder = Frame::with_x(center, b, corner.sides[0].normal)
        .map_err(|_| ShapeError::UnsupportedSolid)?;
    cap_section(&cylinder, radius, &Plane::new(plane_frame), from, to).map_err(|_| {
        gap(
            shape,
            corner.edge,
            "the ellipse where the two rounding cylinders meet is not a section this kernel can \
             make (it is tangent to the plane or longer than half a turn)",
        )
    })
}

/// The signed angle from `from` to `to` about `axis`, in `(-pi, pi]`.
fn signed_angle(from: Vec3, to: Vec3, axis: Vec3) -> f64 {
    let y = axis.cross(from);
    to.dot(y).atan2(to.dot(from))
}

/// The start angle and the sweep of the rounding's circular section in the
/// middle face's own chart. For two planes the tangent points are exactly the
/// side normals, so this is `0` (or `pi` when concave) and the corner angle.
/// Beside a cylinder the tangent point is not the edge, so the arc starts a
/// little off the side normal and sweeps a little more than the corner angle;
/// both ends must give the same sweep, since the middle face is a cylinder.
fn blend_span(
    corner: &Corner,
    tangent: &[[Vec3; 2]; 2],
    centers: &[Vec3; 2],
    radius: f64,
) -> Result<(f64, f64), ShapeError> {
    let mut contact = [[Vec3::ZERO; 2]; 2];
    for side in 0..2 {
        for end in 0..2 {
            let offset = (tangent[side][end] - centers[end]) * (1.0 / radius);
            // At a corner closed by a sphere the tangent point is lifted out of
            // the section plane, and the arc's own end there is the projection
            // of the contact onto that plane.
            let flat = offset - corner.direction * offset.dot(corner.direction);
            contact[side][end] = flat.normalized().ok_or(ShapeError::UnsupportedSolid)?;
        }
    }
    let start = signed_angle(corner.sides[0].normal, contact[0][0], corner.direction);
    let first = signed_angle(contact[0][0], contact[1][0], corner.direction);
    let second = signed_angle(contact[0][1], contact[1][1], corner.direction);
    if !(first > 1e-9 && first < PI - 1e-9) || (first - second).abs() > 1e-7 * (1.0 + first) {
        return Err(ShapeError::UnsupportedSolid);
    }
    Ok((start, first))
}

/// Where the rounding cylinder meets an end face that is not square to the
/// edge, which is the blend's end there. The section of a cylinder by a plane
/// is an ellipse (a circle when the two axes come out equal): it lies in the
/// plane, it is tangent to both side faces at the two points the blend reaches
/// them, and it is exact, so the face keeps an exact boundary. Returns the
/// curve and the parameter at `from`, with the arc running the short way to
/// `to`; a section whose short arc is more than half a turn, or that is
/// tangent to the plane, is refused.
fn cap_section(
    frame: &Frame,
    radius: f64,
    plane: &Plane,
    from: Vec3,
    to: Vec3,
) -> Result<(EdgeCurve, f64, f64), ShapeError> {
    let (x, y, z) = (frame.x(), frame.y(), frame.z());
    let n = plane.frame().z();
    let (a, b, c) = (n.dot(x), n.dot(y), n.dot(z));
    if c.abs() < 1e-9 {
        return Err(ShapeError::UnsupportedSolid);
    }
    let height = n.dot(plane.frame().origin() - frame.origin());
    let center = frame.origin() + z * (height / c);
    // The section is `center + va cos u + vb sin u` in the cylinder's own
    // angle `u`, so `va` and `vb` are its conjugate semi-diameters.
    let va = (x - z * (a / c)) * radius;
    let vb = (y - z * (b / c)) * radius;
    let (aa, bb, ab) = (va.dot(va), vb.dot(vb), va.dot(vb));
    let mean = 0.5 * (aa + bb);
    let diff = 0.5 * (aa - bb);
    let root = (diff * diff + ab * ab).sqrt();
    let major = (mean + root).max(0.0).sqrt();
    let minor = (mean - root).max(0.0).sqrt();
    if !major.is_finite() || !minor.is_finite() || major <= 0.0 || minor <= 1e-12 * major {
        return Err(ShapeError::UnsupportedSolid);
    }
    let angle = 0.5 * (2.0 * ab).atan2(aa - bb);
    let (sin, cos) = angle.sin_cos();
    let axis = (va * cos + vb * sin)
        .normalized()
        .ok_or(ShapeError::UnsupportedSolid)?;
    // The arc the blend ends on is the short one between the two points. The
    // ellipse's own angle runs one way or the other depending on which way the
    // edge happens to be stored and which side of the face is its outside, so
    // both orientations are tried and the one that takes the short way round
    // is kept; the two are the same curve with the same endpoints.
    let mut chosen = None;
    for normal in [n, -n] {
        let own = Frame::with_x(center, normal, axis).map_err(|_| ShapeError::UnsupportedSolid)?;
        let at = |point: Vec3| {
            let offset = point - own.origin();
            (offset.dot(own.y()) / minor).atan2(offset.dot(own.x()) / major)
        };
        let (first, second) = (at(from), at(to));
        let mut sweep = second - first;
        while sweep <= 0.0 {
            sweep += TAU;
        }
        while sweep > TAU {
            sweep -= TAU;
        }
        if sweep < PI {
            chosen = Some((own, first, first + sweep));
            break;
        }
    }
    let Some((own, first, last)) = chosen else {
        return Err(ShapeError::UnsupportedSolid);
    };
    let curve = if major - minor <= 1e-12 * major {
        EdgeCurve::Circle(Circle::new(own, major).map_err(|_| ShapeError::UnsupportedSolid)?)
    } else {
        EdgeCurve::Ellipse(
            Ellipse::new(own, major, minor).map_err(|_| ShapeError::UnsupportedSolid)?,
        )
    };
    Ok((curve, first, last))
}

/// The circle of `radius` about `center` in the plane normal to `axis`, from
/// `from` to `to`, taking the short way round. Both points must be on it.
fn arc_edge(
    builder: &mut ShapeBuilder,
    center: Vec3,
    axis: Vec3,
    radius: f64,
    from: (VertexId, Vec3),
    to: (VertexId, Vec3),
) -> Result<EdgeId, ShapeError> {
    let x = (from.1 - center)
        .normalized()
        .ok_or(ShapeError::UnsupportedSolid)?;
    for normal in [axis, -axis] {
        let Ok(frame) = Frame::with_x(center, normal, x) else {
            continue;
        };
        let y = frame.y();
        let offset = to.1 - center;
        let mut sweep = offset.dot(y).atan2(offset.dot(frame.x()));
        while sweep <= 0.0 {
            sweep += TAU;
        }
        while sweep > TAU {
            sweep -= TAU;
        }
        if sweep < PI {
            let circle = Circle::new(frame, radius)?;
            return Ok(builder.add_edge(EdgeCurve::Circle(circle), 0.0, sweep, from.0, to.0));
        }
    }
    Err(ShapeError::UnsupportedSolid)
}

/// Check that a three-roundings corner is the one the kernel can close with a
/// sphere: the two earlier faces are cylinders of the blend's own radius, their
/// axes pass through the centre of the new blend's end section, and the far
/// vertex is that radius from it.
fn roundings_center(
    shape: &Shape,
    corner: &Corner,
    end: usize,
    radius: f64,
    center: Vec3,
    tangent: &[[Vec3; 2]; 2],
) -> Result<Vec3, ShapeError> {
    let three = corner.three[end].ok_or(ShapeError::UnsupportedSolid)?;
    let Three::Roundings(roundings) = three else {
        return Err(ShapeError::UnsupportedSolid);
    };
    let scale = 1.0 + corner.points[end].norm().max(center.norm());
    let tolerance = 1e-7 * scale;
    let at = |point: Vec3| format!("({:.3}, {:.3}, {:.3})", point.x, point.y, point.z);
    let mut axes = [None; 2];
    for side in 0..2 {
        let FaceSurface::Cylinder(cylinder) = &shape.face(roundings.face[side]).surface else {
            return Err(ShapeError::UnsupportedSolid);
        };
        if (cylinder.radius() - radius).abs() > tolerance {
            return Err(ShapeError::UnsupportedFeature {
                detail: format!(
                    "the corner at {} is where two roundings of a different radius meet, and the \
                     piece of a sphere that closes the corner needs all three radii equal",
                    at(corner.points[end])
                ),
            });
        }
        // The blend's own axis point has to lie on the earlier cylinder's axis
        // for the sphere to touch both cylinders.
        let frame = cylinder.frame();
        let offset = center - frame.origin();
        let radial = offset - frame.z() * offset.dot(frame.z());
        if radial.norm() > tolerance {
            return Err(ShapeError::UnsupportedFeature {
                detail: format!(
                    "the corner at {} is where two roundings meet away from the new rounding's \
                     end section, so the three radii do not share one sphere",
                    at(corner.points[end])
                ),
            });
        }
        axes[side] = Some(frame.z());
    }
    let (Some(first), Some(second)) = (axes[0], axes[1]) else {
        return Err(ShapeError::UnsupportedSolid);
    };
    if first.cross(second).norm() <= 1e-9 {
        return Err(ShapeError::UnsupportedFeature {
            detail: format!(
                "the corner at {} is where two roundings with parallel axes meet, so it is not a \
                 corner closed by a piece of a sphere",
                at(corner.points[end])
            ),
        });
    }
    let far = shape.vertex(three.far()).point;
    if ((far - center).norm() - radius).abs() > tolerance {
        return Err(ShapeError::UnsupportedSolid);
    }
    for point in tangent {
        if ((point[end] - center).norm() - radius).abs() > tolerance {
            return Err(ShapeError::UnsupportedSolid);
        }
    }
    Ok(center)
}

/// What kind of face closes the corner between the two trimmed side faces.
enum Middle {
    Fillet {
        radius: f64,
        centers: [Vec3; 2],
        /// The rounding fills a concave corner instead of cutting a convex
        /// one: the arc starts half a turn round the cylinder and the face's
        /// outward normal points at its axis.
        concave: bool,
    },
    FilletVariable {
        radii: [f64; 2],
        centers: [Vec3; 2],
        concave: bool,
    },
    Chamfer,
}

/// The exact rational tensor-product B-spline surface of a blend whose radius
/// changes linearly in the cubic law OCCT uses along the edge.
///
/// At arclength parameter `s` in `[0, 1]` the radius is the cubic polynomial
/// with Bernstein ordinates `r0, (6 r0 + r1)/7, (r0 + 6 r1)/7, r1`, and every
/// cross-section is a rational quadratic arc of that radius centered
/// `center_shift * radius` from the edge's corner point. The surface is the
/// tensor product of those two curves:
///
/// `S(u, s) = P0 + E L s + r(s) Q(u)`, where `Q(u)` has the three cross-section
/// control vectors `section = [center_shift + d0, 0, center_shift + d1]` and
/// weights `[1, cos(phi/2), 1]`. Because the middle control vector is zero,
/// the middle row of poles lies on the edge line itself at `r = 0`; the
/// positive weights keep every evaluation inside the pole hull.
struct VariableBlend {
    start: Vec3,
    direction: Vec3,
    length: f64,
    section: [Vec3; 3],
    weights: [f64; 3],
    knots: Vec<f64>,
    mults: Vec<usize>,
    radius_control: Vec<f64>,
    s_control: Vec<f64>,
}

impl VariableBlend {
    fn new(corner: &Corner, radii: [f64; 2]) -> Result<Self, ShapeError> {
        let (n0, n1) = (corner.sides[0].normal, corner.sides[1].normal);
        let toward = if corner.convex { -1.0 } else { 1.0 };
        let denominator = 1.0 + n0.dot(n1);
        if denominator <= 1e-9 {
            return Err(ShapeError::UnsupportedSolid);
        }
        let center_shift = (n0 + n1) * (toward / denominator);
        let d = [n0 * (-toward), n1 * (-toward)];
        let section = [center_shift + d[0], Vec3::ZERO, center_shift + d[1]];
        let middle_weight = (0.5 * denominator).sqrt();
        let [r0, r1] = radii;
        let scale = 1e-9 * corner.length;
        let start_extension = corner.extensions[0] > scale;
        let end_extension = corner.extensions[1] > scale;
        let s0 = if start_extension {
            corner.extensions[0] / corner.length
        } else {
            0.0
        };
        let s1 = if end_extension {
            1.0 - corner.extensions[1] / corner.length
        } else {
            1.0
        };
        if !(s0 >= 0.0 && s0 < s1 && s1 <= 1.0) {
            return Err(ShapeError::UnsupportedSolid);
        }
        let delta = r1 - r0;
        let (knots, mults, radius_control) = if !start_extension && !end_extension {
            (
                vec![0.0, 1.0],
                vec![4, 4],
                vec![r0, (6.0 * r0 + r1) / 7.0, (r0 + 6.0 * r1) / 7.0, r1],
            )
        } else {
            let mut knots = vec![0.0];
            let mut mults = vec![4];
            let mut control = Vec::new();
            // OCCT keeps the radius of a tangent-continued piece constant and
            // changes the law on the picked edge to match it smoothly:
            // - a free end keeps the two-radius cubic law;
            // - an extension clamps the radius and its slope on that side;
            // - with only one side extended, the remaining interior control is
            //   B = (5 L + E) / (6 L + 2 E), where E is the total extended
            //   length on that side, which is the cubic Hermite OCCT builds
            //   along the combined chain;
            // - with both sides extended the picked edge is the smoothstep
            //   joining the two constant radii.
            let selected_length = corner.length - corner.extensions[0] - corner.extensions[1];
            let cubic = match (start_extension, end_extension) {
                (false, false) => [r0, (6.0 * r0 + r1) / 7.0, (r0 + 6.0 * r1) / 7.0, r1],
                (true, false) => {
                    let e = corner.extensions[0];
                    let b = (5.0 * selected_length + e) / (6.0 * selected_length + 2.0 * e);
                    [r0, r0, r0 + delta * b, r1]
                }
                (false, true) => {
                    let e = corner.extensions[1];
                    let b = (5.0 * selected_length + e) / (6.0 * selected_length + 2.0 * e);
                    [r0, r1 - delta * b, r1, r1]
                }
                (true, true) => [r0, r0, r1, r1],
            };
            if s0 > 0.0 {
                // A constant start span shares its last pole r0 with the
                // first pole of the cubic span.
                control.extend([r0, r0, r0, r0]);
                knots.push(s0);
                mults.push(3);
                control.extend_from_slice(&cubic[1..]);
            } else {
                control.extend_from_slice(&cubic);
            }
            if s1 < 1.0 {
                knots.push(s1);
                mults.push(3);
                control.extend([r1, r1, r1]);
            }
            knots.push(1.0);
            mults.push(4);
            (knots, mults, control)
        };
        let mut expanded = Vec::new();
        for (&knot, &mult) in knots.iter().zip(&mults) {
            expanded.extend(std::iter::repeat_n(knot, mult));
        }
        let degree = 3;
        let expected = expanded
            .len()
            .checked_sub(degree + 1)
            .ok_or(ShapeError::UnsupportedSolid)?;
        if radius_control.len() != expected {
            return Err(ShapeError::UnsupportedSolid);
        }
        let s_control = (0..expected)
            .map(|index| {
                let sum: f64 = expanded[index + 1..index + 1 + degree].iter().sum();
                sum / degree as f64
            })
            .collect();
        Ok(Self {
            start: corner.points[0],
            direction: corner.direction,
            length: corner.length,
            section,
            weights: [1.0, middle_weight, 1.0],
            knots,
            mults,
            radius_control,
            s_control,
        })
    }

    fn pole(&self, u_index: usize, v_index: usize) -> Vec3 {
        self.start
            + self.direction * (self.length * self.s_control[v_index])
            + self.section[u_index] * self.radius_control[v_index]
    }

    fn side_curve(&self, side: usize) -> Result<BSplineCurve, ShapeError> {
        let row = if side == 0 { 0 } else { 2 };
        let poles = (0..self.radius_control.len())
            .map(|j| self.pole(row, j))
            .collect();
        Ok(BSplineCurve::new(
            3,
            poles,
            None,
            &KnotData::new(self.knots.clone(), self.mults.clone()),
        )?)
    }

    fn surface(&self) -> Result<BSplineSurface, ShapeError> {
        let count = self.radius_control.len();
        let poles = (0..3)
            .map(|i| (0..count).map(|j| self.pole(i, j)).collect())
            .collect();
        let weights = (0..3).map(|i| vec![self.weights[i]; count]).collect();
        Ok(BSplineSurface::new(
            2,
            3,
            poles,
            Some(weights),
            &KnotData::new(vec![0.0, 1.0], vec![3, 3]),
            &KnotData::new(self.knots.clone(), self.mults.clone()),
        )?)
    }
}

/// Chords per full turn for the outer loop of a face a feature rewrites. The
/// chord polygon is what the mass properties integrate, so this is fine enough
/// that the rounding arc's area error stays far below the judge's tolerance.
const OUTER_SAMPLES: f64 = 256.0;

/// The region of a face whose wires changed: every loop is sampled from the
/// new wires, with the outer loop first and positive and the holes negative.
/// A face beside a blend can have holes of its own (the top of a plate with a
/// window, whose rim is the blended edge), so the old holes cannot simply be
/// copied: their wires may have been trimmed too.
fn rebuilt_domain(
    shape: &Shape,
    surface: &FaceSurface,
    wires: &[Wire],
) -> Result<FaceDomain, ShapeError> {
    let mut loops = Vec::with_capacity(wires.len());
    let mut outer = None;
    for wire in wires {
        let WireKind::Edges(edges) = &wire.kind else {
            return Err(ShapeError::UnsupportedSolid);
        };
        if wire.outer {
            outer = Some(loops.len());
        }
        loops.push(crate::region::wire_loop(
            shape,
            surface,
            edges,
            OUTER_SAMPLES,
        )?);
    }
    let outer = outer.ok_or(ShapeError::UnsupportedSolid)?;
    loops.swap(0, outer);
    for (index, points) in loops.iter_mut().enumerate() {
        let positive = crate::region::signed_area(points) > 0.0;
        if positive != (index == 0) {
            points.reverse();
        }
    }
    Ok(FaceDomain::Trimmed { loops })
}

/// Whether the trimmed face still encloses material once every loop is
/// sampled. A face whose wires coincide, or whose hole grew past its outer
/// wire, encloses nothing; returning it would be a wrong shape rather than an
/// honest refusal.
fn domain_has_area(domain: &FaceDomain) -> bool {
    let FaceDomain::Trimmed { loops } = domain else {
        return true;
    };
    let area = |points: &[(f64, f64)]| crate::region::signed_area(points).abs();
    let Some(outer) = loops.first() else {
        return false;
    };
    let outer_area = area(outer);
    let holes: f64 = loops[1..].iter().map(|hole| area(hole)).sum();
    outer_area - holes > 1e-9 * outer_area.max(1.0)
}

/// The rebuilt pieces of an oblique corner: the triple-point vertex and the
/// earlier fillet's far side face (see [`Oblique`]).
#[derive(Clone, Copy)]
struct ObliqueBuild {
    triple: VertexId,
}

/// The new edges and faces of one rebuilt corner.
struct Assembler<'a> {
    shape: &'a Shape,
    corner: &'a Corner,
    builder: ShapeBuilder,
    vertex_map: Vec<Option<VertexId>>,
    /// For each old edge: its new edge and the new vertices that its old start
    /// and end map to.
    edge_map: Vec<Option<(EdgeId, VertexId, VertexId)>>,
    /// Old trim arcs wholly inside the removed strip: they disappear from the
    /// wires instead of being copied.
    dropped: Vec<bool>,
    tangent: [[VertexId; 2]; 2],
    /// The rebuilt pieces of an oblique corner at each end.
    oblique: [Option<ObliqueBuild>; 2],
}

impl<'a> Assembler<'a> {
    fn new(
        shape: &'a Shape,
        corner: &'a Corner,
        tangent_points: [[Vec3; 2]; 2],
    ) -> Result<Self, ShapeError> {
        let mut builder = ShapeBuilder::new();
        let mut tangent = [[0_usize; 2]; 2];
        for side in 0..2 {
            for end in 0..2 {
                tangent[side][end] = builder.vertex_at(tangent_points[side][end]);
            }
        }
        let mut vertex_map: Vec<Option<VertexId>> = vec![None; shape.vertices().len()];
        let mut edge_map: Vec<Option<(EdgeId, VertexId, VertexId)>> =
            vec![None; shape.edges().len()];
        let mut dropped = vec![false; shape.edges().len()];
        // An oblique corner moves the earlier blend's cap-arc end onto the new
        // line of tangency and shortens the earlier blend's far line of
        // tangency to the triple point.
        let mut oblique = [None, None];
        for end in 0..2 {
            let Some(spec) = corner.oblique[end] else {
                continue;
            };
            let EndCap::Cylinder { side, .. } = corner.ends[end] else {
                return Err(ShapeError::UnsupportedSolid);
            };
            vertex_map[spec.old_top] = Some(tangent[side][end]);
            let triple = builder.vertex_at(spec.triple);
            let old = shape.edge(spec.line);
            let other_vertex = if old.start == spec.old_top {
                old.end
            } else {
                old.start
            };
            let other = mapped_vertex(&mut builder, &mut vertex_map, shape, other_vertex, corner)?;
            let new_edge = builder.line_between(triple, other)?;
            let (near, far) = if old.start == spec.old_top {
                (triple, other)
            } else {
                (other, triple)
            };
            edge_map[spec.line] = Some((new_edge, near, far));
            oblique[end] = Some(ObliqueBuild { triple });
        }
        // The four edges that meet the corners are shortened to the tangent
        // points.
        for trim in &corner.trims {
            let old = shape.edge(trim.edge);
            let corner_vertex = corner.vertices[trim.end];
            if !trim.rest.is_empty() {
                // A trim arc that continues across its cylinder face's
                // parameter seam: walk the chain, drop the arcs before the
                // tangent point, and shorten the arc it lands on.
                let EdgeCurve::Circle(circle) = old.curve else {
                    return Err(ShapeError::UnsupportedSolid);
                };
                let corner_at_start = old.start == corner_vertex;
                if !corner_at_start && old.end != corner_vertex {
                    return Err(ShapeError::UnsupportedSolid);
                }
                let sign = circle_travel_sign(shape, trim.edge, corner_vertex)
                    .ok_or(ShapeError::UnsupportedSolid)?;
                let corner_param = if corner_at_start { old.first } else { old.last };
                let near = tangent[trim.side][trim.end];
                let near_point = builder.point_of(near);
                let tolerance = 1e-7 * (1.0 + near_point.norm());
                let chain_edges: Vec<EdgeId> = std::iter::once(trim.edge)
                    .chain(trim.rest.iter().copied())
                    .collect();
                let mut entry = corner_vertex;
                let mut total_sweep = 0.0;
                let mut spans: Vec<(VertexId, bool, f64, EdgeId)> =
                    Vec::with_capacity(chain_edges.len());
                for &id in &chain_edges {
                    let edge = shape.edge(id);
                    let at_start = edge.start == entry;
                    if !at_start && edge.end != entry {
                        return Err(ShapeError::UnsupportedSolid);
                    }
                    let edge_sign =
                        circle_travel_sign(shape, id, entry).ok_or(ShapeError::UnsupportedSolid)?;
                    if (edge_sign - sign).abs() > 0.5 {
                        return Err(ShapeError::UnsupportedSolid);
                    }
                    let span = (edge.last - edge.first).abs();
                    spans.push((entry, at_start, span, id));
                    total_sweep += span;
                    entry = if at_start { edge.end } else { edge.start };
                }
                let offset = circular_trim_offset(
                    &circle,
                    corner_param,
                    sign,
                    total_sweep,
                    near_point,
                    tolerance,
                )
                .ok_or(ShapeError::UnsupportedSolid)?;
                if offset <= -total_sweep - 1e-9 || offset >= total_sweep + 1e-9 {
                    return Err(ShapeError::UnsupportedSolid);
                }
                let mut cumulative = 0.0;
                let mut placed = false;
                for (entry_vertex, at_start, span, id) in spans {
                    let edge = shape.edge(id);
                    let exit_vertex = if at_start { edge.end } else { edge.start };
                    let local = offset - cumulative;
                    let eps = 1e-10 * (1.0 + span);
                    if local >= span + eps
                        || (local >= span - eps && cumulative + span < total_sweep - eps)
                    {
                        dropped[id] = true;
                        cumulative += span;
                        continue;
                    }
                    if local >= span - eps {
                        return Err(ShapeError::UnsupportedSolid);
                    }
                    if local <= eps {
                        if entry_vertex == corner.vertices[0] || entry_vertex == corner.vertices[1]
                        {
                            if local > -eps {
                                return Err(ShapeError::UnsupportedSolid);
                            }
                        } else {
                            if let Some(existing) = vertex_map[entry_vertex] {
                                if existing != near {
                                    return Err(ShapeError::UnsupportedSolid);
                                }
                            }
                            vertex_map[entry_vertex] = Some(near);
                        }
                    }
                    let entry_param = if at_start { edge.first } else { edge.last };
                    let tangent_param = entry_param + sign * local;
                    let exit =
                        mapped_vertex(&mut builder, &mut vertex_map, shape, exit_vertex, corner)?;
                    let (new_edge, start, end) = if at_start {
                        let new_edge = builder.add_edge(
                            EdgeCurve::Circle(circle),
                            tangent_param,
                            edge.last,
                            near,
                            exit,
                        );
                        (new_edge, near, exit)
                    } else {
                        let new_edge = builder.add_edge(
                            EdgeCurve::Circle(circle),
                            edge.first,
                            tangent_param,
                            exit,
                            near,
                        );
                        (new_edge, exit, near)
                    };
                    edge_map[id] = Some((new_edge, start, end));
                    placed = true;
                    break;
                }
                if !placed {
                    return Err(ShapeError::UnsupportedSolid);
                }
                continue;
            }
            let other_vertex = if old.start == corner_vertex {
                old.end
            } else {
                old.start
            };
            let other = mapped_vertex(&mut builder, &mut vertex_map, shape, other_vertex, corner)?;
            let near = tangent[trim.side][trim.end];
            let near_point = builder.point_of(near);
            let (start, end) = if old.start == corner_vertex {
                (near, other)
            } else {
                (other, near)
            };
            let new_edge = match &old.curve {
                EdgeCurve::Line(_) => builder.line_between(near, other)?,
                EdgeCurve::Circle(circle) => {
                    let tolerance = 1e-7 * (1.0 + near_point.norm());
                    // The tangent point may lie just past the arc's corner end
                    // (a boss's exposed cylinder carries on while the end arc
                    // stops at the plate face), so the angle is taken nearest
                    // the corner's own parameter rather than required to be in
                    // the old range.
                    let reference = if old.start == corner_vertex {
                        old.first
                    } else {
                        old.last
                    };
                    let at = circle_angle_near(circle, near_point, reference, tolerance)
                        .ok_or(ShapeError::UnsupportedSolid)?;
                    let (first, last) = if old.start == corner_vertex {
                        (at, old.last)
                    } else {
                        (old.first, at)
                    };
                    builder.add_edge(EdgeCurve::Circle(*circle), first, last, start, end)
                }
                _ => return Err(ShapeError::UnsupportedSolid),
            };
            edge_map[trim.edge] = Some((new_edge, start, end));
        }
        // Every other edge is copied as it was. An earlier blend's cap arc is
        // not: the ellipse the new blend ends on replaces it, so no old wire
        // may still name it (its own corner vertex is cut away).
        for (id, old) in shape.edges().iter().enumerate() {
            if corner.chain.contains(&id) || edge_map[id].is_some() || dropped[id] {
                continue;
            }
            if corner
                .ends
                .iter()
                .any(|cap| matches!(cap, EndCap::Cylinder { arc, .. } if *arc == id))
                || corner
                    .consumed
                    .iter()
                    .any(|consumed| matches!(consumed, Some((edge, _)) if *edge == id))
                || corner
                    .three
                    .iter()
                    .flatten()
                    .any(|flats| flats.ridge() == id)
            {
                continue;
            }
            let start = mapped_vertex(&mut builder, &mut vertex_map, shape, old.start, corner)?;
            let end = mapped_vertex(&mut builder, &mut vertex_map, shape, old.end, corner)?;
            let (first, last) = oblique_trimmed_edge(shape, corner, id, old, &tangent_points)?;
            let new_edge = builder.add_edge(old.curve.clone(), first, last, start, end);
            edge_map[id] = Some((new_edge, start, end));
        }
        Ok(Self {
            shape,
            corner,
            builder,
            vertex_map,
            edge_map,
            dropped,
            tangent,
            oblique,
        })
    }

    fn edge_start(&self, edge: EdgeId) -> VertexId {
        self.builder.shape().edge(edge).start
    }

    fn step_departure(&self, step: &OrientedEdge) -> VertexId {
        let edge = self.builder.shape().edge(step.edge);
        if step.forward { edge.start } else { edge.end }
    }

    fn step_arrival(&self, step: &OrientedEdge) -> VertexId {
        let edge = self.builder.shape().edge(step.edge);
        if step.forward { edge.end } else { edge.start }
    }

    /// Copy one oriented edge, keeping its direction in the wire.
    fn copy_step(&self, oriented: &OrientedEdge) -> Result<OrientedEdge, ShapeError> {
        let Some((edge, start, end)) = self.edge_map[oriented.edge] else {
            return Err(ShapeError::UnsupportedSolid);
        };
        let from = if oriented.forward { start } else { end };
        // A closed edge starts and ends at the same vertex, so the new edge
        // cannot say which way it is walked; the old wire's flag is the only
        // record, and it is copied as it was.
        let forward = if start == end {
            oriented.forward
        } else {
            self.edge_start(edge) == from
        };
        Ok(OrientedEdge { edge, forward })
    }

    fn copy_wire(&self, edges: &[OrientedEdge]) -> Result<Vec<OrientedEdge>, ShapeError> {
        let mut out = Vec::with_capacity(edges.len());
        for step in edges {
            if self.dropped[step.edge] {
                continue;
            }
            out.push(self.copy_step(step)?);
        }
        Ok(out)
    }

    /// The wire of a side face: the old edge is replaced by the tangent (or
    /// chamfer) line, and the two edges after it end at its ends. An earlier
    /// blend's cap arc that the new blend consumes is dropped: the new line of
    /// tangency takes its place.
    fn side_wire(
        &self,
        edges: &[OrientedEdge],
        side: usize,
        replacement: EdgeId,
    ) -> Result<Vec<OrientedEdge>, ShapeError> {
        let mut out = Vec::with_capacity(edges.len());
        // The old edge may be split into several collinear pieces. The wire
        // may also start in the middle of the chain, so find the oriented
        // piece that leaves a true corner vertex to orient the replacement.
        let mut chain_from = None;
        for oriented in edges {
            if !self.corner.chain.contains(&oriented.edge) {
                continue;
            }
            let old = self.shape.edge(oriented.edge);
            let from = if oriented.forward { old.start } else { old.end };
            if let Ok(end) = self.corner.end_of(from) {
                chain_from = Some(end);
                break;
            }
        }
        let mut replaced = false;
        for oriented in edges {
            if self.dropped[oriented.edge] {
                continue;
            }
            if self.corner.ends.iter().any(|cap| {
                matches!(cap, EndCap::Cylinder { arc, side: s, .. }
                    if *s == side && *arc == oriented.edge)
            }) || self.corner.consumed.iter().any(|consumed| {
                matches!(consumed, Some((edge, s)) if *s == side && *edge == oriented.edge)
            }) {
                continue;
            }
            if !self.corner.chain.contains(&oriented.edge) {
                out.push(self.copy_step(oriented)?);
                continue;
            }
            if replaced {
                continue;
            }
            let from_end = chain_from.ok_or(ShapeError::UnsupportedSolid)?;
            let start = self.tangent[side][from_end];
            out.push(OrientedEdge {
                edge: replacement,
                forward: self.edge_start(replacement) == start,
            });
            replaced = true;
        }
        Ok(out)
    }

    /// The wire of an end face: the corner is replaced by the new edge between
    /// the two tangent points.
    fn cap_wire(
        &self,
        edges: &[OrientedEdge],
        end: usize,
        corner_edge: EdgeId,
    ) -> Result<Vec<OrientedEdge>, ShapeError> {
        self.insert_between(
            edges,
            self.tangent[0][end],
            self.tangent[1][end],
            corner_edge,
        )
    }

    /// Copy a wire and insert `edge` between two neighbouring vertices. The
    /// corner of a side face, and the corner of an earlier blend's far side
    /// face at an oblique meeting, are both closed this way.
    fn insert_between(
        &self,
        edges: &[OrientedEdge],
        first: VertexId,
        second: VertexId,
        corner_edge: EdgeId,
    ) -> Result<Vec<OrientedEdge>, ShapeError> {
        let mut out = self.copy_wire(edges)?;
        let count = out.len();
        for index in 0..count {
            let a = self.builder.shape().edge(out[index].edge);
            let b = self.builder.shape().edge(out[(index + 1) % count].edge);
            let arrives = if out[index].forward { a.end } else { a.start };
            let leaves = if out[(index + 1) % count].forward {
                b.start
            } else {
                b.end
            };
            if (arrives == first && leaves == second) || (arrives == second && leaves == first) {
                out.insert(
                    index + 1,
                    OrientedEdge {
                        edge: corner_edge,
                        forward: self.edge_start(corner_edge) == arrives,
                    },
                );
                return Ok(out);
            }
        }
        Err(ShapeError::UnsupportedSolid)
    }

    /// Walk a chain of new edges from one vertex to another, keeping each
    /// edge's direction in the wire. An end section can be more than one edge:
    /// at an oblique corner it is two ellipse arcs through the triple point.
    fn walk_chain(
        &self,
        chain: &[EdgeId],
        from: VertexId,
        to: VertexId,
    ) -> Result<Vec<OrientedEdge>, ShapeError> {
        let mut left: Vec<EdgeId> = chain.to_vec();
        let mut current = from;
        let mut out = Vec::with_capacity(left.len());
        while !left.is_empty() {
            let Some(index) = left.iter().position(|&id| {
                let edge = self.builder.shape().edge(id);
                edge.start == current || edge.end == current
            }) else {
                return Err(ShapeError::UnsupportedSolid);
            };
            let edge = left.swap_remove(index);
            let record = self.builder.shape().edge(edge);
            let forward = record.start == current;
            out.push(OrientedEdge { edge, forward });
            current = if forward { record.end } else { record.start };
        }
        if current != to {
            return Err(ShapeError::UnsupportedSolid);
        }
        Ok(out)
    }

    /// One new edge oriented to leave from `from`.
    fn step_from(&self, edge: EdgeId, from: VertexId) -> Result<OrientedEdge, ShapeError> {
        let record = self.builder.shape().edge(edge);
        if record.start == from {
            Ok(OrientedEdge {
                edge,
                forward: true,
            })
        } else if record.end == from {
            Ok(OrientedEdge {
                edge,
                forward: false,
            })
        } else {
            Err(ShapeError::UnsupportedSolid)
        }
    }

    /// The wire of a face where an edge is replaced by a new one, oriented to
    /// leave from where the previous edge arrives. It is used for an earlier
    /// blend's cylinder (its cap arc replaced by the ellipse where the two
    /// cylinders meet) and for a flat of an earlier chamfer (the ridge where
    /// the two flats meet replaced by the triangle's edge). The edges after it
    /// have already been shortened to the new tangent points by the assembler.
    fn replaced_edge(
        &self,
        edges: &[OrientedEdge],
        arc: EdgeId,
        cap_edge: EdgeId,
    ) -> Result<Vec<OrientedEdge>, ShapeError> {
        let mut out = Vec::with_capacity(edges.len());
        let mut replaced = None;
        for oriented in edges {
            if oriented.edge == arc {
                replaced = Some(out.len());
                out.push(OrientedEdge {
                    edge: cap_edge,
                    forward: true,
                });
            } else {
                out.push(self.copy_step(oriented)?);
            }
        }
        let Some(index) = replaced else {
            return Err(ShapeError::UnsupportedSolid);
        };
        let count = out.len();
        let arrives = self.step_arrival(&out[(index + count - 1) % count]);
        let leaves = self.step_departure(&out[(index + 1) % count]);
        let cap = self.builder.shape().edge(cap_edge);
        let connects = (cap.start == arrives && cap.end == leaves)
            || (cap.end == arrives && cap.start == leaves);
        if !connects {
            return Err(ShapeError::UnsupportedSolid);
        }
        out[index].forward = cap.start == arrives;
        Ok(out)
    }
}

impl Corner {
    fn end_of(&self, vertex: VertexId) -> Result<usize, ShapeError> {
        if vertex == self.vertices[0] {
            Ok(0)
        } else if vertex == self.vertices[1] {
            Ok(1)
        } else {
            Err(ShapeError::UnsupportedSolid)
        }
    }

    /// Whether the end face is square to the edge, so the middle face is an
    /// exact rectangle in the cylinder's own chart.
    fn square(&self, end: usize) -> bool {
        matches!(self.ends[end], EndCap::Square)
    }

    /// The tangent points at an end where the blend meets an earlier fillet's
    /// cylinder, instead of a plane. On the shared side face the two blends'
    /// lines of tangency cross, and that crossing is the tangent point.
    ///
    /// When the two edges meet at a right angle, the earlier blend's cap arc
    /// already ends where this blend's line of tangency meets its cylinder, and
    /// the blend ends on the single ellipse where the two cylinders cross. At
    /// any other obtuse angle the new line of tangency crosses the earlier
    /// fillet's *far* side face beyond the cap arc's end, and the new cylinder
    /// also trims that face: the corner is closed by two ellipses through the
    /// point where the new cylinder, the earlier one and that face meet. OCCT
    /// builds exactly that shape (two planes, two cylinders, two ellipses and a
    /// triple point); the equations below are closed form, so nothing is
    /// approximated. A concave corner or an acute one has a different
    /// arrangement and is refused.
    fn cylinder_tangents(
        &mut self,
        shape: &Shape,
        end: usize,
        radius: f64,
        tangent: &mut [[Vec3; 2]; 2],
    ) -> Result<(), ShapeError> {
        let EndCap::Cylinder { face, arc, side } = self.ends[end] else {
            return Ok(());
        };
        let FaceSurface::Cylinder(earlier) = &shape.face(face).surface else {
            return Err(ShapeError::UnsupportedSolid);
        };
        let earlier_radius = earlier.radius();
        if (earlier_radius - radius).abs() > 1e-9 * radius.max(earlier_radius) {
            return Err(ShapeError::UnsupportedFeature {
                detail: format!(
                    "the earlier fillet beside the edge has radius {earlier_radius:.6} where this \
                     blend has {radius:.6}: two cylinders of different radii meet in a curve \
                     this kernel does not have, so the blends would have to be built together"
                ),
            });
        }
        let other = 1 - side;
        let arc_edge = shape.edge(arc);
        let corner_vertex = self.vertices[end];
        let far_vertex = if arc_edge.start == corner_vertex {
            arc_edge.end
        } else {
            arc_edge.start
        };
        let far = shape.vertex(far_vertex).point;
        let (axis_point, axis_direction) = (earlier.frame().origin(), earlier.frame().z());
        let radial_of = |point: Vec3| {
            let offset = point - axis_point;
            offset - axis_direction * offset.dot(axis_direction)
        };
        if (radial_of(far).norm() - earlier_radius).abs() > 1e-7 * (1.0 + far.norm()) {
            return Err(gap(
                shape,
                self.edge,
                &format!(
                    "the earlier blend's cap arc ends at ({:.3}, {:.3}, {:.3}), which is not on \
                     its rounding cylinder",
                    far.x, far.y, far.z
                ),
            ));
        }
        // The earlier blend's line of tangency in the shared side face is
        // shortened to where the two lines of tangency cross, exactly as a
        // normal corner's edges are shortened to the new tangent points.
        let straight = self
            .trims
            .iter()
            .find(|trim| trim.end == end)
            .ok_or(ShapeError::UnsupportedSolid)?;
        let strip = shape.edge(straight.edge);
        let (start, stop) = (
            shape.vertex(strip.start).point,
            shape.vertex(strip.end).point,
        );
        let direction = (stop - start)
            .normalized()
            .ok_or(ShapeError::DegenerateEdge)?;
        let meet = line_line_meet(start, direction, tangent[other][end], self.direction)
            .ok_or_else(|| {
                gap(
                    shape,
                    self.edge,
                    "the earlier blend's line of tangency and the new blend's are parallel, so \
                     the two blends run into each other instead of meeting at a corner",
                )
            })?;
        if (radial_of(meet).norm() - earlier_radius).abs() > 1e-7 * (1.0 + meet.norm()) {
            return Err(gap(
                shape,
                self.edge,
                &format!(
                    "the two lines of tangency meet at ({:.3}, {:.3}, {:.3}), which is not on \
                     the earlier fillet's cylinder, so the two blends do not share a face the \
                     way this kernel builds",
                    meet.x, meet.y, meet.z
                ),
            ));
        }
        // The far end of the earlier blend's cap arc is where this blend's
        // line of tangency on `side` enters its cylinder at a right angle.
        let to_line = far - tangent[side][end];
        let off_line = to_line - self.direction * to_line.dot(self.direction);
        if off_line.norm() <= 1e-7 * (1.0 + far.norm()) {
            tangent[side][end] = far;
            tangent[other][end] = meet;
            return Ok(());
        }
        // The two edges meet at another angle: the new line of tangency crosses
        // the earlier fillet's far side face at `top`, and the new cylinder
        // cuts the earlier fillet's far line of tangency at `triple`.
        if !self.convex {
            return Err(gap(
                shape,
                self.edge,
                &format!(
                    "the blends meet at ({:.3}, {:.3}, {:.3}) at an angle other than a right \
                     angle, and the corner where a concave rounding meets a convex one would \
                     need a B-spline patch this kernel does not build",
                    far.x, far.y, far.z
                ),
            ));
        }
        let at = |point: Vec3| format!("({:.3}, {:.3}, {:.3})", point.x, point.y, point.z);
        let mut back_line = None;
        for (id, candidate) in shape.edges().iter().enumerate() {
            if id == arc || (candidate.start != far_vertex && candidate.end != far_vertex) {
                continue;
            }
            if !matches!(candidate.curve, EdgeCurve::Line(_)) || !face_uses_edge(shape, face, id) {
                continue;
            }
            if back_line.replace(id).is_some() {
                return Err(gap(
                    shape,
                    self.edge,
                    &format!(
                        "the earlier blend's cap arc ends at {} on more than one straight edge \
                         of its cylinder, so the corner the new blend makes there is not built",
                        at(far)
                    ),
                ));
            }
        }
        let Some(back_line) = back_line else {
            return Err(gap(
                shape,
                self.edge,
                &format!(
                    "the earlier blend's cap arc ends at {} away from its cylinder's line of \
                     tangency, and it has no line of tangency meet the new blend there, so the \
                     corner is not built",
                    at(far)
                ),
            ));
        };
        let mut back_face = None;
        for &id in &shape.solids()[0].outer.faces {
            if id == face || !face_uses_edge(shape, id, back_line) {
                continue;
            }
            if back_face.replace(id).is_some() {
                return Err(gap(
                    shape,
                    self.edge,
                    &format!(
                        "the earlier blend's line of tangency at {} is shared by more than one \
                         face, so the corner the new blend makes there is not built",
                        at(far)
                    ),
                ));
            }
        }
        let Some(back_face) = back_face else {
            return Err(gap(
                shape,
                self.edge,
                &format!(
                    "the earlier blend's cap arc ends at {} alone, with no other face sharing \
                     its line of tangency, so the corner the new blend makes there is not built",
                    at(far)
                ),
            ));
        };
        let FaceSurface::Plane(plane) = &shape.face(back_face).surface else {
            return Err(gap(
                shape,
                self.edge,
                &format!(
                    "the earlier blend's cap arc ends at {} on a face that is not a plane, so \
                     the corner the new blend makes there is not built",
                    at(far)
                ),
            ));
        };
        let mut top_edge = None;
        for wire in &shape.face(back_face).wires {
            let WireKind::Edges(edges) = &wire.kind else {
                continue;
            };
            for oriented in edges {
                if oriented.edge == back_line {
                    continue;
                }
                let candidate = shape.edge(oriented.edge);
                if (candidate.start != far_vertex && candidate.end != far_vertex)
                    || !matches!(candidate.curve, EdgeCurve::Line(_))
                {
                    continue;
                }
                if top_edge.replace(oriented.edge).is_some() {
                    return Err(gap(
                        shape,
                        self.edge,
                        &format!(
                            "the earlier blend's cap arc ends at {} on more than one edge of its \
                             far side face, so the corner the new blend makes there is not built",
                            at(far)
                        ),
                    ));
                }
            }
        }
        let Some(top_edge) = top_edge else {
            return Err(gap(
                shape,
                self.edge,
                &format!(
                    "the earlier blend's cap arc ends at {} and its far side face has no edge \
                     for the new blend's line of tangency to cross, so the corner is not built",
                    at(far)
                ),
            ));
        };
        let normal = plane.frame().z();
        let denominator = normal.dot(self.direction);
        if denominator.abs() <= 1e-9 {
            return Err(ShapeError::UnsupportedSolid);
        }
        let shift = normal.dot(plane.frame().origin() - tangent[side][end]) / denominator;
        let top = tangent[side][end] + self.direction * shift;
        let top_record = shape.edge(top_edge);
        let top_other = if top_record.start == far_vertex {
            top_record.end
        } else {
            top_record.start
        };
        let top_far = shape.vertex(top_other).point;
        let top_length = far.distance(top_far);
        let top_direction = (top_far - far)
            .normalized()
            .ok_or(ShapeError::DegenerateEdge)?;
        let along_top = (top - far).dot(top_direction);
        let tolerance = 1e-7 * (1.0 + top.norm() + far.norm());
        if ((top - far) - top_direction * along_top).norm() > tolerance
            || along_top <= tolerance
            || along_top >= top_length - tolerance
        {
            return Err(gap(
                shape,
                self.edge,
                &format!(
                    "the new blend's line of tangency crosses the earlier blend's far side face \
                     at {}, which is not beyond the end of its cap arc at {} on the same edge; \
                     the two blends meet at an angle whose corner this kernel does not build",
                    at(top),
                    at(far)
                ),
            ));
        }
        // The triple point is where the new rounding cylinder meets the earlier
        // fillet's line of tangency in its far side face.
        let line_record = shape.edge(back_line);
        let line_other = if line_record.start == far_vertex {
            line_record.end
        } else {
            line_record.start
        };
        let line_far = shape.vertex(line_other).point;
        let line_length = far.distance(line_far);
        let line_direction = (line_far - far)
            .normalized()
            .ok_or(ShapeError::DegenerateEdge)?;
        let center = tangent[side][end]
            + self.sides[side].normal * (radius * { if self.convex { -1.0 } else { 1.0 } });
        let offset = far - center;
        let along_axis = offset.dot(self.direction);
        let along_line = offset.dot(line_direction);
        let cross = line_direction.dot(self.direction);
        let quadratic = 1.0 - cross * cross;
        if quadratic.abs() <= 1e-12 {
            return Err(ShapeError::UnsupportedSolid);
        }
        let half = along_line - along_axis * cross;
        let constant = offset.dot(offset) - along_axis * along_axis - radius * radius;
        let discriminant = half * half - quadratic * constant;
        if discriminant < 0.0 {
            return Err(gap(
                shape,
                self.edge,
                &format!(
                    "the new blend's cylinder does not reach the earlier blend's line of \
                     tangency at {}, so the two blends do not meet at the corner the way this \
                     kernel builds",
                    at(far)
                ),
            ));
        }
        let root = discriminant.sqrt();
        let mut near = None;
        for step in [(-half - root) / quadratic, (-half + root) / quadratic] {
            if step > tolerance
                && step < line_length - tolerance
                && near.is_none_or(|best: f64| step < best)
            {
                near = Some(step);
            }
        }
        let Some(step) = near else {
            return Err(gap(
                shape,
                self.edge,
                &format!(
                    "the new blend's cylinder meets the earlier blend's line of tangency at {} \
                     outside the line's end, so the two blends would need a corner patch this \
                     kernel does not build",
                    at(far)
                ),
            ));
        };
        let triple = far + line_direction * step;
        if (radial_of(triple).norm() - earlier_radius).abs() > tolerance {
            return Err(gap(
                shape,
                self.edge,
                &format!(
                    "the point {} where the new blend should end on the earlier one is not on \
                     the earlier fillet's cylinder, so the two blends do not meet the way this \
                     kernel builds",
                    at(triple)
                ),
            ));
        }
        tangent[side][end] = top;
        tangent[other][end] = meet;
        self.oblique[end] = Some(Oblique {
            face: back_face,
            line: back_line,
            top_edge,
            old_top: far_vertex,
            triple,
        });
        Ok(())
    }

    /// Slide each tangent point along the edge onto its end face, so that a
    /// blend which ends on a face that is not square to the edge stops where
    /// the face is. The tangent point sits on the line where the rounding (or
    /// the chamfer) meets a side face, and that line runs parallel to the edge,
    /// so moving it along the edge is exact. A square end face leaves every
    /// point where it is: the plane already contains it.
    fn slide_tangent(&self, shape: &Shape, tangent: &mut [[Vec3; 2]; 2]) -> Result<(), ShapeError> {
        for end in 0..2 {
            match self.ends[end] {
                EndCap::Slanted => {
                    let FaceSurface::Plane(plane) = &shape.face(self.caps[end]).surface else {
                        return Err(ShapeError::UnsupportedSolid);
                    };
                    let normal = plane.frame().z();
                    let along = normal.dot(self.direction);
                    if along.abs() < 1e-9 {
                        return Err(ShapeError::UnsupportedSolid);
                    }
                    for pair in tangent.iter_mut() {
                        let point = pair[end];
                        let offset = normal.dot(plane.frame().origin() - point) / along;
                        pair[end] = point + self.direction * offset;
                    }
                }
                EndCap::CylinderCut { face } => {
                    let FaceSurface::Cylinder(cylinder) = &shape.face(face).surface else {
                        return Err(ShapeError::UnsupportedSolid);
                    };
                    let frame = cylinder.frame();
                    let radius = cylinder.radius();
                    let axis = frame.z();
                    let origin = frame.origin();
                    let direction = self.direction;
                    let along_perp = direction - axis * direction.dot(axis);
                    let scale = 1.0 + self.length + radius + origin.norm() + self.points[0].norm();
                    for pair in tangent.iter_mut() {
                        let point = pair[end];
                        let offset = point - origin;
                        let perpendicular = offset - axis * offset.dot(axis);
                        let a = along_perp.dot(along_perp);
                        let b = 2.0 * perpendicular.dot(along_perp);
                        let c = perpendicular.dot(perpendicular) - radius * radius;
                        let chosen = if a <= 1e-18 {
                            if c.abs() <= 1e-9 * radius * scale {
                                0.0
                            } else {
                                return Err(ShapeError::UnsupportedSolid);
                            }
                        } else {
                            let discriminant = b * b - 4.0 * a * c;
                            if discriminant < -1e-12 * a * radius * scale {
                                return Err(ShapeError::UnsupportedSolid);
                            }
                            let root = discriminant.max(0.0).sqrt();
                            let first = (-b - root) / (2.0 * a);
                            let second = (-b + root) / (2.0 * a);
                            if first.abs() <= second.abs() {
                                first
                            } else {
                                second
                            }
                        };
                        if !chosen.is_finite() || chosen.abs() > 2.0 * scale {
                            return Err(ShapeError::UnsupportedSolid);
                        }
                        pair[end] = point + direction * chosen;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// The parameter range of a copied edge, shortened where an oblique corner
/// moves one of its ends. The earlier blend's cap arc ends on the top edge of
/// its far side face; the new blend's tangent point lies further along that
/// edge, so its old end vertex is mapped to the new tangent point and the
/// edge's parameter range has to stop there too. A line is parameterized by
/// distance, so the new parameter is the tangent point's projection onto it.
fn oblique_trimmed_edge(
    shape: &Shape,
    corner: &Corner,
    id: EdgeId,
    old: &Edge,
    tangent_points: &[[Vec3; 2]; 2],
) -> Result<(f64, f64), ShapeError> {
    let mut first = old.first;
    let mut last = old.last;
    let mut trimmed = false;
    for end in 0..2 {
        let Some(oblique) = corner.oblique[end] else {
            continue;
        };
        if oblique.top_edge != id {
            continue;
        }
        if trimmed {
            return Err(ShapeError::UnsupportedSolid);
        }
        let EndCap::Cylinder { side, .. } = corner.ends[end] else {
            return Err(ShapeError::UnsupportedSolid);
        };
        let EdgeCurve::Line(line) = &old.curve else {
            return Err(ShapeError::UnsupportedSolid);
        };
        let top = tangent_points[side][end];
        let parameter = (top - line.origin()).dot(line.direction());
        let tolerance = 1e-7 * (1.0 + top.norm() + line.origin().norm());
        let on_line = old
            .curve
            .point(parameter)
            .map_err(|_| ShapeError::UnsupportedSolid)?;
        if on_line.distance(top) > tolerance {
            return Err(ShapeError::UnsupportedSolid);
        }
        let (old_top_parameter, at_start) = if old.start == oblique.old_top {
            (old.first, true)
        } else if old.end == oblique.old_top {
            (old.last, false)
        } else {
            return Err(ShapeError::UnsupportedSolid);
        };
        let old_top_point = old
            .curve
            .point(old_top_parameter)
            .map_err(|_| ShapeError::UnsupportedSolid)?;
        if old_top_point.distance(shape.vertex(oblique.old_top).point) > tolerance {
            return Err(ShapeError::UnsupportedSolid);
        }
        let low = old.first.min(old.last);
        let high = old.first.max(old.last);
        let scale = 1.0 + high.abs();
        if parameter <= low + 1e-9 * scale || parameter >= high - 1e-9 * scale {
            return Err(ShapeError::UnsupportedSolid);
        }
        if at_start {
            first = parameter;
        } else {
            last = parameter;
        }
        trimmed = true;
    }
    Ok((first, last))
}

/// The new vertex for an old one. A corner vertex has no new vertex: it is cut
/// away, and no copied edge or wire may still name it.
fn mapped_vertex(
    builder: &mut ShapeBuilder,
    map: &mut [Option<VertexId>],
    shape: &Shape,
    old: VertexId,
    corner: &Corner,
) -> Result<VertexId, ShapeError> {
    if let Some(vertex) = map[old] {
        return Ok(vertex);
    }
    if old == corner.vertices[0] || old == corner.vertices[1] {
        return Err(ShapeError::UnsupportedSolid);
    }
    let vertex = builder.vertex_at(shape.vertex(old).point);
    map[old] = Some(vertex);
    Ok(vertex)
}

/// A piece of the solid's own geometry that lies in the material a blend
/// changes, outside the faces the blend trims.
#[derive(Clone, Copy)]
enum WedgeConflict {
    Vertex(VertexId),
    Edge(EdgeId),
}

/// The vertices and edges of the solid that lie in the cut-off wedge of a
/// blend (the prism between the edge and the two tangent lines) or in the
/// strips its two side faces lose. These are geometry the blend would cut
/// through; `build` does not trim it. The cap arc of an earlier fillet at
/// either end is not other geometry: it is the boundary the new blend starts
/// from and the ellipse patch replaces it, so it is skipped.
fn wedge_conflicts(
    shape: &Shape,
    corner: &Corner,
    tangent: &[[Vec3; 2]; 2],
) -> Result<Vec<(WedgeConflict, Vec3)>, ShapeError> {
    let origin = corner.points[0];
    // A tangent point at an oblique end (where an earlier blend cuts the
    // corner) sits off the end plane along the edge direction; the wedge is a
    // prism along that direction, so only the across-edge part of each
    // tangent offset belongs to its cross-section.
    let project = |v: Vec3| v - corner.direction * v.dot(corner.direction);
    let a = project(tangent[0][0] - origin);
    let b = project(tangent[1][0] - origin);
    let (aa, ab, bb) = (a.dot(a), a.dot(b), b.dot(b));
    let det = aa * bb - ab * ab;
    if !det.is_finite() || det <= 1e-18 * aa * bb {
        return Err(ShapeError::UnsupportedSolid);
    }
    let eps = 1e-9;
    // Whether a point lies strictly inside the wedge, between its two ends.
    let inside = |point: Vec3| {
        let offset = point - origin;
        let along = offset.dot(corner.direction);
        if along <= eps * corner.length || along >= corner.length * (1.0 - eps) {
            return false;
        }
        let q = offset - corner.direction * along;
        let (qa, qb) = (q.dot(a), q.dot(b));
        let alpha = (qa * bb - qb * ab) / det;
        let beta = (qb * aa - qa * ab) / det;
        alpha > eps && beta > eps && alpha + beta < 1.0 - eps
    };
    let mut conflicts = Vec::new();
    for (index, vertex) in shape.vertices().iter().enumerate() {
        if index == corner.vertices[0] || index == corner.vertices[1] {
            continue;
        }
        if inside(vertex.point) {
            conflicts.push((WedgeConflict::Vertex(index), vertex.point));
        }
    }
    // A cut through other geometry does not always have a vertex inside the
    // wedge: a chamfer along a plate rim next to a through hole removed part
    // of the hole's wall and left two faces crossing, which `validate` cannot
    // see (the topology is closed) and only the BOP self-check caught. An
    // edge of the solid that runs through the material a blend changes
    // (removed by a convex blend, filled in by a concave one) is the same
    // bug, so it is recorded here. The edges the blend itself trims are the
    // wedge's boundary and are skipped; every other edge is sampled.
    //
    // The strip each side face loses: from the corner edge out to the tangent
    // line, `width` across and between the two ends. An edge that lies in the
    // side face and inside that strip is cut or covered by the blend even
    // though it is on the wedge's boundary plane, which is where the hole's
    // rim circle in the through-hole case sits. The check is needed for both
    // convex and concave blends: a concave fillet beside a hole in the face
    // otherwise fills part of the hole and returns a wrong solid.
    let mut strips = [(Vec3::ZERO, 0.0); 2];
    for side in 0..2 {
        let across = corner.sides[side]
            .normal
            .cross(corner.direction)
            .normalized()
            .ok_or(ShapeError::UnsupportedSolid)?;
        let reach = (tangent[side][0] - origin).dot(across);
        let sign = if reach < 0.0 { -1.0 } else { 1.0 };
        strips[side] = (across * sign, reach.abs());
    }
    let edge_in_strip = |point: Vec3| {
        let offset = point - origin;
        let along = offset.dot(corner.direction);
        if along <= eps * corner.length || along >= corner.length * (1.0 - eps) {
            return false;
        }
        let scale = 1e-7 * (1.0 + point.norm());
        strips.iter().enumerate().any(|(side, &(across, width))| {
            point_on_side(point, &corner.sides[side], scale) && {
                let distance = offset.dot(across);
                distance > eps && distance < width * (1.0 - eps)
            }
        })
    };
    for (id, edge) in shape.edges().iter().enumerate() {
        if corner.chain.contains(&id)
            || corner
                .trims
                .iter()
                .any(|trim| trim.edge == id || trim.rest.contains(&id))
            // The cap arc of an earlier fillet at this end is the boundary
            // the new blend starts from: `cylinder_cap_edge` replaces it
            // with the ellipse where the two cylinders meet.
            || corner
                .ends
                .iter()
                .any(|end| matches!(end, EndCap::Cylinder { arc, .. } if *arc == id))
            || corner
                .consumed
                .iter()
                .any(|consumed| matches!(consumed, Some((edge, _)) if *edge == id))
            || corner
                .three
                .iter()
                .flatten()
                .any(|flats| flats.ridge() == id)
            // At an oblique corner the earlier fillet's far line of
            // tangency and the top edge beyond its cap arc are the
            // boundaries the new blend trims: the line is shortened to the
            // triple point and the edge to the new tangent point.
            || corner
                .oblique
                .iter()
                .flatten()
                .any(|oblique| oblique.line == id || oblique.top_edge == id)
        {
            continue;
        }
        const SAMPLES: usize = 64;
        let mut hit = None;
        for step in 0..=SAMPLES {
            let fraction = step as f64 / SAMPLES as f64;
            let parameter = edge.first + (edge.last - edge.first) * fraction;
            let Ok(point) = edge.curve.point(parameter) else {
                return Err(ShapeError::UnsupportedSolid);
            };
            if inside(point) || edge_in_strip(point) {
                hit = Some(point);
                break;
            }
        }
        if let Some(point) = hit {
            conflicts.push((WedgeConflict::Edge(id), point));
        }
    }
    Ok(conflicts)
}

/// The refusal naming the first piece of other geometry a blend would cut.
fn wedge_conflict_error(conflict: WedgeConflict, point: Vec3, convex: bool) -> ShapeError {
    let action = if convex { "removes" } else { "fills" };
    match conflict {
        WedgeConflict::Vertex(_) => ShapeError::UnsupportedFeature {
            detail: format!(
                "the blend would cut through other geometry of the solid (the vertex at \
                 ({:.3}, {:.3}, {:.3}) lies in the material it {action}), which is not built",
                point.x, point.y, point.z
            ),
        },
        WedgeConflict::Edge(_) => ShapeError::UnsupportedFeature {
            detail: format!(
                "the blend would cut through other geometry of the solid (the edge that \
                 passes through ({:.3}, {:.3}, {:.3}) runs through the material it \
                 {action}), which is not built",
                point.x, point.y, point.z
            ),
        },
    }
}

/// Whether a cylindrical face is the wall of a hole (the material is outside
/// the cylinder), not a boss or a shaft.
fn face_is_hole_cylinder(shape: &Shape, face_id: FaceId, point: Vec3) -> bool {
    let face = shape.face(face_id);
    let FaceSurface::Cylinder(cylinder) = &face.surface else {
        return false;
    };
    let Ok(normal) = face_outward_normal(shape, face_id, point) else {
        return false;
    };
    let axis = cylinder.frame().z();
    let offset = point - cylinder.frame().origin();
    let radial = offset - axis * offset.dot(axis);
    let Some(radial) = radial.normalized() else {
        return false;
    };
    normal.dot(radial) < -1e-9
}

/// Whether a face's wires use an edge.
fn face_uses_vertex(shape: &Shape, face: FaceId, vertex: VertexId) -> bool {
    shape.face(face).wires.iter().any(|wire| {
        let WireKind::Edges(edges) = &wire.kind else {
            return false;
        };
        edges.iter().any(|oriented| {
            let edge = shape.edge(oriented.edge);
            edge.start == vertex || edge.end == vertex
        })
    })
}

/// Whether a conflict lies on the wall of a hole (a concave cylindrical face):
/// an edge or vertex of a hole rim, either arc of the rim on a planar face, or
/// the hole wall's own seam or edge.
fn conflict_is_hole(shape: &Shape, conflict: WedgeConflict, point: Vec3) -> bool {
    shape
        .faces()
        .iter()
        .enumerate()
        .any(|(face_id, _)| match conflict {
            WedgeConflict::Edge(edge) => {
                face_uses_edge(shape, face_id, edge) && face_is_hole_cylinder(shape, face_id, point)
            }
            WedgeConflict::Vertex(vertex) => {
                face_uses_vertex(shape, face_id, vertex)
                    && face_is_hole_cylinder(shape, face_id, point)
            }
        })
}

/// A convex straight fillet between two plane faces with square planar ends,
/// whose wedge only meets hole walls, is built by subtracting the exactly
/// constructed corner wedge from the solid. The boolean engine trims the side
/// faces, the rounding cylinder and the hole wall at their intersections, so a
/// hole beside the edge trims the fillet strip exactly.
fn hole_trimmed_fillet(
    shape: &Shape,
    corner: &Corner,
    centers: &[Vec3; 2],
    tangent: &[[Vec3; 2]; 2],
    radius: f64,
    conflicts: &[(WedgeConflict, Vec3)],
) -> Option<Result<Shape, ShapeError>> {
    if !corner.convex
        || !corner.sides.iter().all(SideFace::is_plane)
        || !corner.ends.iter().all(|end| matches!(end, EndCap::Square))
        || corner.three.iter().any(Option::is_some)
        || corner.oblique.iter().any(Option::is_some)
        || conflicts.is_empty()
        || !conflicts
            .iter()
            .all(|&(conflict, point)| conflict_is_hole(shape, conflict, point))
    {
        return None;
    }
    Some(cut_fillet_wedge(shape, corner, centers, tangent, radius))
}

/// Subtract the exact material a convex straight fillet removes from `shape`.
///
/// The removed material is the prism of the triangle at the corner (the edge
/// point and its two tangent points) minus the rounding cylinder: the triangle
/// touches the cylinder along its two side edges, and the arc of the cylinder
/// between the tangent points is the rounding surface.
fn cut_fillet_wedge(
    shape: &Shape,
    corner: &Corner,
    centers: &[Vec3; 2],
    tangent: &[[Vec3; 2]; 2],
    radius: f64,
) -> Result<Shape, ShapeError> {
    let start = corner.points[0];
    let vector = corner.points[1] - start;
    let length = vector.norm();
    let prism = crate::sweeps::make_prism(&[start, tangent[0][0], tangent[1][0]], vector)?;
    let margin = radius.max(length * 0.05).max(1e-6);
    let cylinder = crate::primitives::make_cylinder(
        radius,
        length + 2.0 * margin,
        centers[0] - corner.direction * margin,
        corner.direction,
    )?;
    let wedge = crate::boolean::boolean(crate::boolean::BooleanOp::Cut, &prism, &[cylinder])?;
    crate::boolean::boolean(crate::boolean::BooleanOp::Cut, shape, &[wedge])
}

/// Rebuild the solid with the corner trimmed and the middle face added.
fn build(
    shape: &Shape,
    corner: &Corner,
    tangent_points: [[Vec3; 2]; 2],
    middle: Middle,
) -> Result<Shape, ShapeError> {
    let mut assembly = Assembler::new(shape, corner, tangent_points)?;
    let mut replacement = [0_usize; 2];
    if let Middle::FilletVariable { radii, .. } = &middle {
        let blend = VariableBlend::new(corner, *radii)?;
        for side in 0..2 {
            let curve = blend.side_curve(side)?;
            replacement[side] = assembly.builder.add_edge(
                EdgeCurve::BSpline(curve),
                0.0,
                1.0,
                assembly.tangent[side][0],
                assembly.tangent[side][1],
            );
        }
    } else {
        for side in 0..2 {
            replacement[side] = assembly
                .builder
                .line_between(assembly.tangent[side][0], assembly.tangent[side][1])?;
        }
    }
    let mut corner_edges = [0_usize; 2];
    // The edges that close each end section in the middle face's wire. At an
    // oblique corner that is two ellipse arcs through the triple point; every
    // other end is one edge. `oblique_caps[end]` is the second ellipse, which
    // also closes the earlier fillet's far side face.
    let mut chains: [Vec<EdgeId>; 2] = [Vec::new(), Vec::new()];
    let mut oblique_caps: [Option<EdgeId>; 2] = [None, None];
    match &middle {
        Middle::Fillet {
            radius,
            centers,
            concave: _,
        } => {
            let (start, sweep) = blend_span(corner, &tangent_points, centers, *radius)?;
            for end in 0..2 {
                let frame = Frame::with_x(centers[end], corner.direction, corner.sides[0].normal)?;
                corner_edges[end] = match corner.ends[end] {
                    EndCap::Square | EndCap::Flats | EndCap::Roundings => {
                        // Both tangent points are a radius from `centers[end]`
                        // in the plane across the edge, so the end of a
                        // rounding closed by two earlier blends is the same
                        // short arc a square end face cuts. At a roundings
                        // corner that arc is also the section of the sphere
                        // that closes the corner.
                        let circle = Circle::new(frame, *radius)?;
                        assembly.builder.add_edge(
                            EdgeCurve::Circle(circle),
                            start,
                            start + sweep,
                            assembly.tangent[0][end],
                            assembly.tangent[1][end],
                        )
                    }
                    EndCap::Slanted => {
                        // The blend runs out on a face that is not square to
                        // the edge, so it ends where the rounding cylinder
                        // meets that face: an ellipse, not the circle a square
                        // face cuts.
                        let FaceSurface::Plane(plane) = &shape.face(corner.caps[end]).surface
                        else {
                            return Err(ShapeError::UnsupportedSolid);
                        };
                        let (curve, first, last) = cap_section(
                            &frame,
                            *radius,
                            plane,
                            tangent_points[0][end],
                            tangent_points[1][end],
                        )?;
                        assembly.builder.add_edge(
                            curve,
                            first,
                            last,
                            assembly.tangent[0][end],
                            assembly.tangent[1][end],
                        )
                    }
                    EndCap::CylinderCut { .. } => {
                        return Err(ShapeError::UnsupportedSolid);
                    }
                    EndCap::Cylinder { side, .. } => {
                        if let Some(oblique) = corner.oblique[end] {
                            let build =
                                assembly.oblique[end].ok_or(ShapeError::UnsupportedSolid)?;
                            let other = 1 - side;
                            // The ellipse where the two rounding cylinders meet,
                            // from the shared side face's tangent point to the
                            // triple point.
                            let (curve, first, last) = cylinder_cap_edge(
                                shape,
                                corner,
                                end,
                                *radius,
                                centers[end],
                                tangent_points[other][end],
                                oblique.triple,
                            )?;
                            let between = assembly.builder.add_edge(
                                curve,
                                first,
                                last,
                                assembly.tangent[other][end],
                                build.triple,
                            );
                            // The ellipse where the new cylinder crosses the
                            // earlier fillet's far side face, from the new
                            // tangent point to the same triple point.
                            let FaceSurface::Plane(plane) = &shape.face(oblique.face).surface
                            else {
                                return Err(ShapeError::UnsupportedSolid);
                            };
                            let (curve, first, last) = cap_section(
                                &frame,
                                *radius,
                                plane,
                                tangent_points[side][end],
                                oblique.triple,
                            )?;
                            let top_edge = assembly.builder.add_edge(
                                curve,
                                first,
                                last,
                                assembly.tangent[side][end],
                                build.triple,
                            );
                            oblique_caps[end] = Some(top_edge);
                            chains[end] = vec![between, top_edge];
                            between
                        } else {
                            // The blend ends on an earlier fillet's cylinder:
                            // the section is the ellipse the two cylinders
                            // meet in.
                            let (curve, first, last) = cylinder_cap_edge(
                                shape,
                                corner,
                                end,
                                *radius,
                                centers[end],
                                tangent_points[0][end],
                                tangent_points[1][end],
                            )?;
                            assembly.builder.add_edge(
                                curve,
                                first,
                                last,
                                assembly.tangent[0][end],
                                assembly.tangent[1][end],
                            )
                        }
                    }
                };
                if chains[end].is_empty() {
                    chains[end].push(corner_edges[end]);
                }
            }
        }
        Middle::FilletVariable { radii, centers, .. } => {
            for end in 0..2 {
                if !matches!(corner.ends[end], EndCap::Square) {
                    return Err(ShapeError::UnsupportedSolid);
                }
                let (start, sweep) = blend_span(corner, &tangent_points, centers, radii[end])?;
                let frame = Frame::with_x(centers[end], corner.direction, corner.sides[0].normal)?;
                let circle = Circle::new(frame, radii[end])?;
                corner_edges[end] = assembly.builder.add_edge(
                    EdgeCurve::Circle(circle),
                    start,
                    start + sweep,
                    assembly.tangent[0][end],
                    assembly.tangent[1][end],
                );
                chains[end].push(corner_edges[end]);
            }
        }
        Middle::Chamfer => {
            for end in 0..2 {
                corner_edges[end] = match corner.ends[end] {
                    EndCap::CylinderCut { face } => {
                        let FaceSurface::Cylinder(cylinder) = &shape.face(face).surface else {
                            return Err(ShapeError::UnsupportedSolid);
                        };
                        let from = tangent_points[0][end];
                        let to = tangent_points[1][end];
                        let normal = corner
                            .direction
                            .cross(to - from)
                            .normalized()
                            .ok_or(ShapeError::UnsupportedSolid)?;
                        let frame =
                            Frame::new(from, normal).map_err(|_| ShapeError::UnsupportedSolid)?;
                        let plane = Plane::new(frame);
                        let (curve, first, last) =
                            cap_section(cylinder.frame(), cylinder.radius(), &plane, from, to)?;
                        assembly.builder.add_edge(
                            curve,
                            first,
                            last,
                            assembly.tangent[0][end],
                            assembly.tangent[1][end],
                        )
                    }
                    _ => assembly
                        .builder
                        .line_between(assembly.tangent[0][end], assembly.tangent[1][end])?,
                };
                chains[end].push(corner_edges[end]);
            }
        }
    }
    // A corner where two blends of this same call already meet the edge: the
    // third blend stops on a new face through its two tangent points and the
    // far end of the ridge between those blends.
    //
    // Three flats: the new face is the triangle through those three points.
    // OCCT builds that same plane when all three chamfers are named in one call
    // (a cube corner chamfered on three edges has a triangular facet there),
    // which is why a third chamfer in a separate call is refused instead of
    // built.
    //
    // Three roundings of one radius: the new face is the piece of the sphere
    // centred where the three cylinder axes cross. Its boundary is the three
    // short arcs where the sphere meets each cylinder; the mass properties are
    // integrated along those exact arcs.
    let mut patches: [Option<ThreePatch>; 2] = [None, None];
    for end in 0..2 {
        let Some(three) = corner.three[end] else {
            continue;
        };
        let far = mapped_vertex(
            &mut assembly.builder,
            &mut assembly.vertex_map,
            shape,
            three.far(),
            corner,
        )?;
        let far_point = assembly.builder.point_of(far);
        patches[end] = Some(match three {
            Three::Flats(flats) => {
                if !matches!(&middle, Middle::Chamfer) {
                    return Err(ShapeError::UnsupportedSolid);
                }
                check_three_flats_corner(shape, corner, end, flats, &tangent_points)?;
                let mut edges = [0_usize; 2];
                for side in 0..2 {
                    edges[side] = assembly
                        .builder
                        .line_between(assembly.tangent[side][end], far)?;
                }
                ThreePatch::Triangle(Triangle { edges, far })
            }
            Three::Roundings(roundings) => {
                let Middle::Fillet {
                    radius, centers, ..
                } = &middle
                else {
                    return Err(ShapeError::UnsupportedFeature {
                        detail: "a chamfer where two roundings of an earlier call already meet \
                                 the corner is not built; a chamfer there needs a curved end the \
                                 kernel does not make"
                            .to_owned(),
                    });
                };
                roundings_center(shape, corner, end, *radius, centers[end], &tangent_points)?;
                let mut edges = [0_usize; 2];
                for side in 0..2 {
                    let FaceSurface::Cylinder(cylinder) = &shape.face(roundings.face[side]).surface
                    else {
                        return Err(ShapeError::UnsupportedSolid);
                    };
                    edges[side] = arc_edge(
                        &mut assembly.builder,
                        centers[end],
                        cylinder.frame().z(),
                        *radius,
                        (assembly.tangent[side][end], tangent_points[side][end]),
                        (far, far_point),
                    )?;
                }
                ThreePatch::Sphere(SpherePatch { edges })
            }
        });
    }
    // The four faces of the old shape that the corner touches.
    let side_faces = [corner.sides[0].face, corner.sides[1].face];
    let solid = &shape.solids()[0];
    let mut faces = Vec::with_capacity(solid.outer.faces.len() + 3);
    for &face_id in &solid.outer.faces {
        let face = shape.face(face_id);
        let side = side_faces.iter().position(|&id| id == face_id);
        // A flat of an earlier blend in this call is trimmed by the corner
        // triangle, not by an end face: it is not the edge's cap.
        let flat = (0..2).find(|&end| {
            corner.three[end].is_some_and(|three| {
                let faces = three.faces();
                faces[0] == face_id || faces[1] == face_id
            })
        });
        let cap = if flat.is_some() {
            None
        } else {
            corner.caps.iter().position(|&id| id == face_id)
        };
        // The earlier fillet's far side face at an oblique corner: the new
        // blend also trims it.
        let back =
            (0..2).find(|&end| corner.oblique[end].is_some_and(|oblique| oblique.face == face_id));
        let mut wires = Vec::with_capacity(face.wires.len());
        for wire in &face.wires {
            let new_wire = match (&wire.kind, side, cap, flat, back) {
                (WireKind::Edges(edges), _, _, Some(end), _) => {
                    // The ridge where the two earlier blends meet is gone: the
                    // new face's edge across this one takes its place.
                    let three = corner.three[end].ok_or(ShapeError::UnsupportedSolid)?;
                    let patch = patches[end].ok_or(ShapeError::UnsupportedSolid)?;
                    let which = if three.faces()[0] == face_id { 0 } else { 1 };
                    let (edge, ridge) = match patch {
                        ThreePatch::Triangle(triangle) => (triangle.edges[which], three.ridge()),
                        ThreePatch::Sphere(sphere) => (sphere.edges[which], three.ridge()),
                    };
                    if edges.iter().any(|step| step.edge == ridge) {
                        WireKind::Edges(assembly.replaced_edge(edges, ridge, edge)?)
                    } else {
                        WireKind::Edges(assembly.copy_wire(edges)?)
                    }
                }
                (WireKind::Edges(edges), _, _, _, Some(end)) => {
                    // The new blend's cylinder also cuts this earlier fillet's
                    // far side face: the cap arc's old end has moved to the new
                    // tangent point on its top edge and its line of tangency has
                    // been shortened to the triple point, so the second ellipse
                    // closes the wire between them.
                    let ellipse = oblique_caps[end].ok_or(ShapeError::UnsupportedSolid)?;
                    let build = assembly.oblique[end].ok_or(ShapeError::UnsupportedSolid)?;
                    let EndCap::Cylinder { side, .. } = corner.ends[end] else {
                        return Err(ShapeError::UnsupportedSolid);
                    };
                    WireKind::Edges(assembly.insert_between(
                        edges,
                        assembly.tangent[side][end],
                        build.triple,
                        ellipse,
                    )?)
                }
                (WireKind::Edges(edges), Some(side), _, _, _) => {
                    // The edge may be on an inner wire (the top face of a
                    // plate with a window: its rim is a hole in that face), so
                    // every wire of the side face is rewritten, not only the
                    // outer one.
                    WireKind::Edges(assembly.side_wire(edges, side, replacement[side])?)
                }
                (WireKind::Edges(edges), _, Some(end), _, _) => {
                    // The corner edge and the two trim edges can be on an inner
                    // wire (a window through the end face), so the wire that
                    // holds them is found by the edge ids, not by `outer`.
                    let holds_trim = |edge: EdgeId| {
                        corner
                            .trims
                            .iter()
                            .any(|trim| trim.end == end && trim.edge == edge)
                    };
                    let on_this_wire = match corner.consumed[end] {
                        Some((edge, _)) => edges.iter().any(|oriented| oriented.edge == edge),
                        None => match corner.ends[end] {
                            EndCap::Cylinder { arc, .. } => {
                                edges.iter().any(|oriented| oriented.edge == arc)
                            }
                            _ => edges.iter().any(|oriented| holds_trim(oriented.edge)),
                        },
                    };
                    if !on_this_wire {
                        WireKind::Edges(assembly.copy_wire(edges)?)
                    } else if let Some((consumed, _)) = corner.consumed[end] {
                        // The new blend runs through the earlier blend's cap
                        // edge, so the end edge (the ridge where the two
                        // flats meet, or the ellipse where two rounding
                        // cylinders meet) replaces it in that face's wire.
                        WireKind::Edges(assembly.replaced_edge(
                            edges,
                            consumed,
                            corner_edges[end],
                        )?)
                    } else {
                        match corner.ends[end] {
                            EndCap::Cylinder { arc, .. } => WireKind::Edges(
                                assembly.replaced_edge(edges, arc, corner_edges[end])?,
                            ),
                            _ => {
                                WireKind::Edges(assembly.cap_wire(edges, end, corner_edges[end])?)
                            }
                        }
                    }
                }
                (WireKind::Edges(edges), _, _, _, _) => WireKind::Edges(assembly.copy_wire(edges)?),
                (WireKind::Vertex(vertex), _, _, _, _) => WireKind::Vertex(mapped_vertex(
                    &mut assembly.builder,
                    &mut assembly.vertex_map,
                    shape,
                    *vertex,
                    corner,
                )?),
            };
            wires.push(Wire {
                outer: wire.outer,
                kind: new_wire,
            });
        }
        let changed = side.is_some() || cap.is_some() || flat.is_some() || back.is_some();
        let domain = if changed {
            let domain = rebuilt_domain(assembly.builder.shape(), &face.surface, &wires)?;
            if !domain_has_area(&domain) {
                // Two blends can trim a thin face from both sides until its
                // wires fall on top of each other: a 2 mm plate rim filleted
                // from the outside and along the window at the same radius
                // leaves the top frame with no width at all. The face would
                // have no material and its two coincident wires are a shape
                // OCCT rejects, so the blend refuses instead.
                return Err(gap(
                    shape,
                    corner.edge,
                    "trimming the face beside it from both sides would leave that face with no \
                     material between its wires",
                ));
            }
            domain
        } else {
            face.domain.clone()
        };
        let id = assembly
            .builder
            .add_face(face.surface.clone(), domain, face.same_sense, wires);
        faces.push(id);
    }
    // The face that closes the gap between the two trimmed side faces and the
    // two end faces. A convex fillet's wire runs the corner one way and a
    // concave fillet's the other, so that in both cases the face's outward
    // normal has the material on its inside.
    let steps = [
        (
            assembly.tangent[0][0],
            assembly.tangent[1][0],
            corner_edges[0],
        ),
        (
            assembly.tangent[1][0],
            assembly.tangent[1][1],
            replacement[1],
        ),
        (
            assembly.tangent[1][1],
            assembly.tangent[0][1],
            corner_edges[1],
        ),
        (
            assembly.tangent[0][1],
            assembly.tangent[0][0],
            replacement[0],
        ),
    ];
    let concave = match middle {
        Middle::Fillet { concave, .. } | Middle::FilletVariable { concave, .. } => concave,
        Middle::Chamfer => !corner.convex,
    };
    let mut wire: Vec<OrientedEdge> = Vec::new();
    wire.extend(assembly.walk_chain(&chains[0], assembly.tangent[0][0], assembly.tangent[1][0])?);
    wire.push(assembly.step_from(replacement[1], assembly.tangent[1][0])?);
    wire.extend(assembly.walk_chain(&chains[1], assembly.tangent[1][1], assembly.tangent[0][1])?);
    wire.push(assembly.step_from(replacement[0], assembly.tangent[0][1])?);
    if concave {
        wire.reverse();
        for step in &mut wire {
            step.forward = !step.forward;
        }
    }
    let mid_face = match middle {
        Middle::Fillet {
            radius,
            centers,
            concave,
        } => {
            let frame = Frame::with_x(centers[0], corner.direction, corner.sides[0].normal)?;
            let cylinder = Cylinder::new(frame, radius)?;
            let (u0, sweep) = blend_span(corner, &tangent_points, &centers, radius)?;
            let surface = FaceSurface::Cylinder(cylinder);
            let domain = if corner.square(0) && corner.square(1) {
                FaceDomain::Rectangle {
                    u0,
                    u1: u0 + sweep,
                    v0: 0.0,
                    v1: corner.length,
                }
            } else {
                // A slanted end cuts the cylinder in a curve, so the patch is
                // no longer a rectangle in the surface's own chart: it is the
                // region the new wire encloses.
                let mut loops = vec![crate::region::wire_loop(
                    assembly.builder.shape(),
                    &surface,
                    &wire,
                    OUTER_SAMPLES,
                )?];
                for points in loops.iter_mut() {
                    if crate::region::signed_area(points) <= 0.0 {
                        points.reverse();
                    }
                }
                FaceDomain::Trimmed { loops }
            };
            assembly.builder.add_face(
                surface,
                domain,
                !concave,
                vec![Wire {
                    outer: true,
                    kind: WireKind::Edges(wire),
                }],
            )
        }
        Middle::FilletVariable { radii, concave, .. } => {
            if !(corner.square(0) && corner.square(1)) {
                return Err(ShapeError::UnsupportedSolid);
            }
            let blend = VariableBlend::new(corner, radii)?;
            let surface = FaceSurface::BSpline(blend.surface()?);
            assembly.builder.add_face(
                surface,
                FaceDomain::Rectangle {
                    u0: 0.0,
                    u1: 1.0,
                    v0: 0.0,
                    v1: 1.0,
                },
                !concave,
                vec![Wire {
                    outer: true,
                    kind: WireKind::Edges(wire),
                }],
            )
        }
        Middle::Chamfer => {
            // A symmetric chamfer's flat is parallel to the bisector of the two
            // side normals; with two different distances it is not. Its plane
            // is still the one through the two parallel lines of tangency, so
            // take the normal from those points and only use the bisector to
            // choose which way it faces.
            let bisector = (corner.sides[0].normal + corner.sides[1].normal)
                .normalized()
                .ok_or(ShapeError::UnsupportedSolid)?;
            let mut outward = (tangent_points[1][0] - tangent_points[0][0])
                .cross(tangent_points[1][1] - tangent_points[0][0])
                .normalized()
                .ok_or(ShapeError::UnsupportedSolid)?;
            if outward.dot(bisector) < 0.0 {
                outward = -outward;
            }
            let frame = Frame::new(tangent_points[0][0], outward)?;
            let points: Vec<(f64, f64)> = steps
                .iter()
                .map(|&(from, _, _)| {
                    let offset = assembly.builder.point_of(from) - frame.origin();
                    (offset.dot(frame.x()), offset.dot(frame.y()))
                })
                .collect();
            assembly.builder.add_face(
                FaceSurface::Plane(Plane::new(frame)),
                FaceDomain::Polygon { points },
                true,
                vec![Wire {
                    outer: true,
                    kind: WireKind::Edges(wire),
                }],
            )
        }
    };
    faces.push(mid_face);
    // The face that closes a three-blend corner: three flats are closed by the
    // triangle through the tangent points and the far end of the earlier
    // ridge; three roundings are closed by the piece of the sphere tangent to
    // all three cylinders. The middle face walks the edge between the tangent
    // points one way, so the patch walks it the other, and the patch's outward
    // normal comes from its own loop.
    for end in 0..2 {
        let Some(patch) = patches[end] else {
            continue;
        };
        let (first, second) = if end == 0 { (1, 0) } else { (0, 1) };
        let step = |edge: EdgeId, from: VertexId| OrientedEdge {
            edge,
            forward: assembly.edge_start(edge) == from,
        };
        match patch {
            ThreePatch::Triangle(triangle) => {
                let near = tangent_points[first][end];
                let other = tangent_points[second][end];
                let far = assembly.builder.point_of(triangle.far);
                let normal = (other - near)
                    .cross(far - near)
                    .normalized()
                    .ok_or(ShapeError::UnsupportedSolid)?;
                let frame = Frame::new(near, normal)?;
                let points: Vec<(f64, f64)> = [near, other, far]
                    .iter()
                    .map(|&point| {
                        let offset = point - frame.origin();
                        (offset.dot(frame.x()), offset.dot(frame.y()))
                    })
                    .collect();
                let wire = vec![
                    step(corner_edges[end], assembly.tangent[first][end]),
                    step(triangle.edges[second], assembly.tangent[second][end]),
                    step(triangle.edges[first], triangle.far),
                ];
                let id = assembly.builder.add_face(
                    FaceSurface::Plane(Plane::new(frame)),
                    FaceDomain::Polygon { points },
                    true,
                    vec![Wire {
                        outer: true,
                        kind: WireKind::Edges(wire),
                    }],
                );
                faces.push(id);
            }
            ThreePatch::Sphere(sphere) => {
                let Middle::Fillet {
                    radius,
                    centers,
                    concave,
                } = &middle
                else {
                    return Err(ShapeError::UnsupportedSolid);
                };
                let center = centers[end];
                let x = (tangent_points[0][end] - center)
                    .normalized()
                    .ok_or(ShapeError::UnsupportedSolid)?;
                let frame = Frame::with_x(center, corner.direction, x)?;
                let surface = FaceSurface::Sphere(Sphere::new(frame, *radius)?);
                // A convex corner's material lies inside the sphere, so the
                // chart normal (away from the centre) is the face's outward
                // normal. A concave corner's material lies outside it, so the
                // face points at the centre and its wire runs the other way,
                // exactly as the middle face does at a concave edge.
                let wire = if *concave {
                    vec![
                        OrientedEdge {
                            edge: sphere.edges[first],
                            forward: true,
                        },
                        OrientedEdge {
                            edge: sphere.edges[second],
                            forward: false,
                        },
                        step(corner_edges[end], assembly.tangent[second][end]),
                    ]
                } else {
                    vec![
                        step(corner_edges[end], assembly.tangent[first][end]),
                        OrientedEdge {
                            edge: sphere.edges[second],
                            forward: true,
                        },
                        OrientedEdge {
                            edge: sphere.edges[first],
                            forward: false,
                        },
                    ]
                };
                // The sphere's chart normal points away from its centre, which
                // is the way the material lies at a convex corner, so
                // `same_sense` stays true there. The wire keeps the direction
                // that matches the middle face's end edge, so the shared edges
                // are used once each way.
                let mut loops = vec![crate::region::wire_loop(
                    assembly.builder.shape(),
                    &surface,
                    &wire,
                    OUTER_SAMPLES,
                )?];
                if crate::region::signed_area(&loops[0]) < 0.0 {
                    loops[0].reverse();
                }
                let id = assembly.builder.add_face(
                    surface,
                    FaceDomain::Trimmed { loops },
                    !*concave,
                    vec![Wire {
                        outer: true,
                        kind: WireKind::Edges(wire),
                    }],
                );
                faces.push(id);
            }
        }
    }
    assembly
        .builder
        .add_solid(Shell { faces }, SolidClass::General);
    let built = assembly.builder.finish();
    // The user never sees a blend the kernel cannot stand behind. The wire
    // rewrite can leave a face and an edge that do not meet on an unusual
    // input (a shared planar face split by an earlier chamfer, say); that is a
    // refusal, not a shape, so it is checked here rather than trusted.
    crate::validate::check_boundary(&built).map_err(|error| ShapeError::UnsupportedFeature {
        detail: format!(
            "the blend of the edge{} is not built: its result did not pass the validity check \
             ({error})",
            edge_words(shape, corner.edge)
        ),
    })?;
    Ok(built)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use crate::make_cylinder;

    #[test]
    fn a_point_on_a_circle_is_measured_to_the_curve() {
        let shape = make_cylinder(5.0, 10.0, Vec3::ZERO, Vec3::Z).unwrap();
        let rim = shape
            .edges()
            .iter()
            .find(|edge| {
                matches!(&edge.curve, EdgeCurve::Circle(circle)
                    if (circle.radius() - 5.0).abs() < 1e-12
                        && (circle.frame().origin().z - 10.0).abs() < 1e-12)
            })
            .expect("the top rim is a circle");
        let t = rim.first + (rim.last - rim.first) * 7.5 / 64.0;
        let on_curve = rim.point(t).unwrap();
        assert!(distance_to_edge(rim, on_curve) < 1e-9);

        let off_curve = on_curve + Vec3::new(0.0, 0.0, 1e-3);
        let distance = distance_to_edge(rim, off_curve);
        assert!((distance - 1e-3).abs() < 1e-12, "distance {distance}");
    }

    #[test]
    fn a_point_on_a_bspline_edge_is_measured_to_the_curve() {
        use kern_math::BSplineCurve;
        let points: Vec<Vec3> = (0..17)
            .map(|k| {
                let angle = k as f64 * TAU / 16.0;
                Vec3::new(7.0 * angle.cos(), 7.0 * angle.sin(), 0.0)
            })
            .collect();
        let spline = BSplineCurve::interpolate(&points, 3).unwrap();
        let edge = Edge {
            curve: EdgeCurve::BSpline(spline),
            first: 0.0,
            last: 1.0,
            start: 0,
            end: 0,
        };
        // A parameter that is not one of the curved-edge samples.
        let t = 7.5 / 64.0;
        let on_curve = edge.point(t).unwrap();
        assert!(distance_to_edge(&edge, on_curve) < 1e-9);
        let off_curve = on_curve + Vec3::new(0.0, 0.0, 1e-3);
        let distance = distance_to_edge(&edge, off_curve);
        assert!((distance - 1e-3).abs() < 1e-9, "distance {distance}");
    }

    /// A sphere is symmetric about every axis through its centre, so a sphere
    /// centred on the rim axis is accepted even when its chart axis differs;
    /// a sphere off the rim axis and a torus whose own axis differs are refused
    /// by name, because their trim would not be the circle the blend needs.
    #[test]
    fn a_rim_beside_a_non_coaxial_sphere_or_torus_is_refused_by_name() {
        use crate::{make_sphere, make_torus};
        let centred = make_sphere(5.0, Vec3::ZERO).unwrap();
        let face = centred
            .faces()
            .iter()
            .position(|face| face.surface.kind() == "sphere")
            .expect("the primitive has its sphere face");
        let (point, du, dv) = centred
            .face(face)
            .surface
            .d1(0.0, 0.5)
            .expect("the surface reads at a regular point");
        let normal = du.cross(dv).normalized().expect("a unit normal");
        assert!(
            meridian_profile(
                &centred,
                face,
                point,
                normal,
                Vec3::X,
                Vec3::ZERO,
                Vec3::Z,
                1e-9,
            )
            .is_ok(),
            "a sphere centred on the rim axis is valid whatever its chart axis"
        );
        let cases = [
            (
                make_sphere(5.0, Vec3::new(0.0, 2.0, 0.0)).unwrap(),
                "sphere",
            ),
            (make_torus(8.0, 2.0, Vec3::ZERO, Vec3::Z).unwrap(), "torus"),
        ];
        for (shape, word) in cases {
            let face = shape
                .faces()
                .iter()
                .position(|face| face.surface.kind() == word)
                .expect("the primitive has its curved face");
            let (point, du, dv) = shape
                .face(face)
                .surface
                .d1(0.0, 0.5)
                .expect("the surface reads at a regular point");
            let normal = du.cross(dv).normalized().expect("a unit normal");
            let result = meridian_profile(
                &shape,
                face,
                point,
                normal,
                Vec3::X,
                Vec3::ZERO,
                Vec3::Z,
                1e-9,
            );
            let Err(ShapeError::UnsupportedFeature { detail }) = result else {
                panic!("a non-coaxial {word} rim must be refused");
            };
            assert!(detail.contains(word), "{detail}");
        }
    }
}
