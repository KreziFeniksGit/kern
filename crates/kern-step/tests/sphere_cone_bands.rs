//! Curved faces cut by holes and by a winding boundary: a sphere with a side
//! pipe, boss and bores; a ball head whose slot meets a stem; a hemispherical
//! bowl with drain holes; and conical walls with vents or a handle opening.
//!
//! Each face is bounded by one or two latitude circles plus loops that do not
//! lie on a chart line. The reader has to keep the latitude circles as the band
//! bounds and place the other loops as holes, or close a winding boundary
//! against its latitude cap, instead of choosing the largest chart area (which
//! is zero for a latitude circle) as the outer loop.
#![allow(clippy::unwrap_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, Shape, boolean, make_box, make_cone, make_cylinder, make_sphere, measure,
    shell_faces,
};

fn round_trip(shape: &Shape) -> Shape {
    let text = kern_step::write(shape).unwrap();
    kern_step::read(&text).unwrap()
}

fn assert_same_shape(before: &Shape, after: &Shape) {
    let one = measure(before).unwrap();
    let two = measure(after).unwrap();
    let volume_error = (one.volume - two.volume).abs() / one.volume.max(1.0);
    let area_error = (one.area - two.area).abs() / one.area.max(1.0);
    assert!(
        volume_error <= 1e-6,
        "volume {} became {} ({volume_error:e})",
        one.volume,
        two.volume
    );
    assert!(
        area_error <= 1e-6,
        "area {} became {} ({area_error:e})",
        one.area,
        two.area
    );
    assert_eq!(before.faces().len(), after.faces().len(), "face count");
}

/// Ball valve body: sphere fused with a through pipe and a top boss, bored
/// along both axes. The sphere face is a band between the boss latitude and
/// the two pipe openings, one of which is traced across the seam as a spline.
#[test]
fn a_sphere_band_with_a_boss_and_two_pipe_holes_round_trips() {
    let sphere = make_sphere(28.0, Vec3::ZERO).unwrap();
    let pipe = make_cylinder(16.0, 110.0, Vec3::new(-55.0, 0.0, 0.0), Vec3::X).unwrap();
    let boss = make_cylinder(12.0, 45.0, Vec3::ZERO, Vec3::Z).unwrap();
    let fused = boolean(BooleanOp::Fuse, &sphere, &[pipe, boss]).unwrap();
    let flow = make_cylinder(10.0, 114.0, Vec3::new(-57.0, 0.0, 0.0), Vec3::X).unwrap();
    let stem = make_cylinder(6.0, 46.0, Vec3::ZERO, Vec3::Z).unwrap();
    let body = boolean(BooleanOp::Cut, &fused, &[flow, stem]).unwrap();
    assert_same_shape(&body, &round_trip(&body));
}

/// Ball head: a sphere fused to a stem below and slotted from the top. The
/// sphere face is the strip between the slot's winding boundary and the
/// latitude circle where the stem enters.
#[test]
fn a_slotted_sphere_with_a_stem_round_trips() {
    let sphere = make_sphere(16.0, Vec3::ZERO).unwrap();
    let stem = make_cylinder(8.0, 35.0, Vec3::new(0.0, 0.0, -45.0), Vec3::Z).unwrap();
    let fused = boolean(BooleanOp::Fuse, &sphere, &[stem]).unwrap();
    let slot = make_box(Vec3::new(40.0, 5.0, 20.0), Vec3::new(-20.0, -2.5, 0.0)).unwrap();
    let head = boolean(BooleanOp::Cut, &fused, &[slot]).unwrap();
    assert_same_shape(&head, &round_trip(&head));
}

/// Bowl strainer: a thin hemispherical shell with oblique drain holes through
/// the outer sphere. The sphere face is a band between the pole opening and
/// the equator with several tilted holes.
#[test]
fn a_hemisphere_band_with_oblique_holes_round_trips() {
    let sphere = make_sphere(40.0, Vec3::ZERO).unwrap();
    let low = make_box(Vec3::new(90.0, 90.0, 45.0), Vec3::new(-45.0, -45.0, -45.0)).unwrap();
    let hemi = boolean(BooleanOp::Common, &sphere, &[low]).unwrap();
    let inner = make_sphere(37.5, Vec3::ZERO).unwrap();
    let bowl = boolean(BooleanOp::Cut, &hemi, &[inner]).unwrap();
    let holes = [
        (0.0, 0.0),
        (15.0, 0.0),
        (-15.0, 0.0),
        (0.0, 15.0),
        (0.0, -15.0),
    ]
    .map(|(x, y)| make_cylinder(3.0, 25.0, Vec3::new(x, y, -48.0), Vec3::Z).unwrap());
    let strainer = boolean(BooleanOp::Cut, &bowl, &holes).unwrap();
    assert_same_shape(&strainer, &round_trip(&strainer));
}

/// Lamp shade: a conical shell open at both ends, pierced by two crossing
/// vents. The outer cone face is a band between two latitude circles with
/// four holes.
#[test]
fn a_cone_band_with_crossing_vents_round_trips() {
    let cone = make_cone(35.0, 12.5, 45.0, Vec3::ZERO, Vec3::Z).unwrap();
    let shade = shell_faces(
        &cone,
        1.0,
        &[Vec3::new(5.0, 5.0, 0.0), Vec3::new(1.0, 1.0, 45.0)],
    )
    .unwrap();
    let vent_x = make_cylinder(3.0, 70.0, Vec3::new(-35.0, 0.0, 30.0), Vec3::X).unwrap();
    let vent_y = make_cylinder(3.0, 70.0, Vec3::new(0.0, -35.0, 30.0), Vec3::Y).unwrap();
    let pierced = boolean(BooleanOp::Cut, &shade, &[vent_x, vent_y]).unwrap();
    assert_same_shape(&pierced, &round_trip(&pierced));
}

/// Feed scoop: a conical cup open at the top with a handle fused into its
/// wall and a hanging hole drilled through the handle. The handle's opening in
/// the outer cone is a curved four-edge loop on a band between two latitudes.
#[test]
fn a_cone_band_with_a_handle_opening_round_trips() {
    let cone = make_cone(30.0, 45.0, 50.0, Vec3::ZERO, Vec3::Z).unwrap();
    let cup = shell_faces(&cone, 2.0, &[Vec3::new(0.0, 0.0, 50.0)]).unwrap();
    let handle = make_box(Vec3::new(58.1, 14.0, 8.0), Vec3::new(41.9, -7.0, 38.0)).unwrap();
    let fused = boolean(BooleanOp::Fuse, &cup, &[handle]).unwrap();
    let hang = make_cylinder(3.5, 15.0, Vec3::new(92.0, 0.0, 35.0), Vec3::Z).unwrap();
    let scoop = boolean(BooleanOp::Cut, &fused, &[hang]).unwrap();
    assert_same_shape(&scoop, &round_trip(&scoop));
}

/// Faucet knob: a conical hub whose outer face runs from the bottom latitude
/// circle up to a rim scalloped by six spheres. The rim wire winds in the
/// negative `u` direction and folds back slightly where the last traced arc
/// meets the rim; the face is the strip between that graph and the bottom
/// circle.
#[test]
fn a_cone_band_with_a_scalloped_rim_round_trips() {
    let cone = make_cone(22.0, 26.0, 18.0, Vec3::ZERO, Vec3::Z).unwrap();
    let knobs = (0..6)
        .map(|index| {
            let angle = std::f64::consts::TAU * f64::from(index) / 6.0;
            make_sphere(9.0, Vec3::new(32.0 * angle.cos(), 32.0 * angle.sin(), 12.0)).unwrap()
        })
        .collect::<Vec<_>>();
    let pocket = make_box(Vec3::new(8.0, 8.0, 13.0), Vec3::new(-4.0, -4.0, -1.0)).unwrap();
    let mut tools = knobs;
    tools.push(pocket);
    let body = boolean(BooleanOp::Cut, &cone, &tools).unwrap();
    assert_same_shape(&body, &round_trip(&body));
}
