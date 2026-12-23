//! A face whose boundary wires touch is not a solid.
//!
//! A fillet on the bottom rim of a hole grows the opening on that face. When
//! the opening reaches the wall of the next hole, the two inner wires of the
//! bottom face meet at one point and leave a zero-width neck. A chamfer that
//! fills a boss's shoulder does the same at full width: the top face keeps a
//! wire on the boss wall and another on the chamfer trim, both the same circle.
//! The shell is closed and every edge is used twice, and the volume is right,
//! so every older check passed; OpenCASCADE still calls the STEP invalid, and
//! it is. `validate` now measures the closest approach of each pair of a face's
//! wires and refuses a pair that meets within the shape tolerance, unless it is
//! the single touch of a supported tangent hole.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, Shape, ShapeError, boolean, chamfer_edge, fillet_edge, make_box, make_cylinder,
    validate,
};

/// The two holes of the regression: 7 mm apart, so a 2 mm fillet on the bottom
/// rim of the first grows its opening to 4.5 and meets the second's 2.5.
fn two_holes_seven_apart() -> Shape {
    let plate = make_box(Vec3::new(80.0, 50.0, 4.5), Vec3::new(-40.0, -25.0, 0.0)).unwrap();
    let one = make_cylinder(2.5, 6.5, Vec3::new(0.0, 0.0, -1.0), Vec3::Z).unwrap();
    let two = make_cylinder(2.5, 6.5, Vec3::new(4.949747, -4.949747, -1.0), Vec3::Z).unwrap();
    boolean(BooleanOp::Cut, &plate, &[one, two]).unwrap()
}

#[test]
fn a_fillet_that_makes_two_hole_wires_touch_is_refused() {
    let drilled = two_holes_seven_apart();
    // The blend sits on the bottom rim of the hole at the origin, on the side
    // facing the second hole.
    let near = Vec3::new(2.449747, -4.949747, 0.0);
    match fillet_edge(&drilled, 2.0, near) {
        Ok(blended) => {
            let error =
                validate(&blended).expect_err("the bottom face's two hole wires meet at one point");
            match error {
                ShapeError::FaceWiresTouch { distance, .. } => {
                    assert!(
                        distance < 1e-5,
                        "they meet, not merely come close: {distance}"
                    );
                }
                other => panic!("expected FaceWiresTouch, got {other:?}"),
            }
        }
        Err(_) => {
            // Refusing inside the feature is just as honest; this test only
            // insists that no invalid shape is handed back as valid.
        }
    }
}

#[test]
fn a_fillet_that_leaves_a_wall_between_the_holes_is_kept() {
    let drilled = two_holes_seven_apart();
    let near = Vec3::new(2.449747, -4.949747, 0.0);
    // The opening grows to 4.0, so there is still half a millimetre between
    // the wires; this shape must keep building and validating.
    let blended = fillet_edge(&drilled, 1.5, near).expect("a 1.5 mm fillet leaves a wall");
    let checked = validate(&blended).expect("the wires stay apart");
    assert!(checked.volume > 0.0);
}

/// A boss with a drilled hole, ready for a chamfer on the hole's top rim.
fn boss_with_a_hole() -> Shape {
    let plate = make_box(Vec3::new(140.0, 60.0, 6.5), Vec3::new(-70.0, -30.0, 0.0)).unwrap();
    let boss = make_cylinder(4.0, 13.0, Vec3::new(-11.5, 11.5, 6.5), Vec3::Z).unwrap();
    let body = boolean(BooleanOp::Fuse, &plate, &[boss]).unwrap();
    let hole = make_cylinder(1.5, 21.5, Vec3::new(-11.5, 11.5, -1.0), Vec3::Z).unwrap();
    boolean(BooleanOp::Cut, &body, &[hole]).unwrap()
}

#[test]
fn a_chamfer_that_fills_the_boss_top_is_refused() {
    let drilled = boss_with_a_hole();
    // The 2.5 mm chamfer widens the hole to 4.0, exactly the boss radius: the
    // top face keeps two wires on the same circle and no area between them.
    let near = Vec3::new(-13.0, 11.5, 19.5);
    if let Ok(chamfered) = chamfer_edge(&drilled, 2.5, near) {
        let error =
            validate(&chamfered).expect_err("the boss's top face has two wires on one circle");
        match error {
            ShapeError::FaceWiresTouch { distance, .. } => {
                assert!(distance < 1e-5, "the wires coincide: {distance}");
            }
            other => panic!("expected FaceWiresTouch, got {other:?}"),
        }
    }
}

#[test]
fn a_chamfer_that_leaves_a_shoulder_is_kept() {
    let drilled = boss_with_a_hole();
    // A 2 mm chamfer widens the hole to 3.5 and still leaves half a millimetre
    // of shoulder before the boss wall.
    let near = Vec3::new(-13.0, 11.5, 19.5);
    let chamfered = chamfer_edge(&drilled, 2.0, near).expect("a 2 mm chamfer leaves a shoulder");
    let checked = validate(&chamfered).expect("the wires stay apart");
    assert!(checked.volume > 0.0);
}
