//! Two fillets that meet at a corner, built as one patch.
//!
//! When two edges of a cube's top face are filleted in one call, the rounding
//! cylinders cross above the shared corner and the blend ends on the exact
//! ellipse where they meet; the top corner stays sharp. Two separate calls are
//! a different feature in OCCT (it runs the second rounding on along the
//! tangent-continuous cap arc and puts a sphere in the corner), so the kernel
//! must refuse that, not answer with the one-call shape; both are pinned here.
//!
//! Closed form for the 10-cube and radius `r`: each fillet alone would remove
//! `10 r^2 (1 - pi/4)`, and the two removed prisms overlap above the corner by
//! `r^3 (5/3 - pi/2)`, which is the volume the corner patch puts back. So
//! `V = 1000 - 20 r^2 (1 - pi/4) + r^3 (5/3 - pi/2)`.
//! Area for `r = 1`: bottom `100`, top `81`, the front and left walls `90`
//! each, the two end walls `100 - (1 - pi/4)` each, and the two cylinders
//! `9 pi/2 + 1` each (the ellipse end puts the axial coordinate at
//! `1 - cos t`, so the patch is `int_0^(pi/2) (9 + cos t) dt`). Total
//! `590.8451302065...`.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{
    EdgeCurve, FaceSurface, ShapeError, WireKind, chamfer_edge, chamfer_edges, fillet_edge,
    fillet_edges, make_box, make_prism, measure, validate,
};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn cube() -> kern_topo::Shape {
    make_box(at(10.0, 10.0, 10.0), Vec3::ZERO).unwrap()
}

fn two_fillets(nears: &[Vec3], radius: f64) -> kern_topo::Shape {
    let built = fillet_edges(&cube(), radius, nears).unwrap();
    validate(&built).unwrap();
    built
}

fn assert_close(got: f64, want: f64, what: &str) {
    assert!(
        (got - want).abs() <= 1e-9 * want.abs().max(1.0),
        "{what}: {got} against {want}"
    );
}

#[test]
fn two_fillets_meeting_at_a_corner() {
    let shape = two_fillets(&[at(5.0, 0.0, 10.0), at(0.0, 5.0, 10.0)], 1.0);
    let mass = measure(&shape).unwrap();
    let volume = 1000.0 - 20.0 * (1.0 - PI / 4.0) + (5.0 / 3.0 - PI / 2.0);
    let area =
        100.0 + 81.0 + 2.0 * 90.0 + 2.0 * (100.0 - (1.0 - PI / 4.0)) + 2.0 * (9.0 * PI / 2.0 + 1.0);
    assert_close(mass.volume, volume, "volume");
    assert_close(mass.area, area, "area");
    assert_eq!(shape.faces().len(), 8);
    let cylinders = shape
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::Cylinder(_)))
        .count();
    assert_eq!(cylinders, 2);
    // A right angle keeps the old corner: the two cylinders cross on one
    // ellipse, and the far ends are cut square by the end planes (circles).
    let ellipses = shape
        .edges()
        .iter()
        .filter(|edge| matches!(edge.curve, EdgeCurve::Ellipse(_)))
        .count();
    assert_eq!(ellipses, 1);
}

#[test]
fn the_corner_is_the_same_with_the_edges_named_either_way() {
    let one = two_fillets(&[at(5.0, 0.0, 10.0), at(0.0, 5.0, 10.0)], 1.0);
    let other = two_fillets(&[at(0.0, 5.0, 10.0), at(5.0, 0.0, 10.0)], 1.0);
    let (one, other) = (measure(&one).unwrap(), measure(&other).unwrap());
    assert!((one.volume - other.volume).abs() <= 1e-12 * one.volume);
    assert!((one.area - other.area).abs() <= 1e-12 * one.area);
}

#[test]
fn a_corner_of_another_radius() {
    let radius = 2.0;
    let shape = two_fillets(&[at(5.0, 0.0, 10.0), at(0.0, 5.0, 10.0)], radius);
    let mass = measure(&shape).unwrap();
    let volume = 1000.0 - 20.0 * radius * radius * (1.0 - PI / 4.0)
        + radius * radius * radius * (5.0 / 3.0 - PI / 2.0);
    let area = 100.0
        + (10.0 - radius) * (10.0 - radius)
        + 20.0 * (10.0 - radius)
        + 2.0 * (100.0 - radius * radius * (1.0 - PI / 4.0))
        + 2.0 * radius * (10.0 * PI / 2.0 - radius * (PI / 2.0 - 1.0));
    assert_close(mass.volume, volume, "volume");
    assert_close(mass.area, area, "area");
}

#[test]
fn four_edges_of_the_top_face_in_one_call() {
    let shape = two_fillets(
        &[
            at(5.0, 0.0, 10.0),
            at(10.0, 5.0, 10.0),
            at(5.0, 10.0, 10.0),
            at(0.0, 5.0, 10.0),
        ],
        1.0,
    );
    let mass = measure(&shape).unwrap();
    let volume = 1000.0 - 40.0 * (1.0 - PI / 4.0) + 4.0 * (5.0 / 3.0 - PI / 2.0);
    assert_close(mass.volume, volume, "volume");
    assert_eq!(shape.faces().len(), 10);
    let cylinders = shape
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::Cylinder(_)))
        .count();
    assert_eq!(cylinders, 4);
}

#[test]
fn a_separate_fillet_call_refuses_the_corner() {
    // OCCT runs the second rounding on along the tangent cap arc when the two
    // edges are given in two calls, and the corner becomes a sphere-ish patch.
    // The kernel does not build that, so it has to refuse rather than return
    // the one-call shape, which would be a wrong answer.
    let once = fillet_edge(&cube(), 1.0, at(5.0, 0.0, 10.0)).unwrap();
    let refused = fillet_edge(&once, 1.0, at(0.0, 5.0, 10.0));
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(
        detail.contains("rounding cylinder") && detail.contains("same fillet call"),
        "{detail}"
    );
}

#[test]
fn three_chamfers_meet_in_a_triangle() {
    // Three chamfers of a cube corner in one call: the three flats are each cut
    // back one unit short, and the corner is closed by the triangle through
    // their three near ends, `P_i = (9, 10, 9)` and its two rotations. OCCT
    // gives the same shape (volume 985.6666666666666, area 580.549791587858,
    // ten planar faces), so this is the reference value.
    let shape = chamfer_edges(
        &cube(),
        1.0,
        &[
            at(10.0, 5.0, 10.0),
            at(5.0, 10.0, 10.0),
            at(10.0, 10.0, 5.0),
        ],
    )
    .unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    // The three flat strips are 4.5 each outside the shared unit corner cube
    // (each is 5 long, and 1/2 of it lies in that cube), and the cube keeps the
    // tetrahedron `u + v + w <= 1`, `1/6`, so `V = 1000 - 13.5 - 5/6 = 985 + 2/3`.
    assert_close(mass.volume, 985.0 + 2.0 / 3.0, "volume");
    assert_close(mass.area, 580.549791587858, "area");
    assert_eq!(shape.faces().len(), 10);
    assert!(
        shape
            .faces()
            .iter()
            .all(|face| matches!(face.surface, FaceSurface::Plane(_)))
    );
    // The triangle facet: `sqrt 3 / 2` between the three near ends.
    let mut triangles = 0;
    for face in shape.faces() {
        let WireKind::Edges(edges) = &face.wires[0].kind else {
            continue;
        };
        if edges.len() != 3 {
            continue;
        }
        triangles += 1;
        let points: Vec<Vec3> = edges
            .iter()
            .map(|step| {
                let edge = shape.edge(step.edge);
                let from = if step.forward { edge.start } else { edge.end };
                shape.vertex(from).point
            })
            .collect();
        let mut cross = Vec3::ZERO;
        for index in 0..3 {
            cross = cross + points[index].cross(points[(index + 1) % 3]);
        }
        assert_close(cross.norm() * 0.5, 3.0_f64.sqrt() / 2.0, "triangle area");
    }
    assert_eq!(triangles, 1);
}

#[test]
fn a_third_chamfer_in_a_later_call_refuses() {
    // OCCT's corner patch for a third chamfer in a separate call follows the
    // earlier flats instead of adding the triangle (volume 985.75, not
    // 985.6666666667), so the kernel refuses instead of returning a shape the
    // script did not ask for.
    let mut shape = cube();
    for near in [at(10.0, 5.0, 10.0), at(5.0, 10.0, 10.0)] {
        shape = chamfer_edge(&shape, 1.0, near).unwrap();
    }
    let refused = chamfer_edge(&shape, 1.0, at(10.0, 10.0, 5.0));
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(detail.contains("same blend call"), "{detail}");
}

#[test]
fn all_twelve_chamfers_come_out_like_occt() {
    // Every edge of the cube chamfered at once. Each of the twelve flat strips
    // spans `10 - 2d`, and each of the eight corners loses `5 d^3 / 6` (the
    // unit corner cube keeps the tetrahedron `d^3 / 6`), so the volume is
    // `1000 - 12 * (10 - 2d) d^2 / 2 - 8 * 5 d^3 / 6 = 1000 - 60 d^2 + 16 d^3 / 3`.
    // OCCT at `d = 0.5` gives volume 985.6666666666669 and area
    // 564.0995831757161 with 26 planar faces; the kernel matches those digits.
    let d = 0.5;
    let mut nears = Vec::new();
    for a in [0.0, 10.0] {
        for b in [0.0, 10.0] {
            nears.push(at(5.0, a, b));
            nears.push(at(a, 5.0, b));
            nears.push(at(a, b, 5.0));
        }
    }
    let shape = chamfer_edges(&cube(), d, &nears).unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_close(
        mass.volume,
        1000.0 - 60.0 * d * d + 16.0 * d * d * d / 3.0,
        "volume",
    );
    assert_close(mass.area, 564.0995831757161, "area");
    assert_eq!(shape.faces().len(), 26);
    assert!(
        shape
            .faces()
            .iter()
            .all(|face| matches!(face.surface, FaceSurface::Plane(_)))
    );
}

#[test]
fn three_fillets_meet_in_a_piece_of_a_sphere() {
    // Three roundings meeting at a cube corner are closed by the piece of the
    // sphere tangent to all three cylinders, centred where their axes cross. A
    // unit-radius cube corner rounded on its three edges: OCCT gives volume
    // 993.7293491873295, area 586.3384916404494, and one spherical face among
    // ten, so those are the reference values.
    let shape = kern_topo::fillet_edges(
        &cube(),
        1.0,
        &[at(5.0, 0.0, 10.0), at(0.0, 5.0, 10.0), at(0.0, 0.0, 5.0)],
    )
    .unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 993.7293491873295, "volume");
    assert_close(mass.area, 586.3384916404494, "area");
    assert_eq!(shape.faces().len(), 10);
    let mut spheres = 0;
    let mut cylinders = 0;
    for face in shape.faces() {
        match face.surface {
            FaceSurface::Sphere(_) => spheres += 1,
            FaceSurface::Cylinder(_) => cylinders += 1,
            _ => {}
        }
    }
    assert_eq!((spheres, cylinders), (1, 3));
}

#[test]
fn all_twelve_fillets_come_out_like_occt() {
    // Every edge of the cube rounded at once, radius 0.5: OCCT gives volume
    // 993.7293491873293, area 573.9645943005142, centre of mass (5, 5, 5), and
    // a sphere at each of the eight corners (twelve cylinders, six planes and
    // eight spheres, 26 faces). The kernel matches those digits.
    let mut nears = Vec::new();
    for a in [0.0, 10.0] {
        for b in [0.0, 10.0] {
            nears.push(at(5.0, a, b));
            nears.push(at(a, 5.0, b));
            nears.push(at(a, b, 5.0));
        }
    }
    let shape = kern_topo::fillet_edges(&cube(), 0.5, &nears).unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 993.7293491873293, "volume");
    assert_close(mass.area, 573.9645943005142, "area");
    assert_close(mass.center.x, 5.0, "centre x");
    assert_close(mass.center.y, 5.0, "centre y");
    assert_close(mass.center.z, 5.0, "centre z");
    assert_eq!(shape.faces().len(), 26);
    let mut spheres = 0;
    for face in shape.faces() {
        if matches!(face.surface, FaceSurface::Sphere(_)) {
            spheres += 1;
        }
    }
    assert_eq!(spheres, 8);
}

/// The corner of the regular hexagon at `step`, in its own plane.
fn hex_corner(radius: f64, step: usize) -> (f64, f64) {
    let angle = std::f64::consts::TAU * (step as f64) / 6.0;
    (radius * angle.cos(), radius * angle.sin())
}

/// A regular hexagonal prism: its side faces meet at 120 degrees.
fn hex_prism(radius: f64, height: f64) -> kern_topo::Shape {
    let mut polygon = Vec::new();
    for step in 0..6 {
        let (x, y) = hex_corner(radius, step);
        polygon.push(at(x, y, 0.0));
    }
    make_prism(&polygon, at(0.0, 0.0, height)).unwrap()
}

fn rounded(shape: &kern_topo::Shape, radius: f64, nears: &[Vec3]) -> kern_topo::Shape {
    let built = fillet_edges(shape, radius, nears).unwrap();
    validate(&built).unwrap();
    built
}

#[test]
fn two_fillets_at_an_obtuse_corner() {
    // Hexagonal prism, circumradius 6 and 8 tall, radius 0.75: the two side
    // faces at (6, 0) meet at 120 degrees, so the vertical edge's rounding and
    // the top rim edge's rounding do not end on a single ellipse. The corner is
    // the exact trim of three surfaces: the earlier cylinder, the new one, and
    // the earlier fillet's far side plane. The earlier cap arc's end moves to
    // where the new blend's line of tangency crosses that plane's top edge, the
    // earlier tangency line is shortened to the triple point where the new
    // cylinder meets it, and two ellipse arcs (the two cylinders' intersection
    // and the new cylinder's section by that plane) close the corner through
    // that point. OCCT gives volume 747.2701394895754, area
    // 472.2466084471002, ten faces (eight planes and two cylinders), 24 edges
    // (20 lines, 3 ellipses and a circle) and 16 vertices, so those are the
    // reference values.
    let prism = hex_prism(6.0, 8.0);
    let (x, y) = hex_corner(6.0, 0);
    let (next_x, next_y) = hex_corner(6.0, 5);
    // The vertical edge at corner 0 and the top rim edge back to corner 5.
    let rim = at(0.5 * (x + next_x), 0.5 * (y + next_y), 8.0);
    let shape = rounded(&prism, 0.75, &[at(x, y, 4.0), rim]);
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 747.2701394895754, "volume");
    assert_close(mass.area, 472.2466084471002, "area");
    let mut planes = 0;
    let mut cylinders = 0;
    for face in shape.faces() {
        match face.surface {
            FaceSurface::Plane(_) => planes += 1,
            FaceSurface::Cylinder(_) => cylinders += 1,
            _ => {}
        }
    }
    let mut lines = 0;
    let mut ellipses = 0;
    let mut circles = 0;
    for edge in shape.edges() {
        match edge.curve {
            EdgeCurve::Line(_) => lines += 1,
            EdgeCurve::Ellipse(_) => ellipses += 1,
            EdgeCurve::Circle(_) => circles += 1,
            _ => {}
        }
    }
    assert_eq!((planes, cylinders), (8, 2));
    assert_eq!((lines, ellipses, circles), (20, 3, 1));
    assert_eq!(shape.faces().len(), 10);
    assert_eq!(shape.edges().len(), 24);
    assert_eq!(shape.vertices().len(), 16);
}

#[test]
fn an_obtuse_corner_is_the_same_with_the_edges_named_either_way() {
    // The rim edge's end is slanted at the corner's far face while the vertical
    // edge's is square at the top: built rim-first, the rim's cap arc reaches
    // past the second blend's line of tangency, and the pair has no exact patch.
    // The order the edges are named in is not part of the solid, so the kernel
    // builds the square-cut edge first and both lists give the same shape.
    let prism = hex_prism(6.0, 8.0);
    let (x, y) = hex_corner(6.0, 0);
    let (next_x, next_y) = hex_corner(6.0, 5);
    let vertical = at(x, y, 4.0);
    let rim = at(0.5 * (x + next_x), 0.5 * (y + next_y), 8.0);
    let one = rounded(&prism, 0.75, &[vertical, rim]);
    let other = rounded(&prism, 0.75, &[rim, vertical]);
    let (one, other) = (measure(&one).unwrap(), measure(&other).unwrap());
    assert!((one.volume - other.volume).abs() <= 1e-12 * one.volume);
    assert!((one.area - other.area).abs() <= 1e-12 * one.area);
}

#[test]
fn an_acute_oblique_corner_is_refused() {
    // A triangular prism whose corner at (0, 9) is 67 degrees: the second
    // blend's line of tangency crosses the earlier blend's far side face before
    // that blend's cap arc ends there, which is a different corner shape. OCCT
    // builds it with a different arrangement, so the kernel refuses instead of
    // returning a shape the script did not ask for, and says which corner.
    let triangle = make_prism(
        &[at(-6.0, 0.0, 0.0), at(6.0, 0.0, 0.0), at(0.0, 9.0, 0.0)],
        at(0.0, 0.0, 8.0),
    )
    .unwrap();
    let refused = fillet_edges(&triangle, 0.5, &[at(0.0, 9.0, 4.0), at(3.0, 4.5, 8.0)]);
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(
        detail.contains("not beyond the end of its cap arc")
            && detail.contains("angle whose corner this kernel does not build"),
        "{detail}"
    );
}

#[test]
fn a_concave_vertical_blend_meeting_a_convex_rim_refuses() {
    // The L-bar: the reflex vertical edge at (4, 4) rounded with r = 1 meets
    // the convex top rim at y = 4. OCCT builds this corner, but its STEP has a
    // BSplineSurface face there (and its own BOP check reports
    // BOPAlgo_InvalidCurveOnSurface on it). This kernel keeps every surface
    // elementary, so it refuses: the corner would need a B-spline patch. The
    // refusal names which side of the corner ran into the other, and either
    // edge order is refused cleanly.
    let polygon = [
        at(0.0, 0.0, 0.0),
        at(10.0, 0.0, 0.0),
        at(10.0, 4.0, 0.0),
        at(4.0, 4.0, 0.0),
        at(4.0, 10.0, 0.0),
        at(0.0, 10.0, 0.0),
    ];
    let bar = make_prism(&polygon, at(0.0, 0.0, 8.0)).unwrap();
    let vertical_first = fillet_edges(&bar, 1.0, &[at(4.0, 4.0, 4.0), at(7.0, 4.0, 8.0)]);
    let Err(ShapeError::UnsupportedFeature { detail }) = vertical_first else {
        panic!("{vertical_first:?}");
    };
    assert!(
        detail.contains("not beyond the end of its cap arc"),
        "{detail}"
    );
    let rim_first = fillet_edges(&bar, 1.0, &[at(7.0, 4.0, 8.0), at(4.0, 4.0, 4.0)]);
    let Err(ShapeError::UnsupportedFeature { detail }) = rim_first else {
        panic!("{rim_first:?}");
    };
    assert!(
        detail.contains("concave rounding meets a convex one") && detail.contains("B-spline patch"),
        "{detail}"
    );
}

#[test]
fn a_second_radius_on_an_inside_cylinder_refuses_by_name() {
    // The local geometry of the X motor mount's cheek: a reflex vertical edge
    // rounded at 1.5 mm, then a convex top rim rounded at 1.0 mm whose end lands
    // on the earlier rounding cylinder. On the same motor-mount junction
    // FreeCAD 1.1.4 trims the two cylinders with a degree-6 B-spline curve
    // 0.533235 mm long, from (182.5, 54, 146.866) to (183, 54.0858, 147); here
    // that is (0.5, 9, 20.866) to (1, 9.0858, 21), so an exact corner without
    // a B-spline curve is not available; the refusal names the edge and point.
    let polygon = [
        at(0.0, 0.0, 0.0),
        at(7.0, 0.0, 0.0),
        at(7.0, 5.0, 0.0),
        at(27.0, 5.0, 0.0),
        at(27.0, 20.5, 0.0),
        at(2.0, 20.5, 0.0),
        at(2.0, 9.0, 0.0),
        at(0.0, 9.0, 0.0),
    ];
    let bar = make_prism(&polygon, at(0.0, 0.0, 21.0)).unwrap();
    let inside = fillet_edges(&bar, 1.5, &[at(2.0, 9.0, 10.5)]).unwrap();
    let refused = fillet_edges(&inside, 1.0, &[at(0.0, 4.5, 21.0)]);
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(
        detail.contains("(0.000, 0.000, 21.000) to (0.000, 9.000, 21.000)")
            && detail.contains("cylinder face cuts the corner")
            && detail.contains("not built"),
        "{detail}"
    );
}

#[test]
fn three_fillets_at_one_vertex_meet_in_a_sphere() {
    // A regular hexagon prism: the vertical edge at (8, 0) and the two top
    // rims that meet it at (8, 0, 6). The three roundings are mutually
    // tangent, so the sphere that closes them touches the top plane exactly
    // at one point of its own wire: the sphere's chart pole lies on the
    // boundary of the patch, where the chart angle means nothing. OCCT 7.8.1
    // builds the same 12 faces, 28 edges and 17 vertices, with volume
    // 989.2704244195378 and area 608.0492953738785; the kernel's values agree
    // to 7e-11 relative (OCCT's own BOP check flags the same
    // InvalidCurveOnSurface on both shapes).
    let tall = 4.0 * 3.0f64.sqrt();
    let polygon = [
        at(8.0, 0.0, 0.0),
        at(4.0, tall, 0.0),
        at(-4.0, tall, 0.0),
        at(-8.0, 0.0, 0.0),
        at(-4.0, -tall, 0.0),
        at(4.0, -tall, 0.0),
    ];
    let bar = make_prism(&polygon, at(0.0, 0.0, 6.0)).unwrap();
    let shape = fillet_edges(
        &bar,
        1.5,
        &[
            at(8.0, 0.0, 3.0),
            at(6.0, tall / 2.0, 6.0),
            at(6.0, -tall / 2.0, 6.0),
        ],
    )
    .unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 989.2704244195378, "volume");
    assert_close(mass.area, 608.0492953738785, "area");
    let spheres = shape
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::Sphere(_)))
        .count();
    assert_eq!(spheres, 1);
}
