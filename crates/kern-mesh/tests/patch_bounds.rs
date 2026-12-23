//! A partial sphere, cylinder, cone or torus face must measure the region it
//! really occupies, not the whole surface's envelope.
//!
//! `kern check`'s size rules read `kern_topo::bounds`, and the mesh is the
//! independent answer: its vertices lie on the exact geometry, so its extent
//! can only be inside the exact box (by the chord tolerance at most), and it
//! shows at once when a box claims space the face never reaches. An O-ring
//! groove on a 40 mm rod used to report 44 mm because the torus face added its
//! whole envelope.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use serde_json::{Value, json};

/// How fine the mesh is, in millimetres of chord tolerance.
const DEFLECTION: f64 = 0.002;

/// Slack for a size that is a closed-form value.
const EXACT_SLACK: f64 = 1e-6;

/// The mesh may sit this far inside the exact box because of its chords.
const CHORD_SLACK: f64 = 0.02;

/// Build a recipe and check its exact bounding box and its mesh extent.
///
/// `size` is the exact size along x, y and z. The box must equal it; every mesh
/// vertex must lie inside the box, and the box must not be more than a chord
/// tolerance bigger than the mesh.
fn check(name: &str, recipe: Value, size: [f64; 3]) {
    let recipe: Recipe = serde_json::from_value(recipe)
        .unwrap_or_else(|error| panic!("{name}: recipe does not parse: {error}"));
    let built = build_result(&recipe).unwrap_or_else(|error| panic!("{name}: {error:?}"));
    let (low, high) = kern_topo::bounds(&built.shape)
        .unwrap_or_else(|error| panic!("{name}: bounds failed: {error:?}"));
    let exact = high - low;
    let got = [exact.x, exact.y, exact.z];
    for axis in 0..3 {
        assert!(
            (got[axis] - size[axis]).abs() <= EXACT_SLACK,
            "{name}: axis {axis} is {:.9}, expected {:.9}",
            got[axis],
            size[axis]
        );
    }

    let mesh = kern_mesh::mesh(&built.shape, DEFLECTION)
        .unwrap_or_else(|error| panic!("{name}: mesh failed: {error:?}"));
    let mut mesh_low = [f64::INFINITY; 3];
    let mut mesh_high = [f64::NEG_INFINITY; 3];
    for point in mesh.vertices() {
        for (axis, value) in [point.x, point.y, point.z].into_iter().enumerate() {
            mesh_low[axis] = mesh_low[axis].min(value);
            mesh_high[axis] = mesh_high[axis].max(value);
        }
    }
    let exact_low = [low.x, low.y, low.z];
    let exact_high = [high.x, high.y, high.z];
    for axis in 0..3 {
        assert!(
            mesh_low[axis] >= exact_low[axis] - EXACT_SLACK,
            "{name}: mesh reaches {:.9} below the box's {:.9} on axis {axis}",
            mesh_low[axis],
            exact_low[axis]
        );
        assert!(
            mesh_high[axis] <= exact_high[axis] + EXACT_SLACK,
            "{name}: mesh reaches {:.9} above the box's {:.9} on axis {axis}",
            mesh_high[axis],
            exact_high[axis]
        );
        let mesh_size = mesh_high[axis] - mesh_low[axis];
        assert!(
            got[axis] - mesh_size <= CHORD_SLACK,
            "{name}: axis {axis} claims {:.9} but the mesh spans only {:.9}",
            got[axis],
            mesh_size
        );
    }
}

/// The groove recipe from `evidence/difftest/findings/torus_patch_bbox.md`.
fn o_ring_boss() -> Value {
    json!({
        "ops": [{
            "id": "boss",
            "op": "revolve",
            "angle_deg": 360,
            "at": [0, 0, 0],
            "dir": [0, 0, 1],
            "polygon": [
                [10, 0, 0], [20, 0, 0], [20, 0, 3],
                {"arc_through": [18, 0, 5]},
                [20, 0, 7], [20, 0, 10], [10, 0, 10]
            ]
        }],
        "result": "boss"
    })
}

/// A box that removes one half-space, used to trim a primitives.
fn tool(name: &str, at: [f64; 3], size: [f64; 3]) -> Value {
    json!({"id": name, "op": "box", "at": at, "size": size})
}

#[test]
fn an_o_ring_groove_measures_the_rod_not_the_whole_torus() {
    // The tube's outer half is cut away, so the widest point is the 40 mm rod,
    // not the torus's 44 mm envelope.
    check("o_ring_boss", o_ring_boss(), [40.0, 40.0, 10.0]);
}

#[test]
fn a_whole_torus_and_sphere_keep_the_full_envelope() {
    check(
        "whole_torus",
        json!({"ops": [
            {"id": "t", "op": "torus", "radius1": 20.0, "radius2": 5.0,
             "at": [0, 0, 0], "dir": [0, 0, 1]}
        ], "result": "t"}),
        [50.0, 50.0, 10.0],
    );
    check(
        "whole_sphere",
        json!({"ops": [
            {"id": "s", "op": "sphere", "radius": 10.0, "at": [0, 0, 0]}
        ], "result": "s"}),
        [20.0, 20.0, 20.0],
    );
}

#[test]
fn a_half_and_a_quarter_torus_claim_only_their_arc() {
    let torus = json!({"id": "t", "op": "torus", "radius1": 20.0, "radius2": 5.0,
                       "at": [0, 0, 0], "dir": [0, 0, 1]});
    let left = tool("left", [-60.0, -60.0, -60.0], [60.0, 120.0, 120.0]);
    let back = tool("back", [-60.0, -60.0, -60.0], [120.0, 60.0, 120.0]);
    check(
        "half_torus",
        json!({"ops": [
            torus,
            left,
            {"id": "half", "op": "cut", "base": "t", "tools": ["left"]}
        ], "result": "half"}),
        [25.0, 50.0, 10.0],
    );
    check(
        "quarter_torus",
        json!({"ops": [
            torus,
            left,
            back,
            {"id": "half", "op": "cut", "base": "t", "tools": ["left"]},
            {"id": "quarter", "op": "cut", "base": "half", "tools": ["back"]}
        ], "result": "quarter"}),
        [25.0, 25.0, 10.0],
    );
}

#[test]
fn partial_cylinder_cone_and_sphere_patches_measure_their_region() {
    let left = tool("tool", [-60.0, -60.0, -60.0], [60.0, 120.0, 120.0]);
    check(
        "half_cylinder",
        json!({"ops": [
            {"id": "c", "op": "cylinder", "radius": 10.0, "height": 20.0,
             "at": [0, 0, 0], "dir": [0, 0, 1]},
            left,
            {"id": "r", "op": "cut", "base": "c", "tools": ["tool"]}
        ], "result": "r"}),
        [10.0, 20.0, 20.0],
    );
    check(
        "half_cone",
        json!({"ops": [
            {"id": "c", "op": "cone", "radius1": 10.0, "radius2": 4.0,
             "height": 20.0, "at": [0, 0, 0], "dir": [0, 0, 1]},
            left,
            {"id": "r", "op": "cut", "base": "c", "tools": ["tool"]}
        ], "result": "r"}),
        [10.0, 20.0, 20.0],
    );
    check(
        "hemisphere",
        json!({"ops": [
            {"id": "s", "op": "sphere", "radius": 10.0, "at": [0, 0, 0]},
            tool("tool", [-60.0, -60.0, -60.0], [120.0, 120.0, 60.0]),
            {"id": "r", "op": "cut", "base": "s", "tools": ["tool"]}
        ], "result": "r"}),
        [20.0, 20.0, 10.0],
    );
    // A cap above z = 5 reaches sqrt(10^2 - 5^2) = 8.660254... radially.
    let radial = 2.0 * (10.0_f64 * 10.0 - 5.0 * 5.0).sqrt();
    check(
        "sphere_cap",
        json!({"ops": [
            {"id": "s", "op": "sphere", "radius": 10.0, "at": [0, 0, 0]},
            tool("tool", [-60.0, -60.0, -60.0], [120.0, 120.0, 65.0]),
            {"id": "r", "op": "cut", "base": "s", "tools": ["tool"]}
        ], "result": "r"}),
        [radial, radial, 5.0],
    );
}

#[test]
fn a_smooth_round_loft_measures_its_interior_bulge_on_both_axes() {
    // The round-22 smooth loft (`evidence/round23/repro_smooth_loft_bbox.json`):
    // three circular sections r = 20, 28, 14 at z = 0, 20, 55, ruled = false.
    // Between z = 20 and 55 the smooth B-spline side bulges past r = 28; its
    // Y extreme sits inside the face where both surface partial derivatives
    // vanish, so the exact box used to keep Y at 28.0 while X already reached
    // the bulge. Both axes now reach the same radius (28.204545...), and the
    // mesh carries the same interior critical point.
    //
    // This shape needs about a million vertices at the fine `DEFLECTION` used
    // above, so the mesh half of the check uses a coarser deflection; the
    // interior critical point is a mesh vertex at any tolerance, so the mesh
    // still reaches the exact Y extreme.
    let name = "smooth_round_loft";
    let recipe: Value = json!({"ops": [{
        "id": "vase",
        "op": "loft",
        "ruled": false,
        "sections": [
            [[-20, 0, 0], {"arc_through": [0, -20, 0]}, [20, 0, 0], {"arc_through": [0, 20, 0]}],
            [[-28, 0, 20], {"arc_through": [0, -28, 20]}, [28, 0, 20], {"arc_through": [0, 28, 20]}],
            [[-14, 0, 55], {"arc_through": [0, -14, 55]}, [14, 0, 55], {"arc_through": [0, 14, 55]}]
        ]
    }], "result": "vase"});
    let bulge = 2.0 * 28.204545454545453;
    let recipe: Recipe = serde_json::from_value(recipe)
        .unwrap_or_else(|error| panic!("{name}: recipe does not parse: {error}"));
    let built = build_result(&recipe).unwrap_or_else(|error| panic!("{name}: {error:?}"));
    let (low, high) = kern_topo::bounds(&built.shape)
        .unwrap_or_else(|error| panic!("{name}: bounds failed: {error:?}"));
    let exact = high - low;
    for (axis, want) in [bulge, bulge, 55.0].into_iter().enumerate() {
        let got = [exact.x, exact.y, exact.z][axis];
        assert!(
            (got - want).abs() <= EXACT_SLACK,
            "{name}: axis {axis} is {:.9}, expected {:.9}",
            got,
            want
        );
    }
    let mesh = kern_mesh::mesh(&built.shape, 0.5)
        .unwrap_or_else(|error| panic!("{name}: mesh failed: {error:?}"));
    let (mut mesh_low, mut mesh_high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for point in mesh.vertices() {
        for (axis, value) in [point.x, point.y, point.z].into_iter().enumerate() {
            mesh_low[axis] = mesh_low[axis].min(value);
            mesh_high[axis] = mesh_high[axis].max(value);
        }
    }
    let exact_low = [low.x, low.y, low.z];
    let exact_high = [high.x, high.y, high.z];
    for axis in 0..3 {
        assert!(
            mesh_low[axis] >= exact_low[axis] - EXACT_SLACK,
            "{name}: mesh reaches {:.9} below the box's {:.9} on axis {axis}",
            mesh_low[axis],
            exact_low[axis]
        );
        assert!(
            mesh_high[axis] <= exact_high[axis] + EXACT_SLACK,
            "{name}: mesh reaches {:.9} above the box's {:.9} on axis {axis}",
            mesh_high[axis],
            exact_high[axis]
        );
    }
    // The bulge's Y extreme is an interior stationary point of the surface,
    // so the mesh must include it exactly rather than stop at the r = 28 rim.
    assert!(
        exact_high[1] - mesh_high[1] <= 1e-4,
        "{name}: mesh reaches only {:.6} on +Y, the box says {:.6}",
        mesh_high[1],
        exact_high[1]
    );
    assert!(
        mesh_low[1] - exact_low[1] <= 1e-4,
        "{name}: mesh reaches only {:.6} on -Y, the box says {:.6}",
        mesh_low[1],
        exact_low[1]
    );
}
