//! The second half checks the advice of `suggest.rs`: every refusal an AI can
//! cause by a slip names the operation, the field and a fix that works.
//!
//! Round 30 error texts: the refusal must name the real cause in the user's
//! terms. These four checks were written when the cases refused; worker 4's
//! round-30 kernel fixes made two of them build correctly instead (the
//! near-identical sphere fuse and the 1e-6 mm plate, which now meshes), and
//! the torus-inside-cylinder fuse now returns the cylinder union exactly. The
//! checks below keep the truthful wording where a case still refuses and
//! assert the exact corrected result where it now builds:
//!
//! * an `all_edges` fillet that is too large is `FILLET_TOO_LARGE`, not a
//!   `SELECTOR_AMBIGUOUS` "near selector point" the recipe never wrote;
//! * a `fuse` refusal talks about the fuse and the other body, not a cut and
//!   its cutting feature;
//! * a sphere fuse 1e-7 apart builds the exact one-solid union; a fuse closer
//!   than the probes can resolve refuses by name without claiming the centres
//!   coincide;
//! * a thin plate at the 1e-6 mm minimum length meshes cleanly instead of
//!   failing with "a face on an open surface has no boundary".
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{MeshKind, Recipe, build_result, stl_options, write_mesh_file};
use kern_topo::{measure, validate};

fn build_error(source: &str) -> kern_script::KernelError {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    build_result(&recipe).expect_err("the recipe is refused")
}

#[test]
fn an_all_edges_fillet_that_is_too_large_is_fillet_too_large() {
    let error = build_error(
        r#"{"ops": [
            {"id": "box", "op": "box", "size": [20, 20, 20], "line": 1},
            {"id": "part", "op": "fillet", "base": "box", "radius": 10.0,
             "edges": [{"all_edges": true}], "line": 2}
        ], "result": "part"}"#,
    );
    assert_eq!(error.code.as_str(), "FILLET_TOO_LARGE");
    assert_eq!(error.op, "part");
    assert_eq!(error.line, 2);
    assert!(error.message.contains("radius = 10"), "{}", error.message);
    assert!(error.message.contains("too large"), "{}", error.message);
    assert!(
        !error.message.contains("near selector"),
        "the recipe has no near selector: {}",
        error.message
    );
    assert!(
        !error.message.contains("passes through the selector point"),
        "{}",
        error.message
    );
}

#[test]
fn a_fuse_refusal_talks_about_the_fuse_not_a_cut() {
    // The round-30 can+ring fuse this used to use now returns the cylinder
    // union exactly (1 solid, 3 faces, volume 1690*pi), so use another still
    // refused fuse: a small sphere touching a torus (scorecard s4_0337 t1).
    let error = build_error(
        r#"{"ops": [
            {"id": "a", "op": "sphere", "radius": 0.0418, "at": [0, 0, 0], "line": 1},
            {"id": "b", "op": "torus", "radius1": 0.0956, "radius2": 0.0378,
             "at": [0.009231, 0.079063, 0], "line": 2},
            {"id": "part", "op": "fuse", "base": "a", "tools": ["b"], "line": 3}
        ], "result": "part"}"#,
    );
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
    assert!(
        error.message.contains("left after the fuse"),
        "{}",
        error.message
    );
    assert!(
        !error.message.contains("left after the boolean"),
        "{}",
        error.message
    );
    assert!(
        !error.message.contains("after the cut"),
        "{}",
        error.message
    );
    assert!(
        !error.message.contains("cutting feature"),
        "{}",
        error.message
    );
    assert!(
        !error.message.contains("other feature"),
        "{}",
        error.message
    );
}

#[test]
fn a_sphere_fuse_within_1e_7_builds_and_tiny_refuses_by_name() {
    let parse = |offset: f64| {
        Recipe::parse(&format!(
            r#"{{"ops": [
                {{"id": "a", "op": "sphere", "radius": 10, "at": [0, 0, 0], "line": 1}},
                {{"id": "b", "op": "sphere", "radius": 10, "at": [{offset:e}, 0, 0], "line": 2}},
                {{"id": "part", "op": "fuse", "base": "a", "tools": ["b"], "line": 3}}
            ], "result": "part"}}"#
        ))
        .expect("the recipe parses")
    };
    // 1e-7 apart is well above the probe resolution: the two spheres fuse to
    // one exact lens-ended solid, not a refusal claiming the centres coincide.
    let built = build_result(&parse(1e-7)).expect("spheres 1e-7 apart fuse");
    validate(&built.shape).expect("the 1e-7 sphere fuse is a valid solid");
    assert_eq!(built.shape.solids().len(), 1);
    assert_eq!(built.shape.faces().len(), 2);
    let mass = measure(&built.shape).expect("the 1e-7 sphere fuse measures");
    let (r, d) = (10.0_f64, 1e-7_f64);
    let sphere = 4.0 / 3.0 * std::f64::consts::PI * r.powi(3);
    let lens = std::f64::consts::PI * (4.0 * r + d) * (2.0 * r - d).powi(2) / 12.0;
    let union = 2.0 * sphere - lens;
    assert!(
        (mass.volume - union).abs() <= 1e-10 * union,
        "volume {} vs {union}",
        mass.volume
    );
    // Closer than the probes can resolve the lens is refused cleanly, and the
    // message asks for concentric spheres instead of claiming they coincide.
    let error = build_result(&parse(1e-10)).expect_err("a 1e-10 sliver is refused");
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
    assert!(
        error.message.contains("make them concentric"),
        "{}",
        error.message
    );
    assert!(
        error.message.contains("move them at least"),
        "{}",
        error.message
    );
    assert!(
        !error.message.contains("centres coincide"),
        "the centres are 1e-10 apart: {}",
        error.message
    );
}

#[test]
fn a_thin_plate_meshes_to_a_closed_stl() {
    let recipe = Recipe::parse(
        r#"{"ops": [
            {"id": "plate", "op": "box", "size": [0.000001, 20, 10], "at": [0, 0, 0], "line": 1}
        ], "result": "plate"}"#,
    )
    .expect("the recipe parses");
    let built = build_result(&recipe).expect("the thin plate itself is a valid solid");
    validate(&built.shape).expect("the thin plate is valid");
    let out =
        std::env::temp_dir().join(format!("kern_error_texts_thin_{}.stl", std::process::id()));
    let options = stl_options(&built.shape, Some(0.05), Some(0.5), None);
    let written = write_mesh_file(&built.shape, "plate", &out, &options, MeshKind::Stl)
        .expect("the 1e-6 mm plate meshes with exact-coordinate vertex welding");
    let text = std::fs::read_to_string(&out).expect("the STL file was written");
    let _ = std::fs::remove_file(&out);
    assert_eq!(written.triangles, 12, "a sharp plate is 12 triangles");
    assert_eq!(
        written.mesh_vertices, 8,
        "the two faces keep their own vertices"
    );
    assert!(text.starts_with("solid "), "ASCII STL header");
    assert_eq!(text.matches("facet normal").count(), 12, "12 facets");
}

/// Parse and build, and give the refusal of whichever step refuses.
fn refusal(source: &str) -> kern_script::KernelError {
    match Recipe::parse(source) {
        Ok(recipe) => build_result(&recipe).expect_err("the recipe is refused"),
        Err(error) => error,
    }
}

/// `op` on line 2, after a 40 x 30 x 5 plate.
fn on_plate(op: &str) -> String {
    format!(
        r#"{{"ops": [
            {{"id": "plate", "op": "box", "size": [40, 30, 5], "line": 1}},
            {{"id": "part", "line": 2, {op}}}
        ]}}"#
    )
}

/// Each slip on line 2 must be blamed on `part`, line 2, with its code, and
/// the message must hold every listed text.
#[test]
fn slips_name_the_operation_the_field_and_the_fix() {
    let cases: &[(&str, &str, &[&str])] = &[
        // Operation names.
        (
            r#""op": "cylindr", "radius": 1, "height": 1"#,
            "BAD_INPUT",
            &["did you mean 'cylinder'?"],
        ),
        (
            r#""op": "Box", "size": [1, 2, 3]"#,
            "BAD_INPUT",
            &["did you mean 'box'?"],
        ),
        (
            r#""op": "extrude", "polygon": []"#,
            "BAD_INPUT",
            &["did you mean 'prism'?", "'vector', 'polygon'"],
        ),
        (
            r#""op": "union", "base": "plate""#,
            "BAD_INPUT",
            &["did you mean 'fuse'?"],
        ),
        (
            r#""op": "frobnicate""#,
            "BAD_INPUT",
            &["The operations are: box, cylinder"],
        ),
        (
            r#""type": "box", "size": [1, 2, 3]"#,
            "BAD_INPUT",
            &["missing field `op`", "Rename 'type': write \"op\": \"box\""],
        ),
        // Field names.
        (
            r#""op": "sphere", "radus": 5"#,
            "BAD_INPUT",
            &["'radus'", "Did you mean 'radius'?"],
        ),
        (
            r#""op": "sphere", "diameter": 5"#,
            "BAD_INPUT",
            &["Did you mean 'radius' (the radius is half the diameter)?"],
        ),
        (
            r#""op": "sphere", "radius": 5, "center": [0, 0, 0]"#,
            "BAD_INPUT",
            &["Did you mean 'at'?"],
        ),
        (
            r#""op": "rotate", "base": "plate", "angle": 30"#,
            "BAD_INPUT",
            &["Did you mean 'angle_deg'"],
        ),
        (
            r#""op": "shell", "base": "plate", "thickness": 1, "faces": []"#,
            "BAD_INPUT",
            &["Did you mean 'open_faces'?"],
        ),
        (
            r#""op": "fillet", "base": "plate", "radius": 1, "edges": [{"point": [0, 0, 1]}]"#,
            "BAD_INPUT",
            &["Did you mean 'near'"],
        ),
        // Missing fields: all of them at once, with their types.
        (
            r#""op": "cylinder""#,
            "BAD_INPUT",
            &[
                "missing field `radius`",
                "'radius', a number; and 'height', a number",
            ],
        ),
        (
            r#""op": "revolve", "polygon": [[5, 0, 0], [9, 0, 0], [9, 0, 9]]"#,
            "BAD_INPUT",
            &["missing field `angle_deg`", "360"],
        ),
        (
            r#""op": "linear", "base": "plate", "tool": "plate", "count": 2, "step": [9, 0, 0]"#,
            "BAD_INPUT",
            &["missing field `mode`", "\"cut\" or \"fuse\""],
        ),
        // Wrong types.
        (
            r#""op": "box", "size": 10"#,
            "BAD_INPUT",
            &["'size' must be three numbers [x, y, z], not 10"],
        ),
        (
            r#""op": "box", "size": [10, 10]"#,
            "BAD_INPUT",
            &["'size' has an invalid length 2"],
        ),
        (
            r#""op": "box", "size": [1, 2, 3], "at": {"x": 4, "y": 5, "z": 6}"#,
            "BAD_INPUT",
            &["'at'", "Write [4, 5, 6]"],
        ),
        (
            r#""op": "cylinder", "radius": 1, "height": 5, "dir": "-x""#,
            "BAD_INPUT",
            &["'dir'", "write [-1, 0, 0]"],
        ),
        (
            r#""op": "cylinder", "radius": "5mm", "height": 5"#,
            "BAD_INPUT",
            &["ops[1].radius", "Units are not written", "write 5."],
        ),
        (
            r#""op": "cut", "base": "plate", "tools": "plate""#,
            "BAD_INPUT",
            &["'tools' must be a list of ids", "Write [\"plate\"]"],
        ),
        (
            r#""op": "fillet", "base": "plate", "radius": 1, "edges": "all""#,
            "BAD_INPUT",
            &[
                "'edges' must be a list of selectors",
                "[{\"all_edges\": true}]",
            ],
        ),
        (
            r#""op": "fillet", "base": "plate", "radius": 1, "edges": ["plate.edge#2"]"#,
            "BAD_INPUT",
            &["'edges[0]' must be a selector", "not by name", "edge_list"],
        ),
        (
            r#""op": "fillet", "base": "plate", "radius": 1, "edges": [[0, 0, 1]]"#,
            "BAD_INPUT",
            &["Write {\"near\": [0,0,1]}"],
        ),
        (
            r#""op": "fillet", "base": "plate", "radius": 1, "edges": [{"near": "plate.edge"}]"#,
            "BAD_INPUT",
            &["'edges[0].near'", "not by name"],
        ),
        (
            r#""op": "sphere", "radius": null"#,
            "BAD_INPUT",
            &["'radius' must be a number, not null"],
        ),
        (
            r#""op": "prism", "vector": [0, 0, 5], "polygon": [[0, 0], [1, 0], [1, 1]]"#,
            "BAD_INPUT",
            &["'polygon[0]' has an invalid length 2", "Points are 3D"],
        ),
        (
            r#""op": "linear", "base": "plate", "tool": "plate", "count": 2.5, "step": [9, 0, 0], "mode": "cut""#,
            "BAD_INPUT",
            &["'count' must be a whole number, not 2.5"],
        ),
        (
            r#""op": "linear", "base": "plate", "tool": "plate", "count": 2, "step": [9, 0, 0], "mode": "add""#,
            "BAD_INPUT",
            &["'mode' has the unknown variant `add`", "use \"fuse\""],
        ),
        // References.
        (
            r#""op": "translate", "base": "plat", "offset": [1, 0, 0]"#,
            "UNKNOWN_REFERENCE",
            &["Did you mean 'plate'?", "The earlier ids are: plate"],
        ),
        (
            r#""op": "translate", "base": "part", "offset": [1, 0, 0]"#,
            "UNKNOWN_REFERENCE",
            &["cannot read its own id"],
        ),
        // Selectors: which one is off, and the point that works.
        (
            r#""op": "fillet", "base": "plate", "radius": 1, "edges": [{"near": [0, 0, 2.5]}, {"near": [40, 31, 2.5]}]"#,
            "SELECTOR_NO_MATCH",
            &["edges[1].near = [40, 31, 2.5]", "[40, 30, 2.5] (1 mm away)"],
        ),
        (
            r#""op": "fillet", "base": "plate", "radius": 1, "edges": [{"near": [0, 0, 0]}]"#,
            "SELECTOR_AMBIGUOUS",
            &["edges[0].near", "[20, 0, 0]", "[0, 15, 0]", "[0, 0, 2.5]"],
        ),
        (
            r#""op": "fillet", "base": "plate", "radius": 1, "edges": [{"near": [0, 0, 2.5]}, {"near": [0, 0, 3]}]"#,
            "SELECTOR_NO_MATCH",
            &["edges[0] and edges[1] pick the same edge"],
        ),
        (
            r#""op": "shell", "base": "plate", "thickness": 1, "open_faces": [{"near": [20, 15, 4]}]"#,
            "SELECTOR_NO_MATCH",
            &["open_faces[0].near", "[20, 15, 5] (1 mm away)"],
        ),
        (
            r#""op": "hole", "base": "plate", "diameter": 4, "at": [20, 15, 3]"#,
            "BAD_INPUT",
            &[
                "x 0 to 40, y 0 to 30, z 0 to 5 mm",
                "[20, 15, 5] (2 mm away)",
            ],
        ),
        // Profiles.
        (
            r#""op": "revolve", "angle_deg": 360, "polygon": [[5, 0, 0], [9, 0, 0], [9, 9, 0]]"#,
            "BAD_INPUT",
            &["'polygon' that cannot be used", "[radius, 0, z]"],
        ),
        (
            r#""op": "revolve", "angle_deg": 360, "polygon": [[-5, 0, 0], [5, 0, 0], [5, 0, 9]]"#,
            "BAD_INPUT",
            &["5 mm past the revolve axis"],
        ),
    ];
    for (op, code, texts) in cases {
        let error = refusal(&on_plate(op));
        assert_eq!(error.code.as_str(), *code, "{op}: {error}");
        assert_eq!(
            (error.op.as_str(), error.line),
            ("part", 2),
            "{op}: {error}"
        );
        for text in *texts {
            assert!(
                error.message.contains(text),
                "{op}: no {text:?} in: {error}"
            );
        }
    }
}

#[test]
fn a_recipe_of_the_wrong_shape_says_what_a_recipe_is() {
    for (source, texts) in [
        ("", &["The file is empty"][..]),
        ("{'ops': []}", &["double quotes"]),
        ("{\"ops\": [\n // a box\n ]}", &["no comments"]),
        ("{\"ops\": [{\"id\": \"a\"", &["closing ] or } is missing"]),
        ("{\"ops\": [{\"id\": \"a\"},]}", &["Remove the comma"]),
        (
            r#"[{"id": "a", "op": "box", "size": [1, 1, 1]}]"#,
            &["not a list", "under \"ops\""],
        ),
        ("{}", &["missing field `ops`"]),
        (r#"{"operations": []}"#, &["Did you mean 'ops'?"]),
        (r#"{"ops": [], "units": "mm"}"#, &["always mm"]),
        (
            r#"{"ops": [{"op": "box", "size": [1, 1, 1]}]}"#,
            &["ops[0]", "missing field `id`"],
        ),
        (
            r#"{"ops": [{"id": 1, "op": "box", "size": [1, 1, 1]}]}"#,
            &["ops[0]", "\"id\": \"1\""],
        ),
        (
            r#"{"params": {"width": 4}, "ops": [{"id": "a", "op": "box", "size": ["widht", 1, 1]}]}"#,
            &["ops[0].size[0]", "Did you mean 'width'?"],
        ),
        (
            r#"{"ops": [{"id": "a", "op": "box", "size": [1, 1, 1]}, {"id": "p", "op": "cut", "base": "a", "tools": ["b"]}, {"id": "b", "op": "sphere", "radius": 1}]}"#,
            &["'b' is made further down: move that operation above 'p'"],
        ),
    ] {
        let error = refusal(source);
        for text in texts {
            assert!(
                error.message.contains(text),
                "{source}: no {text:?} in: {error}"
            );
        }
    }
}

/// The size a refusal recommends is a promise: put it in the recipe and it
/// must build.
#[test]
fn the_recommended_blend_size_builds() {
    for (kind, field, rest) in [
        ("fillet", "radius", r#""edges": [{"near": [20, 0, 5]}]"#),
        ("fillet", "radius", r#""edges": [{"all_edges": true}]"#),
        ("chamfer", "distance", r#""edges": [{"near": [20, 0, 5]}]"#),
        (
            "shell",
            "thickness",
            r#""open_faces": [{"near": [20, 15, 5]}]"#,
        ),
    ] {
        let recipe = |size: &str| {
            on_plate(&format!(
                r#""op": "{kind}", "base": "plate", "{field}": {size}, {rest}"#
            ))
        };
        let error = refusal(&recipe("50"));
        let lead = format!("Tried here: {field} = ");
        let (_, tail) = error
            .message
            .split_once(&lead)
            .unwrap_or_else(|| panic!("{kind}: {error}"));
        let (size, _) = tail.split_once(' ').unwrap();
        assert!(size.parse::<f64>().unwrap() >= 1.0, "{kind}: {error}");
        let again = Recipe::parse(&recipe(size)).unwrap();
        build_result(&again).unwrap_or_else(|error| panic!("{kind} {size}: {error}"));
    }
}

/// `docs/for-ai.md` says any numeric field may be an expression; the whole
/// number fields used to refuse every one.
#[test]
fn a_count_may_be_an_expression() {
    let recipe = Recipe::parse(
        r#"{"params": {"n": 3}, "ops": [
            {"id": "a", "op": "box", "size": [1, 1, 1]},
            {"id": "row", "op": "linear", "base": "a", "tool": "a", "count": "n + 1",
             "step": [2, 0, 0], "mode": "fuse"}
        ]}"#,
    )
    .unwrap();
    assert_eq!(build_result(&recipe).unwrap().shape.solid_count(), 4);
}

/// A misspelled bound used to be dropped, so the rule passed unchecked.
#[test]
fn a_misspelled_rule_field_is_refused_not_ignored() {
    let recipe = Recipe::parse(&on_plate(r#""op": "sphere", "radius": 5"#)).unwrap();
    let error = kern_script::run_checks(
        &recipe,
        r#"{"rules": [{"type": "volume", "min": 1, "maximum": 2}]}"#,
    )
    .unwrap_err();
    assert_eq!(error.code.as_str(), "BAD_INPUT");
    assert!(error.message.contains("`maximum`"), "{error}");
    assert!(!error.message.contains("not valid JSON"), "{error}");
}

/// A crossing outline is the recipe's fault, and used to be reported as "a
/// kernel limit on this shape rather than a malformed recipe".
#[test]
fn a_crossing_outline_is_blamed_on_its_sides() {
    let error = refusal(
        r#"{"ops": [{"id": "p", "op": "prism", "vector": [0, 0, 5], "line": 1, "polygon":
            [[0, 0, 0], [20, 0, 0], [20, 10, 0], [5, -5, 0], [0, 10, 0]]}]}"#,
    );
    assert_eq!(error.code.as_str(), "INVALID_RESULT");
    for text in [
        "'polygon' of 'p'",
        "[0, 0, 0] to [20, 0, 0]",
        "[20, 10, 0] to [5, -5, 0]",
    ] {
        assert!(error.message.contains(text), "no {text:?} in: {error}");
    }
    assert!(!error.message.contains("kernel limit"), "{error}");
}

/// Deep nesting used to overflow the stack and kill the process.
#[test]
fn a_huge_expression_is_refused_not_a_crash() {
    for text in [
        format!("{}1{}", "(".repeat(100_000), ")".repeat(100_000)),
        "-".repeat(100_000) + "1",
        "1+".repeat(100_000) + "1",
    ] {
        let error = Recipe::parse(&format!(
            r#"{{"ops": [{{"id": "a", "op": "sphere", "radius": "{text}"}}]}}"#
        ))
        .unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("at most 400"), "{error}");
        assert!(error.message.len() < 1000);
    }
}
