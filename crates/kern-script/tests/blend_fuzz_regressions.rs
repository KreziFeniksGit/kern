//! Regressions found by the seeded blend fuzzer (`tools/blend_fuzz.py`).
//!
//! The first case is `blend_0103` of the 400-case seed: two bottom x-edges of
//! a box are chamfered, then the bottom x1 edge is filleted. The fillet's
//! oblique corner shortens the earlier chamfer cap's top edge, and before the
//! fix the copied edge kept its old curve range, so the wire and mass
//! properties disagreed with the STEP export and with FreeCAD.
//!
//! The second is `blend_0389`: a circular chamfer on a cylinder bottom rim
//! after a sphere cut has already eaten into that cylinder wall. Moving the
//! trim circle up crosses the sphere-cut boundary, which used to produce a
//! self-intersecting wire (FreeCAD called the STEP "Unorientable shape").
//!
//! `blend_0016` and `blend_0092` cover the trimmed periodic-face cases: a
//! circular rim on a cone face whose chart is already trimmed by boolean cuts
//! (so the face has no seam and its region cannot be rebuilt from a full-turn
//! wire), and a circular rim on a sphere whose chart axis is not the rim axis
//! (the sphere is re-expressed about the rim and kept as the right cap).
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};

fn assert_close(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-7,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

#[test]
fn a_second_blend_shortens_the_earlier_cap_edge() {
    let recipe = Recipe::parse(
        r#"{
         "ops": [
          {"id": "base", "op": "box", "size": [41.762574, 27.621321, 20.854505],
           "at": [0, 0, 0], "line": 1},
          {"id": "ch", "op": "chamfer", "base": "base",
           "edges": [{"near": [20.881287, 0, 0]}, {"near": [20.881287, 27.621321, 0]}],
           "distance": 2.625028, "line": 2},
          {"id": "f", "op": "fillet", "base": "ch", "radius": 1.812415,
           "edges": [{"near": [20.881287, 2.625028, 0]},
                     {"near": [0, 13.8106605, 0]}], "line": 3}
         ],
         "result": "f"
        }"#,
    )
    .unwrap();
    let built = build_result(&recipe).unwrap();
    let mass = kern_topo::measure(&built.shape).unwrap();
    // FreeCAD 1.1 references for this shape.
    assert_close(mass.volume, 23749.473007595087, "volume");
    assert_close(mass.area, 5036.607854528512, "area");
}

#[test]
fn a_circular_blend_that_would_cross_another_cut_is_refused() {
    let recipe = Recipe::parse(
        r#"{
         "ops": [
          {"id": "base", "op": "box", "size": [24.245594, 46.175762, 26.17251],
           "at": [0, 0, 0], "line": 1},
          {"id": "t1", "op": "cylinder", "radius": 3.464324, "height": 11.488316,
           "at": [11.172164, 27.071118, 17.184195], "dir": [0, 0, 1], "line": 2},
          {"id": "body1", "op": "cut", "base": "base", "tools": ["t1"], "line": 3},
          {"id": "t2", "op": "sphere", "radius": 7.649928,
           "at": [10.133579, 22.777548, 24.905054], "line": 4},
          {"id": "body2", "op": "cut", "base": "body1", "tools": ["t2"], "line": 5},
          {"id": "blend2", "op": "chamfer", "base": "body2", "distance": 2.047672,
           "edges": [{"face": [10.017389, 27.071118, 17.184195]}], "line": 6}
         ],
         "result": "blend2"
        }"#,
    )
    .unwrap();
    let error = build_result(&recipe).expect_err("the trim circle crosses the sphere cut");
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
    assert!(
        error.message.contains("new rim"),
        "the refusal names the crossing rim: {}",
        error.message
    );
}

#[test]
fn a_trimmed_cone_rim_keeps_its_cut_boundary() {
    let recipe = Recipe::parse(
        r#"{
         "ops": [
          {"id": "base", "op": "sphere", "radius": 12.648781,
           "at": [0, 0, 0], "line": 1},
          {"id": "t1", "op": "cone", "radius1": 4.300798, "radius2": 2.366957,
           "height": 11.634318, "at": [0.340926, -1.476829, 10.321917],
           "dir": [0, 0, 1], "line": 2},
          {"id": "body1", "op": "fuse", "base": "base", "tools": ["t1"], "line": 3},
          {"id": "t2", "op": "cone", "radius1": 2.842878, "radius2": 5.978124,
           "height": 22.108097, "at": [0.270331, -2.349336, 1.848138],
           "dir": [0, 0, 1], "line": 4},
          {"id": "body2", "op": "cut", "base": "body1", "tools": ["t2"], "line": 5},
          {"id": "t3", "op": "box", "size": [7.392558, 8.663155, 8.250111],
           "at": [-5.41709, -3.377791, 11.355431], "line": 6},
          {"id": "body3", "op": "fuse", "base": "body2", "tools": ["t3"], "line": 7},
          {"id": "blend1", "op": "fillet", "base": "body3", "radius": 1.707291,
           "edges": [{"face": [1.217957, -2.349336, 1.848138]}], "line": 8}
         ],
         "result": "blend1"
        }"#,
    )
    .unwrap();
    let built = build_result(&recipe).unwrap();
    let mass = kern_topo::measure(&built.shape).unwrap();
    // FreeCAD 1.1 references for this shape.
    assert_close(mass.volume, 8582.154704969496, "volume");
    assert_close(mass.area, 2510.823847647993, "area");
}

#[test]
fn a_chamfer_on_a_tilted_sphere_rim_trims_the_kept_cap() {
    let recipe = Recipe::parse(
        r#"{
         "ops": [
          {"id": "base", "op": "sphere", "radius": 17.300389,
           "at": [0, 0, 0], "line": 1},
          {"id": "t1", "op": "sphere", "radius": 6.330199,
           "at": [-7.356219, 2.957058, 16.519829], "line": 2},
          {"id": "body1", "op": "cut", "base": "base", "tools": ["t1"], "line": 3},
          {"id": "blend1", "op": "chamfer", "base": "body1", "distance": 0.518752,
           "edges": [{"all_edges": true}], "line": 4}
         ],
         "result": "blend1"
        }"#,
    )
    .unwrap();
    let built = build_result(&recipe).unwrap();
    let mass = kern_topo::measure(&built.shape).unwrap();
    // FreeCAD 1.1 references for this shape.
    assert_close(mass.volume, 21346.466733707686, "volume");
    assert_close(mass.area, 3803.0286270785527, "area");
}

#[test]
fn a_partial_circular_rim_is_refused_by_name() {
    let recipe = Recipe::parse(
        r#"{
         "ops": [
          {"id": "base", "op": "sphere", "radius": 23.419461,
           "at": [0, 0, 0], "line": 1},
          {"id": "t1", "op": "box", "size": [17.778416, 10.80278, 29.318152],
           "at": [-8.163837, -12.257731, 2.896755], "line": 2},
          {"id": "body1", "op": "cut", "base": "base", "tools": ["t1"], "line": 3},
          {"id": "blend1", "op": "fillet", "base": "body1", "radius": 2.045968,
           "edges": [{"near": [-8.163837, -7.100645, 20.770261]}], "line": 4}
         ],
         "result": "blend1"
        }"#,
    )
    .unwrap();
    let error = build_result(&recipe).expect_err("a partial circular rim is refused");
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
    assert!(
        error.message.contains("only an arc")
            && error.message.contains("only a whole circular rim"),
        "the refusal names the partial arc: {}",
        error.message
    );
}

#[test]
fn a_spline_edge_is_refused_with_its_curve_kind() {
    let recipe = Recipe::parse(
        r#"{
         "ops": [
          {"id": "base", "op": "sphere", "radius": 22.869802,
           "at": [0, 0, 0], "line": 1},
          {"id": "t1", "op": "cylinder", "radius": 11.559982, "height": 21.246603,
           "at": [-1.192117, 2.711127, 4.123199], "dir": [0, 0, 1], "line": 2},
          {"id": "body1", "op": "cut", "base": "base", "tools": ["t1"], "line": 3},
          {"id": "blend1", "op": "chamfer", "base": "body1", "distance": 1.602929,
           "edges": [{"near": [-12.752093, 2.723382, 18.788166]}], "line": 4}
         ],
         "result": "blend1"
        }"#,
    )
    .unwrap();
    let error = build_result(&recipe).expect_err("a spline edge is refused");
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
    assert!(
        error.message.contains("b-spline curve")
            && error.message.contains("whole circles around a face"),
        "the refusal names the curve kind: {}",
        error.message
    );
}

#[test]
fn a_chamfer_that_failed_validation_now_matches_freecad() {
    // `blend_0147` of seed 20261221: a circular chamfer on the blind hole's
    // bottom rim of a cylinder with a sphere boss and a sphere fused into the
    // hole. The chamfer used to build a planar face whose outer and hole wires
    // shared a chord edge, so the material-side check failed and the blend was
    // refused. `assemble_solids` now cancels the shared chord edge and retraces
    // the single planar boundary loop, which matches FreeCAD's valid solid.
    let recipe = Recipe::parse(
        r#"{
         "ops": [
          {"id": "base", "op": "cylinder", "radius": 21.909539,
           "height": 43.600301, "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
          {"id": "t1", "op": "sphere", "radius": 7.403078,
           "at": [-6.937504, -9.007972, 42.012217], "line": 2},
          {"id": "body1", "op": "fuse", "base": "base", "tools": ["t1"], "line": 3},
          {"id": "t2", "op": "cylinder", "radius": 7.695369,
           "height": 22.245281, "at": [1.792269, -8.551675, 29.670014],
           "dir": [0, 0, 1], "line": 4},
          {"id": "body2", "op": "cut", "base": "body1", "tools": ["t2"], "line": 5},
          {"id": "t3", "op": "sphere", "radius": 9.350644,
           "at": [-5.604102, 1.070549, 48.308011], "line": 6},
          {"id": "body3", "op": "fuse", "base": "body2", "tools": ["t3"], "line": 7},
          {"id": "blend1", "op": "chamfer", "base": "body3", "distance": 1.717309,
           "edges": [{"face": [-0.772661, -8.520197, 29.670014]}], "line": 8}
         ],
         "result": "blend1"
        }"#,
    )
    .unwrap();
    let built = build_result(&recipe).expect("the chamfer result is a valid solid");
    let mass = kern_topo::measure(&built.shape).unwrap();
    // FreeCAD 1.1 references for this shape.
    assert_close(mass.volume, 66444.13749919331, "volume");
    assert_close(mass.area, 10334.16775593856, "area");
}

#[test]
fn a_fillet_that_crosses_a_planar_face_wire_is_refused_not_invalid() {
    // `blend_0208` of seed 20261221: a box cut by a box, a tiny chamfer on
    // three edges, a fillet, then a fillet on one chamfer edge. The last
    // fillet's trim crosses an existing edge of the top face in its chart, so
    // the triangulator and FreeCAD both reject the solid. The wire-clearance
    // check now sees the crossing on the planar face and the fillet refuses.
    let recipe = Recipe::parse(
        r#"{
         "ops": [
          {"id": "base", "op": "box", "size": [51.657124, 31.839326, 14.039744],
           "at": [0, 0, 0], "line": 1},
          {"id": "t1", "op": "box", "size": [21.706047, 15.589934, 4.657724],
           "at": [17.285592, 4.96028, 10.779337], "line": 2},
          {"id": "body1", "op": "cut", "base": "base", "tools": ["t1"], "line": 3},
          {"id": "blend1", "op": "chamfer", "base": "body1", "distance": 0.037784,
           "edges": [
            {"near": [28.138616, 20.550214, 10.779337]},
            {"near": [17.285592, 4.96028, 12.409541]},
            {"near": [38.991639, 20.550214, 12.409541]}
           ], "line": 4},
          {"id": "blend2", "op": "fillet", "base": "blend1", "radius": 0.60271,
           "edges": [{"near": [51.657124, 15.919663, 0.0]}], "line": 5},
          {"id": "blend3", "op": "fillet", "base": "blend2", "radius": 0.030158,
           "edges": [{"near": [17.304484, 4.979172, 14.039744]}], "line": 6}
         ],
         "result": "blend3"
        }"#,
    )
    .unwrap();
    let error = build_result(&recipe).expect_err("the last fillet folds the top face wire");
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
    assert!(
        error.message.contains("did not pass the validity check")
            && error.message.contains("crosses itself"),
        "the refusal names the self-crossing wire: {}",
        error.message
    );
}

#[test]
fn a_torus_cut_band_keeps_its_tube_angle_on_the_face_chart() {
    // `blend_0103` and `blend_0193` of seed 20261222: a torus cut into a cone
    // and into a cylinder with a hole, then a circular blend on a rim. The
    // torus face is an axis band whose two boundary wires project to different
    // copies of the periodic tube angle; before the fix the cap integration
    // compared them on the wrong copies and reported a volume far below the
    // shape's own STEP export. FreeCAD's re-import of the kern STEP agrees
    // with these numbers (to 1e-9).
    let cone = Recipe::parse(
        r#"{
         "ops": [
          {"id": "base", "op": "cone", "radius1": 15.637475, "radius2": 11.712482,
           "height": 31.600472, "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
          {"id": "t1", "op": "torus", "radius1": 8.249576, "radius2": 2.989694,
           "at": [1.690096, -3.132075, 31.181239], "dir": [0, 0, 1], "line": 2},
          {"id": "body1", "op": "cut", "base": "base", "tools": ["t1"], "line": 3},
          {"id": "blend1", "op": "chamfer", "base": "body1", "distance": 0.083024,
           "edges": [{"near": [-3.599326, -3.132075, 31.600472]}], "line": 4}
         ],
         "result": "blend1"
        }"#,
    )
    .unwrap();
    let built = build_result(&cone).unwrap();
    let mass = kern_topo::measure(&built.shape).unwrap();
    assert_close(mass.volume, 17983.218493468197, "cone volume");
    assert_close(mass.area, 4012.3433827149993, "cone area");

    let cylinder = Recipe::parse(
        r#"{
         "ops": [
          {"id": "base", "op": "cylinder", "radius": 16.168172,
           "height": 31.458258, "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
          {"id": "base_hole1", "op": "cylinder", "radius": 2.938654,
           "height": 35.458258, "at": [5.759766, -6.228842, -2.0],
           "dir": [0, 0, 1], "line": 2},
          {"id": "base_cut1", "op": "cut", "base": "base",
           "tools": ["base_hole1"], "line": 3},
          {"id": "t1", "op": "torus", "radius1": 7.569042, "radius2": 2.531504,
           "at": [2.233834, 6.698132, 31.437763], "dir": [0, 0, 1], "line": 4},
          {"id": "body1", "op": "cut", "base": "base_cut1",
           "tools": ["t1"], "line": 5},
          {"id": "blend1", "op": "fillet", "base": "body1", "radius": 1.874207,
           "edges": [{"near": [2.821112, -6.228842, 0.0]}], "line": 6}
         ],
         "result": "blend1"
        }"#,
    )
    .unwrap();
    let built = build_result(&cylinder).unwrap();
    let mass = kern_topo::measure(&built.shape).unwrap();
    assert_close(mass.volume, 24493.209424961093, "cylinder volume");
    assert_close(mass.area, 5453.052182702587, "cylinder area");
}

#[test]
fn a_chamfer_ending_on_a_cylinder_cut_uses_the_exact_ellipse() {
    // `blend_0090` of seed 20261222: a box pocket cuts the top of a cylinder
    // with two holes, and the chamfered top edge runs out on the second hole's
    // cylindrical wall. The flat cuts that cylinder in an exact ellipse; the
    // line of tangency on the top face slides along the edge onto the hole rim.
    let recipe = Recipe::parse(
        r#"{
         "ops": [
          {"id": "base", "op": "cylinder", "radius": 15.267647,
           "height": 38.068977, "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
          {"id": "base_hole1", "op": "cylinder", "radius": 2.118528,
           "height": 42.068977, "at": [0.894411, -7.273819, -2.0],
           "dir": [0, 0, 1], "line": 2},
          {"id": "base_cut1", "op": "cut", "base": "base",
           "tools": ["base_hole1"], "line": 3},
          {"id": "base_hole2", "op": "cylinder", "radius": 3.248894,
           "height": 42.068977, "at": [-0.835837, 6.797461, -2.0],
           "dir": [0, 0, 1], "line": 4},
          {"id": "base_cut2", "op": "cut", "base": "base_cut1",
           "tools": ["base_hole2"], "line": 5},
          {"id": "t1", "op": "box", "size": [6.9257, 10.029489, 21.657254],
           "at": [-7.735837, -1.050362, 22.908899], "line": 6},
          {"id": "body1", "op": "cut", "base": "base_cut2",
           "tools": ["t1"], "line": 7},
          {"id": "blend1", "op": "chamfer", "base": "body1", "distance": 0.171397,
           "edges": [{"near": [-0.810137, 1.249153, 38.068977]}], "line": 8}
         ],
         "result": "blend1"
        }"#,
    )
    .unwrap();
    let built = build_result(&recipe).unwrap();
    let mass = kern_topo::measure(&built.shape).unwrap();
    // FreeCAD 1.1 references for this shape.
    assert_close(mass.volume, 25252.486940095096, "volume");
    assert_close(mass.area, 6586.2803766861225, "area");
}

#[test]
fn a_smooth_edge_in_a_multi_edge_blend_is_left_alone() {
    // OCCT ignores an edge whose two faces meet smoothly when the same call
    // names another edge it can blend, and only fails when no named edge can
    // be blended. A filleted cylinder rim leaves a tangent circle between the
    // torus and the cylinder wall; blending it together with the bottom rim
    // must blend the bottom rim and leave the tangent circle alone.
    let variants = [
        (
            r#""op": "fillet", "radius": 0.5"#,
            6266.669352096518,
            1843.948065904429,
        ),
        (
            r#""op": "chamfer", "distance": 0.5"#,
            6262.279579728601,
            1838.814757319504,
        ),
    ];
    for (blend, want_volume, want_area) in variants {
        let text = format!(
            r#"{{
             "ops": [
              {{"id": "base", "op": "cylinder", "radius": 10, "height": 20,
               "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1}},
              {{"id": "b1", "op": "fillet", "base": "base", "radius": 1.0,
               "edges": [{{"near": [8.660254037844387, 5, 20]}}], "line": 2}},
              {{"id": "b2", {blend}, "base": "b1",
               "edges": [{{"near": [8.660254037844387, 5, 19]}},
                         {{"near": [8.660254037844387, 5, 0]}}], "line": 3}}
             ],
             "result": "b2"
            }}"#
        );
        let recipe = Recipe::parse(&text).unwrap();
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        // FreeCAD 1.1 references for the same blends.
        assert_close(mass.volume, want_volume, "volume");
        assert_close(mass.area, want_area, "area");
    }
    let single = Recipe::parse(
        r#"{
         "ops": [
          {"id": "base", "op": "cylinder", "radius": 10, "height": 20,
           "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
          {"id": "b1", "op": "fillet", "base": "base", "radius": 1.0,
           "edges": [{"near": [8.660254037844387, 5, 20]}], "line": 2},
          {"id": "b2", "op": "fillet", "base": "b1", "radius": 0.5,
           "edges": [{"near": [8.660254037844387, 5, 19]}], "line": 3}
         ],
         "result": "b2"
        }"#,
    )
    .unwrap();
    let error = build_result(&single).expect_err("a tangent edge alone has no corner to blend");
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
    assert!(
        error.message.contains("meet tangentially"),
        "the refusal names the smooth faces: {}",
        error.message
    );
}
