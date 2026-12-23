//! Long thin, huge and very narrow parts must mesh with few triangles.
//!
//! Rows added only for better corner angles once followed the tiny chords of a
//! thin rod over its whole length: hundreds of thousands of points in every
//! volume pass. On a very narrow face they fell on top of each other. Nothing
//! here reads a clock; the triangle counts are the bound.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;

use kern_mesh::{MeshOptions, TriangleMesh, mesh_with_options};
use kern_script::{Recipe, build_result};
use serde_json::{Value, json};

/// What `kern mesh` asks for by default.
const DEFLECTION: f64 = 0.05;
const VOLUME_FRACTION: f64 = 1e-3;

/// Every edge once each way after welding at single precision, as a slicer
/// reads the file.
fn assert_printable(name: &str, mesh: &TriangleMesh) {
    let key = |v: u32| {
        let p = mesh.vertices()[v as usize];
        [p.x, p.y, p.z].map(|c| (c as f32 + 0.0).to_bits())
    };
    let mut edges: HashMap<([u32; 3], [u32; 3]), usize> = HashMap::new();
    for t in mesh.triangles() {
        let c = t.map(key);
        for k in 0..3 {
            assert!(
                c[k] != c[(k + 1) % 3],
                "{name}: a triangle repeats a corner"
            );
            *edges.entry((c[k], c[(k + 1) % 3])).or_insert(0) += 1;
        }
    }
    for (&(a, b), &count) in &edges {
        assert_eq!(count, 1, "{name}: an edge is used twice one way");
        assert_eq!(edges.get(&(b, a)), Some(&1), "{name}: an edge is open");
    }
}

fn check(name: &str, ops: Value, most_triangles: usize) {
    let recipe = Recipe::parse(&json!({"ops": ops, "result": "t"}).to_string())
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let built = build_result(&recipe).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let exact = kern_topo::measure(&built.shape).unwrap().volume;
    let options = MeshOptions {
        volume_tolerance: Some(VOLUME_FRACTION),
        ..MeshOptions::new(DEFLECTION)
    };
    let mesh = mesh_with_options(&built.shape, &options).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_printable(name, &mesh);
    let error = (mesh.volume() - exact).abs() / exact;
    assert!(error <= VOLUME_FRACTION, "{name}: volume error {error:e}");
    // A runaway refinement shows up as a triangle count, not as a time.
    let count = mesh.triangles().len();
    assert!(count <= most_triangles, "{name}: {count} triangles");
}

fn tube(radius: f64, bore: f64, height: f64) -> Value {
    json!([
        {"id": "bar", "op": "cylinder", "radius": radius, "height": height, "line": 1},
        {"id": "bore", "op": "cylinder", "radius": bore, "height": height + 2.0,
         "at": [0, 0, -1], "line": 2},
        {"id": "t", "op": "cut", "base": "bar", "tools": ["bore"], "line": 3}
    ])
}

#[test]
fn a_metre_long_wire_meshes() {
    let ops = json!([{"id": "t", "op": "cylinder", "radius": 0.5, "height": 1000, "line": 1}]);
    check("wire", ops, 60_000);
}

#[test]
fn a_metre_long_thin_tube_meshes() {
    check("thin tube", tube(0.5, 0.2, 1000.0), 80_000);
}

#[test]
fn a_ten_metre_tube_meshes() {
    check("big tube", tube(100.0, 50.0, 10_000.0), 260_000);
}

#[test]
fn a_ten_metre_needle_meshes() {
    let ops = json!([
        {"id": "t", "op": "cone", "radius1": 5, "radius2": 0.01, "height": 10000, "line": 1}
    ]);
    check("needle", ops, 220_000);
}

#[test]
fn a_wedge_far_thinner_than_its_length_meshes() {
    let ops = json!([
        {"id": "t", "op": "prism", "polygon": [[0, 0, 0], [100, 0, 0], [100, 1e-5, 0]],
         "vector": [0, 0, 10], "line": 1}
    ]);
    check("wedge", ops, 20_000);
}

#[test]
fn an_ordinary_hole_keeps_its_even_rows() {
    // The limit on rows is for long parts only: a drilled plate must keep
    // both its small count and corners a slicer is happy with.
    let ops = json!([
        {"id": "plate", "op": "box", "size": [10, 10, 4], "line": 1},
        {"id": "hole", "op": "cylinder", "radius": 0.5, "height": 6, "at": [5, 5, -1], "line": 2},
        {"id": "t", "op": "cut", "base": "plate", "tools": ["hole"], "line": 3}
    ]);
    check("plate", ops, 400);
}

#[test]
fn bosses_touching_along_a_line_share_no_edge_four_ways() {
    // Each cylinder computes its own points on the line where they touch.
    let ops = json!([
        {"id": "plate", "op": "box", "size": [40, 20, 5], "line": 1},
        {"id": "b1", "op": "cylinder", "radius": 5, "height": 10, "at": [12, 10, 5], "line": 2},
        {"id": "b2", "op": "cylinder", "radius": 5, "height": 10, "at": [22, 10, 5], "line": 3},
        {"id": "t", "op": "fuse", "base": "plate", "tools": ["b1", "b2"], "line": 4}
    ]);
    check("bosses", ops, 1_200);
}
