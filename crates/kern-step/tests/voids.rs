//! A solid with an internal void, as OCCT writes it: the cavity is a
//! `BREP_WITH_VOIDS` whose void shell is an `ORIENTED_CLOSED_SHELL` with the
//! orientation flag `.F.`, so the spherical face's own `.T.` is turned round.
//! The material then lies outside the ball and the face's normal points into
//! the hollow, away from the material; mass properties subtract the hollow and
//! the writer has to reproduce the same encoding.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;

const BOX_WITH_VOID: &str = include_str!("data/box_with_void.step");
const BOX_WITH_RECTANGULAR_VOID: &str = include_str!("data/box_with_rectangular_void.step");
const BOX_TWO_VOIDS: &str = include_str!("data/box_two_voids.step");
const CYLINDER_WITH_VOID: &str = include_str!("data/cylinder_with_void.step");

/// Side of the cube.
const SIDE: f64 = 20.0;
/// Radius of the spherical hollow at its centre.
const HOLE: f64 = 4.0;

fn material_volume() -> f64 {
    SIDE * SIDE * SIDE - 4.0 / 3.0 * PI * HOLE * HOLE * HOLE
}

fn surface_area() -> f64 {
    6.0 * SIDE * SIDE + 4.0 * PI * HOLE * HOLE
}

/// The cube's moment about a centroidal axis minus the ball's.
fn moment_of_inertia() -> f64 {
    let cube = SIDE * SIDE * SIDE;
    let ball = 4.0 / 3.0 * PI * HOLE * HOLE * HOLE;
    cube * SIDE * SIDE / 6.0 - 0.4 * ball * HOLE * HOLE
}

fn close(got: f64, want: f64) -> bool {
    (got - want).abs() <= 1e-9 * want.abs().max(1.0)
}

#[test]
fn the_hollow_is_read_as_material_removed() {
    let shape = kern_step::read(BOX_WITH_VOID).unwrap();
    assert_eq!(shape.solids().len(), 1);
    assert_eq!(
        shape.solids()[0].voids.len(),
        1,
        "the hollow is a void shell"
    );
    assert_eq!(shape.faces().len(), 7, "six faces and the hollow's");
    let mass = kern_topo::measure(&shape).unwrap();
    assert!(
        close(mass.volume, material_volume()),
        "volume {}",
        mass.volume
    );
    assert!(close(mass.area, surface_area()), "area {}", mass.area);
    assert!(close(mass.center.x, 10.0));
    assert!(close(mass.center.y, 10.0));
    assert!(close(mass.center.z, 10.0));
    assert!(
        close(mass.inertia[0], moment_of_inertia()),
        "inertia {}",
        mass.inertia[0]
    );
}

#[test]
fn a_point_in_the_hollow_is_outside_the_material() {
    let shape = kern_step::read(BOX_WITH_VOID).unwrap();
    let inside =
        |x: f64, y: f64, z: f64| kern_topo::inside_shape(&shape, Vec3::new(x, y, z)).unwrap();
    assert!(inside(1.0, 1.0, 1.0), "a corner of the cube is material");
    assert!(
        inside(10.0, 10.0, 5.5),
        "the shell above the hollow is material"
    );
    assert!(
        !inside(10.0, 10.0, 10.0),
        "the middle of the hollow is empty"
    );
    assert!(
        !inside(10.0, 10.0, 7.0),
        "the upper part of the hollow is empty"
    );
    assert!(!inside(-1.0, 10.0, 10.0), "outside the cube");
}

#[test]
fn a_rectangular_hollow_with_planar_faces_measures_and_writes() {
    // A cube with a smaller cube removed. Its void shell has six planes, so
    // the shell's orientation flag has to reverse the winding of every face's
    // loop, not just the sense of a single curved face.
    let shape = kern_step::read(BOX_WITH_RECTANGULAR_VOID).unwrap();
    assert_eq!(shape.solids()[0].voids.len(), 1);
    assert_eq!(shape.faces().len(), 12);
    let mass = kern_topo::measure(&shape).unwrap();
    assert!(close(mass.volume, 7488.0), "volume {}", mass.volume);
    assert!(close(mass.area, 2784.0), "area {}", mass.area);
    let inside =
        |x: f64, y: f64, z: f64| kern_topo::inside_shape(&shape, Vec3::new(x, y, z)).unwrap();
    assert!(inside(1.0, 1.0, 1.0));
    assert!(!inside(10.0, 10.0, 10.0));
    assert!(!inside(6.5, 10.0, 10.0));
    assert!(inside(5.0, 10.0, 10.0));

    let text = kern_step::write(&shape).unwrap();
    assert!(text.contains("BREP_WITH_VOIDS('',"));
    let again = kern_step::read(&text).unwrap();
    let mass = kern_topo::measure(&again).unwrap();
    assert!(close(mass.volume, 7488.0), "volume {}", mass.volume);
    assert!(close(mass.area, 2784.0), "area {}", mass.area);
}

#[test]
fn a_rectangular_hollow_meshes_with_the_void_taken_out() {
    // The reader has to reverse the void shell's wires, not only the faces'
    // sense: the mesher's planar faces fill the region on the left of their
    // wire, so a shell turned round with unreversed wires adds the cavity
    // instead of subtracting it.
    let shape = kern_step::read(BOX_WITH_RECTANGULAR_VOID).unwrap();
    let mesh = kern_mesh::mesh(&shape, 0.05).unwrap();
    assert!(close(mesh.volume(), 7488.0), "volume {}", mesh.volume());
}

#[test]
fn every_void_shell_subtracts() {
    // Two disjoint spherical hollows in one solid: the result must subtract
    // both, and the writer must keep both shells.
    let shape = kern_step::read(BOX_TWO_VOIDS).unwrap();
    assert_eq!(shape.solids()[0].voids.len(), 2);
    assert_eq!(shape.faces().len(), 8);
    let mass = kern_topo::measure(&shape).unwrap();
    assert!(
        close(mass.volume, 8000.0 - 72.0 * PI),
        "volume {}",
        mass.volume
    );
    assert!(close(mass.area, 2400.0 + 72.0 * PI), "area {}", mass.area);
    let inside =
        |x: f64, y: f64, z: f64| kern_topo::inside_shape(&shape, Vec3::new(x, y, z)).unwrap();
    assert!(inside(10.0, 10.0, 10.0), "material between the two hollows");
    assert!(!inside(5.0, 10.0, 10.0));
    assert!(!inside(15.0, 10.0, 10.0));

    let text = kern_step::write(&shape).unwrap();
    assert_eq!(text.matches("ORIENTED_CLOSED_SHELL('',*,").count(), 2);
    let again = kern_step::read(&text).unwrap();
    assert_eq!(again.solids()[0].voids.len(), 2);
    let mass = kern_topo::measure(&again).unwrap();
    assert!(
        close(mass.volume, 8000.0 - 72.0 * PI),
        "volume {}",
        mass.volume
    );
}

#[test]
fn a_void_inside_a_cylinder_uses_the_general_classifier() {
    // The outer shell is a cylinder, so the solid's class is General and both
    // the material and the hollow are decided by casting rays at the faces.
    let shape = kern_step::read(CYLINDER_WITH_VOID).unwrap();
    assert_eq!(shape.faces().len(), 4);
    let mass = kern_topo::measure(&shape).unwrap();
    assert!(
        close(mass.volume, 2000.0 * PI - 256.0 * PI / 3.0),
        "volume {}",
        mass.volume
    );
    assert!(close(mass.area, 664.0 * PI), "area {}", mass.area);
    let inside =
        |x: f64, y: f64, z: f64| kern_topo::inside_shape(&shape, Vec3::new(x, y, z)).unwrap();
    assert!(!inside(0.0, 0.0, 10.0), "the middle of the hollow is empty");
    assert!(inside(8.0, 0.0, 10.0), "the cylinder wall is material");
    assert!(inside(0.0, 0.0, 1.0), "the base is material");
}

#[test]
fn a_plane_through_the_centre_can_open_a_spherical_void() {
    // Cutting a spherical hollow in half across its centre opens it into the
    // new planar face. The cavity is now a hemisphere bounded by a great
    // circle: on the sphere's own chart that circle is a meridian, a line with
    // no area and no winding, so the boolean has to turn the sphere to make
    // the circle its equator and the kept half a pole cap.
    let base = kern_step::read(BOX_WITH_VOID).unwrap();
    let tool = kern_topo::make_box(Vec3::new(10.0, 20.0, 20.0), Vec3::ZERO).unwrap();
    let shape = kern_topo::boolean(
        kern_topo::BooleanOp::Common,
        &base,
        std::slice::from_ref(&tool),
    )
    .unwrap();
    // 10*20*20 = 4000 minus half the r = 4 ball, 2/3*pi*4^3.
    let volume = 4000.0 - 128.0 * PI / 3.0;
    // The five full faces, the cut plane less the r = 4 disk, and the half
    // ball: 1600 + 16*pi.
    let area = 1600.0 + 16.0 * PI;
    let mass = kern_topo::measure(&shape).unwrap();
    assert!(close(mass.volume, volume), "volume {}", mass.volume);
    assert!(close(mass.area, area), "area {}", mass.area);
    assert_eq!(shape.solids().len(), 1);
    assert!(shape.solids()[0].voids.is_empty());
    let inside =
        |x: f64, y: f64, z: f64| kern_topo::inside_shape(&shape, Vec3::new(x, y, z)).unwrap();
    assert!(
        !inside(10.0, 10.0, 10.0),
        "the middle of the half ball is empty"
    );
    assert!(inside(5.0, 10.0, 10.0), "material beyond the half ball");
    assert!(!inside(9.9, 10.0, 10.0), "the hollow reaches the cut plane");
    assert!(inside(9.0, 10.0, 4.0), "material below the cavity");
    assert!(!inside(10.5, 10.0, 10.0), "beyond the cut plane");
    let checked = kern_topo::validate(&shape).unwrap();
    assert!(
        close(checked.volume, volume),
        "validated volume {}",
        checked.volume
    );

    let text = kern_step::write(&shape).unwrap();
    let again = kern_step::read(&text).unwrap();
    let mass = kern_topo::measure(&again).unwrap();
    assert!(close(mass.volume, volume), "volume {}", mass.volume);
    assert!(close(mass.area, area), "area {}", mass.area);
}

#[test]
fn the_writer_keeps_the_void() {
    let shape = kern_step::read(BOX_WITH_VOID).unwrap();
    let text = kern_step::write(&shape).unwrap();
    assert!(
        text.contains("BREP_WITH_VOIDS('',"),
        "no void in the output"
    );
    assert!(text.contains("ORIENTED_CLOSED_SHELL('',*,"));
    let again = kern_step::read(&text).unwrap();
    assert_eq!(again.solids()[0].voids.len(), 1);
    assert_eq!(again.faces().len(), 7);
    let mass = kern_topo::measure(&again).unwrap();
    assert!(
        close(mass.volume, material_volume()),
        "volume {}",
        mass.volume
    );
    assert!(close(mass.area, surface_area()), "area {}", mass.area);
}

#[test]
fn a_void_shell_flag_is_composed_with_the_faces_own_sense() {
    // The same shape, encoded the other way round: the shell is not reversed
    // and the spherical face carries the reversed sense itself. Both say the
    // same thing about the material.
    let flipped = "ORIENTED_CLOSED_SHELL('',*,#166,.F.)";
    let face = "ADVANCED_FACE('',(#168),#172,.T.)";
    assert_eq!(BOX_WITH_VOID.matches(flipped).count(), 1);
    assert_eq!(BOX_WITH_VOID.matches(face).count(), 1);
    let text = BOX_WITH_VOID
        .replace(flipped, "ORIENTED_CLOSED_SHELL('',*,#166,.T.)")
        .replace(face, "ADVANCED_FACE('',(#168),#172,.F.)");
    let shape = kern_step::read(&text).unwrap();
    let mass = kern_topo::measure(&shape).unwrap();
    assert!(
        close(mass.volume, material_volume()),
        "volume {}",
        mass.volume
    );
    assert!(close(mass.area, surface_area()), "area {}", mass.area);
}
