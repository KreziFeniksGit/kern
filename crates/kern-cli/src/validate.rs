//! `kern validate`: parse and type-check a recipe, with a solid-count warning.
//!
//! The ordinary kernel commands stop at the first problem because a call that
//! cannot build has only one error line to print. An AI fixing a recipe wants
//! every problem in one pass, each with the operation, line, code, message and
//! a hint for the fix. This module drives the real parser one operation at a
//! time (so expressions, unknown fields and serde types are exactly the
//! parser's own checks) and the real `Recipe::validate` per operation for the
//! no-geometry value checks, then adds the cross-operation checks (ids and
//! references) over the whole recipe.
//!
//! When that pass finds no problem, the recipe is built once only to count the
//! solids in the result. A valid result with more than one separate solid gets
//! a warning and still exits 0 (print-in-place parts are intentional); a build
//! failure is not a validation problem, because geometry checks stay with
//! `measure` and `run` as before.

use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use kern_script::{
    ErrorCode, KernelError, OPERATIONS, Op, Recipe, build_result, field_suggestion, json_advice,
    nearest, solid_warnings, unknown_operation,
};
use serde_json::{Map, Value, json};

use super::{CliError, emit_json, parse_single_path};

/// Show a field name in a problem message, shortened when it is enormous, so
/// one bad key cannot turn the report into megabytes.
fn shown_field(key: &str) -> String {
    const LIMIT: usize = 64;
    let length = key.chars().count();
    if length <= LIMIT {
        return key.to_string();
    }
    let head: String = key.chars().take(40).collect();
    format!("{head}... ({length} characters)")
}

/// One problem found by `kern validate`.
struct Problem {
    op: String,
    line: u32,
    code: ErrorCode,
    message: String,
    hint: String,
}

/// Shorten text echoed in a problem so a huge id or path cannot make the
/// validate reply megabytes long.
fn bounded_text(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_string();
    }
    let suffix = format!("... ({count} characters, shortened)");
    let keep = limit.saturating_sub(suffix.chars().count());
    let head: String = text.chars().take(keep).collect();
    format!("{head}{suffix}")
}

impl Problem {
    fn new(
        op: impl Into<String>,
        line: u32,
        code: ErrorCode,
        message: impl Into<String>,
        hint: impl Into<String>,
    ) -> Self {
        let op: String = op.into();
        let message: String = message.into();
        let hint: String = hint.into();
        Self {
            op: bounded_text(&op, 80),
            line,
            code,
            message: bounded_text(&message, 2048),
            hint: bounded_text(&hint, 2048),
        }
    }

    fn json(&self) -> Value {
        let mut object = Map::new();
        object.insert("op".to_string(), json!(self.op));
        if self.line != 0 {
            object.insert("line".to_string(), json!(self.line));
        }
        object.insert("code".to_string(), json!(self.code.as_str()));
        object.insert("message".to_string(), json!(self.message));
        object.insert("hint".to_string(), json!(self.hint));
        Value::Object(object)
    }
}

/// `kern validate RECIPE.json [--json]`: exit 0 when the recipe has no
/// problems, 1 when it has any, and 2 for command-line misuse.
pub fn run(args: &[OsString], json_output: bool) -> Result<ExitCode, CliError> {
    let path = parse_single_path(args, "recipe", "validate")?;
    let (problems, warnings) = validate_path(&path);
    if json_output {
        let list: Vec<Value> = problems.iter().map(Problem::json).collect();
        let mut reply = json!({
            "ok": problems.is_empty(),
            "problems": list,
        });
        if !warnings.is_empty() {
            reply["warnings"] = json!(warnings);
        }
        emit_json(&reply);
    } else {
        super::write_stdout(&validate_text(&problems, &warnings));
    }
    if problems.is_empty() {
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::from(1))
    }
}

fn validate_text(problems: &[Problem], warnings: &[String]) -> String {
    if problems.is_empty() {
        let mut out = "OK: recipe is valid (no problems)\n".to_string();
        for warning in warnings {
            out.push_str(&format!("warning: {warning}\n"));
        }
        return out;
    }
    let plural = if problems.len() == 1 { "" } else { "s" };
    let mut out = format!("{} problem{plural}:\n", problems.len());
    for problem in problems {
        let location = if problem.line == 0 {
            String::new()
        } else {
            format!("line {}, ", problem.line)
        };
        if problem.op.is_empty() {
            out.push_str(&format!(
                "- {}{}: {}\n",
                location,
                problem.code.as_str(),
                problem.message
            ));
        } else {
            out.push_str(&format!(
                "- {}op '{}', {}: {}\n",
                location,
                problem.op,
                problem.code.as_str(),
                problem.message
            ));
        }
        out.push_str(&format!("  hint: {}\n", problem.hint));
    }
    out
}

fn validate_path(path: &Path) -> (Vec<Problem>, Vec<String>) {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let problems = validate_recipe_text(&text);
            let warnings = if problems.is_empty() {
                solid_warnings_of(&text)
            } else {
                Vec::new()
            };
            (problems, warnings)
        }
        Err(error) => (
            vec![Problem::new(
                "",
                0,
                ErrorCode::BadInput,
                format!(
                    "cannot read the recipe '{}': {error}. Give the path of an existing JSON file.",
                    path.display()
                ),
                "Check the path and the file permissions, then run 'kern validate' again.",
            )],
            Vec::new(),
        ),
    }
}

/// Build a recipe that passed the syntax and value checks only to count its
/// solids: one connected solid or a geometry refusal (which stays the job of
/// `measure` and `run`) gives no warning; several solids give one naming the
/// count.
fn solid_warnings_of(text: &str) -> Vec<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Ok(recipe) = Recipe::parse(text) else {
        return Vec::new();
    };
    match build_result(&recipe) {
        Ok(built) => solid_warnings(built.shape.solid_count()),
        Err(_) => Vec::new(),
    }
}

fn validate_recipe_text(text: &str) -> Vec<Problem> {
    // A UTF-8 byte-order mark is not JSON whitespace; drop it like `read_text`.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut problems = Vec::new();
    let root: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(error) => {
            let line = u32::try_from(error.line()).unwrap_or(0);
            problems.push(Problem::new(
                "",
                line,
                ErrorCode::BadInput,
                format!(
                    "the recipe is not valid JSON: {error}.{} A recipe looks like \
                     {{\"ops\": [{{\"id\": \"a\", \"line\": 1, \"op\": \"box\", \
                     \"size\": [1, 1, 1]}}]}}.",
                    json_advice(text, &error)
                ),
                format!(
                    "Fix the JSON syntax near line {line}: check commas, quotes, brackets \
                     and braces, then run 'kern validate' again."
                ),
            ));
            return problems;
        }
    };
    let Some(object) = root.as_object() else {
        problems.push(Problem::new(
            "",
            0,
            ErrorCode::BadInput,
            format!(
                "the recipe must be a JSON object with 'ops' and optional 'result', not {}.",
                json_kind(&root)
            ),
            "Wrap the recipe in braces, for example {\"ops\": [{\"id\": \"a\", \"op\": \
             \"box\", \"size\": [10, 10, 10]}], \"result\": \"a\"}.",
        ));
        return problems;
    };

    for key in object.keys() {
        if !matches!(key.as_str(), "ops" | "result" | "params") {
            let shown = shown_field(key);
            problems.push(Problem::new(
                "",
                0,
                ErrorCode::BadInput,
                format!(
                    "the recipe has a field '{shown}' that it does not use. A recipe has \
                     'ops', optionally 'result' and 'params'."
                ),
                format!(
                    "Remove '{shown}' or fix its spelling; the recipe language is listed by \
                     'kern ops'."
                ),
            ));
        }
    }

    let params = object.get("params");
    if let Some(params) = params {
        let probe = json!({"ops": [], "params": params.clone()});
        if let Err(error) = Recipe::parse(&probe.to_string()) {
            let hint = params_hint(&error);
            problems.push(Problem::new("", 0, error.code, error.message, hint));
        }
    }

    let result_name: Option<String> = match object.get("result") {
        None => None,
        Some(Value::String(name)) => Some(name.clone()),
        Some(other) => {
            problems.push(Problem::new(
                "",
                0,
                ErrorCode::BadInput,
                format!(
                    "the recipe's 'result' must be an id string, not {}.",
                    json_kind(other)
                ),
                "Set \"result\" to the id of an operation, or omit it to use the last \
                 operation.",
            ));
            None
        }
    };

    let mut declared: Vec<String> = Vec::new();
    match object.get("ops") {
        None => problems.push(Problem::new(
            "",
            0,
            ErrorCode::BadInput,
            "the recipe has no 'ops' list. A recipe is {\"ops\": [...], \"result\": \
             \"id\"}."
                .to_string(),
            "Add an \"ops\" array with at least one operation. Run 'kern ops' for every \
             operation and a minimal example.",
        )),
        Some(Value::Array(ops)) => {
            if ops.is_empty() {
                problems.push(Problem::new(
                    "",
                    0,
                    ErrorCode::BadInput,
                    "the recipe has no operations. Add at least one, for example \
                     {\"id\": \"a\", \"line\": 1, \"op\": \"box\", \"size\": [10, 10, 10]}."
                        .to_string(),
                    "Add at least one operation to \"ops\"; a minimal box recipe is the \
                     example in the message.",
                ));
            } else {
                for (index, op) in ops.iter().enumerate() {
                    validate_op(index, op, params, &mut declared, &mut problems);
                }
            }
        }
        Some(other) => problems.push(Problem::new(
            "",
            0,
            ErrorCode::BadInput,
            format!(
                "the recipe's 'ops' must be a list of operations, not {}.",
                json_kind(other)
            ),
            "Give \"ops\" as an array of operation objects, for example [{\"id\": \"a\", \
             \"op\": \"box\", \"size\": [10, 10, 10]}].",
        )),
    }

    if let Some(result) = result_name {
        if !declared.iter().any(|seen| seen == &result) {
            let mut listed = declared
                .iter()
                .take(8)
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            if declared.len() > 8 {
                listed.push_str(&format!(", and {} more", declared.len() - 8));
            }
            if listed.is_empty() {
                listed.push_str("none");
            }
            problems.push(Problem::new(
                &result,
                0,
                ErrorCode::UnknownReference,
                format!(
                    "the recipe asks for the result '{result}', but no operation makes it. \
                     The operations are: {listed}.{}",
                    match nearest(&result, declared.iter().map(String::as_str)) {
                        Some(found) => format!(" Did you mean '{found}'?"),
                        None => String::new(),
                    }
                ),
                "Set \"result\" to one of the operation ids listed, or omit \"result\" to \
                 use the last operation.",
            ));
        }
    }

    problems
}

fn validate_op(
    index: usize,
    value: &Value,
    params: Option<&Value>,
    declared: &mut Vec<String>,
    problems: &mut Vec<Problem>,
) {
    let Some(object) = value.as_object() else {
        problems.push(Problem::new(
            "",
            0,
            ErrorCode::BadInput,
            format!(
                "the operation at ops[{index}] is not a JSON object, but {}.",
                json_kind(value)
            ),
            "Each operation is an object with 'id' and 'op', for example {\"id\": \"a\", \
             \"op\": \"box\", \"size\": [10, 10, 10]}.",
        ));
        return;
    };

    let (id_type_ok, id) = match object.get("id") {
        Some(Value::String(text)) => (true, text.clone()),
        Some(other) => {
            problems.push(Problem::new(
                "",
                0,
                ErrorCode::BadInput,
                format!(
                    "the 'id' of the operation at ops[{index}] must be a string, not {}.",
                    json_kind(other)
                ),
                "Give each operation a quoted string id, for example \"id\": \"a\".",
            ));
            (false, String::new())
        }
        None => {
            problems.push(Problem::new(
                "",
                0,
                ErrorCode::BadInput,
                format!(
                    "the operation at ops[{index}] has no 'id'. Every operation needs a \
                     unique name so later operations can refer to it."
                ),
                "Add \"id\": \"a\" (a unique quoted name) to this operation.",
            ));
            (false, String::new())
        }
    };
    let report_id = if id_type_ok { id.as_str() } else { "" };

    let (line, line_ok) = match object.get("line") {
        None => (0, true),
        Some(Value::Number(number)) => {
            match number.as_u64().and_then(|value| u32::try_from(value).ok()) {
                Some(line) => (line, true),
                None => {
                    problems.push(Problem::new(
                        report_id,
                        0,
                        ErrorCode::BadInput,
                        format!(
                            "the 'line' of the operation at ops[{index}] must be a whole line \
                         number from 0 to {}, not {number}.",
                            u32::MAX
                        ),
                        "Set \"line\" to the script line as a non-negative integer, or omit it.",
                    ));
                    (0, false)
                }
            }
        }
        Some(other) => {
            problems.push(Problem::new(
                report_id,
                0,
                ErrorCode::BadInput,
                format!(
                    "the 'line' of the operation at ops[{index}] must be a whole line \
                     number, not {}.",
                    json_kind(other)
                ),
                "Set \"line\" to the script line as a non-negative integer, or omit it.",
            ));
            (0, false)
        }
    };

    let kind: Option<String> = match object.get("op") {
        Some(Value::String(name)) => Some(name.clone()),
        Some(other) => {
            problems.push(Problem::new(
                report_id,
                line,
                ErrorCode::BadInput,
                format!(
                    "the 'op' of the operation at ops[{index}] must be an operation name \
                     string, not {}.",
                    json_kind(other)
                ),
                "Set \"op\" to one of the operation names 'kern ops' lists.",
            ));
            None
        }
        None => {
            problems.push(Problem::new(
                report_id,
                line,
                ErrorCode::BadInput,
                format!("the operation at ops[{index}] has no 'op' field."),
                "Add \"op\": \"box\" (or another name from 'kern ops') to this operation.",
            ));
            None
        }
    };

    if id_type_ok && id.is_empty() {
        let what = match kind.as_deref() {
            Some(kind) => format!("the '{kind}' operation"),
            None => format!("the operation at ops[{index}]"),
        };
        problems.push(Problem::new(
            "",
            line,
            ErrorCode::BadInput,
            format!(
                "{what} has an empty id. Every operation needs a unique name so later \
                 operations can refer to it."
            ),
            "Give this operation a non-empty unique id such as \"a\".",
        ));
    } else if id_type_ok && declared.iter().any(|seen| seen == &id) {
        problems.push(Problem::new(
            &id,
            line,
            ErrorCode::BadInput,
            format!(
                "the id '{id}' is used twice. Give each operation its own name; names are \
                 how later operations and error messages find a shape."
            ),
            format!(
                "Rename this operation to a unique id such as \"{id}_2\"; later ops and \
                     'result' refer to it by that name."
            ),
        ));
    }

    if let Some(kind) = kind.as_deref() {
        let fields = OPERATIONS
            .iter()
            .find(|(name, _)| *name == kind)
            .map(|(_, fields)| *fields);
        match fields {
            Some(fields) => {
                scan_unknown_fields(object, kind, &id, line, fields, problems);
                let clean = sanitize_op(object, fields, id_type_ok, line_ok);
                let mini = mini_recipe(clean, params);
                match Recipe::parse(&mini.to_string()) {
                    Ok(recipe) => {
                        if let Some(mut op) = recipe.ops.into_iter().next() {
                            if op.id.is_empty() {
                                op.id = format!("__validate_op_{index}__");
                            }
                            let one = Recipe {
                                ops: vec![op.clone()],
                                result: None,
                            };
                            if let Err(error) = one.validate() {
                                // References are checked over the whole recipe below,
                                // so the synthetic recipe's missing base/tool is expected.
                                if error.code != ErrorCode::UnknownReference {
                                    let hint = hint_for(&error);
                                    problems.push(Problem::new(
                                        report_id,
                                        line,
                                        error.code,
                                        error.message,
                                        hint,
                                    ));
                                }
                            }
                            check_references(index, report_id, line, &op, declared, problems);
                        }
                    }
                    Err(error) => {
                        if error.code == ErrorCode::NotImplemented {
                            let hint = hint_for(&error);
                            problems.push(Problem::new(
                                report_id,
                                line,
                                error.code,
                                error.message,
                                hint,
                            ));
                        } else if is_params_message(&error.message) {
                            // The params table was already reported once, above.
                        } else if error.message.starts_with("the expression ") {
                            let message = error.message.replace("ops[0]", &format!("ops[{index}]"));
                            problems.push(Problem::new(
                                report_id,
                                line,
                                error.code,
                                message,
                                "Use a number or an arithmetic expression of numbers and \
                                 the recipe's params, with defined names and no division \
                                 by zero.",
                            ));
                        } else if !error.message.starts_with("the recipe does not match") {
                            // The parser named the operation, the field and the
                            // fix itself; only its place in this one-operation
                            // recipe has to become the place in the real one.
                            let message = error.message.replace("ops[0]", &format!("ops[{index}]"));
                            let hint = format!(
                                "Fix the field named in the message. 'kern ops --json' lists the \
                                 fields, types and units of '{kind}'."
                            );
                            problems.push(Problem::new(report_id, line, error.code, message, hint));
                        } else {
                            let detail = clean_serde_message(&error.message);
                            let subject = if report_id.is_empty() {
                                format!("the operation at ops[{index}] ({kind})")
                            } else {
                                format!("the '{report_id}' ({kind}) operation")
                            };
                            let message =
                                format!("{subject} does not match the recipe fields: {detail}.");
                            let hint = serde_hint(&subject, kind, &detail);
                            problems.push(Problem::new(report_id, line, error.code, message, hint));
                        }
                    }
                }
            }
            None => {
                let mini = mini_recipe(value.clone(), params);
                match Recipe::parse(&mini.to_string()) {
                    Err(error) if error.code == ErrorCode::NotImplemented => {
                        let hint = hint_for(&error);
                        problems.push(Problem::new(
                            report_id,
                            line,
                            error.code,
                            error.message,
                            hint,
                        ));
                    }
                    _ => {
                        let (message, hint) = unknown_operation_message(kind);
                        problems.push(Problem::new(
                            report_id,
                            line,
                            ErrorCode::BadInput,
                            message,
                            hint,
                        ));
                    }
                }
            }
        }
    }

    if id_type_ok && !id.is_empty() && !declared.iter().any(|seen| seen == &id) {
        declared.push(id);
    }
}

fn check_references(
    index: usize,
    id: &str,
    line: u32,
    op: &Op,
    declared: &[String],
    problems: &mut Vec<Problem>,
) {
    let who = if id.is_empty() {
        format!("ops[{index}]")
    } else {
        id.to_string()
    };
    let mut reported: Vec<&str> = Vec::new();
    for input in op.kind.inputs() {
        if declared.iter().any(|seen| seen.as_str() == input) {
            continue;
        }
        if reported.contains(&input) {
            continue;
        }
        reported.push(input);
        let detail = if declared.is_empty() {
            "this operation is first, so no earlier operation made it".to_string()
        } else {
            let mut listed = declared
                .iter()
                .take(8)
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            if declared.len() > 8 {
                listed.push_str(&format!(", and {} more", declared.len() - 8));
            }
            format!("the ids before this operation are: {listed}")
        };
        problems.push(Problem::new(
            id,
            line,
            ErrorCode::UnknownReference,
            format!(
                "'{who}' reads '{input}', but no earlier operation made it. Write the \
                 recipe top to bottom, so that every shape is built before it is used.{}",
                match nearest(input, declared.iter().map(String::as_str)) {
                    Some(found) => format!(" Did you mean '{found}'?"),
                    None => String::new(),
                }
            ),
            format!(
                "Move the operation that makes '{input}' before this one, fix the \
                 spelling, or use an earlier id ({detail})."
            ),
        ));
    }
}

fn scan_unknown_fields(
    object: &Map<String, Value>,
    kind: &str,
    id: &str,
    line: u32,
    fields: &[&str],
    problems: &mut Vec<Problem>,
) {
    for key in object.keys() {
        if matches!(key.as_str(), "id" | "line" | "op") || fields.contains(&key.as_str()) {
            continue;
        }
        let advice = field_suggestion(object, key, fields);
        let shown = shown_field(key);
        problems.push(Problem::new(
            id,
            line,
            ErrorCode::BadInput,
            format!(
                "the '{id}' ({kind}) has a field '{shown}' that it does not use. Its fields \
                 are {}. Check the spelling: an unknown field would otherwise be ignored, \
                 and the part would come out different.{advice}",
                quoted_list(fields)
            ),
            format!(
                "Remove '{shown}' or fix its spelling. Run 'kern ops --json' for the fields \
                 '{kind}' accepts."
            ),
        ));
    }
    for field in ["edges", "open_faces", "faces"] {
        let Some(selectors) = object.get(field).and_then(Value::as_array) else {
            continue;
        };
        for selector in selectors {
            let Some(selector) = selector.as_object() else {
                continue;
            };
            for key in selector.keys() {
                if matches!(key.as_str(), "near" | "face" | "all_edges" | "reference") {
                    continue;
                }
                let advice =
                    field_suggestion(selector, key, &["near", "face", "all_edges", "reference"]);
                let shown = shown_field(key);
                problems.push(Problem::new(
                    id,
                    line,
                    ErrorCode::BadInput,
                    format!(
                        "the selector in '{id}' ({kind}, '{field}') has a field '{shown}' \
                         that it does not use. A selector uses 'near', 'face', 'all_edges' \
                         or 'reference'. Check the spelling.{advice}"
                    ),
                    "A selector uses 'near', 'face', 'all_edges' or 'reference'; exactly \
                     one of the first three. Run 'kern ops --json' for the selector fields.",
                ));
            }
        }
    }
    for (field, allowed) in [
        ("counterbore", &["diameter", "depth"][..]),
        ("countersink", &["diameter", "angle_deg"][..]),
    ] {
        let Some(nested) = object.get(field).and_then(Value::as_object) else {
            continue;
        };
        for key in nested.keys() {
            if allowed.contains(&key.as_str()) {
                continue;
            }
            let advice = field_suggestion(nested, key, allowed);
            let shown = shown_field(key);
            problems.push(Problem::new(
                id,
                line,
                ErrorCode::BadInput,
                format!(
                    "the '{field}' object in '{id}' ({kind}) has a field '{shown}' that it \
                     does not use. Its fields are {}.{advice}",
                    quoted_list(allowed)
                ),
                format!(
                    "Give '{field}' only the fields {}. Check the spelling.",
                    quoted_list(allowed)
                ),
            ));
        }
    }
    if let Some(polygon) = object.get("polygon").and_then(Value::as_array) {
        for entry in polygon {
            let Some(entry) = entry.as_object() else {
                continue;
            };
            for key in entry.keys() {
                if key == "arc_through" {
                    continue;
                }
                let shown = shown_field(key);
                problems.push(Problem::new(
                    id,
                    line,
                    ErrorCode::BadInput,
                    format!(
                        "a polygon entry in '{id}' ({kind}) has a field '{shown}' that it \
                         does not use. A polygon entry is a corner [x, y, z] or \
                         {{\"arc_through\": [x, y, z]}}."
                    ),
                    "A polygon entry is a corner [x, y, z] or {\"arc_through\": [x, y, z]} \
                     between two corners.",
                ));
            }
        }
    }
}

/// Copy one operation with unknown fields removed, so the parser can still
/// report a missing or wrong-typed field in the same pass.
fn sanitize_op(
    object: &Map<String, Value>,
    fields: &[&str],
    id_type_ok: bool,
    line_ok: bool,
) -> Value {
    let mut clean = object.clone();
    clean.retain(|key, _| {
        matches!(key.as_str(), "id" | "line" | "op") || fields.contains(&key.as_str())
    });
    if !id_type_ok {
        clean.insert("id".to_string(), Value::String(String::new()));
    }
    if !line_ok {
        clean.remove("line");
    }
    for field in ["edges", "open_faces", "faces"] {
        if let Some(Value::Array(items)) = clean.get_mut(field) {
            for item in items {
                if let Some(selector) = item.as_object_mut() {
                    selector.retain(|key, _| {
                        matches!(key.as_str(), "near" | "face" | "all_edges" | "reference")
                    });
                }
            }
        }
    }
    for (field, allowed) in [
        ("counterbore", &["diameter", "depth"][..]),
        ("countersink", &["diameter", "angle_deg"][..]),
    ] {
        if let Some(Value::Object(nested)) = clean.get_mut(field) {
            nested.retain(|key, _| allowed.contains(&key.as_str()));
        }
    }
    if let Some(Value::Array(items)) = clean.get_mut("polygon") {
        for item in items {
            if let Some(entry) = item.as_object_mut() {
                entry.retain(|key, _| key == "arc_through");
            }
        }
    }
    Value::Object(clean)
}

fn mini_recipe(op: Value, params: Option<&Value>) -> Value {
    let mut root = Map::new();
    root.insert("ops".to_string(), Value::Array(vec![op]));
    if let Some(params) = params {
        root.insert("params".to_string(), params.clone());
    }
    Value::Object(root)
}

fn quoted_list(fields: &[&str]) -> String {
    fields
        .iter()
        .map(|field| format!("'{field}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn json_kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a true/false value",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

fn is_params_message(message: &str) -> bool {
    message.starts_with("the recipe's 'params'") || message.starts_with("the parameter '")
}

fn params_hint(error: &KernelError) -> String {
    let message = &error.message;
    if message.contains("'params' must be an object") {
        "Give \"params\" as an object of names mapped to numbers or expression strings, for \
         example {\"width\": 40, \"half\": \"width / 2\"}."
            .to_string()
    } else if message.contains("depend on themselves") {
        "Break the cycle so no parameter refers to itself, directly or through another \
         parameter."
            .to_string()
    } else if message.contains("no parameter named") {
        "Define every name an expression uses in \"params\", or fix the spelling.".to_string()
    } else {
        "Make every entry in \"params\" a number or a valid arithmetic expression of \
         numbers and other params (no zero division, no unknown names)."
            .to_string()
    }
}

fn clean_serde_message(message: &str) -> String {
    let detail = message
        .strip_prefix("the recipe does not match the recipe fields: ")
        .unwrap_or(message);
    let detail = detail
        .strip_suffix(". Check the field names and value types with 'kern ops'.")
        .unwrap_or(detail);
    strip_location(detail)
}

fn strip_location(text: &str) -> String {
    if let Some((head, tail)) = text.rsplit_once(" at line ") {
        let mut parts = tail.split_whitespace();
        let line = parts.next().unwrap_or("");
        let column = parts.next().unwrap_or("");
        let number = parts.next().unwrap_or("");
        if !line.is_empty()
            && line.chars().all(|character| character.is_ascii_digit())
            && column == "column"
            && !number.is_empty()
            && number.chars().all(|character| character.is_ascii_digit())
            && parts.next().is_none()
        {
            return head.to_string();
        }
    }
    text.to_string()
}

fn serde_hint(subject: &str, kind: &str, detail: &str) -> String {
    if let Some(field) = detail
        .strip_prefix("missing field `")
        .and_then(|rest| rest.strip_suffix('`'))
    {
        format!(
            "Add the required field '{field}' to {subject}. Run 'kern ops --json' for the \
             fields, types and units of '{kind}'."
        )
    } else if detail.starts_with("invalid type") {
        format!(
            "Use the type 'kern ops --json' lists for that field of '{kind}': numbers for \
             lengths and angles, [x, y, z] for points and directions, and quoted strings \
             for ids and modes."
        )
    } else if detail.contains("PolygonEntry") || detail.contains("invalid length") {
        "Give a point as [x, y, z] and a polygon entry as a corner [x, y, z] or \
         {\"arc_through\": [x, y, z]}."
            .to_string()
    } else if detail.contains("unknown variant") {
        "Use a value listed by 'kern ops --json'; mode is \"cut\" or \"fuse\".".to_string()
    } else if detail.contains("expected u32") || detail.contains("invalid value") {
        "Use a whole number in the range 'kern ops --json' lists: teeth, count and line \
         are integers; lengths and angles may be decimals."
            .to_string()
    } else {
        format!(
            "Compare {subject} with 'kern ops --json' and fix the field named in the \
             message."
        )
    }
}

fn unknown_operation_message(kind: &str) -> (String, String) {
    if kind.is_empty() {
        return (
            "an operation has an empty 'op' name.".to_string(),
            "Set \"op\" to an operation name from 'kern ops'.".to_string(),
        );
    }
    (
        unknown_operation(kind),
        "Use one of the names 'kern ops' lists. For a swept solid use 'sweep' with 'profile' \
         and 'path'."
            .to_string(),
    )
}

fn hint_for(error: &KernelError) -> String {
    let message = &error.message;
    match error.code {
        ErrorCode::NotImplemented => {
            if error.op.is_empty() && error.line == 0 && message.contains("'pipe'") {
                "Use the 'sweep' operation with 'profile' and 'path' for a straight or \
                 polyline sweep."
                    .to_string()
            } else {
                "Use a supported operation from 'kern ops' (or a supported feature on this \
                 op); do not approximate the part. See docs/limits.md."
                    .to_string()
            }
        }
        ErrorCode::UnknownReference => {
            if message.contains("result") {
                "Set \"result\" to an operation id that exists, or omit it to use the last \
                 operation."
                    .to_string()
            } else if message.contains("pattern") {
                "Write the tool operation before the pattern and use its id, as well as an \
                 earlier base id."
                    .to_string()
            } else {
                "Refer only to ids made by earlier operations; write the recipe top to \
                 bottom."
                    .to_string()
            }
        }
        ErrorCode::BadInput => {
            let lower = message.to_ascii_lowercase();
            if lower.contains("polygon") {
                "Give the polygon at least 3 corners in order, or 2 corners with \
                 {\"arc_through\": [x, y, z]} entries between them."
                    .to_string()
            } else if lower.contains("all_edges") || lower.contains("selector") {
                "Give each selector exactly one of \"near\", \"face\" or \"all_edges\"; \
                 \"reference\" is an extra point for an asymmetric chamfer. Run 'kern \
                 inspect' to get points on real entities."
                    .to_string()
            } else if lower.contains("counterbore") || lower.contains("countersink") {
                "A hole takes at most one of counterbore and countersink; its diameter \
                 must exceed the hole diameter, its depth/angle must be positive, and its \
                 step must fit inside the hole depth."
                    .to_string()
            } else if lower.contains("pattern") || lower.contains("count") {
                "A linear or polar pattern needs count between 2 and 1000, a non-zero \
                 step or axis, and an angle between -360 and 360 degrees."
                    .to_string()
            } else if lower.contains("axis")
                || lower.contains("normal")
                || lower.contains("vector")
                || lower.contains("offset")
                || lower.contains("not finite")
            {
                "Give a finite [x, y, z] vector, and a non-zero direction where one is \
                 required."
                    .to_string()
            } else {
                "Fix the value or field named in the message, then run 'kern validate' \
                 again. 'kern ops --json' lists each field's type, units and meaning."
                    .to_string()
            }
        }
        other => format!(
            "Read the message, fix the recipe, and run 'kern validate' again ({}).",
            other.as_str()
        ),
    }
}
