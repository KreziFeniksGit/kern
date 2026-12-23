//! The recipe checks: `kern check recipe.json --rules rules.json`.
//!
//! A rule file is a small JSON object with a `rules` list. Each rule has a
//! `type` and the bounds or names it needs. The answer is short text: a
//! failing rule names the feature, gives the measured number and a hint. The
//! rule types are the ones an agent needs most: validity, volume, size,
//! solid count, holes by diameter/position, and the distance between two
//! named faces.
//!
//! Distances are measured between the two named faces (not their infinite
//! supporting surfaces). The measurement samples every boundary edge and a
//! few interior points, then projects each point onto the other exact
//! surface; it is accurate to the sampling spacing and never uses a mesh of
//! the whole solid.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use kern_math::Vec3;
use kern_topo::{FaceSurface, Shape, WireKind};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::KernelError;
use crate::history::{History, build_history};
use crate::recipe::{Measured, Recipe};

/// A rule file: a list of checks.
#[derive(Debug, Clone, Deserialize)]
pub struct RuleSet {
    /// The checks, in order.
    pub rules: Vec<Rule>,
}

/// One check. The `type` word chooses the variant.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Rule {
    /// The built result is a valid closed solid.
    Valid,
    /// The volume is inside `[min, max]`.
    Volume {
        /// Lower bound in mm^3.
        #[serde(default)]
        min: Option<f64>,
        /// Upper bound in mm^3.
        #[serde(default)]
        max: Option<f64>,
    },
    /// One bounding-box extent (or the largest, when `axis` is missing) is
    /// inside `[min, max]`.
    Size {
        /// `x`, `y`, `z`, or absent for the largest extent.
        #[serde(default)]
        axis: Option<Axis>,
        /// Lower bound in mm.
        #[serde(default)]
        min: Option<f64>,
        /// Upper bound in mm.
        #[serde(default)]
        max: Option<f64>,
    },
    /// The number of solids.
    Solids {
        /// The exact count, when given.
        #[serde(default)]
        count: Option<usize>,
        /// Lower bound, when given.
        #[serde(default)]
        min: Option<usize>,
        /// Upper bound, when given.
        #[serde(default)]
        max: Option<usize>,
    },
    /// There is a hole (an inward cylindrical face) of this diameter, and
    /// optionally its axis passes near `at`.
    Hole {
        /// Diameter in mm.
        diameter: f64,
        /// Allowed error in mm; `1e-6` when missing.
        #[serde(default)]
        tolerance: Option<f64>,
        /// A point the hole's axis should pass through.
        #[serde(default)]
        at: Option<[f64; 3]>,
        /// How many such holes to require; at least one when missing.
        #[serde(default)]
        count: Option<usize>,
    },
    /// The minimum distance between two named faces is at least `min` mm.
    Distance {
        /// Name of the first face, such as `plate.xmax`.
        from: String,
        /// Name of the second face, such as `hole.side`.
        to: String,
        /// Required clearance in mm.
        min: f64,
    },
    /// The thinnest wall found by sampling the surface is at least `min` mm.
    MinWallThickness {
        /// Required thickness in mm.
        min: f64,
        /// Samples per side of each face's chart; 9 when missing.
        #[serde(default)]
        samples: Option<usize>,
    },
}

/// A bounding-box axis.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    /// X.
    X,
    /// Y.
    Y,
    /// Z.
    Z,
}

/// One rule's outcome in a form a JSON caller can use without parsing the
/// failure text. The fields are deliberately generic: `name` is the rule's
/// `type` word, and `measured` and `limit` are JSON values chosen by the rule.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckOutcome {
    /// The rule type, such as `volume` or `min_wall_thickness`.
    pub name: String,
    /// Whether the rule passed.
    pub passed: bool,
    /// The measured value, when the rule measured one.
    pub measured: Option<Value>,
    /// The bound or bounds the value was compared with.
    pub limit: Option<Value>,
}

/// The result of running a rule file.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckReport {
    /// The number of rules that passed.
    pub passed: usize,
    /// The failure messages, with names, lines and hints.
    pub failures: Vec<String>,
    /// One outcome per rule, in rule-file order. This is the structured half
    /// used by `--json` and the MCP server; the text report stays `failures`.
    pub outcomes: Vec<CheckOutcome>,
    /// Non-failing notes about the result, such as its having several separate
    /// solids. A warning never changes whether the rules passed.
    pub warnings: Vec<String>,
}

impl CheckReport {
    /// Whether every rule passed.
    pub fn ok(&self) -> bool {
        self.failures.is_empty()
    }

    /// One rule outcome per rule in rule-file order, as JSON objects with
    /// `name`, `passed`, `measured` and `limit`. Shared by `kern check --json`
    /// and the MCP `check` tool so both show the same generic rule list.
    pub fn outcomes_json(&self) -> Value {
        Value::Array(
            self.outcomes
                .iter()
                .map(|outcome| {
                    json!({
                        "name": outcome.name,
                        "passed": outcome.passed,
                        "measured": outcome.measured,
                        "limit": outcome.limit,
                    })
                })
                .collect(),
        )
    }

    /// The short plain-text answer.
    pub fn text(&self) -> String {
        let mut out = String::new();
        if self.ok() {
            out.push_str(&format!("OK {} checks\n", self.passed));
        } else {
            for failure in &self.failures {
                out.push_str(failure);
                if !failure.ends_with('\n') {
                    out.push('\n');
                }
            }
            let failed = self.failures.len();
            let total = self.passed + failed;
            out.push_str(&format!("{failed} of {total} checks failed\n"));
        }
        for warning in &self.warnings {
            out.push_str(&format!("warning: {warning}\n"));
        }
        out
    }
}

/// The rule's `type` word, used as the name in a structured outcome.
impl Rule {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Valid => "valid",
            Self::Volume { .. } => "volume",
            Self::Size { .. } => "size",
            Self::Solids { .. } => "solids",
            Self::Hole { .. } => "hole",
            Self::Distance { .. } => "distance",
            Self::MinWallThickness { .. } => "min_wall_thickness",
        }
    }
}

/// The values one rule measured before it could fail or pass.
#[derive(Default)]
struct OutcomeSlots {
    measured: Option<Value>,
    limit: Option<Value>,
}

/// One check run: the exact measurement of the result and the rule report,
/// both from one validation pass. Shared by `kern check --json` and the MCP
/// `check` tool so both answer with the same JSON object.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckAnswer {
    /// Exact mass properties of the checked result.
    pub measured: Measured,
    /// The rule outcomes and failure lines.
    pub report: CheckReport,
}

impl CheckAnswer {
    /// The one JSON object both front ends answer with. `ok` is whether every
    /// rule passed; `checks` is the MCP summary and the flat `passed`/`failed`/
    /// `total`/`rules`/`failures` are the CLI fields, all filled from the same
    /// report.
    pub fn json(&self) -> Value {
        let failed = self.report.failures.len();
        let total = self.report.passed + failed;
        let mut reply = json!({
            "ok": self.report.ok(),
            "result": self.measured.id,
            "passed": self.report.passed,
            "failed": failed,
            "total": total,
            "rules": self.report.outcomes_json(),
            "failures": &self.report.failures,
            "summary": self.report.text().trim_end(),
            "volume": self.measured.volume,
            "area": self.measured.area,
            "center": self.measured.center,
            "inertia": self.measured.inertia,
            "bbox": &self.measured.bbox,
            "checks": {
                "passed": self.report.passed,
                "failed": failed,
                "total": total,
                "failures": &self.report.failures,
            },
        });
        if !self.report.warnings.is_empty() {
            reply["warnings"] = json!(&self.report.warnings);
        }
        reply
    }
}

/// Parse a rule file and run it against the recipe.
pub fn run_checks(recipe: &Recipe, rules_text: &str) -> Result<CheckReport, KernelError> {
    Ok(check_answer(recipe, rules_text)?.report)
}

/// Parse a rule file, build the recipe once, measure the result and run the
/// rules against it.
pub fn check_answer(recipe: &Recipe, rules_text: &str) -> Result<CheckAnswer, KernelError> {
    let rules: RuleSet = serde_json::from_str(rules_text).map_err(|error| {
        KernelError::bad_input(
            "",
            0,
            format!(
                "the rules file {}: {error}. It looks like \
                 {{\"rules\": [{{\"type\": \"volume\", \"max\": 1000}}]}}.",
                // Good JSON with a wrong rule must not send the caller
                // looking for a missing comma.
                if error.is_data() {
                    "has a rule or field this build does not know"
                } else {
                    "is not valid JSON"
                }
            ),
        )
    })?;
    if rules.rules.is_empty() {
        return Err(KernelError::bad_input(
            "",
            0,
            "the rules file has no rules. Add at least one, for example \
             {\"type\": \"valid\"}.",
        ));
    }
    // Face names are expensive to reconstruct from the operation history and
    // only the rules that name entities need them. Shape-only rules use the
    // result and mass properties that validation already produced.
    let needs_history = rules.rules.iter().any(|rule| {
        matches!(
            rule,
            Rule::Hole { .. } | Rule::Distance { .. } | Rule::MinWallThickness { .. }
        )
    });
    let (checked, measured) = if needs_history {
        let history = build_history(recipe)?;
        let measured = crate::recipe::measured_with(
            &history.result_id,
            history.result_line,
            &history.shape,
            &history.mass,
        )?;
        (Checked::Named(Box::new(history)), measured)
    } else {
        let (id, shape, mass) = crate::recipe::build_result_validated(recipe)?;
        let line = crate::recipe::result_line(recipe, &id);
        let measured = crate::recipe::measured_with(&id, line, &shape, &mass)?;
        (
            Checked::Plain {
                shape: Box::new(shape),
                volume: mass.volume,
            },
            measured,
        )
    };
    let mut report = CheckReport {
        passed: 0,
        failures: Vec::new(),
        outcomes: Vec::with_capacity(rules.rules.len()),
        warnings: crate::answers::solid_warnings(checked.shape().solid_count()),
    };
    for (index, rule) in rules.rules.iter().enumerate() {
        let mut slots = OutcomeSlots::default();
        let result = check_rule(&checked, rule, index, &mut slots);
        let outcome = CheckOutcome {
            name: rule.name().to_string(),
            passed: result.is_ok(),
            measured: slots.measured,
            limit: slots.limit,
        };
        match result {
            Ok(()) => report.passed += 1,
            Err(failure) => report.failures.push(failure),
        }
        report.outcomes.push(outcome);
    }
    Ok(CheckAnswer { measured, report })
}

/// A rule failure, written as the short text the caller reads.
fn fail(index: usize, rule: &str, message: String, hint: &str) -> String {
    format!(
        "FAIL rule {} ({rule})\n  {message}\n  hint: {hint}",
        index + 1
    )
}

/// The built result a check runs against, either with its entity names or
/// with only the shape and the volume validation already measured.
enum Checked {
    Named(Box<History>),
    Plain { shape: Box<Shape>, volume: f64 },
}

impl Checked {
    fn shape(&self) -> &Shape {
        match self {
            Self::Named(history) => &history.shape,
            Self::Plain { shape, .. } => shape.as_ref(),
        }
    }

    fn history(&self) -> Option<&History> {
        match self {
            Self::Named(history) => Some(history),
            Self::Plain { .. } => None,
        }
    }

    fn volume(&self) -> f64 {
        match self {
            Self::Named(history) => history.mass.volume,
            Self::Plain { volume, .. } => *volume,
        }
    }
}

fn check_rule(
    checked: &Checked,
    rule: &Rule,
    index: usize,
    slots: &mut OutcomeSlots,
) -> Result<(), String> {
    match rule {
        Rule::Valid => {
            // The build already validated the result; reaching here means it is
            // a valid closed solid.
            slots.measured = Some(json!(true));
            slots.limit = Some(json!(true));
            Ok(())
        }
        Rule::Volume { min, max } => {
            slots.limit = Some(json!({"min": min, "max": max}));
            if min.is_none() && max.is_none() {
                return Err(fail(
                    index,
                    "volume",
                    "the rule has neither min nor max".to_string(),
                    "give \"min\", \"max\", or both, in mm^3",
                ));
            }
            // Validation already integrated the exact volume, so the rule
            // reads it instead of measuring the same solid again.
            let volume = checked.volume();
            slots.measured = Some(json!(volume));
            if let Some(min) = min {
                if volume < *min {
                    return Err(fail(
                        index,
                        "volume",
                        format!("volume {volume:.3} mm^3 is below the minimum {min:.3}"),
                        "make the part bigger, or lower the rule's min",
                    ));
                }
            }
            if let Some(max) = max {
                if volume > *max {
                    return Err(fail(
                        index,
                        "volume",
                        format!("volume {volume:.3} mm^3 is above the maximum {max:.3}"),
                        "remove material or raise the rule's max",
                    ));
                }
            }
            Ok(())
        }
        Rule::Size { axis, min, max } => {
            let axis_word = match axis {
                Some(Axis::X) => "x",
                Some(Axis::Y) => "y",
                Some(Axis::Z) => "z",
                None => "largest",
            };
            slots.limit = Some(json!({"axis": axis_word, "min": min, "max": max}));
            if min.is_none() && max.is_none() {
                return Err(fail(
                    index,
                    "size",
                    "the rule has neither min nor max".to_string(),
                    "give \"min\", \"max\", or both, in mm",
                ));
            }
            let (low, high) = kern_topo::bounds(checked.shape()).map_err(|error| {
                fail(
                    index,
                    "size",
                    format!("could not measure the size: {error}"),
                    "check the recipe builds a closed solid",
                )
            })?;
            let size = bbox_extents(low, high);
            let (label, value) = match axis {
                Some(Axis::X) => ("X", size.x),
                Some(Axis::Y) => ("Y", size.y),
                Some(Axis::Z) => ("Z", size.z),
                None => ("largest", size.x.max(size.y).max(size.z)),
            };
            slots.measured = Some(json!(value));
            if let Some(min) = min {
                if value < *min {
                    return Err(fail(
                        index,
                        "size",
                        format!("the {label} size is {value:.3} mm, below the minimum {min:.3}"),
                        "make the part larger in that direction",
                    ));
                }
            }
            if let Some(max) = max {
                if value > *max {
                    return Err(fail(
                        index,
                        "size",
                        format!("the {label} size is {value:.3} mm, above the maximum {max:.3}"),
                        "make the part smaller in that direction",
                    ));
                }
            }
            Ok(())
        }
        Rule::Solids { count, min, max } => {
            slots.limit = Some(json!({"count": count, "min": min, "max": max}));
            if count.is_none() && min.is_none() && max.is_none() {
                return Err(fail(
                    index,
                    "solids",
                    "the rule gives no count, min or max".to_string(),
                    "give \"count\", \"min\", or \"max\"",
                ));
            }
            let solids = checked.shape().solid_count();
            slots.measured = Some(json!(solids));
            if let Some(count) = count {
                if solids != *count {
                    return Err(fail(
                        index,
                        "solids",
                        format!("the result has {solids} solid(s), expected {count}"),
                        "check that the boolean leaves the parts you meant",
                    ));
                }
            }
            if let Some(min) = min {
                if solids < *min {
                    return Err(fail(
                        index,
                        "solids",
                        format!("the result has {solids} solid(s), below the minimum {min}"),
                        "check the operations kept every part",
                    ));
                }
            }
            if let Some(max) = max {
                if solids > *max {
                    return Err(fail(
                        index,
                        "solids",
                        format!("the result has {solids} solid(s), above the maximum {max}"),
                        "fuse the parts that should be one solid",
                    ));
                }
            }
            Ok(())
        }
        Rule::Hole {
            diameter,
            tolerance,
            at,
            count,
        } => {
            let tolerance = tolerance.unwrap_or(1e-6);
            let needed = count.unwrap_or(1);
            slots.limit = Some(json!({
                "diameter": diameter,
                "count": needed,
                "tolerance": tolerance,
                "at": at,
            }));
            let Some(history) = checked.history() else {
                return Err(fail(
                    index,
                    "hole",
                    "could not name the holes because the face history was not built".to_string(),
                    "check the recipe builds a closed solid",
                ));
            };
            let found = holes(history, *diameter, tolerance, *at);
            slots.measured = Some(json!(found.len()));
            if found.len() < needed {
                let names = if found.is_empty() {
                    "none".to_string()
                } else {
                    found.join(", ")
                };
                let position = match at {
                    Some(point) => format!(
                        " with its axis through ({:.3}, {:.3}, {:.3})",
                        point[0], point[1], point[2]
                    ),
                    None => String::new(),
                };
                return Err(fail(
                    index,
                    "hole",
                    format!(
                        "found {} hole(s) of diameter {diameter:.3} mm{position}; matching faces: {names}",
                        found.len()
                    ),
                    "change the hole diameter or the rule, or check the face names with `kern inspect`",
                ));
            }
            Ok(())
        }
        Rule::Distance { from, to, min } => {
            slots.limit = Some(json!({"from": from, "to": to, "min": min}));
            let Some(history) = checked.history() else {
                return Err(fail(
                    index,
                    "distance",
                    "could not name the faces because the face history was not built".to_string(),
                    "check the recipe builds a closed solid",
                ));
            };
            let Some(from_id) = history.face_named(from) else {
                return Err(fail(
                    index,
                    "distance",
                    format!(
                        "there is no face named '{from}'; known faces: {}",
                        names(history)
                    ),
                    "use a name from `kern inspect`",
                ));
            };
            let Some(to_id) = history.face_named(to) else {
                return Err(fail(
                    index,
                    "distance",
                    format!(
                        "there is no face named '{to}'; known faces: {}",
                        names(history)
                    ),
                    "use a name from `kern inspect`",
                ));
            };
            let distance = face_distance(&history.shape, from_id, to_id);
            if !distance.is_finite() {
                return Err(fail(
                    index,
                    "distance",
                    format!("cannot measure the distance between '{from}' and '{to}'"),
                    "check that both faces exist and are not degenerate",
                ));
            }
            slots.measured = Some(json!(distance));
            if distance < *min - 1e-9 {
                let from_line = history.face_line(from).unwrap_or(0);
                let to_line = history.face_line(to).unwrap_or(0);
                return Err(fail(
                    index,
                    "distance",
                    format!(
                        "clearance {distance:.3} mm (needs {min:.3}) between {from} (line {from_line}) and {to} (line {to_line})"
                    ),
                    "move the faces apart, or lower the rule's min",
                ));
            }
            Ok(())
        }
        Rule::MinWallThickness { min, samples } => {
            slots.limit = Some(json!({"min": min, "samples": samples.unwrap_or(9)}));
            if !min.is_finite() || *min <= 0.0 {
                return Err(fail(
                    index,
                    "min_wall_thickness",
                    "the rule's minimum is not a finite number greater than zero".to_string(),
                    "give the thinnest allowed wall in mm, for example \"min\": 1.2",
                ));
            }
            let samples = samples.unwrap_or(9);
            if samples == 0 || samples > 200 {
                return Err(fail(
                    index,
                    "min_wall_thickness",
                    format!("'samples' is {samples}; give a value from 1 to 200"),
                    "the default 9 is enough for most parts",
                ));
            }
            let Some(history) = checked.history() else {
                return Err(fail(
                    index,
                    "min_wall_thickness",
                    "could not name the wall faces because the face history was not built"
                        .to_string(),
                    "check the recipe builds a closed solid",
                ));
            };
            let wall = kern_topo::thinnest_wall(&history.shape, samples).map_err(|error| {
                fail(
                    index,
                    "min_wall_thickness",
                    format!("could not measure a wall: {error}"),
                    "check that the result is one closed solid with material across its faces",
                )
            })?;
            slots.measured = Some(json!(wall.thickness));
            if wall.thickness < *min {
                let from_name = history
                    .face_names
                    .get(wall.from_face)
                    .cloned()
                    .unwrap_or_else(|| format!("face {}", wall.from_face));
                let to_name = history
                    .face_names
                    .get(wall.to_face)
                    .cloned()
                    .unwrap_or_else(|| format!("face {}", wall.to_face));
                let point = wall.midpoint();
                let from_line = history.face_line(&from_name).unwrap_or(0);
                let to_line = history.face_line(&to_name).unwrap_or(0);
                return Err(fail(
                    index,
                    "min_wall_thickness",
                    format!(
                        "the thinnest wall is {:.3} mm at ({:.3}, {:.3}, {:.3}), between {from_name} (line {from_line}) and {to_name} (line {to_line}); the minimum is {min:.3} mm",
                        wall.thickness, point.x, point.y, point.z
                    ),
                    "thicken that wall, move the faces apart, or lower the rule's min",
                ));
            }
            Ok(())
        }
    }
}

fn names(history: &History) -> String {
    history.face_names.join(", ")
}

/// The size of a box along each axis.
fn bbox_extents(low: Vec3, high: Vec3) -> Vec3 {
    Vec3::new(high.x - low.x, high.y - low.y, high.z - low.z)
}

/// The names of the inward cylindrical faces with the wanted diameter and,
/// when `at` is given, an axis near that point.
fn holes(history: &History, diameter: f64, tolerance: f64, at: Option<[f64; 3]>) -> Vec<String> {
    let mut found = Vec::new();
    for (id, face) in history.shape.faces().iter().enumerate() {
        let FaceSurface::Cylinder(cylinder) = &face.surface else {
            continue;
        };
        if face.same_sense {
            // Outward from the axis: a boss, not a hole.
            continue;
        }
        if (2.0 * cylinder.radius() - diameter).abs() > tolerance {
            continue;
        }
        if let Some(point) = at {
            let point = Vec3::new(point[0], point[1], point[2]);
            if distance_to_axis(cylinder, point) > tolerance {
                continue;
            }
        }
        found.push(history.face_names[id].clone());
    }
    found
}

fn distance_to_axis(cylinder: &kern_math::Cylinder, point: Vec3) -> f64 {
    let origin = cylinder.frame().origin();
    let axis = cylinder.frame().z();
    let offset = point - origin;
    (offset - axis * offset.dot(axis)).norm()
}

/// The minimum distance between two faces, measured from sampled points on
/// each face to the other's exact surface.
fn face_distance(shape: &Shape, one: usize, two: usize) -> f64 {
    let a = shape.face(one);
    let b = shape.face(two);
    let points_a = face_points(shape, one);
    let points_b = face_points(shape, two);
    let mut best = f64::INFINITY;
    for point in &points_a {
        if let Ok(projection) = b.surface.project_point(*point) {
            best = best.min(projection.distance);
        }
    }
    for point in &points_b {
        if let Ok(projection) = a.surface.project_point(*point) {
            best = best.min(projection.distance);
        }
    }
    best
}

/// Boundary points and a few interior points of one face.
fn face_points(shape: &Shape, face_id: usize) -> Vec<Vec3> {
    let face = shape.face(face_id);
    let mut points = Vec::new();
    for wire in &face.wires {
        let WireKind::Edges(edges) = &wire.kind else {
            continue;
        };
        for oriented in edges {
            let edge = shape.edge(oriented.edge);
            let (start, end) = if oriented.forward {
                (edge.first, edge.last)
            } else {
                (edge.last, edge.first)
            };
            for step in 0..=32 {
                let t = start + (end - start) * step as f64 / 32.0;
                if let Ok(point) = edge.curve.point(t) {
                    points.push(point);
                }
            }
        }
    }
    for (u, v) in interior_parameters(face) {
        if let Ok(point) = face.surface.point(u, v) {
            points.push(point);
        }
    }
    points
}

/// Parameter points that lie inside the face region, for the interior part of
/// the distance sample.
fn interior_parameters(face: &kern_topo::Face) -> Vec<(f64, f64)> {
    use kern_topo::FaceDomain;
    match &face.domain {
        FaceDomain::Rectangle { u0, u1, v0, v1 } => {
            vec![(0.5 * (u0 + u1), 0.5 * (v0 + v1))]
        }
        FaceDomain::Disk { .. } | FaceDomain::Whole => vec![(0.0, 0.0)],
        FaceDomain::Annulus { inner, outer } => vec![(0.5 * (inner + outer), 0.0)],
        FaceDomain::Polygon { points } => vec![mean(points)],
        FaceDomain::Trimmed { loops } | FaceDomain::Complement { loops } => loops
            .first()
            .map_or_else(Vec::new, |points| vec![mean(points)]),
    }
}

fn mean(points: &[(f64, f64)]) -> (f64, f64) {
    if points.is_empty() {
        return (0.0, 0.0);
    }
    let count = points.len() as f64;
    let (mut u, mut v) = (0.0, 0.0);
    for (a, b) in points {
        u += a;
        v += b;
    }
    (u / count, v / count)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn recipe(value: serde_json::Value) -> Recipe {
        Recipe::parse(&value.to_string()).unwrap()
    }

    fn plate_with_hole() -> Recipe {
        recipe(json!({
            "ops": [
                {"id": "plate", "op": "box", "size": [10, 10, 10], "at": [-5, -5, -5], "line": 1},
                {"id": "hole", "op": "cylinder", "radius": 1, "height": 20,
                 "at": [0, 0, -10], "line": 2},
                {"id": "part", "op": "cut", "base": "plate", "tools": ["hole"], "line": 3}
            ],
            "result": "part"
        }))
    }

    fn run(recipe: &Recipe, rules: serde_json::Value) -> CheckReport {
        run_checks(recipe, &rules.to_string()).unwrap()
    }

    #[test]
    fn a_rules_file_with_windows_line_endings_parses() {
        // The same protection as the recipe one: a rules file saved on Windows
        // must run without any special handling of '\r'.
        let rules = "{\r\n  \"rules\": [\r\n    {\"type\": \"valid\"},\r\n    {\"type\": \"solids\", \"count\": 1}\r\n  ]\r\n}\r\n";
        let report = run_checks(&plate_with_hole(), rules).unwrap();
        assert!(report.ok(), "{}", report.text());
        assert_eq!(report.passed, 2);
    }

    #[test]
    fn volume_and_size_pass_inside_their_bounds() {
        let report = run(
            &plate_with_hole(),
            json!({"rules": [
                {"type": "valid"},
                {"type": "volume", "min": 960.0, "max": 980.0},
                {"type": "size", "max": 10.0},
                {"type": "solids", "count": 1}
            ]}),
        );
        assert!(report.ok(), "{}", report.text());
        assert_eq!(report.passed, 4);
    }

    #[test]
    fn a_volume_rule_fails_with_the_number_and_the_rule() {
        let report = run(
            &plate_with_hole(),
            json!({"rules": [{"type": "volume", "max": 900.0}]}),
        );
        assert!(!report.ok());
        let text = report.text();
        assert!(text.contains("FAIL rule 1 (volume)"), "{text}");
        assert!(text.contains("above the maximum"), "{text}");
        assert!(text.contains("hint:"), "{text}");
    }

    #[test]
    fn a_hole_is_found_by_diameter_and_position() {
        let report = run(
            &plate_with_hole(),
            json!({"rules": [
                {"type": "hole", "diameter": 2.0, "at": [0, 0, 0], "tolerance": 1e-6}
            ]}),
        );
        assert!(report.ok(), "{}", report.text());
    }

    #[test]
    fn a_wrong_hole_diameter_names_what_was_found() {
        let report = run(
            &plate_with_hole(),
            json!({"rules": [{"type": "hole", "diameter": 3.0}]}),
        );
        assert!(!report.ok());
        assert!(
            report.text().contains("of diameter 3.000 mm"),
            "{}",
            report.text()
        );
    }

    #[test]
    fn a_distance_rule_reports_the_clearance_between_named_faces() {
        // The hole has radius 1 around x = 0; the plate's xmax face is at 5,
        // so the clearance is 4 mm.
        let report = run(
            &plate_with_hole(),
            json!({"rules": [
                {"type": "distance", "from": "plate.xmax", "to": "hole.side", "min": 3.5}
            ]}),
        );
        assert!(report.ok(), "{}", report.text());

        let report = run(
            &plate_with_hole(),
            json!({"rules": [
                {"type": "distance", "from": "plate.xmax", "to": "hole.side", "min": 4.5}
            ]}),
        );
        assert!(!report.ok());
        assert!(report.text().contains("clearance"), "{}", report.text());
        assert!(report.text().contains("plate.xmax"), "{}", report.text());
    }

    #[test]
    fn an_unknown_face_name_lists_the_known_names() {
        let report = run(
            &plate_with_hole(),
            json!({"rules": [{"type": "distance", "from": "nope", "to": "plate.xmax", "min": 1}]}),
        );
        assert!(!report.ok());
        let text = report.text();
        assert!(text.contains("no face named 'nope'"), "{text}");
        assert!(text.contains("plate.xmax"), "{text}");
    }

    #[test]
    fn an_empty_rule_list_is_refused() {
        let error = run_checks(&plate_with_hole(), "{\"rules\": []}").unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("no rules"));
    }

    #[test]
    fn a_min_wall_rule_passes_a_wall_it_measured() {
        // The plate is 10 mm thick, but the hole's wall is only 4 mm from the
        // side; the rule asks for 3.9 and passes.
        let report = run(
            &plate_with_hole(),
            json!({"rules": [{"type": "min_wall_thickness", "min": 3.9}]}),
        );
        assert!(report.ok(), "{}", report.text());
    }

    #[test]
    fn a_min_wall_rule_reports_the_thickness_and_both_faces() {
        let report = run(
            &plate_with_hole(),
            json!({"rules": [{"type": "min_wall_thickness", "min": 12.0}]}),
        );
        assert!(!report.ok());
        let text = report.text();
        assert!(text.contains("FAIL rule 1 (min_wall_thickness)"), "{text}");
        assert!(text.contains("thinnest wall is 4.000"), "{text}");
        assert!(text.contains("plate"), "{text}");
        assert!(text.contains("hint:"), "{text}");
    }

    #[test]
    fn a_shelled_box_has_the_shell_wall() {
        let recipe = recipe(json!({
            "ops": [
                {"id": "box", "op": "box", "size": [40, 30, 20], "line": 1},
                {"id": "part", "op": "shell", "base": "box", "thickness": 2,
                 "open_faces": [{"near": [20, 15, 20]}], "line": 2}
            ],
            "result": "part"
        }));
        let report = run(
            &recipe,
            json!({"rules": [{"type": "min_wall_thickness", "min": 1.99}]}),
        );
        assert!(report.ok(), "{}", report.text());

        let report = run(
            &recipe,
            json!({"rules": [{"type": "min_wall_thickness", "min": 2.5}]}),
        );
        assert!(!report.ok());
        assert!(
            report.text().contains("thinnest wall is 2.000"),
            "{}",
            report.text()
        );
    }

    #[test]
    fn a_thin_rib_fails_a_thicker_minimum() {
        let recipe = recipe(json!({
            "ops": [
                {"id": "part", "op": "box", "size": [80, 0.8, 40], "line": 1}
            ],
            "result": "part"
        }));
        let report = run(
            &recipe,
            json!({"rules": [{"type": "min_wall_thickness", "min": 1.0}]}),
        );
        assert!(!report.ok());
        assert!(
            report.text().contains("thinnest wall is 0.800"),
            "{}",
            report.text()
        );
    }

    #[test]
    fn a_thick_block_passes_a_small_minimum() {
        let recipe = recipe(json!({
            "ops": [
                {"id": "part", "op": "box", "size": [100, 60, 25], "line": 1}
            ],
            "result": "part"
        }));
        let report = run(
            &recipe,
            json!({"rules": [{"type": "min_wall_thickness", "min": 20.0, "samples": 5}]}),
        );
        assert!(report.ok(), "{}", report.text());
    }

    #[test]
    fn a_min_wall_reaches_the_bottom_web_under_a_filleted_top_edge() {
        // 50 x 30 x 6 plate, r5 vertical corner fillets then r0.8 top
        // perimeter fillet. The bottom face meets the side at z = 0 and the
        // top fillet starts at z = 5.2 on the side, so the wall at the side
        // is 5.2 mm; the curved boundary samples must reach that limit.
        let recipe = recipe(json!({
            "ops": [
                {"id": "plate", "op": "box", "size": [50, 30, 6], "line": 1},
                {"id": "h", "op": "hole", "base": "plate", "diameter": 3.4,
                 "positions": [[7, 7, 6], [43, 7, 6], [7, 23, 6], [43, 23, 6]], "line": 2},
                {"id": "corners", "op": "fillet", "base": "h", "radius": 5,
                 "edges": [{"near": [0, 0, 3]}, {"near": [50, 0, 3]},
                           {"near": [0, 30, 3]}, {"near": [50, 30, 3]}], "line": 3},
                {"id": "top", "op": "fillet", "base": "corners", "radius": 0.8,
                 "edges": [{"face": [25, 15, 6]}], "line": 4}
            ],
            "result": "top"
        }));
        let report = run(
            &recipe,
            json!({"rules": [{"type": "min_wall_thickness", "min": 6.0}]}),
        );
        assert!(!report.ok());
        assert!(
            report.text().contains("thinnest wall is 5.200"),
            "{}",
            report.text()
        );
    }

    #[test]
    fn a_min_wall_reaches_a_near_full_radius_fillet_web() {
        // 20 x 20 x 10 block, r9.99 fillets on the two top edges along Y.
        // Each fillet is tangent to its side at z = 0.01, so the web above
        // the bottom face is 10 - 9.99 = 0.010 mm and is only reached by a
        // tangent ray along the side x = 0 (or x = 20).
        let recipe = recipe(json!({
            "ops": [
                {"id": "b", "op": "box", "size": [20, 20, 10], "line": 1},
                {"id": "f", "op": "fillet", "base": "b", "radius": 9.99,
                 "edges": [{"near": [20, 10, 10]}, {"near": [0, 10, 10]}], "line": 2}
            ],
            "result": "f"
        }));
        let report = run(
            &recipe,
            json!({"rules": [{"type": "min_wall_thickness", "min": 0.02}]}),
        );
        assert!(!report.ok());
        assert!(
            report.text().contains("thinnest wall is 0.010"),
            "{}",
            report.text()
        );
    }

    #[test]
    fn a_min_wall_finds_the_side_wall_below_a_tiny_fillet() {
        // The same block with r0.01 on one top edge: the fillet starts at
        // z = 9.99 on that side, so the wall above the bottom is 9.99 mm.
        let recipe = recipe(json!({
            "ops": [
                {"id": "b", "op": "box", "size": [20, 20, 10], "line": 1},
                {"id": "f", "op": "fillet", "base": "b", "radius": 0.01,
                 "edges": [{"face": [10, 10, 10]}], "line": 2}
            ],
            "result": "f"
        }));
        let report = run(
            &recipe,
            json!({"rules": [{"type": "min_wall_thickness", "min": 9.995}]}),
        );
        assert!(!report.ok());
        assert!(
            report.text().contains("thinnest wall is 9.990"),
            "{}",
            report.text()
        );
    }

    #[test]
    fn a_min_wall_finds_the_top_web_of_a_filleted_bored_hub() {
        // Cylinder r9, height 12, r2 top-edge fillet and a through bore r2.2.
        // On the top face the fillet starts at r = 9 - 2 = 7, so the web from
        // the bore rim to the fillet tangent circle is 7 - 2.2 = 4.8 mm.
        let recipe = recipe(json!({
            "ops": [
                {"id": "c", "op": "cylinder", "radius": 9, "height": 12,
                 "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
                {"id": "f", "op": "fillet", "base": "c", "radius": 2,
                 "edges": [{"near": [0, 9, 12]}], "line": 2},
                {"id": "h", "op": "cylinder", "radius": 2.2, "height": 14,
                 "at": [0, 0, -1], "dir": [0, 0, 1], "line": 3},
                {"id": "p", "op": "cut", "base": "f", "tools": ["h"], "line": 4}
            ],
            "result": "p"
        }));
        let report = run(
            &recipe,
            json!({"rules": [{"type": "min_wall_thickness", "min": 5.0}]}),
        );
        assert!(!report.ok());
        assert!(
            report.text().contains("thinnest wall is 4.800"),
            "{}",
            report.text()
        );
    }

    #[test]
    fn a_tangent_hole_reports_zero_wall() {
        // r3 hole centred (3, 10) touches the x = 0 side along a line.
        let recipe = recipe(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [20, 20, 5], "line": 1},
                {"id": "h", "op": "cylinder", "radius": 3, "height": 7,
                 "at": [3, 10, -1], "dir": [0, 0, 1], "line": 2},
                {"id": "p", "op": "cut", "base": "a", "tools": ["h"], "line": 3}
            ],
            "result": "p"
        }));
        let report = run(
            &recipe,
            json!({"rules": [{"type": "min_wall_thickness", "min": 1.0}]}),
        );
        assert!(!report.ok());
        assert!(
            report.text().contains("thinnest wall is 0.000"),
            "{}",
            report.text()
        );
    }

    #[test]
    fn an_unknown_rule_type_is_refused() {
        let error =
            run_checks(&plate_with_hole(), "{\"rules\": [{\"type\": \"weld\"}]}").unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("`weld`"), "{}", error.message);
        // The JSON is fine; saying otherwise sends the caller the wrong way.
        assert!(!error.message.contains("not valid JSON"), "{error}");
    }
}
