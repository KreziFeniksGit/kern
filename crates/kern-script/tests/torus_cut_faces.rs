//! Regression: torus faces cut by a box, whose kept region is a band between
//! two loops that wind around the tube, a complement band, or a seam-crossing
//! oval.
//!
//! Expected volumes, areas, centres of mass and inertia tensors come from
//! FreeCAD 1.1.4 / OCCT 7.8.1 built from the same recipes (`measure()` in
//! `oracle/occt_side.py`), each one valid solid. The traced intersection
//! curves are chord-approximated within OCCT's own 1e-7 relative range, so the
//! pins use 5e-7 relative for volume and area.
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
    freecad_center: [f64; 3],
    freecad_inertia: [f64; 6],
}

const CASES: &[Case] = &[
    Case {
        name: "torus_02 complement band on a box top",
        recipe: r#"
{"ops":[
 {"id":"b","op":"box","size":[10,10,5],"line":1},
 {"id":"t","op":"torus","radius1":2,"radius2":0.75,"at":[2.5,5,5],"line":2},
 {"id":"u","op":"cut","base":"b","tools":["t"],"line":3}
],"result":"u"}
"#,
        freecad_volume: 489.02910032310547,
        freecad_area: 408.9737717822929,
        freecad_center: [5.055385283825123, 5.00000000113221, 2.4510890575363873],
        freecad_inertia: [
            5130.063778820224,
            5062.562310878888,
            8216.793320303565,
            2.8664762794505805e-6,
            -60.333062385570884,
            7.719936547800899e-7,
        ],
    },
    Case {
        name: "torus_04 tube-winding band and separate oval on a box corner",
        recipe: r#"
{"ops":[
 {"id":"b","op":"box","size":[10,10,5],"line":1},
 {"id":"t","op":"torus","radius1":2,"radius2":0.6,"at":[1,1,4],"line":2},
 {"id":"u","op":"cut","base":"b","tools":["t"],"line":3}
],"result":"u"}
"#,
        freecad_volume: 494.0670064382829,
        freecad_area: 417.1587708249887,
        freecad_center: [5.035329034167427, 5.035329005138653, 2.48198724664788],
        freecad_inertia: [
            5136.534315085806,
            5136.534219657457,
            8217.821535917217,
            47.8953101290972,
            -26.496825556308067,
            -26.49681436719584,
        ],
    },
    Case {
        name: "torus_05 seam-crossing oval cut by two box faces",
        recipe: r#"
{"ops":[
 {"id":"b","op":"box","size":[10,10,5],"line":1},
 {"id":"t","op":"torus","radius1":2.5,"radius2":0.75,"at":[5,5,3],"dir":[0.5,0,0],"line":2},
 {"id":"u","op":"cut","base":"b","tools":["t"],"line":3}
],"result":"u"}
"#,
        freecad_volume: 477.8643197923543,
        freecad_area: 448.9772584947127,
        freecad_center: [5.0000000276831615, 4.99999995862462, 2.502480401254005],
        freecad_inertia: [
            5072.1491332355345,
            5154.9567029649315,
            8244.280533543457,
            -2.5167775675072335e-5,
            -0.00010056836435978767,
            1.8697755876928568e-5,
        ],
    },
];

#[test]
fn torus_cut_faces_match_freecad() {
    for case in CASES {
        let recipe = Recipe::parse(case.recipe).expect("the torus recipe parses");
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
        let center = [mass.center.x, mass.center.y, mass.center.z];
        for (index, (got, want)) in center.iter().zip(case.freecad_center).enumerate() {
            assert!(
                (got - want).abs() < 1e-5,
                "{}: centre[{index}] {got} vs FreeCAD {want}",
                case.name
            );
        }
        let scale = case
            .freecad_inertia
            .iter()
            .fold(0.0_f64, |largest, value| largest.max(value.abs()));
        for (index, (got, want)) in mass.inertia.iter().zip(case.freecad_inertia).enumerate() {
            assert!(
                (got - want).abs() < 5e-6 * scale,
                "{}: inertia[{index}] {got} vs FreeCAD {want}",
                case.name
            );
        }
    }
}
