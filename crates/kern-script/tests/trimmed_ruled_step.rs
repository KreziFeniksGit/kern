//! A ruled polyline flank trimmed by a boolean is still written as short
//! B-spline strips for exchange, and reads back as the original single face.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::{FaceSurface, Shape, measure, validate};

fn spline_count(shape: &Shape) -> usize {
    shape
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::BSpline(_)))
        .count()
}

#[test]
fn a_trimmed_ruled_flank_is_split_for_exchange_and_folds_back() {
    let recipe = r#"{
      "ops": [
        {"id": "small", "op": "gear", "module": 2, "teeth": 12, "thickness": 10,
         "pressure_angle_deg": 20},
        {"id": "big", "op": "gear", "module": 2, "teeth": 30, "thickness": 6,
         "pressure_angle_deg": 20, "at": [0, 0, 8.5]},
        {"id": "body", "op": "fuse", "base": "small", "tools": ["big"]},
        {"id": "bore", "op": "cylinder", "radius": 4, "height": 20, "at": [0, 0, -1]},
        {"id": "part", "op": "cut", "base": "body", "tools": ["bore"]}
      ],
      "result": "part"
    }"#;
    let recipe = Recipe::parse(recipe).unwrap();
    let shape = build_result(&recipe).unwrap().shape;
    validate(&shape).unwrap();
    let before = measure(&shape).unwrap();
    let faces = shape.faces().len();
    let splines = spline_count(&shape);
    let written = kern_step::write(&shape).unwrap();
    let written_faces = written.matches("ADVANCED_FACE").count();
    assert!(
        written_faces > faces,
        "trimmed flanks should be split into strips: {written_faces} written vs {faces} shape faces"
    );
    let read = kern_step::read(&written).unwrap();
    assert_eq!(read.solids().len(), 1, "solids after STEP");
    assert_eq!(
        read.faces().len(),
        faces,
        "trimmed split faces should fold back on read"
    );
    assert_eq!(
        spline_count(&read),
        splines,
        "spline faces after read should match the shape"
    );
    validate(&read).unwrap();
    let after = measure(&read).unwrap();
    let relative = |got: f64, expected: f64| (got - expected).abs() / expected.abs().max(1e-12);
    assert!(
        relative(after.volume, before.volume) <= 1e-9,
        "volume {} vs {}",
        after.volume,
        before.volume
    );
    assert!(
        relative(after.area, before.area) <= 1e-9,
        "area {} vs {}",
        after.area,
        before.area
    );
}
