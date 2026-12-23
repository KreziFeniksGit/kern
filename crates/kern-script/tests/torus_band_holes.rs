//! Regression: torus bands and winding ribbons with holes through them.
//!
//! A fillet rounds the top rim of a cylinder into a torus band; drilling a
//! hole through that band used to be refused as a torus region this build
//! could not trim. The same happens when a half-ring (a torus cut by a plane)
//! is drilled, or when a hole sits on the chart seam and splits the bottom
//! latitude circle. The band between two latitude circles, or between the
//! winding loop and the remaining latitude, is now closed into a one-turn
//! chart strip, and a hole that crosses the seam is cut at a clean meridian
//! away from the notch.
//!
//! Expected volumes and areas come from FreeCAD 1.1.4 / OCCT 7.8.1 built from
//! the same recipes, each one a valid solid (`evidence/round4/torus_holes/`).
//! Pins use 5e-7 relative for volume and area, the same tolerance as
//! `torus_cut_faces.rs`.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::{measure, validate};

struct Case {
    name: &'static str,
    recipe: &'static str,
    freecad_volume: f64,
    freecad_area: f64,
}

const CASES: &[Case] = &[
    Case {
        name: "fillet band with a radial hole",
        recipe: r#"
{"ops":[
 {"id":"b","op":"cylinder","radius":5,"height":10,"at":[0,0,0],"dir":[0,0,1],"line":1},
 {"id":"f","op":"fillet","base":"b","radius":1,"edges":[{"near":[0,5,10]}],"line":2},
 {"id":"c","op":"cylinder","radius":0.4,"height":6,"at":[2,0,9.5],"dir":[1,0,0],"line":3},
 {"id":"u","op":"cut","base":"f","tools":["c"],"line":4}
],"result":"u"}
"#,
        freecad_volume: 777.5357721664453,
        freecad_area: 464.1939321047981,
    },
    Case {
        name: "pulley fillet groove with a vertical hole",
        recipe: r#"
{"ops":[
 {"id":"b","op":"cylinder","radius":10,"height":6,"at":[0,0,0],"dir":[0,0,1],"line":1},
 {"id":"f","op":"fillet","base":"b","radius":1.5,"edges":[{"near":[0,10,6]}],"line":2},
 {"id":"c","op":"cylinder","radius":0.3,"height":6,"at":[9.25,0,2],"dir":[0,0,1],"line":3},
 {"id":"u","op":"cut","base":"f","tools":["c"],"line":4}
],"result":"u"}
"#,
        freecad_volume: 1854.5628455604137,
        freecad_area: 970.9222682913388,
    },
    Case {
        name: "fillet band with a hole on the chart seam",
        recipe: r#"
{"ops":[
 {"id":"b","op":"cylinder","radius":5,"height":10,"at":[0,0,0],"dir":[0,0,1],"line":1},
 {"id":"f","op":"fillet","base":"b","radius":1,"edges":[{"near":[0,5,10]}],"line":2},
 {"id":"c","op":"cylinder","radius":0.4,"height":3,"at":[4.8,0,8.0],"dir":[0,0,1],"line":3},
 {"id":"u","op":"cut","base":"f","tools":["c"],"line":4}
],"result":"u"}
"#,
        freecad_volume: 778.3035238475981,
        freecad_area: 459.015205130228,
    },
    Case {
        name: "fillet band with two holes, one across the seam",
        recipe: r#"
{"ops":[
 {"id":"b","op":"cylinder","radius":5,"height":10,"at":[0,0,0],"dir":[0,0,1],"line":1},
 {"id":"f","op":"fillet","base":"b","radius":1,"edges":[{"near":[0,5,10]}],"line":2},
 {"id":"c1","op":"cylinder","radius":0.35,"height":3,"at":[4.85,0,8.5],"dir":[0,0,1],"line":3},
 {"id":"c2","op":"cylinder","radius":0.35,"height":3,"at":[-2.425,4.2,8.5],"dir":[0,0,1],"line":4},
 {"id":"u","op":"cut","base":"f","tools":["c1","c2"],"line":5}
],"result":"u"}
"#,
        freecad_volume: 778.3263182270109,
        freecad_area: 459.20530156171907,
    },
    Case {
        name: "half ring torus with a vertical hole",
        recipe: r#"
{"ops":[
 {"id":"t","op":"torus","radius1":8,"radius2":2,"at":[0,0,0],"dir":[0,0,1],"line":1},
 {"id":"h","op":"box","size":[30,20,20],"at":[-15,-20,-10],"line":2},
 {"id":"half","op":"cut","base":"t","tools":["h"],"line":3},
 {"id":"c","op":"cylinder","radius":0.8,"height":10,"at":[6.92820323,4,-5],"dir":[0,0,1],"line":4},
 {"id":"u","op":"cut","base":"half","tools":["c"],"line":5}
],"result":"u"}
"#,
        freecad_volume: 307.9490417016231,
        freecad_area: 356.12976463695543,
    },
    Case {
        name: "full ring torus with an interior radial pocket cut",
        recipe: r#"
{"ops":[
 {"id":"t","op":"torus","radius1":8,"radius2":2,"at":[0,0,0],"dir":[0,0,1],"line":1},
 {"id":"c","op":"cylinder","radius":0.8,"height":15,"at":[-7.5,0,0],"dir":[1,0,0],"line":2},
 {"id":"u","op":"cut","base":"t","tools":["c"],"line":3}
],"result":"u"}
"#,
        freecad_volume: 625.7338026378517,
        freecad_area: 646.0765096340061,
    },
];

#[test]
fn torus_bands_with_holes_match_freecad() {
    for case in CASES {
        let recipe = Recipe::parse(case.recipe).expect("the torus hole recipe parses");
        let built =
            build_result(&recipe).unwrap_or_else(|error| panic!("{}: {error:?}", case.name));
        validate(&built.shape).unwrap_or_else(|error| panic!("{}: {error:?}", case.name));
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
