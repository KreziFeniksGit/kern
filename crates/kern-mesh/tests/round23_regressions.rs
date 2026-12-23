//! Round-23 regressions from worker 6's report:
//! * a twisted straight sweep (ruled bilinear sides) must mesh to a closed,
//!   consistently oriented solid whose volume and box agree with `measure`;
//! * a smooth loft's exact box must cover the interior axis extrema, and the
//!   mesher must place vertices on them so the STL box matches it.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use kern_script::{Recipe, build_result};
use kern_topo::{bounds, measure, validate};

fn build(source: &str) -> kern_script::BuiltShape {
    let recipe = Recipe::parse(source).expect("the test recipe parses");
    build_result(&recipe).expect("the test recipe builds a valid solid")
}

fn check_mesh(source: &str, deflection: f64) {
    let built = build(source);
    validate(&built.shape).expect("the solid is valid");
    let exact = measure(&built.shape).expect("the solid measures");
    let (exact_low, exact_high) = bounds(&built.shape).expect("the solid has bounds");
    let mesh = kern_mesh::mesh(&built.shape, deflection).expect("the solid meshes");

    let mut directed: BTreeMap<(u32, u32), i32> = BTreeMap::new();
    for [a, b, c] in mesh.triangles() {
        for edge in [(*a, *b), (*b, *c), (*c, *a)] {
            *directed.entry(edge).or_insert(0) += 1;
        }
    }
    for (&(a, b), &count) in &directed {
        assert_eq!(
            count, 1,
            "directed edge {a}->{b} is used {count} times; a closed oriented mesh uses it once"
        );
        assert_eq!(
            directed.get(&(b, a)),
            Some(&1),
            "the opposite of directed edge {a}->{b} is missing"
        );
    }

    let volume_error = (mesh.volume() - exact.volume).abs() / exact.volume;
    assert!(
        volume_error <= 1e-3,
        "mesh volume {} vs exact {} (relative {volume_error:e})",
        mesh.volume(),
        exact.volume
    );

    let mut mesh_low = [f64::INFINITY; 3];
    let mut mesh_high = [f64::NEG_INFINITY; 3];
    for point in mesh.vertices() {
        for (axis, value) in [point.x, point.y, point.z].into_iter().enumerate() {
            mesh_low[axis] = mesh_low[axis].min(value);
            mesh_high[axis] = mesh_high[axis].max(value);
        }
    }
    let exact_low = [exact_low.x, exact_low.y, exact_low.z];
    let exact_high = [exact_high.x, exact_high.y, exact_high.z];
    for axis in 0..3 {
        let span = (exact_high[axis] - exact_low[axis]).abs().max(1.0);
        assert!(
            (mesh_low[axis] - exact_low[axis]).abs() <= 1e-6 * span,
            "mesh low axis {axis} is {}, exact {}",
            mesh_low[axis],
            exact_low[axis]
        );
        assert!(
            (mesh_high[axis] - exact_high[axis]).abs() <= 1e-6 * span,
            "mesh high axis {axis} is {}, exact {}",
            mesh_high[axis],
            exact_high[axis]
        );
    }
    assert!(!mesh.triangles().is_empty(), "the mesh has triangles");
}

const TWISTED_BAR: &str = r#"{
 "ops": [{
  "id": "bar", "line": 1, "op": "sweep",
  "profile": [[-4, -2, 0], [4, -2, 0], [4, 2, 0], [-4, 2, 0]],
  "path": [[0, 0, 0], [0, 0, 10]],
  "twist_deg": 90
 }],
 "result": "bar"
}"#;

const TWISTED_HEX_STEM: &str = r#"{
 "ops": [{
  "id": "stem", "line": 1, "op": "sweep",
  "profile": [
   [8.0, 0.0, 0], [4.000000000000001, 6.928203230275509, 0],
   [-3.9999999999999982, 6.92820323027551, 0],
   [-8.0, 9.797174393178826e-16, 0],
   [-4.0000000000000036, -6.928203230275508, 0],
   [4.000000000000001, -6.928203230275509, 0]
  ],
  "path": [[0, 0, 0], [0, 0, 30]],
  "twist_deg": 60
 }],
 "result": "stem"
}"#;

#[test]
fn twisted_straight_sweeps_mesh_closed_with_matching_volume_and_box() {
    check_mesh(TWISTED_BAR, 0.05);
    check_mesh(TWISTED_HEX_STEM, 0.05);
}

const SMOOTH_LOFT: &str = r#"{
 "ops": [{
  "id": "vase", "line": 1, "op": "loft", "ruled": false,
  "sections": [
   [[-20, 0, 0], {"arc_through": [0, -20, 0]},
    [20, 0, 0], {"arc_through": [0, 20, 0]}],
   [[-28, 0, 20], {"arc_through": [0, -28, 20]},
    [28, 0, 20], {"arc_through": [0, 28, 20]}],
   [[-14, 0, 55], {"arc_through": [0, -14, 55]},
    [14, 0, 55], {"arc_through": [0, 14, 55]}]
  ]
 }],
 "result": "vase"
}"#;

#[test]
fn smooth_loft_box_covers_the_interior_y_extreme_and_the_mesh_reaches_it() {
    let built = build(SMOOTH_LOFT);
    let recipe = Recipe::parse(SMOOTH_LOFT).expect("the test recipe parses");
    let measured = kern_script::measure_result(&recipe).expect("the loft measures");
    let expected = 28.204545454545453;
    for (label, value) in [
        ("min x", measured.bbox.min[0]),
        ("min y", measured.bbox.min[1]),
        ("max x", measured.bbox.max[0]),
        ("max y", measured.bbox.max[1]),
    ] {
        let want = if label.starts_with("min") {
            -expected
        } else {
            expected
        };
        assert!(
            (value - want).abs() <= 1e-6,
            "{label} is {value}, expected about {want}"
        );
    }
    assert!(
        (measured.bbox.max[0] - measured.bbox.max[1]).abs() <= 1e-6,
        "x extent {} and y extent {} should agree (the loft is round)",
        measured.bbox.max[0],
        measured.bbox.max[1]
    );

    // The exact box is the true outer bound of the solid: no point on the
    // B-spline surfaces, and no mesh vertex, may lie outside it.
    let (exact_low, exact_high) = bounds(&built.shape).expect("the loft has bounds");
    let mesh = kern_mesh::mesh(&built.shape, 2.0).expect("the loft meshes coarsely");
    let mut mesh_low = [f64::INFINITY; 3];
    let mut mesh_high = [f64::NEG_INFINITY; 3];
    for point in mesh.vertices() {
        for (axis, value) in [point.x, point.y, point.z].into_iter().enumerate() {
            mesh_low[axis] = mesh_low[axis].min(value);
            mesh_high[axis] = mesh_high[axis].max(value);
        }
    }
    let exact_low = [exact_low.x, exact_low.y, exact_low.z];
    let exact_high = [exact_high.x, exact_high.y, exact_high.z];
    for axis in 0..3 {
        let span = (exact_high[axis] - exact_low[axis]).abs().max(1.0);
        assert!(
            mesh_low[axis] >= exact_low[axis] - 1e-6 * span,
            "mesh reaches {} below the exact box {} on axis {axis}",
            mesh_low[axis],
            exact_low[axis]
        );
        assert!(
            mesh_high[axis] <= exact_high[axis] + 1e-6 * span,
            "mesh reaches {} above the exact box {} on axis {axis}",
            mesh_high[axis],
            exact_high[axis]
        );
        // The mesher inserts a vertex at each exact extreme, so even a coarse
        // mesh must span the whole box, including the interior Y extremes.
        assert!(
            (mesh_low[axis] - exact_low[axis]).abs() <= 1e-6 * span,
            "mesh low axis {axis} is {}, exact {}",
            mesh_low[axis],
            exact_low[axis]
        );
        assert!(
            (mesh_high[axis] - exact_high[axis]).abs() <= 1e-6 * span,
            "mesh high axis {axis} is {}, exact {}",
            mesh_high[axis],
            exact_high[axis]
        );
    }
}
