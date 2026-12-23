//! The five elementary solids, built with the same meaning as
//! `BRepPrimAPI_MakeBox`, `MakeCylinder`, `MakeSphere`, `MakeCone` and
//! `MakeTorus`.
//!
//! Ported from OCCT `src/BRepPrimAPI/BRepPrimAPI_MakeBox.hxx`,
//! `BRepPrimAPI_MakeCylinder.hxx`, `BRepPrimAPI_MakeSphere.hxx`,
//! `BRepPrimAPI_MakeCone.hxx`, `BRepPrimAPI_MakeTorus.hxx` and
//! `src/BRepPrim/BRepPrim_Builder.hxx` (tag V7_8_1). Changed for Rust on
//! 2026-12-14: the builder fills owned arenas directly instead of a
//! `BRep_Builder`, and every face is written with the surface normal outward.
//!
//! Every face of a primitive uses its surface's own normal as the outward
//! normal, and its outer wire runs counter-clockwise about that normal. Shared
//! edges are shared by id, so a shell is closed by construction and the
//! validity check can prove it.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::f64::consts::TAU;

use kern_math::{Cone, Cylinder, Frame, Plane, Sphere, Torus, Vec3};

use crate::error::ShapeError;
use crate::shape::{
    FaceDomain, FaceSurface, OrientedEdge, Shape, ShapeBuilder, Shell, SolidClass, Wire, WireKind,
    line_loop,
};

fn finite(point: Vec3, name: &'static str) -> Result<Vec3, ShapeError> {
    if point.is_finite() {
        Ok(point)
    } else {
        Err(ShapeError::InvalidParameter {
            name,
            value: f64::NAN,
            reason: "every coordinate must be a finite number",
        })
    }
}

fn positive(value: f64, name: &'static str) -> Result<f64, ShapeError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(ShapeError::InvalidParameter {
            name,
            value,
            reason: "it must be a finite number greater than zero",
        })
    }
}

fn non_negative(value: f64, name: &'static str) -> Result<f64, ShapeError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(ShapeError::InvalidParameter {
            name,
            value,
            reason: "it must be a finite number of zero or more",
        })
    }
}

/// An axis-aligned box whose lowest corner is at `at`.
pub fn make_box(size: Vec3, at: Vec3) -> Result<Shape, ShapeError> {
    finite(size, "size")?;
    finite(at, "at")?;
    let length = positive(size.x, "size.x")?;
    let width = positive(size.y, "size.y")?;
    let height = positive(size.z, "size.z")?;

    let mut builder = ShapeBuilder::new();
    let mut corner = [[[0_usize; 2]; 2]; 2];
    for (i, slot_i) in corner.iter_mut().enumerate() {
        for (j, slot_j) in slot_i.iter_mut().enumerate() {
            for (k, slot) in slot_j.iter_mut().enumerate() {
                let point = Vec3::new(
                    at.x + i as f64 * length,
                    at.y + j as f64 * width,
                    at.z + k as f64 * height,
                );
                *slot = builder.vertex_at(point);
            }
        }
    }
    let c = |i: usize, j: usize, k: usize| corner[i][j][k];

    // Each face listed counter-clockwise when seen from outside the box.
    let faces = [
        [c(0, 0, 0), c(0, 1, 0), c(1, 1, 0), c(1, 0, 0)], // z = 0, outward -Z
        [c(0, 0, 1), c(1, 0, 1), c(1, 1, 1), c(0, 1, 1)], // z = height, outward +Z
        [c(0, 0, 0), c(0, 0, 1), c(0, 1, 1), c(0, 1, 0)], // x = 0, outward -X
        [c(1, 0, 0), c(1, 1, 0), c(1, 1, 1), c(1, 0, 1)], // x = length, outward +X
        [c(0, 0, 0), c(1, 0, 0), c(1, 0, 1), c(0, 0, 1)], // y = 0, outward -Y
        [c(0, 1, 0), c(0, 1, 1), c(1, 1, 1), c(1, 1, 0)], // y = width, outward +Y
    ];

    let mut face_ids = Vec::with_capacity(faces.len());
    for path in faces {
        let origin = builder.point_of(path[0]);
        let second = builder.point_of(path[1]);
        let third = builder.point_of(path[2]);
        let outward = (second - origin)
            .cross(third - origin)
            .normalized()
            .ok_or(ShapeError::DegenerateEdge)?;
        let frame = Frame::with_x(origin, outward, second - origin)?;
        let mut u0 = f64::INFINITY;
        let mut u1 = f64::NEG_INFINITY;
        let mut v0 = f64::INFINITY;
        let mut v1 = f64::NEG_INFINITY;
        for vertex in path {
            let offset = builder.point_of(vertex) - origin;
            let u = frame.x().dot(offset);
            let v = frame.y().dot(offset);
            u0 = u0.min(u);
            u1 = u1.max(u);
            v0 = v0.min(v);
            v1 = v1.max(v);
        }
        let wire = line_loop(&mut builder, &path)?;
        face_ids.push(builder.add_face(
            FaceSurface::Plane(Plane::new(frame)),
            FaceDomain::Rectangle { u0, u1, v0, v1 },
            true,
            vec![Wire {
                outer: true,
                kind: WireKind::Edges(wire),
            }],
        ));
    }

    let mut shape = builder.finish();
    shape.add_solid(
        Shell { faces: face_ids },
        SolidClass::Box {
            origin: at,
            size: Vec3::new(length, width, height),
        },
    );
    Ok(shape)
}

/// A cylinder with its base circle centre at `at`, growing along `dir`.
pub fn make_cylinder(radius: f64, height: f64, at: Vec3, dir: Vec3) -> Result<Shape, ShapeError> {
    finite(at, "at")?;
    finite(dir, "dir")?;
    let radius = positive(radius, "radius")?;
    let height = positive(height, "height")?;
    let frame = Frame::new(at, dir)?;
    make_revolved(radius, radius, height, frame)
}

/// A sphere with its centre at `at`.
pub fn make_sphere(radius: f64, at: Vec3) -> Result<Shape, ShapeError> {
    finite(at, "at")?;
    let radius = positive(radius, "radius")?;
    let frame = Frame::new(at, Vec3::Z)?;
    let surface = Sphere::new(frame, radius)?;
    let mut builder = ShapeBuilder::new();
    let south = builder.vertex_at(surface.point(0.0, -1.0)?);
    let face = builder.add_face(
        FaceSurface::Sphere(surface),
        FaceDomain::Whole,
        true,
        vec![Wire {
            outer: true,
            kind: WireKind::Vertex(south),
        }],
    );
    let mut shape = builder.finish();
    shape.add_solid(
        Shell { faces: vec![face] },
        SolidClass::Sphere { center: at, radius },
    );
    Ok(shape)
}

/// A cone or truncated cone from the circle `radius1` at `at` to `radius2` at
/// height `height` along `dir`.
pub fn make_cone(
    radius1: f64,
    radius2: f64,
    height: f64,
    at: Vec3,
    dir: Vec3,
) -> Result<Shape, ShapeError> {
    finite(at, "at")?;
    finite(dir, "dir")?;
    let radius1 = non_negative(radius1, "radius1")?;
    let radius2 = non_negative(radius2, "radius2")?;
    let height = positive(height, "height")?;
    if radius1 == 0.0 && radius2 == 0.0 {
        return Err(ShapeError::InvalidParameter {
            name: "radius1",
            value: radius1,
            reason: "a cone needs at least one non-zero radius",
        });
    }
    if radius1 == radius2 {
        // OCCT's gp_Cone refuses a zero half-angle, and so does BRepPrimAPI;
        // say so instead of silently building a cylinder with another name.
        return Err(ShapeError::InvalidParameter {
            name: "radius1",
            value: radius1,
            reason: "a cone with radius1 == radius2 is a cylinder; write that instead",
        });
    }
    let frame = Frame::new(at, dir)?;
    make_revolved(radius1, radius2, height, frame)
}

/// A torus with its tube centre `radius1` from the axis through `at`.
pub fn make_torus(radius1: f64, radius2: f64, at: Vec3, dir: Vec3) -> Result<Shape, ShapeError> {
    finite(at, "at")?;
    finite(dir, "dir")?;
    let major = positive(radius1, "radius1")?;
    let minor = positive(radius2, "radius2")?;
    // A tube as fat as its own centre distance touches or crosses the axis: the
    // surface folds back over itself there (a horn or spindle torus). The shape
    // itself builds and measures, but the STEP file written for its whole face
    // cannot be read back. Every CLI run ends by writing a STEP, so refuse the
    // input rather than hand back a file the kernel cannot reopen.
    if minor >= major {
        return Err(ShapeError::UnsupportedFeature {
            detail: "a torus whose tube reaches its own axis (radius2 >= radius1) \
                     is a horn or spindle torus; this build cannot write one as a \
                     STEP it can read back"
                .to_string(),
        });
    }
    let frame = Frame::new(at, dir)?;
    let surface = Torus::new(frame, major, minor)?;
    let mut builder = ShapeBuilder::new();

    // The outermost circle of the torus, about its axis, and the seam circle
    // around the tube at parameter zero. Both start at the same point.
    let outer_frame = Frame::with_x(frame.origin(), frame.z(), frame.x())?;
    let outer = builder.circle_edge(outer_frame, major + minor)?;
    let seam_frame = Frame::with_x(frame.point(major, 0.0, 0.0), frame.y(), frame.x())?;
    let seam = builder.circle_edge(seam_frame, minor)?;

    let wire = vec![
        OrientedEdge {
            edge: outer,
            forward: false,
        },
        OrientedEdge {
            edge: seam,
            forward: false,
        },
        OrientedEdge {
            edge: outer,
            forward: true,
        },
        OrientedEdge {
            edge: seam,
            forward: true,
        },
    ];
    let face = builder.add_face(
        FaceSurface::Torus(surface),
        FaceDomain::Whole,
        true,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(wire),
        }],
    );
    let mut shape = builder.finish();
    shape.add_solid(
        Shell { faces: vec![face] },
        SolidClass::Torus {
            frame,
            major,
            minor,
        },
    );
    Ok(shape)
}

/// A cylinder (`radius1 == radius2`) or a cone, sharing the revolved topology:
/// a lateral face plus one disk per non-zero radius, with a seam line used
/// twice.
///
/// The caller passes a frame whose origin is the base centre and whose Z is the
/// growth direction. `radius2 == 0` makes an apex at the top; `radius1 == 0`
/// makes an apex at the base.
fn make_revolved(
    radius1: f64,
    radius2: f64,
    height: f64,
    frame: Frame,
) -> Result<Shape, ShapeError> {
    let is_cylinder = radius1 == radius2;
    let slant = (height * height + (radius2 - radius1) * (radius2 - radius1)).sqrt();
    let half_angle = ((radius2 - radius1) / height).atan();

    let mut builder = ShapeBuilder::new();
    let base_point = frame.point(radius1, 0.0, 0.0);
    let top_point = frame.point(radius2, 0.0, height);
    let base_vertex = builder.vertex_at(base_point);
    let top_vertex = builder.vertex_at(top_point);

    let base_frame = Frame::with_x(frame.origin(), frame.z(), frame.x())?;
    let top_frame = Frame::with_x(frame.point(0.0, 0.0, height), frame.z(), frame.x())?;
    let base_circle = if radius1 > 0.0 {
        Some(builder.circle_edge(base_frame, radius1)?)
    } else {
        None
    };
    let top_circle = if radius2 > 0.0 {
        Some(builder.circle_edge(top_frame, radius2)?)
    } else {
        None
    };
    let seam = builder.line_between(base_vertex, top_vertex)?;

    let surface = if is_cylinder {
        FaceSurface::Cylinder(Cylinder::new(frame, radius1)?)
    } else {
        FaceSurface::Cone(Cone::new(frame, radius1, half_angle)?)
    };
    let domain = FaceDomain::Rectangle {
        u0: 0.0,
        u1: TAU,
        v0: 0.0,
        v1: if is_cylinder { height } else { slant },
    };

    let lateral_wire = match (base_circle, top_circle) {
        (Some(base), Some(top)) => vec![
            OrientedEdge {
                edge: base,
                forward: true,
            },
            OrientedEdge {
                edge: seam,
                forward: true,
            },
            OrientedEdge {
                edge: top,
                forward: false,
            },
            OrientedEdge {
                edge: seam,
                forward: false,
            },
        ],
        // Apex at the top: the seam runs from the base up to the apex and back.
        (Some(base), None) => vec![
            OrientedEdge {
                edge: seam,
                forward: false,
            },
            OrientedEdge {
                edge: base,
                forward: true,
            },
            OrientedEdge {
                edge: seam,
                forward: true,
            },
        ],
        // Apex at the base: the top circle closes the lateral face.
        (None, Some(top)) => vec![
            OrientedEdge {
                edge: top,
                forward: false,
            },
            OrientedEdge {
                edge: seam,
                forward: false,
            },
            OrientedEdge {
                edge: seam,
                forward: true,
            },
        ],
        (None, None) => return Err(ShapeError::DegenerateEdge),
    };

    let lateral = builder.add_face(
        surface,
        domain,
        true,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(lateral_wire),
        }],
    );
    let mut faces = vec![lateral];

    if let Some(base) = base_circle {
        let cap_frame = Frame::with_x(frame.origin(), -frame.z(), frame.x())?;
        faces.push(builder.add_face(
            FaceSurface::Plane(Plane::new(cap_frame)),
            FaceDomain::Disk { radius: radius1 },
            true,
            vec![Wire {
                outer: true,
                kind: WireKind::Edges(vec![OrientedEdge {
                    edge: base,
                    forward: false,
                }]),
            }],
        ));
    }
    if let Some(top) = top_circle {
        faces.push(builder.add_face(
            FaceSurface::Plane(Plane::new(top_frame)),
            FaceDomain::Disk { radius: radius2 },
            true,
            vec![Wire {
                outer: true,
                kind: WireKind::Edges(vec![OrientedEdge {
                    edge: top,
                    forward: true,
                }]),
            }],
        ));
    }

    let class = if is_cylinder {
        SolidClass::Cylinder {
            frame,
            radius: radius1,
            height,
        }
    } else {
        SolidClass::Cone {
            frame,
            radius1,
            radius2,
            height,
        }
    };
    let mut shape = builder.finish();
    shape.add_solid(Shell { faces }, class);
    Ok(shape)
}
