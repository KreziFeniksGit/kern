//! Prism and revolve profiles with arcs (`{"arc_through": [x, y, z]}` entries).
//!
//! Every number here is a closed form. The same shapes were checked against
//! OpenCASCADE 7.8.1 (volume, area, centre of mass, box, validity, STEP read
//! back) by `evidence/arcs/check_arcs.py`.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_script::{ErrorCode, KernelError, Recipe, build_result};
use kern_topo::{FaceSurface, Shape, measure};

fn build(ops: &str) -> Result<Shape, KernelError> {
    let text = format!(r#"{{"ops": [{ops}], "result": "out"}}"#);
    let recipe = Recipe::parse(&text)?;
    Ok(build_result(&recipe)?.shape)
}

fn prism(polygon: &str, vector: &str) -> String {
    format!(
        r#"{{"id": "out", "line": 1, "op": "prism", "vector": {vector}, "polygon": {polygon}}}"#
    )
}

fn revolve(polygon: &str) -> String {
    format!(
        r#"{{"id": "out", "line": 1, "op": "revolve", "angle_deg": 360, "polygon": {polygon}}}"#
    )
}

fn assert_measures(shape: &Shape, volume: f64, area: f64, tolerance: f64) {
    let mass = measure(shape).expect("the shape measures");
    assert!(
        (mass.volume - volume).abs() <= tolerance * volume,
        "volume {} vs the closed form {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= tolerance * area,
        "area {} vs the closed form {area}",
        mass.area
    );
}

fn count_surfaces(shape: &Shape) -> (usize, usize, usize, usize) {
    let mut counts = (0, 0, 0, 0);
    for face in shape.faces() {
        match face.surface {
            FaceSurface::Plane(_) => counts.0 += 1,
            FaceSurface::Cylinder(_) => counts.1 += 1,
            FaceSurface::Sphere(_) => counts.2 += 1,
            FaceSurface::Torus(_) => counts.3 += 1,
            FaceSurface::Cone(_) => {}
            FaceSurface::BSpline(_) => {}
        }
    }
    counts
}

const SLOT: &str = r#"[[0, 0, 0], [20, 0, 0], {"arc_through": [25, 5, 0]}, [20, 10, 0],
    [0, 10, 0], {"arc_through": [-5, 5, 0]}]"#;

#[test]
fn a_slot_extrudes_to_two_exact_half_cylinders() {
    let shape = build(&prism(SLOT, "[0, 0, 4]")).expect("the slot builds");
    // A 20 x 10 rectangle with a half disk of radius 5 at each end, 4 high.
    let volume = 4.0 * (200.0 + 25.0 * PI);
    let area = 2.0 * (200.0 + 25.0 * PI) + 4.0 * (40.0 + 10.0 * PI);
    assert_measures(&shape, volume, area, 1e-9);
    assert_eq!(count_surfaces(&shape), (4, 2, 0, 0));
}

#[test]
fn a_d_shape_and_a_full_circle_extrude_exactly() {
    let d = build(&prism(
        r#"[[-5, 0, 0], [5, 0, 0], {"arc_through": [0, 5, 0]}]"#,
        "[0, 0, 3]",
    ))
    .expect("the D shape builds");
    assert_measures(&d, 37.5 * PI, 30.0 + 40.0 * PI, 1e-9);
    // Written clockwise, the arc entry first (it closes the outline).
    let circle = build(&prism(
        r#"[{"arc_through": [-5, 0, 0]}, [0, 5, 0], {"arc_through": [5, 0, 0]}, [0, -5, 0]]"#,
        "[0, 0, 7]",
    ))
    .expect("the circle builds");
    assert_measures(&circle, 175.0 * PI, 120.0 * PI, 1e-9);
}

#[test]
fn a_concave_arc_cuts_into_the_outline() {
    let shape = build(&prism(
        r#"[[0, 0, 0], [20, 0, 0], [20, 10, 0], {"arc_through": [10, 6, 0]}, [0, 10, 0]]"#,
        "[0, 0, 6]",
    ))
    .expect("the concave profile builds");
    // The arc's circle: centre (10, 20.5), radius 14.5; the circular segment
    // below the chord y = 10 is taken out of the 20 x 10 rectangle.
    let radius = 14.5_f64;
    let angle = 2.0 * (10.0 / radius).asin();
    let segment = 0.5 * radius * radius * (angle - angle.sin());
    let arc = radius * angle;
    let volume = 6.0 * (200.0 - segment);
    let area = 2.0 * (200.0 - segment) + 6.0 * (40.0 + arc);
    assert_measures(&shape, volume, area, 1e-9);
}

#[test]
fn a_slot_takes_a_later_cut_by_a_cylinder() {
    let ops = format!(
        r#"{}, {{"id": "hole", "line": 2, "op": "cylinder", "radius": 2.5, "height": 6,
            "at": [21, 5, -1], "dir": [0, 0, 1]}},
           {{"id": "cut", "line": 3, "op": "cut", "base": "slot", "tools": ["hole"]}}"#,
        prism(SLOT, "[0, 0, 4]").replace(r#""id": "out""#, r#""id": "slot""#)
    );
    let text = format!(r#"{{"ops": [{ops}], "result": "cut"}}"#);
    let recipe = Recipe::parse(&text).expect("the recipe parses");
    let shape = build_result(&recipe).expect("the cut slot builds").shape;
    let volume = 800.0 + 75.0 * PI;
    // Caps lose a disk of radius 2.5 each; the bore adds its wall.
    let area =
        2.0 * (200.0 + 25.0 * PI - 6.25 * PI) + 4.0 * (40.0 + 10.0 * PI) + 2.0 * PI * 2.5 * 4.0;
    // The cut's faces are integrated on their chord polygons.
    assert_measures(&shape, volume, area, 1e-5);
}

#[test]
fn arcs_centred_on_the_axis_revolve_to_spheres_and_off_it_to_tori() {
    let ball = build(&revolve(
        r#"[[0, 0, -5], {"arc_through": [5, 0, 0]}, [0, 0, 5]]"#,
    ))
    .expect("the ball builds");
    assert_measures(&ball, 500.0 * PI / 3.0, 100.0 * PI, 1e-9);
    assert_eq!(count_surfaces(&ball), (0, 0, 1, 0));

    let torus = build(&revolve(
        r#"[[8, 0, 0], {"arc_through": [10, 0, -2]}, [12, 0, 0], {"arc_through": [10, 0, 2]}]"#,
    ))
    .expect("the torus builds");
    assert_measures(&torus, 80.0 * PI * PI, 80.0 * PI * PI, 1e-9);
    assert_eq!(count_surfaces(&torus), (0, 0, 0, 2));
}

#[test]
fn a_groove_revolves_to_a_torus_band() {
    let shape = build(&revolve(
        r#"[[5, 0, 0], [10, 0, 0], [10, 0, 3], {"arc_through": [8, 0, 5]}, [10, 0, 7],
            [10, 0, 10], [5, 0, 10]]"#,
    ))
    .expect("the grooved ring builds");
    // A tube r 5..10, 10 high, less the inner half of a torus R 10, r 2
    // (Pappus: half disk area 2 pi, centroid at 10 - 8 / (3 pi)).
    let volume = 750.0 * PI - 40.0 * PI * PI + 32.0 * PI / 3.0;
    let area = PI * (100.0 - 25.0) * 2.0
        + 2.0 * PI * 10.0 * 6.0
        + 2.0 * PI * 5.0 * 10.0
        + 2.0 * PI * (10.0 * 2.0 * PI - 2.0 * 2.0 * 2.0);
    assert_measures(&shape, volume, area, 1e-9);
    assert_eq!(count_surfaces(&shape), (2, 3, 0, 1));
}

fn refusal(ops: &str) -> KernelError {
    match build(ops) {
        Ok(_) => panic!("the profile must be refused"),
        Err(error) => error,
    }
}

#[test]
fn bad_arc_profiles_are_refused_naming_the_segment() {
    let crossing = refusal(&prism(
        r#"[[0, 0, 0], [10, 10, 0], [10, 0, 0], {"arc_through": [12, 5, 0]}, [0, 10, 0]]"#,
        "[0, 0, 1]",
    ));
    assert_eq!(crossing.code, ErrorCode::BadInput);
    assert!(
        crossing.message.contains("segment 0 and segment 2"),
        "{}",
        crossing.message
    );

    let straight = refusal(&prism(
        r#"[[0, 0, 0], [10, 0, 0], {"arc_through": [15, 0, 0]}, [20, 0, 0], [10, 5, 0]]"#,
        "[0, 0, 1]",
    ));
    assert_eq!(straight.code, ErrorCode::BadInput);
    assert!(
        straight.message.contains("segment 1"),
        "{}",
        straight.message
    );

    let doubled = refusal(&prism(
        r#"[[0, 0, 0], {"arc_through": [1, 1, 0]}, {"arc_through": [2, 1, 0]}, [3, 0, 0]]"#,
        "[0, 0, 1]",
    ));
    assert_eq!(doubled.code, ErrorCode::BadInput);

    let slanted = refusal(&prism(SLOT, "[1, 0, 4]"));
    assert_eq!(slanted.code, ErrorCode::NotImplemented);

    let across = refusal(&revolve(
        r#"[[0, 0, -2], [4, 0, -2], [4, 0, 2], [0, 0, 2], {"arc_through": [-1, 0, 0]}]"#,
    ));
    assert_eq!(across.code, ErrorCode::BadInput);
    assert!(across.message.contains("segment 3"), "{}", across.message);

    // A shallow bulge whose supporting circle reaches past the axis, while
    // the arc segment itself stays off it, is an ordinary torus patch: the
    // arc's own band never touches the axis and is built like any other.
    let spindle = build(&revolve(
        r#"[[5, 0, 0], [10, 0, 0], {"arc_through": [12, 0, 5]}, [10, 0, 10], [5, 0, 10]]"#,
    ))
    .expect("the arc segment stays off the axis, so the bulge builds");
    // Arc through (10, 0), (12, 5), (10, 10): centre (19/4, 5), radius 29/4,
    // half-angle theta with sin(theta) = 20/29. The bulge is the solid of
    // revolution of the region between that arc and r = 10.
    let theta = (20.0_f64).atan2(21.0);
    let (major, minor) = (19.0 / 4.0, 29.0 / 4.0);
    let half_integral = 105.0 / 8.0 + 0.5 * minor * minor * theta;
    let volume = 750.0 * PI + 2.0 * PI * (9.5 * half_integral - 995.0 / 8.0 - 125.0 / 3.0);
    let area = 250.0 * PI + 4.0 * PI * minor * (major * theta + minor * (20.0 / 29.0));
    assert_measures(&spindle, volume, area, 1e-9);
    assert_eq!(count_surfaces(&spindle), (2, 1, 0, 1));
}

#[test]
fn a_hole_in_a_rounded_profile_plate_matches_freecad() {
    // A 14 x 10 plate with r2 corners extruded 1.5, with a 1.25 diameter hole
    // through the middle. The corner arcs are given through three rounded
    // decimal points, so each fitted circle meets the adjacent straight side
    // a few micrometres off tangency (one root on the profile corner and one
    // just outside the arc). Expected volume and area come from FreeCAD 1.1.4
    // / OCCT 7.8.1, where the result is a valid single solid with 11 faces;
    // kern used to leave the side face's boundary open at the near-tangent
    // line and refuse the hole.
    let recipe = Recipe::parse(
        r#"
{
 "ops": [
  {"id": "plate", "op": "prism", "vector": [0, 0, 1.5], "line": 1,
   "polygon": [[2, 0, 0], [13, 0, 0], {"arc_through": [14.4142, 0.585786, 0]},
    [15, 2, 0], [15, 8, 0], {"arc_through": [14.4142, 9.41421, 0]},
    [13, 10, 0], [2, 10, 0], {"arc_through": [0.585786, 9.41421, 0]},
    [0, 8, 0], [0, 2, 0], {"arc_through": [0.585786, 0.585786, 0]}]},
  {"id": "u", "op": "hole", "base": "plate", "diameter": 1.25,
   "at": [7.5, 5, 1.5], "line": 2}
 ],
 "result": "u"
}
"#,
    )
    .expect("the rounded plate recipe parses");
    let shape = build_result(&recipe)
        .expect("the rounded plate with a hole builds")
        .shape;
    let mass = measure(&shape).expect("the plate measures");
    let volume = 218.00870754062964;
    let area = 366.41828315035923;
    assert!(
        (mass.volume - volume).abs() / volume < 1e-9,
        "volume {} vs FreeCAD {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() / area < 1e-9,
        "area {} vs FreeCAD {area}",
        mass.area
    );
}

#[test]
fn an_open_shell_of_a_round_corner_arc_profile_closes() {
    // Round 24 `repro_shell_rrect.json`: a 40 x 30 x 14 rounded-rectangle
    // prism with R5 corners from rounded decimal arc_through points, shelled
    // open at the top with thickness 2. The fitted circles miss exact
    // tangency by a fraction of a micrometre; the inner offset profile still
    // has to close through shared vertices. Closed form: outer area
    // 40*30 - (4-pi)*25, inner area 36*26 - (4-pi)*9, inner height 12.
    let recipe = Recipe::parse(
        r#"{
 "ops": [
  {"id": "body", "op": "prism", "vector": [0, 0, 14],
   "polygon": [[5, 0, 0], [35, 0, 0], {"arc_through": [38.535534, 1.464466, 0]},
    [40, 5, 0], [40, 25, 0], {"arc_through": [38.535534, 28.535534, 0]},
    [35, 30, 0], [5, 30, 0], {"arc_through": [1.464466, 28.535534, 0]},
    [0, 25, 0], [0, 5, 0], {"arc_through": [1.464466, 1.464466, 0]}]},
  {"id": "tray", "op": "shell", "base": "body", "thickness": 2,
   "open_faces": [{"near": [20, 15, 14]}]}
 ],
 "result": "tray"
}"#,
    )
    .expect("the rounded tray recipe parses");
    let shape = build_result(&recipe)
        .expect("the rounded tray builds a valid closed solid")
        .shape;
    let mass = measure(&shape).expect("the tray measures");
    let outer_area = 40.0 * 30.0 - (4.0 - PI) * 25.0;
    let inner_area = 36.0 * 26.0 - (4.0 - PI) * 9.0;
    let volume = outer_area * 14.0 - inner_area * 12.0;
    let outer_sides = (2.0 * 30.0 + 2.0 * 20.0 + 2.0 * PI * 5.0) * 14.0;
    let inner_sides = (2.0 * 30.0 + 2.0 * 20.0 + 2.0 * PI * 3.0) * 12.0;
    let area = outer_area + outer_sides + (outer_area - inner_area) + inner_sides + inner_area;
    assert!(
        (mass.volume - volume).abs() / volume < 1e-6,
        "volume {} vs closed form {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() / area < 1e-6,
        "area {} vs closed form {area}",
        mass.area
    );
}

#[test]
fn partial_revolves_of_arc_profiles_match_freecad() {
    // Partial turns (90 and 180 degrees) of line-and-arc profiles, closed by
    // plane copies of the profile. Expected volumes and areas come from
    // FreeCAD 1.1.4 / OCCT 7.8.1, where each is one valid solid.
    let cases: [(&str, &str, f64, f64); 3] = [
        // Half turn of a lens (two arcs), r 2..5, z -2..2 around the z axis.
        (
            "lens",
            r#"{"id": "out", "line": 1, "op": "revolve", "angle_deg": 180,
                "polygon": [[5.5, 0, 2.5], {"arc_through": [7.5, 0, 4.5]},
                            [9.5, 0, 2.5], {"arc_through": [7.5, 0, 0.5]}]}"#,
            296.0881320326806,
            321.2208732613991,
        ),
        // Quarter turn of a rounded rectangle, r 2..10, z 0..4.
        (
            "quarter",
            r#"{"id": "out", "line": 1, "op": "revolve", "angle_deg": 90,
                "polygon": [[2, 0, 0], [10, 0, 0], [10, 0, 2],
                            {"arc_through": [9.41, 0, 3.41]}, [8, 0, 4], [2, 0, 4]]}"#,
            288.530646566815,
            274.42156007710656,
        ),
        // Half turn of the same rounded rectangle.
        (
            "half",
            r#"{"id": "out", "line": 1, "op": "revolve", "angle_deg": 180,
                "polygon": [[2, 0, 0], [10, 0, 0], [10, 0, 2],
                            {"arc_through": [9.41, 0, 3.41]}, [8, 0, 4], [2, 0, 4]]}"#,
            577.0612931336301,
            486.5846111959348,
        ),
    ];
    for (name, op, volume, area) in cases {
        let shape = build(op).unwrap_or_else(|error| panic!("{name}: {error}"));
        let mass = measure(&shape).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(
            (mass.volume - volume).abs() / volume < 1e-9,
            "{name}: volume {} vs FreeCAD {volume}",
            mass.volume
        );
        assert!(
            (mass.area - area).abs() / area < 1e-9,
            "{name}: area {} vs FreeCAD {area}",
            mass.area
        );
    }
}
