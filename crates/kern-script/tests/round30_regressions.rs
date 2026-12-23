//! Regression tests for worker 6 round 30 kernel bugs.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{ErrorCode, Recipe, build_result};
use kern_topo::{measure, validate};

fn build(recipe: &str) -> kern_script::BuiltShape {
    let parsed = Recipe::parse(recipe).expect("recipe parses");
    build_result(&parsed).expect("recipe builds")
}

fn close(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1.0),
        "{what}: {actual} vs {expected}"
    );
}

const R05_TORUS_TOUCHES_BOX_CUT: &str = r#"{
 "ops": [
  {"id": "box", "op": "box", "size": [40, 40, 10], "at": [0.0, 0.0, 0.0]},
  {"id": "ring", "op": "torus", "radius1": 15, "radius2": 5, "at": [20, 20, 5]},
  {"id": "part", "op": "cut", "base": "box", "tools": ["ring"]}
 ],
 "result": "part"
}"#;

const R02_BOX_MINUS_INSCRIBED_CYLINDER: &str = r#"{
 "ops": [
  {"id": "box", "op": "box", "size": [20, 20, 10], "at": [0.0, 0.0, 0.0]},
  {"id": "post", "op": "cylinder", "radius": 10, "height": 10, "at": [10, 10, 0]},
  {"id": "part", "op": "cut", "base": "box", "tools": ["post"]}
 ],
 "result": "part"
}"#;

const R03_NEAR_IDENTICAL_CYLINDER_CUT: &str = r#"{
 "ops": [
  {"id": "a", "op": "cylinder", "radius": 10, "height": 20, "at": [0.0, 0.0, 0.0]},
  {"id": "b", "op": "cylinder", "radius": 10, "height": 22, "at": [1e-06, 0, -1]},
  {"id": "part", "op": "cut", "base": "a", "tools": ["b"]}
 ],
 "result": "part"
}"#;

const R04_TORUS_INSIDE_CYLINDER_FUSE: &str = r#"{
 "ops": [
  {"id": "can", "op": "cylinder", "radius": 13, "height": 10, "at": [0, 0, -5]},
  {"id": "ring", "op": "torus", "radius1": 10, "radius2": 3, "at": [0, 0, 0]},
  {"id": "part", "op": "fuse", "base": "can", "tools": ["ring"]}
 ],
 "result": "part"
}"#;

const R17_TORUS_TOUCHES_HOLE_WALL_FUSE: &str = r#"{
 "ops": [
  {"id": "plate", "op": "box", "size": [40, 40, 10], "at": [-20, -20, -5]},
  {"id": "bore", "op": "cylinder", "radius": 13, "height": 20, "at": [0, 0, -10]},
  {"id": "pierced", "op": "cut", "base": "plate", "tools": ["bore"]},
  {"id": "ring", "op": "torus", "radius1": 10, "radius2": 3, "at": [0, 0, 0]},
  {"id": "part", "op": "fuse", "base": "pierced", "tools": ["ring"]}
 ],
 "result": "part"
}"#;

const R18_TORUS_TOUCHES_BOX_FUSE: &str = r#"{
 "ops": [
  {"id": "box", "op": "box", "size": [40, 40, 10], "at": [0.0, 0.0, 0.0]},
  {"id": "ring", "op": "torus", "radius1": 15, "radius2": 5, "at": [20, 20, 5]},
  {"id": "part", "op": "fuse", "base": "box", "tools": ["ring"]}
 ],
 "result": "part"
}"#;

const R14_CYL_TANGENT_BOX_FUSE: &str = r#"{
 "ops": [
  {"id": "box", "op": "box", "size": [40, 30, 10], "at": [0.0, 0.0, 0.0]},
  {"id": "pin", "op": "cylinder", "radius": 5, "height": 10, "at": [45, 15, 0]},
  {"id": "part", "op": "fuse", "base": "box", "tools": ["pin"]}
 ],
 "result": "part"
}"#;

const R15_CYL_TANGENT_TOP_FUSE: &str = r#"{
 "ops": [
  {"id": "box", "op": "box", "size": [40, 20, 10], "at": [0, 0, 0]},
  {"id": "rod", "op": "cylinder", "radius": 5, "height": 20, "at": [20, 0, 15], "dir": [0, 1, 0]},
  {"id": "part", "op": "fuse", "base": "box", "tools": ["rod"]}
 ],
 "result": "part"
}"#;

const R06_SHELL_BOSS_CUT: &str = r#"{
 "ops": [
  {"id": "box", "op": "box", "size": [40, 30, 10], "at": [0, 0, 0]},
  {"id": "shell", "op": "shell", "base": "box", "thickness": 2.0, "open_faces": [{"near": [20, 15, 10]}]},
  {"id": "boss", "op": "cylinder", "radius": 5, "height": 12, "at": [45, 15, 0]},
  {"id": "fused", "op": "fuse", "base": "shell", "tools": ["boss"]},
  {"id": "drill", "op": "cylinder", "radius": 2.5, "height": 20, "at": [45, 15, -1]},
  {"id": "part", "op": "cut", "base": "fused", "tools": ["drill"]}
 ],
 "result": "part"
}"#;

const R08_ALL_EDGES_FILLET_TOO_LARGE: &str = r#"{
 "ops": [
  {"id": "box", "op": "box", "size": [20, 20, 20], "at": [0, 0, 0]},
  {"id": "part", "op": "fillet", "base": "box", "radius": 10.0, "edges": [{"all_edges": true}]}
 ],
 "result": "part"
}"#;

const R13_THIN_BOX: &str = r#"{
 "ops": [{"id": "plate", "op": "box", "size": [1e-06, 20, 10], "at": [0, 0, 0]}],
 "result": "plate"
}"#;

#[test]
fn r05_torus_touching_box_cut_is_two_solids() {
    let built = build(R05_TORUS_TOUCHES_BOX_CUT);
    let shape = &built.shape;
    validate(shape).expect("r05 is valid");
    let mass = measure(shape).expect("r05 measures");
    assert_eq!(shape.solids().len(), 2, "the inner column and the corners");
    assert_eq!(shape.faces().len(), 10);
    let volume = 16000.0 - 2.0 * std::f64::consts::PI * std::f64::consts::PI * 15.0 * 25.0;
    let area = 4800.0 + 4.0 * std::f64::consts::PI * std::f64::consts::PI * 15.0 * 5.0;
    close(mass.volume, volume, 1e-11, "r05 volume");
    close(mass.area, area, 1e-11, "r05 area");
}

#[test]
fn r04_r17_r18_tangent_torus_fuses() {
    let r04 = build(R04_TORUS_INSIDE_CYLINDER_FUSE);
    validate(&r04.shape).expect("r04 valid");
    let mass = measure(&r04.shape).expect("r04 measures");
    assert_eq!(r04.shape.solids().len(), 1);
    assert_eq!(r04.shape.faces().len(), 3);
    close(
        mass.volume,
        1690.0 * std::f64::consts::PI,
        1e-11,
        "r04 volume",
    );
    close(mass.area, 598.0 * std::f64::consts::PI, 1e-11, "r04 area");

    let r17 = build(R17_TORUS_TOUCHES_HOLE_WALL_FUSE);
    validate(&r17.shape).expect("r17 valid");
    let mass = measure(&r17.shape).expect("r17 measures");
    assert_eq!(r17.shape.solids().len(), 2);
    assert_eq!(r17.shape.faces().len(), 8);
    close(mass.volume, 12467.2372, 1e-6, "r17 volume");
    close(mass.area, 5739.3083, 1e-6, "r17 area");

    let r18 = build(R18_TORUS_TOUCHES_BOX_FUSE);
    validate(&r18.shape).expect("r18 valid");
    let mass = measure(&r18.shape).expect("r18 measures");
    assert_eq!(r18.shape.solids().len(), 1);
    assert_eq!(r18.shape.faces().len(), 6);
    close(mass.volume, 16000.0, 1e-11, "r18 volume");
    close(mass.area, 4800.0, 1e-11, "r18 area");
}

#[test]
fn r02_r14_r15_tangent_fuses_keep_both_solids() {
    let r02 = build(R02_BOX_MINUS_INSCRIBED_CYLINDER);
    validate(&r02.shape).expect("r02 valid");
    let mass = measure(&r02.shape).expect("r02 measures");
    assert_eq!(r02.shape.solids().len(), 4);
    assert_eq!(r02.shape.faces().len(), 20);
    close(mass.volume, 858.4073464102075, 1e-11, "r02 volume");
    close(mass.area, 1600.0, 1e-11, "r02 area");

    let r14 = build(R14_CYL_TANGENT_BOX_FUSE);
    validate(&r14.shape).expect("r14 valid");
    let mass = measure(&r14.shape).expect("r14 measures");
    assert_eq!(r14.shape.solids().len(), 2);
    close(
        mass.volume,
        12000.0 + 250.0 * std::f64::consts::PI,
        1e-11,
        "r14 volume",
    );
    close(
        mass.area,
        3800.0 + 150.0 * std::f64::consts::PI,
        1e-11,
        "r14 area",
    );

    let r15 = build(R15_CYL_TANGENT_TOP_FUSE);
    validate(&r15.shape).expect("r15 valid");
    let mass = measure(&r15.shape).expect("r15 measures");
    assert_eq!(r15.shape.solids().len(), 2);
    close(
        mass.volume,
        8000.0 + 500.0 * std::f64::consts::PI,
        1e-11,
        "r15 volume",
    );
    close(
        mass.area,
        2800.0 + 250.0 * std::f64::consts::PI,
        1e-11,
        "r15 area",
    );
}

#[test]
fn r06_cut_of_multi_solid_shell_keeps_both_solids() {
    let built = build(R06_SHELL_BOSS_CUT);
    validate(&built.shape).expect("r06 valid");
    let mass = measure(&built.shape).expect("r06 measures");
    assert_eq!(built.shape.solids().len(), 2);
    assert_eq!(built.shape.faces().len(), 15);
    close(mass.volume, 5218.858347057705, 1e-11, "r06 volume");
    close(mass.area, 5475.29640215578, 1e-11, "r06 area");
}

#[test]
fn r03_sliver_builds_and_meshes_without_losing_the_lens() {
    let built = build(R03_NEAR_IDENTICAL_CYLINDER_CUT);
    validate(&built.shape).expect("r03 valid");
    assert_eq!(built.shape.solids().len(), 1);
    assert_eq!(built.shape.faces().len(), 4);
    let mass = measure(&built.shape).expect("r03 measures");
    close(mass.volume, 0.0004, 1e-8, "r03 volume");
    close(mass.area, 400.0 * std::f64::consts::PI, 1e-6, "r03 area");
    // The sliver is a millionth of a radius wide, far below the 0.05
    // deflection, so the volume target is what refines the chords onto it.
    let options = kern_mesh::MeshOptions {
        volume_tolerance: Some(1e-3),
        ..kern_mesh::MeshOptions::new(0.05)
    };
    let mesh = kern_mesh::mesh_with_options(&built.shape, &options).expect("r03 meshes");
    assert!(!mesh.triangles().is_empty());
    close(mesh.volume(), 0.0004, 1e-3, "r03 mesh volume");
}

#[test]
fn r13_thin_box_meshes() {
    let built = build(R13_THIN_BOX);
    validate(&built.shape).expect("r13 valid");
    let mesh = kern_mesh::mesh(&built.shape, 0.05).expect("r13 thin box meshes");
    assert!(!mesh.triangles().is_empty());
    close(mesh.volume(), 0.0002, 1e-9, "r13 mesh volume");
}

#[test]
fn r08_all_edges_fillet_too_large_names_the_size_not_a_selector() {
    let parsed = Recipe::parse(R08_ALL_EDGES_FILLET_TOO_LARGE).expect("r08 parses");
    let error = build_result(&parsed).expect_err("r08 radius cannot fit");
    assert_eq!(error.code, ErrorCode::FilletTooLarge);
    assert_eq!(error.op, "part");
    assert!(
        error
            .message
            .contains("too large for the faces beside the edge"),
        "unexpected message: {}",
        error.message
    );
}

#[test]
fn sphere_fuse_near_offsets_are_exact_or_refused() {
    let sphere = 4000.0 * std::f64::consts::PI / 3.0;
    // Union of two equal spheres radius 10 with centres `offset` apart: twice
    // one sphere minus the lens pi (4r + d)(2r - d)^2 / 12. This catches the
    // double-volume failure where the crossing was treated as a pinch and both
    // whole sphere faces were kept (offsets 2.5e-8..2e-6).
    let union = |offset: f64| {
        let r = 10.0_f64;
        let lens = std::f64::consts::PI * (4.0 * r + offset) * (2.0 * r - offset).powi(2) / 12.0;
        2.0 * sphere - lens
    };
    for offset in [
        5e-10_f64, 1e-8, 2e-8, 2.5e-8, 1e-7, 1e-6, 2e-6, 1e-5, 1e-12, 1e-13, 0.0,
    ] {
        let recipe = format!(
            r#"{{"ops":[
                {{"id":"a","op":"sphere","radius":10,"at":[0,0,0]}},
                {{"id":"b","op":"sphere","radius":10,"at":[{offset:e},0,0]}},
                {{"id":"part","op":"fuse","base":"a","tools":["b"]}}
            ],"result":"part"}}"#
        );
        let built = build(&recipe);
        validate(&built.shape).expect("sphere fuse valid");
        assert_eq!(built.shape.solids().len(), 1, "offset {offset:e}");
        let mass = measure(&built.shape).expect("sphere fuse measures");
        close(
            mass.volume,
            union(offset),
            1e-10,
            &format!("sphere fuse volume at offset {offset:e}"),
        );
    }
    for offset in [2e-10_f64, 1e-11, 2e-12] {
        let recipe = format!(
            r#"{{"ops":[
                {{"id":"a","op":"sphere","radius":10,"at":[0,0,0]}},
                {{"id":"b","op":"sphere","radius":10,"at":[{offset:e},0,0]}},
                {{"id":"part","op":"fuse","base":"a","tools":["b"]}}
            ],"result":"part"}}"#
        );
        let parsed = Recipe::parse(&recipe).expect("sphere fuse parses");
        let error = build_result(&parsed).expect_err("near-coincident spheres refuse");
        assert_eq!(
            error.code,
            ErrorCode::NotImplemented,
            "offset {offset:e}: {}",
            error.message
        );
        assert!(
            error.message.contains("make them concentric"),
            "offset {offset:e}: {}",
            error.message
        );
        assert!(
            !error.message.contains("centres coincide"),
            "offset {offset:e}: {}",
            error.message
        );
    }
}

#[test]
fn multi_solid_box_results_keep_one_copy_per_piece_under_a_later_boolean() {
    // Fuses of disjoint boxes build several solids. Each solid used to copy
    // the whole fused class, so a following cut or common over the multi-solid
    // base took the distributive path, rebuilt the whole fused class for every
    // extracted piece, and returned every piece once per solid: exactly double
    // the volume and area, and doubled solids in STEP. These four fuzz recipes
    // were the museum value regressions (round 30 commit 67c3bc0c).
    let cases: [(&str, f64, usize); 4] = [
        (
            r#"{"ops": [
                {"id": "a", "op": "box", "size": [5.1064, 7.1996, 7.9133], "at": [-0.9149, -4.8055, -1.8593]},
                {"id": "b", "op": "box", "size": [7.2235, 3.2045, 3.4512], "at": [-1.9411, 2.3941, 6.054]},
                {"id": "c", "op": "box", "size": [2.1609, 1.4444, 1.6357], "at": [2.616949, 2.536895, 7.163082]},
                {"id": "t1", "op": "fuse", "base": "b", "tools": ["a"]},
                {"id": "t2", "op": "common", "base": "t1", "tools": ["c"]}
            ], "result": "t2"}"#,
            5.105353317371997,
            1,
        ),
        (
            r#"{"ops": [
                {"id": "a", "op": "box", "size": [10.5141, 12.8814, 13.5122], "at": [-4.9717, -6.5153, -3.7891]},
                {"id": "b", "op": "box", "size": [4.965, 5.0574, 4.1232], "at": [-4.8766, -1.9234, 4.7583]},
                {"id": "c", "op": "box", "size": [3.3117, 7.8319, 4.5593], "at": [5.5424, -3.9906, 0.6874]},
                {"id": "t1", "op": "fuse", "base": "b", "tools": ["c"]},
                {"id": "t2", "op": "cut", "base": "t1", "tools": ["a"]}
            ], "result": "t2"}"#,
            118.25412289653897,
            1,
        ),
        (
            r#"{"ops": [
                {"id": "a", "op": "cone", "radius1": 2.1014, "radius2": 1.5016, "height": 5.6248, "at": [-0.393095, 2.48696, -1.253037], "dir": [0.139772, -0.884284, 0.44554]},
                {"id": "b", "op": "cylinder", "radius": 2.3381, "height": 4.6426, "at": [-5.075543, 5.111898, -5.211165], "dir": [0.57024, -0.543723, 0.615785]},
                {"id": "c", "op": "sphere", "radius": 1.3398, "at": [-6.408162, 1.315686, -3.559413]},
                {"id": "d", "op": "box", "size": [5.8825, 2.009, 2.2742], "at": [-6.693095, 2.845254, -4.918843]},
                {"id": "e", "op": "box", "size": [6.8735, 6.2722, 2.4306], "at": [-3.43675, -3.1361, -1.2153]},
                {"id": "f", "op": "box", "size": [5.165, 4.1465, 4.9727], "at": [-9.542818, -0.212079, -5.724172]},
                {"id": "g", "op": "box", "size": [4.0713, 5.2396, 6.6266], "at": [0.109941, -3.809194, -7.485437]},
                {"id": "t1", "op": "common", "base": "a", "tools": ["b"]},
                {"id": "t2", "op": "cut", "base": "t1", "tools": ["c"]},
                {"id": "t3", "op": "fuse", "base": "t2", "tools": ["d"]},
                {"id": "t4", "op": "fuse", "base": "t3", "tools": ["e"]},
                {"id": "t5", "op": "common", "base": "t4", "tools": ["f"]},
                {"id": "t6", "op": "cut", "base": "t5", "tools": ["g"]}
            ], "result": "t6"}"#,
            5.734903138545813,
            1,
        ),
        (
            r#"{"ops": [
                {"id": "a", "op": "cylinder", "radius": 3.5239, "height": 5.5914, "at": [-2.005677, -1.940713, 0.163789], "dir": [0.717415, 0.694178, -0.058586]},
                {"id": "b", "op": "cylinder", "radius": 2.8147, "height": 6.601, "at": [2.005678, 1.940715, -0.163789], "dir": [0.7174151085789914, 0.6941781050621286, -0.058586008866846645]},
                {"id": "c", "op": "box", "size": [8.0533, 7.6151, 6.3222], "at": [-8.869249, -2.589545, 2.775174]},
                {"id": "d", "op": "box", "size": [4.0706, 4.1145, 8.241], "at": [4.133213, 8.416265, -3.40028]},
                {"id": "e", "op": "cylinder", "radius": 2.8147, "height": 6.601, "at": [2.005678, 1.940715, -0.163789], "dir": [0.7174151085789914, 0.6941781050621286, -0.058586008866846645]},
                {"id": "t1", "op": "common", "base": "a", "tools": ["b"]},
                {"id": "t2", "op": "fuse", "base": "t1", "tools": ["c"]},
                {"id": "t3", "op": "fuse", "base": "t2", "tools": ["d"]},
                {"id": "t4", "op": "cut", "base": "t3", "tools": ["e"]}
            ], "result": "t4"}"#,
            525.7247904954156,
            2,
        ),
    ];
    for (index, (recipe, expected_volume, expected_solids)) in cases.into_iter().enumerate() {
        let built = build(recipe);
        validate(&built.shape).expect("multi-solid boolean result is valid");
        assert_eq!(
            built.shape.solids().len(),
            expected_solids,
            "case {index}: solid count"
        );
        let mass = measure(&built.shape).expect("multi-solid boolean result measures");
        close(
            mass.volume,
            expected_volume,
            1e-9,
            &format!("case {index} volume"),
        );
    }
}
