//! Fusing the prism ribs and box boss onto a filleted flange far from the
//! origin (`evidence/round5/recipes/post_foot.json`).
//!
//! The probe step beside a candidate curve used a fixed 1e-10 floor; at
//! coordinates around 200 mm the classifier ignores ray hits closer than its
//! round-off, so a probe read both sides as outside and the plane face was
//! refused for an open boundary chain. The floor now scales with the reach.
//! The reference is the FreeCAD 1.1.4 build in `evidence/round5/compare.json`.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::measure;

const POST_FOOT: &str = r#"{"ops": [
 {"id": "flange", "op": "box", "at": [169.0, 10.0, 68.0], "size": [53.0, 60.0, 6.0], "line": 1},
 {"id": "flange_r", "op": "fillet", "base": "flange", "radius": 4.0, "line": 2,
  "edges": [{"near": [169.0, 10.0, 71.0]}, {"near": [222.0, 10.0, 71.0]},
            {"near": [222.0, 70.0, 71.0]}, {"near": [169.0, 70.0, 71.0]}]},
 {"id": "o3", "op": "box", "at": [183.8, 23.8, 68.0], "size": [30.4, 32.4, 25.0], "line": 3},
 {"id": "o4", "op": "prism", "line": 4, "vector": [0, 5.0, 0],
  "polygon": [[171.5, 26.0, 74.0], [183.8, 26.0, 74.0], [183.8, 26.0, 91.5], [171.5, 26.0, 76.0]]},
 {"id": "o5", "op": "prism", "line": 5, "vector": [0, 5.0, 0],
  "polygon": [[171.5, 49.0, 74.0], [183.8, 49.0, 74.0], [183.8, 49.0, 91.5], [171.5, 49.0, 76.0]]},
 {"id": "o6", "op": "prism", "line": 6, "vector": [5.0, 0, 0],
  "polygon": [[183.8, 12.5, 74.0], [183.8, 23.8, 74.0], [183.8, 23.8, 86.5], [183.8, 12.5, 76.0]]},
 {"id": "o7", "op": "prism", "line": 7, "vector": [5.0, 0, 0],
  "polygon": [[183.8, 56.2, 74.0], [183.8, 67.5, 74.0], [183.8, 67.5, 76.0], [183.8, 56.2, 86.5]]},
 {"id": "foot_body", "op": "fuse", "base": "flange_r", "line": 8,
  "tools": ["o3", "o4", "o5", "o6", "o7"]},
 {"id": "o9", "op": "box", "at": [188.8, 29.8, 67.0], "size": [20.4, 20.4, 27.0], "line": 9},
 {"id": "o10", "op": "cylinder", "at": [182.8, 40.0, 80.5], "radius": 2.5, "height": 7.0,
  "dir": [1, 0, 0], "line": 10},
 {"id": "o11", "op": "cylinder", "at": [199.0, 22.8, 80.5], "radius": 2.5, "height": 8.0,
  "dir": [0, 1, 0], "line": 11},
 {"id": "o12", "op": "cylinder", "at": [208.2, 40.0, 80.5], "radius": 2.5, "height": 7.0,
  "dir": [1, 0, 0], "line": 12},
 {"id": "o13", "op": "cylinder", "at": [199.0, 49.2, 80.5], "radius": 2.5, "height": 8.0,
  "dir": [0, 1, 0], "line": 13},
 {"id": "o14", "op": "cylinder", "at": [174.0, 19.0, 67.0], "radius": 1.575, "height": 8.0,
  "dir": [0, 0, 1], "line": 14},
 {"id": "o15", "op": "cylinder", "at": [174.0, 36.0, 67.0], "radius": 1.575, "height": 8.0,
  "dir": [0, 0, 1], "line": 15},
 {"id": "o16", "op": "cylinder", "at": [217.0, 18.0, 67.0], "radius": 1.575, "height": 8.0,
  "dir": [0, 0, 1], "line": 16},
 {"id": "o17", "op": "cylinder", "at": [217.0, 64.0, 67.0], "radius": 1.575, "height": 8.0,
  "dir": [0, 0, 1], "line": 17},
 {"id": "o18", "op": "cylinder", "at": [178.0, 62.0, 67.99], "radius": 3.06, "height": 7.0,
  "dir": [0, 0, 1], "line": 18},
 {"id": "o22", "op": "cone", "at": [178.0, 62.0, 67.99], "radius1": 4.86, "radius2": 3.06,
  "height": 1.8, "dir": [0, 0, 1], "line": 19},
 {"id": "o23", "op": "cone", "at": [206.0, 18.0, 67.99], "radius1": 4.86, "radius2": 3.0,
  "height": 1.8, "dir": [0, 0, 1], "line": 20},
 {"id": "pinslot", "op": "slot", "base": "foot_body", "width": 6.12, "dir": [0, 0, -1], "line": 21,
  "from": [205.46312450780684, 18.843661487732106, 74.0],
  "to": [206.53687549219316, 17.156338512267894, 74.0]},
 {"id": "cutrest", "op": "cut", "base": "pinslot", "line": 22,
  "tools": ["o9", "o10", "o11", "o12", "o13", "o14", "o15", "o16", "o17", "o18"]},
 {"id": "c22", "op": "cut", "base": "cutrest", "tools": ["o22"], "line": 23},
 {"id": "c23", "op": "cut", "base": "c22", "tools": ["o23"], "line": 24}
], "result": "c23"}"#;

#[test]
fn a_far_from_origin_rib_fuse_keeps_its_plane_boundary() {
    let recipe = Recipe::parse(POST_FOOT).expect("the recipe parses");
    let built = build_result(&recipe).expect("the part is a valid closed solid");
    assert_eq!(built.shape.solids().len(), 1);
    let mass = measure(&built.shape).expect("the part measures");
    let want_volume = 28224.83575095166;
    let want_area = 12350.938686203965;
    let want_center = [195.55281982111546, 40.08165751601977, 76.23464538924175];
    let want_inertia = [
        8507431.350902617,
        7185424.950566053,
        12865965.794669867,
        -117197.13117533922,
        -229253.69899892807,
        11184.576969385147,
    ];
    let volume_error = (mass.volume - want_volume).abs() / want_volume;
    assert!(
        volume_error <= 1e-7,
        "volume {:.9} vs {:.9} (relative {:.2e})",
        mass.volume,
        want_volume,
        volume_error
    );
    let area_error = (mass.area - want_area).abs() / want_area;
    assert!(
        area_error <= 1e-7,
        "area {:.9} vs {:.9} (relative {:.2e})",
        mass.area,
        want_area,
        area_error
    );
    let center_error = [mass.center.x, mass.center.y, mass.center.z]
        .iter()
        .zip(want_center)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f64, f64::max);
    assert!(center_error <= 1e-6, "center difference {center_error:.3e}");
    let inertia_scale = want_inertia
        .iter()
        .fold(1.0_f64, |m, v: &f64| m.max(v.abs()));
    let inertia_error = mass
        .inertia
        .iter()
        .zip(want_inertia)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f64, f64::max)
        / inertia_scale;
    assert!(
        inertia_error <= 1e-7,
        "inertia relative difference {inertia_error:.3e}"
    );
}
