//! Regression: near-tangent cuts, touching cut chains and corner-arc tangencies.
//!
//! A circle or slot that passes a box side or another hole with a clearance
//! from 1e-4 down to 1e-9 mm, a chain of tangent cylinders and slots cut one
//! after the other, and a hole or slot tangent from inside to a rounded prism
//! corner all leave faces whose boundary curves touch or nearly touch. The
//! kernel used to refuse many of them with a tangent contact or an open
//! boundary, or returned a wrong shape. Every case below is a single valid
//! solid built from the same recipe in FreeCAD 1.1.4 / OCCT 7.8.1
//! (`evidence/round4/tangent_fuzz/`), and the expected volume and area are
//! its numbers, unless marked analytic.
//!
//! The slot-near-side case `tf_c_108` is pinned to the exact closed-form
//! box-minus-slot values instead: FreeCAD's volume agrees with the analytic
//! volume to 1e-12, but its reported area is 2.7% low, while the kernel's area
//! equals the analytic area to 1e-15 (the same happens for the other slot
//! gaps below 1e-6 in that suite).
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::{measure, validate};

struct Case {
    name: &'static str,
    recipe: &'static str,
    volume: f64,
    area: f64,
}

const CASES: &[Case] = &[
    Case {
        name: "mixed chain of touching cylinders and slots",
        recipe: r#"{"ops":[
{"id":"b","op":"box","size":[87.495,36.815,12.046],"at":[0,0,0],"line":1},
{"id":"c1","op":"cylinder","radius":2.628,"height":14.046,"at":[8.628,18.4075,-1],"dir":[0,0,1],"line":2},
{"id":"u1","op":"cut","base":"b","tools":["c1"],"line":3},
{"id":"s2","op":"slot","base":"u1","from":[13.31,18.4075,12.046],"to":[21.243,18.4075,12.046],"width":4.108,"line":4},
{"id":"c3","op":"cylinder","radius":2.628,"height":14.046,"at":[25.925,18.4075,-1],"dir":[0,0,1],"line":5},
{"id":"u3","op":"cut","base":"s2","tools":["c3"],"line":6},
{"id":"s4","op":"slot","base":"u3","from":[30.607,18.4075,12.046],"to":[39.003,18.4075,12.046],"width":4.108,"line":7},
{"id":"c5","op":"cylinder","radius":2.628,"height":14.046,"at":[43.685,18.4075,-1],"dir":[0,0,1],"line":8},
{"id":"u5","op":"cut","base":"s4","tools":["c5"],"line":9}
],"result":"u5"}"#,
        volume: 36890.266993385354,
        area: 10420.815345051276,
    },
    Case {
        name: "chain of three slots with touching end caps",
        recipe: r#"{"ops":[
{"id":"b","op":"box","size":[35.865044,35.865044,8.643],"at":[0,0,0],"line":1},
{"id":"s1","op":"slot","base":"b","from":[6.115,6.115,8.643],"to":[12.942115972,12.942115972,8.643],"width":2.23,"line":2},
{"id":"s2","op":"slot","base":"s1","from":[14.518964094,14.518964094,8.643],"to":[21.346080067,21.346080067,8.643],"width":2.23,"line":3},
{"id":"s3","op":"slot","base":"s2","from":[22.922928189,22.922928189,8.643],"to":[29.750044161,29.750044161,8.643],"width":2.23,"line":4}
],"result":"s3"}"#,
        volume: 10457.963548656413,
        area: 4342.252047940373,
    },
    Case {
        name: "hole containing a rounded corner arc",
        recipe: r#"{"ops":[
{"id":"p","op":"prism","polygon":[[12.281,0,0],[40.699,0,0],{"arc_through":[49.38297837975199,3.5970216202480096,0]},[52.98,12.281,0],[52.98,29.631,0],{"arc_through":[49.38297837975199,38.31497837975199,0]},[40.699,41.912,0],[12.281,41.912,0],{"arc_through":[3.5970216202480096,38.31497837975199,0]},[0,29.631,0],[0,12.281,0],{"arc_through":[3.5970216202480096,3.5970216202480096,0]}],"vector":[0,0,11.153],"line":1},
{"id":"c","op":"cylinder","radius":13.51,"height":13.153,"at":[13.020167466,13.262871915,-1],"dir":[0,0,1],"line":2},
{"id":"out","op":"cut","base":"p","tools":["c"],"line":3}
],"result":"out"}"#,
        volume: 16977.82751139473,
        area: 5263.28570232217,
    },
    Case {
        name: "slot cap internally tangent to a rounded corner arc",
        recipe: r#"{"ops":[
{"id":"p","op":"prism","polygon":[[8.866,0,0],[48.382,0,0],{"arc_through":[54.65120872199993,2.5967912780000693,0]},[57.248,8.866,0],[57.248,48.897,0],{"arc_through":[54.65120872199993,55.16620872199993,0]},[48.382,57.763,0],[8.866,57.763,0],{"arc_through":[2.5967912780000693,55.16620872199993,0]},[0,48.897,0],[0,8.866,0],{"arc_through":[2.5967912780000693,2.5967912780000693,0]}],"vector":[0,0,5.18],"line":1},
{"id":"s","op":"slot","base":"p","from":[52.646535864,54.255062884,5.18],"to":[47.504524864,49.113051884,5.18],"width":4.036,"line":2}
],"result":"s"}"#,
        volume: 16561.482094286333,
        area: 7648.078910964879,
    },
    Case {
        name: "hole internally tangent to a rounded corner arc",
        recipe: r#"{"ops":[
{"id":"p","op":"prism","polygon":[[7.032,0,0],[38.69199999999999,0,0],{"arc_through":[43.6643748853038,2.0596251146961975,0]},[45.724,7.032,0],[45.724,44.554,0],{"arc_through":[43.6643748853038,49.5263748853038,0]},[38.69199999999999,51.586,0],[7.032,51.586,0],{"arc_through":[2.0596251146961975,49.5263748853038,0]},[0,44.554,0],[0,7.032,0],{"arc_through":[2.0596251146961975,2.0596251146961975,0]}],"vector":[0,0,10.773],"line":1},
{"id":"c","op":"cylinder","radius":3.269,"height":12.773,"at":[5.88963536,48.139410999,-1],"dir":[0,0,1],"line":2},
{"id":"out","op":"cut","base":"p","tools":["c"],"line":3}
],"result":"out"}"#,
        volume: 24591.51272143178,
        area: 6753.254571120799,
    },
    Case {
        name: "hole internally tangent to two adjacent rounded corner arcs",
        recipe: r#"{"ops":[
{"id":"p","op":"prism","polygon":[[6.909,0,0],[33.408,0,0],{"arc_through":[38.29340075121786,2.023599248782143,0]},[40.317,6.909,0],[40.317,11.683,0],{"arc_through":[38.29340075121786,16.568400751217855,0]},[33.408,18.592,0],[6.909,18.592,0],{"arc_through":[2.023599248782143,16.568400751217855,0]},[0,11.683,0],[0,6.909,0],{"arc_through":[2.023599248782143,2.023599248782143,0]}],"vector":[0,0,12.595],"line":1},
{"id":"c","op":"cylinder","radius":2.938,"height":14.595,"at":[3.735637896,9.296,-1],"dir":[0,0,1],"line":2},
{"id":"out","op":"cut","base":"p","tools":["c"],"line":3}
],"result":"out"}"#,
        volume: 8583.246504745804,
        area: 2929.9870790741643,
    },
    Case {
        name: "hole with a 1e-9 gap to the left side",
        recipe: r#"{"ops":[
{"id":"b","op":"box","size":[38.656,42.01,12.152],"at":[0,0,0],"line":1},
{"id":"c","op":"cylinder","radius":3.365,"height":14.152,"at":[3.365000001,32.079,-1],"dir":[0,0,1],"line":2},
{"id":"out","op":"cut","base":"b","tools":["c"],"line":3}
],"result":"out"}"#,
        volume: 19301.818765428477,
        area: 5394.166409374938,
    },
    Case {
        name: "horizontal hole with a 1e-9 gap to the top face",
        recipe: r#"{"ops":[
{"id":"b","op":"box","size":[61.055,50.694,7.635],"at":[0,0,0],"line":1},
{"id":"c","op":"cylinder","radius":1.732,"height":52.694,"at":[8.644,-1,5.902999999],"dir":[0,1,0],"line":2},
{"id":"out","op":"cut","base":"b","tools":["c"],"line":3}
],"result":"out"}"#,
        volume: 23153.5061037488,
        area: 8429.479406525541,
    },
    Case {
        name: "pair of vertical holes with a 1e-9 gap",
        recipe: r#"{"ops":[
{"id":"b","op":"box","size":[67.295,34.286,10.725],"at":[0,0,0],"line":1},
{"id":"c1","op":"cylinder","radius":2.249,"height":12.725,"at":[29.77,17.143,-1],"dir":[0,0,1],"line":2},
{"id":"c2","op":"cylinder","radius":1.506,"height":12.725,"at":[33.525000001,17.143,-1],"dir":[0,0,1],"line":3},
{"id":"out","op":"cut","base":"b","tools":["c1","c2"],"line":4}
],"result":"out"}"#,
        volume: 24498.698645644865,
        area: 7000.473136846971,
    },
    Case {
        name: "diagonal pair of holes with a 1e-9 gap",
        recipe: r#"{"ops":[
{"id":"b","op":"box","size":[37.413,51.116,8.868],"at":[0,0,0],"line":1},
{"id":"c1","op":"cylinder","radius":2.279,"height":10.868,"at":[16.561452736,24.090494211,-1],"dir":[0,0,1],"line":2},
{"id":"c2","op":"cylinder","radius":2.919,"height":10.868,"at":[20.851547264,27.025505789,-1],"dir":[0,0,1],"line":3},
{"id":"out","op":"cut","base":"b","tools":["c1","c2"],"line":4}
],"result":"out"}"#,
        volume: 16577.11063552325,
        area: 5598.414886263394,
    },
    Case {
        name: "slot with a 1e-9 gap to the bottom side (analytic)",
        recipe: r#"{"ops":[
{"id":"b","op":"box","size":[42.161,55.002,12.889],"at":[0,0,0],"line":1},
{"id":"s","op":"slot","base":"b","from":[22.393,2.232000001,12.889],"to":[29.981,2.232000001,12.889],"width":4.464,"line":2}
],"result":"s"}"#,
        volume: 29250.498033418062,
        area: 7419.858767787145,
    },
    Case {
        name: "chain of four slots with touching end caps",
        recipe: r#"{"ops":[
{"id":"b","op":"box","size":[43.393408,43.393408,6.802],"at":[0,0,0],"line":1},
{"id":"s1","op":"slot","base":"b","from":[7.498,7.498,6.802],"to":[11.947822974,11.947822974,6.802],"width":4.996,"line":2},
{"id":"s2","op":"slot","base":"s1","from":[15.480528453,15.480528453,6.802],"to":[19.930351427,19.930351427,6.802],"width":4.996,"line":3},
{"id":"s3","op":"slot","base":"s2","from":[23.463056906,23.463056906,6.802],"to":[27.91287988,27.91287988,6.802],"width":4.996,"line":4},
{"id":"s4","op":"slot","base":"s3","from":[31.445585358,31.445585358,6.802],"to":[35.895408332,35.895408332,6.802],"width":4.996,"line":5}
],"result":"s4"}"#,
        volume: 11419.295160783828,
        area: 5307.7567775573025,
    },
];

#[test]
fn near_tangent_cuts_match_freecad_or_analytic() {
    for case in CASES {
        let recipe = Recipe::parse(case.recipe).expect("the tangent recipe parses");
        let built =
            build_result(&recipe).unwrap_or_else(|error| panic!("{}: {error:?}", case.name));
        validate(&built.shape).unwrap_or_else(|error| panic!("{}: {error:?}", case.name));
        let mass = measure(&built.shape).unwrap_or_else(|error| panic!("{}: {error:?}", case.name));
        assert!(
            (mass.volume - case.volume).abs() / case.volume < 5e-7,
            "{}: volume {} vs expected {}",
            case.name,
            mass.volume,
            case.volume
        );
        assert!(
            (mass.area - case.area).abs() / case.area < 5e-7,
            "{}: area {} vs expected {}",
            case.name,
            mass.area,
            case.area
        );
    }
}
