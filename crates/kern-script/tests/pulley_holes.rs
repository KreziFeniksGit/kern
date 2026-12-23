//! Regression: radial holes through the outer rim of a revolved V-groove pulley.
//!
//! The hole cylinder meets the pulley's outer cylinder at two unequal-radius
//! quartic ovals. Only the arcs inside the outer rim's face window bound the
//! result, so the ovals must be split where they cross the face's other
//! boundary curves; the kernel used to keep only whole ovals and then drop
//! them, leaving the rim boundary open.
//!
//! Expected volumes and areas come from FreeCAD 1.1.4 / OCCT 7.8.1 built from
//! the same recipes; each reference is one valid solid (9, 9 and 12 faces).
//! OCCT's volume integrator itself is about 1e-7 relative off the exact volume
//! on the cylinder-cylinder quartic (an exact analytic integral of the simple
//! disk-with-radial-hole case agrees with kern to 1e-11), so these pins use a
//! 5e-7 relative tolerance rather than 1e-9.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::measure;

struct Case {
    name: &'static str,
    recipe: &'static str,
    freecad_volume: f64,
    freecad_area: f64,
}

const CASES: &[Case] = &[
    Case {
        name: "vp_06 radial hole through the lower rim and first cone",
        recipe: r#"
{"ops":[
 {"id":"p","op":"revolve","angle_deg":360,"at":[0,0,0],"dir":[0,0,0.5],
  "polygon":[[1.5,0,0],[9,0,0],[9,0,0.5],[7,0,2.5],[9,0,4.5],[9,0,5],[1.5,0,5]],"line":1},
 {"id":"u","op":"hole","base":"p","diameter":1.0,"at":[0,9,0.25],"dir":[0,-0.5,0],"depth":7.0,"line":2}
],"result":"u"}
"#,
        freecad_volume: 1023.1578535333593,
        freecad_area: 891.1668281523822,
    },
    Case {
        name: "vp_07 radial hole through the upper rim and cone",
        recipe: r#"
{"ops":[
 {"id":"p","op":"revolve","angle_deg":360,"at":[0,0,0],"dir":[0,0,0.5],
  "polygon":[[1.5,0,0],[9,0,0],[9,0,0.5],[7,0,2.5],[9,0,4.5],[9,0,5],[1.5,0,5]],"line":1},
 {"id":"u","op":"hole","base":"p","diameter":1.25,"at":[0,9,4.75],"dir":[0,-0.5,0],"depth":7.0,"line":2}
],"result":"u"}
"#,
        freecad_volume: 1021.1931177316262,
        freecad_area: 891.6358522532585,
    },
    Case {
        name: "vp_09 radial hole whose floor is tangent to the bore",
        recipe: r#"
{"ops":[
 {"id":"p","op":"revolve","angle_deg":360,"at":[0,0,0],"dir":[0,0,0.5],
  "polygon":[[2,0,0],[10,0,0],[10,0,0.5],[8,0,1.5],[10,0,2.5],[10,0,3.5],
             [8,0,4.5],[10,0,5.5],[10,0,6],[2,0,6]],"line":1},
 {"id":"u","op":"hole","base":"p","diameter":1.0,"at":[0,10,0.25],"dir":[0,-0.5,0],"depth":8.0,"line":2}
],"result":"u"}
"#,
        freecad_volume: 1569.9640871480938,
        freecad_area: 1319.315811160582,
    },
];

#[test]
fn pulley_rim_radial_holes_match_freecad() {
    for case in CASES {
        let recipe = Recipe::parse(case.recipe).expect("the pulley recipe parses");
        let built =
            build_result(&recipe).unwrap_or_else(|error| panic!("{}: {error:?}", case.name));
        let mass = measure(&built.shape).unwrap_or_else(|error| panic!("{}: {error:?}", case.name));
        assert!(
            (mass.volume - case.freecad_volume).abs() / case.freecad_volume < 5e-7,
            "{}: volume {} vs FreeCAD {}",
            case.name,
            mass.volume,
            case.freecad_volume
        );
        assert!(
            (mass.area - case.freecad_area).abs() / case.freecad_area < 5e-7,
            "{}: area {} vs FreeCAD {}",
            case.name,
            mass.area,
            case.freecad_area
        );
    }
}
