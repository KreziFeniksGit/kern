//! Regression tests for worker 6's round-8 audit extras.
//!
//! * `new_brk_fillet_hole_beside`: a through hole beside a box edge is cut
//!   first, then a fillet on that edge. The hole trims the fillet strip
//!   exactly instead of the blend being refused.
//! * `r_magnet_hub`: the cylinder rim must select as one edge at the seam
//!   vertex `[9, 0, 12]` as well as at the other three quarter points, while a
//!   selector on the seam line away from a real edge is still refused.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::excessive_precision
)]

use kern_script::{Recipe, build_result};
use kern_topo::{measure, validate};

fn build(source: &str) -> kern_script::BuiltShape {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    build_result(&recipe).expect("the part is a valid closed solid")
}

const FILLET_HOLE_BESIDE: &str = r#"{
 "ops": [
  {"id": "b", "op": "box", "size": [20, 20, 10]},
  {"id": "h", "op": "hole", "base": "b", "diameter": 4, "at": [17.5, 10, 10]},
  {"id": "f", "op": "fillet", "base": "h", "radius": 2,
   "edges": [{"near": [20, 5, 10]}]}
 ],
 "result": "f"
}"#;

#[test]
fn fillet_beside_a_through_hole_trims_the_strip() {
    let built = build(FILLET_HOLE_BESIDE);
    validate(&built.shape).expect("the trimmed fillet is a valid closed solid");
    assert_eq!(built.shape.solid_count(), 1, "one solid");
    let mass = measure(&built.shape).expect("the part measures");
    // Filleted box `4000 - 20 r^2 (1 - pi/4)` minus the hole material clipped
    // by the rounding cylinder: integral over the r=2 hole disk at (17.5, 10)
    // of the top height, 10 for x <= 18 and `8 + sqrt(4 - (x - 18)^2)` above.
    // The exact value is 3857.807533539984 (FreeCAD fillet-first is 3857.807523,
    // hole-first is 3858.855137, off by 2.7e-4; worker6 findings).
    let volume = 3857.807533539984;
    let volume_error = (mass.volume - volume).abs() / volume;
    assert!(
        volume_error <= 1e-8,
        "volume {} should be {volume} (relative error {volume_error:e})",
        mass.volume
    );
    let area = 1679.5321673597357;
    let area_error = (mass.area - area).abs() / area;
    assert!(
        area_error <= 1e-7,
        "area {} should be {area} (relative error {area_error:e})",
        mass.area
    );
}

#[test]
fn fillet_beside_a_through_hole_is_the_same_on_every_edge() {
    let reference = build(FILLET_HOLE_BESIDE);
    let want = measure(&reference.shape).expect("the reference measures");
    let variants = [
        // Left edge x = 0, hole mirrored to x = 2.5.
        ("[20, 20, 10]", "[2.5, 10, 10]", "[0, 5, 10]"),
        // Front edge y = 0 (edge runs along x), hole at y = 2.5.
        ("[20, 20, 10]", "[10, 2.5, 10]", "[10, 0, 10]"),
        // Back edge y = 20.
        ("[20, 20, 10]", "[10, 17.5, 10]", "[10, 20, 10]"),
    ];
    for (size, hole, near) in variants {
        let source = FILLET_HOLE_BESIDE
            .replace("[20, 20, 10]", size)
            .replace("[17.5, 10, 10]", hole)
            .replace("[20, 5, 10]", near);
        let built = build(&source);
        validate(&built.shape).expect("the trimmed fillet is valid");
        let mass = measure(&built.shape).expect("the variant measures");
        assert!(
            (mass.volume - want.volume).abs() <= 1e-8 * want.volume,
            "volume {} vs {} for {source}",
            mass.volume,
            want.volume
        );
        assert!(
            (mass.area - want.area).abs() <= 1e-6 * want.area,
            "area {} vs {} for {source}",
            mass.area,
            want.area
        );
    }
}

const MAGNET_HUB: &str = r#"{
 "ops": [
  {"id": "c", "op": "cylinder", "radius": 9, "height": 12,
   "at": [0, 0, 0], "dir": [0, 0, 1]},
  {"id": "f", "op": "fillet", "base": "c", "radius": 2,
   "edges": [{"near": [9, 0, 12]}]},
  {"id": "h", "op": "cylinder", "radius": 2.2, "height": 14,
   "at": [0, 0, -1], "dir": [0, 0, 1]},
  {"id": "hex", "op": "prism",
   "polygon": [[3.75, 2.1650635094610964, -1],
               [2.6514380968122674e-16, 4.330127018922193, -1],
               [-3.75, 2.1650635094610964, -1],
               [-3.749999999999999, -2.165063509461097, -1],
               [-7.9543142904368e-16, -4.330127018922193, -1],
               [3.7499999999999987, -2.1650635094610986, -1]],
   "vector": [0, 0, 4.2]},
  {"id": "p", "op": "cut", "base": "f", "tools": ["h", "hex"]}
 ],
 "result": "p"
}"#;

#[test]
fn cylinder_rim_selects_at_all_four_seam_positions() {
    // The cylinder's parameter seam starts at +X, so [9, 0, 12] is where the
    // seam line meets the top rim circle. The real rim edge now wins over the
    // seam, and every quarter point gives the same result.
    let points = ["[9, 0, 12]", "[0, 9, 12]", "[-9, 0, 12]", "[0, -9, 12]"];
    let volume = 2717.804464911033;
    let area = 1311.5712148803586;
    for near in points {
        let source = MAGNET_HUB.replace("[9, 0, 12]", near);
        let built = build(&source);
        validate(&built.shape).expect("the magnet hub is a valid closed solid");
        assert_eq!(built.shape.solid_count(), 1, "one solid at {near}");
        let mass = measure(&built.shape).expect("the magnet hub measures");
        assert!(
            (mass.volume - volume).abs() <= 1e-9 * volume,
            "volume {} should be {volume} at {near}",
            mass.volume
        );
        assert!(
            (mass.area - area).abs() <= 1e-9 * area,
            "area {} should be {area} at {near}",
            mass.area
        );
    }
}

#[test]
fn a_selector_on_the_cylinder_seam_alone_is_still_refused() {
    // Halfway up the seam line there is no real edge: the seam stays selected
    // as a seam and the blend is refused, not silently turned into a no-op.
    let source = r#"{
 "ops": [
  {"id": "c", "op": "cylinder", "radius": 9, "height": 12,
   "at": [0, 0, 0], "dir": [0, 0, 1]},
  {"id": "f", "op": "fillet", "base": "c", "radius": 2,
   "edges": [{"near": [9, 0, 6]}]}
 ],
 "result": "f"
}"#;
    let recipe = Recipe::parse(source).expect("the recipe parses");
    let error = build_result(&recipe).expect_err("a seam-only selector is refused");
    let message = format!("{error:?}");
    assert!(
        message.contains("seam"),
        "the refusal should name the seam: {message}"
    );
}
