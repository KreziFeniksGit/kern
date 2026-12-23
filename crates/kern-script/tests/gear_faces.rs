//! Gear face economy and exactness: every tooth flank is one degree-1 ruled
//! B-spline face instead of hundreds of narrow planar facets, and the compact
//! solids stay exact through validation, transformed-gear booleans and STEP.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{KernelError, Recipe, build_result};
use kern_topo::{FaceSurface, Shape, measure, validate};

fn build(recipe_text: &str) -> Result<Shape, KernelError> {
    let recipe = Recipe::parse(recipe_text)?;
    Ok(build_result(&recipe)?.shape)
}

fn gear_recipe(teeth: u32, bore: Option<f64>) -> String {
    let bore = match bore {
        Some(diameter) => format!(r#", "bore": {diameter}"#),
        None => String::new(),
    };
    format!(
        r#"{{"ops": [{{"id": "g", "op": "gear", "module": 1.5, "teeth": {teeth}, "thickness": 6{bore}}}], "result": "g"}}"#
    )
}

struct FaceCounts {
    planes: usize,
    cylinders: usize,
    splines: usize,
    other: usize,
}

fn face_counts(shape: &Shape) -> FaceCounts {
    let mut counts = FaceCounts {
        planes: 0,
        cylinders: 0,
        splines: 0,
        other: 0,
    };
    for face in shape.faces() {
        match &face.surface {
            FaceSurface::Plane(_) => counts.planes += 1,
            FaceSurface::Cylinder(_) => counts.cylinders += 1,
            FaceSurface::BSpline(_) => counts.splines += 1,
            FaceSurface::Cone(_) | FaceSurface::Sphere(_) | FaceSurface::Torus(_) => {
                counts.other += 1
            }
        }
    }
    counts
}

fn close(got: f64, want: f64, tolerance: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= tolerance,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

#[test]
fn a_spur_gear_has_four_faces_per_tooth_and_two_planar_caps() {
    // Two caps, two cylindrical faces per tooth (tip land and root land), and
    // one ruled B-spline face per flank: 4 faces per tooth plus the caps. A
    // bore adds its two half-cylinder faces. A faceted flank profile would
    // instead multiply the count by the 200 chord segments.
    for (teeth, bored) in [(8_u32, false), (24, false), (24, true), (60, false)] {
        let text = gear_recipe(teeth, bored.then_some(5.0));
        let shape = build(&text).unwrap_or_else(|error| panic!("{teeth} teeth: {error:?}"));
        assert_eq!(shape.solids().len(), 1, "{teeth} teeth");
        validate(&shape).unwrap_or_else(|error| panic!("{teeth} teeth invalid: {error:?}"));
        let counts = face_counts(&shape);
        assert_eq!(counts.planes, 2, "{teeth} teeth: planar caps");
        assert_eq!(
            counts.splines,
            2 * teeth as usize,
            "{teeth} teeth: flank faces"
        );
        assert_eq!(
            counts.cylinders,
            2 * teeth as usize + if bored { 2 } else { 0 },
            "{teeth} teeth: tip/root land and bore faces"
        );
        assert_eq!(counts.other, 0, "{teeth} teeth: no other surfaces");
        assert_eq!(
            shape.faces().len(),
            4 * teeth as usize + 2 + if bored { 2 } else { 0 },
            "{teeth} teeth: total faces"
        );
        for face in shape.faces() {
            if let FaceSurface::BSpline(surface) = &face.surface {
                assert_eq!(surface.degrees(), (1, 1), "{teeth} teeth: ruled flank");
                assert!(!surface.is_rational(), "{teeth} teeth: polynomial flank");
                let (rows, columns) = surface.pole_counts();
                assert!(rows > 2, "{teeth} teeth: flank has many chord spans");
                assert_eq!(columns, 2, "{teeth} teeth: two ruled boundary rows");
            }
        }
    }
    // The reduced face set keeps the FreeCAD exact values.
    let solid = measure(&build(&gear_recipe(24, None)).unwrap()).unwrap();
    close(solid.volume, 5_991.983_596_063_515, 1e-6, "solid volume");
    close(solid.area, 3_415.531_451_529_869, 1e-6, "solid area");
    let bored = measure(&build(&gear_recipe(24, Some(5.0))).unwrap()).unwrap();
    close(bored.volume, 5_874.173_871_553_926, 1e-6, "bored volume");
    close(bored.area, 3_470.509_322_967_875, 1e-6, "bored area");
    let sixty = measure(&build(&gear_recipe(60, None)).unwrap()).unwrap();
    close(
        sixty.volume,
        37_976.299_650_468_995,
        1e-6,
        "60-tooth volume",
    );
    close(sixty.area, 16_089.376_647_439_763, 1e-6, "60-tooth area");
}

fn step_round_trip(text: &str, solids: usize, what: &str) {
    let shape = build(text).unwrap_or_else(|error| panic!("{what}: {error:?}"));
    validate(&shape).unwrap_or_else(|error| panic!("{what} invalid: {error:?}"));
    let before = measure(&shape).unwrap();
    let faces = shape.faces().len();
    let splines = face_counts(&shape).splines;
    assert!(splines > 0, "{what}: has B-spline flank faces");
    let written = kern_step::write(&shape)
        .unwrap_or_else(|error| panic!("{what}: STEP write failed: {error:?}"));
    assert!(
        written.contains("B_SPLINE_SURFACE"),
        "{what}: the flanks must be written as B-spline surfaces"
    );
    let read = kern_step::read(&written)
        .unwrap_or_else(|error| panic!("{what}: STEP read failed: {error:?}"));
    assert_eq!(read.solids().len(), solids, "{what}: solids after STEP");
    assert_eq!(read.faces().len(), faces, "{what}: faces after STEP");
    assert_eq!(
        face_counts(&read).splines,
        splines,
        "{what}: flank faces after STEP"
    );
    validate(&read).unwrap_or_else(|error| panic!("{what} STEP invalid: {error:?}"));
    let after = measure(&read).unwrap();
    close(after.volume, before.volume, 1e-9, &format!("{what} volume"));
    close(after.area, before.area, 1e-9, &format!("{what} area"));
    let scale = 1.0 + before.center.norm();
    assert!(
        before.center.distance(after.center) <= 1e-8 * scale,
        "{what}: centre moved from {} to {}",
        before.center,
        after.center
    );
    for (index, (a, b)) in before.inertia.iter().zip(after.inertia.iter()).enumerate() {
        close(*b, *a, 1e-7, &format!("{what} inertia[{index}]"));
    }
}

#[test]
fn gears_and_gear_booleans_round_trip_through_step_exactly() {
    step_round_trip(&gear_recipe(24, Some(5.0)), 1, "bored 24-tooth gear");
    // A fused hub overlapping the gear goes through the boolean path, so its
    // B-spline faces are produced by CSG as well as by the prism builder.
    let fused = r#"{
      "ops": [
        {"id": "b", "op": "gear", "module": 1.5, "teeth": 24, "thickness": 6},
        {"id": "p", "op": "cylinder", "radius": 7, "height": 7, "at": [0, 0, 5]},
        {"id": "u", "op": "fuse", "base": "b", "tools": ["p"]}
      ],
      "result": "u"
    }"#;
    step_round_trip(fused, 1, "gear fused with overlapping hub");
    let mass = measure(&build(fused).unwrap()).unwrap();
    close(mass.volume, 6_915.611_836_218_952, 1e-7, "fused hub volume");
    close(mass.area, 3_679.425_234_431_572, 1e-7, "fused hub area");
}

#[test]
fn a_rotated_and_translated_gear_keeps_its_exact_mass() {
    // A transformed gear becomes a general solid, so validation and booleans
    // classify it by rays through the ruled flank strips and the cap trim
    // index. Its mass must stay the untouched gear's mass.
    let angle_deg = 185.806_451_612_903_23_f64;
    let offset = [38.25_f64, 0.0, 0.0];
    let text = format!(
        r#"{{
          "ops": [
            {{"id": "b0", "op": "gear", "module": 1.5, "teeth": 31, "thickness": 6, "bore": 5}},
            {{"id": "b1", "op": "rotate", "base": "b0", "angle_deg": {angle_deg},
              "at": [0, 0, 0], "dir": [0, 0, 1]}},
            {{"id": "b", "op": "translate", "base": "b1", "offset": [{}, {}, {}]}}
          ],
          "result": "b"
        }}"#,
        offset[0], offset[1], offset[2]
    );
    let plain = build(&gear_recipe(31, Some(5.0))).unwrap();
    validate(&plain).unwrap();
    let expected = measure(&plain).unwrap();
    let moved = build(&text).unwrap_or_else(|error| panic!("transformed gear: {error:?}"));
    validate(&moved).unwrap_or_else(|error| panic!("transformed gear invalid: {error:?}"));
    let got = measure(&moved).unwrap();
    close(got.volume, expected.volume, 1e-10, "rotated volume");
    close(got.area, expected.area, 1e-10, "rotated area");
    let radians = angle_deg.to_radians();
    let (sin, cos) = radians.sin_cos();
    let want_x = offset[0] + cos * expected.center.x - sin * expected.center.y;
    let want_y = offset[1] + sin * expected.center.x + cos * expected.center.y;
    close(got.center.x, want_x, 1e-9, "rotated centre x");
    close(got.center.y, want_y, 1e-9, "rotated centre y");
    close(got.center.z, expected.center.z, 1e-9, "rotated centre z");
    let trace_before = expected.inertia[0] + expected.inertia[1] + expected.inertia[2];
    let trace_after = got.inertia[0] + got.inertia[1] + got.inertia[2];
    close(trace_after, trace_before, 1e-10, "rotated inertia trace");
}
