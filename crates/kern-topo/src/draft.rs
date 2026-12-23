//! Draft on planar, cylindrical and conical faces: rotate selected faces about
//! their intersection line with a neutral plane, as `BRepOffsetAPI_DraftAngle`
//! does for a single angle and a planar neutral plane.
//!
//! The kernel keeps the exact geometry:
//! - a solid whose faces are all planes (a box, a straight prism, or a prism
//!   with polygonal holes) is rebuilt from the rotated face planes; every
//!   corner is the intersection of the three (or more) planes that meet there;
//! - a solid of revolution with full-turn coaxial cylindrical and conical
//!   walls (a cylinder, cone, tube, stepped revolve) is rebuilt from its
//!   meridian profile, with each wall becoming an exact coaxial cylinder or
//!   cone;
//! - a prism with circular holes gets planar walls rebuilt as planes and each
//!   coaxial cylindrical hole wall rebuilt as an exact cone, with the circular
//!   hole edges re-cut at the new radii.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::collections::HashMap;
use std::f64::consts::TAU;

use kern_math::{Circle, Cone, Cylinder, Frame, Plane, Vec3};

use crate::error::ShapeError;
use crate::shape::{
    EdgeCurve, EdgeId, FaceDomain, FaceId, FaceSurface, OrientedEdge, Shape, ShapeBuilder, Shell,
    SolidClass, VertexId, Wire, WireKind, line_loop,
};

fn bad<T>(detail: impl Into<String>) -> Result<T, ShapeError> {
    Err(ShapeError::BadDraft {
        detail: detail.into(),
    })
}

fn unsupported<T>(detail: impl Into<String>) -> Result<T, ShapeError> {
    Err(ShapeError::UnsupportedFeature {
        detail: detail.into(),
    })
}

/// Rotate one face plane about its intersection line with the neutral plane
/// using the final angle to the pull direction.
///
/// `face_normal` is the unit outward normal of the face, `face_offset` the
/// plane constant `n . q`, and the result is the new unit normal and offset.
fn rotate_plane_about_neutral(
    face_id: FaceId,
    face_normal: Vec3,
    face_offset: f64,
    neutral_normal: Vec3,
    neutral_offset: f64,
    pull: Vec3,
    angle_deg: f64,
) -> Result<(Vec3, f64), ShapeError> {
    let n = face_normal;
    let dot = n.dot(neutral_normal);
    let line_direction = n.cross(neutral_normal);
    if line_direction.norm() <= 1e-9 {
        return bad(format!(
            "the selected face {face_id} is parallel to the neutral plane, so it has no \
             intersection line to rotate about; select a face that is not parallel to \
             the neutral plane"
        ));
    }
    let denominator = 1.0 - dot * dot;
    if denominator <= 1e-18 {
        return bad(format!(
            "the selected face {face_id} is parallel to the neutral plane, so it has no \
             intersection line to rotate about"
        ));
    }
    let alpha = (face_offset - dot * neutral_offset) / denominator;
    let beta = (neutral_offset - dot * face_offset) / denominator;
    let on_line = n * alpha + neutral_normal * beta;
    // `BRepOffsetAPI_DraftAngle` sets the *final* angle between the drafted
    // face and the pull direction, not the change from the original face plane
    // (see `Draft_Modification::FindRotation`). In the plane perpendicular to
    // the neutral line, with `n` the original outward normal and `nx` the
    // neutral line direction, write the pull as a component along `nx` plus
    // one in the plane. The rotation about `nx` by `theta` gives the new
    // normal `cos(theta) n + sin(theta) (nx x n)`, and we pick `theta` so that
    // the new normal has dot product `sin(angle)` with the pull direction.
    let nx = line_direction * (1.0 / line_direction.norm());
    let ny = n.cross(nx);
    let a = pull.dot(nx);
    let b = pull.dot(ny);
    let c = pull.dot(n);
    let across_line = b.hypot(c);
    if across_line <= 1e-9 {
        return bad(format!(
            "the pull direction lies along the intersection line of face {face_id} with the \
             neutral plane, so the face has no draft direction; give a pull vector with a \
             component across the neutral plane"
        ));
    }
    let sin_angle = angle_deg.to_radians().sin();
    let s0 = sin_angle / across_line;
    let pull_length_sq = a * a + b * b + c * c;
    if s0.abs() >= 1.0 - 1e-12
        || pull_length_sq.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
    {
        return bad(format!(
            "the draft angle cannot be reached for face {face_id}: its pull direction lies \
             too close to the neutral line for this angle; reduce the angle"
        ));
    }
    let phi = b.atan2(c);
    let theta0 = s0.clamp(-1.0, 1.0).acos();
    let mut theta = theta0 - phi;
    if theta.cos() < 0.0 {
        theta = -theta0 - phi;
    }
    if theta.cos() < -1e-12 {
        return bad(format!(
            "the draft would turn face {face_id} past edge-on for this angle; reduce the \
             angle or move the neutral plane"
        ));
    }
    let mut new_normal = n * theta.cos() + nx.cross(n) * theta.sin();
    let Some(normalized) = new_normal.normalized() else {
        return bad(format!("face {face_id} cannot be rotated by this angle"));
    };
    new_normal = normalized;
    let new_offset = new_normal.dot(on_line);
    Ok((new_normal, new_offset))
}

/// Rotate the selected faces of `base` about their intersection line with the
/// neutral plane through `neutral_at` with normal `neutral_normal`.
///
/// `pull` points the way the part is drawn from the mould; the sign of the
/// face's in-plane direction perpendicular to that line is chosen so it has a
/// positive dot product with `pull`. The effective angle already includes
/// `reversed` (a negative angle reverses it).
pub fn draft_shape(
    base: &Shape,
    selected: &[FaceId],
    neutral_at: Vec3,
    neutral_normal: Vec3,
    pull: Vec3,
    angle_deg: f64,
) -> Result<Shape, ShapeError> {
    if !neutral_at.is_finite() || !neutral_normal.is_finite() || !pull.is_finite() {
        return Err(ShapeError::NotFinite);
    }
    if !angle_deg.is_finite() {
        return bad("the draft angle is not a finite number of degrees");
    }
    if angle_deg.abs() >= 90.0 {
        return bad("the draft angle magnitude must be less than 90 degrees");
    }
    let normal = neutral_normal
        .normalized()
        .ok_or_else(|| ShapeError::BadDraft {
            detail: "the neutral plane normal is zero; give a non-zero normal".to_string(),
        })?;
    let pull_unit = pull.normalized().ok_or_else(|| ShapeError::BadDraft {
        detail: "the pull direction is zero; give a non-zero direction".to_string(),
    })?;
    if selected.is_empty() {
        return bad("no face is selected to draft");
    }
    if base.solids().len() != 1 {
        return unsupported("draft needs a base that is a single closed solid");
    }
    let solid = &base.solids()[0];
    if !solid.voids.is_empty() {
        return unsupported("drafting a solid with an internal void is not built yet");
    }
    if angle_deg == 0.0 {
        return Ok(base.clone());
    }

    let shell_faces = &solid.outer.faces;
    if shell_faces.is_empty() {
        return Err(ShapeError::EmptyShell);
    }
    let has_curved = shell_faces
        .iter()
        .any(|id| !matches!(&base.face(*id).surface, FaceSurface::Plane(_)));
    if has_curved {
        // Preserve the established plain-cylinder path and its messages.
        let mut cylinder_count = 0usize;
        let mut plain_cylinder = true;
        for &id in shell_faces {
            let face = base.face(id);
            match &face.surface {
                FaceSurface::Plane(_) => {
                    if !matches!(
                        face.domain,
                        FaceDomain::Disk { .. } | FaceDomain::Annulus { .. }
                    ) {
                        plain_cylinder = false;
                    }
                }
                FaceSurface::Cylinder(_) => {
                    cylinder_count += 1;
                    if !matches!(face.domain, FaceDomain::Rectangle { .. }) {
                        plain_cylinder = false;
                    }
                }
                _ => plain_cylinder = false,
            }
        }
        if plain_cylinder && cylinder_count == 1 {
            return draft_cylinder(
                base, solid, selected, neutral_at, normal, pull_unit, angle_deg,
            );
        }
        for &id in shell_faces {
            let face = base.face(id);
            match &face.surface {
                FaceSurface::Plane(_) | FaceSurface::Cylinder(_) | FaceSurface::Cone(_) => {}
                other => {
                    let kind = match other {
                        FaceSurface::Sphere(_) => "spherical",
                        FaceSurface::Torus(_) => "toroidal",
                        FaceSurface::BSpline(_) => "B-spline",
                        _ => "curved",
                    };
                    return unsupported(format!(
                        "drafting a face of a shape with a {kind} face is not built yet; this \
                         build drafts all-planar solids, coaxial cylinder/cone revolved solids, \
                         and prisms with circular holes"
                    ));
                }
            }
        }
        // A planar face that is not a disk or annulus and carries a curved
        // edge is a plate with a circular hole; that is the mixed path.
        let mut mixed = false;
        'mixed: for &id in shell_faces {
            let face = base.face(id);
            if matches!(face.surface, FaceSurface::Plane(_))
                && !matches!(
                    face.domain,
                    FaceDomain::Disk { .. } | FaceDomain::Annulus { .. }
                )
            {
                for wire in &face.wires {
                    if let WireKind::Edges(edges) = &wire.kind {
                        if edges
                            .iter()
                            .any(|item| !matches!(base.edge(item.edge).curve, EdgeCurve::Line(_)))
                        {
                            mixed = true;
                            break 'mixed;
                        }
                    }
                }
            }
        }
        if mixed {
            return draft_mixed(
                base, solid, selected, neutral_at, normal, pull_unit, angle_deg,
            );
        }
        return draft_revolve(
            base, solid, selected, neutral_at, normal, pull_unit, angle_deg,
        );
    }
    draft_planar(
        base, solid, selected, neutral_at, normal, pull_unit, angle_deg,
    )
}

/// Draft the lateral face of a plain cylinder into an exact cone or frustum.
///
/// The neutral plane must be perpendicular to the cylinder axis and the pull
/// direction must lie along that axis; the radius then varies linearly along
/// the axis as `R - tan(angle) * s`, where `s` is the signed distance along
/// the pull direction from the neutral plane.
fn draft_cylinder(
    base: &Shape,
    solid: &crate::shape::Solid,
    selected: &[FaceId],
    neutral_at: Vec3,
    normal: Vec3,
    pull: Vec3,
    angle_deg: f64,
) -> Result<Shape, ShapeError> {
    let shell_faces = &solid.outer.faces;
    let mut cylinder_face: Option<(FaceId, &Cylinder)> = None;
    let mut cylinders = 0usize;
    for &id in shell_faces {
        if let FaceSurface::Cylinder(cylinder) = &base.face(id).surface {
            cylinders += 1;
            cylinder_face = Some((id, cylinder));
        } else if !matches!(base.face(id).surface, FaceSurface::Plane(_)) {
            return unsupported(
                "drafting a curved solid that is not a plain cylinder is not built yet",
            );
        }
    }
    if cylinders != 1 {
        return unsupported(format!(
            "drafting a base with {cylinders} cylindrical faces is not built yet; this build \
             drafts the lateral face of a plain cylinder"
        ));
    }
    let Some((lateral_id, cylinder)) = cylinder_face else {
        return unsupported("the base has no cylindrical face to draft");
    };
    if selected.len() != 1 || selected[0] != lateral_id {
        return unsupported(
            "drafting a flat cap of a cylindrical solid is not built yet; select the lateral \
             cylindrical face instead",
        );
    }

    let frame = *cylinder.frame();
    let radius = cylinder.radius();
    let axis = frame.z();
    let face = base.face(lateral_id);
    let (v0, v1) = match face.domain {
        FaceDomain::Rectangle { v0, v1, .. } => (v0, v1),
        _ => {
            return unsupported(
                "the cylindrical face is trimmed, so drafting it is not built yet; only a \
                 plain cylinder's full lateral face is drafted",
            );
        }
    };
    let height = v1 - v0;
    if !(height.is_finite() && height > 0.0) {
        return unsupported("the cylindrical face has no positive height along its axis");
    }

    let alignment = axis.dot(normal).abs();
    if 1.0 - alignment > 1e-8 {
        return unsupported(
            "drafting a cylindrical face requires the neutral plane to be perpendicular to \
             the cylinder axis",
        );
    }
    let along = pull.dot(axis);
    let across = (pull - axis * along).norm();
    if along.abs() <= 1e-9 {
        return bad(
            "the pull direction is perpendicular to the cylinder axis (parallel to its rim), \
             so the lateral face cannot be drafted; pull along the axis",
        );
    }
    if across > 1e-7 {
        return unsupported(
            "drafting a cylindrical face with a pull direction that is not along its axis is \
             not built yet; pull along the axis",
        );
    }
    let sign = if along > 0.0 { 1.0 } else { -1.0 };
    let tangent = angle_deg.to_radians().tan();
    let origin = frame.origin();
    let neutral_v = (neutral_at - origin).dot(axis);
    let radius_at = |v: f64| radius - tangent * sign * (v - neutral_v);
    let r0 = radius_at(v0);
    let r1 = radius_at(v1);
    let scale = radius.max(height).max(1.0);
    let tolerance = 1e-9 * scale;
    if r0 < -tolerance || r1 < -tolerance || (r0 <= tolerance && r1 <= tolerance) {
        return bad(
            "the draft collapses the cylinder's radius to zero or below before its end; \
             reduce the angle or move the neutral plane",
        );
    }
    let r0 = if r0 <= tolerance { 0.0 } else { r0 };
    let r1 = if r1 <= tolerance { 0.0 } else { r1 };
    if (r1 - r0).abs() <= 1e-14 * scale {
        return Ok(base.clone());
    }
    let base_origin = frame.point(0.0, 0.0, v0);
    let result = crate::primitives::make_cone(r0, r1, height, base_origin, axis)?;
    crate::validate::validate(&result).map_err(|error| ShapeError::BadDraft {
        detail: format!(
            "the drafted cylinder is not a valid closed solid ({error}); reduce the angle or \
             move the neutral plane"
        ),
    })?;
    Ok(result)
}

struct PlanarWire {
    outer: bool,
    vertices: Vec<VertexId>,
}

struct PlanarFace {
    id: FaceId,
    normal: Vec3,
    offset: f64,
    wires: Vec<PlanarWire>,
    selected: bool,
}

fn draft_planar(
    base: &Shape,
    solid: &crate::shape::Solid,
    selected: &[FaceId],
    neutral_at: Vec3,
    normal: Vec3,
    pull: Vec3,
    angle_deg: f64,
) -> Result<Shape, ShapeError> {
    let mut faces: Vec<PlanarFace> = Vec::with_capacity(solid.outer.faces.len());
    for &face_id in &solid.outer.faces {
        let face = base.face(face_id);
        let FaceSurface::Plane(plane) = &face.surface else {
            return unsupported(format!(
                "face {face_id} is not planar; only all-planar solids and a plain cylinder \
                 are drafted"
            ));
        };
        let mut wires = Vec::with_capacity(face.wires.len());
        let mut outer_seen = false;
        for wire in &face.wires {
            let WireKind::Edges(oriented) = &wire.kind else {
                return unsupported("a planar face with a point boundary cannot be drafted");
            };
            let mut vertices: Vec<VertexId> = Vec::with_capacity(oriented.len());
            let mut previous_end: Option<VertexId> = None;
            for item in oriented {
                let edge = base.edge(item.edge);
                if !matches!(edge.curve, EdgeCurve::Line(_)) {
                    return unsupported(
                        "drafting a planar solid with curved edges is not built yet",
                    );
                }
                let (start, end) = if item.forward {
                    (edge.start, edge.end)
                } else {
                    (edge.end, edge.start)
                };
                if let Some(prev) = previous_end {
                    if prev != start {
                        return unsupported("a face wire is broken; it cannot be drafted");
                    }
                }
                vertices.push(start);
                previous_end = Some(end);
            }
            if vertices.is_empty() || previous_end != vertices.first().copied() {
                return unsupported("a face wire does not close; it cannot be drafted");
            }
            if vertices.len() < 3 {
                return unsupported("a planar face needs at least three corners to be drafted");
            }
            if wire.outer {
                if outer_seen {
                    return unsupported(
                        "a planar face has more than one outer wire, so it cannot be drafted",
                    );
                }
                outer_seen = true;
            }
            wires.push(PlanarWire {
                outer: wire.outer,
                vertices,
            });
        }
        if !outer_seen {
            return unsupported("a planar face has no outer wire, so it cannot be drafted");
        }
        let mut face_normal = plane.frame().z();
        if !face.same_sense {
            face_normal = -face_normal;
        }
        let offset = face_normal.dot(plane.frame().origin());
        faces.push(PlanarFace {
            id: face_id,
            normal: face_normal,
            offset,
            wires,
            selected: selected.contains(&face_id),
        });
    }

    // New plane of every face.
    let neutral_offset = normal.dot(neutral_at);
    let mut new_planes: Vec<(Vec3, f64)> = Vec::with_capacity(faces.len());
    for face in &faces {
        if !face.selected {
            new_planes.push((face.normal, face.offset));
            continue;
        }
        let (new_normal, new_offset) = rotate_plane_about_neutral(
            face.id,
            face.normal,
            face.offset,
            normal,
            neutral_offset,
            pull,
            angle_deg,
        )?;
        new_planes.push((new_normal, new_offset));
    }

    // Face planes meeting at each used vertex.
    let mut incidents: HashMap<VertexId, Vec<usize>> = HashMap::new();
    for (face_index, face) in faces.iter().enumerate() {
        for wire in &face.wires {
            for &vertex in &wire.vertices {
                incidents.entry(vertex).or_default().push(face_index);
            }
        }
    }

    let mut low = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut high = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for vertex in base.vertices() {
        let p = vertex.point;
        low = Vec3::new(low.x.min(p.x), low.y.min(p.y), low.z.min(p.z));
        high = Vec3::new(high.x.max(p.x), high.y.max(p.y), high.z.max(p.z));
    }
    let scale = (high - low).norm().max(1.0);
    let plane_tolerance = 1e-7 * scale;
    let point_tolerance = 1e-9 * scale;
    let area_tolerance = 1e-12 * scale * scale;

    let mut new_positions: HashMap<VertexId, Vec3> = HashMap::with_capacity(incidents.len());
    for (&vertex_id, incident) in &incidents {
        if incident.len() < 3 {
            return unsupported(format!(
                "vertex {vertex_id} has fewer than three faces meeting at it, so the drafted \
                 planes do not pin its new position"
            ));
        }
        let mut solution: Option<Vec3> = None;
        'triples: for a in 0..incident.len() {
            for b in (a + 1)..incident.len() {
                for c in (b + 1)..incident.len() {
                    let (na, da) = new_planes[incident[a]];
                    let (nb, db) = new_planes[incident[b]];
                    let (nc, dc) = new_planes[incident[c]];
                    let determinant = na.dot(nb.cross(nc));
                    if determinant.abs() <= 1e-8 {
                        continue;
                    }
                    let point = (nb.cross(nc) * da + nc.cross(na) * db + na.cross(nb) * dc)
                        * (1.0 / determinant);
                    if point.is_finite() {
                        solution = Some(point);
                        break 'triples;
                    }
                }
            }
        }
        let Some(point) = solution else {
            if planes_span_three(incident, &new_planes) {
                return bad(format!(
                    "the faces meeting at vertex {vertex_id} do not meet in a single point after \
                     drafting; reduce the angle or move the neutral plane"
                ));
            }
            return unsupported(format!(
                "drafting a solid whose walls are split into coplanar faces (vertex {vertex_id} \
                 joins fewer than three distinct face planes) is not built yet; use a single-band \
                 loft or a shape without split coplanar walls"
            ));
        };
        for &face_index in incident {
            let (n, d) = new_planes[face_index];
            if (n.dot(point) - d).abs() > plane_tolerance {
                return bad(format!(
                    "the faces meeting at vertex {vertex_id} no longer meet in one point after \
                     drafting; reduce the angle or move the neutral plane"
                ));
            }
        }
        new_positions.insert(vertex_id, point);
    }

    // Check every face stays a non-degenerate planar region with its outward
    // normal, and every hole stays inside with the opposite winding.
    for (face_index, face) in faces.iter().enumerate() {
        let (new_normal, _) = new_planes[face_index];
        for wire in &face.wires {
            let points: Vec<Vec3> = wire
                .vertices
                .iter()
                .map(|vertex| new_positions[vertex])
                .collect();
            for index in 0..points.len() {
                let next = points[(index + 1) % points.len()];
                if points[index].distance(next) <= point_tolerance {
                    return bad(format!(
                        "the draft collapses an edge of face {} to zero length; reduce the \
                         angle or move the neutral plane",
                        face.id
                    ));
                }
            }
            let origin = points[0];
            let mut area = Vec3::ZERO;
            for index in 0..points.len() {
                let a = points[index] - origin;
                let b = points[(index + 1) % points.len()] - origin;
                area = area + a.cross(b);
            }
            area = area * 0.5;
            let signed = area.dot(new_normal);
            if wire.outer {
                if signed <= area_tolerance {
                    return bad(format!(
                        "the draft collapses or folds face {} over itself; reduce the angle or \
                         move the neutral plane",
                        face.id
                    ));
                }
            } else if signed >= -area_tolerance {
                return bad(format!(
                    "the draft collapses or folds the hole in face {} over itself; reduce the \
                     angle or move the neutral plane",
                    face.id
                ));
            }
            if area.cross(new_normal).norm() > 1e-5 * area.norm() + area_tolerance {
                return bad(format!(
                    "the drafted face {} is no longer planar; reduce the angle or move the \
                     neutral plane",
                    face.id
                ));
            }
        }
    }

    let mut builder = ShapeBuilder::new();
    let mut built_vertices: Vec<Option<VertexId>> = vec![None; base.vertices().len()];
    let mut old_vertices: Vec<VertexId> = incidents.keys().copied().collect();
    old_vertices.sort_unstable();
    for old in old_vertices {
        let point = new_positions[&old];
        built_vertices[old] = Some(builder.add_vertex(point));
    }

    let mut new_faces: Vec<FaceId> = Vec::with_capacity(faces.len());
    for (face_index, face) in faces.iter().enumerate() {
        let (new_normal, _) = new_planes[face_index];
        let mut ordered: Vec<&PlanarWire> = face.wires.iter().collect();
        ordered.sort_by_key(|wire| !wire.outer);
        let outer = ordered[0];
        let first_old = outer.vertices[0];
        let second_old = outer.vertices[1];
        let first = built_vertices[first_old].ok_or(ShapeError::BadDraft {
            detail: "a face corner was not placed when rebuilding the solid".to_string(),
        })?;
        let second = built_vertices[second_old].ok_or(ShapeError::BadDraft {
            detail: "a face corner was not placed when rebuilding the solid".to_string(),
        })?;
        let origin = builder.point_of(first);
        let second_point = builder.point_of(second);
        let frame = Frame::with_x(origin, new_normal, second_point - origin)?;
        let mut face_wires = Vec::with_capacity(ordered.len());
        let mut loops = Vec::with_capacity(ordered.len());
        for wire in ordered {
            let mut path: Vec<VertexId> = Vec::with_capacity(wire.vertices.len());
            for old in &wire.vertices {
                let Some(built) = built_vertices[*old] else {
                    return unsupported("a face corner was not placed when rebuilding the solid");
                };
                path.push(built);
            }
            let points: Vec<Vec3> = path.iter().map(|id| builder.point_of(*id)).collect();
            let p0 = points[0];
            let mut area = Vec3::ZERO;
            for index in 0..points.len() {
                let a = points[index] - p0;
                let b = points[(index + 1) % points.len()] - p0;
                area = area + a.cross(b);
            }
            let signed = area.dot(new_normal);
            if (signed > 0.0) != wire.outer {
                path.reverse();
            }
            let uv: Vec<(f64, f64)> = path
                .iter()
                .map(|id| {
                    let offset = builder.point_of(*id) - frame.origin();
                    (offset.dot(frame.x()), offset.dot(frame.y()))
                })
                .collect();
            let edges = line_loop(&mut builder, &path)?;
            face_wires.push(Wire {
                outer: wire.outer,
                kind: WireKind::Edges(edges),
            });
            loops.push(uv);
        }
        let domain = if face_wires.len() == 1 {
            FaceDomain::Polygon {
                points: loops.into_iter().next().unwrap_or_default(),
            }
        } else {
            FaceDomain::Trimmed { loops }
        };
        new_faces.push(builder.add_face(
            FaceSurface::Plane(Plane::new(frame)),
            domain,
            true,
            face_wires,
        ));
    }

    let mut shape = builder.finish();
    shape.add_solid(Shell { faces: new_faces }, SolidClass::General);
    crate::validate::validate(&shape).map_err(|error| ShapeError::BadDraft {
        detail: format!(
            "the drafted shape is not a valid closed solid ({error}); reduce the angle or move \
             the neutral plane"
        ),
    })?;
    Ok(shape)
}

/// Whether the planes meeting at a vertex span all three dimensions; a split
/// coplanar wall leaves only two distinct planes and cannot pin its corners.
fn planes_span_three(incident: &[usize], planes: &[(Vec3, f64)]) -> bool {
    for a in 0..incident.len() {
        for b in (a + 1)..incident.len() {
            let cross = planes[incident[a]].0.cross(planes[incident[b]].0);
            if cross.norm() <= 1e-8 {
                continue;
            }
            for &third in incident {
                if planes[third].0.dot(cross).abs() > 1e-8 {
                    return true;
                }
            }
        }
    }
    false
}

struct RevolveSegment {
    face: Option<FaceId>,
    selected: bool,
    points: [usize; 2],
}

fn point_id(points: &mut Vec<(f64, f64)>, point: (f64, f64), tolerance: f64) -> usize {
    for (index, existing) in points.iter().enumerate() {
        if (existing.0 - point.0).hypot(existing.1 - point.1) <= tolerance {
            return index;
        }
    }
    points.push(point);
    points.len() - 1
}

/// Draft a full-turn solid of revolution with coaxial cylindrical and conical
/// walls and planar caps perpendicular to its axis.
fn draft_revolve(
    base: &Shape,
    solid: &crate::shape::Solid,
    selected: &[FaceId],
    neutral_at: Vec3,
    normal: Vec3,
    pull: Vec3,
    angle_deg: f64,
) -> Result<Shape, ShapeError> {
    let shell_faces = &solid.outer.faces;
    let mut low = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut high = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for vertex in base.vertices() {
        let p = vertex.point;
        low = Vec3::new(low.x.min(p.x), low.y.min(p.y), low.z.min(p.z));
        high = Vec3::new(high.x.max(p.x), high.y.max(p.y), high.z.max(p.z));
    }
    let scale = (high - low).norm().max(1.0);
    let tolerance = 1e-7 * scale;

    let mut axis: Option<Vec3> = None;
    let mut axis_point = Vec3::ZERO;
    let mut radial_ref: Option<Vec3> = None;
    for &id in shell_faces {
        let face = base.face(id);
        let frame = match &face.surface {
            FaceSurface::Cylinder(cylinder) => *cylinder.frame(),
            FaceSurface::Cone(cone) => *cone.frame(),
            _ => continue,
        };
        let dir = frame.z().normalized().ok_or(ShapeError::DegenerateEdge)?;
        if let Some(existing) = axis {
            if 1.0 - dir.dot(existing).abs() > 1e-8 {
                return unsupported(
                    "drafting a revolved solid whose cylindrical and conical faces are not \
                     coaxial is not built yet",
                );
            }
            let offset = (frame.origin() - axis_point)
                - existing * (frame.origin() - axis_point).dot(existing);
            if offset.norm() > tolerance {
                return unsupported(
                    "drafting a revolved solid whose cylindrical and conical faces do not share \
                     one axis is not built yet",
                );
            }
        } else {
            axis = Some(dir);
            axis_point = frame.origin();
            let x = frame.x() - dir * frame.x().dot(dir);
            radial_ref = x.normalized();
        }
    }
    let Some(axis) = axis else {
        return unsupported("the revolved solid has no cylindrical or conical wall to draft");
    };
    let radial_ref = radial_ref.ok_or(ShapeError::DegenerateEdge)?;

    let alignment = axis.dot(normal).abs();
    if 1.0 - alignment > 1e-8 {
        return unsupported(
            "drafting a revolved face requires the neutral plane to be perpendicular to the \
             solid's axis",
        );
    }
    let along = pull.dot(axis);
    let across = (pull - axis * along).norm();
    if along.abs() <= 1e-9 {
        return bad(
            "the pull direction is perpendicular to the revolve axis (parallel to its rim), \
             so the lateral face cannot be drafted; pull along the axis",
        );
    }
    if across > 1e-7 {
        return unsupported(
            "drafting a revolved face with a pull direction that is not along its axis is not \
             built yet; pull along the axis",
        );
    }

    let mut points: Vec<(f64, f64)> = Vec::new();
    let mut segments: Vec<RevolveSegment> = Vec::new();
    for &face_id in shell_faces {
        let face = base.face(face_id);
        let is_selected = selected.contains(&face_id);
        match &face.surface {
            FaceSurface::Cylinder(cylinder) => {
                let (u0, u1, v0, v1) = match face.domain {
                    FaceDomain::Rectangle { u0, u1, v0, v1 } => (u0, u1, v0, v1),
                    _ => {
                        return unsupported(
                            "drafting a cylindrical or conical face that is trimmed or partial \
                             is not built yet; only a full turn of revolution is drafted",
                        );
                    }
                };
                if (u1 - u0 - TAU).abs() > 1e-6 || u0.abs() > 1e-6 || v1 <= v0 {
                    return unsupported(
                        "drafting a partial cylindrical face (an arc) is not built yet; only a \
                         full turn of revolution is drafted",
                    );
                }
                let p0 = cylinder.point(0.0, v0)?;
                let p1 = cylinder.point(0.0, v1)?;
                let to_rz = |p: Vec3| {
                    let offset = p - axis_point;
                    let z = offset.dot(axis);
                    let r = (offset - axis * z).norm();
                    (r, z)
                };
                let a = to_rz(p0);
                let b = to_rz(p1);
                let ia = point_id(&mut points, a, tolerance);
                let ib = point_id(&mut points, b, tolerance);
                if ia == ib || (a.0 - b.0).hypot(a.1 - b.1) <= tolerance {
                    return unsupported("a revolved face has zero length; it cannot be drafted");
                }
                segments.push(RevolveSegment {
                    face: Some(face_id),
                    selected: is_selected,
                    points: [ia, ib],
                });
            }
            FaceSurface::Cone(cone) => {
                let (u0, u1, v0, v1) = match face.domain {
                    FaceDomain::Rectangle { u0, u1, v0, v1 } => (u0, u1, v0, v1),
                    _ => {
                        return unsupported(
                            "drafting a cylindrical or conical face that is trimmed or partial \
                             is not built yet; only a full turn of revolution is drafted",
                        );
                    }
                };
                if (u1 - u0 - TAU).abs() > 1e-6 || u0.abs() > 1e-6 || v1 <= v0 {
                    return unsupported(
                        "drafting a partial conical face (an arc) is not built yet; only a full \
                         turn of revolution is drafted",
                    );
                }
                let p0 = cone.point(0.0, v0)?;
                let p1 = cone.point(0.0, v1)?;
                let to_rz = |p: Vec3| {
                    let offset = p - axis_point;
                    let z = offset.dot(axis);
                    let r = (offset - axis * z).norm();
                    (r, z)
                };
                let a = to_rz(p0);
                let b = to_rz(p1);
                let ia = point_id(&mut points, a, tolerance);
                let ib = point_id(&mut points, b, tolerance);
                if ia == ib || (a.0 - b.0).hypot(a.1 - b.1) <= tolerance {
                    return unsupported("a revolved face has zero length; it cannot be drafted");
                }
                segments.push(RevolveSegment {
                    face: Some(face_id),
                    selected: is_selected,
                    points: [ia, ib],
                });
            }
            FaceSurface::Plane(plane) => {
                let plane_normal = plane.frame().z();
                if 1.0 - plane_normal.dot(axis).abs() > 1e-8 {
                    return unsupported(
                        "drafting a revolved solid with a planar face that is not perpendicular \
                         to its axis is not built yet",
                    );
                }
                let z = (plane.frame().origin() - axis_point).dot(axis);
                let (inner, outer) = match face.domain {
                    FaceDomain::Disk { radius } => (0.0, radius),
                    FaceDomain::Annulus { inner, outer } => (inner, outer),
                    _ => {
                        return unsupported(
                            "drafting a revolved solid whose planar faces are trimmed by \
                             non-circular boundaries is not built yet",
                        );
                    }
                };
                let a = (inner, z);
                let b = (outer, z);
                let ia = point_id(&mut points, a, tolerance);
                let ib = point_id(&mut points, b, tolerance);
                if ia == ib || (outer - inner).abs() <= tolerance {
                    return unsupported("a revolved planar face has zero radial length");
                }
                segments.push(RevolveSegment {
                    face: Some(face_id),
                    selected: is_selected,
                    points: [ia, ib],
                });
            }
            _ => {
                return unsupported(
                    "drafting a revolved solid with this face kind is not built yet",
                );
            }
        }
    }

    // Every meridian vertex joins two profile segments. A vertex on the axis
    // (radius zero) is closed by an implicit axis segment that sweeps no face.
    let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); points.len()];
    let mut axis_ends: Vec<usize> = Vec::new();
    for (index, segment) in segments.iter().enumerate() {
        adjacency[segment.points[0]].push(index);
        adjacency[segment.points[1]].push(index);
    }
    for (index, joins) in adjacency.iter().enumerate() {
        if joins.len() == 2 {
            continue;
        }
        if joins.len() == 1 && points[index].0.abs() <= tolerance {
            axis_ends.push(index);
            continue;
        }
        return unsupported(format!(
            "the revolved solid's meridian profile is not a simple closed loop (corner \
             {index} joins {} faces); drafting it is not built yet",
            joins.len()
        ));
    }
    if axis_ends.len() == 2 {
        let virtual_index = segments.len();
        segments.push(RevolveSegment {
            face: None,
            selected: false,
            points: [axis_ends[0], axis_ends[1]],
        });
        adjacency[axis_ends[0]].push(virtual_index);
        adjacency[axis_ends[1]].push(virtual_index);
    } else if !axis_ends.is_empty() {
        return unsupported(format!(
            "the revolved solid's meridian profile has {} corners on its axis; drafting it \
             is not built yet",
            axis_ends.len()
        ));
    }

    let count = segments.len();
    let mut order: Vec<(usize, usize, usize)> = Vec::with_capacity(count);
    let mut used = vec![false; count];
    let start_point = segments[0].points[0];
    let mut current_point = start_point;
    let mut current_segment = 0usize;
    for _ in 0..count {
        if used[current_segment] {
            return unsupported(
                "the revolved solid's meridian profile is broken; it cannot be drafted",
            );
        }
        used[current_segment] = true;
        let segment = &segments[current_segment];
        let from = current_point;
        let to = if segment.points[0] == from {
            segment.points[1]
        } else {
            segment.points[0]
        };
        order.push((current_segment, from, to));
        current_point = to;
        if current_point == start_point {
            if used.iter().any(|flag| !flag) {
                return unsupported(
                    "the revolved solid's meridian profile has more than one loop; drafting it \
                     is not built yet",
                );
            }
            break;
        }
        let joins = &adjacency[current_point];
        current_segment = if joins[0] == current_segment {
            joins[1]
        } else {
            joins[0]
        };
    }
    if order.len() != count {
        return unsupported(
            "the revolved solid's meridian profile has more than one loop; drafting it is not \
             built yet",
        );
    }

    let loop_points: Vec<(f64, f64)> = order.iter().map(|item| points[item.1]).collect();
    let mut area2 = 0.0;
    for index in 0..count {
        let a = loop_points[index];
        let b = loop_points[(index + 1) % count];
        area2 += a.0 * b.1 - b.0 * a.1;
    }
    if !area2.is_finite() || area2.abs() <= 1e-12 * scale * scale {
        return unsupported("the revolved solid has a degenerate meridian profile");
    }
    let orientation = if area2 > 0.0 { 1.0 } else { -1.0 };

    let neutral_offset = normal.dot(neutral_at);
    let mut new_lines: Vec<(f64, f64, f64)> = Vec::with_capacity(count);
    for (index, item) in order.iter().enumerate() {
        let face = segments[item.0].face;
        let selected = segments[item.0].selected;
        let a = loop_points[index];
        let b = loop_points[(index + 1) % count];
        let dr = b.0 - a.0;
        let dz = b.1 - a.1;
        let length = dr.hypot(dz);
        let Some(face_id) = face else {
            // The implicit axis segment stays on the axis.
            new_lines.push((1.0, 0.0, 0.0));
            continue;
        };
        if length <= 1e-12 * scale {
            return unsupported("a revolved face has zero height; it cannot be drafted");
        }
        let nr = orientation * dz / length;
        let nz = -orientation * dr / length;
        let d = nr * a.0 + nz * a.1;
        if !selected {
            new_lines.push((nr, nz, d));
            continue;
        }
        let face_normal = radial_ref * nr + axis * nz;
        let point_a = axis_point + radial_ref * a.0 + axis * a.1;
        let face_offset = face_normal.dot(point_a);
        let (new_normal, new_offset) = rotate_plane_about_neutral(
            face_id,
            face_normal,
            face_offset,
            normal,
            neutral_offset,
            pull,
            angle_deg,
        )?;
        let new_nr = new_normal.dot(radial_ref);
        let new_nz = new_normal.dot(axis);
        let new_d = new_offset - new_normal.dot(axis_point);
        new_lines.push((new_nr, new_nz, new_d));
    }

    let mut new_points: Vec<(f64, f64)> = Vec::with_capacity(count);
    let mut radial_fold = false;
    for index in 0..count {
        let (n1r, n1z, d1) = new_lines[(index + count - 1) % count];
        let (n2r, n2z, d2) = new_lines[index];
        let determinant = n1r * n2z - n1z * n2r;
        if determinant.abs() <= 1e-10 {
            return bad(
                "two faces meeting at a corner of the revolved profile become parallel after \
                 drafting; reduce the angle or move the neutral plane",
            );
        }
        let r = (d1 * n2z - n1z * d2) / determinant;
        let z = (n1r * d2 - d1 * n2r) / determinant;
        if !r.is_finite() || !z.is_finite() {
            return bad(
                "the draft puts a corner of the revolved profile at infinity; reduce the angle \
                 or move the neutral plane",
            );
        }
        if r < -1e-7 * scale {
            radial_fold = true;
        }
        new_points.push((r.max(0.0), z));
    }
    if radial_fold {
        return bad(
            "the draft folds the revolved profile past the axis; reduce the angle or move the \
             neutral plane",
        );
    }
    let mut new_area2 = 0.0;
    for index in 0..count {
        let a = new_points[index];
        let b = new_points[(index + 1) % count];
        let dr = b.0 - a.0;
        let dz = b.1 - a.1;
        let length = dr.hypot(dz);
        let real_face = segments[order[index].0].face.is_some();
        if real_face && length <= 1e-9 * scale {
            return bad(
                "the draft collapses a face of the revolved solid to zero height; reduce the \
                 angle or move the neutral plane",
            );
        }
        let (nr, nz, _) = new_lines[index];
        if real_face && orientation * (nr * dz - nz * dr) <= 1e-9 * scale {
            return bad(
                "the draft folds a face of the revolved solid over itself; reduce the angle \
                 or move the neutral plane",
            );
        }
        new_area2 += a.0 * b.1 - b.0 * a.1;
    }
    if new_area2 * orientation <= 1e-12 * scale * scale {
        return bad(
            "the draft collapses the revolved profile; reduce the angle or move the neutral \
             plane",
        );
    }

    let polygon: Vec<Vec3> = new_points
        .iter()
        .map(|&(r, z)| axis_point + axis * z + radial_ref * r)
        .collect();
    let result = crate::sweeps::make_revolve(&polygon, axis_point, axis, 360.0)?;
    crate::validate::validate(&result).map_err(|error| ShapeError::BadDraft {
        detail: format!(
            "the drafted revolved solid is not a valid closed solid ({error}); reduce the \
             angle or move the neutral plane"
        ),
    })?;
    Ok(result)
}

#[derive(Clone)]
enum MixedWire {
    Lines {
        outer: bool,
        vertices: Vec<VertexId>,
    },
    Circle {
        outer: bool,
        edge: EdgeId,
    },
}

struct MixedPlanarFace {
    id: FaceId,
    normal: Vec3,
    offset: f64,
    wires: Vec<MixedWire>,
    selected: bool,
}

struct MixedCurvedFace {
    same_sense: bool,
    frame: Frame,
    circles: [EdgeId; 2],
}

struct MixedCircle {
    edge: EdgeId,
    frame: Frame,
    first: f64,
    last: f64,
    new_radius: f64,
}

/// Draft a prism whose planar walls surround circular holes: the planar faces
/// are rebuilt from rotated planes and every full-turn coaxial cylindrical
/// hole wall becomes an exact cone, sharing re-cut circular edges with the
/// caps.
fn draft_mixed(
    base: &Shape,
    solid: &crate::shape::Solid,
    selected: &[FaceId],
    neutral_at: Vec3,
    normal: Vec3,
    pull: Vec3,
    angle_deg: f64,
) -> Result<Shape, ShapeError> {
    let shell_faces = &solid.outer.faces;
    let mut low = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut high = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for vertex in base.vertices() {
        let p = vertex.point;
        low = Vec3::new(low.x.min(p.x), low.y.min(p.y), low.z.min(p.z));
        high = Vec3::new(high.x.max(p.x), high.y.max(p.y), high.z.max(p.z));
    }
    let scale = (high - low).norm().max(1.0);
    let tolerance = 1e-7 * scale;
    let plane_tolerance = 1e-7 * scale;

    let mut axis: Option<Vec3> = None;
    for &id in shell_faces {
        let face = base.face(id);
        let frame = match &face.surface {
            FaceSurface::Cylinder(cylinder) => *cylinder.frame(),
            FaceSurface::Cone(cone) => *cone.frame(),
            _ => continue,
        };
        let dir = frame.z().normalized().ok_or(ShapeError::DegenerateEdge)?;
        if let Some(existing) = axis {
            if 1.0 - dir.dot(existing).abs() > 1e-8 {
                return unsupported(
                    "drafting a shape whose circular holes do not share one axis direction is \
                     not built yet",
                );
            }
        } else {
            axis = Some(dir);
        }
    }
    let Some(axis) = axis else {
        return unsupported("the shape with circular holes has no cylindrical wall to draft");
    };
    if 1.0 - axis.dot(normal).abs() > 1e-8 {
        return unsupported(
            "drafting circular holes requires the neutral plane to be perpendicular to the \
             hole axes",
        );
    }
    let along = pull.dot(axis);
    let across = (pull - axis * along).norm();
    if along.abs() <= 1e-9 {
        return bad(
            "the pull direction is perpendicular to the hole axis, so the circular hole wall \
             cannot be drafted; pull along the axis",
        );
    }
    if across > 1e-7 {
        return unsupported(
            "drafting circular holes with a pull direction that is not along their axis is not \
             built yet; pull along the axis",
        );
    }

    let mut planar_faces: Vec<MixedPlanarFace> = Vec::new();
    let mut curved_raw: Vec<MixedCurvedRaw> = Vec::new();
    let mut circles: HashMap<EdgeId, MixedCircle> = HashMap::new();
    let mut circle_owner: HashMap<EdgeId, usize> = HashMap::new();

    // Collect the circular boundary edges of the curved hole walls first, so
    // the planar caps can find the same shared edges when they are parsed.
    for &face_id in shell_faces {
        let face = base.face(face_id);
        match &face.surface {
            FaceSurface::Cylinder(cylinder) => {
                let frame = *cylinder.frame();
                let half_angle = 0.0;
                let mut processed = collect_mixed_curved(
                    base,
                    face_id,
                    face,
                    &frame,
                    axis,
                    &mut circles,
                    &mut circle_owner,
                )?;
                processed.half_angle = half_angle;
                curved_raw.push(processed);
            }
            FaceSurface::Cone(cone) => {
                let frame = *cone.frame();
                let (_, half_angle) = cone.shape();
                let mut processed = collect_mixed_curved(
                    base,
                    face_id,
                    face,
                    &frame,
                    axis,
                    &mut circles,
                    &mut circle_owner,
                )?;
                processed.half_angle = half_angle;
                curved_raw.push(processed);
            }
            FaceSurface::Plane(_) => {}
            _ => {
                return unsupported("drafting this shape with its curved faces is not built yet");
            }
        }
    }

    for &face_id in shell_faces {
        let face = base.face(face_id);
        match &face.surface {
            FaceSurface::Plane(plane) => {
                let mut wires = Vec::with_capacity(face.wires.len());
                let mut outer_seen = false;
                for wire in &face.wires {
                    let WireKind::Edges(oriented) = &wire.kind else {
                        return unsupported(
                            "drafting a planar face with a point boundary is not built yet",
                        );
                    };
                    let has_circle = oriented
                        .iter()
                        .any(|item| matches!(base.edge(item.edge).curve, EdgeCurve::Circle(_)));
                    let has_line = oriented
                        .iter()
                        .any(|item| matches!(base.edge(item.edge).curve, EdgeCurve::Line(_)));
                    if has_circle && has_line {
                        return unsupported(
                            "drafting a planar face whose wire mixes straight edges and arcs \
                             is not built yet",
                        );
                    }
                    if has_circle {
                        if oriented.len() != 1 {
                            return unsupported(
                                "drafting a planar face whose boundary has several arcs is not \
                                 built yet",
                            );
                        }
                        let item = oriented[0];
                        let edge = base.edge(item.edge);
                        let EdgeCurve::Circle(_) = edge.curve else {
                            return unsupported("a planar face has an unsupported curved edge");
                        };
                        if (edge.last - edge.first - TAU).abs() > 1e-6 || edge.start != edge.end {
                            return unsupported(
                                "drafting a planar face with a partial circular edge (an arc) \
                                 is not built yet",
                            );
                        }
                        if !circles.contains_key(&item.edge) {
                            return unsupported(
                                "drafting a planar face with a circular edge that is not shared \
                                 with a cylindrical hole wall is not built yet",
                            );
                        }
                        if wire.outer {
                            return unsupported(
                                "drafting a planar face whose outer boundary is a circle is not \
                                 built yet",
                            );
                        }
                        wires.push(MixedWire::Circle {
                            outer: false,
                            edge: item.edge,
                        });
                        continue;
                    }
                    let mut vertices = Vec::with_capacity(oriented.len());
                    let mut previous_end: Option<VertexId> = None;
                    for item in oriented {
                        let edge = base.edge(item.edge);
                        let (start, end) = if item.forward {
                            (edge.start, edge.end)
                        } else {
                            (edge.end, edge.start)
                        };
                        if let Some(prev) = previous_end {
                            if prev != start {
                                return unsupported("a face wire is broken; it cannot be drafted");
                            }
                        }
                        vertices.push(start);
                        previous_end = Some(end);
                    }
                    if vertices.is_empty() || previous_end != vertices.first().copied() {
                        return unsupported("a face wire does not close; it cannot be drafted");
                    }
                    if vertices.len() < 3 {
                        return unsupported(
                            "a planar face needs at least three corners to be drafted",
                        );
                    }
                    if wire.outer {
                        if outer_seen {
                            return unsupported(
                                "a planar face has more than one outer wire, so it cannot be \
                                 drafted",
                            );
                        }
                        outer_seen = true;
                    }
                    wires.push(MixedWire::Lines {
                        outer: wire.outer,
                        vertices,
                    });
                }
                if !outer_seen {
                    return unsupported("a planar face has no outer wire, so it cannot be drafted");
                }
                let mut face_normal = plane.frame().z();
                if !face.same_sense {
                    face_normal = -face_normal;
                }
                let offset = face_normal.dot(plane.frame().origin());
                planar_faces.push(MixedPlanarFace {
                    id: face_id,
                    normal: face_normal,
                    offset,
                    wires,
                    selected: selected.contains(&face_id),
                });
            }
            FaceSurface::Cylinder(_) | FaceSurface::Cone(_) => {}
            _ => {
                return unsupported("drafting this shape with its curved faces is not built yet");
            }
        }
    }

    // Plane of every planar face after drafting.
    let neutral_offset = normal.dot(neutral_at);
    let mut new_planes: Vec<(Vec3, f64)> = Vec::with_capacity(planar_faces.len());
    for face in &planar_faces {
        if !face.selected {
            new_planes.push((face.normal, face.offset));
            continue;
        }
        let (new_normal, new_offset) = rotate_plane_about_neutral(
            face.id,
            face.normal,
            face.offset,
            normal,
            neutral_offset,
            pull,
            angle_deg,
        )?;
        new_planes.push((new_normal, new_offset));
    }

    // Rotate each curved hole wall into a coaxial cone (or keep its cylinder)
    // and record the new radius at each of its two circles.
    let mut curved_faces: Vec<MixedCurvedFace> = Vec::with_capacity(curved_raw.len());
    for MixedCurvedRaw {
        face_id,
        same_sense,
        frame,
        half_angle,
        circle_ids,
        old_radii,
    } in curved_raw
    {
        let axis_dir = frame.z().normalized().ok_or(ShapeError::DegenerateEdge)?;
        let frame_x = frame.x() - axis_dir * frame.x().dot(axis_dir);
        let Some(frame_x) = frame_x.normalized() else {
            return Err(ShapeError::DegenerateEdge);
        };
        let (t0, t1) = {
            let c0 = &circles[&circle_ids[0]];
            let c1 = &circles[&circle_ids[1]];
            (
                circle_level(&c0.frame, &frame, axis_dir),
                circle_level(&c1.frame, &frame, axis_dir),
            )
        };
        let t_values = [t0, t1];
        let mut new_radii = old_radii;
        if selected.contains(&face_id) {
            let mut natural = frame_x * half_angle.cos() - axis_dir * half_angle.sin();
            if !same_sense {
                natural = -natural;
            }
            let face_normal = natural.normalized().ok_or(ShapeError::DegenerateEdge)?;
            let point = frame.origin() + frame_x * old_radii[0] + axis_dir * t0;
            let face_offset = face_normal.dot(point);
            let (new_normal, new_offset) = rotate_plane_about_neutral(
                face_id,
                face_normal,
                face_offset,
                normal,
                neutral_offset,
                pull,
                angle_deg,
            )?;
            let across_azimuth = new_normal.dot(frame.x() * 0.0 + frame.y());
            if across_azimuth.abs() > 1e-6 {
                return unsupported(
                    "drafting a circular hole wall did not stay axisymmetric for this pull \
                     direction",
                );
            }
            let nr = new_normal.dot(frame_x);
            let nz = new_normal.dot(axis_dir);
            let c = new_offset - new_normal.dot(frame.origin());
            if nr.abs() <= 1e-9 {
                return bad(
                    "the draft turns a circular hole wall parallel to its axis; reduce the \
                     angle or move the neutral plane",
                );
            }
            for (slot, &t) in t_values.iter().enumerate() {
                let radius = (c - nz * t) / nr;
                if !radius.is_finite() || radius <= 1e-9 * scale {
                    return bad(
                        "the draft collapses a circular hole to zero or negative radius; \
                         reduce the angle or move the neutral plane",
                    );
                }
                new_radii[slot] = radius;
            }
        }
        for (slot, &circle_id) in circle_ids.iter().enumerate() {
            if let Some(entry) = circles.get_mut(&circle_id) {
                if let Some(owner) = circle_owner.get(&circle_id) {
                    if *owner != face_id {
                        return unsupported(
                            "a circular edge is shared by two curved walls; drafting it is not \
                             built yet",
                        );
                    }
                }
                entry.new_radius = new_radii[slot];
            }
        }
        curved_faces.push(MixedCurvedFace {
            same_sense,
            frame,
            circles: circle_ids,
        });
    }

    // Linear corners: the vertices of planar faces joined by straight edges.
    let mut incidents: HashMap<VertexId, Vec<usize>> = HashMap::new();
    for (face_index, face) in planar_faces.iter().enumerate() {
        for wire in &face.wires {
            if let MixedWire::Lines { vertices, .. } = wire {
                for &vertex in vertices {
                    incidents.entry(vertex).or_default().push(face_index);
                }
            }
        }
    }
    let mut new_positions: HashMap<VertexId, Vec3> = HashMap::with_capacity(incidents.len());
    for (&vertex_id, incident) in &incidents {
        if incident.len() < 3 {
            return unsupported(format!(
                "vertex {vertex_id} has fewer than three faces meeting at it, so the drafted \
                 planes do not pin its new position"
            ));
        }
        let mut solution: Option<Vec3> = None;
        'triples: for a in 0..incident.len() {
            for b in (a + 1)..incident.len() {
                for c in (b + 1)..incident.len() {
                    let (na, da) = new_planes[incident[a]];
                    let (nb, db) = new_planes[incident[b]];
                    let (nc, dc) = new_planes[incident[c]];
                    let determinant = na.dot(nb.cross(nc));
                    if determinant.abs() <= 1e-8 {
                        continue;
                    }
                    let point = (nb.cross(nc) * da + nc.cross(na) * db + na.cross(nb) * dc)
                        * (1.0 / determinant);
                    if point.is_finite() {
                        solution = Some(point);
                        break 'triples;
                    }
                }
            }
        }
        let Some(point) = solution else {
            if planes_span_three(incident, &new_planes) {
                return bad(format!(
                    "the faces meeting at vertex {vertex_id} do not meet in a single point after \
                     drafting; reduce the angle or move the neutral plane"
                ));
            }
            return unsupported(format!(
                "drafting a solid whose walls are split into coplanar faces (vertex {vertex_id} \
                 joins fewer than three distinct face planes) is not built yet; use a single-band \
                 loft or a shape without split coplanar walls"
            ));
        };
        for &face_index in incident {
            let (n, d) = new_planes[face_index];
            if (n.dot(point) - d).abs() > plane_tolerance {
                return bad(format!(
                    "the faces meeting at vertex {vertex_id} no longer meet in one point after \
                     drafting; reduce the angle or move the neutral plane"
                ));
            }
        }
        new_positions.insert(vertex_id, point);
    }

    let mut builder = ShapeBuilder::new();
    let mut built_vertices: Vec<Option<VertexId>> = vec![None; base.vertices().len()];
    let mut old_vertices: Vec<VertexId> = incidents.keys().copied().collect();
    old_vertices.sort_unstable();
    for old in old_vertices {
        let point = new_positions[&old];
        built_vertices[old] = Some(builder.add_vertex(point));
    }

    // Build every shared circular edge once at its new radius.
    let mut circle_ids: Vec<EdgeId> = circles.keys().copied().collect();
    circle_ids.sort_unstable();
    let mut built_circle_edges: HashMap<EdgeId, (EdgeId, VertexId)> = HashMap::new();
    for old_edge in circle_ids {
        let entry = circles
            .get_mut(&old_edge)
            .ok_or(ShapeError::DegenerateEdge)?;
        let circle = Circle::new(entry.frame, entry.new_radius)?;
        let point = circle.point(entry.first)?;
        let vertex = builder.add_vertex(point);
        let edge = builder.add_edge(
            EdgeCurve::Circle(circle),
            entry.first,
            entry.last,
            vertex,
            vertex,
        );
        built_circle_edges.insert(old_edge, (edge, vertex));
    }

    let mut new_faces: Vec<FaceId> = Vec::with_capacity(shell_faces.len());
    for (face_index, face) in planar_faces.iter().enumerate() {
        let (new_normal, _) = new_planes[face_index];
        let mut ordered: Vec<&MixedWire> = face.wires.iter().collect();
        ordered.sort_by_key(|wire| match wire {
            MixedWire::Lines { outer, .. } | MixedWire::Circle { outer, .. } => !*outer,
        });
        let MixedWire::Lines { vertices, .. } = ordered[0] else {
            return unsupported("a planar face with a circular outer wire cannot be drafted");
        };
        let first = built_vertices[vertices[0]].ok_or(ShapeError::BadDraft {
            detail: "a face corner was not placed when rebuilding the solid".to_string(),
        })?;
        let second = built_vertices[vertices[1]].ok_or(ShapeError::BadDraft {
            detail: "a face corner was not placed when rebuilding the solid".to_string(),
        })?;
        let origin = builder.point_of(first);
        let second_point = builder.point_of(second);
        let frame = Frame::with_x(origin, new_normal, second_point - origin)?;
        let mut face_wires = Vec::with_capacity(ordered.len());
        let mut loops = Vec::with_capacity(ordered.len());
        for wire in ordered {
            match wire {
                MixedWire::Lines { outer, vertices } => {
                    let mut path: Vec<VertexId> = Vec::with_capacity(vertices.len());
                    for old in vertices {
                        let Some(built) = built_vertices[*old] else {
                            return unsupported(
                                "a face corner was not placed when rebuilding the solid",
                            );
                        };
                        path.push(built);
                    }
                    let points: Vec<Vec3> = path.iter().map(|id| builder.point_of(*id)).collect();
                    let p0 = points[0];
                    let mut area = Vec3::ZERO;
                    for index in 0..points.len() {
                        let a = points[index] - p0;
                        let b = points[(index + 1) % points.len()] - p0;
                        area = area + a.cross(b);
                    }
                    let signed = area.dot(new_normal);
                    if (signed > 0.0) != *outer {
                        path.reverse();
                    }
                    let uv: Vec<(f64, f64)> = path
                        .iter()
                        .map(|id| {
                            let offset = builder.point_of(*id) - frame.origin();
                            (offset.dot(frame.x()), offset.dot(frame.y()))
                        })
                        .collect();
                    let edges = line_loop(&mut builder, &path)?;
                    face_wires.push(Wire {
                        outer: *outer,
                        kind: WireKind::Edges(edges),
                    });
                    loops.push(uv);
                }
                MixedWire::Circle { outer, edge } => {
                    let Some(&(built_edge, _)) = built_circle_edges.get(edge) else {
                        return unsupported("a circular hole edge was not rebuilt");
                    };
                    let entry = &circles[edge];
                    let circle = Circle::new(entry.frame, entry.new_radius)?;
                    let forward = entry.frame.z().dot(new_normal) < 0.0;
                    let (t0, t1) = if forward {
                        (entry.first, entry.last)
                    } else {
                        (entry.last, entry.first)
                    };
                    let samples = 512usize;
                    let mut uv = Vec::with_capacity(samples);
                    for step in 0..samples {
                        let t = t0 + (t1 - t0) * step as f64 / samples as f64;
                        let point = circle.point(t)?;
                        let offset = point - frame.origin();
                        uv.push((offset.dot(frame.x()), offset.dot(frame.y())));
                    }
                    let mut area = 0.0;
                    for index in 0..uv.len() {
                        let a = uv[index];
                        let b = uv[(index + 1) % uv.len()];
                        area += a.0 * b.1 - b.0 * a.1;
                    }
                    let want_positive = *outer;
                    if (area > 0.0) != want_positive {
                        uv.reverse();
                    }
                    face_wires.push(Wire {
                        outer: *outer,
                        kind: WireKind::Edges(vec![OrientedEdge {
                            edge: built_edge,
                            forward,
                        }]),
                    });
                    loops.push(uv);
                }
            }
        }
        let domain = if face_wires.len() == 1 {
            FaceDomain::Polygon {
                points: loops.into_iter().next().unwrap_or_default(),
            }
        } else {
            FaceDomain::Trimmed { loops }
        };
        new_faces.push(builder.add_face(
            FaceSurface::Plane(Plane::new(frame)),
            domain,
            true,
            face_wires,
        ));
    }

    for curved in &curved_faces {
        let axis_dir = curved
            .frame
            .z()
            .normalized()
            .ok_or(ShapeError::DegenerateEdge)?;
        let frame_x = curved.frame.x() - axis_dir * curved.frame.x().dot(axis_dir);
        let Some(frame_x) = frame_x.normalized() else {
            return Err(ShapeError::DegenerateEdge);
        };
        let entries: Vec<&MixedCircle> = curved
            .circles
            .iter()
            .map(|id| &circles[id])
            .collect::<Vec<_>>();
        let t0 = circle_level(&entries[0].frame, &curved.frame, axis_dir);
        let t1 = circle_level(&entries[1].frame, &curved.frame, axis_dir);
        let (low, high, t_low, t_high) = if t0 <= t1 {
            (entries[0], entries[1], t0, t1)
        } else {
            (entries[1], entries[0], t1, t0)
        };
        let r_low = low.new_radius;
        let r_high = high.new_radius;
        let dt = t_high - t_low;
        if dt <= tolerance {
            return unsupported(
                "a circular hole wall has zero height along its axis; it cannot be drafted",
            );
        }
        let bottom_center = curved.frame.origin() + axis_dir * t_low;
        let surface_frame = Frame::with_x(bottom_center, axis_dir, frame_x)?;
        let surface = if (r_high - r_low).abs() <= 1e-12 * scale {
            FaceSurface::Cylinder(Cylinder::new(surface_frame, r_low)?)
        } else {
            let half = (r_high - r_low).atan2(dt);
            FaceSurface::Cone(Cone::new(surface_frame, r_low, half)?)
        };
        let slant = dt.hypot(r_high - r_low);
        let bottom = &built_circle_edges[&low.edge];
        let top = &built_circle_edges[&high.edge];
        let forward_bottom = low.frame.z().dot(axis_dir) > 0.0;
        let forward_top = high.frame.z().dot(axis_dir) < 0.0;
        let seam = builder.line_walk(bottom.1, top.1)?;
        let mut wire = vec![
            OrientedEdge {
                edge: bottom.0,
                forward: forward_bottom,
            },
            seam,
            OrientedEdge {
                edge: top.0,
                forward: forward_top,
            },
            OrientedEdge {
                edge: seam.edge,
                forward: !seam.forward,
            },
        ];
        if !curved.same_sense {
            wire.reverse();
            for item in &mut wire {
                item.forward = !item.forward;
            }
        }
        new_faces.push(builder.add_face(
            surface,
            FaceDomain::Rectangle {
                u0: 0.0,
                u1: TAU,
                v0: 0.0,
                v1: slant,
            },
            curved.same_sense,
            vec![Wire {
                outer: true,
                kind: WireKind::Edges(wire),
            }],
        ));
    }

    let mut shape = builder.finish();
    shape.add_solid(Shell { faces: new_faces }, SolidClass::General);
    crate::validate::validate(&shape).map_err(|error| ShapeError::BadDraft {
        detail: format!(
            "the drafted shape is not a valid closed solid ({error}); reduce the angle or move \
             the neutral plane"
        ),
    })?;
    Ok(shape)
}

#[allow(clippy::too_many_arguments)]
struct MixedCurvedRaw {
    face_id: FaceId,
    same_sense: bool,
    frame: Frame,
    half_angle: f64,
    circle_ids: [EdgeId; 2],
    old_radii: [f64; 2],
}

fn collect_mixed_curved(
    base: &Shape,
    face_id: FaceId,
    face: &crate::shape::Face,
    frame: &Frame,
    axis: Vec3,
    circles: &mut HashMap<EdgeId, MixedCircle>,
    circle_owner: &mut HashMap<EdgeId, usize>,
) -> Result<MixedCurvedRaw, ShapeError> {
    let mut found: Vec<EdgeId> = Vec::new();
    for wire in &face.wires {
        let WireKind::Edges(edges) = &wire.kind else {
            return unsupported(
                "drafting a circular hole wall with a point boundary is not built yet",
            );
        };
        for item in edges {
            let edge = base.edge(item.edge);
            if let EdgeCurve::Circle(circle) = &edge.curve {
                if !found.contains(&item.edge) {
                    if (edge.last - edge.first - TAU).abs() > 1e-6 || edge.start != edge.end {
                        return unsupported(
                            "drafting a partial cylindrical face (an arc) is not built yet",
                        );
                    }
                    let center = circle.frame().origin();
                    let axis_dir = frame.z().normalized().ok_or(ShapeError::DegenerateEdge)?;
                    let offset = center - frame.origin();
                    let along = offset.dot(axis_dir);
                    let radial = (offset - axis_dir * along).norm();
                    if radial > 1e-7 * (1.0 + center.norm()) {
                        return unsupported(
                            "drafting a circular hole wall whose boundary circle is not \
                             centered on its axis is not built yet",
                        );
                    }
                    let rad = circle.frame().x() - axis_dir * circle.frame().x().dot(axis_dir);
                    if let Some(first) = found.first() {
                        // The seam needs both boundary circles at the same azimuth.
                        let _ = first;
                    }
                    let _ = rad;
                    let owner = circle_owner.get(&item.edge).copied();
                    if let Some(owner) = owner {
                        if owner != face_id {
                            return unsupported(
                                "a circular edge is shared by two curved walls; drafting it is \
                                 not built yet",
                            );
                        }
                    } else {
                        circle_owner.insert(item.edge, face_id);
                        circles.insert(
                            item.edge,
                            MixedCircle {
                                edge: item.edge,
                                frame: *circle.frame(),
                                first: edge.first,
                                last: edge.last,
                                new_radius: circle.radius(),
                            },
                        );
                    }
                    found.push(item.edge);
                }
            } else if !matches!(edge.curve, EdgeCurve::Line(_)) {
                return unsupported(
                    "drafting a circular hole wall trimmed by a non-circular edge is not built \
                     yet",
                );
            }
        }
    }
    if found.len() != 2 {
        return unsupported(format!(
            "drafting a cylindrical wall with {} boundary circles is not built yet; only a \
             full circular hole wall with two circles is drafted",
            found.len()
        ));
    }
    // Sort the two circles by axial coordinate along the face's own frame.
    let axis_dir = frame.z().normalized().ok_or(ShapeError::DegenerateEdge)?;
    let t_of = |id: &EdgeId| -> f64 {
        let c = circles[id].frame.origin();
        (c - frame.origin()).dot(axis_dir)
    };
    let (first, second) = (found[0], found[1]);
    let (ids, radii) = if t_of(&first) <= t_of(&second) {
        (
            [first, second],
            [circles[&first].new_radius, circles[&second].new_radius],
        )
    } else {
        (
            [second, first],
            [circles[&second].new_radius, circles[&first].new_radius],
        )
    };
    // The two boundary circles must use the same radial direction for the seam.
    let radial_a = circles[&ids[0]].frame.x() - axis_dir * circles[&ids[0]].frame.x().dot(axis_dir);
    let radial_b = circles[&ids[1]].frame.x() - axis_dir * circles[&ids[1]].frame.x().dot(axis_dir);
    let Some(radial_a) = radial_a.normalized() else {
        return unsupported("a circular hole boundary has no radial direction");
    };
    let Some(radial_b) = radial_b.normalized() else {
        return unsupported("a circular hole boundary has no radial direction");
    };
    if (radial_a - radial_b).norm() > 1e-6 {
        return unsupported(
            "drafting a cylindrical hole wall whose two boundary circles start at different \
             azimuths is not built yet",
        );
    }
    let _ = axis;
    let _ = base;
    Ok(MixedCurvedRaw {
        face_id,
        same_sense: face.same_sense,
        frame: *frame,
        half_angle: 0.0,
        circle_ids: ids,
        old_radii: radii,
    })
}

fn circle_level(circle_frame: &Frame, surface_frame: &Frame, axis_dir: Vec3) -> f64 {
    (circle_frame.origin() - surface_frame.origin()).dot(axis_dir)
}
