//! A fuse onto a part whose corner is a three-edge fillet.
//!
//! The differential tester calls this `b3_0017`: a hexagonal prism filleted on
//! the vertical edge at `(8, 0)` and the two top edges that meet it at
//! `(6, +-3.464, 6)`, then fused with a small box that crosses only the
//! bottom face. The fillet is exact, but the fuse used to refuse with "the
//! cylinder and sphere pair has a tangency or an open intersection this build
//! cannot follow": the corner sphere has the fillet radius and its centre lies
//! on each rounding cylinder's axis, so the sphere and cylinder meet in an
//! exact tangent circle. `cylinder_sphere` names that circle instead of
//! handing the pair to the tracer.
//!
//! The volume and area are OpenCASCADE 7.8.1's, measured on the same recipe
//! the differential tester hands both kernels.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, Shape, all_edge_points, boolean, fillet_edges, make_box, make_prism, measure,
    validate,
};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

const SQRT3: f64 = 1.732_050_807_568_877_2;

fn assert_close(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-9,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

#[test]
fn fusing_a_box_onto_a_three_edge_fillet_keeps_the_corner() {
    let hexagon = [
        at(8.0, 0.0, 0.0),
        at(4.0, 4.0 * SQRT3, 0.0),
        at(-4.0, 4.0 * SQRT3, 0.0),
        at(-8.0, 0.0, 0.0),
        at(-4.0, -4.0 * SQRT3, 0.0),
        at(4.0, -4.0 * SQRT3, 0.0),
    ];
    let prism = make_prism(&hexagon, at(0.0, 0.0, 6.0)).unwrap();
    let filleted = fillet_edges(
        &prism,
        1.5,
        &[
            at(8.0, 0.0, 3.0),
            at(6.0, 2.0 * SQRT3, 6.0),
            at(6.0, -2.0 * SQRT3, 6.0),
        ],
    )
    .unwrap();

    let tool = make_box(at(2.7, 2.7, 2.7), at(-0.9, -0.9, -0.9)).unwrap();
    let part: Shape = boolean(BooleanOp::Fuse, &filleted, &[tool]).unwrap();

    validate(&part).unwrap();
    assert_eq!(part.solids().len(), 1);

    // OpenCASCADE 7.8.1 on the same recipe.
    let mass = measure(&part).unwrap();
    assert_close(mass.volume, 995.831_424_464_290_4, "volume");
    assert_close(mass.area, 617.769_295_373_878_3, "area");
}

#[test]
fn fusing_onto_a_fully_filleted_hexagon_keeps_its_round_faces() {
    // The whole `b3_0017`: every one of the prism's 18 edges is filleted, so
    // each side face ends in a band and every corner carries a sphere. The
    // fuse used to refuse while chaining the boundary of a side face's
    // rounding cylinder: where the top band meets it, the fitted quartic lands
    // a fraction of a micron below the tangent circle, and the seam window
    // between the two reports was turned into a seam edge 8e-8 long. Two
    // events closer than the vertex tolerance are now one event, so the
    // sliver is not a piece of the boundary at all.
    let hexagon = [
        at(6.0, 0.0, 0.0),
        at(3.0, 5.196, 0.0),
        at(-3.0, 5.196, 0.0),
        at(-6.0, 0.0, 0.0),
        at(-3.0, -5.196, 0.0),
        at(3.0, -5.196, 0.0),
    ];
    let prism = make_prism(&hexagon, at(0.0, 0.0, 8.0)).unwrap();
    // The differential tester's edge selection: the middle of each of the six
    // vertical edges and of the twelve top and bottom edges.
    let nears = [
        at(3.0, -5.196, 4.0),
        at(0.0, 5.196, 0.0),
        at(-6.0, 0.0, 4.0),
        at(-4.5, -2.598, 0.0),
        at(6.0, 0.0, 4.0),
        at(4.5, 2.598, 8.0),
        at(0.0, 5.196, 8.0),
        at(0.0, -5.196, 8.0),
        at(4.5, -2.598, 0.0),
        at(-4.5, -2.598, 8.0),
        at(-3.0, 5.196, 4.0),
        at(-4.5, 2.598, 8.0),
        at(3.0, 5.196, 4.0),
        at(4.5, 2.598, 0.0),
        at(4.5, -2.598, 8.0),
        at(0.0, -5.196, 0.0),
        at(-3.0, -5.196, 4.0),
        at(-4.5, 2.598, 0.0),
    ];
    assert_eq!(all_edge_points(&prism).unwrap().len(), nears.len());
    let filleted = fillet_edges(&prism, 1.0, &nears).unwrap();
    // OpenCASCADE 7.8.1's volume for the fillet alone.
    assert_close(
        measure(&filleted).unwrap().volume,
        731.072_037_864_356_6,
        "fillet volume",
    );

    let tool = make_box(at(2.7, 2.7, 2.7), at(-0.9, -0.9, -0.9)).unwrap();
    let part: Shape = boolean(BooleanOp::Fuse, &filleted, &[tool]).unwrap();

    validate(&part).unwrap();
    assert_eq!(part.solids().len(), 1);

    // OpenCASCADE 7.8.1 on the same recipe. The residual is the fitted quartic
    // on the four cylinder/sphere corner curves, which is a nanometre curve
    // approximated by a cubic spline.
    let mass = measure(&part).unwrap();
    assert_close(mass.volume, 737.633_037_864_356_7, "volume");
    assert_close(mass.area, 447.728_438_656_013_3, "area");
}
