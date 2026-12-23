//! Regression: a hole loop inside two coplanar outer wires belongs to one face.
//!
//! A cut can leave two coplanar faces on one surface, one inside the other: a
//! plate with a ring groove around an island, or a hub whose stepped web leaves
//! a ring and a boss at the same height. A bore through both is enclosed by both
//! outer wires. `emit_faces` used to add the bore loop to every enclosing outer
//! wire (it recorded the holes it had used but never read the record), so the
//! island's face was trimmed by the bore twice while the ring's face was
//! trimmed by it although the island already covered that area. Every wire on
//! its own was closed, the shared edge then had three uses, and the old edge
//! check mistook that for the two uses of a manifold edge, so the shell passed
//! and the writer emitted a STEP file whose top faces overlapped: a silently
//! wrong solid.
//!
//! The bore now belongs to the smallest enclosing outer wire only. The two
//! recipes are the bench2 repros; the volumes and areas are closed forms.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_script::{Recipe, build_result};
use kern_topo::measure;

/// An 80 x 80 x 10 plate with an r12 through bore and a ring groove r25..31,
/// 3 deep, around the bore. The groove's opening leaves the island inside it
/// and the frame around it coplanar at z = 10.
const BORE_AND_RING_GROOVE: &str = r#"
{
 "ops": [
  {"id": "a", "op": "box", "size": [80, 80, 10], "at": [-40, -40, 0], "line": 1},
  {"id": "b", "op": "cylinder", "radius": 12, "height": 14, "at": [0, 0, -2], "dir": [0, 0, 1], "line": 2},
  {"id": "o", "op": "cylinder", "radius": 31, "height": 10, "at": [0, 0, 7], "dir": [0, 0, 1], "line": 3},
  {"id": "i", "op": "cylinder", "radius": 25, "height": 10, "at": [0, 0, 7], "dir": [0, 0, 1], "line": 4},
  {"id": "g", "op": "cut", "base": "o", "tools": ["i"], "line": 5},
  {"id": "p", "op": "cut", "base": "a", "tools": ["b", "g"], "line": 6}
 ],
 "result": "p"
}
"#;

/// A hub: r8..50 up to z19, an r8..16 boss and an r40..50 rim up to z25, and an
/// r8 through hole at x = 28. The groove floor at z19 holds the boss and the
/// rim as two coplanar annuli, so the drill is enclosed by both.
const HUB_WITH_WEB_HOLE: &str = r#"
{
 "ops": [
  {"id": "w", "op": "revolve", "polygon": [[8, 0, 0], [50, 0, 0], [50, 0, 25], [40, 0, 25], [40, 0, 19], [16, 0, 19], [16, 0, 25], [8, 0, 25]], "at": [0, 0, 0], "dir": [0, 0, 1], "angle_deg": 360, "line": 1},
  {"id": "h", "op": "cylinder", "radius": 8, "height": 30, "at": [28, 0, -2], "dir": [0, 0, 1], "line": 2},
  {"id": "p", "op": "cut", "base": "w", "tools": ["h"], "line": 3}
 ],
 "result": "p"
}
"#;

/// The kernel measures trimmed faces on their chord regions, so the numbers read
/// a little high; the band is for that, not for the shape.
const QUADRATURE: f64 = 1e-6;

fn assert_measure(recipe: &str, volume: f64, area: f64) {
    let recipe = Recipe::parse(recipe).expect("the recipe parses");
    let built = build_result(&recipe).expect("the part is a valid closed solid");
    assert_eq!(built.id, "p");
    let mass = measure(&built.shape).expect("the built part measures");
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

#[test]
fn bore_is_a_hole_of_the_island_only() {
    // The plate is 80 x 80 x 10; the bore removes pi * 12^2 * 10 and the
    // r25..31 groove removes pi * (31^2 - 25^2) * 3.
    let volume = 64000.0 - 2448.0 * PI;
    // The box's 16000, the bore's 2 pi r h less the two circles it opens, and
    // the groove's two walls and floor less the ring it removes from the top.
    let area = 16000.0 + 288.0 * PI;
    assert_measure(BORE_AND_RING_GROOVE, volume, area);
}

#[test]
fn hub_web_hole_is_a_hole_of_one_annulus_only() {
    // The revolved section by the shell theorem: 2 pi (1218 * 19 + 96 * 6 +
    // 450 * 6) for the body, less the r8 drill through the 19-thick body.
    let volume = 51620.0 * PI;
    // The revolved boundary: 2 pi (42 * 29 + 25 * 50 + 10 * 45 + 6 * 40
    // + 24 * 28 + 6 * 16 + 8 * 12 + 25 * 8), plus the drill's r8 wall less
    // the circles it opens at the groove floor and the bottom.
    let area = 8620.0 * PI;
    assert_measure(HUB_WITH_WEB_HOLE, volume, area);
}
