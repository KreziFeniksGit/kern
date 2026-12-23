//! Shelling a box through more than one face.
//!
//! The wall of a 60 x 40 x 25 box with 2 mm walls and both ends open is eight
//! rectangles around a through cavity, so volume and area have closed forms.
//! Openings on two axes leave a rim that is an L, a U or two disjoint strips;
//! those are cut from the box as a cavity and checked the same way.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{make_box, shell_faces, validate};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn assert_close(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-6,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

#[test]
fn a_box_open_at_both_ends_is_a_tube() {
    let (size, thickness) = (at(60.0, 40.0, 25.0), 2.0);
    let shape = make_box(size, Vec3::ZERO).unwrap();
    let open = [at(30.0, 20.0, 25.0), at(30.0, 20.0, 0.0)];
    let tube = shell_faces(&shape, thickness, &open).unwrap();
    let checked = validate(&tube).unwrap();

    let (outer, inner) = (60.0 * 40.0 * 25.0, 56.0 * 36.0 * 25.0);
    assert_close(checked.volume, outer - inner, "volume");
    let sides = 2.0 * (60.0 * 25.0) + 2.0 * (40.0 * 25.0);
    let rims = 2.0 * (60.0 * 40.0 - 56.0 * 36.0);
    let walls = 2.0 * (56.0 + 36.0) * 25.0;
    assert_close(checked.area, sides + rims + walls, "area");
    assert_eq!(tube.faces().len(), 10);
    assert_eq!(tube.solids().len(), 1);
    assert!(tube.solids()[0].voids.is_empty());
}

#[test]
fn one_opening_leaves_a_cup_with_exactly_one_wall() {
    let shape = make_box(at(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let cup = shell_faces(&shape, 1.0, &[at(10.0, 10.0, 10.0)]).unwrap();
    let checked = validate(&cup).unwrap();
    assert_close(checked.volume, 1084.0, "volume");
    assert_eq!(cup.faces().len(), 11);
}

#[test]
fn a_box_open_at_the_top_and_one_side_has_an_l_shaped_rim() {
    let shape = make_box(at(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let open = [at(10.0, 10.0, 10.0), at(10.0, 0.0, 5.0)];
    let cup = shell_faces(&shape, 1.0, &open).unwrap();
    let checked = validate(&cup).unwrap();

    // The cavity touches the top and the -y side, and is inset by one from
    // the other four.
    assert_close(checked.volume, 4000.0 - 18.0 * 19.0 * 9.0, "volume");
    let outer = 2.0 * (20.0 * 10.0) + 20.0 * 10.0 + 20.0 * 20.0;
    let inner = 2.0 * (19.0 * 9.0) + 18.0 * 9.0 + 18.0 * 19.0;
    let rims = (20.0 * 20.0 - 18.0 * 19.0) + (20.0 * 10.0 - 18.0 * 9.0);
    assert_close(checked.area, outer + inner + rims, "area");
    assert_eq!(cup.faces().len(), 10);
    assert_eq!(cup.solids().len(), 1);
    assert!(cup.solids()[0].voids.is_empty());
}

#[test]
fn a_box_open_at_both_ends_and_one_side_has_two_disjoint_rims() {
    let shape = make_box(at(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let open = [
        at(10.0, 10.0, 10.0),
        at(10.0, 10.0, 0.0),
        at(0.0, 10.0, 5.0),
    ];
    let cup = shell_faces(&shape, 1.0, &open).unwrap();
    let checked = validate(&cup).unwrap();

    // The cavity runs through both ends and out of the -x side.
    assert_close(checked.volume, 4000.0 - 19.0 * 18.0 * 10.0, "volume");
    let outer = 2.0 * (20.0 * 10.0) + 20.0 * 10.0;
    let inner = 18.0 * 10.0 + 2.0 * (19.0 * 10.0);
    let rims = 2.0 * (20.0 * 20.0 - 19.0 * 18.0) + (20.0 * 10.0 - 18.0 * 10.0);
    assert_close(checked.area, outer + inner + rims, "area");
    assert_eq!(cup.faces().len(), 10);
    assert_eq!(cup.solids().len(), 1);
    assert!(cup.solids()[0].voids.is_empty());
}

#[test]
fn a_box_open_on_five_sides_leaves_only_the_last_wall() {
    let shape = make_box(at(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let open = [
        at(10.0, 10.0, 10.0),
        at(10.0, 10.0, 0.0),
        at(10.0, 0.0, 5.0),
        at(10.0, 20.0, 5.0),
        at(0.0, 10.0, 5.0),
    ];
    let cup = shell_faces(&shape, 1.0, &open).unwrap();
    let checked = validate(&cup).unwrap();

    // Only the 1 x 20 x 10 wall at +x is left; its four edges are rims.
    assert_close(checked.volume, 1.0 * 20.0 * 10.0, "volume");
    assert_close(
        checked.area,
        2.0 * (20.0 * 10.0) + 2.0 * (1.0 * 20.0) + 2.0 * (1.0 * 10.0),
        "area",
    );
    assert_eq!(cup.faces().len(), 6);
    assert_eq!(cup.solids().len(), 1);
}

#[test]
fn a_box_open_at_both_ends_and_two_opposite_sides_keeps_four_walls() {
    let shape = make_box(at(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let open = [at(0.0, 10.0, 5.0), at(20.0, 10.0, 5.0)];
    let cup = shell_faces(&shape, 1.0, &open).unwrap();
    let checked = validate(&cup).unwrap();

    assert_close(checked.volume, 4000.0 - 20.0 * 18.0 * 8.0, "volume");
    let outer = 2.0 * (20.0 * 10.0) + 2.0 * (20.0 * 20.0);
    let inner = 2.0 * (20.0 * 8.0) + 2.0 * (20.0 * 18.0);
    let rims = 2.0 * (20.0 * 10.0 - 18.0 * 8.0);
    assert_close(checked.area, outer + inner + rims, "area");
    assert_eq!(cup.faces().len(), 10);
}
