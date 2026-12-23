//! Moving a solid without rebuilding it.
//!
//! A rigid placement (a shift, a turn, or a reflection) and a uniform scale
//! keep every elementary surface elementary: a plane stays a plane, a
//! cylinder stays a cylinder with a scaled radius, and a B-spline keeps its
//! poles moved. The transform therefore copies the shape and moves its
//! geometry; topology, face senses and shared edges do not change.
//!
//! One subtlety is the chart. A reflection reverses handedness, so the
//! transformed frame turns its `v` axis round (for a plane) or its `u` angle
//! round (for a cylinder, cone, sphere or torus). The stored chart domains and
//! the parameter ranges of conic edges are turned the same way, which keeps
//! every vertex on its curve and every face region on its surface.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use kern_math::{
    BSplineCurve, Circle, Cone, Cylinder, Ellipse, Frame, Hyperbola, KnotData, Line, Parabola,
    Plane, Sphere, Torus, Transform, Vec3,
};

use crate::error::ShapeError;
use crate::shape::{EdgeCurve, FaceDomain, FaceSurface, Shape, SolidClass};

/// Apply `placement` to every point, curve, surface and classification rule of
/// `shape`.
pub fn transform_shape(shape: &Shape, placement: &Transform) -> Result<Shape, ShapeError> {
    let factor = placement.scale().abs();
    let mirror = placement.reverses_orientation();
    if !factor.is_finite() || factor <= 0.0 {
        return Err(ShapeError::InvalidParameter {
            name: "scale",
            value: factor,
            reason: "a transform must keep distances positive and finite",
        });
    }
    let mut out = shape.clone();
    let mut swapped = vec![false; shape.edges.len()];
    for vertex in &mut out.vertices {
        vertex.point = placement.apply_point(vertex.point);
    }
    for (id, edge) in out.edges.iter_mut().enumerate() {
        let (first, last, swap) =
            transformed_range(&edge.curve, edge.first, edge.last, factor, mirror);
        edge.curve = transformed_curve(&edge.curve, placement)?;
        edge.first = first;
        edge.last = last;
        swapped[id] = swap;
        if swap {
            std::mem::swap(&mut edge.start, &mut edge.end);
        }
    }
    for face in &mut out.faces {
        let surface = transformed_surface(&face.surface, placement)?;
        let chart_flipped = mirror && matches!(face.surface, FaceSurface::BSpline(_));
        face.domain = transformed_domain(&face.domain, &surface, factor, mirror);
        face.surface = surface;
        if chart_flipped {
            // A B-spline's poles are moved as they are, so its chart keeps
            // its parameters while a reflection turns the natural normal
            // against the reflected outward side.
            face.same_sense = !face.same_sense;
        }
        if mirror {
            // A reflection turns every boundary loop the other way round in
            // space. Reverse each wire so the face interior stays on the left
            // when seen from outside.
            for wire in &mut face.wires {
                if let crate::shape::WireKind::Edges(edges) = &mut wire.kind {
                    edges.reverse();
                    for edge in edges {
                        // A conic's stored start and end were swapped above, so
                        // its `forward` already walks the other way; every
                        // other edge needs its direction turned explicitly.
                        if !swapped[edge.edge] {
                            edge.forward = !edge.forward;
                        }
                    }
                }
            }
        }
    }
    for solid in &mut out.solids {
        solid.class = transformed_class(&solid.class, placement, factor)?;
    }
    crate::thread_carry::ThreadNote::moved(shape, &mut out, placement);
    Ok(out)
}

/// The new parameter range of an edge, and whether its ends must change
/// places. A conic's parameter is an angle (or the hyperbolic analogue), so a
/// reflection runs it the other way; a line's and a parabola's parameter is a
/// length, so a scale multiplies it.
fn transformed_range(
    curve: &EdgeCurve,
    first: f64,
    last: f64,
    factor: f64,
    mirror: bool,
) -> (f64, f64, bool) {
    match curve {
        EdgeCurve::Line(_) => (first * factor, last * factor, false),
        EdgeCurve::Parabola(_) if mirror => (-last * factor, -first * factor, true),
        EdgeCurve::Parabola(_) => (first * factor, last * factor, false),
        EdgeCurve::Circle(_) | EdgeCurve::Ellipse(_) | EdgeCurve::Hyperbola(_) if mirror => {
            (-last, -first, true)
        }
        EdgeCurve::Circle(_) | EdgeCurve::Ellipse(_) | EdgeCurve::Hyperbola(_) => {
            (first, last, false)
        }
        EdgeCurve::BSpline(_) => (first, last, false),
    }
}

fn transformed_curve(curve: &EdgeCurve, placement: &Transform) -> Result<EdgeCurve, ShapeError> {
    let factor = placement.scale().abs();
    Ok(match curve {
        EdgeCurve::Line(line) => EdgeCurve::Line(Line::new(
            placement.apply_point(line.origin()),
            placement.apply_vector(line.direction()),
        )?),
        EdgeCurve::Circle(circle) => EdgeCurve::Circle(Circle::new(
            transformed_frame(circle.frame(), placement)?,
            circle.radius() * factor,
        )?),
        EdgeCurve::Ellipse(ellipse) => {
            let (major, minor) = ellipse.radii();
            EdgeCurve::Ellipse(Ellipse::new(
                transformed_frame(ellipse.frame(), placement)?,
                major * factor,
                minor * factor,
            )?)
        }
        EdgeCurve::Hyperbola(hyperbola) => {
            let (major, minor) = hyperbola.radii();
            EdgeCurve::Hyperbola(Hyperbola::new(
                transformed_frame(hyperbola.frame(), placement)?,
                major * factor,
                minor * factor,
            )?)
        }
        EdgeCurve::Parabola(parabola) => EdgeCurve::Parabola(Parabola::new(
            transformed_frame(parabola.frame(), placement)?,
            parabola.focal() * factor,
        )?),
        EdgeCurve::BSpline(spline) => EdgeCurve::BSpline(transformed_spline(spline, placement)?),
    })
}

fn transformed_spline(
    spline: &BSplineCurve,
    placement: &Transform,
) -> Result<BSplineCurve, ShapeError> {
    let poles = spline
        .poles()
        .iter()
        .map(|pole| placement.apply_point(*pole))
        .collect();
    let weights = spline.weights().map(|weights| weights.to_vec());
    Ok(BSplineCurve::new(
        spline.degree(),
        poles,
        weights,
        &compact_knots(spline.expanded_knots()),
    )?)
}

/// A `KnotData` with the same expanded knot vector.
fn compact_knots(expanded: &[f64]) -> KnotData {
    let mut knots = Vec::new();
    let mut mults = Vec::new();
    for &knot in expanded {
        match knots.last() {
            Some(&last) if last == knot => {
                if let Some(count) = mults.last_mut() {
                    *count += 1;
                }
            }
            _ => {
                knots.push(knot);
                mults.push(1);
            }
        }
    }
    KnotData::new(knots, mults)
}

fn transformed_surface(
    surface: &FaceSurface,
    placement: &Transform,
) -> Result<FaceSurface, ShapeError> {
    let factor = placement.scale().abs();
    Ok(match surface {
        FaceSurface::Plane(plane) => {
            FaceSurface::Plane(Plane::new(transformed_frame(plane.frame(), placement)?))
        }
        FaceSurface::Cylinder(cylinder) => FaceSurface::Cylinder(Cylinder::new(
            transformed_frame(cylinder.frame(), placement)?,
            cylinder.radius() * factor,
        )?),
        FaceSurface::Cone(cone) => {
            let (radius, half_angle) = cone.shape();
            FaceSurface::Cone(Cone::new(
                transformed_frame(cone.frame(), placement)?,
                radius * factor,
                half_angle,
            )?)
        }
        FaceSurface::Sphere(sphere) => FaceSurface::Sphere(Sphere::new(
            transformed_frame(sphere.frame(), placement)?,
            sphere.radius() * factor,
        )?),
        FaceSurface::Torus(torus) => {
            let (major, minor) = torus.radii();
            FaceSurface::Torus(Torus::new(
                transformed_frame(torus.frame(), placement)?,
                major * factor,
                minor * factor,
            )?)
        }
        FaceSurface::BSpline(surface) => {
            let poles = surface
                .poles()
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|pole| placement.apply_point(*pole))
                        .collect()
                })
                .collect();
            let weights = surface.weights().map(|grid| grid.to_vec());
            let knots_u = compact_knots(surface.expanded_knots_u());
            let knots_v = compact_knots(surface.expanded_knots_v());
            let (degree_u, degree_v) = surface.degrees();
            FaceSurface::BSpline(kern_math::BSplineSurface::new(
                degree_u, degree_v, poles, weights, &knots_u, &knots_v,
            )?)
        }
    })
}

/// A frame moved by a placement. A reflection keeps the main (Z) axis and the
/// X hint reflected, so the frame is right-handed again; the chart's other
/// coordinate then runs the opposite way, which the domains below account for.
fn transformed_frame(frame: &Frame, placement: &Transform) -> Result<Frame, ShapeError> {
    Ok(Frame::with_x(
        placement.apply_point(frame.origin()),
        placement.apply_vector(frame.z()),
        placement.apply_vector(frame.x()),
    )?)
}

fn transformed_domain(
    domain: &FaceDomain,
    surface: &FaceSurface,
    factor: f64,
    mirror: bool,
) -> FaceDomain {
    if matches!(surface, FaceSurface::BSpline(_)) {
        // Moving all poles by the same affine map keeps a B-spline's knot
        // vectors and parameter chart, so its domain does not change.
        return domain.clone();
    }
    let plane = matches!(surface, FaceSurface::Plane(_));
    let scaled = |value: f64| value * factor;
    match domain {
        FaceDomain::Rectangle { u0, u1, v0, v1 } => {
            let (u0, u1, v0, v1) = if plane {
                (scaled(*u0), scaled(*u1), scaled(*v0), scaled(*v1))
            } else {
                // On a cylinder, cone, sphere or torus, u is an angle and v
                // is the distance along the axis or the tube's angle. Only a
                // cone and a cylinder have a length in v.
                match surface {
                    FaceSurface::Cylinder(_) | FaceSurface::Cone(_) => {
                        (*u0, *u1, scaled(*v0), scaled(*v1))
                    }
                    _ => (*u0, *u1, *v0, *v1),
                }
            };
            // The transformed frame keeps `x` and reverses `y`, so on a plane
            // the `v` coordinate runs the other way and `u` does not; on a
            // surface of revolution the roles swap and the angle `u` runs the
            // other way.
            FaceDomain::Rectangle {
                u0: if mirror && !plane { -u1 } else { u0 },
                u1: if mirror && !plane { -u0 } else { u1 },
                v0: if mirror && plane { -v1 } else { v0 },
                v1: if mirror && plane { -v0 } else { v1 },
            }
        }
        FaceDomain::Disk { radius } => FaceDomain::Disk {
            radius: scaled(*radius),
        },
        FaceDomain::Annulus { inner, outer } => FaceDomain::Annulus {
            inner: scaled(*inner),
            outer: scaled(*outer),
        },
        FaceDomain::Polygon { points } => {
            let length_v = matches!(
                surface,
                FaceSurface::Plane(_) | FaceSurface::Cylinder(_) | FaceSurface::Cone(_)
            );
            let mut points: Vec<(f64, f64)> = points
                .iter()
                .map(|&(u, v)| chart_point(u, v, plane, length_v, factor, mirror))
                .collect();
            if mirror {
                points.reverse();
            }
            FaceDomain::Polygon { points }
        }
        FaceDomain::Whole => FaceDomain::Whole,
        FaceDomain::Trimmed { loops } => FaceDomain::Trimmed {
            loops: transformed_loops(loops, surface, factor, mirror),
        },
        FaceDomain::Complement { loops } => FaceDomain::Complement {
            loops: transformed_loops(loops, surface, factor, mirror),
        },
    }
}

/// One chart point after a uniform scale and, for a reflection, the parameter
/// that runs the other way. On a plane both chart coordinates are lengths; on a
/// cylinder or cone only `v` is a length and `u` is an angle; on a sphere or
/// torus both are angles.
fn chart_point(
    u: f64,
    v: f64,
    plane: bool,
    length_v: bool,
    factor: f64,
    mirror: bool,
) -> (f64, f64) {
    let u = if plane { u * factor } else { u };
    let v = if plane || length_v { v * factor } else { v };
    if mirror {
        if plane { (u, -v) } else { (-u, v) }
    } else {
        (u, v)
    }
}

fn transformed_loops(
    loops: &[Vec<(f64, f64)>],
    surface: &FaceSurface,
    factor: f64,
    mirror: bool,
) -> Vec<Vec<(f64, f64)>> {
    let plane = matches!(surface, FaceSurface::Plane(_));
    let length_v = matches!(
        surface,
        FaceSurface::Plane(_) | FaceSurface::Cylinder(_) | FaceSurface::Cone(_)
    );
    loops
        .iter()
        .map(|loop_points| {
            let mut points: Vec<(f64, f64)> = loop_points
                .iter()
                .map(|&(u, v)| chart_point(u, v, plane, length_v, factor, mirror))
                .collect();
            if mirror {
                // The chart map above reverses the plane's orientation, so a
                // loop that was counter-clockwise is clockwise until its
                // order is turned round too.
                points.reverse();
            }
            points
        })
        .collect()
}

/// A box from one corner and its three edge vectors, which need not be
/// axis-aligned. The frame is made right-handed; a reflection flips one axis
/// and moves the corner to the opposite side so the extents stay positive.
fn oriented_box(
    origin: Vec3,
    edge_x: Vec3,
    edge_y: Vec3,
    edge_z: Vec3,
) -> Result<SolidClass, ShapeError> {
    let sx = edge_x.norm();
    let sy = edge_y.norm();
    let sz = edge_z.norm();
    if !(sx.is_finite() && sy.is_finite() && sz.is_finite()) || sx <= 0.0 || sy <= 0.0 || sz <= 0.0
    {
        return Ok(SolidClass::General);
    }
    let ux = edge_x / sx;
    let uy = edge_y / sy;
    let uz = edge_z / sz;
    let frame = if ux.cross(uy).dot(uz) >= 0.0 {
        Frame::with_x(origin, uz, ux)?
    } else {
        // Flipping Z makes the frame right-handed; the corner moves to the
        // opposite side along Z so the same box is covered with a positive
        // extent along the frame's -Z axis. The frame's Y stays along Y.
        Frame::with_x(origin + uz * sz, -uz, ux)?
    };
    Ok(SolidClass::OrientedBox {
        frame,
        size: Vec3::new(sx, sy, sz),
    })
}

fn transformed_class(
    class: &SolidClass,
    placement: &Transform,
    factor: f64,
) -> Result<SolidClass, ShapeError> {
    Ok(match class {
        // A box stays a box under any rotation by a multiple of 90 degrees
        // (possibly with its axes permuted) and under a reflection, so its
        // class can stay exact and the membership test stays a comparison of
        // bounds. Any other linear part turns it into a general solid.
        SolidClass::Box { origin, size } => {
            match transformed_box(*origin, *size, placement, factor) {
                Some((origin, size)) => SolidClass::Box { origin, size },
                None => oriented_box(
                    placement.apply_point(*origin),
                    placement.apply_vector(Vec3::X) * size.x,
                    placement.apply_vector(Vec3::Y) * size.y,
                    placement.apply_vector(Vec3::Z) * size.z,
                )?,
            }
        }
        SolidClass::OrientedBox { frame, size } => oriented_box(
            placement.apply_point(frame.origin()),
            placement.apply_vector(frame.x()) * size.x,
            placement.apply_vector(frame.y()) * size.y,
            placement.apply_vector(frame.z()) * size.z,
        )?,
        SolidClass::Cylinder {
            frame,
            radius,
            height,
        } => SolidClass::Cylinder {
            frame: transformed_frame(frame, placement)?,
            radius: radius * factor,
            height: height * factor,
        },
        SolidClass::Sphere { center, radius } => SolidClass::Sphere {
            center: placement.apply_point(*center),
            radius: radius * factor,
        },
        SolidClass::Cone {
            frame,
            radius1,
            radius2,
            height,
        } => SolidClass::Cone {
            frame: transformed_frame(frame, placement)?,
            radius1: radius1 * factor,
            radius2: radius2 * factor,
            height: height * factor,
        },
        SolidClass::Torus {
            frame,
            major,
            minor,
        } => SolidClass::Torus {
            frame: transformed_frame(frame, placement)?,
            major: major * factor,
            minor: minor * factor,
        },
        SolidClass::Prism { profile, vector } => SolidClass::Prism {
            profile: profile
                .iter()
                .map(|point| placement.apply_point(*point))
                .collect(),
            vector: placement.apply_vector(*vector),
        },
        // A compound can only be tested from its leaves' classes, so when one
        // leaf loses its exact class (a box turned off the axes), the whole
        // solid becomes general and membership falls back to ray casting the
        // B-rep. Leaving a `General` inside a `Fuse` would make the validator
        // refuse a shape that is in fact closed.
        SolidClass::Fuse(operands) => {
            let transformed = operands
                .iter()
                .map(|operand| transformed_class(operand, placement, factor))
                .collect::<Result<Vec<_>, _>>()?;
            if transformed.iter().any(is_general) {
                SolidClass::General
            } else {
                SolidClass::Fuse(transformed)
            }
        }
        SolidClass::Common(operands) => {
            let transformed = operands
                .iter()
                .map(|operand| transformed_class(operand, placement, factor))
                .collect::<Result<Vec<_>, _>>()?;
            if transformed.iter().any(is_general) {
                SolidClass::General
            } else {
                SolidClass::Common(transformed)
            }
        }
        SolidClass::Cut(base, tools) => {
            let transformed_base = transformed_class(base, placement, factor)?;
            let transformed_tools = tools
                .iter()
                .map(|tool| transformed_class(tool, placement, factor))
                .collect::<Result<Vec<_>, _>>()?;
            if is_general(&transformed_base) || transformed_tools.iter().any(is_general) {
                SolidClass::General
            } else {
                SolidClass::Cut(Box::new(transformed_base), transformed_tools)
            }
        }
        // A profile prism has arcs in its own chart; a general rigid or scaled
        // image no longer matches a primitive, so it falls back to ray casting.
        SolidClass::ProfilePrism { .. } | SolidClass::General => SolidClass::General,
    })
}

/// Whether a class leaf needs the shape (not the class) to answer membership.
fn is_general(class: &SolidClass) -> bool {
    matches!(class, SolidClass::General)
}

/// Whether the linear part is a signed permutation times `factor`, which is
/// what keeps an axis-aligned box axis-aligned (a rotation by a multiple of 90
/// degrees, a reflection, or a uniform scale).
fn axis_aligned(placement: &Transform, factor: f64) -> bool {
    let linear = placement.linear().rows;
    // Only round-off, not a real tiny tilt, may turn a box into an
    // axis-aligned one: a 1e-9 rad tilt still moves a face by more than the
    // kernel's vertex tolerance, and dropping it makes two boxes sharing a
    // face miss each other by a sliver at the boolean.
    let tolerance = 1e-12 * (1.0 + factor);
    let mut rows = [false; 3];
    let mut columns = [false; 3];
    for row in 0..3 {
        let mut non_zero = 0;
        for column in 0..3 {
            let value = linear[row][column];
            if value.abs() > tolerance {
                if (value.abs() - factor).abs() > tolerance {
                    return false;
                }
                non_zero += 1;
                if columns[column] {
                    return false;
                }
                columns[column] = true;
            }
        }
        if non_zero != 1 {
            return false;
        }
        rows[row] = true;
    }
    rows.iter().all(|&used| used) && columns.iter().all(|&used| used) && factor > 0.0
}

/// The bounds of a box after an axis-preserving placement, or `None` when the
/// placement tilts it off the axes.
fn transformed_box(
    origin: Vec3,
    size: Vec3,
    placement: &Transform,
    factor: f64,
) -> Option<(Vec3, Vec3)> {
    if !axis_aligned(placement, factor) {
        return None;
    }
    let mut low = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut high = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for corner in 0..8 {
        let along = |bit: usize, length: f64| if corner & bit == 0 { 0.0 } else { length };
        let moved = placement.apply_point(Vec3::new(
            origin.x + along(1, size.x),
            origin.y + along(2, size.y),
            origin.z + along(4, size.z),
        ));
        low = Vec3::new(low.x.min(moved.x), low.y.min(moved.y), low.z.min(moved.z));
        high = Vec3::new(
            high.x.max(moved.x),
            high.y.max(moved.y),
            high.z.max(moved.z),
        );
    }
    let size = high - low;
    (size.x > 0.0 && size.y > 0.0 && size.z > 0.0).then_some((low, size))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::primitives::{make_box, make_cylinder};
    use crate::{mass_properties, validate};
    use kern_math::Vec3;
    use std::f64::consts::FRAC_PI_2;

    #[test]
    fn a_shifted_box_keeps_its_volume_and_moves_its_corners() {
        let shape = make_box(Vec3::new(10.0, 20.0, 30.0), Vec3::ZERO).unwrap();
        let moved =
            transform_shape(&shape, &Transform::translation(Vec3::new(5.0, -2.0, 7.0))).unwrap();
        let mass = mass_properties(&moved).unwrap();
        assert!((mass.volume - 6000.0).abs() < 1e-9);
        let (low, high) = crate::bounds(&moved).unwrap();
        assert!((low - Vec3::new(5.0, -2.0, 7.0)).norm() < 1e-9, "{low}");
        assert!((high - Vec3::new(15.0, 18.0, 37.0)).norm() < 1e-9, "{high}");
        validate(&moved).unwrap();
    }

    #[test]
    fn a_turned_box_has_the_same_volume_and_stays_closed() {
        let shape = make_box(Vec3::new(10.0, 20.0, 30.0), Vec3::ZERO).unwrap();
        let turned = transform_shape(
            &shape,
            &Transform::rotation_about(Vec3::Z, FRAC_PI_2, Vec3::new(10.0, 0.0, 0.0)).unwrap(),
        )
        .unwrap();
        let mass = mass_properties(&turned).unwrap();
        assert!((mass.volume - 6000.0).abs() < 1e-9);
        validate(&turned).unwrap();
    }

    #[test]
    fn a_scaled_cylinder_scales_its_volume_by_the_cube() {
        let shape = make_cylinder(3.0, 10.0, Vec3::ZERO, Vec3::Z).unwrap();
        let scaled = transform_shape(&shape, &Transform::uniform_scale(2.5).unwrap()).unwrap();
        let mass = mass_properties(&scaled).unwrap();
        let expected = std::f64::consts::PI * 3.0_f64.powi(2) * 10.0 * 2.5_f64.powi(3);
        assert!(
            (mass.volume - expected).abs() / expected < 1e-12,
            "{}",
            mass.volume
        );
        validate(&scaled).unwrap();
    }

    #[test]
    fn a_mirrored_box_is_the_same_box_on_the_other_side() {
        let shape = make_box(Vec3::new(10.0, 20.0, 30.0), Vec3::ZERO).unwrap();
        let mirrored =
            transform_shape(&shape, &Transform::reflection(Vec3::ZERO, Vec3::X).unwrap()).unwrap();
        let mass = mass_properties(&mirrored).unwrap();
        assert!((mass.volume - 6000.0).abs() < 1e-9);
        let (low, high) = crate::bounds(&mirrored).unwrap();
        assert!((low - Vec3::new(-10.0, 0.0, 0.0)).norm() < 1e-9, "{low}");
        assert!((high - Vec3::new(0.0, 20.0, 30.0)).norm() < 1e-9, "{high}");
        validate(&mirrored).unwrap();
    }

    #[test]
    fn a_mirrored_cylinder_keeps_its_closed_walls() {
        let shape = make_cylinder(3.0, 10.0, Vec3::ZERO, Vec3::Z).unwrap();
        let mirrored =
            transform_shape(&shape, &Transform::reflection(Vec3::ZERO, Vec3::X).unwrap()).unwrap();
        let mass = mass_properties(&mirrored).unwrap();
        let expected = std::f64::consts::PI * 9.0 * 10.0;
        assert!(
            (mass.volume - expected).abs() / expected < 1e-12,
            "{}",
            mass.volume
        );
        validate(&mirrored).unwrap();
    }

    #[test]
    fn every_primitive_keeps_its_volume_under_a_turn_and_a_scale() {
        let placement = Transform::rotation_about(
            Vec3::new(1.0, 2.0, 0.5).normalized().unwrap(),
            0.7,
            Vec3::new(3.0, -2.0, 5.0),
        )
        .unwrap()
        .then(&Transform::uniform_scale(1.75).unwrap());
        let shapes = [
            make_box(Vec3::new(10.0, 20.0, 30.0), Vec3::ZERO).unwrap(),
            make_cylinder(4.0, 12.0, Vec3::ZERO, Vec3::Z).unwrap(),
            crate::primitives::make_cone(5.0, 2.0, 9.0, Vec3::ZERO, Vec3::Z).unwrap(),
            crate::primitives::make_sphere(6.0, Vec3::ZERO).unwrap(),
            crate::primitives::make_torus(8.0, 2.0, Vec3::ZERO, Vec3::Z).unwrap(),
        ];
        for shape in shapes {
            let before = mass_properties(&shape).unwrap();
            let after = mass_properties(&transform_shape(&shape, &placement).unwrap()).unwrap();
            let ratio = after.volume / before.volume;
            assert!(
                (ratio - 1.75_f64.powi(3)).abs() < 1e-9 * ratio,
                "volume ratio {ratio}"
            );
            let area_ratio = after.area / before.area;
            assert!(
                (area_ratio - 1.75_f64.powi(2)).abs() < 1e-9 * area_ratio,
                "area ratio {area_ratio}"
            );
        }
    }

    #[test]
    fn a_reflected_sphere_and_torus_keep_their_volumes() {
        for shape in [
            crate::primitives::make_sphere(6.0, Vec3::new(1.0, 2.0, 3.0)).unwrap(),
            crate::primitives::make_torus(8.0, 2.0, Vec3::new(1.0, 2.0, 3.0), Vec3::Z).unwrap(),
        ] {
            let before = mass_properties(&shape).unwrap().volume;
            let mirrored = transform_shape(
                &shape,
                &Transform::reflection(Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0)).unwrap(),
            )
            .unwrap();
            validate(&mirrored).unwrap();
            let after = mass_properties(&mirrored).unwrap().volume;
            assert!(
                (after - before).abs() < 1e-9 * before,
                "{after} vs {before}"
            );
        }
    }

    #[test]
    fn a_fused_part_survives_the_three_moves() {
        // A box and a boss with their own classes stay classified exactly
        // through a shift, a quarter turn and a scale, so validation does not
        // fall back to ray casting and the volume follows the scale cubed.
        let base = make_box(Vec3::new(20.0, 10.0, 6.0), Vec3::ZERO).unwrap();
        let boss = make_cylinder(3.0, 8.0, Vec3::new(10.0, 5.0, 6.0), Vec3::Z).unwrap();
        let body = crate::boolean(crate::BooleanOp::Fuse, &base, &[boss]).unwrap();
        let before = mass_properties(&body).unwrap().volume;
        let moved =
            transform_shape(&body, &Transform::translation(Vec3::new(100.0, 0.0, 0.0))).unwrap();
        let turned = transform_shape(
            &moved,
            &Transform::rotation_about(
                Vec3::Z,
                std::f64::consts::FRAC_PI_2,
                Vec3::new(100.0, 0.0, 0.0),
            )
            .unwrap(),
        )
        .unwrap();
        let center = Vec3::new(100.0, 0.0, 0.0);
        let scaled = transform_shape(
            &turned,
            &Transform::translation(-center)
                .then(&Transform::uniform_scale(2.0).unwrap())
                .then(&Transform::translation(center)),
        )
        .unwrap();
        validate(&scaled).unwrap();
        let after = mass_properties(&scaled).unwrap().volume;
        assert!(
            (after - before * 8.0).abs() / (before * 8.0) < 1e-12,
            "{after}"
        );
    }
}
