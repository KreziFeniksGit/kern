//! Booleans on prisms whose outlines have rounded corners or arc profiles.
//!
//! The face-domain probes must use the exact planar boundary wire, not the
//! chord polyline: near a rounded arc the polyline sags inside the material,
//! and a probe just beside the arc can read no material on either side. These
//! cases pin the rounded-corner plate, its drilled hole and the C-shaped and
//! half-disc prisms against FreeCAD 1.1.4 / OCCT 7.8.1 reference values.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, Shape, boolean, make_box, make_cylinder, make_prism_profile, measure, validate,
};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn assert_close(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-9,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

/// A rounded rectangle at height `z`, in outline order, with the arc point
/// for each corner segment.
fn rounded_rectangle(
    x0: f64,
    y0: f64,
    width: f64,
    height: f64,
    radius: f64,
    z: f64,
) -> (Vec<Vec3>, Vec<Option<Vec3>>) {
    let diagonal = radius * std::f64::consts::FRAC_1_SQRT_2;
    let corners = vec![
        at(x0 + radius, y0, z),
        at(x0 + width - radius, y0, z),
        at(x0 + width, y0 + radius, z),
        at(x0 + width, y0 + height - radius, z),
        at(x0 + width - radius, y0 + height, z),
        at(x0 + radius, y0 + height, z),
        at(x0, y0 + height - radius, z),
        at(x0, y0 + radius, z),
    ];
    let through = vec![
        None,
        Some(at(
            x0 + width - radius + diagonal,
            y0 + radius - diagonal,
            z,
        )),
        None,
        Some(at(
            x0 + width - radius + diagonal,
            y0 + height - radius + diagonal,
            z,
        )),
        None,
        Some(at(
            x0 + radius - diagonal,
            y0 + height - radius + diagonal,
            z,
        )),
        None,
        Some(at(x0 + radius - diagonal, y0 + radius - diagonal, z)),
    ];
    (corners, through)
}

fn assert_reference(shape: &Shape, volume: f64, area: f64) {
    assert_eq!(shape.solid_count(), 1);
    validate(shape).unwrap_or_else(|error| panic!("not a valid solid: {error}"));
    let mass = measure(shape).unwrap();
    assert_close(mass.volume, volume, "volume");
    assert_close(mass.area, area, "area");
}

#[test]
fn a_rounded_plate_and_its_round_hole_match_the_reference() {
    let (corners, through) = rounded_rectangle(0.0, 0.0, 40.0, 30.0, 5.0, 0.0);
    let plate = make_prism_profile(&corners, &through, at(0.0, 0.0, 10.0)).unwrap();
    // FreeCAD 1.1.4: 11785.398163397445 / 3671.2388980384694.
    assert_reference(&plate, 11785.398163397445, 3671.2388980384694);

    let drill = make_cylinder(3.0, 12.0, at(20.0, 15.0, -1.0), Vec3::Z).unwrap();
    let drilled = boolean(BooleanOp::Cut, &plate, &[drill]).unwrap();
    // FreeCAD 1.1.4: 11502.654824574367 / 3803.18578948924.
    assert_reference(&drilled, 11502.654824574367, 3803.18578948924);
}

#[test]
fn c_shaped_and_half_disc_prisms_fused_and_cut_match_the_reference() {
    // Outer radius 13 and inner radius 10 about (0, 0), closed along the top.
    let c_corners = vec![
        at(13.0, 0.0, 0.0),
        at(-13.0, 0.0, 0.0),
        at(-10.0, 0.0, 0.0),
        at(10.0, 0.0, 0.0),
    ];
    let c_through = vec![
        Some(at(0.0, -13.0, 0.0)),
        None,
        Some(at(0.0, -10.0, 0.0)),
        None,
    ];
    let c_shape = make_prism_profile(&c_corners, &c_through, at(0.0, 0.0, 8.0)).unwrap();
    let hole = make_cylinder(0.8, 10.0, at(0.0, -11.5, -1.0), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &c_shape, &[hole]).unwrap();
    // FreeCAD 1.1.4: 850.9946180044022 / 879.0140887275718.
    assert_reference(&cut, 850.9946180044022, 879.0140887275718);

    let tab = make_box(at(16.0, 6.0, 10.0), at(-8.0, -18.0, -1.0)).unwrap();
    let fused = boolean(BooleanOp::Fuse, &c_shape, std::slice::from_ref(&tab)).unwrap();
    // FreeCAD 1.1.4: 1773.3219785567048 / 1299.2669900021476.
    assert_reference(&fused, 1773.3219785567048, 1299.2669900021476);

    let half_corners = vec![at(13.0, 0.0, 0.0), at(-13.0, 0.0, 0.0)];
    let half_through = vec![Some(at(0.0, -13.0, 0.0)), None];
    let half = make_prism_profile(&half_corners, &half_through, at(0.0, 0.0, 8.0)).unwrap();
    let half_fused = boolean(BooleanOp::Fuse, &half, &[tab]).unwrap();
    // FreeCAD 1.1.4: 3029.9590399926224 / 1522.0988430739435.
    assert_reference(&half_fused, 3029.9590399926224, 1522.0988430739435);
}
