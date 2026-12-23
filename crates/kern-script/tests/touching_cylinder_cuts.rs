//! Regression: two cylinders tangent to each other cut one solid.
//!
//! Two equal or unequal through holes whose walls meet along a tangent line
//! leave a valid closed solid. The tangent line lies inside the kept region of
//! each cylindrical wall, so it is not an edge of either face and does not
//! split the wall; the planar face sees two holes touching at one point, with
//! the contact point shared by both inner wires. The kernel used to refuse the
//! cut because the tangent curve was treated as a seam, or because two inner
//! wires touching at that point failed the face clearance check.
//!
//! Every expected volume and area below was computed independently in FreeCAD
//! 1.1.4 / OCCT 7.8.1 by cutting the listed cylinders from the box one after
//! the other; each reference shape is a valid single solid.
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
        name: "two vertical tangent through holes",
        recipe: r#"
{
 "ops": [
  {"id": "b", "op": "box", "size": [12, 11, 4], "line": 1},
  {"id": "c1", "op": "cylinder", "radius": 1.25, "height": 6, "at": [3, 5.5, -0.5], "line": 2},
  {"id": "c2", "op": "cylinder", "radius": 1.25, "height": 6, "at": [5.5, 5.5, -0.5], "line": 3},
  {"id": "u", "op": "cut", "base": "b", "tools": ["c1", "c2"], "line": 4}
 ],
 "result": "u"
}
"#,
        freecad_volume: 488.73009183012766,
        freecad_area: 491.19689898685965,
    },
    Case {
        name: "two larger vertical tangent holes",
        recipe: r#"
{
 "ops": [
  {"id": "b", "op": "box", "size": [15, 10, 5], "line": 1},
  {"id": "c1", "op": "cylinder", "radius": 2, "height": 6, "at": [4, 5, -0.5], "line": 2},
  {"id": "c2", "op": "cylinder", "radius": 2, "height": 6, "at": [8, 5, -0.5], "line": 3},
  {"id": "u", "op": "cut", "base": "b", "tools": ["c1", "c2"], "line": 4}
 ],
 "result": "u"
}
"#,
        freecad_volume: 624.3362938564082,
        freecad_area: 625.398223686155,
    },
    Case {
        name: "diagonal tangent holes",
        recipe: r#"
{
 "ops": [
  {"id": "b", "op": "box", "size": [15, 12, 6], "line": 1},
  {"id": "c1", "op": "cylinder", "radius": 1.75, "height": 7, "at": [5, 6, -0.5], "line": 2},
  {"id": "c2", "op": "cylinder", "radius": 1.75, "height": 7,
   "at": [7.474873734152917, 8.474873734152917, -0.5], "line": 3},
  {"id": "u", "op": "cut", "base": "b", "tools": ["c1", "c2"], "line": 4}
 ],
 "result": "u"
}
"#,
        freecad_volume: 964.5464699805751,
        freecad_area: 777.4623814442964,
    },
    Case {
        name: "two tangent blind holes from the top face",
        recipe: r#"
{
 "ops": [
  {"id": "b", "op": "box", "size": [15, 10, 5], "line": 1},
  {"id": "c1", "op": "cylinder", "radius": 1.5, "height": 3, "at": [4, 5, 2.5], "line": 2},
  {"id": "c2", "op": "cylinder", "radius": 1.5, "height": 3, "at": [7, 5, 2.5], "line": 3},
  {"id": "u", "op": "cut", "base": "b", "tools": ["c1", "c2"], "line": 4}
 ],
 "result": "u"
}
"#,
        freecad_volume: 714.6570826471146,
        freecad_area: 597.1238898038467,
    },
    Case {
        name: "unequal tangent through holes",
        recipe: r#"
{
 "ops": [
  {"id": "b", "op": "box", "size": [14, 10, 5], "line": 1},
  {"id": "c1", "op": "cylinder", "radius": 1, "height": 6, "at": [4, 5, -0.5], "line": 2},
  {"id": "c2", "op": "cylinder", "radius": 2, "height": 6, "at": [7, 5, -0.5], "line": 3},
  {"id": "u", "op": "cut", "base": "b", "tools": ["c1", "c2"], "line": 4}
 ],
 "result": "u"
}
"#,
        freecad_volume: 621.4601836602551,
        freecad_area: 582.8318530717958,
    },
    Case {
        name: "tangent side holes along x",
        recipe: r#"
{
 "ops": [
  {"id": "b", "op": "box", "size": [10, 10, 5], "line": 1},
  {"id": "c1", "op": "cylinder", "radius": 1, "height": 12, "at": [-1, 3, 2.5], "dir": [0.5, 0, 0], "line": 2},
  {"id": "c2", "op": "cylinder", "radius": 1.5, "height": 12, "at": [-1, 5.5, 2.5], "dir": [0.5, 0, 0], "line": 3},
  {"id": "u", "op": "cut", "base": "b", "tools": ["c1", "c2"], "line": 4}
 ],
 "result": "u"
}
"#,
        freecad_volume: 397.8982387583317,
        freecad_area: 536.6592804311559,
    },
    Case {
        name: "tangent side holes along y",
        recipe: r#"
{
 "ops": [
  {"id": "b", "op": "box", "size": [10, 10, 5], "line": 1},
  {"id": "c1", "op": "cylinder", "radius": 1, "height": 12, "at": [3, -1, 2], "dir": [0, 0.5, 0], "line": 2},
  {"id": "c2", "op": "cylinder", "radius": 1.5, "height": 12, "at": [5.5, -1, 2], "dir": [0, 0.5, 0], "line": 3},
  {"id": "u", "op": "cut", "base": "b", "tools": ["c1", "c2"], "line": 4}
 ],
 "result": "u"
}
"#,
        freecad_volume: 397.8982387583316,
        freecad_area: 536.6592804311559,
    },
    Case {
        // The hole wall misses the box side by 5e-7: the two intersection
        // lines on the side sit 0.001225 either side of y = 5 and the side
        // and wall cross at a shallow angle, so the probe has to stay inside
        // the thin material wedge they enclose.
        name: "hole half a micrometre from a box side",
        recipe: r#"
{
 "ops": [
  {"id": "b", "op": "box", "size": [10, 10, 2.5], "line": 1},
  {"id": "h", "op": "cylinder", "radius": 1.5, "height": 3.5, "at": [1.4999995, 5, -0.5], "line": 2},
  {"id": "u", "op": "cut", "base": "b", "tools": ["h"], "line": 3}
 ],
 "result": "u"
}
"#,
        freecad_volume: 232.32854132559666,
        freecad_area: 309.41253051402606,
    },
    Case {
        // Same cut with the wall 5e-4 inside the box side: a wider but still
        // shallow wedge between the hole wall and the box side.
        name: "hole half a millimetre from a box side",
        recipe: r#"
{
 "ops": [
  {"id": "b", "op": "box", "size": [10, 10, 2.5], "line": 1},
  {"id": "h", "op": "cylinder", "radius": 1.5, "height": 3.5, "at": [1.4995, 5, -0.5], "line": 2},
  {"id": "u", "op": "cut", "base": "b", "tools": ["h"], "line": 3}
 ],
 "result": "u"
}
"#,
        freecad_volume: 232.32860587005212,
        freecad_area: 309.0375420219005,
    },
    Case {
        name: "owner touching-cut broken case",
        recipe: r#"
{
 "ops": [
  {"id": "b", "op": "box", "size": [20, 20, 10], "line": 1},
  {"id": "c1", "op": "cylinder", "radius": 3, "height": 12, "at": [7, 10, -1], "line": 2},
  {"id": "c2", "op": "cylinder", "radius": 3, "height": 12, "at": [13, 10, -1], "line": 3},
  {"id": "p", "op": "cut", "base": "b", "tools": ["c1", "c2"], "line": 4}
 ],
 "result": "p"
}
"#,
        freecad_volume: 3434.5133223538373,
        freecad_area: 1863.8937829015422,
    },
];

#[test]
fn tangent_cylinder_cuts_match_freecad() {
    for case in CASES {
        let recipe = Recipe::parse(case.recipe).expect("the touching-cut recipe parses");
        let built =
            build_result(&recipe).unwrap_or_else(|error| panic!("{}: {error:?}", case.name));
        let mass = measure(&built.shape).unwrap_or_else(|error| panic!("{}: {error:?}", case.name));
        assert!(
            (mass.volume - case.freecad_volume).abs() / case.freecad_volume < 1e-9,
            "{}: volume {} vs FreeCAD {}",
            case.name,
            mass.volume,
            case.freecad_volume
        );
        assert!(
            (mass.area - case.freecad_area).abs() / case.freecad_area < 1e-9,
            "{}: area {} vs FreeCAD {}",
            case.name,
            mass.area,
            case.freecad_area
        );
    }
}
