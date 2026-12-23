//! Round-30 mesh regressions:
//! * thin plates (1e-6 mm and 2e-6 mm thick) used to collapse their boundary
//!   vertices in the mesher's position weld and fail at every deflection;
//! * the 1e-6 mm cylinder sliver from `n09` has a closed solid whose coarse
//!   mesh is far thicker than its lens; the matching arc sampling from `main`
//!   closes its volume target instead of drifting out of phase, while the
//!   volume guard still stops a refinement that cannot close an undershoot;
//! * the default chord tolerance is 0.05 mm at printer scale but follows the
//!   part size for 0.01 mm and 10 m parts.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use kern_script::{Recipe, build_result, default_deflection, stl_options};
use kern_topo::measure;

fn build(source: &str) -> kern_script::BuiltShape {
    let recipe = Recipe::parse(source).expect("the test recipe parses");
    build_result(&recipe).expect("the test recipe builds a valid solid")
}

fn assert_closed_and_oriented(mesh: &kern_mesh::TriangleMesh) {
    let mut directed: BTreeMap<(u32, u32), i32> = BTreeMap::new();
    for [a, b, c] in mesh.triangles() {
        for edge in [(*a, *b), (*b, *c), (*c, *a)] {
            *directed.entry(edge).or_insert(0) += 1;
        }
    }
    for (&(a, b), &count) in &directed {
        assert_eq!(count, 1, "directed edge {a}->{b} is used {count} times");
        assert_eq!(
            directed.get(&(b, a)),
            Some(&1),
            "the opposite of directed edge {a}->{b} is missing"
        );
    }
}

const THIN_BOX_1E6: &str = r#"{
 "ops": [{"id": "plate", "op": "box", "size": [1e-6, 20, 10], "at": [0, 0, 0]}],
 "result": "plate"
}"#;

const THIN_BOX_2E6: &str = r#"{
 "ops": [{"id": "plate", "op": "box", "size": [2e-6, 20, 10], "at": [0, 0, 0]}],
 "result": "plate"
}"#;

const BOXES_CUT_1E6: &str = r#"{
 "ops": [
  {"id": "a", "op": "box", "size": [20, 20, 10], "at": [0, 0, 0]},
  {"id": "b", "op": "box", "size": [20, 20, 10], "at": [1e-6, 0, 0]},
  {"id": "part", "op": "cut", "base": "a", "tools": ["b"]}
 ],
 "result": "part"
}"#;

#[test]
fn thin_plates_mesh_with_their_full_thickness() {
    for (source, thickness) in [
        (THIN_BOX_1E6, 1e-6),
        (THIN_BOX_2E6, 2e-6),
        (BOXES_CUT_1E6, 1e-6),
    ] {
        let built = build(source);
        let exact = measure(&built.shape).expect("the plate measures");
        let expected = thickness * 20.0 * 10.0;
        assert!(
            (exact.volume - expected).abs() <= 1e-9 * expected,
            "exact volume {} vs {expected}",
            exact.volume
        );
        for deflection in [0.05, 1e-7] {
            let options = stl_options(&built.shape, Some(deflection), None, None);
            let mesh =
                kern_mesh::mesh_with_options(&built.shape, &options).unwrap_or_else(|error| {
                    panic!("thin plate does not mesh at {deflection}: {error}")
                });
            assert_closed_and_oriented(&mesh);
            assert_eq!(mesh.triangles().len(), 12, "a sharp plate is 12 triangles");
            assert_eq!(
                mesh.vertices().len(),
                8,
                "the two faces keep their own vertices"
            );
            assert!(
                (mesh.volume() - expected).abs() <= 1e-9 * expected,
                "mesh volume {} vs {expected}",
                mesh.volume()
            );
        }
    }
}

const CYLINDER_SLIVER: &str = r#"{
 "ops": [
  {"id": "a", "op": "cylinder", "radius": 10, "height": 20, "at": [0, 0, 0]},
  {"id": "b", "op": "cylinder", "radius": 10, "height": 22, "at": [1e-6, 0, -1]},
  {"id": "part", "op": "cut", "base": "a", "tools": ["b"]}
 ],
 "result": "part"
}"#;

#[test]
fn the_cylinder_sliver_refines_its_volume_guard_to_the_exact_lens() {
    let built = build(CYLINDER_SLIVER);
    let exact = measure(&built.shape).expect("the sliver measures");
    let options = stl_options(&built.shape, Some(0.05), None, None);
    let mesh = kern_mesh::mesh_with_options(&built.shape, &options)
        .expect("the sliver mesh closes its volume gap");
    assert_closed_and_oriented(&mesh);
    assert!(
        (mesh.volume() - exact.volume).abs() <= 1e-3 * exact.volume.abs(),
        "mesh volume {} vs exact {}",
        mesh.volume(),
        exact.volume
    );
}

const MICRO_CUBE: &str = r#"{
 "ops": [{"id": "part", "op": "box", "size": [0.01, 0.01, 0.01], "at": [0, 0, 0]}],
 "result": "part"
}"#;

const MICRO_SPHERE: &str = r#"{
 "ops": [{"id": "part", "op": "sphere", "radius": 0.001, "at": [0, 0, 0]}],
 "result": "part"
}"#;

const NORMAL_SPHERE: &str = r#"{
 "ops": [{"id": "part", "op": "sphere", "radius": 10, "at": [0, 0, 0]}],
 "result": "part"
}"#;

const MACRO_BOX: &str = r#"{
 "ops": [{"id": "part", "op": "box", "size": [10000, 1000, 100], "at": [0, 0, 0]}],
 "result": "part"
}"#;

const MACRO_TUBE: &str = r#"{
 "ops": [
  {"id": "a", "op": "cylinder", "radius": 100, "height": 10000, "at": [0, 0, 0]},
  {"id": "b", "op": "cylinder", "radius": 50, "height": 10002, "at": [0, 0, -1]},
  {"id": "part", "op": "cut", "base": "a", "tools": ["b"]}
 ],
 "result": "part"
}"#;

const MACRO_TORUS: &str = r#"{
 "ops": [{"id": "part", "op": "torus", "radius1": 5000, "radius2": 100, "at": [0, 0, 0]}],
 "result": "part"
}"#;

#[test]
fn default_deflection_is_fdm_scale_in_the_middle_and_follows_the_model_at_the_extremes() {
    let normal = build(NORMAL_SPHERE);
    assert_eq!(default_deflection(&normal.shape), 0.05);
    assert_eq!(
        stl_options(&normal.shape, None, None, None).deflection,
        0.05,
        "a 20 mm sphere keeps the byte-identical 0.05 mm default"
    );

    let micro_cube = build(MICRO_CUBE);
    let diagonal = 0.01_f64 * 3.0_f64.sqrt();
    let deflection = default_deflection(&micro_cube.shape);
    assert!(
        (deflection - 0.05 * diagonal / 10.0).abs() <= 1e-12 * deflection,
        "0.01 mm cube default {deflection}"
    );
    assert!(
        deflection < 1e-4,
        "micro default {deflection} is coarser than the part"
    );

    let micro_sphere = build(MICRO_SPHERE);
    let deflection = default_deflection(&micro_sphere.shape);
    assert!(
        deflection < 1e-4 && deflection > 0.0,
        "micro sphere default {deflection}"
    );
    let options = stl_options(&micro_sphere.shape, None, None, None);
    let mesh = kern_mesh::mesh_with_options(&micro_sphere.shape, &options)
        .expect("the micro sphere meshes at its default");
    let exact = measure(&micro_sphere.shape).expect("the micro sphere measures");
    assert!(
        (mesh.volume() - exact.volume).abs() <= 0.001 * exact.volume,
        "micro sphere mesh volume {} vs {}",
        mesh.volume(),
        exact.volume
    );

    let macro_box = build(MACRO_BOX);
    let deflection = default_deflection(&macro_box.shape);
    assert!(
        deflection > 0.4 && deflection < 0.6,
        "10 m box default {deflection}"
    );
    let options = stl_options(&macro_box.shape, None, None, None);
    let mesh = kern_mesh::mesh_with_options(&macro_box.shape, &options)
        .expect("the 10 m box meshes at its default");
    assert_eq!(mesh.triangles().len(), 12);
    assert_closed_and_oriented(&mesh);

    let macro_tube = build(MACRO_TUBE);
    let options = stl_options(&macro_tube.shape, None, None, None);
    assert!(
        options.deflection > 0.4 && options.deflection < 0.6,
        "10 m tube default {}",
        options.deflection
    );
    let mesh = kern_mesh::mesh_with_options(&macro_tube.shape, &options)
        .expect("the 10 m tube meshes at its default");
    assert_closed_and_oriented(&mesh);
    assert!(
        mesh.triangles().len() < 2000,
        "the 10 m tube default needed {} triangles",
        mesh.triangles().len()
    );
    let exact = measure(&macro_tube.shape).expect("the 10 m tube measures");
    assert!(
        (mesh.volume() - exact.volume).abs() <= 0.001 * exact.volume,
        "10 m tube mesh volume {} vs {}",
        mesh.volume(),
        exact.volume
    );

    let macro_torus = build(MACRO_TORUS);
    let options = stl_options(&macro_torus.shape, None, None, None);
    assert!(
        options.deflection > 0.6 && options.deflection < 0.8,
        "10 m torus default {}",
        options.deflection
    );
}
