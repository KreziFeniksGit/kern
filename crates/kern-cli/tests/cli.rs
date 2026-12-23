//! End-to-end tests of the `kern` binary against the command-line contract.
//!
//! These tests treat the program as the judge does: they start it, look at the
//! exit code, and read stdout. That is the only proof that the contract holds.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

/// A fresh folder under the system temp directory, emptied first.
fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kern-cli-{}", std::process::id()));
    let dir = dir.join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Run the binary with the given arguments.
fn kern(args: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kern"))
        .args(args)
        .output()
        .expect("the kern binary must start")
}

/// Parse stdout as the single JSON line the contract asks for.
fn sole_json_line(output: &Output) -> Value {
    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    let lines: Vec<&str> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(lines.len(), 1, "expected one JSON line, got: {stdout:?}");
    serde_json::from_str(lines[0]).unwrap_or_else(|error| {
        panic!("stdout is not JSON ({error}): {:?}", lines[0]);
    })
}

/// `kern run <recipe> --out <step>`, returning the output.
fn run(recipe: &Path, out: &Path) -> Output {
    kern(&[
        "run".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        out.as_os_str(),
    ])
}

const BOX: &str =
    r#"{"ops": [{"id": "a", "line": 1, "op": "box", "size": [40, 30, 3]}], "result": "a"}"#;

#[test]
fn a_valid_recipe_builds_a_box_and_writes_a_step_file() {
    let dir = temp_dir("valid");
    let recipe = dir.join("recipe.json");
    let step = dir.join("out.step");
    std::fs::write(&recipe, BOX).unwrap();

    let output = run(&recipe, &step);
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout.is_empty(), "success prints nothing");
    let text = std::fs::read_to_string(&step).unwrap();
    assert!(text.starts_with("ISO-10303-21;"));
    assert!(text.contains("MANIFOLD_SOLID_BREP"));
}

#[test]
fn a_reference_to_a_missing_shape_is_blamed_on_the_right_line() {
    let dir = temp_dir("reference");
    let recipe = dir.join("recipe.json");
    let step = dir.join("out.step");
    std::fs::write(
        &recipe,
        r#"{"ops": [
            {"id": "plate", "line": 1, "op": "box", "size": [10, 10, 10]},
            {"id": "part", "line": 2, "op": "cut", "base": "plate", "tools": ["nope"]}
        ], "result": "part"}"#,
    )
    .unwrap();

    let output = run(&recipe, &step);
    assert_eq!(output.status.code(), Some(1));
    let reply = sole_json_line(&output);
    assert_eq!(reply["error"]["code"], "UNKNOWN_REFERENCE");
    assert_eq!(reply["error"]["op"], "part");
    assert_eq!(reply["error"]["line"], 2);
    assert!(!step.exists());
}

#[test]
fn a_missing_recipe_file_is_bad_input() {
    let dir = temp_dir("missing");
    let output = run(&dir.join("nothing.json"), &dir.join("out.step"));
    assert_eq!(output.status.code(), Some(1));
    let reply = sole_json_line(&output);
    assert_eq!(reply["error"]["code"], "BAD_INPUT");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("cannot read")
    );
}

#[test]
fn broken_json_is_bad_input_and_names_the_reason() {
    let dir = temp_dir("broken");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, "{\"ops\": [").unwrap();
    let output = run(&recipe, &dir.join("out.step"));
    assert_eq!(output.status.code(), Some(1));
    let reply = sole_json_line(&output);
    assert_eq!(reply["error"]["code"], "BAD_INPUT");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("not valid JSON")
    );
}

#[test]
fn no_arguments_is_a_usage_error_not_a_crash() {
    let output = kern(&[]);
    assert_eq!(output.status.code(), Some(2));
    let reply = sole_json_line(&output);
    assert_eq!(reply["error"]["code"], "BAD_INPUT");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("usage")
    );
}

#[test]
fn an_unknown_command_is_a_usage_error_with_a_suggestion() {
    let output = kern(&["bulid".as_ref()]);
    assert_eq!(output.status.code(), Some(2));
    let reply = sole_json_line(&output);
    assert_eq!(reply["error"]["code"], "BAD_INPUT");
    // No recipe line is to blame, so the key is omitted rather than reported as 0.
    assert!(reply["error"].get("line").is_none(), "{reply}");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("did you mean 'build'"),
        "{reply}"
    );
}

#[test]
fn out_without_a_path_is_a_usage_error() {
    let dir = temp_dir("out");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();
    let output = kern(&["run".as_ref(), recipe.as_os_str(), "--out".as_ref()]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(sole_json_line(&output)["error"]["code"], "BAD_INPUT");
}

#[test]
fn a_recipe_refusal_exits_one_and_a_usage_error_exits_two() {
    // The judge contract fixes exit 1 for a recipe the kernel refuses; a
    // mistyped flag is a different failure and exits 2.
    let dir = temp_dir("exit-codes");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, r#"{"ops": [], "result": "a"}"#).unwrap();
    let refused = kern(&[
        "run".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        dir.join("out.step").as_os_str(),
    ]);
    assert_eq!(refused.status.code(), Some(1));
    let usage = kern(&["run".as_ref(), "--wat".as_ref()]);
    assert_eq!(usage.status.code(), Some(2));
}

#[test]
fn every_command_has_its_own_help() {
    let dir = temp_dir("help");
    for command in [
        "build", "run", "measure", "inspect", "check", "mesh", "read", "render", "help",
    ] {
        let direct = kern(&[command.as_ref(), "--help".as_ref()]);
        assert_eq!(direct.status.code(), Some(0), "{command} --help");
        let text = String::from_utf8(direct.stdout).unwrap();
        assert!(
            text.starts_with(&format!("usage: kern {command}")),
            "{command} --help printed {text:?}"
        );

        let through_help = kern(&["help".as_ref(), command.as_ref()]);
        assert_eq!(through_help.status.code(), Some(0), "help {command}");
        assert_eq!(String::from_utf8(through_help.stdout).unwrap(), text);
    }
    // A directory is irrelevant to help: it must not read a recipe.
    let output = kern(&[
        "build".as_ref(),
        dir.join("nothing.json").as_os_str(),
        "--help".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn build_writes_step_and_stl_from_one_recipe() {
    let dir = temp_dir("build");
    let recipe = dir.join("recipe.json");
    let step = dir.join("part.step");
    let stl = dir.join("part.stl");
    std::fs::write(&recipe, BOX).unwrap();

    let output = kern(&[
        "build".as_ref(),
        recipe.as_os_str(),
        "-o".as_ref(),
        step.as_os_str(),
        "--stl".as_ref(),
        stl.as_os_str(),
        "--deflection".as_ref(),
        "0.01".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    assert!(output.stdout.is_empty(), "success prints nothing");
    let text = std::fs::read_to_string(&step).unwrap();
    assert!(text.starts_with("ISO-10303-21;"));
    let mesh = std::fs::read_to_string(&stl).unwrap();
    assert!(mesh.starts_with("solid kern\n"));
    assert_eq!(mesh.matches("facet normal").count(), 12);
}

#[test]
fn build_needs_an_output_and_refuses_one_that_is_not_asked_for() {
    let dir = temp_dir("build-output");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();

    let none = kern(&["build".as_ref(), recipe.as_os_str()]);
    assert_eq!(none.status.code(), Some(2));
    assert!(
        sole_json_line(&none)["error"]["message"]
            .as_str()
            .unwrap()
            .contains("no output asked for")
    );

    let step = dir.join("part.step");
    let deflection = kern(&[
        "build".as_ref(),
        recipe.as_os_str(),
        "-o".as_ref(),
        step.as_os_str(),
        "--deflection".as_ref(),
        "0.1".as_ref(),
    ]);
    assert_eq!(deflection.status.code(), Some(2));
    assert!(!step.exists(), "a refused command writes nothing");
}

#[test]
fn measure_prints_mass_properties() {
    let dir = temp_dir("measure");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();
    let output = kern(&["measure".as_ref(), recipe.as_os_str()]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    let reply = sole_json_line(&output);
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["result"], "a");
    assert!(
        (reply["volume"].as_f64().unwrap() - 3600.0).abs() < 1e-9,
        "{reply}"
    );
    assert!(
        (reply["area"].as_f64().unwrap() - 2820.0).abs() < 1e-9,
        "{reply}"
    );
}

#[test]
fn inspect_lists_every_operation() {
    let dir = temp_dir("inspect");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();
    let output = kern(&["inspect".as_ref(), recipe.as_os_str()]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("a"), "{text:?}");
    assert!(text.contains("box"), "{text:?}");
}

#[test]
fn check_passes_and_fails_with_exit_codes() {
    let dir = temp_dir("check");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();

    let passing = dir.join("pass.json");
    std::fs::write(
        &passing,
        r#"{"rules": [{"type": "volume", "min": 3500, "max": 3700}]}"#,
    )
    .unwrap();
    let output = kern(&[
        "check".as_ref(),
        recipe.as_os_str(),
        "--rules".as_ref(),
        passing.as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);

    let failing = dir.join("fail.json");
    std::fs::write(
        &failing,
        r#"{"rules": [{"type": "volume", "min": 10, "max": 20}]}"#,
    )
    .unwrap();
    let output = kern(&[
        "check".as_ref(),
        recipe.as_os_str(),
        "--rules".as_ref(),
        failing.as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("volume"), "{text:?}");
}

#[test]
fn a_recipe_error_names_its_line_and_a_suggestion() {
    let dir = temp_dir("line-and-suggestion");
    let recipe = dir.join("recipe.json");
    let step = dir.join("out.step");
    std::fs::write(
        &recipe,
        r#"{"ops": [
            {"id": "plate", "line": 4, "op": "box", "size": [10, 10, 10]},
            {"id": "part", "line": 9, "op": "cut", "base": "plate", "tools": ["nope"]}
        ], "result": "part"}"#,
    )
    .unwrap();
    let output = run(&recipe, &step);
    assert_eq!(output.status.code(), Some(1));
    let reply = sole_json_line(&output);
    assert_eq!(reply["error"]["line"], 9);
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(message.contains("'nope'"), "{message}");
    assert!(message.contains("earlier"), "{message}");
}

#[test]
fn version_is_human_text_and_exits_zero() {
    let want = format!("kern {}\n", env!("CARGO_PKG_VERSION"));
    for flag in ["--version", "-V"] {
        let output = kern(&[flag.as_ref()]);
        assert_eq!(output.status.code(), Some(0), "{flag}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(stdout, want, "{flag}");
        assert!(output.stderr.is_empty(), "{flag}: {:?}", output.stderr);
    }
}

#[test]
fn mesh_writes_an_ascii_stl_with_one_facet_per_triangle() {
    let dir = temp_dir("mesh");
    let recipe = dir.join("recipe.json");
    let stl = dir.join("out.stl");
    std::fs::write(&recipe, BOX).unwrap();

    let output = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        stl.as_os_str(),
        "--deflection".as_ref(),
        "0.01".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout.is_empty(), "success prints nothing");
    let text = std::fs::read_to_string(&stl).unwrap();
    assert!(text.starts_with("solid kern\n"));
    // A box has six flat faces, two triangles each.
    assert_eq!(text.matches("facet normal").count(), 12);
    assert_eq!(text.matches("vertex ").count(), 36);
    assert!(text.ends_with("endsolid kern\n"));
}

#[test]
fn render_writes_a_png_and_prints_the_size() {
    let dir = temp_dir("render");
    let recipe = dir.join("recipe.json");
    let png = dir.join("out.png");
    std::fs::write(&recipe, BOX).unwrap();

    let output = kern(&[
        "render".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        png.as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("size X 40 x Y 30 x Z 3 mm"), "{stdout:?}");
    let bytes = std::fs::read(&png).unwrap();
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
}

#[test]
fn render_of_a_recipe_that_does_not_build_is_a_refusal_and_writes_nothing() {
    let dir = temp_dir("render-refused");
    let recipe = dir.join("recipe.json");
    let png = dir.join("out.png");
    std::fs::write(&recipe, r#"{"ops": [], "result": "a"}"#).unwrap();

    let output = kern(&[
        "render".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        png.as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(sole_json_line(&output)["ok"], false);
    assert!(!png.exists());
}

#[test]
fn a_step_file_is_read_and_written_again() {
    let dir = temp_dir("read");
    let recipe = dir.join("recipe.json");
    let first = dir.join("first.step");
    let second = dir.join("second.step");
    let third = dir.join("third.step");
    std::fs::write(&recipe, BOX).unwrap();
    assert!(run(&recipe, &first).status.success());

    let output = kern(&[
        "read".as_ref(),
        first.as_os_str(),
        "--out".as_ref(),
        second.as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    assert!(output.stdout.is_empty(), "success prints nothing");
    let text = std::fs::read_to_string(&second).unwrap();
    assert!(text.contains("MANIFOLD_SOLID_BREP"));
    assert_eq!(text.matches("ADVANCED_FACE").count(), 6);

    // The read shape is written with the same layout the reader understands,
    // so a second pass is also a closed solid.
    let output = kern(&[
        "read".as_ref(),
        second.as_os_str(),
        "--out".as_ref(),
        third.as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
}

#[test]
fn reading_a_file_that_is_not_step_is_a_clean_refusal() {
    let dir = temp_dir("read-bad");
    let input = dir.join("bad.step");
    let out = dir.join("out.step");
    std::fs::write(&input, "this is not STEP").unwrap();
    let output = kern(&[
        "read".as_ref(),
        input.as_os_str(),
        "--out".as_ref(),
        out.as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    let reply = sole_json_line(&output);
    assert_eq!(reply["error"]["code"], "BAD_INPUT");
    assert!(!out.exists());
}

const SPHERE: &str =
    r#"{"ops": [{"id": "a", "line": 1, "op": "sphere", "radius": 10}], "result": "a"}"#;

// Root cause: the default deflection came from the box around the vertices,
// and a sphere has one vertex, so it was meshed to a micron and never finished.
// The fixed FDM default has to leave a sphere with a sane triangle count.
#[test]
fn mesh_gives_a_sphere_a_printable_triangle_count() {
    let dir = temp_dir("mesh-sphere");
    let recipe = dir.join("recipe.json");
    let stl = dir.join("out.stl");
    std::fs::write(&recipe, SPHERE).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_kern"))
        .args([
            "mesh".as_ref(),
            recipe.as_os_str(),
            "--out".as_ref(),
            stl.as_os_str(),
        ])
        .spawn()
        .unwrap();
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > std::time::Duration::from_secs(120) {
            child.kill().unwrap();
            panic!("kern mesh did not finish on a plain sphere");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    assert!(status.success());
    let text = std::fs::read_to_string(&stl).unwrap();
    let facets = text.matches("endfacet").count();
    assert!((100..200_000).contains(&facets), "{facets} facets");
}

// The FDM default is a fixed chord tolerance, so the same part meshed without
// `--deflection` and with `--deflection 0.05` must produce the same STL.
#[test]
fn mesh_defaults_to_the_fdm_chord_tolerance() {
    let dir = temp_dir("mesh-default");
    let recipe = dir.join("recipe.json");
    let default_stl = dir.join("default.stl");
    let explicit_stl = dir.join("explicit.stl");
    std::fs::write(&recipe, SPHERE).unwrap();
    let default = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        default_stl.as_os_str(),
    ]);
    assert!(
        default.status.success(),
        "{}",
        String::from_utf8_lossy(&default.stdout)
    );
    let explicit = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        explicit_stl.as_os_str(),
        "--deflection".as_ref(),
        "0.05".as_ref(),
    ]);
    assert!(
        explicit.status.success(),
        "{}",
        String::from_utf8_lossy(&explicit.stdout)
    );
    assert_eq!(
        std::fs::read(&default_stl).unwrap(),
        std::fs::read(&explicit_stl).unwrap()
    );
}

// Round 30: outside printer scale the default follows the bounding diagonal,
// so a 0.01 mm cube is not given a 0.05 mm chord (five times the whole part)
// and a 10 m part is not meshed at printer resolution.
#[test]
fn mesh_default_deflection_scales_for_micro_and_macro_parts() {
    let dir = temp_dir("mesh-scale-default");
    let micro = dir.join("micro.json");
    let micro_stl = dir.join("micro.stl");
    std::fs::write(
        &micro,
        r#"{"ops":[{"id":"part","op":"box","size":[0.01,0.01,0.01],"at":[0,0,0]}],"result":"part"}"#,
    )
    .unwrap();
    let output = kern(&[
        "mesh".as_ref(),
        micro.as_os_str(),
        "--out".as_ref(),
        micro_stl.as_os_str(),
        "--json".as_ref(),
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let reply = sole_json_line(&output);
    let deflection = reply["deflection"].as_f64().unwrap();
    let expected = 0.05 * (0.01 * 3.0_f64.sqrt()) / 10.0;
    assert!(
        (deflection - expected).abs() <= 1e-12 * expected,
        "micro default {deflection} vs {expected}"
    );
    assert_eq!(reply["triangles"], 12);

    let mac = dir.join("macro.json");
    let mac_stl = dir.join("macro.stl");
    std::fs::write(
        &mac,
        r#"{"ops":[{"id":"part","op":"box","size":[10000,1000,100],"at":[0,0,0]}],"result":"part"}"#,
    )
    .unwrap();
    let output = kern(&[
        "mesh".as_ref(),
        mac.as_os_str(),
        "--out".as_ref(),
        mac_stl.as_os_str(),
        "--json".as_ref(),
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let reply = sole_json_line(&output);
    let deflection = reply["deflection"].as_f64().unwrap();
    assert!(
        (0.4..0.6).contains(&deflection),
        "macro default {deflection}"
    );
    assert_eq!(reply["triangles"], 12);
}

#[test]
fn a_shape_that_cannot_be_meshed_leaves_the_output_alone() {
    let dir = temp_dir("mesh-refused");
    let recipe = dir.join("recipe.json");
    let stl = dir.join("out.stl");
    std::fs::write(&recipe, SPHERE).unwrap();
    let args = [
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        stl.as_os_str(),
        "--deflection".as_ref(),
        "1e-12".as_ref(),
    ];
    let output = kern(&args);
    assert!(!output.status.success());
    assert!(!stl.exists());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

    std::fs::write(&stl, "the previous export").unwrap();
    assert!(!kern(&args).status.success());
    assert_eq!(
        std::fs::read_to_string(&stl).unwrap(),
        "the previous export"
    );
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
}

#[test]
fn mesh_format_3mf_writes_a_valid_package_and_keeps_stl_unchanged() {
    let dir = temp_dir("mesh-3mf");
    let recipe = dir.join("recipe.json");
    let default_stl = dir.join("default.stl");
    let explicit_stl = dir.join("explicit.stl");
    let package = dir.join("part.3mf");
    std::fs::write(&recipe, BOX).unwrap();

    let default = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        default_stl.as_os_str(),
    ]);
    assert_eq!(
        default.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&default.stdout)
    );
    let explicit = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        explicit_stl.as_os_str(),
        "--format".as_ref(),
        "stl".as_ref(),
    ]);
    assert_eq!(
        explicit.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&explicit.stdout)
    );
    assert_eq!(
        std::fs::read(&explicit_stl).unwrap(),
        std::fs::read(&default_stl).unwrap()
    );
    assert!(
        std::fs::read_to_string(&default_stl)
            .unwrap()
            .starts_with("solid kern\n")
    );

    let output = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        package.as_os_str(),
        "--format=3mf".as_ref(),
        "--json".as_ref(),
    ]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let reply = sole_json_line(&output);
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["format"], "3mf");
    assert_eq!(reply["triangles"], 12);
    assert_eq!(reply["path"], package.to_str().unwrap());
    let bytes = std::fs::read(&package).unwrap();
    assert_eq!(reply["bytes"].as_u64().unwrap(), bytes.len() as u64);
    assert_eq!(&bytes[..4], &[0x50, 0x4B, 0x03, 0x04]);
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("3D/3dmodel.model"));
    assert!(text.contains("<model unit=\"millimeter\""));
    assert_eq!(text.matches("<triangle ").count(), 12);
}

#[test]
fn mesh_refuses_an_unknown_or_repeated_format_without_writing() {
    let dir = temp_dir("mesh-bad-format");
    let recipe = dir.join("recipe.json");
    let out = dir.join("out.3mf");
    std::fs::write(&recipe, BOX).unwrap();
    let bad = |extra: &[&str]| {
        let mut args: Vec<&std::ffi::OsStr> = vec![
            "mesh".as_ref(),
            recipe.as_os_str(),
            "--out".as_ref(),
            out.as_os_str(),
        ];
        args.extend(extra.iter().map(std::ffi::OsStr::new));
        kern(&args)
    };
    for extra in [
        vec!["--format", "obj"],
        vec!["--format", "STL"],
        vec!["--format="],
        vec!["--format", "stl", "--format", "3mf"],
        vec!["--format"],
    ] {
        let output = bad(&extra);
        assert_eq!(output.status.code(), Some(2), "{extra:?}: {output:?}");
        let reply = sole_json_line(&output);
        assert_eq!(reply["error"]["code"], "BAD_INPUT");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(
            message.contains("--format") || message.contains("format"),
            "{message}"
        );
        assert!(!out.exists(), "{extra:?} must not write a file");
    }
    let help = kern(&["mesh".as_ref(), "--help".as_ref()]);
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(text.contains("--format stl|3mf"), "{text}");
    assert!(text.contains("3MF"), "{text}");
}

#[test]
fn run_refuses_an_stl_output_and_names_the_mesh_command() {
    let dir = temp_dir("run-stl");
    let recipe = dir.join("recipe.json");
    let stl = dir.join("t.stl");
    let upper = dir.join("T.STL");
    std::fs::write(&recipe, BOX).unwrap();

    for out in [&stl, &upper] {
        let output = run(&recipe, out);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let reply = sole_json_line(&output);
        assert_eq!(reply["error"]["code"], "BAD_INPUT");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(message.contains("mesh"), "{message}");
        assert!(!out.exists(), "no STL or STEP text may be written");
    }
}

#[test]
fn build_does_not_write_step_text_into_an_stl_path() {
    let dir = temp_dir("build-stl");
    let recipe = dir.join("recipe.json");
    let out = dir.join("part.stl");
    std::fs::write(&recipe, BOX).unwrap();
    let output = kern(&[
        "build".as_ref(),
        recipe.as_os_str(),
        "-o".as_ref(),
        out.as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let reply = sole_json_line(&output);
    assert_eq!(reply["error"]["code"], "BAD_INPUT");
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(message.contains("--stl"), "{message}");
    assert!(!out.exists());
}

#[test]
fn run_and_mesh_agree_when_a_hole_is_tangent_to_a_side() {
    // `r/tangent_hole.json`: a vertical cylinder of radius 3 at (3, 10) cut
    // from a 20 x 20 x 5 box grazes the side x = 0. Both commands accept the
    // closed solid and write their file; the tangent contact is not a reason
    // for one of them to refuse while the other writes.
    let dir = temp_dir("tangent-agree");
    let recipe = dir.join("recipe.json");
    let step = dir.join("out.step");
    let stl = dir.join("out.stl");
    std::fs::write(
        &recipe,
        r#"{"ops": [
            {"id": "a", "line": 1, "op": "box", "size": [20, 20, 5], "at": [0, 0, 0]},
            {"id": "h", "line": 2, "op": "cylinder", "radius": 3, "height": 7,
             "at": [3, 10, -1], "dir": [0, 0, 1]},
            {"id": "p", "line": 3, "op": "cut", "base": "a", "tools": ["h"]}
        ]}"#,
    )
    .unwrap();
    let run_output = run(&recipe, &step);
    assert_eq!(
        run_output.status.code(),
        Some(0),
        "run: {}",
        String::from_utf8_lossy(&run_output.stdout)
    );
    assert!(step.exists());
    assert!(std::fs::metadata(&step).unwrap().len() > 0);
    let mesh_output = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        stl.as_os_str(),
    ]);
    assert_eq!(
        mesh_output.status.code(),
        Some(0),
        "mesh: {}",
        String::from_utf8_lossy(&mesh_output.stdout)
    );
    assert!(stl.exists());
    let text = std::fs::read_to_string(&stl).unwrap();
    assert!(text.starts_with("solid kern\n"));
    assert!(text.contains("endsolid kern"));
    let facets = text
        .lines()
        .filter(|line| line.contains("facet normal"))
        .count();
    assert!(facets > 0);
    assert_eq!(
        facets,
        text.lines()
            .filter(|line| line.contains("endfacet"))
            .count()
    );
}

#[test]
fn drawing_writes_a_face_section_and_projection_and_refuses_cleanly() {
    let dir = temp_dir("drawing");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();

    let face_dxf = dir.join("face.dxf");
    let face_out = kern(&[
        "drawing".as_ref(),
        recipe.as_os_str(),
        "--face".as_ref(),
        "a.zmax".as_ref(),
        "--out".as_ref(),
        face_dxf.as_os_str(),
    ]);
    assert_eq!(
        face_out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&face_out.stdout)
    );
    let face = sole_json_line(&face_out);
    assert_eq!(face["ok"], true);
    assert_eq!(face["mode"], "face");
    assert_eq!(face["format"], "dxf");
    assert_eq!(face["entities"]["line"], 4);
    assert!((face["area"].as_f64().unwrap() - 1200.0).abs() < 1e-9);
    assert!((face["perimeter"].as_f64().unwrap() - 140.0).abs() < 1e-9);
    let text = std::fs::read_to_string(&face_dxf).unwrap();
    assert!(text.contains("AC1009"));
    assert!(text.contains("0\nLINE\n"));
    assert!(text.ends_with("0\nEOF\n"));

    let section_svg = dir.join("section.svg");
    let section_out = kern(&[
        "drawing".as_ref(),
        recipe.as_os_str(),
        "--section".as_ref(),
        "x=20".as_ref(),
        "--out".as_ref(),
        section_svg.as_os_str(),
    ]);
    assert_eq!(section_out.status.code(), Some(0));
    let section = sole_json_line(&section_out);
    assert_eq!(section["mode"], "section");
    assert!((section["area"].as_f64().unwrap() - 90.0).abs() < 1e-9);
    assert!((section["perimeter"].as_f64().unwrap() - 66.0).abs() < 1e-9);
    let svg = std::fs::read_to_string(&section_svg).unwrap();
    assert!(svg.contains("<svg "));
    assert!(svg.contains("mm\""));
    assert_eq!(svg.matches("<path ").count(), 4);

    let view_svg = dir.join("view.svg");
    let view_out = kern(&[
        "drawing".as_ref(),
        recipe.as_os_str(),
        "--view".as_ref(),
        "front".as_ref(),
        "--hidden".as_ref(),
        "--out".as_ref(),
        view_svg.as_os_str(),
    ]);
    assert_eq!(view_out.status.code(), Some(0));
    let view = sole_json_line(&view_out);
    assert_eq!(view["mode"], "projection");
    assert_eq!(view["hidden"], true);
    assert!(view["hidden_length"].as_f64().unwrap() > 0.0);

    let missed = dir.join("missed.dxf");
    let missed_out = kern(&[
        "drawing".as_ref(),
        recipe.as_os_str(),
        "--section".as_ref(),
        "z=5".as_ref(),
        "--out".as_ref(),
        missed.as_os_str(),
    ]);
    assert_eq!(missed_out.status.code(), Some(1));
    let refusal = sole_json_line(&missed_out);
    assert_eq!(refusal["ok"], false);
    assert_eq!(refusal["error"]["code"], "EMPTY_RESULT");
    assert!(!missed.exists());

    let unknown_out = kern(&[
        "drawing".as_ref(),
        recipe.as_os_str(),
        "--face".as_ref(),
        "a.nowhere".as_ref(),
        "--out".as_ref(),
        missed.as_os_str(),
    ]);
    assert_eq!(unknown_out.status.code(), Some(1));
    assert_eq!(
        sole_json_line(&unknown_out)["error"]["code"],
        "SELECTOR_NO_MATCH"
    );

    let misuse_out = kern(&[
        "drawing".as_ref(),
        recipe.as_os_str(),
        "--face".as_ref(),
        "a.zmax".as_ref(),
        "--section".as_ref(),
        "z=1".as_ref(),
        "--out".as_ref(),
        missed.as_os_str(),
    ]);
    assert_eq!(misuse_out.status.code(), Some(2));
}
