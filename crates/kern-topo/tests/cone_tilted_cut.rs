//! A box cut by a tilted cone whose wall crosses it in a band.
//!
//! The printable-part hunt (`hunt4_tilted_cone_cut.md`, seed 63 group
//! `coneaxis`) reported that every tilted cone cut either built an open shell
//! (`INVALID_RESULT`: an edge used once) or refused late. A tilted plane cuts
//! one nappe of a cone in an exact ellipse; on the cone's chart the two
//! boundary loops wind once each about the axis, and the kept band between
//! them has no flat chart area to read. These cases used to be refused or
//! broken.
//!
//! The reference values are FreeCAD 1.1.4's (OCCT 7.8.1) on the same recipes.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{BooleanOp, Shape, boolean, make_box, make_cone, measure, validate};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn check(part: &Shape, volume: f64, area: f64) {
    assert_eq!(part.solid_count(), 1);
    validate(part).unwrap_or_else(|error| panic!("the cut is not a valid solid: {error}"));
    let mass = measure(part).unwrap();
    assert!(
        (mass.volume - volume).abs() <= 2e-9 * volume,
        "volume: {} but expected {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 2e-9 * area,
        "area: {} but expected {area}",
        mass.area
    );
}

#[test]
fn the_hunts_tilted_cone_cut_builds_a_closed_cone_band() {
    // p63_00006: box 25 x 30 x 14 cut by a tilted cone (r 0.5 to 2.5, height
    // 82.96987405076617) whose wall leaves two winding loops on the cone.
    // FreeCAD 1.1.4: 10270.821131766039 / 3320.071659553806.
    let body = make_box(at(25.0, 30.0, 14.0), Vec3::ZERO).unwrap();
    let cone = make_cone(
        0.5,
        2.5,
        82.96987405076617,
        at(45.198026733661145, 37.101960300205484, -5.780547664827271),
        Vec3::new(-0.7881903427659646, -0.5327707328248352, 0.3080768245353086),
    )
    .unwrap();
    let part = boolean(BooleanOp::Cut, &body, &[cone]).unwrap();
    check(&part, 10270.821131766039, 3320.071659553806);
}

#[test]
fn a_shallow_tilted_cone_cut_through_a_thin_plate_builds() {
    // p63_00183: box 40 x 25 x 7.5 cut by a tilted cone (r 1.0 to 2.0, height
    // 95.524865872714). The tilted cut is shallow, so the loop ellipse is
    // long and thin. FreeCAD 1.1.4: 7254.791951874547 / 3233.917216899493.
    let body = make_box(at(40.0, 25.0, 7.5), Vec3::ZERO).unwrap();
    let cone = make_cone(
        1.0,
        2.0,
        95.524865872714,
        at(-21.22261951547153, 34.278035115522584, -6.626069910603494),
        Vec3::new(0.8630762082492801, -0.4559657826589699, 0.21724332854713474),
    )
    .unwrap();
    let part = boolean(BooleanOp::Cut, &body, &[cone]).unwrap();
    check(&part, 7254.791951874547, 3233.917216899493);
}

#[test]
fn a_steeply_tilted_cone_cut_builds() {
    // p63_00381: box 20 x 20 x 8 cut by a tilted cone opening downward
    // (r 1.0 to 2.5, height 58.787753826796276).
    // FreeCAD 1.1.4: 2986.7917622626264 / 1623.8143719038083.
    let body = make_box(at(20.0, 20.0, 8.0), Vec3::ZERO).unwrap();
    let cone = make_cone(
        1.0,
        2.5,
        58.787753826796276,
        at(29.601511147919446, 29.166864497438826, 14.602455661534673),
        Vec3::new(
            -0.6668569513872056,
            -0.6520699720526592,
            -0.36070286654503636,
        ),
    )
    .unwrap();
    let part = boolean(BooleanOp::Cut, &body, &[cone]).unwrap();
    check(&part, 2986.7917622626264, 1623.8143719038083);
}
