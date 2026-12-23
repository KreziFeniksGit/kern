//! Regression: blending the closed tangent inner rim of a through-slot.
//!
//! A stadium slot through a flat plate leaves a planar top face with an
//! inner loop of two straight edges and two tangent half-circle arcs.  A
//! near point on that loop selects the whole chain, so the fillet/chamfer is
//! a constant strip: a cylinder and torus (fillet) or a plane and cone
//! (chamfer) around the full loop.  This used to be refused because the arcs
//! are only partial circles, but an inner loop is exactly two trimmed planar
//! faces and a wall face, so it is built from the rim pieces directly.
//!
//! Closed forms for a stadium slot of end radius R, end-centre distance L
//! (straight edge length L), plate thickness h and blend size r:
//!   fillet removed  A * (2L + 2 pi (R + x)),  A = r^2 (1 - pi/4),
//!                   x = r (5/6 - pi/4) / (1 - pi/4)
//!   chamfer removed (r^2/2) * (2L + 2 pi (R + r/3)).
//! The FreeCAD 1.1.4 / OCCT 7.8.1 references for the e06 slotted plate are in
//! `evidence/fillet-real-parts/refs.json` and match these closed forms.
//!
//! The second test is the safe refusal when a fillet radius is larger than
//! the strip of top face between the slot and the outer side: the blend
//! cannot run into the outer wall, so it is refused by name instead of
//! building a face that leaves the plate.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_script::{Recipe, build_result};
use kern_topo::measure;

const SLOT_PLATE: &str = r#"{
 "ops": [
  {"id": "plate", "op": "box", "size": [60, 30, 4], "at": [0, 0, 0], "line": 1},
  {"id": "sb", "op": "box", "size": [20, 6, 8], "at": [20, 12, -2], "line": 2},
  {"id": "s1", "op": "cylinder", "radius": 3, "height": 8,
   "at": [20, 15, -2], "dir": [0, 0, 1], "line": 3},
  {"id": "s2", "op": "cylinder", "radius": 3, "height": 8,
   "at": [40, 15, -2], "dir": [0, 0, 1], "line": 4},
  {"id": "slot", "op": "fuse", "base": "sb", "tools": ["s1", "s2"], "line": 5},
  {"id": "part", "op": "cut", "base": "plate", "tools": ["slot"], "line": 6},
  {"id": "blend", "op": "OP", "base": "part",
   "edges": [{"near": [17, 15, 4]}], "line": 7, "SIZE": 0.24}
 ],
 "result": "blend"
}"#;

fn base_volume() -> f64 {
    let width = 60.0;
    let depth = 30.0;
    let height = 4.0;
    let length = 20.0;
    let radius = 3.0;
    let slot_width = 2.0 * radius;
    (width * depth - (length * slot_width + PI * radius * radius)) * height
}

fn check_blend(recipe: &str, volume: f64, area: f64) {
    let recipe = Recipe::parse(recipe).expect("the inner-rim recipe parses");
    let built = build_result(&recipe).expect("the inner-rim blend builds");
    let mass = measure(&built.shape).expect("the inner-rim blend measures");
    assert!(
        (mass.volume - volume).abs() / volume < 1e-9,
        "volume {} vs {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() / area < 1e-9,
        "area {} vs {area}",
        mass.area
    );
}

#[test]
fn a_slot_inner_rim_fillet_is_an_exact_torus_and_cylinder_loop() {
    let size = 0.24_f64;
    let radius = 3.0_f64;
    let length = 20.0_f64;
    let area = size * size * (1.0 - PI / 4.0);
    let centroid = size * (5.0 / 6.0 - PI / 4.0) / (1.0 - PI / 4.0);
    let removed = area * (2.0 * length + 2.0 * PI * (radius + centroid));
    let volume = base_volume() - removed;
    // FreeCAD 1.1.4 / OCCT 7.8.1: volume 6606.1710576492915, area
    // 4252.813150988177.
    assert!((volume - 6606.1710576492915).abs() < 1e-8);
    check_blend(
        &SLOT_PLATE
            .replace("\"OP\"", "\"fillet\"")
            .replace("\"SIZE\"", "\"radius\""),
        volume,
        4252.813150988177,
    );
}

#[test]
fn a_slot_inner_rim_chamfer_is_an_exact_cone_and_plane_loop() {
    let size = 0.24_f64;
    let radius = 3.0_f64;
    let length = 20.0_f64;
    let removed = (size * size / 2.0) * (2.0 * length + 2.0 * PI * (radius + size / 3.0));
    let volume = base_volume() - removed;
    // FreeCAD 1.1.4 / OCCT 7.8.1: volume 6605.193320801281, area
    // 4250.650925029321.
    assert!((volume - 6605.193320801281).abs() < 1e-8);
    check_blend(
        &SLOT_PLATE
            .replace("\"OP\"", "\"chamfer\"")
            .replace("\"SIZE\"", "\"distance\""),
        volume,
        4250.650925029321,
    );
}

#[test]
fn a_slot_rim_fillet_that_reaches_the_outer_wall_is_refused() {
    // `chain_32_slot_plate` of the 150-case fillet-family suite (seed
    // 20261225): the slot lies 0.456 mm from the left side, but the fillet
    // radius is 1.168 mm, so the top trim circle would leave the plate.
    let recipe = Recipe::parse(
        r#"{
         "ops": [
          {"id": "b", "op": "box", "size": [34.028575, 27.252372, 4.243936], "line": 1},
          {"id": "s", "op": "slot", "base": "b", "from": [4.44181, 14.827678, 4.243936],
           "to": [20.274515, 14.827678, 4.243936], "width": 7.971144, "line": 2},
          {"id": "f", "op": "fillet", "base": "s", "radius": 1.167836,
           "edges": [{"near": [14.54331, 10.842106, 4.243936]}], "line": 3}
         ],
         "result": "f"
        }"#,
    )
    .unwrap();
    let error = build_result(&recipe).expect_err("the fillet leaves the top face");
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
    assert!(
        error.message.contains("runs past the boundary")
            || error.message.contains("runs into another boundary"),
        "the refusal names the face boundary: {}",
        error.message
    );
}
