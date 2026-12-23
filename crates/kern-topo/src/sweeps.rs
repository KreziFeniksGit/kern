//! The sweeps: a polygon extruded along a vector, and a polygon revolved about
//! an axis.
//!
//! Ported from the meaning of OCCT `src/BRepPrimAPI/BRepPrimAPI_MakePrism.hxx`
//! and `BRepPrimAPI_MakeRevol.hxx` (tag V7_8_1), which sweep a face with
//! `BRepSweep_Prism` and `BRepSweep_Revol`. Changed for Rust on 2026-12-14:
//! the input is one closed polygon, the side faces are built from exact planes,
//! cylinders and cones, and each face's outward sense is decided by testing a
//! point just off the surface against the cross-section.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::f64::consts::TAU;

use kern_math::{Circle, Cone, Cylinder, Frame, Plane, Vec3};

use crate::error::ShapeError;
use crate::shape::{
    EdgeCurve, EdgeId, FaceDomain, FaceSurface, OrientedEdge, Shape, ShapeBuilder, Shell,
    SolidClass, VertexId, Wire, WireKind, line_loop,
};

/// Remove a repeated closing point, if the recipe wrote one.
fn corners(polygon: &[Vec3]) -> Vec<Vec3> {
    let mut points = polygon.to_vec();
    if points.len() >= 2 {
        let first = points[0];
        if points[points.len() - 1].distance(first) <= 1e-12 * (1.0 + first.norm()) {
            points.pop();
        }
    }
    points
}

fn check_polygon(points: &[Vec3], name: &'static str) -> Result<(), ShapeError> {
    if points.len() < 3 {
        return Err(ShapeError::InvalidParameter {
            name,
            value: points.len() as f64,
            reason: "a polygon needs at least three corners",
        });
    }
    for point in points {
        if !point.is_finite() {
            return Err(ShapeError::NotFinite);
        }
    }
    Ok(())
}

/// The area vector of a polygon: twice the enclosed area along its normal.
fn newell(points: &[Vec3]) -> Vec3 {
    let mut normal = Vec3::ZERO;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        normal = normal + a.cross(b);
    }
    normal * 0.5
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

fn require_planar(points: &[Vec3], name: &'static str) -> Result<Vec3, ShapeError> {
    let area = newell(points);
    let normal = area.normalized().ok_or(ShapeError::InvalidParameter {
        name,
        value: area.norm(),
        reason: "the polygon encloses no area (corners are collinear or repeated, or its sides cross); the outline must be a simple closed polygon",
    })?;
    let origin = points[0];
    let tolerance = 1e-7 * extent(points);
    for point in points {
        let distance = (*point - origin).dot(normal).abs();
        if distance > tolerance {
            return Err(ShapeError::InvalidParameter {
                name,
                value: distance,
                reason: "a corner is this many millimetres out of the plane of the other corners; every polygon corner must lie in one plane",
            });
        }
    }
    Ok(normal)
}

fn project(points: &[Vec3], frame: &Frame) -> Vec<(f64, f64)> {
    points
        .iter()
        .map(|point| {
            let offset = *point - frame.origin();
            (offset.dot(frame.x()), offset.dot(frame.y()))
        })
        .collect()
}

fn polygon_face(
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

/// Extrude a closed planar polygon along `vector`.
pub fn make_prism(polygon: &[Vec3], vector: Vec3) -> Result<Shape, ShapeError> {
    let points = corners(polygon);
    check_polygon(&points, "polygon")?;
    if !vector.is_finite() || vector.norm() == 0.0 {
        return Err(ShapeError::InvalidParameter {
            name: "vector",
            value: vector.norm(),
            reason: "the extrusion needs a finite, non-zero vector",
        });
    }
    let normal = require_planar(&points, "polygon")?;
    if normal.dot(vector).abs() <= 1e-12 * normal.norm() * vector.norm() {
        return Err(ShapeError::InvalidParameter {
            name: "vector",
            value: normal.dot(vector),
            reason: "the extrusion must leave the polygon's plane",
        });
    }
    // Walk the polygon counter-clockwise about the extrusion, so the side
    // faces built from consecutive corners face outwards.
    let mut points = points;
    if normal.dot(vector) < 0.0 {
        points.reverse();
    }
    let normal = require_planar(&points, "polygon")?;

    let mut builder = ShapeBuilder::new();
    let bottom: Vec<VertexId> = points
        .iter()
        .map(|point| builder.vertex_at(*point))
        .collect();
    let top: Vec<VertexId> = points
        .iter()
        .map(|point| builder.vertex_at(*point + vector))
        .collect();

    // The two caps, the bottom one reversed so its wire runs about -normal.
    let mut bottom_path = bottom.clone();
    bottom_path.reverse();
    let bottom_frame = Frame::with_x(
        builder.point_of(bottom_path[0]),
        -normal,
        builder.point_of(bottom_path[1]) - builder.point_of(bottom_path[0]),
    )?;
    let bottom_face = polygon_face(
        &mut builder,
        &bottom_path,
        FaceSurface::Plane(Plane::new(bottom_frame)),
    )?;

    let top_frame = Frame::with_x(
        builder.point_of(top[0]),
        normal,
        builder.point_of(top[1]) - builder.point_of(top[0]),
    )?;
    let top_face = polygon_face(
        &mut builder,
        &top,
        FaceSurface::Plane(Plane::new(top_frame)),
    )?;

    let mut faces = vec![bottom_face, top_face];
    let count = points.len();
    for i in 0..count {
        let j = (i + 1) % count;
        let a = builder.point_of(bottom[i]);
        let b = builder.point_of(bottom[j]);
        let outward = (b - a)
            .cross(vector)
            .normalized()
            .ok_or(ShapeError::DegenerateEdge)?;
        let frame = Frame::with_x(a, outward, b - a)?;
        let path = [bottom[i], bottom[j], top[j], top[i]];
        faces.push(polygon_face(
            &mut builder,
            &path,
            FaceSurface::Plane(Plane::new(frame)),
        )?);
    }

    let mut shape = builder.finish();
    shape.add_solid(
        Shell { faces },
        SolidClass::Prism {
            profile: points,
            vector,
        },
    );
    Ok(shape)
}

fn signed_area(polygon: &[(f64, f64)]) -> f64 {
    let mut sum = 0.0;
    for i in 0..polygon.len() {
        let a = polygon[i];
        let b = polygon[(i + 1) % polygon.len()];
        sum += a.0 * b.1 - b.0 * a.1;
    }
    0.5 * sum
}

/// Dot product of the natural normal of `surface` with `outward`.
fn natural_dot(surface: &FaceSurface, v: f64, outward: Vec3) -> Result<f64, ShapeError> {
    let (_, du, dv) = surface.d1(0.0, v)?;
    Ok(du.cross(dv).dot(outward))
}

fn wire_edges(edges: Vec<OrientedEdge>, flip: bool) -> Vec<OrientedEdge> {
    if !flip {
        return edges;
    }
    let mut edges = edges;
    edges.reverse();
    for edge in &mut edges {
        edge.forward = !edge.forward;
    }
    edges
}

fn add_revolved_face(
    builder: &mut ShapeBuilder,
    surface: FaceSurface,
    domain: FaceDomain,
    same_sense: bool,
    natural: Vec<Vec<OrientedEdge>>,
) -> Result<usize, ShapeError> {
    let wires = natural
        .into_iter()
        .enumerate()
        .map(|(index, edges)| Wire {
            outer: index == 0,
            kind: WireKind::Edges(wire_edges(edges, !same_sense)),
        })
        .collect();
    Ok(builder.add_face(surface, domain, same_sense, wires))
}

/// The boundary of a plane sector in the plane's own `(u, v)` parameters.
///
/// The sector is the part of the annulus between `inner` and `outer` swept
/// through `angle`, and the plane's parameters are plain polar coordinates in
/// that plane, so the loop is the outer arc, the radial side, the inner arc and
/// the other radial side. Only the validation samples this loop; the mass
/// integrates the exact arc and line wires.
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

/// Revolve a profile of straight segments through `angle` radians, less than a
/// full turn.
///
/// Every segment still sweeps the same kind of surface, but the two ends of the
/// sweep are now real faces: plane copies of the profile at angle zero and at
/// `angle`. Each arc is a partial circle on the plane through the axis, and a
/// horizontal segment sweeps a plane sector rather than a whole annulus.
fn revolve_partial(
    at: Vec3,
    dir: Vec3,
    radial: Vec3,
    cross_section: &[(f64, f64)],
    angle: f64,
    tolerance: f64,
) -> Result<Shape, ShapeError> {
    let count = cross_section.len();
    let radii: Vec<f64> = cross_section.iter().map(|corner| corner.0).collect();
    let heights: Vec<f64> = cross_section.iter().map(|corner| corner.1).collect();
    // The frame the full turn uses has X along `radial` and Y along `dir X X`;
    // rotating about the axis moves a point along that same Y.
    let tangent = dir.cross(radial);
    let at_point = |i: usize, phi: f64| {
        at + dir * heights[i] + radial * (radii[i] * phi.cos()) + tangent * (radii[i] * phi.sin())
    };
    let mut builder = ShapeBuilder::new();
    let mut start = Vec::with_capacity(count);
    let mut end = Vec::with_capacity(count);
    for i in 0..count {
        start.push(builder.vertex_at(at_point(i, 0.0)));
        end.push(builder.vertex_at(at_point(i, angle)));
    }
    let mut arcs: Vec<Option<EdgeId>> = Vec::with_capacity(count);
    for i in 0..count {
        if radii[i] > tolerance {
            let frame = Frame::with_x(at + dir * heights[i], dir, radial)?;
            let circle = Circle::new(frame, radii[i])?;
            arcs.push(Some(builder.add_edge(
                EdgeCurve::Circle(circle),
                0.0,
                angle,
                start[i],
                end[i],
            )));
        } else {
            arcs.push(None);
        }
    }

    let mut faces = Vec::with_capacity(count + 2);
    for i in 0..count {
        let j = (i + 1) % count;
        let (ri, rj) = (radii[i], radii[j]);
        let (zi, zj) = (heights[i], heights[j]);
        if ri <= tolerance && rj <= tolerance {
            // This segment lies on the axis and sweeps nothing. Its two ends
            // are still on the caps, which share the edge between them.
            continue;
        }
        if (zi - zj).abs() <= tolerance {
            // A horizontal segment sweeps a plane sector. Parameterize the
            // plane as the full turn does: X along `radial`, so `(u, v)` is
            // the radius and the angle in that plane.
            let frame = Frame::with_x(at + dir * zi, dir, radial)?;
            let surface = FaceSurface::Plane(Plane::new(frame));
            let (outer, inner) = if ri >= rj { (i, j) } else { (j, i) };
            let mut edges = Vec::with_capacity(4);
            if let Some(edge) = arcs[outer] {
                edges.push(OrientedEdge {
                    edge,
                    forward: true,
                });
            }
            edges.push(builder.line_walk(end[outer], end[inner])?);
            if let Some(edge) = arcs[inner] {
                edges.push(OrientedEdge {
                    edge,
                    forward: false,
                });
            }
            edges.push(builder.line_walk(start[inner], start[outer])?);
            let domain = FaceDomain::Trimmed {
                loops: vec![sector_loop(ri.max(rj), ri.min(rj), angle)],
            };
            // The cross-section is counter-clockwise in (radius, height), so
            // its outward normal is to the right of the edge: along the axis
            // for a horizontal edge that runs towards the axis.
            faces.push(add_revolved_face(
                &mut builder,
                surface,
                domain,
                ri > rj,
                vec![edges],
            )?);
            continue;
        }

        let low = if zi < zj { i } else { j };
        let high = if zi < zj { j } else { i };
        let (rl, rh) = (radii[low], radii[high]);
        let (zl, zh) = (heights[low], heights[high]);
        let base = Frame::with_x(at + dir * zl, dir, radial)?;
        let surface = if (rh - rl).abs() <= tolerance {
            FaceSurface::Cylinder(Cylinder::new(base, rl)?)
        } else {
            FaceSurface::Cone(Cone::new(base, rl, (rh - rl).atan2(zh - zl))?)
        };
        let slant = ((zh - zl) * (zh - zl) + (rh - rl) * (rh - rl)).sqrt();
        let domain = FaceDomain::Rectangle {
            u0: 0.0,
            u1: angle,
            v0: 0.0,
            v1: slant,
        };
        let mut edges = Vec::with_capacity(4);
        if let Some(edge) = arcs[low] {
            edges.push(OrientedEdge {
                edge,
                forward: true,
            });
        }
        edges.push(builder.line_walk(end[low], end[high])?);
        if let Some(edge) = arcs[high] {
            edges.push(OrientedEdge {
                edge,
                forward: false,
            });
        }
        edges.push(builder.line_walk(start[high], start[low])?);
        // Outward is to the right of the edge's travel in the (r, z) plane.
        let outward = radial * (zj - zi) + dir * (-(rj - ri));
        let same_sense = natural_dot(&surface, 0.5 * slant, outward)? > 0.0;
        faces.push(add_revolved_face(
            &mut builder,
            surface,
            domain,
            same_sense,
            vec![edges],
        )?);
    }

    // The two ends of the sweep. The outward normal at angle zero is against
    // the direction of rotation; at `angle` it is with it. The plane frames are
    // chosen so that normal is their Z, the wire can run counter-clockwise and
    // the face needs no sense flip.
    let end_tangent = tangent * angle.cos() - radial * angle.sin();
    let end_radial = radial * angle.cos() + tangent * angle.sin();
    let cap0 = Frame::with_x(at, -tangent, radial)?;
    let cap1 = Frame::with_x(at, end_tangent, end_radial)?;
    let cap0_points: Vec<(f64, f64)> = cross_section.to_vec();
    let mirror_points: Vec<(f64, f64)> = radii
        .iter()
        .zip(heights.iter())
        .map(|(r, z)| (*r, -*z))
        .collect();
    let mut cap0_wire = Vec::with_capacity(count);
    let mut cap1_wire = Vec::with_capacity(count);
    for i in 0..count {
        let j = (i + 1) % count;
        cap0_wire.push(builder.line_walk(start[i], start[j])?);
    }
    // The second cap's chart is mirrored in `v`, so its counter-clockwise
    // boundary walks the profile the other way round.
    for step in 0..count {
        let a = (count - step) % count;
        let b = (count - step + count - 1) % count;
        cap1_wire.push(builder.line_walk(end[a], end[b])?);
    }
    faces.push(builder.add_face(
        FaceSurface::Plane(Plane::new(cap0)),
        FaceDomain::Polygon {
            points: cap0_points,
        },
        true,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(cap0_wire),
        }],
    ));
    faces.push(builder.add_face(
        FaceSurface::Plane(Plane::new(cap1)),
        FaceDomain::Polygon {
            points: mirror_points,
        },
        true,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(cap1_wire),
        }],
    ));

    let mut shape = builder.finish();
    shape.add_solid(Shell { faces }, SolidClass::General);
    Ok(shape)
}

/// Revolve a closed planar polygon about the axis through the origin along
/// `dir`. A full turn makes one closed sweep; a smaller angle adds the two
/// plane end caps.
pub fn make_revolve(
    polygon: &[Vec3],
    at: Vec3,
    dir: Vec3,
    angle_deg: f64,
) -> Result<Shape, ShapeError> {
    let points = corners(polygon);
    check_polygon(&points, "polygon")?;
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

    let normal = require_planar(&points, "polygon")?;
    if normal.dot(dir).abs() > 1e-7 {
        return Err(ShapeError::InvalidParameter {
            name: "polygon",
            value: normal.dot(dir),
            reason: "the polygon must lie in a plane that contains the revolve axis",
        });
    }
    if (at - points[0]).dot(normal).abs() > 1e-7 * extent(&points) {
        return Err(ShapeError::InvalidParameter {
            name: "polygon",
            value: (at - points[0]).dot(normal),
            reason: "the polygon's plane must contain the revolve axis",
        });
    }

    // Work in coordinates about the axis point; the recipes default it to the
    // origin, and the golden revolve does too.
    let local: Vec<Vec3> = points.iter().map(|point| *point - at).collect();
    let mut radial = normal
        .cross(dir)
        .normalized()
        .ok_or(ShapeError::DegenerateEdge)?;
    let mut radii: Vec<f64> = local.iter().map(|point| point.dot(radial)).collect();
    if radii.iter().all(|r| *r <= 0.0) {
        radial = -radial;
        radii = local.iter().map(|point| point.dot(radial)).collect();
    }
    let tolerance = 1e-9 * extent(&points);
    if radii.iter().any(|r| *r < -tolerance) {
        return Err(ShapeError::InvalidParameter {
            name: "polygon",
            value: radii.iter().fold(0.0_f64, |a, b| a.min(*b)),
            reason: "a corner lies this many millimetres past the revolve axis; every corner must stay on one side of the axis (for the default z axis, x >= 0)",
        });
    }
    let mut radii: Vec<f64> = radii.iter().map(|r| r.max(0.0)).collect();
    let mut heights: Vec<f64> = local.iter().map(|point| point.dot(dir)).collect();

    let plane_points: Vec<(f64, f64)> =
        radii.iter().copied().zip(heights.iter().copied()).collect();
    if signed_area(&plane_points) < 0.0 {
        radii.reverse();
        heights.reverse();
    }
    let cross_section: Vec<(f64, f64)> =
        radii.iter().copied().zip(heights.iter().copied()).collect();
    if signed_area(&cross_section).abs() <= 1e-15 * extent(&points) {
        return Err(ShapeError::InvalidParameter {
            name: "polygon",
            value: signed_area(&cross_section),
            reason: "the polygon has no area",
        });
    }

    if (angle_deg - 360.0).abs() > 1e-12 {
        return revolve_partial(
            at,
            dir,
            radial,
            &cross_section,
            angle_deg.to_radians(),
            tolerance,
        );
    }

    let mut builder = ShapeBuilder::new();
    let count = radii.len();
    let mut vertices = Vec::with_capacity(count);
    let mut circles: Vec<Option<EdgeId>> = Vec::with_capacity(count);
    for i in 0..count {
        let axis_point = at + dir * heights[i];
        let point = axis_point + radial * radii[i];
        vertices.push(builder.vertex_at(point));
        if radii[i] > tolerance {
            let frame = Frame::with_x(axis_point, dir, radial)?;
            circles.push(Some(builder.circle_edge(frame, radii[i])?));
        } else {
            circles.push(None);
        }
    }

    let mut faces = Vec::with_capacity(count);
    for i in 0..count {
        let j = (i + 1) % count;
        let (ri, rj) = (radii[i], radii[j]);
        let (zi, zj) = (heights[i], heights[j]);
        if ri <= tolerance && rj <= tolerance {
            // This edge lies on the axis and sweeps nothing.
            continue;
        }
        if (zi - zj).abs() <= tolerance {
            // A horizontal edge sweeps an annular plane (or a disk).
            let (inner, outer) = if ri <= rj { (ri, rj) } else { (rj, ri) };
            let frame = Frame::with_x(at + dir * zi, dir, radial)?;
            let surface = FaceSurface::Plane(Plane::new(frame));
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
                let inner_edge =
                    circles[if ri >= rj { j } else { i }].ok_or(ShapeError::DegenerateEdge)?;
                natural.push(vec![OrientedEdge {
                    edge: inner_edge,
                    forward: false,
                }]);
            }
            faces.push(add_revolved_face(
                &mut builder,
                surface,
                domain,
                ri > rj,
                natural,
            )?);
            continue;
        }

        // A non-horizontal edge sweeps a cylinder or a cone. Parameterize from
        // the lower end so the surface's Z is the revolve axis and v grows up.
        let low = if zi < zj { i } else { j };
        let high = if zi < zj { j } else { i };
        let (rl, rh) = (radii[low], radii[high]);
        let (zl, zh) = (heights[low], heights[high]);
        let base = Frame::with_x(at + dir * zl, dir, radial)?;
        let surface = if (rh - rl).abs() <= tolerance {
            FaceSurface::Cylinder(Cylinder::new(base, rl)?)
        } else {
            FaceSurface::Cone(Cone::new(base, rl, (rh - rl).atan2(zh - zl))?)
        };
        let slant = ((zh - zl) * (zh - zl) + (rh - rl) * (rh - rl)).sqrt();
        let domain = FaceDomain::Rectangle {
            u0: 0.0,
            u1: TAU,
            v0: 0.0,
            v1: slant,
        };
        let seam = builder.line_walk(vertices[low], vertices[high])?;
        let mut edges = Vec::with_capacity(4);
        if let Some(circle) = circles[low] {
            edges.push(OrientedEdge {
                edge: circle,
                forward: true,
            });
        }
        edges.push(seam);
        if let Some(circle) = circles[high] {
            edges.push(OrientedEdge {
                edge: circle,
                forward: false,
            });
        }
        edges.push(OrientedEdge {
            edge: seam.edge,
            forward: !seam.forward,
        });
        let outward = radial * (zj - zi) + dir * (-(rj - ri));
        let same_sense = natural_dot(&surface, 0.5 * slant, outward)? > 0.0;
        faces.push(add_revolved_face(
            &mut builder,
            surface,
            domain,
            same_sense,
            vec![edges],
        )?);
    }

    // Axis corners swept by nothing are not part of the solid.
    builder.prune_unused();
    let mut shape = builder.finish();
    shape.add_solid(Shell { faces }, SolidClass::General);
    Ok(shape)
}
