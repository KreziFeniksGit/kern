//! Phase-6 gate, first family: booleans of axis-aligned boxes.
//!
//! The expected volumes and areas are closed forms, and `union_overlap` also
//! matches the exact values OCCT stored in `oracle/golden/shapes.json`
//! (volume 1875, area 1050, centre of mass (7.5, 7.5, 7.5), inertia
//! 57812.5 / -12500). A result is only kept when `validate` accepts it, so a
//! test failing here means the boundary is not a closed solid any more.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, Shape, ShapeError, boolean, make_cylinder, make_sphere, measure, validate,
};

fn box3(size: f64, at: Vec3) -> Shape {
    kern_topo::make_box(Vec3::new(size, size, size), at).unwrap()
}

fn cuboid(x: f64, y: f64, z: f64, at: Vec3) -> Shape {
    kern_topo::make_box(Vec3::new(x, y, z), at).unwrap()
}

fn assert_close(got: f64, want: f64, tolerance: f64, what: &str) {
    assert!(
        (got - want).abs() <= tolerance,
        "{what}: {got} but expected {want}"
    );
}

#[test]
fn two_overlapping_boxes_fuse_like_the_stored_occt_shape() {
    let a = box3(10.0, Vec3::ZERO);
    let b = box3(10.0, Vec3::new(5.0, 5.0, 5.0));
    let shape = boolean(BooleanOp::Fuse, &a, &[b]).unwrap();
    let mass = measure(&shape).unwrap();
    assert_eq!(shape.solid_count(), 1);
    assert_close(mass.volume, 1875.0, 1e-9, "volume");
    assert_close(mass.area, 1050.0, 1e-9, "area");
    assert_close(mass.center.x, 7.5, 1e-9, "centre x");
    assert_close(mass.center.y, 7.5, 1e-9, "centre y");
    assert_close(mass.center.z, 7.5, 1e-9, "centre z");
    let expected = [57812.5, 57812.5, 57812.5, -12500.0, -12500.0, -12500.0];
    for (index, want) in expected.iter().enumerate() {
        assert_close(mass.inertia[index], *want, 1e-7, "inertia");
    }
}

#[test]
fn touching_boxes_become_one_solid_without_the_shared_face() {
    let a = cuboid(10.0, 10.0, 10.0, Vec3::ZERO);
    let b = cuboid(10.0, 10.0, 10.0, Vec3::new(10.0, 0.0, 0.0));
    let shape = boolean(BooleanOp::Fuse, &a, &[b]).unwrap();
    let mass = measure(&shape).unwrap();
    assert_eq!(shape.solid_count(), 1, "the shared face must join them");
    assert_close(mass.volume, 2000.0, 1e-9, "volume");
    // A 20x10x10 box: 2*(200) + 2*(200) + 2*(100).
    assert_close(mass.area, 1000.0, 1e-9, "area");
    assert_close(mass.center.x, 10.0, 1e-9, "centre x");
}

/// The fuzzer's `coincident_face:box-box-+x` case `s1_0014`: the tool's
/// corner is written as a decimal literal while the base's shared face is the
/// binary sum `at.x + size.x`, and the two differ by one ulp. The grid used to
/// keep both planes, split the operands into two shells touching face to face
/// and fail validation (`FaceNotOnBoundary`). The decimal geometry really is a
/// shared face, so the fuse must be one solid.
#[test]
fn shared_box_face_written_two_ways_fuses_by_rounded_coordinates() {
    let a = cuboid(4.5786, 8.4096, 4.5673, Vec3::new(-3.8187, -7.0826, -3.8211));
    let b = cuboid(4.0, 8.4096, 4.5673, Vec3::new(0.7599, -7.0826, -3.8211));
    let shape = boolean(BooleanOp::Fuse, &a, &[b]).unwrap();
    validate(&shape).unwrap_or_else(|error| panic!("rounded shared-face fuse is invalid: {error}"));
    assert_eq!(shape.solid_count(), 1, "the shared face must join them");
    let mass = measure(&shape).unwrap();
    let volume = 4.5786 * 8.4096 * 4.5673 + 4.0 * 8.4096 * 4.5673;
    assert_close(mass.volume, volume, 1e-9 * volume, "volume");
    // A one-micrometre gap is a real gap and must stay two solids.
    let apart = cuboid(4.0, 8.4096, 4.5673, Vec3::new(0.759901, -7.0826, -3.8211));
    let split = boolean(BooleanOp::Fuse, &a, &[apart]).unwrap();
    assert_eq!(split.solid_count(), 2, "a micrometre gap stays a gap");
}

#[test]
fn boxes_that_do_not_touch_stay_two_solids() {
    let a = cuboid(10.0, 10.0, 10.0, Vec3::ZERO);
    let b = cuboid(10.0, 10.0, 10.0, Vec3::new(20.0, 0.0, 0.0));
    let shape = boolean(BooleanOp::Fuse, &a, &[b]).unwrap();
    let mass = measure(&shape).unwrap();
    assert_eq!(shape.solid_count(), 2);
    assert_close(mass.volume, 2000.0, 1e-9, "volume");
    assert_close(mass.area, 1200.0, 1e-9, "area");
    assert_close(mass.center.x, 15.0, 1e-9, "centre x");
}

#[test]
fn the_common_of_two_boxes_is_the_shared_corner() {
    let a = box3(10.0, Vec3::ZERO);
    let b = box3(10.0, Vec3::new(5.0, 5.0, 5.0));
    let shape = boolean(BooleanOp::Common, &a, &[b]).unwrap();
    let mass = measure(&shape).unwrap();
    assert_eq!(shape.solid_count(), 1);
    assert_close(mass.volume, 125.0, 1e-9, "volume");
    assert_close(mass.area, 150.0, 1e-9, "area");
    assert_close(mass.center.x, 7.5, 1e-9, "centre x");
}

#[test]
fn cutting_a_corner_off_a_box_keeps_the_area() {
    let a = box3(10.0, Vec3::ZERO);
    let b = box3(10.0, Vec3::new(5.0, 5.0, 5.0));
    let shape = boolean(BooleanOp::Cut, &a, &[b]).unwrap();
    let mass = measure(&shape).unwrap();
    assert_eq!(shape.solid_count(), 1);
    assert_close(mass.volume, 875.0, 1e-9, "volume");
    // Three 5x5 faces leave the cube and three enter.
    assert_close(mass.area, 600.0, 1e-9, "area");
}

#[test]
fn a_cut_that_removes_everything_is_an_empty_result() {
    let a = box3(10.0, Vec3::ZERO);
    let b = box3(20.0, Vec3::new(-5.0, -5.0, -5.0));
    let error = boolean(BooleanOp::Cut, &a, &[b]).unwrap_err();
    assert_eq!(error, ShapeError::EmptyResult);
}

#[test]
fn a_curved_tool_cuts_an_exact_hole() {
    // The closed forms are exact, but the internal measure integrates a
    // polygonal copy of every trimmed boundary, one chord per 1.4 degrees of
    // the underlying curve. That leaves its area short by about six parts per
    // million on a boundary that runs all the way round, so the check allows
    // `1e-5` relative. The exported STEP keeps the exact curves and the oracle
    // measures those.
    let tolerance = 1e-5;
    let a = box3(10.0, Vec3::ZERO);
    let hole = make_cylinder(2.0, 12.0, Vec3::new(5.0, 5.0, -1.0), Vec3::Z).unwrap();
    let shape = boolean(BooleanOp::Cut, &a, &[hole]).unwrap();
    assert!(validate(&shape).is_ok());
    let mass = measure(&shape).unwrap();
    // A full cylinder of radius two, ten deep.
    let volume = 1000.0 - 40.0 * std::f64::consts::PI;
    assert_close(mass.volume, volume, tolerance * volume, "volume");
    assert_close(
        mass.area,
        600.0 + 32.0 * std::f64::consts::PI,
        tolerance * 700.0,
        "area",
    );
    let ball = make_sphere(5.0, Vec3::ZERO).unwrap();
    let shape = boolean(BooleanOp::Common, &a, &[ball]).unwrap();
    assert!(validate(&shape).is_ok());
    let mass = measure(&shape).unwrap();
    // One octant of the ball that sits in the box's corner.
    let octant = 4.0 / 3.0 * std::f64::consts::PI * 125.0 / 8.0;
    assert_close(mass.volume, octant, tolerance * octant, "octant volume");
}

#[test]
fn a_tilted_cylinder_leaves_a_clean_hole() {
    // The axis is a line through the middle of the box; it leaves through the
    // z face, so the material removed is a cylinder of radius 1.5 over the
    // chord of the box along that line.
    let tolerance = 1e-5;
    let box_side = 20.0;
    let radius = 1.5;
    let direction = Vec3::new(0.3, 0.4, 1.0).normalized().unwrap();
    let middle = Vec3::new(10.0, 10.0, 10.0);
    let start = middle - direction * 30.0;
    let hole = make_cylinder(radius, 60.0, start, direction).unwrap();
    let shape = boolean(BooleanOp::Cut, &box3(box_side, Vec3::ZERO), &[hole]).unwrap();
    assert!(validate(&shape).is_ok());
    let mass = measure(&shape).unwrap();
    let reach = (0.5 * box_side / direction.z.abs())
        .min(0.5 * box_side / direction.y.abs())
        .min(0.5 * box_side / direction.x.abs());
    let volume = box_side.powi(3) - std::f64::consts::PI * radius * radius * 2.0 * reach;
    assert_close(mass.volume, volume, tolerance * volume, "volume");
    // The hole takes an ellipse out of each of the two faces it crosses -- the
    // plane is oblique to the axis, so the ellipse is `1 / |d.z|` bigger than
    // the circle -- and adds its own wall.
    let opening = std::f64::consts::PI * radius * radius / direction.z.abs();
    let wall = 2.0 * std::f64::consts::PI * radius * 2.0 * reach;
    let area = 6.0 * box_side.powi(2) - 2.0 * opening + wall;
    assert_close(mass.area, area, tolerance * area, "area");
}

#[test]
fn two_perpendicular_equal_cylinders_meet_in_the_steinmetz_volume() {
    // Two cylinders of radius 1.5 with perpendicular axes through the middle of
    // a 10 mm cube: each takes 10 pi r^2, and their overlap is the Steinmetz
    // solid of volume 16 r^3 / 3.
    let tolerance = 1e-5;
    let radius = 1.5;
    let a = box3(10.0, Vec3::new(-5.0, -5.0, -5.0));
    let x = make_cylinder(radius, 20.0, Vec3::new(-10.0, 0.0, 0.0), Vec3::X).unwrap();
    let z = make_cylinder(radius, 20.0, Vec3::new(0.0, 0.0, -10.0), Vec3::Z).unwrap();
    let shape = boolean(BooleanOp::Cut, &a, &[x, z]).unwrap();
    assert!(validate(&shape).is_ok());
    let mass = measure(&shape).unwrap();
    let volume =
        1000.0 - 2.0 * 10.0 * std::f64::consts::PI * radius * radius + 16.0 * radius.powi(3) / 3.0;
    assert_close(mass.volume, volume, tolerance * volume, "volume");
}

#[test]
fn four_close_holes_leave_a_valid_plate() {
    // Four holes that sit close to one another (the pair at the top left is
    // about half a radius apart). Bridging the holes into the outer wire has
    // to pick a bridge that does not cross another hole, or ear clipping has
    // no ear to work with and the face has no region at all.
    let plate = cuboid(40.756, 43.792, 6.867, Vec3::ZERO);
    let holes = [
        (22.514, 16.729, 1.256),
        (7.917, 19.345, 2.905),
        (18.772, 19.094, 1.220),
        (15.359, 13.042, 1.007),
    ];
    let mut tools = Vec::new();
    for (x, y, radius) in holes {
        tools.push(make_cylinder(radius, 10.867, Vec3::new(x, y, -2.0), Vec3::Z).unwrap());
    }
    let shape = boolean(BooleanOp::Cut, &plate, &tools).unwrap();
    let validation = validate(&shape).unwrap();
    let removed: f64 = holes
        .iter()
        .map(|(_, _, radius)| std::f64::consts::PI * radius * radius * 6.867)
        .sum();
    let volume = plate_volume() - removed;
    assert_close(validation.volume, volume, 1e-5 * volume, "volume");
}

fn plate_volume() -> f64 {
    40.756 * 43.792 * 6.867
}

#[test]
fn the_fused_solid_passes_the_validity_check() {
    let a = cuboid(4.0, 6.0, 2.0, Vec3::new(1.0, 2.0, 3.0));
    let b = cuboid(3.0, 3.0, 5.0, Vec3::new(2.0, 4.0, 1.0));
    let shape = boolean(BooleanOp::Fuse, &a, &[b]).unwrap();
    let validation = validate(&shape).unwrap();
    assert!(validation.volume > 0.0);
    let mass = measure(&shape).unwrap();
    assert_close(validation.volume, mass.volume, 1e-12, "volume");
}

#[test]
fn one_plane_used_from_both_sides_carries_two_faces() {
    // A slot from above and a slot from below whose floors are both at z = 5:
    // the two floors lie on the same plane and face opposite ways, so the
    // boolean must build two faces on that plane rather than one patch.
    let plate = cuboid(20.0, 10.0, 10.0, Vec3::ZERO);
    let above = cuboid(6.0, 8.0, 7.0, Vec3::new(4.0, 1.0, 5.0));
    let below = cuboid(6.0, 8.0, 7.0, Vec3::new(12.0, 1.0, -2.0));
    let shape = boolean(BooleanOp::Cut, &plate, &[above, below]).unwrap();
    validate(&shape).unwrap_or_else(|error| panic!("the cut plate is not a valid solid: {error}"));
    let mass = measure(&shape).unwrap();
    assert_eq!(shape.solid_count(), 1);
    // Two slots of 6 x 8 x 5 out of a 20 x 10 x 10 plate.
    assert_close(mass.volume, 1520.0, 1e-9, "volume");
    // Each slot takes 6 x 8 out of the plate's face, opens its four walls of
    // 5 deep and adds its 6 x 8 floor.
    assert_close(mass.area, 1000.0 + 2.0 * 140.0, 1e-9, "area");
    // Count the faces on the shared plane: upward from below and down from
    // above are two faces, not one.
    let floors = shape
        .faces()
        .iter()
        .filter(|face| {
            let kern_topo::FaceSurface::Plane(plane) = &face.surface else {
                return false;
            };
            let normal = plane.frame().z();
            normal.cross(Vec3::Z).norm() <= 1e-9 && (plane.frame().origin().z - 5.0).abs() <= 1e-9
        })
        .count();
    assert_eq!(floors, 2, "one plane, two faces");
}
