//! Regression: two or three crossing cylinder holes cut one solid.
//!
//! Equal-radius cylinders whose perpendicular axes meet intersect in two
//! exact ellipses, and the crossing ellipses are cut by circle rims on the
//! box faces. The exact conic/conic line was computed from the planes'
//! positions instead of their normals, so the ellipse/ellipse tangent hits
//! vanished and the cut was refused with an open edge loop.
//!
//! Every expected volume and area below was computed independently in
//! FreeCAD 1.1.4 / OCCT 7.8.1 with `Part.makeBox` and `Part.makeCylinder`
//! cuts; each reference shape is a valid single solid. The 60-degree pair is
//! traced (its radii differ), so it is checked with the same 5e-7 relative
//! tolerance as the other traced curved-surface tests.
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
    tolerance: f64,
}

const EXACT_RECIPE: &str = r#"
{
 "ops": [
  {"id": "a", "op": "box", "size": [20, 20, 20], "at": [0, 0, 0], "line": 1},
  {"id": "h1", "op": "cylinder", "radius": 3, "height": 22, "at": [-1, 10, 10], "dir": [1, 0, 0], "line": 2},
  {"id": "h2", "op": "cylinder", "radius": 3, "height": 22, "at": [10, -1, 10], "dir": [0, 1, 0], "line": 3},
  {"id": "p", "op": "cut", "base": "a", "tools": ["h1", "h2"], "line": 4}
 ],
 "result": "p"
}
"#;

const CASES: &[Case] = &[
    Case {
        name: "two crossing holes, exact regression",
        recipe: EXACT_RECIPE,
        freecad_volume: 7013.026644709912,
        freecad_area: 2896.8849013301337,
        tolerance: 1e-9,
    },
    Case {
        name: "three crossing holes along x, y and z",
        recipe: r#"
{
 "ops": [
  {"id": "a", "op": "box", "size": [20, 20, 20], "at": [0, 0, 0], "line": 1},
  {"id": "hx", "op": "cylinder", "radius": 3, "height": 22, "at": [-1, 10, 10], "dir": [1, 0, 0], "line": 2},
  {"id": "hy", "op": "cylinder", "radius": 3, "height": 22, "at": [10, -1, 10], "dir": [0, 1, 0], "line": 3},
  {"id": "hz", "op": "cylinder", "radius": 3, "height": 22, "at": [10, 10, -1], "dir": [0, 0, 1], "line": 4},
  {"id": "p", "op": "cut", "base": "a", "tools": ["hx", "hy", "hz"], "line": 5}
 ],
 "result": "p"
}
"#,
        freecad_volume: 6609.010096398725,
        freecad_area: 3055.85722266131,
        tolerance: 1e-9,
    },
    Case {
        name: "two crossing holes meeting off-centre",
        recipe: r#"
{
 "ops": [
  {"id": "a", "op": "box", "size": [24, 20, 20], "at": [0, 0, 0], "line": 1},
  {"id": "h1", "op": "cylinder", "radius": 3, "height": 30, "at": [-2, 12, 11], "dir": [1, 0, 0], "line": 2},
  {"id": "h2", "op": "cylinder", "radius": 3, "height": 30, "at": [9, -2, 11], "dir": [0, 1, 0], "line": 3},
  {"id": "p", "op": "cut", "base": "a", "tools": ["h1", "h2"], "line": 4}
 ],
 "result": "p"
}
"#,
        freecad_volume: 8499.929309181478,
        freecad_area: 3292.2831250162294,
        tolerance: 1e-9,
    },
    Case {
        name: "two crossing blind holes",
        recipe: r#"
{
 "ops": [
  {"id": "a", "op": "box", "size": [20, 20, 20], "at": [0, 0, 0], "line": 1},
  {"id": "h1", "op": "cylinder", "radius": 3, "height": 16, "at": [4, 10, 10], "dir": [1, 0, 0], "line": 2},
  {"id": "h2", "op": "cylinder", "radius": 3, "height": 16, "at": [10, 4, 10], "dir": [0, 1, 0], "line": 3},
  {"id": "p", "op": "cut", "base": "a", "tools": ["h1", "h2"], "line": 4}
 ],
 "result": "p"
}
"#,
        freecad_volume: 7239.221315768756,
        freecad_area: 2859.1857894867694,
        tolerance: 1e-9,
    },
    Case {
        name: "two crossing holes at 60 degrees",
        recipe: r#"
{
 "ops": [
  {"id": "a", "op": "box", "size": [20, 20, 20], "at": [0, 0, 0], "line": 1},
  {"id": "h1", "op": "cylinder", "radius": 2, "height": 32, "at": [2, -3.856406460551018, 10], "dir": [0.5, 0.8660254037844386, 0], "line": 2},
  {"id": "h2", "op": "cylinder", "radius": 3, "height": 32, "at": [2, 23.85640646055102, 10], "dir": [0.5, -0.8660254037844386, 0], "line": 3},
  {"id": "p", "op": "cut", "base": "a", "tools": ["h1", "h2"], "line": 4}
 ],
 "result": "p"
}
"#,
        freecad_volume: 7138.734009510994,
        freecad_area: 2923.8318758370756,
        tolerance: 5e-7,
    },
];

#[test]
fn crossing_cylinder_cuts_match_freecad() {
    for case in CASES {
        let recipe = Recipe::parse(case.recipe).expect("the crossing-cut recipe parses");
        let built =
            build_result(&recipe).unwrap_or_else(|error| panic!("{}: {error:?}", case.name));
        let mass = measure(&built.shape).unwrap_or_else(|error| panic!("{}: {error:?}", case.name));
        assert!(
            (mass.volume - case.freecad_volume).abs() / case.freecad_volume < case.tolerance,
            "{}: volume {} vs FreeCAD {}",
            case.name,
            mass.volume,
            case.freecad_volume
        );
        assert!(
            (mass.area - case.freecad_area).abs() / case.freecad_area < case.tolerance,
            "{}: area {} vs FreeCAD {}",
            case.name,
            mass.area,
            case.freecad_area
        );
    }
}

#[test]
fn exact_crossing_holes_keep_baseline_numbers() {
    let recipe = Recipe::parse(EXACT_RECIPE).expect("the exact crossing-cut recipe parses");
    let built = build_result(&recipe).expect("two crossing holes cut one solid");
    let mass = measure(&built.shape).expect("the cut solid measures");
    let volume = 7013.026644707679;
    let area = 2896.8849013323193;
    assert!(
        (mass.volume - volume).abs() / volume < 1e-9,
        "volume {} vs baseline {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() / area < 1e-9,
        "area {} vs baseline {area}",
        mass.area
    );
}
