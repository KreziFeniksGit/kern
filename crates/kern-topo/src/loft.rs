//! Lofts through planar polygon sections and sweeps along straight or polyline
//! paths.
//!
//! Both operations build closed polyhedral solids whose faces are exact planes
//! with polygon domains. A loft joins corresponding corners of consecutive
//! sections by ruled quads; such a quad is planar exactly when the two
//! corresponding edges are coplanar (for example parallel edges of a frustum
//! or a sheared copy). A twisted quad would need a general ruled surface,
//! which this kernel does not have, so it is refused as `NOT_IMPLEMENTED`
//! instead of being approximated.
//!
//! A sweep extrudes the profile along each straight segment of the path. At a
//! turn, both runs are cut by the mitre plane (the bisector plane between the
//! incoming and outgoing directions through the path point), so the shared
//! section stays planar and every lateral face stays a planar quad. A straight
//! two-point path is exactly the extrusion `profile + path[0]` by
//! `path[1] - path[0]`, matching `Part.Face(wire).extrude(vector)`.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use kern_math::{BSplineSurface, Frame, KnotData, Plane, Vec3};

use crate::error::ShapeError;
use crate::mass::triangulate_polygon;
use crate::shape::{
    FaceDomain, FaceSurface, Shape, ShapeBuilder, Shell, SolidClass, VertexId, Wire, WireKind,
    line_loop,
};

/// Remove a repeated closing point, if the recipe wrote one.
pub(crate) fn corners(polygon: &[Vec3]) -> Vec<Vec3> {
    let mut points = polygon.to_vec();
    if points.len() >= 2 {
        let first = points[0];
        if points[points.len() - 1].distance(first) <= 1e-12 * (1.0 + first.norm()) {
            points.pop();
        }
    }
    points
}

/// The area vector of a polygon: twice the enclosed area along its normal.
pub(crate) fn newell(points: &[Vec3]) -> Vec3 {
    let mut normal = Vec3::ZERO;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        normal = normal + a.cross(b);
    }
    normal * 0.5
}

pub(crate) fn extent(points: &[Vec3]) -> f64 {
    let mut scale = 1.0_f64;
    for point in points {
        scale = scale
            .max(point.x.abs())
            .max(point.y.abs())
            .max(point.z.abs());
    }
    scale
}

pub(crate) fn project(points: &[Vec3], frame: &Frame) -> Vec<(f64, f64)> {
    points
        .iter()
        .map(|point| {
            let offset = *point - frame.origin();
            (offset.dot(frame.x()), offset.dot(frame.y()))
        })
        .collect()
}

pub(crate) fn polygon_face(
    builder: &mut ShapeBuilder,
    path: &[VertexId],
    surface: FaceSurface,
) -> Result<usize, ShapeError> {
    let frame = match &surface {
        FaceSurface::Plane(plane) => *plane.frame(),
        _ => return Err(ShapeError::UnsupportedSolid),
    };
    let points: Vec<Vec3> = path.iter().map(|id| builder.point_of(*id)).collect();
    let projected = project(&points, &frame);
    let wire = line_loop(builder, path)?;
    Ok(builder.add_face(
        surface,
        FaceDomain::Polygon { points: projected },
        true,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(wire),
        }],
    ))
}

pub(crate) fn bad<T>(detail: impl Into<String>) -> Result<T, ShapeError> {
    Err(ShapeError::BadProfile {
        detail: detail.into(),
    })
}

pub(crate) fn unsupported<T>(detail: impl Into<String>) -> Result<T, ShapeError> {
    Err(ShapeError::UnsupportedFeature {
        detail: detail.into(),
    })
}

/// Where a face sits in the swept solid's mesh, so the self-overlap test can
/// skip faces that are neighbours there.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FaceRole {
    Lateral {
        run: usize,
        runs: usize,
        side: usize,
        sides: usize,
        closed: bool,
    },
    StartCap,
    EndCap,
}

/// One face of a swept solid, triangulated in its own plane, for the
/// pairwise self-overlap test.
struct FacePoly {
    role: FaceRole,
    triangles: Vec<[Vec3; 3]>,
    low: Vec3,
    high: Vec3,
    label: String,
}

fn face_poly(
    role: FaceRole,
    pts: &[Vec3],
    label: String,
    scale: f64,
) -> Result<FacePoly, ShapeError> {
    let area = newell(pts);
    let area_norm = area.norm();
    if !area_norm.is_finite() || area_norm <= 1e-14 * scale * scale {
        return bad(format!(
            "{label} has zero area, so the swept solid is degenerate"
        ));
    }
    let normal = area * (1.0 / area_norm);
    let frame = Frame::with_x(pts[0], normal, pts[1] - pts[0])?;
    let planar = project(pts, &frame);
    let Some(triangles2) = triangulate_polygon(&planar) else {
        return bad(format!(
            "{label} cannot be filled as a planar polygon; check the sweep profile and path"
        ));
    };
    let origin = frame.origin();
    let ex = frame.x();
    let ey = frame.y();
    let triangles: Vec<[Vec3; 3]> = triangles2
        .iter()
        .map(|tri| {
            [
                origin + ex * tri[0].0 + ey * tri[0].1,
                origin + ex * tri[1].0 + ey * tri[1].1,
                origin + ex * tri[2].0 + ey * tri[2].1,
            ]
        })
        .collect();
    let mut low = pts[0];
    let mut high = pts[0];
    for point in pts {
        low = Vec3::new(low.x.min(point.x), low.y.min(point.y), low.z.min(point.z));
        high = Vec3::new(
            high.x.max(point.x),
            high.y.max(point.y),
            high.z.max(point.z),
        );
    }
    Ok(FacePoly {
        role,
        triangles,
        low,
        high,
        label,
    })
}

fn record_face(
    list: &mut Vec<FacePoly>,
    builder: &ShapeBuilder,
    ids: &[VertexId],
    role: FaceRole,
    label: String,
    scale: f64,
) -> Result<(), ShapeError> {
    let pts: Vec<Vec3> = ids.iter().map(|id| builder.point_of(*id)).collect();
    list.push(face_poly(role, &pts, label, scale)?);
    Ok(())
}

/// Whether two faces of the swept mesh share a mesh edge or a mesh corner.
/// Only such neighbours may touch without the sweep overlapping itself.
fn faces_adjacent(one: FaceRole, two: FaceRole) -> bool {
    match (one, two) {
        (FaceRole::StartCap, FaceRole::Lateral { run, .. }) => run == 0,
        (FaceRole::EndCap, FaceRole::Lateral { run, runs, .. }) => run + 1 == runs,
        (FaceRole::Lateral { run, .. }, FaceRole::StartCap) => run == 0,
        (FaceRole::Lateral { run, runs, .. }, FaceRole::EndCap) => run + 1 == runs,
        (FaceRole::StartCap, FaceRole::EndCap)
        | (FaceRole::EndCap, FaceRole::StartCap)
        | (FaceRole::StartCap, FaceRole::StartCap)
        | (FaceRole::EndCap, FaceRole::EndCap) => false,
        (
            FaceRole::Lateral {
                run: run_one,
                runs: runs_one,
                side: side_one,
                sides: sides_one,
                closed: closed_one,
            },
            FaceRole::Lateral {
                run: run_two,
                runs: runs_two,
                side: side_two,
                sides: sides_two,
                closed: closed_two,
            },
        ) => {
            if runs_one != runs_two
                || sides_one != sides_two
                || closed_one != closed_two
                || sides_one < 3
            {
                return false;
            }
            let side_next = (side_one + 1) % sides_one;
            let side_prev = (side_two + 1) % sides_one;
            let sides_share_vertex =
                side_one == side_two || side_next == side_two || side_prev == side_one;
            if run_one == run_two {
                return side_next == side_two || side_prev == side_one;
            }
            let runs_neighbour = if closed_one {
                (run_one + 1) % runs_one == run_two || (run_two + 1) % runs_two == run_one
            } else {
                run_one.abs_diff(run_two) == 1
            };
            runs_neighbour && sides_share_vertex
        }
    }
}

fn triangle_interval(triangle: &[Vec3; 3], axis: Vec3) -> (f64, f64) {
    let a = triangle[0].dot(axis);
    let b = triangle[1].dot(axis);
    let c = triangle[2].dot(axis);
    (a.min(b).min(c), a.max(b).max(c))
}

/// Whether two closed triangles intersect or touch. Separating-axis test over
/// both face normals and the nine edge-edge cross products; `eps` is the
/// length tolerance below which a gap counts as contact.
fn triangles_touch(one: &[Vec3; 3], two: &[Vec3; 3], eps: f64) -> bool {
    let normal_one = (one[1] - one[0]).cross(one[2] - one[0]);
    let normal_two = (two[1] - two[0]).cross(two[2] - two[0]);
    let mut axes = vec![normal_one, normal_two];
    for i in 0..3 {
        let edge_one = one[(i + 1) % 3] - one[i];
        let length_one = edge_one.norm();
        for j in 0..3 {
            let edge_two = two[(j + 1) % 3] - two[j];
            let cross = edge_one.cross(edge_two);
            let norm = cross.norm();
            if length_one > 0.0
                && edge_two.norm() > 0.0
                && norm > 1e-12 * length_one * edge_two.norm()
            {
                axes.push(cross);
            }
        }
    }
    for axis in axes {
        let norm = axis.norm();
        if !norm.is_finite() || norm <= 0.0 {
            continue;
        }
        let (one_low, one_high) = triangle_interval(one, axis);
        let (two_low, two_high) = triangle_interval(two, axis);
        let slack = eps * norm;
        if one_high < two_low - slack || two_high < one_low - slack {
            return false;
        }
    }
    true
}

fn faces_may_touch(one: &FacePoly, two: &FacePoly, eps: f64) -> bool {
    !(one.high.x < two.low.x - eps
        || two.high.x < one.low.x - eps
        || one.high.y < two.low.y - eps
        || two.high.y < one.low.y - eps
        || one.high.z < two.low.z - eps
        || two.high.z < one.low.z - eps)
}

/// Refuse a sweep whose non-adjacent faces meet: the swept solid would pass
/// through itself, so its boundary would overlap and its volume would be
/// counted twice. Faces that share a mesh edge or corner are neighbours of
/// the closed mesh and are skipped.
fn check_sweep_self_overlap(faces: &[FacePoly], scale: f64) -> Result<(), ShapeError> {
    let eps = 1e-9 * scale;
    for i in 0..faces.len() {
        for j in (i + 1)..faces.len() {
            let one = &faces[i];
            let two = &faces[j];
            if faces_adjacent(one.role, two.role) {
                continue;
            }
            if !faces_may_touch(one, two, eps) {
                continue;
            }
            for tri_one in &one.triangles {
                for tri_two in &two.triangles {
                    if triangles_touch(tri_one, tri_two, eps) {
                        return Err(ShapeError::BadSweep {
                            detail: format!(
                                "the sweep path crosses or overlaps itself: {} intersects {}; \
                                 give a path whose runs stay clear of each other by the \
                                 profile size",
                                one.label, two.label
                            ),
                        });
                    }
                }
            }
        }
    }
    Ok(())
}

fn cross2(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> f64 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

/// Whether two segments of a planar polygon meet away from a shared corner.
fn segments_cross(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64), tol: f64) -> bool {
    if a.0.max(b.0) + tol < c.0.min(d.0)
        || c.0.max(d.0) + tol < a.0.min(b.0)
        || a.1.max(b.1) + tol < c.1.min(d.1)
        || c.1.max(d.1) + tol < a.1.min(b.1)
    {
        return false;
    }
    let l1 = (b.0 - a.0).hypot(b.1 - a.1);
    let l2 = (d.0 - c.0).hypot(d.1 - c.1);
    if !(l1.is_finite() && l2.is_finite()) || l1 <= 0.0 || l2 <= 0.0 {
        return false;
    }
    let eps = 1e-9 * l1 * l2;
    let s1 = cross2(c, d, a);
    let s2 = cross2(c, d, b);
    let s3 = cross2(a, b, c);
    let s4 = cross2(a, b, d);
    let opposite = |one: f64, two: f64| (one > eps && two < -eps) || (one < -eps && two > eps);
    if opposite(s1, s2) && opposite(s3, s4) {
        return true;
    }
    if s1.abs() <= eps && s2.abs() <= eps && s3.abs() <= eps && s4.abs() <= eps {
        // Collinear: they cross when their ranges along the first segment overlap
        // by more than a tolerance.
        let ux = (b.0 - a.0) / l1;
        let uy = (b.1 - a.1) / l1;
        let tc = (c.0 - a.0) * ux + (c.1 - a.1) * uy;
        let td = (d.0 - a.0) * ux + (d.1 - a.1) * uy;
        let low = 0.0_f64.max(tc.min(td));
        let high = l1.min(tc.max(td));
        return high - low > tol;
    }
    false
}

/// Check that `points` form a simple, planar, non-degenerate polygon. Returns
/// the unit normal (the direction of the Newell area vector), the centroid and
/// the coordinate scale.
pub(crate) fn check_polygon(points: &[Vec3], what: &str) -> Result<(Vec3, Vec3, f64), ShapeError> {
    for point in points {
        if !point.is_finite() {
            return Err(ShapeError::NotFinite);
        }
    }
    let scale = extent(points);
    let tol = 1e-9 * scale;
    if points.len() < 3 {
        return bad(format!(
            "{what} has {} corner(s); a closed polygon needs at least 3",
            points.len()
        ));
    }
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        if a.distance(b) <= tol {
            return bad(format!(
                "{what} has two corners in the same place (corners {} and {}); every side \
                 needs a positive length",
                i + 1,
                (i + 1) % points.len() + 1
            ));
        }
    }
    for i in 0..points.len() {
        for j in (i + 2)..points.len() {
            if i == 0 && j + 1 == points.len() {
                continue;
            }
            if points[i].distance(points[j]) <= tol {
                return bad(format!(
                    "{what} visits the same point twice (corners {} and {}); list the \
                     corners once, in order around the outline",
                    i + 1,
                    j + 1
                ));
            }
        }
    }
    let area = newell(points);
    let area_norm = area.norm();
    if !area_norm.is_finite() || area_norm <= 1e-12 * scale * scale {
        return bad(format!(
            "{what} has zero area; give a non-degenerate outline"
        ));
    }
    let normal = area * (1.0 / area_norm);
    let plane_tol = 1e-7 * scale;
    for (index, point) in points.iter().enumerate() {
        let distance = (*point - points[0]).dot(normal).abs();
        if distance > plane_tol {
            return bad(format!(
                "{what} corner {} lies {distance:.6} mm off the plane of its other corners; \
                 every corner of a section must lie in one plane",
                index + 1
            ));
        }
    }
    let frame = Frame::with_x(points[0], normal, points[1] - points[0])?;
    let planar = project(points, &frame);
    for i in 0..planar.len() {
        let a = planar[i];
        let b = planar[(i + 1) % planar.len()];
        for j in (i + 1)..planar.len() {
            let next = (i + 1) % planar.len();
            let next_j = (j + 1) % planar.len();
            if j == i || j == next || next_j == i {
                continue;
            }
            let c = planar[j];
            let d = planar[next_j];
            if segments_cross(a, b, c, d, tol) {
                return bad(format!(
                    "{what} crosses itself between sides {} and {}; list the corners in \
                     order around a simple outline",
                    i + 1,
                    j + 1
                ));
            }
        }
    }
    if triangulate_polygon(&planar).is_none() {
        return bad(format!(
            "{what} is not a simple polygon that can be filled; check the corner order"
        ));
    }
    let centroid =
        points.iter().fold(Vec3::ZERO, |sum, point| sum + *point) * (1.0 / points.len() as f64);
    Ok((normal, centroid, scale))
}

/// Rotate `vector` about the unit `axis` by the angle with cosine `cos` and
/// sine `sin` (right-hand rule).
pub(crate) fn rotate_about(vector: Vec3, axis: Vec3, cos: f64, sin: f64) -> Vec3 {
    vector * cos + axis.cross(vector) * sin + axis * (axis.dot(vector) * (1.0 - cos))
}

/// Loft through two or more planar polygon sections.
///
/// Every section must have the same number of corners, listed in the same
/// direction and in matching order. Consecutive sections are joined by ruled
/// faces; each such face must be planar (its two corresponding edges stay
/// parallel or coplanar), otherwise the loft is refused with
/// `UnsupportedFeature`. The first and last sections close the solid with
/// planar caps.
pub fn make_loft(sections: &[Vec<Vec3>]) -> Result<Shape, ShapeError> {
    if sections.len() < 2 {
        return bad(format!(
            "a loft needs at least two sections; got {}",
            sections.len()
        ));
    }
    let mut cleaned: Vec<Vec<Vec3>> = Vec::with_capacity(sections.len());
    let mut normals: Vec<Vec3> = Vec::with_capacity(sections.len());
    let mut centroids: Vec<Vec3> = Vec::with_capacity(sections.len());
    let mut scale = 1.0_f64;
    for (index, section) in sections.iter().enumerate() {
        let points = corners(section);
        if points.len() < 3 {
            return bad(format!(
                "section {} has {} corner(s); every loft section needs at least 3",
                index + 1,
                points.len()
            ));
        }
        let (normal, centroid, section_scale) =
            check_polygon(&points, &format!("section {}", index + 1))?;
        scale = scale.max(section_scale);
        cleaned.push(points);
        normals.push(normal);
        centroids.push(centroid);
    }
    let count = cleaned[0].len();
    for (index, points) in cleaned.iter().enumerate().skip(1) {
        if points.len() != count {
            return bad(format!(
                "section {} has {} corners but section 1 has {}; every loft section needs \
                 the same number of corners, in matching order",
                index + 1,
                points.len(),
                count
            ));
        }
    }
    let last = cleaned.len() - 1;
    let span = centroids[last] - centroids[0];
    let Some(direction) = span.normalized() else {
        return bad(
            "the loft's first and last sections have the same centre, so the loft has no \
             direction"
                .to_string(),
        );
    };
    let tol = 1e-7 * scale;
    for (index, normal) in normals.iter().enumerate() {
        if normal.dot(direction) <= 1e-9 {
            return bad(format!(
                "section {} is wound the wrong way or faces across the loft (its normal \
                 points {:.3e} along the loft direction); list the corners of every section \
                 in the same direction, counter-clockwise when seen from the last section",
                index + 1,
                normal.dot(direction)
            ));
        }
    }
    for i in 0..last {
        let low = &cleaned[i];
        let high = &cleaned[i + 1];
        for (j, point) in high.iter().enumerate() {
            let distance = (*point - low[0]).dot(normals[i]);
            if distance <= tol {
                return bad(format!(
                    "section {} corner {} is not strictly ahead of section {} (its signed \
                     distance from that section's plane is {distance:.6} mm); consecutive \
                     sections must be ordered along the loft without touching or crossing",
                    i + 2,
                    j + 1,
                    i + 1
                ));
            }
        }
        for (j, point) in low.iter().enumerate() {
            let distance = (*point - high[0]).dot(normals[i + 1]);
            if distance >= -tol {
                return bad(format!(
                    "section {} corner {} is not strictly behind section {} (its signed \
                     distance from that section's plane is {distance:.6} mm); consecutive \
                     sections must be ordered along the loft without touching or crossing",
                    i + 1,
                    j + 1,
                    i + 2
                ));
            }
        }
    }

    let mut builder = ShapeBuilder::new();
    let mut rings: Vec<Vec<VertexId>> = Vec::with_capacity(cleaned.len());
    for section in &cleaned {
        rings.push(
            section
                .iter()
                .map(|point| builder.vertex_at(*point))
                .collect(),
        );
    }
    let mut faces: Vec<usize> = Vec::new();

    let first_frame = Frame::with_x(cleaned[0][0], -normals[0], cleaned[0][1] - cleaned[0][0])?;
    let mut first_path = rings[0].clone();
    first_path.reverse();
    faces.push(polygon_face(
        &mut builder,
        &first_path,
        FaceSurface::Plane(Plane::new(first_frame)),
    )?);

    let last_frame = Frame::with_x(
        cleaned[last][0],
        normals[last],
        cleaned[last][1] - cleaned[last][0],
    )?;
    faces.push(polygon_face(
        &mut builder,
        &rings[last],
        FaceSurface::Plane(Plane::new(last_frame)),
    )?);

    for i in 0..last {
        for j in 0..count {
            let next = (j + 1) % count;
            let a = cleaned[i][j];
            let b = cleaned[i][next];
            let c = cleaned[i + 1][next];
            let d = cleaned[i + 1][j];
            let edge = b - a;
            let link_a = d - a;
            let link_b = c - b;
            let link_tol = 1e-9 * scale;
            if link_a.norm() <= link_tol {
                return bad(format!(
                    "section {} corner {} coincides with section {} corner {}; corresponding \
                     corners must stay apart",
                    i + 2,
                    j + 1,
                    i + 1,
                    j + 1
                ));
            }
            if link_b.norm() <= link_tol {
                return bad(format!(
                    "section {} corner {} coincides with section {} corner {}; corresponding \
                     corners must stay apart",
                    i + 2,
                    next + 1,
                    i + 1,
                    next + 1
                ));
            }
            let normal_raw = edge.cross(link_a);
            let normal_norm = normal_raw.norm();
            if !normal_norm.is_finite()
                || normal_norm <= 1e-12 * edge.norm() * link_a.norm().max(1e-300)
            {
                return bad(format!(
                    "the loft face between section {} corners {}-{} and section {} corners \
                     {}-{} has zero area; corresponding corners and sides must not be \
                     collinear",
                    i + 1,
                    j + 1,
                    next + 1,
                    i + 2,
                    j + 1,
                    next + 1
                ));
            }
            let unit = normal_raw * (1.0 / normal_norm);
            let off_plane = (c - a).dot(unit).abs();
            if off_plane > 1e-7 * scale {
                return unsupported(format!(
                    "the ruled face between section {} side {}-{} and section {} side {}-{} \
                     is twisted (corner {} lies {off_plane:.6} mm off the plane of the other \
                     three); this kernel only builds planar faces, so corresponding sides of \
                     consecutive sections must stay parallel or coplanar",
                    i + 1,
                    j + 1,
                    next + 1,
                    i + 2,
                    j + 1,
                    next + 1,
                    next + 1
                ));
            }
            let quad = [a, b, c, d];
            if newell(&quad).dot(unit) <= 0.0 {
                return bad(format!(
                    "the loft face between section {} side {}-{} and section {} side {}-{} \
                     folds over itself; list corresponding corners of consecutive sections in \
                     the same order",
                    i + 1,
                    j + 1,
                    next + 1,
                    i + 2,
                    j + 1,
                    next + 1
                ));
            }
            let frame = Frame::with_x(a, unit, edge)?;
            let path = [
                rings[i][j],
                rings[i][next],
                rings[i + 1][next],
                rings[i + 1][j],
            ];
            faces.push(polygon_face(
                &mut builder,
                &path,
                FaceSurface::Plane(Plane::new(frame)),
            )?);
        }
    }

    let mut shape = builder.finish();
    shape.add_solid(Shell { faces }, SolidClass::General);
    Ok(shape)
}

/// Sweep a closed planar polygon along a straight line or polyline path.
///
/// The profile is placed at `path[0]` (shifted by the first path point), and
/// `path[1]` is the other end for a straight two-point path. At each turn the
/// incoming and outgoing runs are cut by the bisector mitre plane through the
/// path point, so every lateral face stays planar. Every section must advance
/// along the path; a turn or end segment too short for its mitre cut is
/// refused with `BadProfile`, and a path parallel to the profile plane is
/// refused.
pub fn make_sweep(profile: &[Vec3], path: &[Vec3]) -> Result<Shape, ShapeError> {
    let profile_points = corners(profile);
    if profile_points.len() < 3 {
        return bad(format!(
            "the sweep profile has {} corner(s); it needs at least 3",
            profile_points.len()
        ));
    }
    let (profile_normal, profile_centroid, profile_scale) =
        check_polygon(&profile_points, "the sweep profile")?;
    if path.len() < 2 {
        return bad(format!(
            "the sweep path has {} point(s); it needs at least 2 (a start and an end)",
            path.len()
        ));
    }
    for point in path {
        if !point.is_finite() {
            return Err(ShapeError::NotFinite);
        }
    }
    let scale = profile_scale.max(extent(path));
    let tol = 1e-9 * scale;
    if path.len() >= 4 && path[0].distance(path[path.len() - 1]) <= 1e-9 * (1.0 + path[0].norm()) {
        return make_closed_sweep(
            &profile_points,
            &profile_normal,
            &path[..path.len() - 1],
            scale,
        );
    }
    let segments = path.len() - 1;
    let mut directions: Vec<Vec3> = Vec::with_capacity(segments);
    for i in 0..segments {
        let delta = path[i + 1] - path[i];
        let length = delta.norm();
        if !length.is_finite() || length <= tol {
            return bad(format!(
                "path points {} and {} are the same point (segment {} has no length); give \
                 distinct points along the path",
                i + 1,
                i + 2,
                i + 1
            ));
        }
        directions.push(delta * (1.0 / length));
    }
    if directions[0].dot(profile_normal).abs() <= 1e-9 {
        return bad(format!(
            "the path's first segment lies in the profile's plane (its normal component is \
             {:.3e}); the sweep would have no thickness. Point the path out of the profile \
             plane",
            directions[0].dot(profile_normal)
        ));
    }

    // Each turn: the rotation taking the incoming direction to the outgoing one
    // about their common perpendicular, used to transport the profile plane to
    // the end of the path.
    let mut bends: Vec<Option<(Vec3, f64, f64)>> = Vec::with_capacity(segments.saturating_sub(1));
    for i in 0..segments.saturating_sub(1) {
        let incoming = directions[i];
        let outgoing = directions[i + 1];
        let dot = incoming.dot(outgoing);
        if dot <= -1.0 + 1e-9 {
            return bad(format!(
                "the path doubles back at point {} (segment {} reverses direction); a sweep \
                 cannot pass through a 180-degree fold",
                i + 2,
                i + 1
            ));
        }
        let cross = incoming.cross(outgoing);
        let sin = cross.norm();
        if sin <= 1e-7 {
            bends.push(None);
        } else {
            let axis = cross * (1.0 / sin);
            bends.push(Some((axis, dot.clamp(-1.0, 1.0), sin)));
        }
    }

    let count = profile_points.len();
    let mut rings: Vec<Vec<Vec3>> = Vec::with_capacity(segments + 1);
    rings.push(
        profile_points
            .iter()
            .map(|point| *point + path[0])
            .collect(),
    );
    for i in 1..segments {
        let point = path[i];
        let incoming = directions[i - 1];
        let outgoing = directions[i];
        let ring = if bends[i - 1].is_some() {
            // The mitre plane is perpendicular to the bisector of the two
            // forward directions, so both runs leave the turn symmetrically.
            let plane_normal = incoming + outgoing;
            let denom = incoming.dot(plane_normal);
            if denom.abs() <= 1e-12 {
                return bad(format!(
                    "the turn at path point {} has no usable mitre plane; give the path a \
                     clear change of direction there",
                    i + 1
                ));
            }
            let mut out = Vec::with_capacity(count);
            for (j, vertex) in rings[i - 1].iter().enumerate() {
                let advance = (point - *vertex).dot(plane_normal) / denom;
                if !advance.is_finite() || advance <= tol {
                    return bad(format!(
                        "the mitre cut at path point {} passes behind or through profile \
                         corner {} (it advances {advance:.6} mm); the path turns too sharply \
                         for the profile size there. Lengthen the segments or reduce the bend",
                        i + 1,
                        j + 1
                    ));
                }
                out.push(*vertex + incoming * advance);
            }
            out
        } else {
            let shift = point - path[i - 1];
            rings[i - 1].iter().map(|vertex| *vertex + shift).collect()
        };
        check_polygon(&ring, &format!("the mitre section at path point {}", i + 1))?;
        rings.push(ring);
    }

    let mut normal_end = profile_normal;
    let mut centroid_end = profile_centroid;
    for bend in &bends {
        if let Some((axis, cos, sin)) = *bend {
            normal_end = rotate_about(normal_end, axis, cos, sin);
            centroid_end = rotate_about(centroid_end, axis, cos, sin);
        }
    }
    let normal_end = normal_end.normalized().ok_or(ShapeError::DegenerateEdge)?;
    let end_point = path[segments] + centroid_end;
    let last_dir = directions[segments - 1];
    let denom_end = last_dir.dot(normal_end);
    if denom_end.abs() <= 1e-9 {
        return bad(
            "the transported profile plane contains the last path segment, so the sweep \
             would have no finite end; change the path or the profile plane"
                .to_string(),
        );
    }
    let mut end_ring = Vec::with_capacity(count);
    for (j, vertex) in rings[segments - 1].iter().enumerate() {
        let advance = (end_point - *vertex).dot(normal_end) / denom_end;
        if !advance.is_finite() || advance <= tol {
            return bad(format!(
                "the path's last segment is too short for its mitre cut: profile corner {} \
                 would advance {advance:.6} mm to the end section. Lengthen the last segment \
                 or reduce the bend",
                j + 1
            ));
        }
        end_ring.push(*vertex + last_dir * advance);
    }
    check_polygon(&end_ring, "the sweep's end section")?;
    rings.push(end_ring);

    let mut builder = ShapeBuilder::new();
    let ring_ids: Vec<Vec<VertexId>> = rings
        .iter()
        .map(|ring| ring.iter().map(|point| builder.vertex_at(*point)).collect())
        .collect();
    let mut faces: Vec<usize> = Vec::new();
    let mut poly_faces: Vec<FacePoly> = Vec::new();

    for i in 0..segments {
        let start = &rings[i];
        let end = &rings[i + 1];
        let dir = directions[i];
        let ring_area = newell(start);
        let handed = ring_area.dot(dir);
        if handed.abs() <= 1e-12 * ring_area.norm() {
            return bad(format!(
                "segment {} of the path lies in the plane of its start section, so the swept \
                 face would have no thickness",
                i + 1
            ));
        }
        let positive = handed > 0.0;
        for j in 0..count {
            let next = (j + 1) % count;
            let a = start[j];
            let b = start[next];
            let d = end[j];
            let edge = b - a;
            let advance = d - a;
            let along = advance.dot(dir);
            let sideways = (advance - dir * along).norm();
            if along <= tol || sideways > 1e-6 * scale {
                return bad(format!(
                    "the sweep section at segment {} corner {} does not advance along the \
                     path (advance {along:.6} mm, sideways {sideways:.6} mm)",
                    i + 1,
                    j + 1
                ));
            }
            let normal_raw = edge.cross(dir);
            let normal_norm = normal_raw.norm();
            if !normal_norm.is_finite() || normal_norm <= 1e-12 * edge.norm() {
                return bad(format!(
                    "the sweep face at segment {} side {}-{} has zero area; the profile side \
                     must not be parallel to the path",
                    i + 1,
                    j + 1,
                    next + 1
                ));
            }
            let outward = normal_raw * (if positive { 1.0 } else { -1.0 } / normal_norm);
            let frame = Frame::with_x(a, outward, edge)?;
            let face_path = if positive {
                vec![
                    ring_ids[i][j],
                    ring_ids[i][next],
                    ring_ids[i + 1][next],
                    ring_ids[i + 1][j],
                ]
            } else {
                vec![
                    ring_ids[i][next],
                    ring_ids[i][j],
                    ring_ids[i + 1][j],
                    ring_ids[i + 1][next],
                ]
            };
            faces.push(polygon_face(
                &mut builder,
                &face_path,
                FaceSurface::Plane(Plane::new(frame)),
            )?);
            record_face(
                &mut poly_faces,
                &builder,
                &face_path,
                FaceRole::Lateral {
                    run: i,
                    runs: segments,
                    side: j,
                    sides: count,
                    closed: false,
                },
                format!("the face of segment {} side {}-{}", i + 1, j + 1, next + 1),
                scale,
            )?;
        }
    }

    // Start cap: the solid lies ahead along the first segment, so its outward
    // normal points against that direction.
    let first_area = newell(&rings[0]);
    let first_along = first_area.dot(directions[0]) > 0.0;
    let first_outward = if first_along { -first_area } else { first_area }
        .normalized()
        .ok_or(ShapeError::DegenerateEdge)?;
    let first_frame = Frame::with_x(rings[0][0], first_outward, rings[0][1] - rings[0][0])?;
    let mut first_path = ring_ids[0].clone();
    if first_along {
        first_path.reverse();
    }
    faces.push(polygon_face(
        &mut builder,
        &first_path,
        FaceSurface::Plane(Plane::new(first_frame)),
    )?);
    record_face(
        &mut poly_faces,
        &builder,
        &first_path,
        FaceRole::StartCap,
        "the start cap".to_string(),
        scale,
    )?;

    // End cap: the solid lies behind the end plane, so its outward normal
    // points on along the last segment.
    let end_area = newell(&rings[segments]);
    let end_along = end_area.dot(directions[segments - 1]) > 0.0;
    let end_outward = if end_along { end_area } else { -end_area }
        .normalized()
        .ok_or(ShapeError::DegenerateEdge)?;
    let end_frame = Frame::with_x(
        rings[segments][0],
        end_outward,
        rings[segments][1] - rings[segments][0],
    )?;
    let mut end_path = ring_ids[segments].clone();
    if !end_along {
        end_path.reverse();
    }
    faces.push(polygon_face(
        &mut builder,
        &end_path,
        FaceSurface::Plane(Plane::new(end_frame)),
    )?);
    record_face(
        &mut poly_faces,
        &builder,
        &end_path,
        FaceRole::EndCap,
        "the end cap".to_string(),
        scale,
    )?;

    check_sweep_self_overlap(&poly_faces, scale)?;
    let mut shape = builder.finish();
    shape.add_solid(Shell { faces }, SolidClass::General);
    Ok(shape)
}

/// Sweep a closed planar polygon along a closed planar mitred polyline. Every
/// run is a prism with the profile as its right section, oriented with the
/// path plane normal fixed; each corner is a single planar mitre cut shared by
/// the two runs that meet there. The ring has no end caps. The path must be
/// planar, the profile plane perpendicular to the first run, and every run long
/// enough that the mitre cuts do not pass through each other.
fn make_closed_sweep(
    profile_points: &[Vec3],
    profile_normal: &Vec3,
    path: &[Vec3],
    scale: f64,
) -> Result<Shape, ShapeError> {
    let segments = path.len();
    if segments < 3 {
        return bad(format!(
            "the closed sweep path has {segments} corner(s); a closed path needs at least 3"
        ));
    }
    let tol = 1e-9 * scale;
    let mut directions: Vec<Vec3> = Vec::with_capacity(segments);
    for i in 0..segments {
        let delta = path[(i + 1) % segments] - path[i];
        let length = delta.norm();
        if !length.is_finite() || length <= tol {
            return bad(format!(
                "closed path points {} and {} are the same point (a run has no length); \
                 give distinct points along the path",
                i + 1,
                (i + 1) % segments + 1
            ));
        }
        directions.push(delta * (1.0 / length));
    }
    // A planar closed path has one plane normal (the Newell area vector of its
    // corners). It must be perpendicular to the first run, and the profile
    // plane must be perpendicular to the first run as well.
    let mut area_normal = Vec3::ZERO;
    for i in 0..segments {
        let a = path[i];
        let b = path[(i + 1) % segments];
        area_normal = area_normal + a.cross(b);
    }
    let path_normal = area_normal
        .normalized()
        .ok_or_else(|| ShapeError::BadProfile {
            detail: "the closed sweep path encloses no area in any plane".to_string(),
        })?;
    for point in path {
        if (*point - path[0]).dot(path_normal).abs() > 1e-6 * scale {
            return unsupported(
                "a closed polygonal sweep supports a planar closed polyline; this path \
                 does not lie in one plane"
                    .to_string(),
            );
        }
    }
    if directions[0].dot(path_normal).abs() > 1e-9 {
        return bad(
            "the first run of the closed path lies in the path plane, so the mitre ring \
             would have no thickness"
                .to_string(),
        );
    }
    let dot_first = directions[0].dot(*profile_normal);
    if dot_first.abs() <= 1e-9 {
        return bad(format!(
            "the path's first segment lies in the profile's plane (its normal component is \
             {:.3e}); the swept ring would have no thickness. Point the path out of the \
             profile plane",
            dot_first
        ));
    }
    if dot_first.abs() < 1.0 - 1e-7 {
        return unsupported(format!(
            "a closed polygonal sweep needs the profile plane perpendicular to the first run \
             (the profile normal has dot product {:.6} with the path direction); an oblique \
             closed polygonal sweep is not built",
            dot_first
        ));
    }

    // Local profile coordinates in the right-section basis
    // (side = path_normal x direction, path_normal), whose orientation follows
    // the first run. A planar loop transports this basis around the path and
    // returns it to the start, so the mitre ring closes on itself.
    let side0 = path_normal.cross(directions[0]);
    let mut coords: Vec<(f64, f64)> = Vec::with_capacity(profile_points.len());
    for point in profile_points {
        let offset = *point - path[0];
        let along = offset.dot(directions[0]);
        if along.abs() > 1e-6 * scale {
            return bad(format!(
                "the sweep profile has a corner {along:.6} mm out of the plane through the \
                 path start perpendicular to the first run"
            ));
        }
        coords.push((offset.dot(side0), offset.dot(path_normal)));
    }
    let signed_area: f64 = (0..coords.len())
        .map(|j| {
            let (a0, b0) = coords[j];
            let (a1, b1) = coords[(j + 1) % coords.len()];
            a0 * b1 - a1 * b0
        })
        .sum::<f64>()
        * 0.5;
    if signed_area.abs() <= 1e-12 * scale * scale {
        return bad("the sweep profile encloses no area".to_string());
    }
    let positive = signed_area > 0.0;

    let mut half_tans: Vec<f64> = Vec::with_capacity(segments);
    for i in 0..segments {
        let incoming = directions[(i + segments - 1) % segments];
        let outgoing = directions[i];
        let dot = incoming.dot(outgoing);
        if dot <= -1.0 + 1e-9 {
            return bad(format!(
                "the closed sweep path doubles back at corner {} (the runs reverse \
                 direction); a sweep cannot pass through a 180-degree fold",
                i + 1
            ));
        }
        let cross = incoming.cross(outgoing);
        let sin = cross.norm();
        if sin <= 1e-7 {
            half_tans.push(0.0);
        } else {
            let theta = sin.atan2(dot);
            let half = (theta * 0.5).tan();
            if !half.is_finite() || half.abs() > 1e6 {
                return bad(format!(
                    "the turn at closed path corner {} is too sharp to have a mitre plane",
                    i + 1
                ));
            }
            half_tans.push(half);
        }
    }

    // Per-run lengths and metred corner rings.
    let lengths: Vec<f64> = (0..segments)
        .map(|i| path[(i + 1) % segments].distance(path[i]))
        .collect();
    let mut corner_rings: Vec<Vec<Vec3>> = Vec::with_capacity(segments);
    for i in 0..segments {
        let side = path_normal.cross(directions[i]);
        let tan = half_tans[i];
        let mut ring = Vec::with_capacity(coords.len());
        for &(a, b) in &coords {
            ring.push(path[i] + directions[i] * (a * tan) + side * a + path_normal * b);
        }
        check_polygon(
            &ring,
            &format!("the mitre section at closed path corner {}", i + 1),
        )?;
        corner_rings.push(ring);
    }
    for i in 0..segments {
        for (j, &(a, _)) in coords.iter().enumerate() {
            let span = lengths[i] - a * (half_tans[i] + half_tans[(i + 1) % segments]);
            if !span.is_finite() || span <= tol {
                return bad(format!(
                    "the mitre cuts at the ends of closed run {} pass through each other for \
                     profile corner {} (the remaining length is {span:.6} mm); the path turns \
                     too sharply for the profile size or the run is too short",
                    i + 1,
                    j + 1
                ));
            }
        }
    }

    let mut builder = ShapeBuilder::new();
    let ring_ids: Vec<Vec<VertexId>> = corner_rings
        .iter()
        .map(|ring| ring.iter().map(|point| builder.vertex_at(*point)).collect())
        .collect();
    let mut faces: Vec<usize> = Vec::with_capacity(segments * coords.len());
    let mut poly_faces: Vec<FacePoly> = Vec::with_capacity(segments * coords.len());
    for i in 0..segments {
        let next_corner = (i + 1) % segments;
        for j in 0..coords.len() {
            let next = (j + 1) % coords.len();
            let a = corner_rings[i][j];
            let b = corner_rings[i][next];
            let d = corner_rings[next_corner][j];
            let edge = b - a;
            let lateral = d - a;
            if edge.norm() <= 1e-12 * scale || lateral.norm() <= tol {
                return bad(format!(
                    "the sweep face at closed run {} side {} has zero area",
                    i + 1,
                    j + 1
                ));
            }
            let raw = edge.cross(lateral);
            let raw_norm = raw.norm();
            if !raw_norm.is_finite() || raw_norm <= 1e-12 * edge.norm() * lateral.norm() {
                return bad(format!(
                    "the sweep face at closed run {} side {} has zero area; a profile side \
                     lies along the path there",
                    i + 1,
                    j + 1
                ));
            }
            let outward = raw * (if positive { 1.0 } else { -1.0 } / raw_norm);
            let frame = Frame::with_x(a, outward, edge)?;
            let path_vertices = if positive {
                vec![
                    ring_ids[i][j],
                    ring_ids[i][next],
                    ring_ids[next_corner][next],
                    ring_ids[next_corner][j],
                ]
            } else {
                vec![
                    ring_ids[i][next],
                    ring_ids[i][j],
                    ring_ids[next_corner][j],
                    ring_ids[next_corner][next],
                ]
            };
            faces.push(polygon_face(
                &mut builder,
                &path_vertices,
                FaceSurface::Plane(Plane::new(frame)),
            )?);
            record_face(
                &mut poly_faces,
                &builder,
                &path_vertices,
                FaceRole::Lateral {
                    run: i,
                    runs: segments,
                    side: j,
                    sides: coords.len(),
                    closed: true,
                },
                format!(
                    "the face of closed run {} side {}-{}",
                    i + 1,
                    j + 1,
                    next + 1
                ),
                scale,
            )?;
        }
    }
    check_sweep_self_overlap(&poly_faces, scale)?;
    let mut shape = builder.finish();
    shape.add_solid(Shell { faces }, SolidClass::General);
    Ok(shape)
}

/// Sweep a planar polygon along one straight path run with a linear twist
/// about the path line. Each side is an exact bilinear ruled B-spline surface
/// (degree 1 x 1) joining the base side to the rotated top side; the two ends
/// are planar caps. The twist angle is measured in degrees about the path
/// direction through `path[0]`. The profile plane must be perpendicular to
/// the path, matching a ruled loft between the two rotated sections.
pub fn make_sweep_twisted(
    profile: &[Vec3],
    path: &[Vec3],
    twist_deg: f64,
) -> Result<Shape, ShapeError> {
    let profile_points = corners(profile);
    if profile_points.len() < 3 {
        return bad(format!(
            "the sweep profile has {} corner(s); it needs at least 3",
            profile_points.len()
        ));
    }
    if !twist_deg.is_finite() {
        return bad("the sweep twist angle is not finite".to_string());
    }
    let (profile_normal, _profile_centroid, profile_scale) =
        check_polygon(&profile_points, "the sweep profile")?;
    if path.len() != 2 {
        return unsupported(format!(
            "a sweep with twist supports one straight open path run; this path has {} \
             point(s). Set twist_deg to 0 for a mitred or closed path.",
            path.len()
        ));
    }
    if !path[0].is_finite() || !path[1].is_finite() {
        return Err(ShapeError::NotFinite);
    }
    let scale = profile_scale.max(extent(path));
    let tol = 1e-9 * scale;
    let delta = path[1] - path[0];
    let length = delta.norm();
    if !length.is_finite() || length <= tol {
        return bad(
            "path points 1 and 2 are the same point (segment 1 has no length); give distinct \
             points along the path"
                .to_string(),
        );
    }
    let direction = delta * (1.0 / length);
    let dot = direction.dot(profile_normal);
    if dot.abs() <= 1e-9 {
        return bad(format!(
            "the path's first segment lies in the profile's plane (its normal component is \
             {:.3e}); the sweep would have no thickness. Point the path out of the profile \
             plane",
            dot
        ));
    }
    if dot.abs() < 1.0 - 1e-7 {
        return unsupported(format!(
            "a twisted sweep needs the profile plane perpendicular to the straight path (the \
             profile normal has dot product {:.6} with the path direction); an oblique \
             twisted sweep is not built",
            dot
        ));
    }
    let angle = twist_deg.to_radians();
    let (sin, cos) = angle.sin_cos();
    // The cross-section at height t is the linear map (1-t) I + t R(twist)
    // applied to the profile. Its determinant is (1-t)^2 + t^2 +
    // 2 t (1-t) cos(twist), whose minimum over t is (1 + cos(twist))/2.
    // At an odd multiple of 180 degrees the map is singular at mid-height:
    // every side pinches through the path axis and the faces cross.
    if 1.0 + cos <= 1e-9 {
        return Err(ShapeError::BadSweep {
            detail: format!(
                "the twist of {twist_deg} degrees is within 0.01 degrees of an odd multiple of \
                 180 degrees; at a 180-degree twist (modulo 360) the profile turns onto its \
                 opposite side and the ruled side faces pinch through the path axis and cross \
                 each other. Use a twist that is not an odd multiple of 180 degrees, or split \
                 the twist into shorter runs"
            ),
        });
    }
    let bottom: Vec<Vec3> = profile_points
        .iter()
        .map(|point| *point + path[0])
        .collect();
    let top: Vec<Vec3> = bottom
        .iter()
        .map(|point| {
            path[0] + rotate_about(*point - path[0], direction, cos, sin) + direction * length
        })
        .collect();
    let bottom_normal = profile_normal
        .normalized()
        .ok_or(ShapeError::DegenerateEdge)?;
    let top_normal = rotate_about(bottom_normal, direction, cos, sin);
    let count = bottom.len();
    let mut builder = ShapeBuilder::new();
    let bottom_ids: Vec<VertexId> = bottom
        .iter()
        .map(|point| builder.vertex_at(*point))
        .collect();
    let top_ids: Vec<VertexId> = top.iter().map(|point| builder.vertex_at(*point)).collect();
    let mut faces: Vec<usize> = Vec::new();
    let knots = KnotData::new(vec![0.0, 1.0], vec![2, 2]);
    for j in 0..count {
        let next = (j + 1) % count;
        let a = bottom[j];
        let b = bottom[next];
        let d = top[j];
        let c = top[next];
        let poles = vec![vec![a, b], vec![d, c]];
        let surface = BSplineSurface::new(1, 1, poles, None, &knots, &knots)?;
        let derivatives = surface.derivatives(0.5, 0.5)?;
        let (du, dv) = (derivatives.du, derivatives.dv);
        let normal = du.cross(dv);
        let edge_low = b - a;
        let edge_high = c - d;
        let outward_want = edge_low.cross(bottom_normal) + edge_high.cross(top_normal);
        let dot_out = normal.dot(outward_want);
        if dot_out.abs() <= 1e-12 * normal.norm() * outward_want.norm() {
            return bad(format!(
                "the sweep face at side {}-{} has zero area; the profile side must not be \
                 parallel to the path",
                j + 1,
                next + 1
            ));
        }
        let same_sense = dot_out > 0.0;
        let mut edges = vec![
            builder.line_walk(bottom_ids[j], top_ids[j])?,
            builder.line_walk(top_ids[j], top_ids[next])?,
            builder.line_walk(top_ids[next], bottom_ids[next])?,
            builder.line_walk(bottom_ids[next], bottom_ids[j])?,
        ];
        if !same_sense {
            edges.reverse();
            for edge in &mut edges {
                edge.forward = !edge.forward;
            }
        }
        let wire = Wire {
            outer: true,
            kind: WireKind::Edges(edges),
        };
        faces.push(builder.add_face(
            FaceSurface::BSpline(surface),
            FaceDomain::Rectangle {
                u0: 0.0,
                u1: 1.0,
                v0: 0.0,
                v1: 1.0,
            },
            same_sense,
            vec![wire],
        ));
    }
    // Caps: bottom faces against the path direction, top along it.
    let bottom_outward = if bottom_normal.dot(direction) > 0.0 {
        -bottom_normal
    } else {
        bottom_normal
    };
    let bottom_frame = Frame::with_x(bottom[0], bottom_outward, bottom[1] - bottom[0])?;
    let mut bottom_path = bottom_ids.clone();
    if newell(&bottom).dot(bottom_outward) < 0.0 {
        bottom_path.reverse();
    }
    faces.push(polygon_face(
        &mut builder,
        &bottom_path,
        FaceSurface::Plane(Plane::new(bottom_frame)),
    )?);
    let top_outward = if top_normal.dot(direction) > 0.0 {
        top_normal
    } else {
        -top_normal
    };
    let top_frame = Frame::with_x(top[0], top_outward, top[1] - top[0])?;
    let mut top_path = top_ids.clone();
    if newell(&top).dot(top_outward) < 0.0 {
        top_path.reverse();
    }
    faces.push(polygon_face(
        &mut builder,
        &top_path,
        FaceSurface::Plane(Plane::new(top_frame)),
    )?);
    let mut shape = builder.finish();
    shape.add_solid(Shell { faces }, SolidClass::General);
    Ok(shape)
}
