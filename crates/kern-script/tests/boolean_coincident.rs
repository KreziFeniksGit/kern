//! Regression tests for worker 6's round-10 audit finding
//! `pipe_elbow_flanges` (attempt 2): fusing a hollow swept pipe with hollow
//! flange rings that share its bore radius.
//!
//! The outlet ring only touches the pipe at its end face and its bore is the
//! same cylinder as the pipe's straight bore. The boolean engine merges the
//! coincident cylinder and plane faces, and the shared bore rim lies inside
//! the merged cylinder face and is not a boundary of the merged plane. A
//! ray-cast point classification near that rim used to report material on one
//! side at probe offsets below the classifier's own face-domain tolerance,
//! turning the interior seam circle into a spurious edge/face and producing a
//! valid-looking solid with a volume 21% too large. Tightening the exact
//! ray-hit domain slack fixed the general case; these tests keep the audited
//! recipe, its radii/bore variants and operation orders pinned to closed-form
//! volumes and areas, and fuzz fusing two hollow rings sharing a bore radius
//! at random axial offsets against the closed-form union volume.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::excessive_precision
)]

use std::f64::consts::PI;

use kern_script::{ErrorCode, KernelError, Recipe, build_result};
use kern_topo::{measure, validate};
use serde_json::{Value, json};

const PIPE_ELBOW_ATTEMPT2: &str = r#"{
 "ops": [
  {"id": "pipe", "op": "sweep",
   "profile": [[-10, 0, 0], {"arc_through": [0, -10, 0]}, [10, 0, 0], {"arc_through": [0, 10, 0]}],
   "holes": [[[-7, 0, 0], {"arc_through": [0, -7, 0]}, [7, 0, 0], {"arc_through": [0, 7, 0]}]],
   "path": [[0, 0, -20], [0, 0, 0], {"arc_through": [8.7867965644, 0, 21.2132034356]}, [30, 0, 30], [50, 0, 30]]},
  {"id": "flange_in", "op": "cylinder", "radius": 20, "height": 4, "at": [0, 0, -20]},
  {"id": "bore_in", "op": "cylinder", "radius": 7, "height": 6, "at": [0, 0, -21]},
  {"id": "flange_in_ring", "op": "cut", "base": "flange_in", "tools": ["bore_in"]},
  {"id": "flange_out", "op": "cylinder", "radius": 20, "height": 4, "at": [50, 0, 30], "dir": [1, 0, 0]},
  {"id": "bore_out", "op": "cylinder", "radius": 7, "height": 6, "at": [49, 0, 30], "dir": [1, 0, 0]},
  {"id": "flange_out_ring", "op": "cut", "base": "flange_out", "tools": ["bore_out"]},
  {"id": "elbow", "op": "fuse", "base": "pipe", "tools": ["flange_in_ring", "flange_out_ring"]}
 ],
 "result": "elbow"
}"#;

fn build_recipe(recipe: &Value) -> Result<kern_script::BuiltShape, KernelError> {
    let parsed = Recipe::parse(&recipe.to_string())?;
    build_result(&parsed)
}

fn build_parsed(source: &str) -> kern_script::BuiltShape {
    let parsed = Recipe::parse(source).expect("the recipe parses");
    build_result(&parsed).expect("the part is a valid closed solid")
}

fn measure_checked(recipe: &Value) -> (f64, f64) {
    let built = build_recipe(recipe).unwrap_or_else(|error| panic!("{error:?}"));
    validate(&built.shape).expect("the part is a valid closed solid");
    let mass = measure(&built.shape).expect("the part measures");
    (mass.volume, mass.area)
}

fn assert_mass(recipe: &Value, volume: f64, area: f64) {
    let (got_volume, got_area) = measure_checked(recipe);
    assert!(
        (got_volume - volume).abs() <= 1e-9 * volume,
        "volume {got_volume} vs {volume}"
    );
    assert!(
        (got_area - area).abs() <= 1e-9 * area,
        "area {got_area} vs {area}"
    );
}

fn assert_mass_equal(recipe: &Value, expected: &Value) {
    let (got_volume, got_area) = measure_checked(recipe);
    let (want_volume, want_area) = measure_checked(expected);
    assert!(
        (got_volume - want_volume).abs() <= 1e-9 * want_volume,
        "volume {got_volume} vs {want_volume}"
    );
    assert!(
        (got_area - want_area).abs() <= 1e-9 * want_area,
        "area {got_area} vs {want_area}"
    );
}

/// The audited sweep, with the circular profile at its origin and the path
/// placing it along z, through a quarter bend about y, then along x.
fn pipe_op() -> Value {
    json!({
        "id": "pipe",
        "op": "sweep",
        "profile": [[-10.0, 0, 0], {"arc_through": [0, -10.0, 0]},
                    [10.0, 0, 0], {"arc_through": [0, 10.0, 0]}],
        "holes": [[[-7.0, 0, 0], {"arc_through": [0, -7.0, 0]},
                   [7.0, 0, 0], {"arc_through": [0, 7.0, 0]}]],
        "path": [[0, 0, -20.0], [0, 0, 0],
                 {"arc_through": [8.7867965644, 0, 21.2132034356]},
                 [30.0, 0, 30.0], [50.0, 0, 30.0]]
    })
}

/// A hollow flange ring at the outlet: axis along x at [x, 0, 30].
fn flange_x(id: &str, outer: f64, bore: f64, x: f64, height: f64) -> Vec<Value> {
    let stock = format!("{id}_stock");
    let drill = format!("{id}_borer");
    vec![
        json!({"id": stock, "op": "cylinder", "radius": outer, "height": height,
               "at": [x, 0.0, 30.0], "dir": [1.0, 0, 0]}),
        json!({"id": drill, "op": "cylinder", "radius": bore, "height": height + 2.0,
               "at": [x - 1.0, 0.0, 30.0], "dir": [1.0, 0, 0]}),
        json!({"id": id, "op": "cut", "base": stock, "tools": [drill]}),
    ]
}

/// A hollow flange ring at the inlet: axis along z at [0, 0, z].
fn flange_z(id: &str, outer: f64, bore: f64, z: f64, height: f64) -> Vec<Value> {
    let stock = format!("{id}_stock");
    let drill = format!("{id}_borer");
    vec![
        json!({"id": stock, "op": "cylinder", "radius": outer, "height": height,
               "at": [0.0, 0.0, z]}),
        json!({"id": drill, "op": "cylinder", "radius": bore, "height": height + 2.0,
               "at": [0.0, 0.0, z - 1.0]}),
        json!({"id": id, "op": "cut", "base": stock, "tools": [drill]}),
    ]
}

fn pipe_with_outlet(outer: f64, bore: f64) -> Value {
    let mut ops = vec![pipe_op()];
    ops.extend(flange_x("flange_out", outer, bore, 50.0, 4.0));
    ops.push(json!({"id": "e", "op": "fuse", "base": "pipe", "tools": ["flange_out"]}));
    json!({"ops": ops, "result": "e"})
}

fn pipe_with_inlet(outer: f64, bore: f64) -> Value {
    let mut ops = vec![pipe_op()];
    ops.extend(flange_z("flange_in", outer, bore, -20.0, 4.0));
    ops.push(json!({"id": "e", "op": "fuse", "base": "pipe", "tools": ["flange_in"]}));
    json!({"ops": ops, "result": "e"})
}

fn pipe_volume() -> f64 {
    51.0 * PI * (40.0 + 15.0 * PI)
}

fn pipe_area() -> f64 {
    1462.0 * PI + 510.0 * PI * PI
}

#[test]
fn audited_pipe_elbow_flanges_attempt_two_is_exact() {
    let built = build_parsed(PIPE_ELBOW_ATTEMPT2);
    validate(&built.shape).expect("the elbow is a valid closed solid");
    let mass = measure(&built.shape).expect("the elbow measures");
    let volume = pipe_volume() + 2.0 * 351.0 * PI * 4.0 - 51.0 * PI * 4.0;
    let area = 2958.0 * PI + 510.0 * PI * PI;
    assert!(
        (mass.volume - volume).abs() <= 1e-9 * volume,
        "volume {} vs {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-9 * area,
        "area {} vs {area}",
        mass.area
    );
}

#[test]
fn outlet_flange_with_shared_bore_and_other_radii_is_exact() {
    let vpipe = pipe_volume();
    let apipe = pipe_area();

    // Same bore r7, outer radius 20: face contact at x=50, shared bore.
    assert_mass(
        &pipe_with_outlet(20.0, 7.0),
        vpipe + 351.0 * PI * 4.0,
        apipe + 816.0 * PI,
    );
    // Same bore r7, smaller outer radius 15.
    assert_mass(
        &pipe_with_outlet(15.0, 7.0),
        vpipe + 176.0 * PI * 4.0,
        apipe + 426.0 * PI,
    );
    // Different bore r5 (smaller than the pipe bore), outer radius 20.
    assert_mass(
        &pipe_with_outlet(20.0, 5.0),
        vpipe + 375.0 * PI * 4.0,
        apipe + 848.0 * PI,
    );
    // Different bore r9 (larger than the pipe bore), outer radius 20.
    assert_mass(
        &pipe_with_outlet(20.0, 9.0),
        vpipe + 319.0 * PI * 4.0,
        apipe + 832.0 * PI,
    );
}

#[test]
fn inlet_flange_and_both_ends_match_closed_form_in_every_order() {
    let vpipe = pipe_volume();
    let apipe = pipe_area();

    // Same bore r7, outer radius 20: overlaps the pipe over its 4 mm height.
    assert_mass(
        &pipe_with_inlet(20.0, 7.0),
        vpipe + 1200.0 * PI,
        apipe + 680.0 * PI,
    );
    // Smaller outer radius 15.
    assert_mass(
        &pipe_with_inlet(15.0, 7.0),
        vpipe + 500.0 * PI,
        apipe + 290.0 * PI,
    );
    // Smaller bore r5: the union is a stepped tube r5..20 for 4 mm and
    // r7..10 for the rest.
    assert_mass(
        &pipe_with_inlet(20.0, 5.0),
        vpipe + 1296.0 * PI,
        apipe + 712.0 * PI,
    );
    // Larger bore r9: the pipe fills the ring's bore over the overlap, so
    // the union is the same stepped tube r7..20/r7..10 as the r7 ring.
    assert_mass(
        &pipe_with_inlet(20.0, 9.0),
        vpipe + 1200.0 * PI,
        apipe + 680.0 * PI,
    );

    // Reversing the fuse base/tool order and fusing the rings one after the
    // other must give the same solid as the audited simultaneous fuse.
    let full_volume = pipe_volume() + 2.0 * 351.0 * PI * 4.0 - 51.0 * PI * 4.0;
    let full_area = 2958.0 * PI + 510.0 * PI * PI;

    let mut rev_base_ops = vec![];
    rev_base_ops.extend(flange_x("flange_out", 20.0, 7.0, 50.0, 4.0));
    rev_base_ops.push(pipe_op());
    rev_base_ops.extend(flange_z("flange_in", 20.0, 7.0, -20.0, 4.0));
    rev_base_ops.push(json!({
        "id": "first", "op": "fuse", "base": "flange_out", "tools": ["pipe"]
    }));
    rev_base_ops.push(json!({
        "id": "e", "op": "fuse", "base": "first", "tools": ["flange_in"]
    }));
    let rev_base = json!({"ops": rev_base_ops, "result": "e"});
    assert_mass(&rev_base, full_volume, full_area);

    let mut simultaneous_ops = vec![pipe_op()];
    simultaneous_ops.extend(flange_x("flange_out", 20.0, 7.0, 50.0, 4.0));
    simultaneous_ops.extend(flange_z("flange_in", 20.0, 7.0, -20.0, 4.0));
    simultaneous_ops.push(json!({
        "id": "e", "op": "fuse", "base": "pipe",
        "tools": ["flange_out", "flange_in"]
    }));
    let simultaneous = json!({"ops": simultaneous_ops, "result": "e"});
    assert_mass(&simultaneous, full_volume, full_area);

    assert_mass_equal(&rev_base, &simultaneous);
}

/// A straight hollow ring of outer radius `outer` and bore `bore` from `z0`
/// to `z1`, built as a sweep (so its solid class is `General` and membership
/// is answered by ray casting, as for the audited pipe).
fn swept_ring(id: &str, outer: f64, bore: f64, z0: f64, z1: f64, at: [f64; 2]) -> Value {
    json!({
        "id": id,
        "op": "sweep",
        "profile": [[-outer, 0, 0], {"arc_through": [0, -outer, 0]},
                    [outer, 0, 0], {"arc_through": [0, outer, 0]}],
        "holes": [[[-bore, 0, 0], {"arc_through": [0, -bore, 0]},
                   [bore, 0, 0], {"arc_through": [0, bore, 0]}]],
        "path": [[at[0], at[1], z0], [at[0], at[1], z1]]
    })
}

/// A hollow ring built as a cut of two cylinders (an exact solid class).
fn cut_ring(id: &str, outer: f64, bore: f64, z0: f64, z1: f64) -> Vec<Value> {
    let height = z1 - z0;
    vec![
        json!({"id": format!("{id}_outer"), "op": "cylinder", "radius": outer,
               "height": height, "at": [0.0, 0.0, z0]}),
        json!({"id": format!("{id}_inner"), "op": "cylinder", "radius": bore,
               "height": height + 2.0, "at": [0.0, 0.0, z0 - 1.0]}),
        json!({"id": id, "op": "cut", "base": format!("{id}_outer"),
               "tools": [format!("{id}_inner")]}),
    ]
}

#[test]
fn hollow_ring_pair_fuse_common_cut_match_closed_form_in_both_orders() {
    // Two rings sharing bore r7: A outside r20 spanning z 0..10, B outside
    // r12 spanning z 5..15. Their overlap is r7..12 over z 5..10.
    let va = 351.0 * PI * 10.0;
    let vb = 95.0 * PI * 10.0;
    let overlap = 95.0 * PI * 5.0;
    let union = va + vb - overlap;
    let union_area = 1432.0 * PI;
    let common_area = 380.0 * PI;
    let cut_a_area = 1292.0 * PI;

    let ring_pairs: Vec<(&str, Vec<Value>)> = vec![
        ("cut cylinders", {
            let mut ops = cut_ring("a", 20.0, 7.0, 0.0, 10.0);
            ops.extend(cut_ring("b", 12.0, 7.0, 5.0, 15.0));
            ops
        }),
        (
            "swept rings",
            vec![
                swept_ring("a", 20.0, 7.0, 0.0, 10.0, [0.0, 0.0]),
                swept_ring("b", 12.0, 7.0, 5.0, 15.0, [0.0, 0.0]),
            ],
        ),
    ];

    for (label, ops) in ring_pairs {
        let orders: [(&str, &str, &str, f64, f64); 6] = [
            ("fuse", "a", "b", union, union_area),
            ("fuse", "b", "a", union, union_area),
            ("common", "a", "b", overlap, common_area),
            ("common", "b", "a", overlap, common_area),
            ("cut", "a", "b", va - overlap, cut_a_area),
            ("cut", "b", "a", vb - overlap, common_area),
        ];
        for (kind, base, tool, volume, area) in orders {
            let mut recipe_ops = ops.clone();
            recipe_ops.push(json!({
                "id": "e", "op": kind, "base": base, "tools": [tool]
            }));
            let recipe = json!({"ops": recipe_ops, "result": "e"});
            let (got_volume, got_area) = measure_checked(&recipe);
            assert!(
                (got_volume - volume).abs() <= 1e-9 * volume,
                "{label} {kind} {base}/{tool}: volume {got_volume} vs {volume}"
            );
            assert!(
                (got_area - area).abs() <= 1e-9 * area,
                "{label} {kind} {base}/{tool}: area {got_area} vs {area}"
            );
        }
    }
}

fn next_unit(state: &mut u64) -> f64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    ((*state >> 11) as f64) / ((1_u64 << 53) as f64)
}

#[test]
fn random_swept_rings_sharing_bore_fuse_exactly_or_refuse() {
    let mut state = 0x5EED_1234_ABCD_9876_u64;
    let mut built = 0_u32;
    let mut refused = 0_u32;
    for case in 0..90 {
        let bore = 1.5 + 5.5 * next_unit(&mut state);
        let outer_a = bore + 1.5 + 11.0 * next_unit(&mut state);
        let outer_b = bore + 1.5 + 11.0 * next_unit(&mut state);
        let height_a = 1.5 + 9.0 * next_unit(&mut state);
        let height_b = 1.5 + 9.0 * next_unit(&mut state);
        let z_a = -15.0 + 30.0 * next_unit(&mut state);
        let mode = case % 6;
        let offset = match mode {
            // Coincident end faces, the audited contact pattern.
            0 => height_a,
            1 => -height_b,
            // Partial axial overlap.
            2 => (2.0 * next_unit(&mut state) - 1.0) * 0.7 * height_a.min(height_b),
            // Disjoint with a gap.
            3 => height_a + 0.5 + 3.0 * next_unit(&mut state),
            // Arbitrary offset, including containment or full overlap.
            4 => (2.0 * next_unit(&mut state) - 1.0) * height_b,
            // Identical rings.
            _ => height_a,
        };
        let z_b = z_a + offset;
        let (outer_b, height_b) = if mode == 5 {
            (outer_a, height_a)
        } else {
            (outer_b, height_b)
        };
        let shift = if case == 17 {
            [1000.0, -1000.0]
        } else {
            [
                -20.0 + 40.0 * next_unit(&mut state),
                -20.0 + 40.0 * next_unit(&mut state),
            ]
        };
        let a = swept_ring("a", outer_a, bore, z_a, z_a + height_a, shift);
        let b = swept_ring("b", outer_b, bore, z_b, z_b + height_b, shift);
        let (base, tool) = if case % 2 == 0 {
            ("a", "b")
        } else {
            ("b", "a")
        };
        let recipe = json!({
            "ops": [a, b, {"id": "e", "op": "fuse", "base": base, "tools": [tool]}],
            "result": "e"
        });
        let overlap = ((z_a + height_a).min(z_b + height_b) - z_a.max(z_b)).max(0.0);
        let expected = PI
            * ((outer_a * outer_a - bore * bore) * height_a
                + (outer_b * outer_b - bore * bore) * height_b
                - (outer_a.min(outer_b).powi(2) - bore * bore) * overlap);
        match build_recipe(&recipe) {
            Ok(built_shape) => {
                validate(&built_shape.shape)
                    .unwrap_or_else(|error| panic!("case {case}: invalid solid: {error:?}"));
                let mass = measure(&built_shape.shape)
                    .unwrap_or_else(|error| panic!("case {case}: no mass: {error:?}"));
                assert!(
                    (mass.volume - expected).abs() <= 1e-9 * expected,
                    "case {case}: volume {} vs closed form {expected} \
                     (bore {bore}, outer {outer_a}/{outer_b}, heights {height_a}/{height_b}, \
                     z {z_a}/{z_b})",
                    mass.volume
                );
                built += 1;
            }
            Err(error) => {
                // A refusal must be explicit: either the boolean engine names
                // the unsupported configuration, or validation rejects the
                // built boundary. A solid that validates is measured above.
                assert!(
                    matches!(
                        error.code,
                        ErrorCode::NotImplemented | ErrorCode::InvalidResult
                    ),
                    "case {case}: fuse refused with the wrong code: {error:?}"
                );
                refused += 1;
            }
        }
    }
    assert!(built > 0, "the randomized fuse self-check built nothing");
    assert_eq!(built + refused, 90);
}

/// Two identical tori or cones used to be kept as two surviving surfaces
/// because the surface deduplicator only knew planes, cylinders and spheres.
/// A fuse or common then returned two coincident shells and doubled the
/// volume; a flipped axis hid the same defect. These pin the exact values.
#[test]
fn identical_torus_and_cone_booleans_keep_one_shell() {
    let ring = |id: &str, dir: [f64; 3]| {
        json!({"id": id, "op": "torus", "radius1": 6.1934, "radius2": 2.3771,
               "at": [2.6082, -1.7744, 1.2972], "dir": dir})
    };
    let torus_volume = 2.0 * PI * PI * 6.1934 * 2.3771_f64.powi(2);
    let torus_area = 4.0 * PI * PI * 6.1934 * 2.3771;
    for dir in [[0.0, 0.0, 1.0], [0.0, 0.0, -1.0]] {
        for op in ["fuse", "common"] {
            let recipe = json!({
                "ops": [ring("a", [0.0, 0.0, 1.0]), ring("b", dir),
                        {"id": "t", "op": op, "base": "a", "tools": ["b"]}],
                "result": "t"
            });
            assert_mass(&recipe, torus_volume, torus_area);
        }
    }
    let cut = json!({
        "ops": [ring("a", [0.0, 0.0, 1.0]), ring("b", [0.0, 0.0, 1.0]),
                {"id": "t", "op": "cut", "base": "a", "tools": ["b"]}],
        "result": "t"
    });
    let error = build_recipe(&cut).expect_err("a ring cut by itself is empty");
    assert_eq!(error.code, ErrorCode::EmptyResult);

    let cone = |id: &str| {
        json!({"id": id, "op": "cone", "radius1": 2.0, "radius2": 1.0,
               "height": 4.0, "at": [0.0, 0.0, 0.0], "dir": [0.0, 0.0, 1.0]})
    };
    let upside_down = json!({
        "id": "b", "op": "cone", "radius1": 1.0, "radius2": 2.0,
        "height": 4.0, "at": [0.0, 0.0, 4.0], "dir": [0.0, 0.0, -1.0]
    });
    let cone_volume = PI * 4.0 * (4.0 + 2.0 + 1.0) / 3.0;
    let cone_area = PI * 3.0 * 17.0_f64.sqrt() + PI * 4.0 + PI;
    for op in ["fuse", "common"] {
        let recipe = json!({
            "ops": [cone("a"), cone("b"),
                    {"id": "t", "op": op, "base": "a", "tools": ["b"]}],
            "result": "t"
        });
        assert_mass(&recipe, cone_volume, cone_area);
        let recipe = json!({
            "ops": [cone("a"), upside_down,
                    {"id": "t", "op": op, "base": "a", "tools": ["b"]}],
            "result": "t"
        });
        assert_mass(&recipe, cone_volume, cone_area);
    }
}

/// A sphere tangent to the outer equator of a torus has no intersection curve
/// with it: the surfaces meet at one point. Treating the tangent distance as a
/// crossing used to send the boolean engine looking for a curve it cannot
/// trace and refuse the whole operation. Cutting the sphere away must return
/// the torus untouched, and their common must be empty.
#[test]
fn tangent_torus_sphere_cut_keeps_torus_and_common_is_empty() {
    let torus = json!({"id": "a", "op": "torus", "radius1": 10.0,
                       "radius2": 2.0, "at": [0.0, 0.0, 0.0],
                       "dir": [0.0, 0.0, 1.0]});
    let sphere = json!({"id": "b", "op": "sphere", "radius": 3.0,
                        "at": [15.0, 0.0, 0.0]});
    let torus_volume = 2.0 * PI * PI * 10.0 * 4.0;
    let torus_area = 4.0 * PI * PI * 10.0 * 2.0;
    let cut = json!({
        "ops": [torus.clone(), sphere.clone(),
                {"id": "t", "op": "cut", "base": "a", "tools": ["b"]}],
        "result": "t"
    });
    assert_mass(&cut, torus_volume, torus_area);
    let common = json!({
        "ops": [torus, sphere,
                {"id": "t", "op": "common", "base": "a", "tools": ["b"]}],
        "result": "t"
    });
    let error = build_recipe(&common).expect_err("a tangent sphere shares no volume");
    assert_eq!(error.code, ErrorCode::EmptyResult);
}

/// Cutting a sphere whose radius equals the cylinder radius and whose centre
/// is the cylinder's top centre leaves two closed solids that touch along the
/// equator circle. That pinched boundary used to lose the sphere faces and
/// return an invalid shape (an edge used once). The build must not return a
/// broken solid: it must either split the pinch into two valid solids or
/// refuse explicitly as not implemented.
#[test]
fn equal_radius_sphere_cylinder_pinch_is_valid_or_refused() {
    let recipe: Value = serde_json::from_str(
        r#"{"ops":[
            {"id":"a","op":"cylinder","radius":4.9012,"height":8.8642,
             "at":[-2.1221,0.9408,-2.8449],"dir":[0,0,1]},
            {"id":"b","op":"sphere","radius":4.9012,
             "at":[-2.1221,0.9408,1.5872]},
            {"id":"t","op":"cut","base":"a","tools":["b"]}],
           "result":"t"}"#,
    )
    .expect("recipe parses");
    match build_recipe(&recipe) {
        Ok(built) => {
            validate(&built.shape).expect("a returned pinch result must be valid");
            let mass = measure(&built.shape).expect("a valid result must measure");
            let expected = PI * 8.8642_f64.powi(3) / 12.0;
            assert!(
                (mass.volume - expected).abs() <= 1e-9 * expected,
                "pinch cut volume {} vs closed form {expected}",
                mass.volume
            );
        }
        Err(error) => {
            assert_eq!(
                error.code,
                ErrorCode::NotImplemented,
                "pinch refusal must be explicit, got {error:?}"
            );
            assert!(
                error.message.contains("pinches to zero width"),
                "pinch refusal should name the tangent-circle pinch: {}",
                error.message
            );
        }
    }
}

/// Tangencies between a box and a cylinder along one generator, and between
/// two cylinders along one generator, used to stop at the boundary chaining
/// step with "this solid type is not supported": the zero-volume tangent
/// sheet left a pinch walk on the cylinder face, and the walk could start a
/// chain that stole the ordinary circle pieces meeting it. These recipes pin
/// the exact masses of the full-height tangent block, the two seeded tangent
/// box/cylinder cases and a tangent cylinder pair.
#[test]
fn tangent_box_and_cylinder_booleans_keep_exact_masses() {
    let box_op = json!({"id": "a", "op": "box", "size": [1.0, 1.0, 1.0],
                        "at": [0.0, 0.0, 0.0]});
    let cylinder = json!({"id": "b", "op": "cylinder", "radius": 0.5,
                          "height": 1.0, "at": [-0.5, 0.5, 0.0],
                          "dir": [0.0, 0.0, 1.0]});
    let cylinders = 0.25 * PI;
    let cylinder_area = 1.5 * PI;
    for (op, volume, area) in [
        ("cut", 1.0, 6.0),
        ("fuse", 1.0 + cylinders, 6.0 + cylinder_area),
    ] {
        let recipe = json!({
            "ops": [box_op.clone(), cylinder.clone(),
                    {"id": "t", "op": op, "base": "a", "tools": ["b"]}],
            "result": "t"
        });
        assert_mass(&recipe, volume, area);
    }
    let common = json!({
        "ops": [box_op, cylinder,
                {"id": "t", "op": "common", "base": "a", "tools": ["b"]}],
        "result": "t"
    });
    let error = build_recipe(&common).expect_err("a tangent line has no volume");
    assert_eq!(error.code, ErrorCode::EmptyResult);

    // The tangent generator only spans the overlap of the two heights, so it
    // starts on a base rim and ends inside the box face. The cylinder also
    // reaches past the box; the fuse must still keep both full solids. The
    // reference masses are FreeCAD 1.1.4's.
    let fuse = json!({
        "ops": [
            {"id": "a", "op": "box", "size": [6.5372, 5.7509, 7.1752],
             "at": [-5.019, -5.7217, -6.2776]},
            {"id": "b", "op": "cylinder", "radius": 2.9835, "height": 7.1597,
             "at": [-8.0025, -5.7217, -2.69], "dir": [0.0, 1.0, 0.0]},
            {"id": "t", "op": "fuse", "base": "a", "tools": ["b"]}
        ],
        "result": "t"
    });
    assert_mass(&fuse, 469.96516917297475, 441.67196133742345);

    let cut = json!({
        "ops": [
            {"id": "a", "op": "box", "size": [5.5647, 6.9248, 9.0945],
             "at": [-3.0217, -5.8179, -1.9242]},
            {"id": "b", "op": "cylinder", "radius": 1.7016, "height": 4.1601,
             "at": [-4.7233, -5.8179, 2.62305], "dir": [0.0, 1.0, 0.0]},
            {"id": "t", "op": "cut", "base": "a", "tools": ["b"]}
        ],
        "result": "t"
    });
    assert_mass(&cut, 350.45141510592003, 304.24038462000004);
}

/// Two equal-height cylinders touching along a generator: the union is both
/// cylinders, the cut keeps the base, and the common is empty. The tangent
/// contact used to leave a zero-volume face group that aborted the boolean
/// with an unsupported-solid refusal.
#[test]
fn tangent_parallel_cylinders_boolean_by_the_tangent_line() {
    let cylinder = |id: &str, x: f64| {
        json!({"id": id, "op": "cylinder", "radius": 0.5, "height": 1.0,
               "at": [x, 0.0, 0.0], "dir": [0.0, 0.0, 1.0]})
    };
    let one = 0.25 * PI;
    let area = 1.5 * PI;
    let cut = json!({
        "ops": [cylinder("a", 0.0), cylinder("b", 1.0),
                {"id": "t", "op": "cut", "base": "a", "tools": ["b"]}],
        "result": "t"
    });
    assert_mass(&cut, one, area);
    let fuse = json!({
        "ops": [cylinder("a", 0.0), cylinder("b", 1.0),
                {"id": "t", "op": "fuse", "base": "a", "tools": ["b"]}],
        "result": "t"
    });
    assert_mass(&fuse, 2.0 * one, 2.0 * area);
    let common = json!({
        "ops": [cylinder("a", 0.0), cylinder("b", 1.0),
                {"id": "t", "op": "common", "base": "a", "tools": ["b"]}],
        "result": "t"
    });
    let error = build_recipe(&common).expect_err("touching cylinders share no volume");
    assert_eq!(error.code, ErrorCode::EmptyResult);
}

/// Fusing an offset cylinder with a torus keeps the outer torus band as a
/// `FaceDomain::Complement` whose removed ribbon wraps the tube seam. The
/// complement's chart seam sides used to be added with the wrong sign, so the
/// removed band was under-subtracted and both area and volume came out too
/// large. The reference masses are FreeCAD 1.1's (fuzz case `s2_0161`); the
/// kernel agrees to about one part in a million.
#[test]
fn torus_ribbon_complement_subtracts_the_offset_cylinder_band() {
    let recipe = json!({
        "ops": [
            {"id": "a", "op": "cylinder", "radius": 8.3968, "height": 11.6271,
             "at": [-1.854, -2.891, -7.49345], "dir": [0.0, 0.0, 1.0]},
            {"id": "b", "op": "sphere", "radius": 3.4481,
             "at": [-1.854, -2.891, -1.6799]},
            {"id": "c", "op": "torus", "radius1": 8.3443, "radius2": 3.7578,
             "at": [0.3014, -5.6224, -8.6967], "dir": [0.0, 0.0, 1.0]},
            {"id": "t1", "op": "fuse", "base": "c", "tools": ["a"]},
            {"id": "t2", "op": "fuse", "base": "b", "tools": ["t1"]}
        ],
        "result": "t2"
    });
    let (volume, area) = measure_checked(&recipe);
    let want_volume = 4612.89232754305;
    let want_area = 1873.2754345747567;
    assert!(
        (volume - want_volume).abs() <= 1e-5 * want_volume,
        "volume {volume} vs {want_volume}"
    );
    assert!(
        (area - want_area).abs() <= 1e-5 * want_area,
        "area {area} vs {want_area}"
    );
}

/// A cylinder and a sphere of equal radius share a tangent equator; a third
/// sphere then intersects the cylinder wall and the sphere's protruding cap.
/// The kernel's common matches independent analytic/numeric integration to
/// 1e-8 relative. FreeCAD's `removeSplitter` reference for the same triple
/// (`s2_0303`) is itself off by 2.5e-4 in volume and 2.3e-4 in area because it
/// re-approximates the merged intersection curve, so this pins the exact mass.
#[test]
fn equal_radius_sphere_and_cylinder_triple_common_matches_exact_mass() {
    let recipe = json!({
        "ops": [
            {"id": "a", "op": "cylinder", "radius": 5.596, "height": 7.9077,
             "at": [-4.42085, -1.7077, -2.8503], "dir": [1.0, 0.0, 0.0]},
            {"id": "b", "op": "sphere", "radius": 5.596,
             "at": [-0.46699999999999964, -1.7077, -2.8503]},
            {"id": "c", "op": "sphere", "radius": 3.62,
             "at": [0.7448, -7.2122, -4.577]},
            {"id": "t1", "op": "fuse", "base": "a", "tools": ["b"]},
            {"id": "t2", "op": "common", "base": "t1", "tools": ["c"]}
        ],
        "result": "t2"
    });
    let (volume, area) = measure_checked(&recipe);
    let want_volume = 77.24702621769231;
    let want_area = 102.73785165499453;
    assert!(
        (volume - want_volume).abs() <= 1e-7 * want_volume,
        "volume {volume} vs {want_volume}"
    );
    assert!(
        (area - want_area).abs() <= 1e-7 * want_area,
        "area {area} vs {want_area}"
    );
}

/// An intermediate common can be empty while the final fuse still has
/// material: the empty operand behaves as the empty set (fuse keeps the other
/// operand, cut keeps the base, common is empty and is only refused when it is
/// the recipe's result).
#[test]
fn empty_intermediate_follows_set_algebra_and_only_result_is_refused() {
    let leaves = json!([
        {"id": "a", "op": "box", "size": [2.0, 2.0, 2.0], "at": [0.0, 0.0, 0.0]},
        {"id": "b", "op": "box", "size": [2.0, 2.0, 2.0], "at": [10.0, 10.0, 10.0]},
        {"id": "c", "op": "box", "size": [3.0, 4.0, 5.0], "at": [1.0, 2.0, 3.0]}
    ]);
    let with_t1 = |extra: Value| {
        let mut ops = leaves.as_array().expect("leaf ops").clone();
        ops.push(json!({"id": "t1", "op": "common", "base": "a", "tools": ["b"]}));
        if let Some(items) = extra.as_array() {
            ops.extend(items.clone());
        }
        Value::Array(ops)
    };
    for (op, base, tools) in [
        ("fuse", "t1", json!(["c"])),
        ("fuse", "c", json!(["t1"])),
        ("cut", "c", json!(["t1"])),
    ] {
        let recipe = json!({
            "ops": with_t1(json!([
                {"id": "t2", "op": op, "base": base, "tools": tools}
            ])),
            "result": "t2"
        });
        assert_mass(&recipe, 60.0, 94.0);
    }
    let final_empty = json!({
        "ops": with_t1(json!([
            {"id": "t2", "op": "common", "base": "c", "tools": ["t1"]}
        ])),
        "result": "t2"
    });
    let error = build_recipe(&final_empty).expect_err("common with an empty tool is empty");
    assert_eq!(error.code, ErrorCode::EmptyResult);
}

/// A box cut by a sphere or a cylinder that lies fully inside it leaves a
/// cavity whose shell must be kept as a void after the single outer face
/// group is reassembled. A tiny disjoint solid fused onto a large body must
/// also be kept: its volume is far below any fraction of the body's volume,
/// yet a shell is judged against its own area and extent, not the whole part's.
#[test]
fn cavity_shell_and_tiny_disjoint_solid_are_kept() {
    let sphere: Value = serde_json::from_str(
        r#"{"ops":[{"id":"box","op":"box","size":[10,10,10],"at":[-5,-5,-5]},{"id":"ball","op":"sphere","radius":1.5,"at":[0,0,0]},{"id":"hole","op":"cut","base":"box","tools":["ball"]}],"result":"hole"}"#,
    )
    .expect("recipe JSON");
    assert_mass(
        &sphere,
        1000.0 - 4.0 / 3.0 * PI * 1.5_f64.powi(3),
        600.0 + 4.0 * PI * 1.5_f64.powi(2),
    );
    let cylinder: Value = serde_json::from_str(
        r#"{"ops":[{"id":"box","op":"box","size":[10,10,10],"at":[-5,-5,-5]},{"id":"bore","op":"cylinder","radius":1.5,"height":3,"at":[0,0,-1.5]},{"id":"hole","op":"cut","base":"box","tools":["bore"]}],"result":"hole"}"#,
    )
    .expect("recipe JSON");
    assert_mass(
        &cylinder,
        1000.0 - PI * 1.5_f64.powi(2) * 3.0,
        600.0 + 2.0 * PI * 1.5 * 3.0 + 2.0 * PI * 1.5_f64.powi(2),
    );
    let tiny: Value = serde_json::from_str(
        r#"{"ops":[{"id":"a","op":"box","size":[10,10,10],"at":[-5,-5,-5]},{"id":"b","op":"sphere","radius":0.0005,"at":[10,0,0]},{"id":"f","op":"fuse","base":"a","tools":["b"]}],"result":"f"}"#,
    )
    .expect("recipe JSON");
    let built = build_recipe(&tiny).expect("tiny disjoint sphere fuses");
    validate(&built.shape).expect("the two-solid result is valid");
    let mass = measure(&built.shape).expect("the part measures");
    let radius = 0.0005_f64;
    let volume = 1000.0 + 4.0 / 3.0 * PI * radius.powi(3);
    let area = 600.0 + 4.0 * PI * radius.powi(2);
    assert!(
        (mass.volume - volume).abs() <= 1e-9 * volume,
        "volume {} vs {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-9 * area,
        "area {} vs {area}",
        mass.area
    );
}

/// A torus and a coaxial cone whose surfaces never meet have no intersection
/// curve; fusing them leaves two separate solids, and cutting that union with
/// a box keeps only the frustum inside the box.
#[test]
fn coaxial_torus_and_cone_fuse_then_common_with_box() {
    let recipe: Value = serde_json::from_str(r#"{"ops":[{"id":"a","op":"box","size":[7.0644,8.3094,5.3605],"at":[-3.5322,-4.1547,-2.68025]},{"id":"b","op":"torus","radius1":5.0255,"radius2":1.6368,"at":[-2.234128,5.7915,0.287113],"dir":[0.0,1.0,0.0]},{"id":"c","op":"cone","radius1":2.5226,"radius2":0.0,"height":7.504,"at":[-2.234128,1.240112,0.287113],"dir":[0.0,1.0,0.0]},{"id":"t2","op":"fuse","base":"b","tools":["c"]},{"id":"t3","op":"common","base":"t2","tools":["a"]}],"result":"t3"}"#).expect("recipe JSON");
    let built = build_recipe(&recipe).expect("the torus and cone union builds");
    validate(&built.shape).expect("the result is a valid solid");
    let mass = measure(&built.shape).expect("the part measures");
    let (volume, area) = (33.48686176976779, 60.6569940790284);
    assert!(
        (mass.volume - volume).abs() <= 1e-8 * volume,
        "volume {} vs {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-8 * area,
        "area {} vs {area}",
        mass.area
    );
}

/// A torus that only grazes a box plane and a cylinder cap (cutting nothing)
/// fused with a disjoint sphere keeps both closed bodies; the volume and area
/// are exactly those of a whole torus plus a whole sphere.
#[test]
fn tangent_torus_cuts_keep_the_torus_when_fusing_a_disjoint_sphere() {
    let recipe: Value = serde_json::from_str(r#"{"ops":[{"id":"a","op":"box","size":[8.7414,7.4267,7.1401],"at":[-4.3707,-3.71335,-3.57005]},{"id":"e","op":"torus","radius1":2.8661,"radius2":0.77,"at":[-1.590377,-2.549944,4.34005],"dir":[0.0,0.0,1.0]},{"id":"f","op":"cylinder","radius":4.6887,"height":4.3252,"at":[-1.590377,-2.549944,5.11005],"dir":[0.0,0.0,1.0]},{"id":"g","op":"sphere","radius":3.0893,"at":[8.846353,-0.573132,0.223018]},{"id":"t4","op":"cut","base":"e","tools":["a"]},{"id":"t5","op":"cut","base":"t4","tools":["f"]},{"id":"t6","op":"fuse","base":"t5","tools":["g"]}],"result":"t6"}"#).expect("recipe JSON");
    let built = build_recipe(&recipe).expect("tangent torus cuts and the disjoint fuse build");
    validate(&built.shape).expect("the two-solid result is valid");
    let mass = measure(&built.shape).expect("the part measures");
    let (major, minor, radius) = (2.8661_f64, 0.77_f64, 3.0893_f64);
    let volume = 2.0 * PI.powi(2) * major * minor.powi(2) + 4.0 / 3.0 * PI * radius.powi(3);
    let area = 4.0 * PI.powi(2) * major * minor + 4.0 * PI * radius.powi(2);
    assert!(
        (mass.volume - volume).abs() <= 1e-9 * volume,
        "volume {} vs {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-9 * area,
        "area {} vs {area}",
        mass.area
    );
}

/// A tangent sphere common with a box is empty; cutting and fusing that empty
/// intermediate still builds the later union of a large torus and box.
#[test]
fn empty_tangent_common_keeps_later_torus_union() {
    let recipe: Value = serde_json::from_str(r#"{"ops":[{"id":"a","op":"box","size":[65.3079,57.6694,107.3474],"at":[-32.65395,-28.8347,-53.6737]},{"id":"b","op":"sphere","radius":0.0252,"at":[-32.67915,-17.138576,-18.339489]},{"id":"t1","op":"common","base":"a","tools":["b"]},{"id":"d","op":"torus","radius1":38.1254,"radius2":14.0996,"at":[7.416857,16.076116,67.7733],"dir":[0.0,0.0,1.0]},{"id":"e","op":"box","size":[65.3079,57.6694,107.3474],"at":[-32.65395,-28.8347,-53.6737]},{"id":"t3","op":"fuse","base":"t1","tools":["d"]},{"id":"t4","op":"fuse","base":"t3","tools":["e"]}],"result":"t4"}"#).expect("recipe JSON");
    let built = build_recipe(&recipe).expect("the union builds through an empty intermediate");
    validate(&built.shape).expect("the union is a valid solid");
    let mass = measure(&built.shape).expect("the part measures");
    let (volume, area) = (553908.0187941608, 55156.85911409266);
    assert!(
        (mass.volume - volume).abs() <= 1e-9 * volume,
        "volume {} vs {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-9 * area,
        "area {} vs {area}",
        mass.area
    );
}

/// A torus fused with a parallel cylinder has its kept region on the far band
/// of the torus stored as a complement of the inner ribbon; validation samples
/// that complement on the periodic torus chart.
#[test]
fn torus_complement_domain_validates_after_cylinder_fuse_and_box_cut() {
    let recipe: Value = serde_json::from_str(r#"{"ops":[{"id":"e","op":"cylinder","radius":2.6203,"height":4.6502,"at":[0.0,1.351516,0.0],"dir":[0.0,1.0,0.0]},{"id":"f","op":"torus","radius1":2.9091,"radius2":0.9365,"at":[-0.423434,3.10665,-3.986705],"dir":[0.0,1.0,0.0]},{"id":"g","op":"box","size":[6.1593,4.3174,3.1614],"at":[-3.07965,-2.1587,-1.2177]},{"id":"u","op":"fuse","base":"e","tools":["f"]},{"id":"v","op":"cut","base":"u","tools":["g"]}],"result":"v"}"#).expect("recipe JSON");
    let built = build_recipe(&recipe).expect("the torus blend builds");
    validate(&built.shape).expect("the complement torus face is valid");
    let mass = measure(&built.shape).expect("the part measures");
    let (volume, area) = (127.15392902821583, 199.29638649398564);
    assert!(
        (mass.volume - volume).abs() <= 1e-5 * volume,
        "volume {} vs {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-5 * area,
        "area {} vs {area}",
        mass.area
    );
}

/// A sphere cap clipped by a box slab and intersected with a second sphere
/// winds around the chart pole and crosses some meridians three times. The
/// cut meridian is chosen where the winding loop crosses exactly once, so the
/// boundary becomes a simple trimmed region with the real winding wire.
#[test]
fn sphere_boundary_winding_around_a_pole_with_holes_is_valid() {
    let recipe: Value = serde_json::from_str(r#"{"ops":[{"id":"a","op":"sphere","radius":1.8727,"at":[0.0,0.0,0.0]},{"id":"b","op":"cylinder","radius":3.0427,"height":4.1136,"at":[0.0,1.8727,0.0],"dir":[0.0,1.0,0.0]},{"id":"c","op":"box","size":[2.2361,6.4153,5.8611],"at":[-1.11805,-4.5426,-2.93055]},{"id":"d","op":"sphere","radius":1.9027,"at":[0.0,3.119006,0.0]},{"id":"g","op":"sphere","radius":3.984,"at":[0.0,3.119006,0.95135]},{"id":"u","op":"fuse","base":"a","tools":["b"]},{"id":"v","op":"common","base":"u","tools":["c"]},{"id":"w","op":"fuse","base":"v","tools":["d"]},{"id":"t","op":"common","base":"w","tools":["g"]}],"result":"t"}"#).expect("recipe JSON");
    let built = build_recipe(&recipe).expect("the winding sphere recipe builds");
    validate(&built.shape).expect("the winding sphere result is a valid solid");
    let mass = measure(&built.shape).expect("the part measures");
    // FreeCAD returns a null shape for the full recipe; the kernel's exact
    // surface integral fixes the volume and area of this minimal form.
    assert!(
        (mass.volume - 42.71158698068852).abs() <= 1e-9 * 42.71158698068852,
        "volume {}",
        mass.volume
    );
    assert!(
        (mass.area - 70.14065771361865).abs() <= 1e-9 * 70.14065771361865,
        "area {}",
        mass.area
    );
}

/// A cone whose axis crosses a torus tube off the torus's axis has no
/// closed-form intersection circles; the general tracer walks the loop and
/// the cut matches FreeCAD (1722.3170059334727 / 1198.7520225593616, 3.6e-7
/// relative) to the kernel's exact integral.
#[test]
fn off_axis_torus_and_cone_cut_builds_from_the_traced_loop() {
    let recipe = json!({
        "ops": [
            {"id": "a", "op": "torus", "radius1": 10.0, "radius2": 3.0,
             "at": [0.0, 0.0, 0.0], "dir": [0.0, 0.0, 1.0]},
            {"id": "b", "op": "cone", "radius1": 2.0, "radius2": 6.0, "height": 8.0,
             "at": [10.0, 0.0, 0.0], "dir": [1.0, 0.0, 0.0]},
            {"id": "t1", "op": "cut", "base": "a", "tools": ["b"]}
        ],
        "result": "t1"
    });
    assert_mass(&recipe, 1722.3176330072645, 1198.752142168586);
}

/// A sphere off the torus axis crosses the tube in a traced curve. Cutting,
/// fusing and intersecting it all build exact solids: FreeCAD's refined
/// shapes agree to 3.8e-5 or better (cut 1680.5716352464897 /
/// 1226.5121333235948, fuse 1793.6690225365567 / 1193.9443171514756,
/// common 95.89211477026008 / 103.4708666537682).
#[test]
fn off_axis_torus_and_sphere_booleans_build_from_the_traced_loop() {
    let torus = json!({"id": "a", "op": "torus", "radius1": 10.0, "radius2": 3.0,
                       "at": [0.0, 0.0, 0.0], "dir": [0.0, 0.0, 1.0]});
    let sphere = json!({"id": "b", "op": "sphere", "radius": 3.0, "at": [11.0, 0.0, 0.0]});
    let operation = |op: &str| {
        json!({"ops": [torus.clone(), sphere.clone(),
                       {"id": "t1", "op": op, "base": "a", "tools": ["b"]}],
               "result": "t1"})
    };
    assert_mass(&operation("cut"), 1680.6360541008246, 1226.5481957854138);
    assert_mass(&operation("fuse"), 1793.7333896292291, 1193.9785090938599);
    assert_mass(&operation("common"), 95.89273810962098, 103.47135456609738);
}

/// Two tori on different axes meet in a traced space curve; the common of
/// fuzz case `s2_0394` builds and matches FreeCAD 11.412887647159264 /
/// 36.29106017053718 to 6.2e-6 relative.
#[test]
fn tilted_torus_common_builds_from_the_traced_loop() {
    let recipe: Value = serde_json::from_str(r#"{"ops": [{"id": "a", "op": "torus", "radius1": 6.0024, "radius2": 1.5987, "at": [2.0178, 2.2987, 1.281], "dir": [0.136708, -0.40682, -0.903221]}, {"id": "b", "op": "torus", "radius1": 7.9262, "radius2": 2.4889, "at": [-4.0136, -1.093, -3.8597], "dir": [0.0, 0.0, 1.0]}, {"id": "t1", "op": "common", "base": "b", "tools": ["a"]}], "result": "t1"}"#).expect("recipe JSON");
    assert_mass(&recipe, 11.412817496868803, 36.29096973108534);
}

/// A traced torus intersection that winds across the torus chart seam is
/// still refused as NOT_IMPLEMENTED, never written as a wrong solid.
#[test]
fn off_axis_torus_cone_winding_seam_is_refused() {
    let recipe = json!({
        "ops": [
            {"id": "a", "op": "torus", "radius1": 10.0, "radius2": 3.0,
             "at": [0.0, 0.0, 0.0], "dir": [0.0, 0.0, 1.0]},
            {"id": "b", "op": "cone", "radius1": 2.0, "radius2": 8.0, "height": 10.0,
             "at": [6.0, 0.0, -5.0], "dir": [0.0, 0.0, 1.0]},
            {"id": "t1", "op": "cut", "base": "a", "tools": ["b"]}
        ],
        "result": "t1"
    });
    let error = build_recipe(&recipe).expect_err("a winding seam loop is refused");
    assert_eq!(error.code, ErrorCode::NotImplemented);
    assert!(
        error.message.contains("winds around the torus"),
        "unexpected refusal: {}",
        error.message
    );
}
