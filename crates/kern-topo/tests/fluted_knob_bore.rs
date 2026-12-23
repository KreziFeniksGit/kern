//! A bore and a chamfer through a deeply fluted star prism.
//!
//! The printable-part hunt (`evidence/difftest/findings/hunt3_seed62_print.md`)
//! reported three `fluted_knob` cases (`p62_00003`, `p62_00130`, `p62_00287`)
//! refused with "the boundary left on the plane face does not close into a
//! loop" on the drilling cut: a 16-corner star prism cut by a coaxial bore, so
//! the top and bottom faces each get a circular inner wire. On the merged tree
//! the same recipes build and measure correctly, so this test pins the case.
//!
//! The numbers are FreeCAD 1.1.4's on the same shape, built natively as the
//! star face extruded 17 mm, cut by the bore, then chamfered 0.5 on the top
//! rim.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, boolean, chamfer_edge, is_inside, make_cylinder, make_prism, measure, validate,
};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// The hunt's `p62_00003` polygon: eight teeth and eight valleys, outer radius
/// 19, valley 15, phase-shifted so no vertex lies on an axis.
fn star() -> Vec<Vec3> {
    const CORNERS: [(f64, f64); 16] = [
        (15.614926198645998, 9.920891079476622),
        (9.767878439200699, 13.913610271852454),
        (4.026290845079015, 18.05654956050111),
        (-2.9314750918489927, 16.745341256178357),
        (-9.920891079476624, 15.614926198645998),
        (-13.913610271852454, 9.767878439200697),
        (-18.05654956050111, 4.026290845079016),
        (-16.745341256178357, -2.9314750918489914),
        (-15.614926198645998, -9.920891079476622),
        (-9.767878439200704, -13.91361027185245),
        (-4.026290845079017, -18.05654956050111),
        (2.9314750918489976, -16.745341256178357),
        (9.920891079476622, -15.614926198646),
        (13.91361027185245, -9.767878439200704),
        (18.05654956050111, -4.026290845079018),
        (16.745341256178357, 2.9314750918489967),
    ];
    CORNERS.iter().map(|&(x, y)| at(x, y, 0.0)).collect()
}

fn check(shape: &kern_topo::Shape, volume: f64, area: f64) {
    validate(shape).unwrap_or_else(|error| panic!("the knob is not a valid solid: {error}"));
    let mass = measure(shape).unwrap();
    assert!(
        (mass.volume - volume).abs() <= 1e-9 * volume,
        "volume: {} but expected {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-9 * area,
        "area: {} but expected {area}",
        mass.area
    );
}

#[test]
fn a_bore_through_a_star_prism_closes_the_plane_face() {
    let body = make_prism(&star(), at(0.0, 0.0, 17.0)).unwrap();
    let bore = make_cylinder(3.0, 19.0, at(0.0, 0.0, -1.0), Vec3::Z).unwrap();
    let part = boolean(BooleanOp::Cut, &body, &[bore]).unwrap();
    assert_eq!(part.solid_count(), 1);

    // FreeCAD 1.1.4: 15887.472093120385 / 4115.381625739652.
    check(&part, 15887.472093120385, 4115.381625739652);

    // A tooth at radius 10 is material; the axis and the space beyond the
    // teeth are not.
    assert!(
        is_inside(&part, at(8.44, 5.36, 8.5)).unwrap(),
        "a tooth at mid-height"
    );
    assert!(!is_inside(&part, at(0.0, 0.0, 8.5)).unwrap(), "the bore");
    assert!(
        !is_inside(&part, at(16.9, 10.7, 8.5)).unwrap(),
        "outside the star"
    );
}

#[test]
fn the_hunts_fluted_knob_builds_end_to_end() {
    let body = make_prism(&star(), at(0.0, 0.0, 17.0)).unwrap();
    let bore = make_cylinder(3.0, 19.0, at(0.0, 0.0, -1.0), Vec3::Z).unwrap();
    let drilled = boolean(BooleanOp::Cut, &body, &[bore]).unwrap();
    let part = chamfer_edge(&drilled, 0.5, at(0.0, 3.0, 17.0)).unwrap();

    // FreeCAD 1.1.4: 15884.98499893629 / 4110.18604120373.
    check(&part, 15884.98499893629, 4110.18604120373);

    // The chamfer removes a ring of material at the top rim: a point just
    // outside the old bore wall is now air above z = 16.5.
    assert!(
        !is_inside(&part, at(0.0, -3.2, 16.9)).unwrap(),
        "the chamfered rim"
    );
    assert!(
        is_inside(&part, at(0.0, -3.2, 15.0)).unwrap(),
        "the bore wall below the chamfer"
    );
}
