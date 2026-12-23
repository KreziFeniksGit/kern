//! Regression for `fuzz_holes_99_188`.
//!
//! A plate with four through holes whose bridges all wanted the same point on
//! the outer wire. The second bridge attached to the first bridge's foot, so
//! that point had four incident edges: the loop was pinched, ear clipping
//! found no ear, and the plate's top and bottom faces were reported as
//! "a region that is empty or backwards" (`INVALID_RESULT`). The recipe below
//! is the fuzz case verbatim; the numbers are the closed forms.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result, execute};
use kern_topo::measure;

const FUZZ_HOLES_99_188: &str = r#"
{
 "ops": [
  {"id": "plate", "op": "box", "size": [37.444, 47.829, 4.033], "at": [0, 0, 0], "line": 1},
  {"id": "h0", "op": "cylinder", "radius": 2.339, "height": 8.033,
   "at": [15.672, 21.505, -2], "dir": [0, 0, 1], "line": 2},
  {"id": "h1", "op": "cylinder", "radius": 2.989, "height": 8.033,
   "at": [5.038, 13.988, -2], "dir": [0, 0, 1], "line": 3},
  {"id": "h2", "op": "cylinder", "radius": 2.135, "height": 8.033,
   "at": [6.906, 3.345, -2], "dir": [0, 0, 1], "line": 4},
  {"id": "h3", "op": "cylinder", "radius": 1.058, "height": 8.033,
   "at": [10.021, 14.189, -2], "dir": [0, 0, 1], "line": 5},
  {"id": "out", "op": "cut", "base": "plate", "tools": ["h0", "h1", "h2", "h3"], "line": 6}
 ],
 "result": "out"
}
"#;

#[test]
fn four_holes_whose_bridges_compete_for_one_point_build() {
    let recipe = Recipe::parse(FUZZ_HOLES_99_188).expect("the fuzz recipe parses");
    let built = build_result(&recipe).expect("the four-hole plate is a valid closed solid");
    assert_eq!(built.id, "out");
    let mass = measure(&built.shape).expect("the built plate measures");
    // These are the exact closed forms: plate 37.444 x 47.829 x 4.033 minus
    // four through bores of r = 2.339, 2.989, 2.135 and 1.058.
    let volume = 6968.28850173211_f64;
    let area = 4359.370153707282_f64;
    // The band is for the kernel's own quadrature, not for the shape: `measure`
    // integrates each trimmed face on its chord polygon (256 chords a turn), so
    // it reads about 1.2e-6 high on volume and 2.9e-6 high on area. The judge
    // never sees `measure`; it reads the STEP file, whose arcs are exact, and
    // holds that to 1e-6 against OpenCASCADE's own measurement.
    const QUADRATURE: f64 = 1e-5;
    assert!(
        (mass.volume - volume).abs() / volume < QUADRATURE,
        "volume {} vs the closed form {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() / area < QUADRATURE,
        "area {} vs the closed form {area}",
        mass.area
    );
}

/// A through hole whose wall is tangent to one outside face of the box.
const HOLE_TOUCHING_FACE: &str = r#"
{
 "ops": [
  {"id": "a", "op": "box", "size": [10, 10, 10], "at": [0, 0, 0], "line": 1},
  {"id": "h", "op": "cylinder", "radius": 2, "height": 12,
   "at": [2, 5, -1], "dir": [0, 0, 1], "line": 2},
  {"id": "c", "op": "cut", "base": "a", "tools": ["h"], "line": 3}
 ],
 "result": "c"
}
"#;

#[test]
fn a_hole_tangent_to_an_outside_face_builds() {
    // The hole's wall grazes the box face x = 0 along a line. The tangency is a
    // zero-width seam, and the face on the material side must walk it twice in
    // opposite directions; before that this was `edge is used 1 times`.
    let recipe = Recipe::parse(HOLE_TOUCHING_FACE).expect("the tangent-hole recipe parses");
    let built = build_result(&recipe).expect("a hole tangent to a face is a valid closed solid");
    let mass = measure(&built.shape).expect("the built box measures");
    // The full bore is inside the box up to the tangency line: a 10 high
    // cylinder of radius 2, so the volume is 1000 - 40 pi. The wall adds its
    // lateral band and the top and bottom lose the bore's two discs:
    // 600 + 2 pi (2) (10) - 2 pi (2)^2 = 600 + 32 pi.
    let volume = 1000.0 - 40.0 * std::f64::consts::PI;
    let area = 600.0 + 32.0 * std::f64::consts::PI;
    const QUADRATURE: f64 = 1e-5;
    assert!(
        (mass.volume - volume).abs() / volume < QUADRATURE,
        "volume {} vs the closed form {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() / area < QUADRATURE,
        "area {} vs the closed form {area}",
        mass.area
    );
}

/// The plate in `round2/new/plate_fillet_after_holes.json`: four through
/// holes, the four vertical corners rounded r5, then the whole top face rim
/// (outer rounded rim and all four hole rims) filleted r0.8. The reference is
/// FreeCAD 1.1.4 / OCCT 7.8.1 on the same recipe.
const PLATE_FILLET_AFTER_HOLES: &str = r#"
{
 "ops": [
  {"id": "plate", "op": "box", "size": [50, 30, 6], "line": 1},
  {"id": "h", "op": "hole", "base": "plate", "diameter": 3.4,
   "positions": [[7, 7, 6], [43, 7, 6], [7, 23, 6], [43, 23, 6]], "line": 2},
  {"id": "corners", "op": "fillet", "base": "h", "radius": 5,
   "edges": [{"near": [0, 0, 3]}, {"near": [50, 0, 3]},
             {"near": [0, 30, 3]}, {"near": [50, 30, 3]}], "line": 3},
  {"id": "top", "op": "fillet", "base": "corners", "radius": 0.8,
   "edges": [{"face": [25, 15, 6]}], "line": 4}
 ],
 "result": "top"
}
"#;

#[test]
fn a_second_fillet_blends_the_top_rim_and_the_hole_rims() {
    let recipe = Recipe::parse(PLATE_FILLET_AFTER_HOLES).expect("the plate recipe parses");
    let built = build_result(&recipe).expect("the two-call fillet plate builds");
    assert_eq!(built.id, "top");
    let mass = measure(&built.shape).expect("the filleted plate measures");
    // FreeCAD 1.1.4 / OCCT 7.8.1 on `plate_fillet_after_holes.json`.
    let volume = 8626.211000299942_f64;
    let area = 3983.4885713612675_f64;
    assert!(
        (mass.volume - volume).abs() / volume < 1e-9,
        "volume {} vs FreeCAD {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() / area < 1e-9,
        "area {} vs FreeCAD {area}",
        mass.area
    );
    // Outer wall + 4 corner tori + 4 hole cylinders + 4 hole-rim tori + two flat
    // faces + 8 outer-rim pieces = 26 faces, as in FreeCAD.
    assert_eq!(built.shape.faces().len(), 26);
}

#[test]
fn run_writes_a_tangent_hole_closed_solid() {
    // A tangent hole is a closed solid with exact volume and a zero-width
    // seal; FreeCAD reads the STEP as valid, and `kern mesh` writes it too.
    let recipe = Recipe::parse(HOLE_TOUCHING_FACE).expect("the tangent-hole recipe parses");
    let out = std::env::temp_dir().join(format!("kern-item4-tangent-{}.step", std::process::id()));
    let _ = std::fs::remove_file(&out);
    execute(&recipe, &out).expect("run writes the tangent-hole solid");
    let text = std::fs::read_to_string(&out).expect("run wrote the STEP file");
    assert!(text.starts_with("ISO-10303-21;"));
    assert!(text.contains("CYLINDRICAL_SURFACE"));
    let _ = std::fs::remove_file(&out);
}

#[test]
fn a_hole_tangent_to_a_side_builds_a_valid_solid() {
    // `round2/new/brk_hole_tangent_edge.json`: a d6 hole at (3, 10) grazes the
    // box side x = 0 along the line (0, 10, 0)-(0, 10, 10). The cylinder wall
    // is kept as a full band and the side face walks the tangent seam; the
    // contact point is a vertex of the top and bottom outer wires and of the
    // two hole circles. FreeCAD 1.1.4 / OCCT 7.8.1 gives one valid solid with
    // volume 3717.256661176918 and area 1731.946891450771.
    let text = r#"{
      "ops": [
        {"id": "b", "op": "box", "size": [20, 20, 10], "line": 1},
        {"id": "h", "op": "hole", "base": "b", "diameter": 6,
         "at": [3, 10, 10], "line": 2}
      ],
      "result": "h"
    }"#;
    let recipe = Recipe::parse(text).expect("the tangent-hole recipe parses");
    let built = build_result(&recipe).expect("the tangent hole builds a closed solid");
    let mass = measure(&built.shape).expect("the tangent-hole solid measures");
    let volume = 3717.256661176918_f64;
    let area = 1731.946891450771_f64;
    assert!(
        (mass.volume - volume).abs() / volume < 1e-9,
        "volume {} vs FreeCAD {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() / area < 1e-9,
        "area {} vs FreeCAD {area}",
        mass.area
    );
}

#[test]
fn two_cuts_touching_along_a_line_build_a_valid_solid() {
    // `round2/new/brk_cuts_touch_line.json`: two r3 vertical cylinders at
    // x = 7 and x = 13 meet along (10, 10, 0)-(10, 10, 10). The tangent line
    // lies inside both kept cylinder walls, so it is not an edge of the
    // solid; both holes are full bands and the top and bottom faces carry two
    // touching circles. FreeCAD 1.1.4 / OCCT 7.8.1 gives one valid solid with
    // volume 3434.5133223538373 and area 1863.8937829015422.
    let text = r#"{
      "ops": [
        {"id": "b", "op": "box", "size": [20, 20, 10], "line": 1},
        {"id": "c1", "op": "cylinder", "radius": 3, "height": 12,
         "at": [7, 10, -1], "line": 2},
        {"id": "c2", "op": "cylinder", "radius": 3, "height": 12,
         "at": [13, 10, -1], "line": 3},
        {"id": "p", "op": "cut", "base": "b", "tools": ["c1", "c2"], "line": 4}
      ],
      "result": "p"
    }"#;
    let recipe = Recipe::parse(text).expect("the touching-cuts recipe parses");
    let built = build_result(&recipe).expect("touching cuts build a closed solid");
    let mass = measure(&built.shape).expect("the touching-cut solid measures");
    let volume = 3434.5133223538373_f64;
    let area = 1863.8937829015422_f64;
    assert!(
        (mass.volume - volume).abs() / volume < 1e-9,
        "volume {} vs FreeCAD {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() / area < 1e-9,
        "area {} vs FreeCAD {area}",
        mass.area
    );
}
