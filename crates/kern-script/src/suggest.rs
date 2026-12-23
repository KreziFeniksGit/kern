//! Advice for refusals: what the caller probably meant, and values that work.
//!
//! The parser and the geometry decide *that* a recipe is refused; nothing here
//! changes that. This module only runs once something has already failed, and
//! turns the failure into a message an AI can act on without a second look at
//! the manual: the field and its place, the type it needs, the nearest valid
//! name, the closest edge to a selector that missed, or a radius that fits.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use kern_math::Vec3 as Point;
use kern_topo::{Edge, Shape, bounds, validate_mass};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::error::{ErrorCode, KernelError};
use crate::inspect::{edge_list, face_list};
use crate::recipe::{OPERATIONS, Op, OpKind, PolygonEntry, Recipe, Selector};

// ---------------------------------------------------------------- names

/// Levenshtein distance between two names.
fn edit_distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    let mut current = vec![0; right.len() + 1];
    for (row, left_char) in left.chars().enumerate() {
        current[0] = row + 1;
        for (column, right_char) in right.iter().enumerate() {
            let substitution = previous[column] + usize::from(left_char != *right_char);
            current[column + 1] = (previous[column + 1] + 1)
                .min(current[column] + 1)
                .min(substitution);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[right.len()]
}

/// The candidate a misspelled name most likely stands for, if one is close.
///
/// Case, `-` and spaces do not count as differences. A short name must match
/// more closely, so that `a` never "means" `b`.
pub fn nearest<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let plain = |text: &str| text.trim().to_lowercase().replace(['-', ' '], "_");
    // A caller-written name can be megabytes long; nothing is close to it.
    if name.len() > 64 {
        return None;
    }
    let name = plain(name);
    let allowed = match name.chars().count() {
        0..=2 => 0,
        3..=4 => 1,
        _ => 2,
    };
    candidates
        .into_iter()
        .filter(|candidate| candidate.len() <= 64)
        .map(|candidate| (edit_distance(&name, &plain(candidate)), candidate))
        .filter(|(distance, _)| *distance <= allowed)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, candidate)| candidate)
}

/// ` Did you mean 'x'?`, or nothing when no candidate is close.
pub(crate) fn did_you_mean<'a>(
    name: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> String {
    nearest(name, candidates).map_or_else(String::new, |found| format!(" Did you mean '{found}'?"))
}

/// Operation names other CAD tools use, and the operation that does it here.
const OPERATION_ALIASES: &[(&str, &[&str])] = &[
    (
        "prism",
        &["extrude", "extrusion", "pad", "linear_extrude", "polygon"],
    ),
    ("revolve", &["lathe", "revolution", "rotate_extrude"]),
    (
        "fuse",
        &["union", "add", "join", "combine", "merge", "unite"],
    ),
    (
        "cut",
        &["difference", "subtract", "minus", "pocket", "remove"],
    ),
    ("common", &["intersection", "intersect"]),
    ("translate", &["move", "shift"]),
    ("box", &["cube", "cuboid", "block", "plate"]),
    ("sphere", &["ball"]),
    ("cylinder", &["cyl", "rod", "disc", "disk", "circle"]),
    ("cone", &["frustum"]),
    ("torus", &["ring", "donut"]),
    ("fillet", &["round"]),
    ("shell", &["hollow"]),
    (
        "linear",
        &["linear_pattern", "pattern", "array", "linear_array"],
    ),
    (
        "polar",
        &[
            "polar_pattern",
            "circular_pattern",
            "circular",
            "polar_array",
        ],
    ),
    ("hole", &["drill", "bore"]),
    ("draft", &["taper"]),
    ("import", &["import_step", "load", "step"]),
];

/// The refusal text for an operation name the recipe language does not have.
pub fn unknown_operation(name: &str) -> String {
    let lower = name.trim().to_lowercase().replace(['-', ' '], "_");
    let alias = OPERATION_ALIASES
        .iter()
        .find(|(_, aliases)| aliases.contains(&lower.as_str()))
        .map(|(target, _)| *target);
    let names = OPERATIONS.iter().map(|(name, _)| *name);
    let found = alias.or_else(|| nearest(name, names.clone()));
    let advice = match found {
        Some(target) => {
            let fields = OPERATIONS
                .iter()
                .find(|(name, _)| *name == target)
                .map_or(&[][..], |(_, fields)| *fields);
            format!(
                "; did you mean '{target}'? '{target}' takes the fields {}.",
                quoted(fields)
            )
        }
        None => format!(
            ". The operations are: {}.",
            names.collect::<Vec<_>>().join(", ")
        ),
    };
    format!(
        "the operation '{}' is not a recipe operation this build knows{advice} 'kern ops' \
         shows every operation with an example.",
        shortened(name)
    )
}

/// Field names other tools use, the fields that may stand for them here (the
/// first one the operation has wins), and what else the caller must know.
const FIELD_ALIASES: &[(&[&str], &[&str], &str)] = &[
    (
        &["diameter", "dia", "d"],
        &["radius"],
        "the radius is half the diameter",
    ),
    (&["dia", "d"], &["diameter"], ""),
    (
        &["radius", "r"],
        &["diameter"],
        "the diameter is twice the radius",
    ),
    (&["r"], &["radius"], ""),
    (&["radius", "size", "amount"], &["distance"], ""),
    (&["size", "amount", "distance"], &["radius"], ""),
    (
        &[
            "width",
            "depth",
            "height",
            "length",
            "x",
            "y",
            "z",
            "dimensions",
        ],
        &["size"],
        "one list, [x width, y depth, z height]",
    ),
    (&["h", "length", "depth", "thickness"], &["height"], ""),
    (
        &[
            "center", "centre", "position", "pos", "origin", "location", "point",
        ],
        &["at"],
        "",
    ),
    (
        &["centers", "points", "locations", "holes"],
        &["positions"],
        "",
    ),
    (
        &["axis", "direction"],
        &["dir", "normal", "pull"],
        "a vector such as [0, 0, 1]",
    ),
    (
        &["angle", "degrees", "deg"],
        &["angle_deg", "twist_deg"],
        "in degrees",
    ),
    (&["twist"], &["twist_deg"], "in degrees"),
    (
        &[
            "target", "body", "shape", "input", "source", "object", "solid", "of",
        ],
        &["base"],
        "",
    ),
    (
        &["tool", "with", "other", "others", "shapes"],
        &["tools"],
        "a list of ids",
    ),
    (&["tools", "feature"], &["tool"], "one id"),
    (&["faces", "open", "openings", "face"], &["open_faces"], ""),
    (&["edge", "selectors", "select"], &["edges"], ""),
    (
        &["points", "vertices", "profile", "outline", "corners"],
        &["polygon"],
        "",
    ),
    (&["polygon", "points", "outline"], &["profile"], ""),
    (&["profiles", "polygons"], &["sections"], ""),
    (
        &["height", "direction", "dir", "length", "depth", "distance"],
        &["vector"],
        "[x, y, z], for example [0, 0, 10] for 10 mm up",
    ),
    (
        &["vector", "translation", "by", "delta", "distance"],
        &["offset"],
        "[x, y, z]",
    ),
    (&["scale", "ratio"], &["factor"], ""),
    (&["file", "filename", "file_path"], &["path"], ""),
    (&["wall", "wall_thickness"], &["thickness"], ""),
    (&["width", "height"], &["thickness"], ""),
    (&["n", "number", "copies", "instances"], &["count"], ""),
    (
        &["spacing", "pitch", "offset", "vector"],
        &["step"],
        "[x, y, z] from one copy to the next",
    ),
    (&["start"], &["from"], ""),
    (&["end"], &["to"], ""),
    (&["num_teeth", "n", "z"], &["teeth"], ""),
    (
        &["point", "position", "at", "edge"],
        &["near"],
        "[x, y, z] on that edge or face",
    ),
    (&["arc", "through", "mid", "via"], &["arc_through"], ""),
];

/// What a field the recipe does not use probably meant, as a sentence with a
/// leading space, or nothing. Fields already present are not suggested.
pub fn field_suggestion(object: &Map<String, Value>, wrong: &str, fields: &[&str]) -> String {
    let free = |field: &&str| fields.contains(field) && !object.contains_key(*field);
    let close = nearest(wrong, fields.iter().copied().filter(|field| free(field)));
    if let Some(found) = close {
        return format!(" Did you mean '{found}'?");
    }
    for (aliases, targets, note) in FIELD_ALIASES {
        if !aliases.contains(&wrong) {
            continue;
        }
        if let Some(target) = targets.iter().find(|target| free(target)) {
            let note = if note.is_empty() {
                String::new()
            } else {
                format!(" ({note})")
            };
            return format!(" Did you mean '{target}'{note}?");
        }
    }
    String::new()
}

fn quoted(names: &[&str]) -> String {
    names
        .iter()
        .map(|name| format!("'{name}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn shortened(text: &str) -> String {
    const LIMIT: usize = 60;
    if text.chars().count() <= LIMIT {
        return text.to_string();
    }
    let head: String = text.chars().take(LIMIT).collect();
    format!("{head}...")
}

/// Extra advice for an id no earlier operation made: a later operation that
/// makes it, a near spelling, or the ids there are.
pub(crate) fn reference_advice(input: &str, op: &Op, known: &[&str], ops: &[Op]) -> String {
    if input == op.id {
        return " An operation cannot read its own id; give it a new id and read the earlier \
                shape."
            .to_string();
    }
    if ops.iter().any(|other| other.id == input) {
        return format!(
            " '{input}' is made further down: move that operation above '{}'.",
            op.id
        );
    }
    let guess = did_you_mean(input, known.iter().copied());
    if known.is_empty() {
        return " This is the first operation, so there is nothing to read yet.".to_string();
    }
    let mut listed = known.iter().take(8).copied().collect::<Vec<_>>().join(", ");
    if known.len() > 8 {
        listed.push_str(&format!(", and {} more", known.len() - 8));
    }
    format!("{guess} The earlier ids are: {listed}.")
}

/// Extra advice for a string that is not a usable numeric expression.
pub(crate) fn expression_advice<'a>(
    text: &str,
    params: impl Iterator<Item = &'a String>,
) -> String {
    let trimmed = text.trim();
    let split = trimmed
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')))
        .unwrap_or(trimmed.len());
    let (number, unit) = trimmed.split_at(split);
    if number.parse::<f64>().is_ok() {
        let advice = match unit.trim() {
            "mm" | "deg" | "degrees" | "°" => Some(format!("write {number}")),
            "cm" => Some(format!("write \"{number} * 10\"")),
            "m" => Some(format!("write \"{number} * 1000\"")),
            "in" | "inch" | "\"" => Some(format!("write \"{number} * 25.4\"")),
            _ => None,
        };
        if let Some(advice) = advice {
            return format!(" Units are not written: lengths are mm, angles degrees; {advice}.");
        }
    }
    let mut names: Vec<&str> = params.map(String::as_str).collect();
    names.sort_unstable();
    if names.is_empty() {
        return String::new();
    }
    // The misspelled name is one word of the expression.
    let guess = text
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|word| !names.contains(word))
        .find_map(|word| nearest(word, names.iter().copied()))
        .map_or_else(String::new, |found| format!(" Did you mean '{found}'?"));
    let more = if names.len() > 12 { ", ..." } else { "" };
    names.truncate(12);
    format!("{guess} The params are: {}{more}.", names.join(", "))
}

/// Extra advice for text that is not JSON: the usual ways it goes wrong.
pub fn json_advice(text: &str, error: &serde_json::Error) -> String {
    let line = text
        .lines()
        .nth(error.line().saturating_sub(1))
        .unwrap_or("");
    let at = line.get(error.column().saturating_sub(1)..).unwrap_or("");
    let advice = if text.trim().is_empty() {
        "The file is empty."
    } else if error.is_eof() {
        "The text stops before the recipe is complete: a closing ] or } is missing, or the \
         file was cut off."
    } else if error.to_string().starts_with("trailing comma") {
        "Remove the comma before the closing ] or }."
    } else if at.starts_with('/') || at.starts_with('#') {
        "JSON has no comments: remove this one."
    } else if at.starts_with('\'') {
        "JSON strings and keys use double quotes, not single quotes."
    } else {
        return String::new();
    };
    format!(" {advice}")
}

// ---------------------------------------------------------------- types

/// The shape of value a recipe field takes.
#[derive(Clone, Copy)]
enum Want {
    Number,
    Whole,
    Flag,
    Text,
    Id,
    Word(&'static [&'static str]),
    Ids,
    Point,
    Points,
    Outline,
    Outlines,
    Selectors,
    Record(&'static [&'static str]),
}

impl Want {
    /// What the field takes, in words and by example.
    fn words(self) -> String {
        match self {
            Self::Number => "a number".to_string(),
            Self::Whole => "a whole number".to_string(),
            Self::Flag => "true or false".to_string(),
            Self::Text => "a quoted string".to_string(),
            Self::Id => "the quoted id of an earlier operation".to_string(),
            Self::Word(words) => words
                .iter()
                .map(|word| format!("\"{word}\""))
                .collect::<Vec<_>>()
                .join(" or "),
            Self::Ids => "a list of ids, for example [\"tool\"]".to_string(),
            Self::Point => "three numbers [x, y, z]".to_string(),
            Self::Points => "a list of points, for example [[0, 0, 5], [10, 0, 5]]".to_string(),
            Self::Outline => {
                "a list of corners [x, y, z], with optional {\"arc_through\": [x, y, z]} \
                 entries between them"
                    .to_string()
            }
            Self::Outlines => "a list of outlines, each a list of corners [x, y, z]".to_string(),
            Self::Selectors => {
                "a list of selectors, for example [{\"near\": [x, y, z]}]".to_string()
            }
            Self::Record(fields) => {
                let fields: Vec<String> = fields
                    .iter()
                    .map(|field| format!("\"{field}\": number"))
                    .collect();
                format!("an object {{{}}}", fields.join(", "))
            }
        }
    }

    /// Any valid value, to look past one missing field at the next.
    fn placeholder(self) -> Value {
        match self {
            Self::Number | Self::Whole => json!(1),
            Self::Flag => json!(false),
            Self::Text | Self::Id => json!("x"),
            Self::Word(words) => json!(words.first()),
            Self::Point => json!([0, 0, 0]),
            Self::Record(fields) => fields
                .iter()
                .map(|field| ((*field).to_string(), json!(1)))
                .collect::<Map<_, _>>()
                .into(),
            Self::Ids | Self::Points | Self::Outline | Self::Outlines | Self::Selectors => {
                json!([])
            }
        }
    }
}

/// What `field` of operation `kind` takes. Almost every field means the same
/// in every operation; `path` and `profile` are the two that do not.
fn wanted(kind: &str, field: &str) -> Want {
    match (kind, field) {
        ("import", "path") => Want::Text,
        (_, "base" | "tool") => Want::Id,
        ("thread", "profile") => Want::Word(&["iso", "square"]),
        (_, "tools") => Want::Ids,
        (_, "mode") => Want::Word(&["cut", "fuse"]),
        (_, "hand") => Want::Word(&["right", "left"]),
        (_, "count" | "teeth") => Want::Whole,
        (_, "ruled" | "internal" | "reversed") => Want::Flag,
        (_, "polygon" | "profile" | "path") => Want::Outline,
        (_, "sections" | "holes") => Want::Outlines,
        (_, "positions") => Want::Points,
        (_, "edges" | "open_faces" | "faces") => Want::Selectors,
        (_, "counterbore") => Want::Record(&["diameter", "depth"]),
        (_, "countersink") => Want::Record(&["diameter", "angle_deg"]),
        (
            _,
            "size" | "at" | "dir" | "vector" | "offset" | "step" | "normal" | "from" | "to"
            | "face" | "neutral_at" | "neutral_normal" | "pull",
        ) => Want::Point,
        _ => Want::Number,
    }
}

fn shown(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(_) | Value::Number(_) => value.to_string(),
        Value::String(text) => format!("the string '{}'", shortened(text)),
        Value::Array(_) => "a list".to_string(),
        Value::Object(_) => "an object".to_string(),
    }
}

/// Why `value` is not what a field takes, or `None`. `path` names the place.
///
/// Strings in numeric places are expressions, which are checked elsewhere, and
/// `null` is reported by the caller only when nothing else is wrong, because
/// an optional field accepts it.
fn type_problem(want: Want, value: &Value, path: &str, nulls: bool) -> Option<String> {
    if value.is_null() && !nulls {
        return None;
    }
    let wrong = |tip: String| {
        Some(format!(
            "{path} must be {}, not {}.{tip}",
            want.words(),
            shown(value)
        ))
    };
    let each =
        |want: Want| -> Option<Option<String>> {
            let items = value.as_array()?;
            Some(items.iter().enumerate().find_map(|(index, item)| {
                type_problem(want, item, &format!("{path}[{index}]"), nulls)
            }))
        };
    match want {
        Want::Number => match value {
            Value::Number(_) | Value::String(_) => None,
            _ => wrong(String::new()),
        },
        Want::Whole => match value {
            Value::String(_) => None,
            Value::Number(number) if number.as_u64().is_some_and(|n| n <= u64::from(u32::MAX)) => {
                None
            }
            Value::Number(number) => wrong(match number.as_f64() {
                Some(float) if float >= 0.0 && float.fract() == 0.0 && float < 1e9 => {
                    format!(" Write {float:.0}.")
                }
                _ => String::new(),
            }),
            _ => wrong(String::new()),
        },
        Want::Flag if !value.is_boolean() => wrong(String::new()),
        Want::Text | Want::Id if !value.is_string() => wrong(match value {
            Value::Number(number) => format!(" Write \"{number}\"."),
            Value::Array(items) if items.len() == 1 && items[0].is_string() => {
                format!(" Write {}, without the list.", items[0])
            }
            _ => String::new(),
        }),
        Want::Word(words) => match value.as_str() {
            Some(text) if words.contains(&text) => None,
            Some(text) => {
                let guess = match text.to_lowercase().as_str() {
                    "add" | "union" | "join" => " For adding material use \"fuse\".".to_string(),
                    "remove" | "subtract" | "difference" => {
                        " For removing material use \"cut\".".to_string()
                    }
                    _ => did_you_mean(text, words.iter().copied()),
                };
                Some(format!(
                    "{path} has the unknown variant `{}`: it must be {}.{guess}",
                    shortened(text),
                    want.words()
                ))
            }
            None => wrong(String::new()),
        },
        Want::Point => match value {
            Value::Array(items) if items.len() != 3 => Some(format!(
                "{path} has an invalid length {}: it must be three numbers [x, y, z].{}",
                items.len(),
                if items.len() == 2 && !path.contains("size") {
                    " Points are 3D: write the third coordinate too, even when it is 0."
                } else {
                    ""
                }
            )),
            Value::Array(_) => each(Want::Number).flatten(),
            Value::Object(map) => {
                let axes: Vec<String> = ["x", "y", "z"]
                    .iter()
                    .filter_map(|axis| map.get(*axis).map(Value::to_string))
                    .collect();
                wrong(if axes.len() == 3 {
                    format!(" Write [{}].", axes.join(", "))
                } else {
                    String::new()
                })
            }
            Value::String(text) => wrong(axis_tip(text)),
            _ => wrong(String::new()),
        },
        Want::Ids => each(Want::Id).unwrap_or_else(|| {
            wrong(match value {
                Value::String(id) => format!(" Write [\"{}\"].", shortened(id)),
                _ => String::new(),
            })
        }),
        Want::Points => each(Want::Point).unwrap_or_else(|| wrong(String::new())),
        Want::Outlines => each(Want::Outline).unwrap_or_else(|| wrong(String::new())),
        Want::Outline => {
            let Some(items) = value.as_array() else {
                return wrong(String::new());
            };
            items.iter().enumerate().find_map(|(index, item)| {
                let path = format!("{path}[{index}]");
                match item.as_object() {
                    Some(entry) => match entry.get("arc_through") {
                        Some(point) => {
                            type_problem(Want::Point, point, &format!("{path}.arc_through"), true)
                        }
                        None => Some(format!(
                            "{path} must be a corner [x, y, z] or {{\"arc_through\": [x, y, z]}}."
                        )),
                    },
                    None => type_problem(Want::Point, item, &path, true),
                }
            })
        }
        Want::Selectors => {
            let Some(items) = value.as_array() else {
                return wrong(match value {
                    Value::Object(_) => {
                        format!(" Put it in a list: [{}].", shortened(&value.to_string()))
                    }
                    Value::String(text) if text.to_lowercase().contains("all") => {
                        " For every edge write [{\"all_edges\": true}].".to_string()
                    }
                    _ => String::new(),
                });
            };
            items.iter().enumerate().find_map(|(index, item)| {
                let path = format!("{path}[{index}]");
                let Some(selector) = item.as_object() else {
                    let tip = match item {
                        Value::Array(_) => {
                            format!(" Write {{\"near\": {}}}.", shortened(&item.to_string()))
                        }
                        Value::String(_) => NAME_TIP.to_string(),
                        _ => String::new(),
                    };
                    return Some(format!(
                        "{path} must be a selector such as {{\"near\": [x, y, z]}}, not {}.{tip}",
                        shown(item)
                    ));
                };
                selector.iter().find_map(|(key, value)| {
                    let path = format!("{path}.{key}");
                    if key == "all_edges" {
                        return type_problem(Want::Flag, value, &path, nulls);
                    }
                    let problem = type_problem(Want::Point, value, &path, nulls)?;
                    let named = value.as_str().is_some_and(|text| axis_tip(text).is_empty());
                    Some(problem + if named { NAME_TIP } else { "" })
                })
            })
        }
        Want::Record(fields) => {
            let Some(map) = value.as_object() else {
                return wrong(String::new());
            };
            fields.iter().find_map(|field| match map.get(*field) {
                Some(value) => type_problem(Want::Number, value, &format!("{path}.{field}"), true),
                None => Some(format!(
                    "{path} has a missing field `{field}`: it must be {}.",
                    want.words()
                )),
            })
        }
        Want::Flag | Want::Text | Want::Id => None,
    }
}

const NAME_TIP: &str = " Edges and faces are chosen by a point on them, not by name: 'kern \
                        inspect RECIPE.json --json' gives the \"near\" point of every named edge \
                        (edge_list) and face (face_list).";

/// `z` or `-x` written where a vector belongs.
fn axis_tip(text: &str) -> String {
    let lower = text.trim().to_lowercase();
    let vector = match lower.trim_start_matches('+') {
        "x" => "[1, 0, 0]",
        "y" => "[0, 1, 0]",
        "z" => "[0, 0, 1]",
        "-x" => "[-1, 0, 0]",
        "-y" => "[0, -1, 0]",
        "-z" => "[0, 0, -1]",
        _ => return String::new(),
    };
    format!(" For the {lower} direction write {vector}.")
}

/// Find the first place where a recipe does not have the recipe's shape, and
/// say which operation and field it is, what belongs there and how to fix it.
///
/// Call this only after the typed read has refused the recipe: it explains a
/// failure, it does not decide one. `None` means it cannot tell.
pub(crate) fn diagnose(recipe: &Value) -> Option<KernelError> {
    let whole = |message: String| Some(KernelError::bad_input("", 0, message));
    let Some(root) = recipe.as_object() else {
        return whole(format!(
            "the recipe must be a JSON object {{\"ops\": [...], \"result\": \"id\"}}, not {}.{}",
            shown(recipe),
            if recipe.is_array() {
                " Put this list under \"ops\"."
            } else {
                ""
            }
        ));
    };
    let ops = match root.get("ops") {
        Some(Value::Array(ops)) => ops,
        Some(other) => {
            return whole(format!(
                "the recipe's 'ops' must be a list of operations [{{...}}, {{...}}], not {}.",
                shown(other)
            ));
        }
        None => {
            return whole(
                "the recipe has a missing field `ops`: the list of operations, for example \
                 {\"ops\": [{\"id\": \"a\", \"op\": \"box\", \"size\": [10, 10, 10]}], \
                 \"result\": \"a\"}."
                    .to_string(),
            );
        }
    };
    if let Some(problem) = ops
        .iter()
        .enumerate()
        .find_map(|(index, op)| diagnose_op(index, op))
    {
        return Some(problem);
    }
    match root.get("result") {
        None | Some(Value::Null | Value::String(_)) => None,
        Some(other) => whole(format!(
            "the recipe's 'result' must be the id of an operation as a quoted string, not {}. \
             Leave it out to use the last operation.",
            shown(other)
        )),
    }
}

fn diagnose_op(index: usize, op: &Value) -> Option<KernelError> {
    let Some(object) = op.as_object() else {
        return Some(KernelError::bad_input(
            "",
            0,
            format!(
                "ops[{index}] must be an operation object such as {{\"id\": \"a\", \"op\": \
                 \"box\", \"size\": [10, 10, 10]}}, not {}.",
                shown(op)
            ),
        ));
    };
    let id = object.get("id").and_then(Value::as_str).unwrap_or("");
    let line = object
        .get("line")
        .and_then(Value::as_u64)
        .and_then(|line| u32::try_from(line).ok())
        .unwrap_or(0);
    let refuse = |message: String| Some(KernelError::bad_input(id, line, message));
    let kind = match object.get("op") {
        Some(Value::String(kind)) => kind.as_str(),
        other => {
            let who = if id.is_empty() {
                format!("ops[{index}]")
            } else {
                format!("'{id}' (ops[{index}])")
            };
            let problem = match other {
                Some(other) => format!(
                    "the 'op' of {who} must be an operation name as a quoted string, not {}.",
                    shown(other)
                ),
                None => {
                    format!("the operation {who} has a missing field `op`, its operation name.")
                }
            };
            // `type` and friends: the name is there, under another key.
            let named = object.iter().find(|(key, value)| {
                matches!(
                    key.as_str(),
                    "type" | "operation" | "kind" | "name" | "shape"
                ) && value.is_string()
            });
            let tip = match named {
                Some((key, value)) => format!(" Rename '{key}': write \"op\": {value}."),
                None => {
                    " For example \"op\": \"box\"; 'kern ops' lists every operation.".to_string()
                }
            };
            return refuse(problem + &tip);
        }
    };
    let Some((_, fields)) = OPERATIONS.iter().find(|(name, _)| *name == kind) else {
        return refuse(unknown_operation(kind));
    };
    // The typed read of this one operation says whether it is the culprit.
    let failure = Op::deserialize(op).err()?.to_string();
    let who = if id.is_empty() {
        format!("the operation at ops[{index}] ({kind})")
    } else {
        format!("the '{id}' ({kind})")
    };
    match object.get("id") {
        Some(Value::String(_)) => {}
        Some(other) => {
            return refuse(format!(
                "{who}: 'id' must be a quoted string, not {}.{}",
                shown(other),
                if other.is_number() {
                    format!(" Write \"id\": \"{other}\".")
                } else {
                    String::new()
                }
            ));
        }
        None => {
            return refuse(format!(
                "{who} has a missing field `id`. Give it a unique name, for example \"id\": \
                 \"part\", so later operations and 'result' can refer to it."
            ));
        }
    }
    if let Some(value) = object.get("line")
        && value.as_u64().is_none_or(|line| line > u64::from(u32::MAX))
    {
        return refuse(format!(
            "{who}: 'line' must be a whole number from 0 up, or left out, not {}.",
            shown(value)
        ));
    }
    for nulls in [false, true] {
        let problem = fields.iter().find_map(|field| {
            let value = object.get(*field)?;
            type_problem(wanted(kind, field), value, &format!("'{field}'"), nulls)
        });
        if let Some(problem) = problem {
            // The bare quotes around a nested place read badly: 'edges'[0].
            let problem = tidy_path(&problem);
            return refuse(format!("{who}: {problem}"));
        }
        if !failure.contains("null") {
            break;
        }
    }
    let missing = missing_fields(kind, op, fields);
    let first = missing.first()?;
    let list: Vec<String> = missing
        .iter()
        .map(|field| format!("'{field}', {}", wanted(kind, field).words()))
        .collect();
    let extra = match (
        kind,
        missing.contains(&"angle_deg"),
        missing.contains(&"mode"),
    ) {
        ("revolve", true, _) => " A full turn is \"angle_deg\": 360.",
        (_, _, true) => " \"cut\" removes the copies from the base, \"fuse\" adds them.",
        _ => "",
    };
    refuse(format!(
        "{who} has a missing field `{first}`. Add {}.{extra}",
        list.join("; and ")
    ))
}

/// `'edges'[0].near` becomes `'edges[0].near'`.
fn tidy_path(problem: &str) -> String {
    let Some(rest) = problem.strip_prefix('\'') else {
        return problem.to_string();
    };
    let Some((field, tail)) = rest.split_once('\'') else {
        return problem.to_string();
    };
    let end = tail.find(' ').unwrap_or(tail.len());
    format!("'{field}{}'{}", &tail[..end], &tail[end..])
}

/// Every required field an operation lacks, in the order the parser wants.
fn missing_fields(kind: &str, op: &Value, fields: &[&'static str]) -> Vec<&'static str> {
    let mut filled = op.clone();
    let mut missing = Vec::new();
    for _ in fields {
        let Err(error) = Op::deserialize(&filled) else {
            break;
        };
        let text = error.to_string();
        let Some(field) = fields
            .iter()
            .find(|field| text.starts_with(&format!("missing field `{field}`")))
        else {
            break;
        };
        if missing.contains(field) {
            break;
        }
        missing.push(*field);
        filled[*field] = wanted(kind, field).placeholder();
    }
    missing
}

// ------------------------------------------------------------- geometry

/// Largest base the size search works on: each trial is a whole blend.
const SEARCH_FACES: usize = 200;
/// The same for a blend of every edge, which costs far more per trial.
const SEARCH_EDGES: usize = 150;

/// Add what the base shape can tell to a geometric refusal: which selector
/// missed and what lies closest, which size does build, or where the operands
/// are. `builds` tries a changed operation on the same earlier shapes.
pub(crate) fn enrich(
    op: &Op,
    mut error: KernelError,
    shapes: &[(String, Shape)],
    builds: &dyn Fn(&Op) -> Option<Shape>,
) -> KernelError {
    let inputs = op.kind.inputs();
    let shape_of = |id: &str| {
        shapes
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, shape)| shape)
            .filter(|shape| !shape.faces().is_empty())
    };
    let Some((base_id, base)) = inputs
        .first()
        .and_then(|id| shape_of(id).map(|shape| (*id, shape)))
    else {
        return error;
    };
    let advice = match error.code {
        ErrorCode::SelectorNoMatch | ErrorCode::SelectorAmbiguous => {
            selector_advice(op, base_id, base)
        }
        ErrorCode::BadInput if error.message.contains("not on a face of the base") => {
            match &op.kind {
                OpKind::Hole {
                    at,
                    positions,
                    face,
                    ..
                } => face
                    .iter()
                    .chain(at)
                    .chain(positions)
                    .find_map(|point| face_advice(base_id, base, as_point(*point))),
                _ => selector_advice(op, base_id, base),
            }
        }
        // A blend this build cannot place is often one it can place smaller.
        ErrorCode::FilletTooLarge => size_advice(op, base, builds),
        ErrorCode::NotImplemented
            if matches!(op.kind, OpKind::Fillet { .. } | OpKind::Chamfer { .. }) =>
        {
            size_advice(op, base, builds)
        }
        ErrorCode::BadInput if error.message.contains("has thickness = ") => {
            size_advice(op, base, builds)
        }
        ErrorCode::EmptyResult
            if matches!(op.kind, OpKind::Cut { .. }) && inputs[1..].contains(&base_id) =>
        {
            Some(format!(
                "'{base_id}' is both the base and a tool, so it removes itself."
            ))
        }
        ErrorCode::EmptyResult => Some(
            inputs
                .iter()
                .take(4)
                .filter_map(|id| Some(format!("'{id}' spans {}", spans(shape_of(id)?)?)))
                .collect::<Vec<_>>()
                .join("; ")
                + ".",
        ),
        _ => None,
    };
    if let Some(advice) = advice {
        error.message = format!("{} {advice}", error.message.trim_end());
    }
    error
}

fn as_point(value: [f64; 3]) -> Point {
    Point::new(value[0], value[1], value[2])
}

/// A coordinate as short as it can be while still picking the same entity.
fn number(value: f64) -> String {
    let rounded = (value * 1e9).round() / 1e9;
    format!("{}", if rounded == 0.0 { 0.0 } else { rounded })
}

fn point_text(point: Point) -> String {
    format!(
        "[{}, {}, {}]",
        number(point.x),
        number(point.y),
        number(point.z)
    )
}

/// A distance for reading, not for copying.
fn rough(value: f64) -> String {
    if value >= 0.01 {
        format!("{}", (value * 1000.0).round() / 1000.0)
    } else {
        format!("{value:.1e}")
    }
}

fn spans(shape: &Shape) -> Option<String> {
    let (low, high) = bounds(shape).ok()?;
    let axis = |name: &str, from: f64, to: f64| {
        let round = |value: f64| number((value * 1e4).round() / 1e4);
        format!("{name} {} to {}", round(from), round(to))
    };
    Some(format!(
        "{}, {}, {} mm",
        axis("x", low.x, high.x),
        axis("y", low.y, high.y),
        axis("z", low.z, high.z)
    ))
}

/// Distance from a point to an edge: the best of evenly spaced samples, then
/// narrowed down between its neighbours.
fn edge_distance(edge: &Edge, point: Point) -> f64 {
    const SAMPLES: usize = 64;
    let step = (edge.last - edge.first) / SAMPLES as f64;
    let distance = |t: f64| {
        edge.point(t)
            .map_or(f64::INFINITY, |on_edge| on_edge.distance(point))
    };
    let best = (0..=SAMPLES)
        .map(|index| edge.first + step * index as f64)
        .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
        .unwrap_or(edge.first);
    let (mut low, mut high) = (best - step, best + step);
    if step > 0.0 {
        low = low.max(edge.first);
        high = high.min(edge.last);
    }
    for _ in 0..60 {
        let (one, two) = (low + (high - low) / 3.0, high - (high - low) / 3.0);
        if distance(one) <= distance(two) {
            high = two;
        } else {
            low = one;
        }
    }
    distance(best).min(distance(0.5 * (low + high)))
}

/// How close a selector point must be (the kernel's own pick distance).
const PICK: f64 = 1e-6;

/// Which selector of a blend, shell or draft went wrong, and what to use.
fn selector_advice(op: &Op, base_id: &str, base: &Shape) -> Option<String> {
    let (field, selectors, picks_edges): (&str, &[Selector], bool) = match &op.kind {
        OpKind::Fillet { edges, .. } | OpKind::Chamfer { edges, .. } => ("edges", edges, true),
        OpKind::Shell { open_faces, .. } => ("open_faces", open_faces, false),
        OpKind::Draft { faces, .. } => ("faces", faces, false),
        OpKind::Hole { at, positions, .. } => {
            return at
                .iter()
                .chain(positions)
                .find_map(|point| face_advice(base_id, base, as_point(*point)));
        }
        _ => return None,
    };
    // Real edges only: a seam is not an edge a blend can take.
    let names = vec![String::new(); base.edges().len()];
    let edges: Vec<(usize, Point)> = if picks_edges {
        edge_list(base, &[], &names)
            .iter()
            .enumerate()
            .filter(|(_, edge)| edge["seam"] == json!(false))
            .filter_map(|(id, edge)| Some((id, json_point(&edge["near"])?)))
            .collect()
    } else {
        Vec::new()
    };
    let mut picked: Vec<(usize, usize)> = Vec::new();
    for (index, selector) in selectors.iter().enumerate() {
        let (key, point) = match (selector.near, selector.face) {
            (Some(point), _) => ("near", as_point(point)),
            (None, Some(point)) => ("face", as_point(point)),
            (None, None) => continue,
        };
        let place = format!("{field}[{index}].{key} = {}", point_text(point));
        if !picks_edges || key == "face" {
            if let Some(advice) = face_advice(base_id, base, point) {
                return Some(format!("The selector is {place}. {advice}"));
            }
            continue;
        }
        let mut ranked: Vec<(f64, usize, Point)> = edges
            .iter()
            .map(|(id, near)| (edge_distance(base.edge(*id), point), *id, *near))
            .collect();
        ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
        let touching = ranked.iter().filter(|(gap, _, _)| *gap <= PICK).count();
        if touching == 1 {
            if let Some((other, _)) = picked.iter().find(|(_, id)| *id == ranked[0].1) {
                return Some(format!(
                    "Here {field}[{other}] and {field}[{index}] pick the same edge: list each \
                     edge once."
                ));
            }
            picked.push((index, ranked[0].1));
            continue;
        }
        let shown = if touching == 0 { 3 } else { touching.min(4) };
        let choices: Vec<String> = ranked
            .iter()
            .take(shown)
            .map(|(gap, _, near)| {
                if touching == 0 {
                    format!("{} ({} mm away)", point_text(*near), rough(*gap))
                } else {
                    point_text(*near)
                }
            })
            .collect();
        let lead = if touching == 0 {
            format!("The closest edges of '{base_id}' have these \"near\" points")
        } else {
            "The edges meeting there have these \"near\" points".to_string()
        };
        return Some(format!(
            "The selector is {place}. {lead}: {}.",
            choices.join(", ")
        ));
    }
    None
}

fn json_point(value: &Value) -> Option<Point> {
    <[f64; 3]>::deserialize(value).ok().map(as_point)
}

/// Where a point that should lie on one face really is, or `None` when it does
/// lie on exactly one.
fn face_advice(base_id: &str, base: &Shape, point: Point) -> Option<String> {
    let mut closest: Option<(f64, Point)> = None;
    let mut touching: Vec<usize> = Vec::new();
    for (id, face) in base.faces().iter().enumerate() {
        let Ok(projection) = face.surface.project_point(point) else {
            continue;
        };
        if !kern_topo::face_domain_contains(face, projection.u, projection.v) {
            continue;
        }
        if projection.distance <= PICK {
            touching.push(id);
        }
        if closest.is_none_or(|(gap, _)| projection.distance < gap)
            && let Ok(on_face) = face.surface.point(projection.u, projection.v)
        {
            closest = Some((projection.distance, on_face));
        }
    }
    if touching.len() == 1 {
        return None;
    }
    if touching.len() > 1 {
        let names = vec![String::new(); base.faces().len()];
        let faces = face_list(base, &names);
        let choices: Vec<String> = touching
            .iter()
            .filter_map(|id| json_point(&faces.get(*id)?["near"]))
            .map(point_text)
            .collect();
        return Some(format!(
            "The faces meeting there have these \"near\" points: {}.",
            choices.join(", ")
        ));
    }
    let spans = spans(base)?;
    let closest = match closest {
        Some((gap, on_face)) => format!(
            "; the closest face point straight across from {} is {} ({} mm away)",
            point_text(point),
            point_text(on_face),
            rough(gap)
        ),
        None => format!("; no face lies straight across from {}", point_text(point)),
    };
    Some(format!("'{base_id}' spans {spans}{closest}."))
}

/// Blame a self-crossing outline for an invalid result, when a recipe has one.
///
/// The validity check only sees the finished solid and calls what it finds a
/// kernel limit. If an outline in the recipe crosses or touches itself the
/// recipe is at fault, and the caller must fix the corners, not the sizes.
pub(crate) fn blame_outline(recipe: &Recipe, mut error: KernelError) -> KernelError {
    let blamed = recipe.ops.iter().find_map(|op| {
        let outlines: Vec<(String, &[PolygonEntry])> = match &op.kind {
            OpKind::Prism { polygon, .. } | OpKind::Revolve { polygon, .. } => {
                vec![("polygon".to_string(), polygon)]
            }
            OpKind::Loft { sections, .. } => sections
                .iter()
                .enumerate()
                .map(|(index, section)| (format!("sections[{index}]"), section.as_slice()))
                .collect(),
            OpKind::Sweep { profile, holes, .. } => {
                let mut all = vec![("profile".to_string(), profile.as_slice())];
                for (index, hole) in holes.iter().enumerate() {
                    all.push((format!("holes[{index}]"), hole));
                }
                all
            }
            _ => return None,
        };
        outlines.iter().find_map(|(field, outline)| {
            let (one, two) = crossing_sides(outline)?;
            let side =
                |(from, to): (Point, Point)| format!("{} to {}", point_text(from), point_text(to));
            Some(format!(
                "The recipe is the cause: the '{field}' of '{}' ({}) crosses or touches itself, \
                 where the side {} meets the side {}. List the corners in order once around the \
                 outline.",
                op.id,
                op.kind.name(),
                side(one),
                side(two)
            ))
        })
    });
    if let Some(blamed) = blamed {
        let kept = error
            .message
            .split(" This is a kernel limit")
            .next()
            .unwrap_or_default();
        error.message = format!("{kept} {blamed}");
    }
    error
}

type Side = (Point, Point);

/// Two straight sides of an outline that meet anywhere but at the corner they
/// share. Arcs are left out.
fn crossing_sides(outline: &[PolygonEntry]) -> Option<(Side, Side)> {
    let count = outline.len();
    // The pair loop is quadratic; a sampled outline this long is not typed by
    // hand and has no corner order to mix up.
    if count > 500 {
        return None;
    }
    let sides: Vec<(usize, Side)> = (0..count)
        .filter_map(
            |index| match (&outline[index], &outline[(index + 1) % count]) {
                (PolygonEntry::Corner(from), PolygonEntry::Corner(to)) if from != to => {
                    Some((index, (as_point(*from), as_point(*to))))
                }
                _ => None,
            },
        )
        .collect();
    for (place, (index, one)) in sides.iter().enumerate() {
        for (other, two) in &sides[place + 1..] {
            // Neighbours share a corner; they are wrong only when one folds
            // back along the other.
            let shared = if one.1 == two.0 {
                Some((one.0 - one.1, two.1 - two.0))
            } else if two.1 == one.0 {
                Some((two.0 - two.1, one.1 - one.0))
            } else {
                None
            };
            let meets = match shared {
                Some((back, ahead)) if other - index == 1 || other - index == count - 1 => {
                    back.dot(ahead) > 0.0
                        && back.cross(ahead).norm() <= 1e-9 * back.norm() * ahead.norm()
                }
                _ => side_gap(*one, *two) <= 1e-9,
            };
            if meets {
                return Some((*one, *two));
            }
        }
    }
    None
}

/// The distance between two straight segments.
fn side_gap(one: Side, two: Side) -> f64 {
    let to_side = |point: Point, side: Side| {
        let along = side.1 - side.0;
        let t = ((point - side.0).dot(along) / along.dot(along)).clamp(0.0, 1.0);
        point.distance(side.0 + along * t)
    };
    let mut gap = to_side(one.0, two)
        .min(to_side(one.1, two))
        .min(to_side(two.0, one))
        .min(to_side(two.1, one));
    // Segments that cross away from their ends.
    let (u, v, w) = (one.1 - one.0, two.1 - two.0, one.0 - two.0);
    let (a, b, c, d, e) = (u.dot(u), u.dot(v), v.dot(v), u.dot(w), v.dot(w));
    let det = a * c - b * b;
    if det > 1e-12 * a * c {
        let (s, t) = ((b * e - c * d) / det, (a * e - b * d) / det);
        if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t) {
            gap = gap.min((one.0 + u * s).distance(two.0 + v * t));
        }
    }
    gap
}

/// The same operation with its size multiplied by `factor`, and that size.
fn resized(op: &Op, factor: f64) -> Option<(Op, &'static str, f64)> {
    let mut changed = op.clone();
    let (name, size) = match &mut changed.kind {
        OpKind::Fillet {
            radius, radius2, ..
        } => {
            *radius *= factor;
            *radius2 = radius2.map(|second| second * factor);
            ("radius", *radius)
        }
        OpKind::Chamfer {
            distance,
            distance2,
            ..
        } => {
            *distance *= factor;
            *distance2 = distance2.map(|second| second * factor);
            ("distance", *distance)
        }
        OpKind::Shell { thickness, .. } => {
            *thickness *= factor;
            ("thickness", *thickness)
        }
        _ => return None,
    };
    Some((changed, name, size))
}

/// A smaller size that this kernel really builds here, found by trying.
fn size_advice(op: &Op, base: &Shape, builds: &dyn Fn(&Op) -> Option<Shape>) -> Option<String> {
    let (_, name, asked) = resized(op, 1.0)?;
    let many = match &op.kind {
        OpKind::Fillet { edges, .. } | OpKind::Chamfer { edges, .. } => {
            edges.iter().any(|selector| selector.all_edges) && base.edges().len() > SEARCH_EDGES
        }
        _ => false,
    };
    if !(asked.is_finite() && asked > 0.0) || base.faces().len() > SEARCH_FACES || many {
        return None;
    }
    let works = |factor: f64| {
        resized(op, factor).is_some_and(|(changed, _, _)| {
            builds(&changed).is_some_and(|shape| validate_mass(&shape).is_ok())
        })
    };
    // Start no higher than the part itself, however large the size asked for.
    let (corner, opposite) = bounds(base).ok()?;
    let mut high = (corner.distance(opposite) / asked).min(1.0);
    let mut low = 0.5 * high;
    let mut halvings = 0;
    while !works(low) {
        high = low;
        low *= 0.5;
        halvings += 1;
        if halvings == 8 {
            return Some(format!(
                "Smaller values, tried down to {name} = {}, do not build here either: check \
                 that the selectors pick what you meant, or leave this feature out.",
                rough(asked * high)
            ));
        }
    }
    for _ in 0..5 {
        let middle = 0.5 * (low + high);
        if works(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    // Two significant digits read better than the raw bisection value; round
    // down and try that value too, because only a tried value is promised.
    let size = asked * low;
    let scale = 10f64.powi(1 - size.log10().floor() as i32);
    let round = (size * scale).floor() / scale;
    let size = if works(round / asked) { round } else { size };
    let pair = match &op.kind {
        OpKind::Fillet {
            radius2: Some(_), ..
        } => " (with 'radius2' in the same proportion)",
        OpKind::Chamfer {
            distance2: Some(_), ..
        } => " (with 'distance2' in the same proportion)",
        _ => "",
    };
    Some(format!(
        "Tried here: {name} = {}{pair} does build.",
        number(size)
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn nearest_forgives_typos_and_case_but_not_short_names() {
        let names = ["cylinder", "box", "cut"];
        assert_eq!(nearest("cylindr", names), Some("cylinder"));
        assert_eq!(nearest("Box", names), Some("box"));
        assert_eq!(nearest("cat", names), Some("cut"));
        assert_eq!(nearest("a", ["b"]), None);
        assert_eq!(nearest(&"c".repeat(1_000_000), names), None);
    }

    #[test]
    fn every_alias_names_a_real_operation_or_field() {
        for (target, aliases) in OPERATION_ALIASES {
            assert!(
                OPERATIONS.iter().any(|(name, _)| name == target),
                "{target}"
            );
            for alias in *aliases {
                assert!(!OPERATIONS.iter().any(|(name, _)| name == alias), "{alias}");
            }
        }
        for (_, targets, _) in FIELD_ALIASES {
            for target in *targets {
                assert!(
                    matches!(*target, "near" | "arc_through")
                        || OPERATIONS.iter().any(|(_, fields)| fields.contains(target)),
                    "{target}"
                );
            }
        }
    }

    #[test]
    fn every_field_takes_the_placeholder_of_its_wanted_type() {
        // `wanted` is a second description of `OpKind`; the parser is the
        // authority, so every field is checked against it.
        for (kind, fields) in OPERATIONS {
            let mut op = json!({"id": "a", "op": kind});
            for field in *fields {
                op[*field] = wanted(kind, field).placeholder();
            }
            if let Err(error) = Op::deserialize(&op) {
                panic!("{kind}: {error}\n{op}");
            }
            for field in *fields {
                let mut broken = op.clone();
                broken[*field] = json!({"no": "such value"});
                let problem = diagnose_op(0, &broken).unwrap();
                assert!(problem.message.contains(field), "{kind}.{field}: {problem}");
            }
        }
    }
}
