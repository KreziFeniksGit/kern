//! Phase-10 step 1: recipes whose boolean operands are operation results.
//!
//! `build_result` refuses a shape it cannot build, and the numbers below are
//! the closed forms of the chained parts, including a drilled plate shelled
//! from its open top.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_script::{Recipe, build_result};
use kern_topo::measure;

const ROUNDED_PLATE_TWO_HOLES: &str = r#"
{
 "ops": [
  {"id": "plate", "op": "box", "size": [60, 40, 4], "at": [0, 0, 0], "line": 1},
  {"id": "round", "op": "fillet", "base": "plate", "radius": 5,
   "edges": [{"near": [0, 0, 2]}, {"near": [60, 0, 2]},
             {"near": [60, 40, 2]}, {"near": [0, 40, 2]}], "line": 3},
  {"id": "h1", "op": "cylinder", "radius": 2, "height": 10,
   "at": [8, 8, -3], "dir": [0, 0, 1], "line": 5},
  {"id": "h2", "op": "cylinder", "radius": 2, "height": 10,
   "at": [52, 32, -3], "dir": [0, 0, 1], "line": 6},
  {"id": "out", "op": "cut", "base": "round", "tools": ["h1", "h2"], "line": 7}
 ],
 "result": "out"
}
"#;

const SHELL_WITH_WALL_HOLE: &str = r#"
{
 "ops": [
  {"id": "box", "op": "box", "size": [80, 50, 30], "at": [0, 0, 0], "line": 1},
  {"id": "cup", "op": "shell", "base": "box", "thickness": 2,
   "open_faces": [{"near": [40, 25, 30]}], "line": 3},
  {"id": "hole", "op": "cylinder", "radius": 4, "height": 10,
   "at": [-5, 25, 15], "dir": [1, 0, 0], "line": 5},
  {"id": "out", "op": "cut", "base": "cup", "tools": ["hole"], "line": 6}
 ],
 "result": "out"
}
"#;

const DOME_WITH_HOLE: &str = r#"
{
 "ops": [
  {"id": "s", "op": "sphere", "radius": 20, "at": [0, 0, 0], "line": 1},
  {"id": "b", "op": "box", "size": [50, 50, 25], "at": [-25, -25, 0], "line": 2},
  {"id": "h", "op": "common", "base": "s", "tools": ["b"], "line": 3},
  {"id": "x", "op": "cylinder", "radius": 3, "height": 15,
   "at": [0, 0, 10], "dir": [0, 0, 1], "line": 4},
  {"id": "c", "op": "cut", "base": "h", "tools": ["x"], "line": 5}
 ],
 "result": "c"
}
"#;

const SHELL_AFTER_CUT: &str = r#"
{
 "ops": [
  {"id": "plate", "op": "box", "size": [40, 30, 10], "at": [0, 0, 0], "line": 1},
  {"id": "bore", "op": "cylinder", "radius": 2, "height": 20,
   "at": [10, 10, -5], "dir": [0, 0, 1], "line": 3},
  {"id": "drilled", "op": "cut", "base": "plate", "tools": ["bore"], "line": 4},
  {"id": "hollow", "op": "shell", "base": "drilled", "thickness": 1,
   "open_faces": [{"near": [20, 15, 10]}], "line": 6}
 ],
 "result": "hollow"
}
"#;

const FILLET_AFTER_CUT: &str = r#"
{
 "ops": [
  {"id": "b", "op": "box", "size": [30, 20, 30], "at": [0, 0, 0], "line": 1},
  {"id": "s", "op": "box", "size": [32, 8, 25], "at": [-1, 6, 10], "line": 2},
  {"id": "u", "op": "cut", "base": "b", "tools": ["s"], "line": 3},
  {"id": "f", "op": "fillet", "base": "u", "radius": 2,
   "edges": [{"near": [30, 0, 5]}], "line": 4}
 ],
 "result": "f"
}
"#;

const FILLET_AFTER_FUSE: &str = r#"
{
 "ops": [
  {"id": "a", "op": "box", "size": [40, 40, 4], "at": [0, 0, 0], "line": 1},
  {"id": "t", "op": "box", "size": [1.5, 30, 20], "at": [10, 5, 3], "line": 2},
  {"id": "u", "op": "fuse", "base": "a", "tools": ["t"], "line": 3},
  {"id": "r", "op": "fillet", "base": "u", "radius": 3,
   "edges": [{"near": [0, 0, 2]}], "line": 4}
 ],
 "result": "r"
}
"#;

fn build(source: &str) -> kern_script::BuiltShape {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    build_result(&recipe).expect("the part is a valid closed solid")
}

#[test]
fn a_filleted_plate_takes_two_holes() {
    let built = build(ROUNDED_PLATE_TWO_HOLES);
    let mass = measure(&built.shape).expect("the plate measures");
    let volume = 9600.0 - (4.0 - PI) * 100.0 - 32.0 * PI;
    assert!(
        (mass.volume - volume).abs() / volume <= 1e-9,
        "volume {} vs {}",
        mass.volume,
        volume
    );
}

#[test]
fn a_shell_takes_a_hole_through_its_wall() {
    let built = build(SHELL_WITH_WALL_HOLE);
    let mass = measure(&built.shape).expect("the cup measures");
    let volume = 22112.0 - 32.0 * PI;
    assert!(
        (mass.volume - volume).abs() / volume <= 1e-9,
        "volume {} vs {}",
        mass.volume,
        volume
    );
}

#[test]
fn a_dome_with_a_blind_hole_is_one_sphere_band() {
    let built = build(DOME_WITH_HOLE);
    // The band runs from the equator up to the rim of the hole at
    // `z = sqrt(400 - 9)`, so two latitude circles bound it and the shell has
    // the band, the floor and the hole's side and bottom: four faces.
    let spheres: Vec<_> = built
        .shape
        .faces()
        .iter()
        .filter(|face| face.surface.kind() == "sphere")
        .collect();
    assert_eq!(spheres.len(), 1, "one sphere face, not overlapping caps");
    assert_eq!(
        spheres[0].wires.len(),
        2,
        "the band is bounded by two loops"
    );
    assert_eq!(
        built.shape.faces().len(),
        4,
        "band, floor, hole side, hole bottom"
    );
    let mass = measure(&built.shape).expect("the dome measures");
    // The hemisphere less the drilled part `r < 3, z > 10`:
    // `2/3 pi 20^3 - (2/3 pi (20^3 - 391^(3/2)) - 90 pi) = pi (2/3 391^(3/2) + 90)`.
    let volume = PI * (2.0 / 3.0 * 391.0 * 391.0_f64.sqrt() + 90.0);
    assert!(
        (mass.volume - volume).abs() / volume <= 1e-9,
        "volume {} vs {}",
        mass.volume,
        volume
    );
}

#[test]
fn a_face_that_does_not_bound_the_solid_is_refused() {
    let mut built = build(DOME_WITH_HOLE);
    let sphere = built
        .shape
        .faces()
        .iter()
        .position(|face| face.surface.kind() == "sphere")
        .expect("the dome has a sphere face");
    // Claim the cap the hole removed instead of the band that is left. The
    // shell stays closed and every edge is still used twice, so only the
    // material-side check can see that the face is not on the boundary.
    built.shape.set_face_domain(
        sphere,
        kern_topo::FaceDomain::Rectangle {
            u0: 0.0,
            u1: 2.0 * PI,
            v0: 1.5,
            v1: PI / 2.0,
        },
    );
    let error = kern_topo::validate(&built.shape).expect_err("the cap is not on the solid");
    assert!(
        matches!(error, kern_topo::ShapeError::FaceNotOnBoundary { face } if face == sphere),
        "{error}"
    );
}

#[test]
fn shelling_a_drilled_plate_matches_its_closed_form() {
    let recipe = Recipe::parse(SHELL_AFTER_CUT).expect("the recipe parses");
    let built = build_result(&recipe).expect("a drilled plate is shelled from its top");
    let mass = measure(&built.shape).expect("the shell measures");
    // 40 x 30 x 10, one r = 2 hole, t = 1, open top. The cavity is the 38 x 28
    // profile less the hole's ring out to r + t = 3, over the 9 high it keeps.
    let volume = 40.0 * 30.0 * 10.0 - PI * 4.0 * 10.0 - (38.0 * 28.0 - PI * 9.0) * 9.0;
    assert!(
        (mass.volume - volume).abs() / volume <= 1e-9,
        "volume {} vs {volume}",
        mass.volume
    );
    let area = 2.0 * (40.0 + 30.0) * 10.0
        + (40.0 * 30.0 - PI * 4.0)
        + 2.0 * PI * 2.0 * 10.0
        + 2.0 * (38.0 + 28.0) * 9.0
        + (38.0 * 28.0 - PI * 9.0)
        + 2.0 * PI * 3.0 * 9.0
        + (40.0 * 30.0 - 38.0 * 28.0)
        + PI * (9.0 - 4.0);
    assert!(
        (mass.area - area).abs() / area <= 1e-9,
        "area {} vs {area}",
        mass.area
    );
    assert_eq!(built.shape.faces().len(), 17);
    assert_eq!(built.shape.solids().len(), 1);
}

#[test]
fn a_fillet_reaches_a_corner_of_a_cut_box() {
    // The slot is in the middle of the box, so it never reaches the corner: the
    // corner edge at (30, 0) is one straight edge over the whole 30 mm height
    // between the floor and the top face. The slot's floor plane used to split
    // that edge into two quads and the fillet was refused; the merged face
    // keeps it whole, so the blend runs the full height.
    let built = build(FILLET_AFTER_CUT);
    let mass = measure(&built.shape).expect("the part measures");
    let volume = 30.0 * 20.0 * 30.0 - 30.0 * 8.0 * 20.0 - 2.0 * 2.0 * (1.0 - PI / 4.0) * 30.0;
    assert!(
        (mass.volume - volume).abs() / volume <= 1e-9,
        "volume {} vs {}",
        mass.volume,
        volume
    );
}

#[test]
fn a_fillet_reaches_a_corner_of_a_fused_box() {
    // The tower's bottom plane crosses the plate's corner edge at z = 3, and
    // the corner edge of the fuse is still one edge. The fillet rounds the
    // plate's 4 mm corner over its whole height.
    let built = build(FILLET_AFTER_FUSE);
    let mass = measure(&built.shape).expect("the part measures");
    let volume = 40.0 * 40.0 * 4.0 + 1.5 * 30.0 * 20.0
        - 1.5 * 30.0 * 1.0
        - 3.0 * 3.0 * (1.0 - PI / 4.0) * 4.0;
    assert!(
        (mass.volume - volume).abs() / volume <= 1e-9,
        "volume {} vs {}",
        mass.volume,
        volume
    );
}
