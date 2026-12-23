//! Threaded solids must mesh, watertight and at their exact volume.
//!
//! A thread's flanks are degree-13 B-spline ribbons. Finding every boundary
//! point and edge midpoint by searching a whole ribbon made these meshes run
//! for minutes; before and after times are in `evidence/threads/NOTES.md`.
//! Nothing here reads a clock.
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

fn check(name: &str, ops: Value, coarse_angle: Option<f64>, most_triangles: usize) {
    let recipe = Recipe::parse(&json!({"ops": ops, "result": "t"}).to_string())
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let built = build_result(&recipe).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let exact = kern_topo::measure(&built.shape).unwrap().volume;
    let options = MeshOptions {
        volume_tolerance: Some(VOLUME_FRACTION),
        angle: coarse_angle,
        ..MeshOptions::new(if coarse_angle.is_some() {
            0.2
        } else {
            DEFLECTION
        })
    };
    let mesh = mesh_with_options(&built.shape, &options).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_printable(name, &mesh);
    let error = (mesh.volume() - exact).abs() / exact;
    assert!(error <= VOLUME_FRACTION, "{name}: volume error {error:e}");
    // A runaway refinement shows up as a triangle count, not as a time.
    let count = mesh.triangles().len();
    assert!(count <= most_triangles, "{name}: {count} triangles");
}

fn rod(radius: f64, height: f64, thread: Value) -> Value {
    let mut thread = thread;
    for (key, value) in [
        ("id", json!("t")),
        ("op", json!("thread")),
        ("line", json!(2)),
    ] {
        thread[key] = value;
    }
    thread["base"] = json!("shaft");
    json!([
        {"id": "shaft", "op": "cylinder", "radius": radius, "height": height, "line": 1},
        thread
    ])
}

#[test]
fn the_m8_rod_that_timed_out_meshes() {
    let ops = rod(4.0, 30.0, json!({"pitch": 1.25, "depth": 0.7668}));
    check("m8x30", ops.clone(), None, 60_000);
    check("m8x30 coarse", ops, Some(15.0_f64.to_radians()), 60_000);
}

#[test]
fn a_left_handed_partial_square_thread_meshes() {
    let ops = rod(
        6.0,
        30.0,
        json!({"pitch": 4, "depth": 1.2, "length": 18, "hand": "left", "profile": "square"}),
    );
    check("square", ops, None, 60_000);
}

#[test]
fn an_internal_thread_meshes() {
    let ops = json!([
        {"id": "blank", "op": "cylinder", "radius": 10, "height": 12, "line": 1},
        {"id": "bore", "op": "cylinder", "radius": 6, "height": 14, "at": [0, 0, -1], "line": 2},
        {"id": "sleeve", "op": "cut", "base": "blank", "tools": ["bore"], "line": 3},
        {"id": "t", "op": "thread", "base": "sleeve", "pitch": 1.25, "depth": 0.7,
         "internal": true, "line": 4}
    ]);
    check("nut", ops, None, 60_000);
}
