//! A reader for the STEP AP214 files the kernel writes and OCCT writes.
//!
//! Ported from the entity handling of OCCT `src/StepToTopoDS/StepToTopoDS*.cxx`
//! (tag V7_8_1): the same `FACE_BOUND` orientation rule, the same
//! `ORIENTED_EDGE`/`EDGE_CURVE.same_sense` combination, and the same
//! "the largest loop is the outer one" rule. Changed for Rust on 2026-12-15:
//! a small recursive-descent parser instead of the Express schema, ids into the
//! shape arenas instead of `TopoDS`, no pcurves (the face region is rebuilt
//! from the 3D wires), and every unknown entity is a named refusal instead of a
//! warning that leaves a broken shape behind.
//!
//! Only the entities the kernel itself writes are understood: the five
//! elementary surfaces, lines, circles, ellipses, B-splines, `EDGE_LOOP` and
//! `VERTEX_LOOP` boundaries, a closed shell (plain or oriented), a solid and
//! its void shells. Anything else returns `Unsupported`, so a file is never
//! half-read.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::collections::{HashMap, HashSet, VecDeque};
use std::f64::consts::{PI, TAU};

mod split_merge;

use kern_math::{
    BSplineCurve, BSplineSurface, Circle, Cone, Cylinder, Ellipse, Frame, Hyperbola, KnotData,
    Line, MathError, Parabola, Plane, Sphere, Torus, Vec3, project_point,
};
use kern_topo::{
    EdgeCurve, EdgeId, FaceDomain, FaceId, FaceSurface, OrientedEdge, Shape, ShapeBuilder, Shell,
    SolidClass, VertexId, Wire, WireKind, signed_area, validate_with_mass_and_uncertainty,
};

/// Why a STEP file could not be read.
#[derive(Debug, Clone, PartialEq)]
pub enum ReadError {
    /// The text is not a STEP file, or an entity is malformed.
    Parse(String),
    /// The file uses an entity or a combination the reader does not know.
    Unsupported(String),
    /// A number on the file is not usable geometry.
    Math(MathError),
    /// The rebuilt shape is not a closed solid.
    Shape(kern_topo::ShapeError),
}

impl From<MathError> for ReadError {
    fn from(error: MathError) -> Self {
        Self::Math(error)
    }
}

impl From<kern_topo::ShapeError> for ReadError {
    fn from(error: kern_topo::ShapeError) -> Self {
        Self::Shape(error)
    }
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(message) => write!(f, "this is not a readable STEP file: {message}"),
            Self::Unsupported(message) => {
                write!(f, "this STEP feature is not supported yet: {message}")
            }
            Self::Math(error) => write!(f, "a number in the file is not usable geometry: {error}"),
            Self::Shape(error) => write!(f, "the file does not describe a valid solid: {error}"),
        }
    }
}

impl std::error::Error for ReadError {}

/// Read one STEP file into a validated `Shape`.
pub fn read(text: &str) -> Result<Shape, ReadError> {
    let (shape, uncertainty) = read_shape(text)?;
    validate_with_mass_and_uncertainty(&shape, uncertainty)?;
    Ok(shape)
}

/// Read a STEP file into a shape without validating it, together with the
/// uncertainty the file itself declares (`UNCERTAINTY_MEASURE_WITH_UNIT`,
/// converted to millimetres).
///
/// A caller that wants the mass properties should hand both values to
/// [`kern_topo::validate_with_mass_and_uncertainty`], which validates and
/// measures in one pass. A caller that only needs a checked shape should use
/// [`read`] instead.
pub fn read_shape(text: &str) -> Result<(Shape, f64), ReadError> {
    let mut records = parse_records(text)?;
    merge_split_conics(&mut records);
    split_merge::merge_split_polyline_faces(&mut records);
    let mut builder = Builder {
        records,
        shape: ShapeBuilder::new(),
        vertex_of: HashMap::new(),
        edge_of: HashMap::new(),
        face_of: HashMap::new(),
        flipped: HashSet::new(),
        length_unit: 1.0,
        angle_unit: 1.0,
        placement: Placement::IDENTITY,
    };
    builder.build()?;
    let uncertainty = builder.uncertainty()?;
    let shape = builder.shape.finish();
    Ok((shape, uncertainty))
}

/// One STEP parameter.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    /// `#12`.
    Ref(usize),
    /// A real number, with or without a decimal point.
    Real(f64),
    /// An integer such as a B-spline degree.
    Integer(i64),
    /// A quoted string, without the quotes.
    Text(String),
    /// `.T.`, `.F.`, `.MILLI.` and the like, without the dots.
    Enum(String),
    /// `(a, b, c)`.
    List(Vec<Value>),
    /// `NAME(a, b)`, as in `PARAMETER_VALUE(0.5)`.
    Typed(String, Vec<Value>),
    /// `$`.
    Null,
    /// `*`.
    Star,
}

/// One `#id = NAME(args);` record.
#[derive(Debug, Clone)]
struct Entity {
    /// The type name; empty for a complex record.
    name: String,
    args: Vec<Value>,
    /// The partial records of a complex record `( A(..) B(..) )`, in file order.
    parts: Vec<(String, Vec<Value>)>,
}

impl Entity {
    /// The arguments of one partial record of a complex record.
    fn part(&self, name: &str) -> Option<&[Value]> {
        self.parts
            .iter()
            .find(|(part, _)| part == name)
            .map(|(_, args)| args.as_slice())
    }

    /// Whether this record is, or contains, the type `name`.
    fn is(&self, name: &str) -> bool {
        self.name == name || self.part(name).is_some()
    }
}

/// The text under the `DATA;` section, read one record at a time.
struct Cursor<'a> {
    text: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(text: &'a [u8], pos: usize) -> Self {
        Self { text, pos }
    }

    fn at_end(&self) -> bool {
        self.pos >= self.text.len()
    }

    fn rest(&self) -> &'a [u8] {
        &self.text[self.pos..]
    }

    fn peek(&self) -> Option<u8> {
        self.text.get(self.pos).copied()
    }

    fn error(&self, what: &str) -> ReadError {
        let line = self.text[..self.pos.min(self.text.len())]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count()
            + 1;
        ReadError::Parse(format!("line {line}: {what}"))
    }

    fn skip_space(&mut self) -> Result<(), ReadError> {
        loop {
            while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
                self.pos += 1;
            }
            if !self.rest().starts_with(b"/*") {
                return Ok(());
            }
            let close = self
                .rest()
                .windows(2)
                .position(|window| window == b"*/")
                .ok_or_else(|| self.error("a comment is never closed"))?;
            self.pos += close + 2;
        }
    }

    fn eat(&mut self, byte: u8) -> bool {
        if self.peek() == Some(byte) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, byte: u8, what: &str) -> Result<(), ReadError> {
        if self.eat(byte) {
            Ok(())
        } else {
            Err(self.error(what))
        }
    }

    fn digits(&mut self) -> Result<usize, ReadError> {
        let start = self.pos;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.pos += 1;
        }
        if self.pos == start {
            return Err(self.error("a number is missing"));
        }
        let text = std::str::from_utf8(&self.text[start..self.pos])
            .map_err(|_| self.error("a number is not valid text"))?;
        text.parse::<usize>()
            .map_err(|_| self.error("a number is too large"))
    }

    fn id(&mut self) -> Result<usize, ReadError> {
        self.expect(b'#', "an entity reference needs a '#'")?;
        self.digits()
    }

    fn name(&mut self) -> Result<String, ReadError> {
        let start = self.pos;
        while self
            .peek()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            self.pos += 1;
        }
        if self.pos == start {
            return Err(self.error("an entity name is missing"));
        }
        let text = std::str::from_utf8(&self.text[start..self.pos])
            .map_err(|_| self.error("an entity name is not valid text"))?;
        Ok(text.to_string())
    }

    fn quoted(&mut self) -> Result<String, ReadError> {
        self.expect(b'\'', "a string needs an opening quote")?;
        let mut out = String::new();
        loop {
            let byte = self
                .peek()
                .ok_or_else(|| self.error("a string is never closed"))?;
            self.pos += 1;
            if byte == b'\'' {
                if self.peek() == Some(b'\'') {
                    self.pos += 1;
                    out.push('\'');
                } else {
                    return Ok(out);
                }
            } else if byte == b'\\' {
                // ISO 10303-21 escapes; none of the files we read need one,
                // but a backslash must not be mistaken for the end of the text.
                if let Some(next) = self.peek() {
                    out.push(next as char);
                    self.pos += 1;
                }
            } else {
                out.push(byte as char);
            }
        }
    }

    fn enumeration(&mut self) -> Result<String, ReadError> {
        self.expect(b'.', "an enumeration needs a leading dot")?;
        let start = self.pos;
        while self
            .peek()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            self.pos += 1;
        }
        let name = std::str::from_utf8(&self.text[start..self.pos])
            .map_err(|_| self.error("an enumeration is not valid text"))?
            .to_string();
        self.expect(b'.', "an enumeration needs a closing dot")?;
        Ok(name)
    }

    fn number(&mut self) -> Result<Value, ReadError> {
        let start = self.pos;
        while self.peek().is_some_and(|byte| {
            byte.is_ascii_digit() || matches!(byte, b'+' | b'-' | b'.' | b'e' | b'E')
        }) {
            self.pos += 1;
        }
        let text = std::str::from_utf8(&self.text[start..self.pos])
            .map_err(|_| self.error("a number is not valid text"))?;
        if !text.contains(['.', 'e', 'E']) {
            if let Ok(value) = text.parse::<i64>() {
                return Ok(Value::Integer(value));
            }
        }
        let value = text
            .parse::<f64>()
            .map_err(|_| self.error("a number is malformed"))?;
        if !value.is_finite() {
            return Err(self.error("a number is not finite"));
        }
        Ok(Value::Real(value))
    }

    fn value(&mut self) -> Result<Value, ReadError> {
        self.skip_space()?;
        match self.peek() {
            Some(b'#') => Ok(Value::Ref(self.id()?)),
            Some(b'$') => {
                self.pos += 1;
                Ok(Value::Null)
            }
            Some(b'*') => {
                self.pos += 1;
                Ok(Value::Star)
            }
            Some(b'\'') => Ok(Value::Text(self.quoted()?)),
            Some(b'.') => {
                if self
                    .text
                    .get(self.pos + 1)
                    .is_some_and(u8::is_ascii_alphabetic)
                {
                    Ok(Value::Enum(self.enumeration()?))
                } else {
                    self.number()
                }
            }
            Some(b'(') => {
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_space()?;
                    if self.eat(b')') {
                        return Ok(Value::List(items));
                    }
                    items.push(self.value()?);
                    self.skip_space()?;
                    if self.eat(b',') {
                        continue;
                    }
                    if self.eat(b')') {
                        return Ok(Value::List(items));
                    }
                    return Err(self.error("a list needs a comma or a closing parenthesis"));
                }
            }
            Some(byte) if byte.is_ascii_digit() || matches!(byte, b'+' | b'-') => self.number(),
            Some(byte) if byte.is_ascii_alphabetic() => {
                let name = self.name()?;
                Ok(Value::Typed(name, self.arguments()?))
            }
            _ => Err(self.error("a parameter is missing")),
        }
    }

    fn arguments(&mut self) -> Result<Vec<Value>, ReadError> {
        self.skip_space()?;
        self.expect(b'(', "an entity name needs an argument list")?;
        let mut items = Vec::new();
        loop {
            self.skip_space()?;
            if self.eat(b')') {
                return Ok(items);
            }
            items.push(self.value()?);
            self.skip_space()?;
            if self.eat(b',') {
                continue;
            }
            if self.eat(b')') {
                return Ok(items);
            }
            return Err(self.error("an argument list needs a comma or a closing parenthesis"));
        }
    }

    /// A complex record `( A(..) B(..) )`: its partial records in file order.
    fn complex(&mut self) -> Result<Vec<(String, Vec<Value>)>, ReadError> {
        self.expect(b'(', "a complex entity needs an opening parenthesis")?;
        let mut parts = Vec::new();
        loop {
            self.skip_space()?;
            if self.eat(b')') {
                return Ok(parts);
            }
            if self.at_end() {
                return Err(self.error("a complex entity is never closed"));
            }
            let name = self.name()?;
            let args = self.arguments()?;
            parts.push((name, args));
        }
    }
}

/// Read every record after the `DATA;` section.
fn parse_records(text: &str) -> Result<HashMap<usize, Entity>, ReadError> {
    let bytes = text.as_bytes();
    let data = find_data_section(bytes)?;
    let mut cursor = Cursor::new(bytes, data);
    let mut records = HashMap::new();
    loop {
        cursor.skip_space()?;
        if cursor.at_end() {
            return Err(cursor.error("the DATA section has no ENDSEC"));
        }
        if cursor.rest().starts_with(b"ENDSEC") {
            return Ok(records);
        }
        let id = cursor.id()?;
        cursor.skip_space()?;
        cursor.expect(b'=', "an entity record needs '='")?;
        cursor.skip_space()?;
        let entity = if cursor.peek() == Some(b'(') {
            Entity {
                name: String::new(),
                args: Vec::new(),
                parts: cursor.complex()?,
            }
        } else {
            let name = cursor.name()?;
            let args = cursor.arguments()?;
            Entity {
                name,
                args,
                parts: Vec::new(),
            }
        };
        cursor.skip_space()?;
        cursor.expect(b';', "an entity record needs ';'")?;
        records.insert(id, entity);
    }
}

/// The byte just after the `DATA;` keyword.
fn find_data_section(bytes: &[u8]) -> Result<usize, ReadError> {
    // Look for the `DATA;` keyword outside strings and comments. A header
    // string or comment may contain the word `DATA;`; it is not the section.
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        if byte == b'\'' {
            at += 1;
            while at < bytes.len() {
                if bytes[at] == b'\'' {
                    if bytes.get(at + 1) == Some(&b'\'') {
                        at += 2;
                    } else {
                        at += 1;
                        break;
                    }
                } else {
                    at += 1;
                }
            }
        } else if byte == b'/' && bytes.get(at + 1) == Some(&b'*') {
            match bytes[at + 2..]
                .windows(2)
                .position(|window| window == b"*/")
            {
                Some(close) => at += close + 4,
                None => break,
            }
        } else if byte.is_ascii_alphabetic() || byte == b'_' {
            let start = at;
            while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_') {
                at += 1;
            }
            if &bytes[start..at] == b"DATA" {
                let mut cursor = Cursor::new(bytes, at);
                cursor.skip_space()?;
                if cursor.eat(b';') {
                    return Ok(cursor.pos);
                }
            }
        } else {
            at += 1;
        }
    }
    Err(ReadError::Parse(
        "there is no DATA section; this is not a STEP file".to_string(),
    ))
}

/// One record's argument, by index.
fn arg(entity: &Entity, index: usize) -> Result<&Value, ReadError> {
    entity.args.get(index).ok_or_else(|| {
        ReadError::Parse(format!(
            "{} needs at least {} arguments",
            if entity.name.is_empty() {
                "this entity"
            } else {
                entity.name.as_str()
            },
            index + 1
        ))
    })
}

fn as_ref(value: &Value) -> Result<usize, ReadError> {
    match value {
        Value::Ref(id) => Ok(*id),
        _ => Err(ReadError::Parse("expected an entity reference".to_string())),
    }
}

fn as_real(value: &Value) -> Result<f64, ReadError> {
    match value {
        Value::Real(value) => Ok(*value),
        Value::Integer(value) => Ok(*value as f64),
        _ => Err(ReadError::Parse("expected a number".to_string())),
    }
}

fn as_usize(value: &Value) -> Result<usize, ReadError> {
    match value {
        Value::Integer(value) if *value >= 0 => Ok(*value as usize),
        Value::Real(value) if *value >= 0.0 && value.fract() == 0.0 => Ok(*value as usize),
        _ => Err(ReadError::Parse(
            "expected a non-negative whole number".to_string(),
        )),
    }
}

fn as_bool(value: &Value) -> Result<bool, ReadError> {
    match value {
        Value::Enum(flag) if flag == "T" => Ok(true),
        Value::Enum(flag) if flag == "F" => Ok(false),
        _ => Err(ReadError::Parse("expected .T. or .F.".to_string())),
    }
}

fn as_list(value: &Value) -> Result<&[Value], ReadError> {
    match value {
        Value::List(items) => Ok(items),
        _ => Err(ReadError::Parse("expected a list".to_string())),
    }
}

/// An exact rational-quadratic B-spline for a full ellipse (or circle):
/// four quarter arcs of degree 2, nine poles and weights alternating `1` and
/// `sqrt(1/2)`. It is the standard NURBS conic form, scaled per axis; the
/// curve is the exact ellipse everywhere, not an interpolation of it.
fn ellipse_nurbs(ellipse: &Ellipse) -> Result<BSplineCurve, ReadError> {
    let frame = *ellipse.frame();
    let (a, b) = ellipse.radii();
    let local = [
        (a, 0.0),
        (a, b),
        (0.0, b),
        (-a, b),
        (-a, 0.0),
        (-a, -b),
        (0.0, -b),
        (a, -b),
        (a, 0.0),
    ];
    let poles = local
        .iter()
        .map(|&(x, y)| frame.point(x, y, 0.0))
        .collect::<Vec<_>>();
    let diagonal = std::f64::consts::FRAC_1_SQRT_2;
    let weights = vec![
        1.0, diagonal, 1.0, diagonal, 1.0, diagonal, 1.0, diagonal, 1.0,
    ];
    let knots = KnotData::new(
        vec![
            0.0,
            std::f64::consts::FRAC_PI_2,
            PI,
            3.0 * std::f64::consts::FRAC_PI_2,
            TAU,
        ],
        vec![3, 2, 2, 2, 3],
    );
    Ok(BSplineCurve::new(2, poles, Some(weights), &knots)?)
}

/// Recover distinct knots and their multiplicities from an expanded knot
/// vector.
fn knot_data_from_expanded(expanded: &[f64]) -> Result<KnotData, ReadError> {
    let mut knots: Vec<f64> = Vec::new();
    let mut mults: Vec<usize> = Vec::new();
    for &knot in expanded {
        if let Some(&last) = knots.last() {
            if knot == last {
                if let Some(count) = mults.last_mut() {
                    *count += 1;
                }
                continue;
            }
            if knot < last {
                return Err(ReadError::Parse(
                    "a knot vector is not increasing".to_string(),
                ));
            }
        }
        knots.push(knot);
        mults.push(1);
    }
    if knots.is_empty() {
        return Err(ReadError::Parse("a knot vector is empty".to_string()));
    }
    Ok(KnotData::new(knots, mults))
}

/// Join an open conic edge that a writer split at its vertex back into the one
/// edge it came from. Both OCCT's writer and ours split a hyperbola or parabola
/// arc where it crosses the conic's vertex, so that each half's parameter-space
/// curve stays inside the file's tolerance; the solid's boundary has no corner
/// there, so the reader folds the two halves back together. Only two same-sense
/// pieces of one conic that meet at a vertex used by no other edge, and that
/// appear next to each other in every loop, are joined; anything else is left
/// as written.
fn merge_split_conics(records: &mut HashMap<usize, Entity>) {
    #[derive(Clone, Copy)]
    struct Piece {
        start: usize,
        end: usize,
        curve: usize,
    }

    let conic_curves: HashSet<usize> = records
        .iter()
        .filter(|(_, entity)| matches!(entity.name.as_str(), "HYPERBOLA" | "PARABOLA"))
        .map(|(id, _)| *id)
        .collect();
    if conic_curves.is_empty() {
        return;
    }
    let mut pieces: HashMap<usize, Piece> = HashMap::new();
    let mut endpoint_count: HashMap<usize, usize> = HashMap::new();
    for (&id, entity) in records.iter() {
        if entity.name != "EDGE_CURVE" || entity.args.len() < 5 {
            continue;
        }
        let (Ok(start), Ok(end), Ok(curve)) = (
            as_ref(&entity.args[1]),
            as_ref(&entity.args[2]),
            as_ref(&entity.args[3]),
        ) else {
            continue;
        };
        *endpoint_count.entry(start).or_insert(0) += 1;
        *endpoint_count.entry(end).or_insert(0) += 1;
        let same_sense = matches!(entity.args[4], Value::Enum(ref flag) if flag == "T");
        if same_sense && conic_curves.contains(&curve) && start != end {
            pieces.insert(id, Piece { start, end, curve });
        }
    }
    if pieces.len() < 2 {
        return;
    }

    let mut root_of: HashMap<usize, usize> = HashMap::new();
    let mut dropped: HashSet<usize> = HashSet::new();
    loop {
        let mut ids: Vec<usize> = pieces
            .keys()
            .copied()
            .filter(|id| !dropped.contains(id))
            .collect();
        ids.sort_unstable();
        let mut changed = false;
        for id in ids {
            let piece = pieces[&id];
            if endpoint_count.get(&piece.end).copied().unwrap_or(0) != 2 {
                continue;
            }
            let live_ends = pieces
                .iter()
                .filter(|(other, candidate)| !dropped.contains(other) && candidate.end == piece.end)
                .count();
            let live_starts = pieces
                .iter()
                .filter(|(other, candidate)| {
                    !dropped.contains(other) && candidate.start == piece.end
                })
                .count();
            if live_ends != 1 || live_starts != 1 {
                continue;
            }
            let next = pieces
                .iter()
                .filter(|(other, candidate)| {
                    **other != id
                        && !dropped.contains(other)
                        && candidate.start == piece.end
                        && candidate.curve == piece.curve
                })
                .map(|(other, _)| *other)
                .min();
            let Some(next) = next else {
                continue;
            };
            let next_piece = pieces[&next];
            if next_piece.end == piece.start {
                continue;
            }
            if let Some(entry) = pieces.get_mut(&id) {
                entry.end = next_piece.end;
            }
            dropped.insert(next);
            for root in root_of.values_mut() {
                if *root == next {
                    *root = id;
                }
            }
            root_of.insert(next, id);
            changed = true;
        }
        if !changed {
            break;
        }
    }
    if root_of.is_empty() {
        return;
    }

    let mut chain_size: HashMap<usize, usize> = HashMap::new();
    for root in root_of.values() {
        chain_size.entry(*root).or_insert(1);
    }
    for (dropped_id, root) in &root_of {
        let _ = dropped_id;
        if let Some(size) = chain_size.get_mut(root) {
            *size += 1;
        }
    }

    let mut max_id = records.keys().copied().max().unwrap_or(0);
    let mut pending_entities: Vec<(usize, Entity)> = Vec::new();
    let mut loop_updates: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut loops: Vec<usize> = records
        .iter()
        .filter(|(_, entity)| entity.name == "EDGE_LOOP" && !entity.args.is_empty())
        .map(|(&id, _)| id)
        .collect();
    loops.sort_unstable();
    let mut abort = false;
    for loop_id in loops {
        let entity = &records[&loop_id];
        let Value::List(items) = &entity.args[1] else {
            abort = true;
            break;
        };
        let mut resolved: Vec<(usize, bool)> = Vec::with_capacity(items.len());
        let mut uses_dropped = false;
        for item in items {
            let Ok(oriented_id) = as_ref(item) else {
                abort = true;
                break;
            };
            let Some(oriented) = records.get(&oriented_id) else {
                abort = true;
                break;
            };
            if oriented.name != "ORIENTED_EDGE" || oriented.args.len() < 5 {
                abort = true;
                break;
            }
            let (Ok(edge_id), Value::Enum(flag)) = (as_ref(&oriented.args[3]), &oriented.args[4])
            else {
                abort = true;
                break;
            };
            if flag != "T" && flag != "F" {
                abort = true;
                break;
            }
            let forward = flag == "T";
            if root_of.contains_key(&edge_id) {
                uses_dropped = true;
            }
            let root = root_of.get(&edge_id).copied().unwrap_or(edge_id);
            resolved.push((root, forward));
        }
        if abort {
            break;
        }
        if !uses_dropped {
            continue;
        }
        let count = resolved.len();
        for (&root, &size) in &chain_size {
            let positions: Vec<usize> = resolved
                .iter()
                .enumerate()
                .filter(|(_, (candidate, _))| *candidate == root)
                .map(|(index, _)| index)
                .collect();
            if positions.is_empty() {
                continue;
            }
            if positions.len() != size {
                abort = true;
                break;
            }
            let first_flag = resolved[positions[0]].1;
            if positions
                .iter()
                .any(|&index| resolved[index].1 != first_flag)
            {
                abort = true;
                break;
            }
            if positions.len() < count {
                let runs = (0..count)
                    .filter(|&index| {
                        resolved[index].0 == root && resolved[(index + count - 1) % count].0 != root
                    })
                    .count();
                if runs != 1 {
                    abort = true;
                    break;
                }
            }
        }
        if abort {
            break;
        }
        // Collapse each contiguous run of one (edge, direction) into one use.
        let start = (0..count)
            .find(|&index| resolved[index] != resolved[(index + count - 1) % count])
            .unwrap_or(0);
        let mut rewritten = Vec::new();
        let mut index = 0;
        while index < count {
            let key = resolved[(start + index) % count];
            index += 1;
            while index < count && resolved[(start + index) % count] == key {
                index += 1;
            }
            max_id += 1;
            let new_id = max_id;
            pending_entities.push((
                new_id,
                Entity {
                    name: "ORIENTED_EDGE".to_string(),
                    args: vec![
                        Value::Text(String::new()),
                        Value::Star,
                        Value::Star,
                        Value::Ref(key.0),
                        Value::Enum(if key.1 { "T" } else { "F" }.to_string()),
                    ],
                    parts: Vec::new(),
                },
            ));
            rewritten.push(new_id);
        }
        loop_updates.push((loop_id, rewritten));
    }
    if abort {
        return;
    }
    for (id, entity) in pending_entities {
        records.insert(id, entity);
    }
    for (loop_id, new_list) in loop_updates {
        if let Some(entity) = records.get_mut(&loop_id) {
            entity.args[1] = Value::List(new_list.into_iter().map(Value::Ref).collect());
        }
    }
    for id in &dropped {
        records.remove(id);
    }
    for (id, piece) in &pieces {
        if dropped.contains(id) {
            continue;
        }
        if let Some(entity) = records.get_mut(id) {
            entity.args[2] = Value::Ref(piece.end);
        }
    }
}

/// Builds one shape from the records, sharing vertices and edges by record id.
struct Builder {
    records: HashMap<usize, Entity>,
    shape: ShapeBuilder,
    vertex_of: HashMap<usize, VertexId>,
    edge_of: HashMap<usize, (EdgeId, bool)>,
    /// Keyed by record id and whether the shell turns the face round.
    face_of: HashMap<(usize, bool), FaceId>,
    /// Faces whose loops are walked against every neighbour; see `shell`.
    flipped: HashSet<usize>,
    /// Millimetres per file length unit.
    length_unit: f64,
    /// Radians per file plane-angle unit.
    angle_unit: f64,
    /// Where the solid being read sits in the assembly.
    placement: Placement,
}

impl Builder {
    fn entity(&self, id: usize) -> Result<Entity, ReadError> {
        self.records
            .get(&id)
            .cloned()
            .ok_or_else(|| ReadError::Parse(format!("entity #{id} is not in the file")))
    }

    fn expect_name(&self, entity: &Entity, name: &str) -> Result<(), ReadError> {
        if entity.name == name {
            Ok(())
        } else {
            Err(ReadError::Unsupported(format!(
                "expected {name}, found {}",
                entity.name
            )))
        }
    }

    fn point(&self, id: usize) -> Result<Vec3, ReadError> {
        let entity = self.entity(id)?;
        self.expect_name(&entity, "CARTESIAN_POINT")?;
        let coordinates = as_list(arg(&entity, 1)?)?;
        if coordinates.len() != 3 {
            return Err(ReadError::Parse(
                "a CARTESIAN_POINT needs three coordinates".to_string(),
            ));
        }
        let raw = Vec3::new(
            as_real(&coordinates[0])?,
            as_real(&coordinates[1])?,
            as_real(&coordinates[2])?,
        );
        Ok(self.placement.apply_point(raw * self.length_unit))
    }

    /// A length on the file, in millimetres.
    fn length(&self, value: &Value) -> Result<f64, ReadError> {
        Ok(as_real(value)? * self.length_unit)
    }

    fn direction(&self, id: usize) -> Result<Vec3, ReadError> {
        let entity = self.entity(id)?;
        self.expect_name(&entity, "DIRECTION")?;
        let ratios = as_list(arg(&entity, 1)?)?;
        if ratios.len() != 3 {
            return Err(ReadError::Parse(
                "a DIRECTION needs three ratios".to_string(),
            ));
        }
        let raw = Vec3::new(
            as_real(&ratios[0])?,
            as_real(&ratios[1])?,
            as_real(&ratios[2])?,
        );
        Ok(self.placement.apply_vector(raw))
    }

    fn frame(&self, id: usize) -> Result<Frame, ReadError> {
        let entity = self.entity(id)?;
        self.expect_name(&entity, "AXIS2_PLACEMENT_3D")?;
        let origin = self.point(as_ref(arg(&entity, 1)?)?)?;
        let axis = match arg(&entity, 2)? {
            Value::Null | Value::Star => Vec3::Z,
            Value::Ref(id) => self.direction(*id)?,
            _ => {
                return Err(ReadError::Parse(
                    "a placement axis is malformed".to_string(),
                ));
            }
        };
        match arg(&entity, 3)? {
            Value::Null | Value::Star => Ok(Frame::new(origin, axis)?),
            Value::Ref(id) => Ok(Frame::with_x(origin, axis, self.direction(*id)?)?),
            _ => Err(ReadError::Parse(
                "a placement reference direction is malformed".to_string(),
            )),
        }
    }

    fn vector(&self, id: usize) -> Result<Vec3, ReadError> {
        let entity = self.entity(id)?;
        self.expect_name(&entity, "VECTOR")?;
        let direction = self.direction(as_ref(arg(&entity, 1)?)?)?;
        let magnitude = self.length(arg(&entity, 2)?)?;
        Ok(direction * magnitude)
    }

    /// A surface, and whether the kernel's chart of it runs the opposite way
    /// round from the file's. `ADVANCED_FACE.same_sense` relates the face to
    /// the file's surface, so a re-represented surface must say when its own
    /// normal points the other way.
    fn surface(&self, id: usize) -> Result<(FaceSurface, bool), ReadError> {
        let entity = self.entity(id)?;
        Ok(match entity.name.as_str() {
            "PLANE" => (
                FaceSurface::Plane(Plane::new(self.frame(as_ref(arg(&entity, 1)?)?)?)),
                false,
            ),
            "CYLINDRICAL_SURFACE" => (
                FaceSurface::Cylinder(Cylinder::new(
                    self.frame(as_ref(arg(&entity, 1)?)?)?,
                    self.length(arg(&entity, 2)?)?,
                )?),
                false,
            ),
            "CONICAL_SURFACE" => (
                FaceSurface::Cone(Cone::new(
                    self.frame(as_ref(arg(&entity, 1)?)?)?,
                    self.length(arg(&entity, 2)?)?,
                    as_real(arg(&entity, 3)?)? * self.angle_unit,
                )?),
                false,
            ),
            "SPHERICAL_SURFACE" => (
                FaceSurface::Sphere(Sphere::new(
                    self.frame(as_ref(arg(&entity, 1)?)?)?,
                    self.length(arg(&entity, 2)?)?,
                )?),
                false,
            ),
            "TOROIDAL_SURFACE" => (
                FaceSurface::Torus(Torus::new(
                    self.frame(as_ref(arg(&entity, 1)?)?)?,
                    self.length(arg(&entity, 2)?)?,
                    self.length(arg(&entity, 3)?)?,
                )?),
                false,
            ),
            "SURFACE_OF_REVOLUTION" => self.revolution(&entity)?,
            "SURFACE_OF_LINEAR_EXTRUSION" => self.linear_extrusion(&entity)?,
            "B_SPLINE_SURFACE_WITH_KNOTS" => {
                (FaceSurface::BSpline(self.bspline_surface(&entity)?), false)
            }
            "" => {
                if entity
                    .parts
                    .iter()
                    .any(|(part, _)| part == "B_SPLINE_SURFACE_WITH_KNOTS")
                {
                    return Ok((
                        FaceSurface::BSpline(self.bspline_surface_complex(&entity)?),
                        false,
                    ));
                }
                let what = if entity
                    .parts
                    .iter()
                    .any(|(part, _)| part.starts_with("B_SPLINE_SURFACE"))
                {
                    "a B-spline surface"
                } else {
                    "a surface this build does not represent"
                };
                return Err(ReadError::Unsupported(format!(
                    "surface ({}) is {what}; this build reads only plane, cylinder, cone, \
                     sphere and torus faces",
                    entity_part_names(&entity)
                )));
            }
            other => {
                return Err(ReadError::Unsupported(format!(
                    "surface {other} is {}; this build reads only plane, cylinder, cone, \
                     sphere and torus faces",
                    surface_plain_name(other)
                )));
            }
        })
    }

    /// A surface of linear extrusion: a profile curve `C(u)` swept along a
    /// fixed direction `V`, `S(u, v) = C(u) + v V` (OCCT's
    /// `Geom_SurfaceOfLinearExtrusion`).
    ///
    /// A circle swept along its own normal is a cylinder. OCCT can write an
    /// ordinary cylinder this way (`SURFACE_OF_LINEAR_EXTRUSION` of a
    /// `CIRCLE`), so read that exact case as `Cylinder`, as before.
    ///
    /// An ellipse or a B-spline (including a rational one) swept along any
    /// direction is a tensor-product surface of degree `(degree, 1)` that is
    /// *exact*: the profile curve is the surface's `u` section and the sweep
    /// is its linear `v` direction. An ellipse is first written in its exact
    /// rational-quadratic NURBS form (four quarter arcs, weights 1 and
    /// sqrt(1/2)); a B-spline profile already has its own exact poles,
    /// weights and knots. The `v` parameter is the true distance along the
    /// unit sweep direction, with a range that covers every point the file
    /// carries, so the boundary loops project to the exact chart rectangle.
    ///
    /// The returned flag is `true` when the extrusion is read as a cylinder
    /// running against the circle's normal: the file's surface normal is then
    /// the inward radial one, the opposite of the cylinder chart's outward
    /// normal. The NURBS conversion keeps the file's `(u, v)` orientation, so
    /// its flag is always `false`.
    fn linear_extrusion(&self, entity: &Entity) -> Result<(FaceSurface, bool), ReadError> {
        let profile = self.entity(as_ref(arg(entity, 1)?)?)?;
        let sweep = self.vector(as_ref(arg(entity, 2)?)?)?;
        let sweep_norm = sweep.norm();
        if !sweep_norm.is_finite() || sweep_norm <= 1e-12 * (1.0 + sweep_norm) {
            return Err(ReadError::Unsupported(
                "a surface of linear extrusion with a zero-length sweep".to_string(),
            ));
        }
        match profile.name.as_str() {
            "CIRCLE" => {
                let circle = Circle::new(
                    self.frame(as_ref(arg(&profile, 1)?)?)?,
                    self.length(arg(&profile, 2)?)?,
                )?;
                let normal = circle.frame().z();
                let reach = 1.0 + circle.radius() + sweep_norm;
                let along = sweep.dot(normal);
                if (sweep - normal * along).norm() <= 1e-9 * reach {
                    return Ok((
                        FaceSurface::Cylinder(Cylinder::new(*circle.frame(), circle.radius())?),
                        along < 0.0,
                    ));
                }
                // An oblique sweep of a circle is an exact elliptic cylinder.
                let ellipse = Ellipse::new(*circle.frame(), circle.radius(), circle.radius())?;
                let curve = ellipse_nurbs(&ellipse)?;
                self.extrusion_nurbs(&curve, sweep)
            }
            "ELLIPSE" => {
                let ellipse = Ellipse::new(
                    self.frame(as_ref(arg(&profile, 1)?)?)?,
                    self.length(arg(&profile, 2)?)?,
                    self.length(arg(&profile, 3)?)?,
                )?;
                let (major, minor) = ellipse.radii();
                if major <= 0.0 || minor <= 0.0 {
                    return Err(ReadError::Unsupported(
                        "a surface of linear extrusion of a degenerate ellipse (a zero \
                         semi-axis) has no regular surface"
                            .to_string(),
                    ));
                }
                let curve = ellipse_nurbs(&ellipse)?;
                self.extrusion_nurbs(&curve, sweep)
            }
            "B_SPLINE_CURVE_WITH_KNOTS" => {
                let curve = self.bspline(&profile)?;
                self.extrusion_nurbs(&curve, sweep)
            }
            "" if profile
                .parts
                .iter()
                .any(|(part, _)| part == "B_SPLINE_CURVE_WITH_KNOTS") =>
            {
                let curve = self.bspline_complex(&profile)?;
                self.extrusion_nurbs(&curve, sweep)
            }
            other => Err(ReadError::Unsupported(format!(
                "a surface of linear extrusion of {} ({}); this build reads only an \
                 extruded circle, ellipse or B-spline curve",
                surface_plain_name(other),
                other
            ))),
        }
    }

    /// The exact rational tensor-product surface `S(u, v) = C(u) + v V` for a
    /// B-spline (or NURBS) profile swept along `sweep`.
    ///
    /// `V` is the unit sweep direction and `v` is distance along it. Its range
    /// is taken from every `CARTESIAN_POINT` in the file with a small margin:
    /// a surface of linear extrusion is unbounded along `v`, and the face
    /// loops are what choose the interval this face occupies. Covering all the
    /// file's points guarantees every boundary point lies strictly inside the
    /// patch so `project_point` never clamps a loop onto a shortened surface.
    fn extrusion_nurbs(
        &self,
        profile: &BSplineCurve,
        sweep: Vec3,
    ) -> Result<(FaceSurface, bool), ReadError> {
        let norm = sweep.norm();
        let direction = sweep * (1.0 / norm);
        let origin = profile.point(profile.domain().0)?;
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        for record in self.records.values() {
            if record.name != "CARTESIAN_POINT" {
                continue;
            }
            let Some(value) = record.args.get(1) else {
                continue;
            };
            let Ok(coordinates) = as_list(value) else {
                continue;
            };
            if coordinates.len() != 3 {
                continue;
            }
            let (Ok(x), Ok(y), Ok(z)) = (
                as_real(&coordinates[0]),
                as_real(&coordinates[1]),
                as_real(&coordinates[2]),
            ) else {
                continue;
            };
            let point = self
                .placement
                .apply_point(Vec3::new(x, y, z) * self.length_unit);
            let along = (point - origin).dot(direction);
            if along.is_finite() {
                low = low.min(along);
                high = high.max(along);
            }
        }
        if !(low.is_finite() && high.is_finite() && high > low) {
            low = -1.0;
            high = 1.0;
        }
        let margin = 0.05 * (high - low) + 1e-3;
        let (v0, v1) = (low - margin, high + margin);
        let mut poles = Vec::with_capacity(profile.poles().len());
        let mut weights = profile
            .weights()
            .map(|_| Vec::with_capacity(profile.poles().len()));
        for (index, pole) in profile.poles().iter().enumerate() {
            poles.push(vec![*pole + direction * v0, *pole + direction * v1]);
            if let (Some(rows), Some(values)) = (&mut weights, profile.weights()) {
                rows.push(vec![values[index], values[index]]);
            }
        }
        let knots_u = knot_data_from_expanded(profile.expanded_knots())?;
        let knots_v = KnotData::new(vec![v0, v1], vec![2, 2]);
        let surface = BSplineSurface::new(profile.degree(), 1, poles, weights, &knots_u, &knots_v)?;
        Ok((FaceSurface::BSpline(surface), false))
    }

    /// A surface of revolution whose profile is a circle in a plane through
    /// the axis is a torus: the circle's centre and radius are the tube's, and
    /// its distance from the axis is the major radius. OCCT writes this form
    /// for `revolve`, even when the result is an ordinary torus, so read it as
    /// one instead of refusing a shape that has an exact elementary surface.
    ///
    /// The returned flag is `true` when the torus chart's normal is the
    /// opposite of the revolution surface's: the file's circle winds the tube
    /// the other way, which no choice of torus frame can undo.
    fn revolution(&self, entity: &Entity) -> Result<(FaceSurface, bool), ReadError> {
        let profile = self.entity(as_ref(arg(entity, 1)?)?)?;
        let axis = self.entity(as_ref(arg(entity, 2)?)?)?;
        self.expect_name(&axis, "AXIS1_PLACEMENT")?;
        let location = self.point(as_ref(arg(&axis, 1)?)?)?;
        let direction = self.direction(as_ref(arg(&axis, 2)?)?)?;
        if profile.name != "CIRCLE" {
            let spline = if profile.name == "B_SPLINE_CURVE_WITH_KNOTS" {
                Some(self.bspline(&profile)?)
            } else if profile.name.is_empty()
                && profile
                    .parts
                    .iter()
                    .any(|(part, _)| part == "B_SPLINE_CURVE_WITH_KNOTS")
            {
                Some(self.bspline_complex(&profile)?)
            } else {
                None
            };
            if let Some(profile) = spline {
                return self.revolution_spline(location, direction, &profile);
            }
            return Err(ReadError::Unsupported(format!(
                "a surface of revolution whose profile is {} ({}); this build reads only \
                 a circle swept about a parallel axis (a torus) or a B-spline profile",
                surface_plain_name(&profile.name),
                profile.name
            )));
        }
        let circle = Circle::new(
            self.frame(as_ref(arg(&profile, 1)?)?)?,
            self.length(arg(&profile, 2)?)?,
        )?;
        let center = circle.frame().origin();
        let normal = circle.frame().z();
        let minor = circle.radius();
        let reach = center.distance(location) + minor;

        // The axis has to be in the circle's plane, or the revolution is not a
        // torus (a profile in a plane that merely crosses the axis sweeps a
        // different surface entirely).
        let tolerance = 1e-9 * (1.0 + reach);
        if normal.dot(direction).abs() > tolerance
            || normal.dot(location - center).abs() > tolerance
        {
            return Err(ReadError::Unsupported(
                "the axis of the surface of revolution is not in the circle's plane".to_string(),
            ));
        }
        let along = (center - location).dot(direction);
        let foot = location + direction * along;
        let radial = center - foot;
        let major = radial.norm();
        if major <= tolerance || minor <= tolerance {
            return Err(ReadError::Unsupported(
                "the surface of revolution has a zero major or minor radius".to_string(),
            ));
        }
        let x = radial / major;
        let torus = Torus::new(Frame::with_x(foot, direction, x)?, major, minor)?;

        // Check the claim before trusting it: three points of the profile at
        // each of three angles of revolution must lie on the torus. Only
        // points on the near side of the axis count: a profile that crosses
        // the axis folds onto the far sheet, where the surface of revolution
        // leaves the torus. A face there fails the shell's own edge-on-surface
        // check, so nothing is read wrong; such a face just is not a torus.
        let mut worst: f64 = 0.0;
        let mut checked = 0usize;
        for step in 0..3 {
            let angle = TAU * f64::from(step) / 3.0;
            let (sin, cos) = angle.sin_cos();
            let base =
                center + circle.frame().x() * (minor * cos) + circle.frame().y() * (minor * sin);
            if (base - foot).dot(x) <= tolerance {
                continue;
            }
            checked += 1;
            for turn in 0..3 {
                let point = revolve(base, location, direction, TAU * f64::from(turn) / 3.0);
                let foot = torus.project_point(point)?;
                worst = worst.max(point.distance(torus.point(foot.u, foot.v)?));
            }
        }
        if checked == 0 || worst > 1e-7 * (1.0 + reach) {
            return Err(ReadError::Unsupported(
                "the surface of revolution is not a circle swept about a parallel axis".to_string(),
            ));
        }
        // A profile that reaches the axis makes a folded surface: only its
        // near side is this torus, so a face on the far side must not be read
        // as one. The reader's boundary points come from the file's edges, and
        // a far-side edge is not on the torus at all, so the shell check would
        // refuse it; the flag below still has to describe the near side.
        let flipped = normal.dot(x.cross(direction)) < 0.0;
        Ok((FaceSurface::Torus(torus), flipped))
    }

    /// A surface of revolution whose profile is a B-spline (or rational
    /// B-spline) curve, written as one exact rational tensor-product surface.
    ///
    /// Each quarter turn of the revolution is a rational quadratic arc in
    /// `u`: nine poles around the full turn, weights alternating `1` and
    /// `sqrt(1/2)`, and knots at every quarter turn. The profile's own poles
    /// and weights become the `v` rows, so the surface matches the profile
    /// exactly at every parameter.
    fn revolution_spline(
        &self,
        location: Vec3,
        direction: Vec3,
        profile: &BSplineCurve,
    ) -> Result<(FaceSurface, bool), ReadError> {
        let norm = direction.norm();
        if !norm.is_finite() || norm <= 0.0 {
            return Err(ReadError::Parse(
                "the axis of a surface of revolution has no direction".to_string(),
            ));
        }
        let axis = direction * (1.0 / norm);
        let profile_poles = profile.poles();
        let profile_weights = profile.weights();
        let mut poles = Vec::with_capacity(9);
        let mut weights = Vec::with_capacity(9);
        for index in 0..9u32 {
            let angle = f64::from(index) * PI / 4.0;
            let (sin, cos) = angle.sin_cos();
            let weight_u = if index % 2 == 0 {
                1.0
            } else {
                std::f64::consts::FRAC_1_SQRT_2
            };
            let mut row = Vec::with_capacity(profile_poles.len());
            let mut weight_row = Vec::with_capacity(profile_poles.len());
            for (column, pole) in profile_poles.iter().enumerate() {
                let offset = *pole - location;
                let parallel = location + axis * offset.dot(axis);
                let radial = *pole - parallel;
                let turned = radial * cos + axis.cross(radial) * sin;
                row.push(parallel + turned * (1.0 / weight_u));
                let profile_weight = profile_weights.map_or(1.0, |list| list[column]);
                weight_row.push(weight_u * profile_weight);
            }
            poles.push(row);
            weights.push(weight_row);
        }
        let knots_u = KnotData::new(
            vec![
                0.0,
                std::f64::consts::FRAC_PI_2,
                PI,
                3.0 * std::f64::consts::FRAC_PI_2,
                TAU,
            ],
            vec![3, 2, 2, 2, 3],
        );
        let knots_v = knot_data_from_expanded(profile.expanded_knots())?;
        let surface = BSplineSurface::new(
            2,
            profile.degree(),
            poles,
            Some(weights),
            &knots_u,
            &knots_v,
        )?;
        Ok((FaceSurface::BSpline(surface), false))
    }

    /// A `B_SPLINE_SURFACE_WITH_KNOTS` record, the simplified form OCCT writes
    /// for an untrimmed B-spline surface.
    fn bspline_surface(&self, entity: &Entity) -> Result<BSplineSurface, ReadError> {
        let degree_u = as_usize(arg(entity, 1)?)?;
        let degree_v = as_usize(arg(entity, 2)?)?;
        let poles = self.point_grid(arg(entity, 3)?)?;
        let u_mults: Vec<usize> = as_list(arg(entity, 8)?)?
            .iter()
            .map(as_usize)
            .collect::<Result<_, _>>()?;
        let v_mults: Vec<usize> = as_list(arg(entity, 9)?)?
            .iter()
            .map(as_usize)
            .collect::<Result<_, _>>()?;
        let u_knots: Vec<f64> = as_list(arg(entity, 10)?)?
            .iter()
            .map(as_real)
            .collect::<Result<_, _>>()?;
        let v_knots: Vec<f64> = as_list(arg(entity, 11)?)?
            .iter()
            .map(as_real)
            .collect::<Result<_, _>>()?;
        let weights = match entity.args.get(13) {
            Some(Value::List(_)) => Some(self.weight_grid(arg(entity, 13)?)?),
            _ => match entity.args.get(12) {
                Some(Value::List(_)) => Some(self.weight_grid(arg(entity, 12)?)?),
                _ => None,
            },
        };
        let knots_u = KnotData::new(u_knots, u_mults);
        let knots_v = KnotData::new(v_knots, v_mults);
        Ok(BSplineSurface::new(
            degree_u, degree_v, poles, weights, &knots_u, &knots_v,
        )?)
    }

    /// A B-spline surface written as a complex record:
    ///
    /// ```text
    /// ( BOUNDED_SURFACE() B_SPLINE_SURFACE(...) B_SPLINE_SURFACE_WITH_KNOTS(...)
    ///   GEOMETRIC_REPRESENTATION_ITEM() [RATIONAL_B_SPLINE_SURFACE(...)]
    ///   REPRESENTATION_ITEM('') SURFACE() )
    /// ```
    ///
    /// As for curves, the record's parts split one surface's attributes.
    fn bspline_surface_complex(&self, entity: &Entity) -> Result<BSplineSurface, ReadError> {
        let part = |name: &str| {
            entity
                .parts
                .iter()
                .find(|(part, _)| part == name)
                .map(|(_, args)| args)
        };
        let Some(base) = part("B_SPLINE_SURFACE") else {
            return Err(ReadError::Unsupported(format!(
                "the surface record ({}) has no B_SPLINE_SURFACE part",
                entity_part_names(entity)
            )));
        };
        let Some(with_knots) = part("B_SPLINE_SURFACE_WITH_KNOTS") else {
            return Err(ReadError::Unsupported(format!(
                "the surface record ({}) is a B-spline without knots, so it cannot be evaluated",
                entity_part_names(entity)
            )));
        };
        if base.len() < 3 || with_knots.len() < 4 {
            return Err(ReadError::Parse(
                "a complex B-spline surface has too few arguments".to_string(),
            ));
        }
        let degree_u = as_usize(&base[0])?;
        let degree_v = as_usize(&base[1])?;
        let poles = self.point_grid(&base[2])?;
        let u_mults: Vec<usize> = as_list(&with_knots[0])?
            .iter()
            .map(as_usize)
            .collect::<Result<_, _>>()?;
        let v_mults: Vec<usize> = as_list(&with_knots[1])?
            .iter()
            .map(as_usize)
            .collect::<Result<_, _>>()?;
        let u_knots: Vec<f64> = as_list(&with_knots[2])?
            .iter()
            .map(as_real)
            .collect::<Result<_, _>>()?;
        let v_knots: Vec<f64> = as_list(&with_knots[3])?
            .iter()
            .map(as_real)
            .collect::<Result<_, _>>()?;
        let weights = match part("RATIONAL_B_SPLINE_SURFACE") {
            Some(args) => {
                let values = args.first().ok_or_else(|| {
                    ReadError::Parse("a rational B-spline surface has no weight grid".to_string())
                })?;
                Some(self.weight_grid(values)?)
            }
            None => None,
        };
        let knots_u = KnotData::new(u_knots, u_mults);
        let knots_v = KnotData::new(v_knots, v_mults);
        Ok(BSplineSurface::new(
            degree_u, degree_v, poles, weights, &knots_u, &knots_v,
        )?)
    }

    /// The pole grid of a B-spline surface, resolved through the
    /// `CARTESIAN_POINT` records. Rows are `u`, columns are `v`.
    fn point_grid(&self, value: &Value) -> Result<Vec<Vec<Vec3>>, ReadError> {
        let rows = as_list(value)?;
        let mut grid = Vec::with_capacity(rows.len());
        for row in rows {
            let ids = as_list(row)?;
            let mut points = Vec::with_capacity(ids.len());
            for id in ids {
                points.push(self.point(as_ref(id)?)?);
            }
            grid.push(points);
        }
        Ok(grid)
    }

    /// The weight grid of a rational B-spline surface, row-major in `u` then
    /// `v` like the pole grid.
    fn weight_grid(&self, value: &Value) -> Result<Vec<Vec<f64>>, ReadError> {
        let rows = as_list(value)?;
        let mut grid = Vec::with_capacity(rows.len());
        for row in rows {
            let weights = as_list(row)?
                .iter()
                .map(as_real)
                .collect::<Result<Vec<_>, _>>()?;
            grid.push(weights);
        }
        Ok(grid)
    }

    fn bspline(&self, entity: &Entity) -> Result<BSplineCurve, ReadError> {
        let degree = as_usize(arg(entity, 1)?)?;
        let pole_ids = as_list(arg(entity, 2)?)?;
        let mults: Vec<usize> = as_list(arg(entity, 6)?)?
            .iter()
            .map(as_usize)
            .collect::<Result<_, _>>()?;
        let knots: Vec<f64> = as_list(arg(entity, 7)?)?
            .iter()
            .map(as_real)
            .collect::<Result<_, _>>()?;
        // A rational curve is usually a complex record, but this writer also
        // emits it as one record with the weights in an extra argument. Read
        // both forms: the weights are exact, so dropping them would bend the
        // curve.
        let weights: Option<Vec<f64>> = match entity.args.get(8) {
            Some(Value::List(_)) => Some(
                as_list(arg(entity, 8)?)?
                    .iter()
                    .map(as_real)
                    .collect::<Result<_, _>>()?,
            ),
            _ => None,
        };
        let knot_data = KnotData::new(knots, mults);
        Ok(BSplineCurve::new(
            degree,
            self.points(pole_ids)?,
            weights,
            &knot_data,
        )?)
    }

    /// The pole points of a B-spline, resolved through their `CARTESIAN_POINT`
    /// records.
    fn points(&self, ids: &[Value]) -> Result<Vec<Vec3>, ReadError> {
        let mut points = Vec::with_capacity(ids.len());
        for pole in ids {
            points.push(self.point(as_ref(pole)?)?);
        }
        Ok(points)
    }

    /// A B-spline written as a complex record:
    ///
    /// ```text
    /// ( BOUNDED_CURVE() B_SPLINE_CURVE(...) B_SPLINE_CURVE_WITH_KNOTS(...)
    ///   [RATIONAL_B_SPLINE_CURVE(...)] CURVE() ... )
    /// ```
    ///
    /// The record's parts split the attributes of one curve, so their argument
    /// lists are concatenated rather than read on their own. This is how OCCT
    /// writes most curves that are not lines or conics.
    fn bspline_complex(&self, entity: &Entity) -> Result<BSplineCurve, ReadError> {
        let part = |name: &str| {
            entity
                .parts
                .iter()
                .find(|(part, _)| part == name)
                .map(|(_, args)| args)
        };
        let Some(base) = part("B_SPLINE_CURVE") else {
            return Err(ReadError::Unsupported(format!(
                "the curve record ({}) has no B_SPLINE_CURVE part",
                entity_part_names(entity)
            )));
        };
        let Some(with_knots) = part("B_SPLINE_CURVE_WITH_KNOTS") else {
            return Err(ReadError::Unsupported(format!(
                "the curve record ({}) is a B-spline without knots, so it cannot be evaluated",
                entity_part_names(entity)
            )));
        };
        if base.len() < 2 || with_knots.len() < 2 {
            return Err(ReadError::Parse(
                "a complex B-spline curve has too few arguments".to_string(),
            ));
        }
        let degree = as_usize(&base[0])?;
        let pole_ids = as_list(&base[1])?;
        let mults: Vec<usize> = as_list(&with_knots[0])?
            .iter()
            .map(as_usize)
            .collect::<Result<_, _>>()?;
        let knots: Vec<f64> = as_list(&with_knots[1])?
            .iter()
            .map(as_real)
            .collect::<Result<_, _>>()?;
        let weights: Option<Vec<f64>> = match part("RATIONAL_B_SPLINE_CURVE") {
            Some(args) => {
                let values = args.first().ok_or_else(|| {
                    ReadError::Parse("a rational B-spline has no weight list".to_string())
                })?;
                Some(
                    as_list(values)?
                        .iter()
                        .map(as_real)
                        .collect::<Result<_, _>>()?,
                )
            }
            None => None,
        };
        let knot_data = KnotData::new(knots, mults);
        Ok(BSplineCurve::new(
            degree,
            self.points(pole_ids)?,
            weights,
            &knot_data,
        )?)
    }

    fn curve(&self, id: usize) -> Result<EdgeCurve, ReadError> {
        let entity = self.entity(id)?;
        if entity.name.is_empty() {
            // A complex record splits one curve over several partial records.
            // A B-spline is the one such curve this build can evaluate; any
            // other names every part so the refusal is never blank.
            if entity
                .parts
                .iter()
                .any(|(part, _)| part == "B_SPLINE_CURVE_WITH_KNOTS")
            {
                return Ok(EdgeCurve::BSpline(self.bspline_complex(&entity)?));
            }
            return Err(ReadError::Unsupported(format!(
                "curve ({}) is not one the reader knows",
                entity_part_names(&entity)
            )));
        }
        match entity.name.as_str() {
            "SURFACE_CURVE" | "SEAM_CURVE" | "TRIMMED_CURVE" => {
                self.curve(as_ref(arg(&entity, 1)?)?)
            }
            "LINE" => Ok(EdgeCurve::Line(Line::new(
                self.point(as_ref(arg(&entity, 1)?)?)?,
                self.vector(as_ref(arg(&entity, 2)?)?)?,
            )?)),
            "CIRCLE" => Ok(EdgeCurve::Circle(Circle::new(
                self.frame(as_ref(arg(&entity, 1)?)?)?,
                self.length(arg(&entity, 2)?)?,
            )?)),
            "ELLIPSE" => Ok(EdgeCurve::Ellipse(Ellipse::new(
                self.frame(as_ref(arg(&entity, 1)?)?)?,
                self.length(arg(&entity, 2)?)?,
                self.length(arg(&entity, 3)?)?,
            )?)),
            "HYPERBOLA" => Ok(EdgeCurve::Hyperbola(Hyperbola::new(
                self.frame(as_ref(arg(&entity, 1)?)?)?,
                self.length(arg(&entity, 2)?)?,
                self.length(arg(&entity, 3)?)?,
            )?)),
            "PARABOLA" => Ok(EdgeCurve::Parabola(Parabola::new(
                self.frame(as_ref(arg(&entity, 1)?)?)?,
                self.length(arg(&entity, 2)?)?,
            )?)),
            "B_SPLINE_CURVE_WITH_KNOTS" => Ok(EdgeCurve::BSpline(self.bspline(&entity)?)),
            other => Err(ReadError::Unsupported(format!(
                "curve {other} is not one the reader knows"
            ))),
        }
    }

    fn vertex(&mut self, id: usize) -> Result<VertexId, ReadError> {
        if let Some(vertex) = self.vertex_of.get(&id) {
            return Ok(*vertex);
        }
        let entity = self.entity(id)?;
        self.expect_name(&entity, "VERTEX_POINT")?;
        let point = self.point(as_ref(arg(&entity, 1)?)?)?;
        let vertex = self.shape.add_vertex(point);
        self.vertex_of.insert(id, vertex);
        Ok(vertex)
    }

    /// The edge for one `EDGE_CURVE`, plus the direction of the edge as the
    /// STEP file walks it: `true` when `.T.` on an `ORIENTED_EDGE` means our
    /// stored (increasing-parameter) direction.
    fn edge(&mut self, id: usize) -> Result<(EdgeId, bool), ReadError> {
        if let Some(edge) = self.edge_of.get(&id) {
            return Ok(*edge);
        }
        let entity = self.entity(id)?;
        self.expect_name(&entity, "EDGE_CURVE")?;
        let first_vertex = self.vertex(as_ref(arg(&entity, 1)?)?)?;
        let second_vertex = self.vertex(as_ref(arg(&entity, 2)?)?)?;
        let same_sense = as_bool(arg(&entity, 4)?)?;
        let curve = self.curve(as_ref(arg(&entity, 3)?)?)?;
        let p1 = self.shape.point_of(first_vertex);
        let p2 = self.shape.point_of(second_vertex);

        let mut flag_forward = same_sense;
        let (start, end, first, last);
        if first_vertex == second_vertex {
            let (from, to) = match &curve {
                EdgeCurve::Line(_) => {
                    return Err(ReadError::Parse(
                        "a straight edge starts and ends at the same vertex".to_string(),
                    ));
                }
                EdgeCurve::Circle(circle) => {
                    let from = angle_on_circle(circle, p1);
                    (from, from + TAU)
                }
                EdgeCurve::Ellipse(ellipse) => {
                    let from = angle_on_ellipse(ellipse, p1);
                    (from, from + TAU)
                }
                EdgeCurve::Hyperbola(_) | EdgeCurve::Parabola(_) => {
                    return Err(ReadError::Parse(
                        "a hyperbola or parabola edge starts and ends at the same vertex"
                            .to_string(),
                    ));
                }
                EdgeCurve::BSpline(spline) => spline.domain(),
            };
            first = from;
            last = to;
            start = first_vertex;
            end = second_vertex;
        } else {
            match &curve {
                EdgeCurve::Line(_) => {
                    let length = p1.distance(p2);
                    if !length.is_finite() || length <= 0.0 {
                        return Err(ReadError::Parse(
                            "a straight edge has no length".to_string(),
                        ));
                    }
                    start = first_vertex;
                    end = second_vertex;
                    first = 0.0;
                    last = length;
                    // The line is rebuilt from our two vertices, so it runs
                    // with the edge whatever its `same_sense` says.
                    flag_forward = true;
                }
                EdgeCurve::Circle(circle) => {
                    let a1 = angle_on_circle(circle, p1);
                    let a2 = angle_on_circle(circle, p2);
                    let (from, to, s, e) = if same_sense {
                        (a1, a2, first_vertex, second_vertex)
                    } else {
                        (a2, a1, second_vertex, first_vertex)
                    };
                    let span = forward_span(from, to)?;
                    start = s;
                    end = e;
                    first = from;
                    last = from + span;
                }
                EdgeCurve::Ellipse(ellipse) => {
                    let a1 = angle_on_ellipse(ellipse, p1);
                    let a2 = angle_on_ellipse(ellipse, p2);
                    let (from, to, s, e) = if same_sense {
                        (a1, a2, first_vertex, second_vertex)
                    } else {
                        (a2, a1, second_vertex, first_vertex)
                    };
                    let span = forward_span(from, to)?;
                    start = s;
                    end = e;
                    first = from;
                    last = from + span;
                }
                EdgeCurve::Hyperbola(hyperbola) => {
                    let u1 = hyperbola_parameter(hyperbola, p1)?;
                    let u2 = hyperbola_parameter(hyperbola, p2)?;
                    let (low, high) = if u1 <= u2 { (u1, u2) } else { (u2, u1) };
                    let reach = 1e-7 * (1.0 + p1.norm().max(p2.norm()));
                    if high - low <= reach {
                        return Err(ReadError::Parse(
                            "a hyperbolic edge has an empty parameter range".to_string(),
                        ));
                    }
                    // The edge's stored parameter always increases, from
                    // `start` at `first` to `end` at `last`; the file's sense
                    // is carried in the returned flag.
                    if u1 <= u2 {
                        start = first_vertex;
                        end = second_vertex;
                    } else {
                        start = second_vertex;
                        end = first_vertex;
                    }
                    first = low;
                    last = high;
                }
                EdgeCurve::Parabola(parabola) => {
                    let u1 = parabola_parameter(parabola, p1)?;
                    let u2 = parabola_parameter(parabola, p2)?;
                    let (low, high) = if u1 <= u2 { (u1, u2) } else { (u2, u1) };
                    let reach = 1e-7 * (1.0 + p1.norm().max(p2.norm()));
                    if high - low <= reach {
                        return Err(ReadError::Parse(
                            "a parabolic edge has an empty parameter range".to_string(),
                        ));
                    }
                    if u1 <= u2 {
                        start = first_vertex;
                        end = second_vertex;
                    } else {
                        start = second_vertex;
                        end = first_vertex;
                    }
                    first = low;
                    last = high;
                }
                EdgeCurve::BSpline(spline) => {
                    let (domain_first, domain_last) = spline.domain();
                    let start_point = spline.point(domain_first)?;
                    let end_point = spline.point(domain_last)?;
                    let scale = bspline_vertex_tolerance(p1, p2);
                    let closed = start_point.distance(end_point) <= scale;
                    // A closed curve is periodic when its end knots carry
                    // fewer than `degree + 1` copies; a clamped closed curve
                    // (both end knots fully repeated) already spans its whole
                    // domain without wrap-around.
                    let degree = spline.degree();
                    let knots = spline.expanded_knots();
                    let first_knot = knots.first().copied().unwrap_or(domain_first);
                    let last_knot = knots.last().copied().unwrap_or(domain_last);
                    let first_mult = knots.iter().take_while(|&&k| k == first_knot).count();
                    let last_mult = knots.iter().rev().take_while(|&&k| k == last_knot).count();
                    let periodic = first_mult <= degree || last_mult <= degree;
                    let period = domain_last - domain_first;
                    let near = |point: Vec3, target: Vec3| point.distance(target) <= scale;
                    let (p1_start, p1_end) = (near(p1, start_point), near(p1, end_point));
                    let (p2_start, p2_end) = (near(p2, start_point), near(p2, end_point));
                    let (p1_seam, p2_seam) = (p1_start && p1_end, p2_start && p2_end);
                    let project =
                        |point: Vec3, at_first: bool, at_last: bool| -> Result<f64, ReadError> {
                            if at_first && !at_last {
                                return Ok(domain_first);
                            }
                            if at_last && !at_first {
                                return Ok(domain_last);
                            }
                            let projected = project_point(spline, point)?;
                            if projected.distance > scale {
                                return Err(ReadError::Parse(format!(
                                    "a B-spline edge's vertex is not on the curve: the gap is \
                                 {:.3e} mm, more than the {scale:.3e} mm allowed",
                                    projected.distance
                                )));
                            }
                            Ok(projected.parameter)
                        };
                    // The edge's own direction (first vertex to second vertex)
                    // follows the curve's increasing parameter when `same_sense`
                    // is set and the decreasing one otherwise. On a closed curve
                    // a vertex at the seam matches both ends, so choose the copy
                    // that puts the edge in that direction without crossing the
                    // seam.
                    let increasing = same_sense;
                    let (t1, mut t2) = if closed && (p1_seam || p2_seam) {
                        let seam_first = if increasing {
                            domain_first
                        } else {
                            domain_last
                        };
                        let seam_last = if increasing {
                            domain_last
                        } else {
                            domain_first
                        };
                        let one = if p1_seam {
                            seam_first
                        } else {
                            project(p1, p1_start, p1_end)?
                        };
                        let two = if p2_seam {
                            seam_last
                        } else {
                            project(p2, p2_start, p2_end)?
                        };
                        (one, two)
                    } else {
                        (
                            project(p1, p1_start, p1_end)?,
                            project(p2, p2_start, p2_end)?,
                        )
                    };
                    if closed && periodic && !p1_seam && !p2_seam {
                        if increasing && t2 < t1 {
                            t2 += period;
                        } else if !increasing && t2 > t1 {
                            t2 -= period;
                        }
                    }
                    if t2 > domain_last {
                        if t2 <= domain_last + 1e-9 * period {
                            t2 = domain_last;
                        } else {
                            return Err(ReadError::Unsupported(
                                "a B-spline edge crosses the seam of its closed curve".to_string(),
                            ));
                        }
                    }
                    if t2 < domain_first {
                        if t2 >= domain_first - 1e-9 * period {
                            t2 = domain_first;
                        } else {
                            return Err(ReadError::Unsupported(
                                "a B-spline edge crosses the seam of its closed curve".to_string(),
                            ));
                        }
                    }
                    let (from, to, s, e) = if t1 <= t2 {
                        (t1, t2, first_vertex, second_vertex)
                    } else {
                        (t2, t1, second_vertex, first_vertex)
                    };
                    if !(to.is_finite() && from.is_finite() && to > from) {
                        return Err(ReadError::Parse(
                            "a B-spline edge has an empty parameter range".to_string(),
                        ));
                    }
                    start = s;
                    end = e;
                    first = from;
                    last = to;
                    flag_forward = t1 <= t2;
                }
            }
        }

        // The curve of a line has to run from our stored start to our stored
        // end, because the kernel's `Line` is parameterised by distance.
        let curve = match curve {
            EdgeCurve::Line(_) => {
                let direction = self.shape.point_of(end) - self.shape.point_of(start);
                EdgeCurve::Line(Line::new(self.shape.point_of(start), direction)?)
            }
            other => other,
        };
        let edge = self.shape.add_edge(curve, first, last, start, end);
        self.edge_of.insert(id, (edge, flag_forward));
        Ok((edge, flag_forward))
    }

    /// The record behind one `FACE_BOUND`/`FACE_OUTER_BOUND`: its loop and its
    /// orientation flag.
    fn bound(&self, id: usize) -> Result<(usize, bool), ReadError> {
        let entity = self.entity(id)?;
        if entity.name != "FACE_BOUND" && entity.name != "FACE_OUTER_BOUND" {
            return Err(ReadError::Unsupported(format!(
                "{} is not a face bound",
                entity.name
            )));
        }
        Ok((as_ref(arg(&entity, 1)?)?, as_bool(arg(&entity, 2)?)?))
    }

    /// The wire behind one loop record, in file order.
    fn loop_edges(&mut self, id: usize) -> Result<(WireKind, Vec<OrientedEdge>), ReadError> {
        let entity = self.entity(id)?;
        match entity.name.as_str() {
            "VERTEX_LOOP" => {
                let vertex = self.vertex(as_ref(arg(&entity, 1)?)?)?;
                Ok((WireKind::Vertex(vertex), Vec::new()))
            }
            "EDGE_LOOP" => {
                let uses = as_list(arg(&entity, 1)?)?;
                let mut edges = Vec::with_capacity(uses.len());
                for use_value in uses {
                    let use_id = as_ref(use_value)?;
                    let oriented = self.entity(use_id)?;
                    self.expect_name(&oriented, "ORIENTED_EDGE")?;
                    let edge_id = as_ref(arg(&oriented, 3)?)?;
                    let forward_flag = as_bool(arg(&oriented, 4)?)?;
                    let (edge, flag_forward) = self.edge(edge_id)?;
                    edges.push(OrientedEdge {
                        edge,
                        forward: if forward_flag {
                            flag_forward
                        } else {
                            !flag_forward
                        },
                    });
                }
                Ok((WireKind::Edges(edges.clone()), edges))
            }
            other => Err(ReadError::Unsupported(format!(
                "loop {other} is not one the reader knows"
            ))),
        }
    }

    /// A face, keyed by record id. `reverse` is the sense the containing
    /// `ORIENTED_CLOSED_SHELL` gives it: a reversed void shell turns every one
    /// of its faces round, which is the same as flipping each face's
    /// `same_sense` before its region is read.
    fn face(&mut self, id: usize, reverse: bool) -> Result<FaceId, ReadError> {
        if let Some(face) = self.face_of.get(&(id, reverse)) {
            return Ok(*face);
        }
        let entity = self.entity(id)?;
        self.expect_name(&entity, "ADVANCED_FACE")?;
        let (mut surface, flipped_surface) = self.surface(as_ref(arg(&entity, 2)?)?)?;
        let mut same_sense = as_bool(arg(&entity, 3)?)? ^ reverse;
        if flipped_surface {
            same_sense = !same_sense;
        }
        let bounds = as_list(arg(&entity, 1)?)?;

        let mut parsed = Vec::with_capacity(bounds.len());
        for bound_value in bounds {
            let (loop_id, orientation) = self.bound(as_ref(bound_value)?)?;
            let (loop_kind, mut edges) = self.loop_edges(loop_id)?;
            // `FACE_BOUND` orientation says whether the loop is walked with the
            // face normal or against it. The kernel's invariant is that a wire
            // runs counter-clockwise about the outward normal, so a bound that
            // marks the loop `.F.` is reversed before it is stored. The two
            // faces of an edge must walk it in opposite directions; this flag
            // is part of the topology, not a decoration of the region. A
            // reversed shell turns the outward normal, and so the boundary,
            // round as well. On the bottom of a foot, OCCT writes a bound `.F.`
            // beside a face `.F.`: only the bound turns the shared circle
            // round, and reading it as a function of `same_sense` put both uses
            // the same way.
            let reverse_wire = !orientation ^ self.flipped.contains(&id) ^ reverse;
            if reverse_wire {
                edges.reverse();
                for oriented in &mut edges {
                    oriented.forward = !oriented.forward;
                }
            }
            let kind = match loop_kind {
                WireKind::Vertex(vertex) => WireKind::Vertex(vertex),
                WireKind::Edges(_) => WireKind::Edges(edges.clone()),
            };
            let area = match &kind {
                WireKind::Vertex(_) => 0.0,
                WireKind::Edges(_) => {
                    match chart_loop(self.shape.shape(), &surface, same_sense, &edges) {
                        Ok(loop_points) if loop_points.len() >= 3 => {
                            signed_area(&loop_points).abs()
                        }
                        _ => 0.0,
                    }
                }
            };
            parsed.push((kind, edges, area));
        }
        if parsed.is_empty() {
            return Err(ReadError::Parse(format!("face #{id} has no boundary")));
        }
        let mut outer = 0;
        let mut largest = -1.0_f64;
        for (index, bound) in parsed.iter().enumerate() {
            if bound.2 > largest {
                largest = bound.2;
                outer = index;
            }
        }
        // A latitude circle of a sphere, cone or torus has no chart area, so
        // the largest-area rule above cannot choose it as the outer wire even
        // when it bounds the face and the other loops are holes. Prefer the
        // latitude loop itself: on a cone the wider circle, on a sphere the
        // lower one (as the boolean's sphere strips choose it), and on a torus
        // the one farther from the axis.
        if parsed.len() > 1
            && matches!(
                surface,
                FaceSurface::Cone(_) | FaceSurface::Sphere(_) | FaceSurface::Torus(_)
            )
        {
            let orientation = if same_sense { 1.0 } else { -1.0 };
            let mut latitude: Option<(usize, f64, f64)> = None;
            let mut has_outer_loop = false;
            for (index, (kind, edges, _)) in parsed.iter().enumerate() {
                if !matches!(kind, WireKind::Edges(_)) {
                    continue;
                }
                let Ok(points) = chart_loop(self.shape.shape(), &surface, same_sense, edges) else {
                    continue;
                };
                let Some(v) = latitude_level(&points) else {
                    if signed_area(&points) * orientation > 0.0 || kern_topo::loop_winds(&points) {
                        has_outer_loop = true;
                    }
                    continue;
                };
                let radius = match &surface {
                    FaceSurface::Torus(torus) => {
                        let (major, minor) = torus.radii();
                        major + minor * v.cos()
                    }
                    FaceSurface::Cone(_) => v,
                    _ => v,
                };
                let better = match (latitude, &surface) {
                    (None, _) => true,
                    (Some((_, best_v, _)), FaceSurface::Sphere(_)) => v < best_v,
                    (Some((_, _, best_r)), _) => radius > best_r,
                };
                if better {
                    latitude = Some((index, v, radius));
                }
            }
            if !has_outer_loop {
                if let Some((index, _, _)) = latitude {
                    outer = index;
                }
            }
        }

        // A plane bounded by whole concentric circles is a disk or an annulus,
        // whose exact region is measured about the plane's origin. Writers put
        // that origin anywhere on the plane, so move it to the circles' centre
        // (the same plane, the same axes).
        if let FaceSurface::Plane(plane) = &surface {
            if let Some(center) = common_circle_center(self.shape.shape(), &parsed) {
                let frame = plane.frame();
                let offset = center - frame.origin();
                if offset.dot(frame.z()).abs() <= 1e-9 * (1.0 + offset.norm()) {
                    let moved = Frame::with_x(center, frame.z(), frame.x())?;
                    surface = FaceSurface::Plane(Plane::new(moved));
                }
            }
        }

        let mut wires = Vec::with_capacity(parsed.len());
        for (index, (kind, edges, _)) in parsed.into_iter().enumerate() {
            let is_outer = index == outer;
            let kind = match kind {
                WireKind::Vertex(vertex) => WireKind::Vertex(vertex),
                // The file's loop order is the real spatial walk; the region
                // builder normalises outer and hole orientation itself.
                WireKind::Edges(_) => WireKind::Edges(edges),
            };
            wires.push(Wire {
                outer: is_outer,
                kind,
            });
        }

        let face = self
            .shape
            .add_face(surface, FaceDomain::Whole, same_sense, wires);
        let domain = self.face_domain(face)?;
        if let FaceSurface::Torus(torus) = &self.shape.shape().face(face).surface {
            let (major, minor) = torus.radii();
            // A tube that reaches the axis folds the chart onto a second
            // sheet, where `project_point`'s nearest point is a different
            // point of the surface. The region there cannot be trusted; only
            // a trimmed face wholly on the near sheet is read.
            if minor >= major && !folded_torus_face(&domain, major, minor) {
                return Err(ReadError::Unsupported(format!(
                    "face #{id} uses the folded far sheet of a torus whose tube reaches its axis"
                )));
            }
        }
        self.shape.set_face_domain(face, domain);
        self.face_of.insert((id, reverse), face);
        Ok(face)
    }

    /// The region of a face, from its wires and the surface kind.
    fn face_domain(&self, face: FaceId) -> Result<FaceDomain, ReadError> {
        let face_data = self.shape.shape().face(face);
        let surface = &face_data.surface;
        let edge_loops: Vec<&[OrientedEdge]> = face_data
            .wires
            .iter()
            .filter_map(|wire| match &wire.kind {
                WireKind::Edges(edges) => Some(edges.as_slice()),
                WireKind::Vertex(_) => None,
            })
            .collect();

        // A whole sphere has only a vertex loop (its pole); a whole torus has
        // a seam loop that walks the chart's border or, folded on itself,
        // encloses nothing. Both are the complete surface. A vertex loop next
        // to edge loops only marks a pole of a trimmed sphere.
        if matches!(surface, FaceSurface::Sphere(_) | FaceSurface::Torus(_)) {
            if edge_loops.is_empty() {
                return Ok(FaceDomain::Whole);
            }
            let mut area = 0.0;
            let mut single: Option<Vec<(f64, f64)>> = None;
            for edges in &edge_loops {
                if let Ok(points) =
                    chart_loop(self.shape.shape(), surface, face_data.same_sense, edges)
                {
                    area += signed_area(&points).abs();
                    single = Some(points);
                }
            }
            let whole = match surface {
                FaceSurface::Sphere(_) => TAU * PI,
                FaceSurface::Torus(_) => TAU * TAU,
                _ => 0.0,
            };
            let tolerance = 1e-6 * whole.max(1.0);
            if edge_loops.len() == 1 && (area <= tolerance || (area - whole).abs() <= tolerance) {
                // A loop with no chart area can still bound a pole cap: its
                // chart is a latitude line, which encloses nothing. Such a loop
                // winds a whole turn in `u`, while a whole-surface seam loop
                // runs out and back along one meridian and does not.
                if !single.as_deref().is_some_and(kern_topo::loop_winds) {
                    return Ok(FaceDomain::Whole);
                }
            }
        }

        // A writer may bound a torus band by two whole latitude circles and
        // nothing else: the fillet round a circular rim and a belt groove cut
        // by a coaxial surface are both this. Each circle winds a whole turn in
        // `u` at one fixed `v`, so the region between them is part of a chart
        // rectangle, not a trim. Read as a trim, the two zero-area chart lines
        // enclose nothing and the face loses its material.
        //
        // Two circles bound two bands, the one through `v = 0` and the one
        // through `v = pi`. Which is the face follows from the side each wire
        // keeps its face on: a face lies left of its wires about its normal,
        // so a latitude running with increasing `u` has its face at larger `v`
        // when the face has the surface's sense and at smaller `v` when not.
        if matches!(surface, FaceSurface::Torus(_)) && edge_loops.len() == 2 {
            // Each loop's latitude and the side of it the face lies on.
            let mut latitudes: Vec<(f64, f64)> = Vec::with_capacity(2);
            let mut band = true;
            for edges in &edge_loops {
                let Ok(points) =
                    chart_loop(self.shape.shape(), surface, face_data.same_sense, edges)
                else {
                    band = false;
                    break;
                };
                let (lo_u, hi_u) = chart_range(&points, |point| point.0);
                let (lo_v, hi_v) = chart_range(&points, |point| point.1);
                let spread = hi_v - lo_v;
                let turns = hi_u - lo_u;
                let tolerance = 1e-7 * (1.0 + hi_v.abs().max(lo_v.abs()));
                // The wire's samples stop one step short of a full turn (the
                // closing sample is the next edge's first), so a whole
                // latitude covers `2 pi` less at most a sample step
                // (`2 pi / 128`), while a partial arc covers much less.
                let whole = TAU * (1.0 - 2.0 / CHART_SAMPLES_PER_TURN)..=TAU * 1.001;
                if points.len() < 3 || spread > tolerance || !whole.contains(&turns) {
                    band = false;
                    break;
                }
                let forward = points[points.len() - 1].0 > points[0].0;
                let side = if forward == face_data.same_sense {
                    1.0
                } else {
                    -1.0
                };
                latitudes.push((0.5 * (lo_v + hi_v), side));
            }
            if band {
                let below: Vec<f64> = latitudes
                    .iter()
                    .filter(|(_, side)| *side > 0.0)
                    .map(|(v, _)| *v)
                    .collect();
                let above: Vec<f64> = latitudes
                    .iter()
                    .filter(|(_, side)| *side < 0.0)
                    .map(|(v, _)| *v)
                    .collect();
                if let ([v0], [v1]) = (below.as_slice(), above.as_slice()) {
                    let mut v1 = *v1;
                    while v1 <= *v0 {
                        v1 += TAU;
                    }
                    if v1 - *v0 > 1e-9 {
                        return Ok(FaceDomain::Rectangle {
                            u0: 0.0,
                            u1: TAU,
                            v0: *v0,
                            v1,
                        });
                    }
                }
            }
        }

        // A writer may bound a cone band, cylinder band or sphere band by two
        // whole latitude circles and nothing else: the chamfer round a circular
        // hole, a countersink, a dome with a hole bored into its top and the
        // unseamed inner wall of a shelled cylinder are all this.
        // As with the torus band above, each circle winds a whole turn in `u`
        // at one fixed `v`, so the region between them is a chart rectangle.
        // The chart's `v` runs along the cone's generator or the cylinder's
        // axis and is a latitude on a sphere; none is periodic, so two circles
        // bound exactly one band and it needs no turn adjustment.
        //
        // On a sphere the two circles also bound the pair of caps away from the
        // band, but the band is the only one of the three regions a single
        // rectangle covers: a face with these two bounds is the band, so the
        // two latitudes in either order give it. The sides each wire keeps its
        // face on are not needed and, for a writer that marks both bounds
        // `FACE_BOUND`, cannot be recovered from the wire directions anyway.
        // A cone or cylinder band is ordered the same way: two circles at
        // different heights bound one rectangle, and both wires of a closed
        // band often run the same way round, so the wire side cannot order it.
        if matches!(
            surface,
            FaceSurface::Cone(_) | FaceSurface::Cylinder(_) | FaceSurface::Sphere(_)
        ) && edge_loops.len() == 2
        {
            let mut latitudes: Vec<f64> = Vec::with_capacity(2);
            let mut band = true;
            for edges in &edge_loops {
                let Ok(points) =
                    chart_loop(self.shape.shape(), surface, face_data.same_sense, edges)
                else {
                    band = false;
                    break;
                };
                let (lo_v, hi_v) = chart_range(&points, |point| point.1);
                let spread = hi_v - lo_v;
                let tolerance = 1e-7 * (1.0 + hi_v.abs().max(lo_v.abs()));
                if spread > tolerance || !winds_whole_turn(&points) {
                    band = false;
                    break;
                }
                latitudes.push(0.5 * (lo_v + hi_v));
            }
            if band {
                let v0 = latitudes.iter().copied().fold(f64::INFINITY, f64::min);
                let v1 = latitudes.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                if v1 - v0 > 1e-9 {
                    return Ok(FaceDomain::Rectangle {
                        u0: 0.0,
                        u1: TAU,
                        v0,
                        v1,
                    });
                }
            }
        }

        // A cone band bored by holes keeps its two latitude circles and adds
        // one trim loop per hole; a sphere cap or band with holes is the same
        // kind of region, and a sphere face may also be a winding loop cut
        // down by one latitude circle. Build the chart rectangle (or strip)
        // and place the holes inside its window.
        if let FaceSurface::Cone(cone) = surface {
            // A cone face that runs all the way to its apex has only one
            // winding latitude circle as a bound (the apex itself is singular
            // and carries no edge loop). Its chart is the rectangle from that
            // latitude to the apex parameter, where the radius vanishes.
            if edge_loops.len() == 1 {
                if let Ok(points) = chart_loop(
                    self.shape.shape(),
                    surface,
                    face_data.same_sense,
                    edge_loops[0],
                ) {
                    if let Some(v_latitude) = latitude_level(&points) {
                        let (radius, half_angle) = cone.shape();
                        let sin_half = half_angle.sin();
                        if sin_half != 0.0 {
                            let apex = -radius / sin_half;
                            if apex.is_finite() {
                                let v0 = v_latitude.min(apex);
                                let v1 = v_latitude.max(apex);
                                let tolerance = 1e-9 * (1.0 + v0.abs().max(v1.abs()));
                                if v1 - v0 > tolerance {
                                    return Ok(FaceDomain::Rectangle {
                                        u0: 0.0,
                                        u1: TAU,
                                        v0,
                                        v1,
                                    });
                                }
                            }
                        }
                    }
                }
            }
            if let Some(domain) = cone_band_with_holes_domain(
                self.shape.shape(),
                surface,
                face_data.same_sense,
                &edge_loops,
            )? {
                return Ok(domain);
            }
        }
        if matches!(surface, FaceSurface::Sphere(_)) {
            if let Some(domain) = sphere_latitude_domain(
                self.shape.shape(),
                surface,
                face_data.same_sense,
                &edge_loops,
            )? {
                return Ok(domain);
            }
        }

        // A cone or cylinder band with a patch removed keeps both latitude
        // circles as separate bounds beside the patch loop: on the periodic
        // chart the latitude circles are zero-area lines spanning a whole turn,
        // so read as ordinary loops they would leave only the removed patch as
        // the face. Stitch the two latitudes into the band rectangle and keep
        // the patch loops as holes inside it.
        if matches!(surface, FaceSurface::Cone(_) | FaceSurface::Cylinder(_))
            && edge_loops.len() >= 3
        {
            if let Some(domain) = latitude_band_with_holes(
                self.shape.shape(),
                surface,
                face_data.same_sense,
                &edge_loops,
            )? {
                return Ok(domain);
            }
        }

        // A cone or cylinder band may be written as two whole-turn wires: one
        // wire a latitude circle (a line at constant `v` in the chart), the
        // other the remaining graph `v(u)` winding once around the axis. The
        // region is the strip between the two graphs over one turn, so stitch
        // them into one closed chart polygon with the two seam sides at the
        // cut. Read as two winding loops, the polygon would be the wrong
        // region and the mass rule would refuse the winding wires.
        if matches!(surface, FaceSurface::Cone(_) | FaceSurface::Cylinder(_))
            && edge_loops.len() == 2
        {
            if let Some(domain) = winding_band_domain(
                self.shape.shape(),
                surface,
                face_data.same_sense,
                &edge_loops,
            )? {
                return Ok(domain);
            }
        }

        // A writer may cut a sphere's chart open with a seam: the same meridian
        // edge walked once each way. Those copies cancel in space but not in the
        // chart, and the chart walk they make is the *kept* region (the whole
        // sphere less a cap), which a boundary integral cannot measure: a closed
        // surface's loop always bounds the small side. Drop the seam copies, and
        // read the loop that is left: if it runs against the face's normal it
        // bounds the removed piece, and the face is the whole surface less it.
        if matches!(surface, FaceSurface::Sphere(_)) {
            let mut region = None;
            let mut windings = 0;
            let mut removed: Vec<Vec<(f64, f64)>> = Vec::new();
            let mut kept = 0usize;
            for edges in &edge_loops {
                let stripped = kern_topo::without_seam_pairs(edges);
                let source: &[OrientedEdge] = if !stripped.is_empty()
                    && stripped.len() != edges.len()
                    && kern_topo::wire_closes(self.shape.shape(), &stripped)
                {
                    &stripped
                } else {
                    edges
                };
                let Ok(points) =
                    chart_loop(self.shape.shape(), surface, face_data.same_sense, source)
                else {
                    continue;
                };
                if let Some(closed) = kern_topo::winding_region(&points, face_data.same_sense) {
                    windings += 1;
                    region = Some(closed);
                    continue;
                }
                let side = if face_data.same_sense { 1.0 } else { -1.0 };
                if side * signed_area(&points) < 0.0 {
                    removed.push(points);
                } else {
                    kept += 1;
                }
            }
            if windings > 1 {
                return Err(ReadError::Unsupported(format!(
                    "face #{face} has more than one boundary loop that winds about a pole"
                )));
            }
            if let Some(region) = region {
                return Ok(FaceDomain::Trimmed {
                    loops: vec![region],
                });
            }
            if !removed.is_empty() && kept == 0 {
                return Ok(FaceDomain::Complement { loops: removed });
            }
        }

        // A planar disk or annulus keeps its exact quadrature instead of a
        // chord polygon: both cylinders and cones use them as caps.
        if let FaceSurface::Plane(_) = surface {
            if let Some(domain) = plane_circle_domain(self.shape.shape(), face) {
                return Ok(domain);
            }
        }

        // A B-spline face whose one wire walks an axis-aligned rectangle in
        // its chart (a full patch, or one band between knot lines) is an exact
        // chart rectangle. Curved trims fall through to the traced loops.
        if matches!(surface, FaceSurface::BSpline(_))
            && edge_loops.len() == 1
            && face_data.wires.len() == 1
        {
            if let Some(domain) = bspline_rectangle_domain(
                self.shape.shape(),
                surface,
                face_data.same_sense,
                edge_loops[0],
            )? {
                return Ok(domain);
            }
        }

        chart_loops(self.shape.shape(), face)
    }

    /// Mark the faces of a shell whose loops run the wrong way round.
    ///
    /// Each edge between two faces must be walked once each way. Some writers
    /// emit a reversed face (often a concave toroidal blend) with its loops
    /// walked about the surface's normal instead of the face's: then every
    /// edge it shares runs the same way as in the neighbour. Reversing that
    /// face's loops puts every shared edge back in step, but the file itself
    /// does not say which of the two faces is the odd one out. Build the graph
    /// whose nodes are the faces and whose edges are the shared edges that
    /// disagree, two-colour it, and reverse the smaller side of each component:
    /// that is the fewest faces consistent with the file, and it leaves a file
    /// that is already consistent untouched.
    fn find_flipped_faces(&mut self, faces: &[usize], reverse: bool) -> Result<(), ReadError> {
        let mut walks: Vec<(usize, Vec<OrientedEdge>)> = Vec::with_capacity(faces.len());
        for &face in faces {
            if self.face_of.contains_key(&(face, false)) || self.face_of.contains_key(&(face, true))
            {
                continue;
            }
            let entity = self.entity(face)?;
            self.expect_name(&entity, "ADVANCED_FACE")?;
            let mut walked = Vec::new();
            for bound_value in as_list(arg(&entity, 1)?)? {
                let (loop_id, orientation) = self.bound(as_ref(bound_value)?)?;
                let (_, edges) = self.loop_edges(loop_id)?;
                // Apply the same bound parity the face reader uses, so this
                // pass sees the wire directions that will be stored.
                let flip = !orientation ^ reverse;
                walked.extend(edges.into_iter().map(|oriented| OrientedEdge {
                    edge: oriented.edge,
                    forward: oriented.forward ^ flip,
                }));
            }
            walks.push((face, walked));
        }

        // Every use of an edge, with the face that makes it. A face that walks
        // an edge both ways uses it as a seam, which says nothing about the
        // winding, and so does an edge used once or three times; only a plain
        // two-face edge constrains the flips.
        let mut uses: HashMap<EdgeId, Vec<(usize, bool)>> = HashMap::new();
        for (index, (_, walked)) in walks.iter().enumerate() {
            for oriented in walked {
                uses.entry(oriented.edge)
                    .or_default()
                    .push((index, oriented.forward));
            }
        }
        let mut graph: Vec<Vec<(usize, bool)>> = vec![Vec::new(); walks.len()];
        for list in uses.values() {
            let &[(one, one_forward), (two, two_forward)] = list.as_slice() else {
                continue;
            };
            if one == two {
                continue;
            }
            // The two faces must end up walking the edge opposite ways, so one
            // of them turns round exactly when they currently agree.
            let parity = one_forward == two_forward;
            graph[one].push((two, parity));
            graph[two].push((one, parity));
        }

        let mut side: Vec<Option<bool>> = vec![None; walks.len()];
        let mut flipped = vec![false; walks.len()];
        for root in 0..walks.len() {
            if side[root].is_some() {
                continue;
            }
            side[root] = Some(false);
            let mut component = vec![root];
            let mut queue = VecDeque::from([root]);
            let mut consistent = true;
            while let Some(face) = queue.pop_front() {
                let here = side[face].unwrap_or(false);
                for &(neighbour, parity) in &graph[face] {
                    let wanted = here ^ parity;
                    match side[neighbour] {
                        None => {
                            side[neighbour] = Some(wanted);
                            component.push(neighbour);
                            queue.push_back(neighbour);
                        }
                        Some(seen) if seen != wanted => consistent = false,
                        Some(_) => {}
                    }
                }
            }
            if !consistent {
                // A file whose edges cannot all be satisfied is left as written
                // and the validator says which edge fails.
                continue;
            }
            let ones = component
                .iter()
                .filter(|&&face| side[face] == Some(true))
                .count();
            let invert = ones > component.len() - ones;
            for &face in &component {
                flipped[face] = (side[face] == Some(true)) ^ invert;
            }
        }
        for (index, (face, _)) in walks.iter().enumerate() {
            if flipped[index] {
                self.flipped.insert(*face);
            }
        }
        Ok(())
    }

    /// The faces of a shell. An `ORIENTED_CLOSED_SHELL` carries the outer
    /// shell of a solid with voids together with a flag that says whether the
    /// faces are used as written or turned round; both encodings are read.
    fn shell(&mut self, id: usize) -> Result<Vec<FaceId>, ReadError> {
        self.shell_faces(id, false)
    }

    fn shell_faces(&mut self, id: usize, reverse: bool) -> Result<Vec<FaceId>, ReadError> {
        let entity = self.entity(id)?;
        if entity.name == "ORIENTED_CLOSED_SHELL" {
            let shell = as_ref(arg(&entity, 2)?)?;
            let orientation = as_bool(arg(&entity, 3)?)?;
            // A shell's flag and the inherited one compose: two reversals
            // leave the faces as written.
            return self.shell_faces(shell, reverse == orientation);
        }
        if entity.name != "CLOSED_SHELL" && entity.name != "OPEN_SHELL" {
            return Err(ReadError::Unsupported(format!(
                "{} is not a shell",
                entity.name
            )));
        }
        let faces = as_list(arg(&entity, 1)?)?;
        let mut face_ids = Vec::with_capacity(faces.len());
        for face in faces {
            face_ids.push(as_ref(face)?);
        }
        self.find_flipped_faces(&face_ids, reverse)?;
        let mut result = Vec::with_capacity(faces.len());
        for face in faces {
            result.push(self.face(as_ref(face)?, reverse)?);
        }
        Ok(result)
    }

    fn build(&mut self) -> Result<(), ReadError> {
        let (length_unit, angle_unit) = self.units()?;
        self.length_unit = length_unit;
        self.angle_unit = angle_unit;
        let instances = self.solid_instances()?;
        if instances.is_empty() {
            return Err(ReadError::Shape(kern_topo::ShapeError::NoSolid));
        }
        for (id, placement) in instances {
            let entity = self.entity(id)?;
            // Every placed copy of a solid gets its own vertices, edges and faces.
            self.placement = placement;
            self.vertex_of.clear();
            self.edge_of.clear();
            self.face_of.clear();
            self.flipped.clear();
            let outer = Shell {
                faces: self.shell(as_ref(arg(&entity, 1)?)?)?,
            };
            let mut voids = Vec::new();
            if entity.name == "BREP_WITH_VOIDS" {
                for void in as_list(arg(&entity, 2)?)? {
                    voids.push(Shell {
                        faces: self.shell(as_ref(void)?)?,
                    });
                }
            }
            let class = self.solid_class(&outer.faces);
            if voids.is_empty() {
                self.shape.add_solid(outer, class);
            } else {
                self.shape.add_solid_with_voids(outer, voids, class);
            }
        }
        self.placement = Placement::IDENTITY;
        Ok(())
    }

    /// The primitive class of a solid whose whole boundary is one closed
    /// surface. A ray-casting classifier has to guess the side of every face;
    /// for a bare sphere that guess can land on a face a cut passes exactly
    /// through, so a sphere known from its one face is classified in closed
    /// form instead. Anything with an edge or a second face stays general.
    fn solid_class(&self, faces: &[FaceId]) -> SolidClass {
        let [face] = faces else {
            return SolidClass::General;
        };
        let face = self.shape.shape().face(*face);
        if !matches!(face.domain, FaceDomain::Whole) {
            return SolidClass::General;
        }
        match &face.surface {
            FaceSurface::Sphere(sphere) => SolidClass::Sphere {
                center: sphere.frame().origin(),
                radius: sphere.radius(),
            },
            FaceSurface::Torus(torus) => {
                let (major, minor) = torus.radii();
                SolidClass::Torus {
                    frame: *torus.frame(),
                    major,
                    minor,
                }
            }
            _ => SolidClass::General,
        }
    }

    /// Millimetres per length unit and radians per plane-angle unit, from the
    /// `GLOBAL_UNIT_ASSIGNED_CONTEXT` records. A file without units is read in
    /// millimetres and radians, as OCCT does; a file whose contexts disagree is
    /// refused rather than guessed.
    fn units(&self) -> Result<(f64, f64), ReadError> {
        let mut lengths: Vec<f64> = Vec::new();
        let mut angles: Vec<f64> = Vec::new();
        let mut ids: Vec<usize> = self.records.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            let Some(entity) = self.records.get(&id) else {
                continue;
            };
            let Some(args) = entity.part("GLOBAL_UNIT_ASSIGNED_CONTEXT") else {
                continue;
            };
            for unit in as_list(args.first().ok_or_else(|| {
                ReadError::Parse("GLOBAL_UNIT_ASSIGNED_CONTEXT has no units".to_string())
            })?)? {
                let unit_id = as_ref(unit)?;
                let unit_entity = self.entity(unit_id)?;
                if unit_entity.is("LENGTH_UNIT") {
                    lengths.push(self.unit_value(unit_id, "METRE", 1000.0, 0)?);
                } else if unit_entity.is("PLANE_ANGLE_UNIT") {
                    angles.push(self.unit_value(unit_id, "RADIAN", 1.0, 0)?);
                }
            }
        }
        let agree = |values: &[f64], what: &str| -> Result<f64, ReadError> {
            let Some(first) = values.first().copied() else {
                return Ok(1.0);
            };
            if values
                .iter()
                .any(|value| (value - first).abs() > 1e-12 * first.abs())
            {
                return Err(ReadError::Unsupported(format!(
                    "representations in different {what} units"
                )));
            }
            Ok(first)
        };
        Ok((agree(&lengths, "length")?, agree(&angles, "angle")?))
    }

    /// The largest `UNCERTAINTY_MEASURE_WITH_UNIT` the file declares, in
    /// millimetres. A file without one declares no uncertainty (`0`).
    fn uncertainty(&self) -> Result<f64, ReadError> {
        let mut maximum = 0.0_f64;
        let mut ids: Vec<usize> = self.records.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            let Some(entity) = self.records.get(&id) else {
                continue;
            };
            let args = if entity.name == "UNCERTAINTY_MEASURE_WITH_UNIT" {
                entity.args.as_slice()
            } else if let Some(part) = entity.part("UNCERTAINTY_MEASURE_WITH_UNIT") {
                part
            } else {
                continue;
            };
            let value = match args.first() {
                Some(Value::Typed(_, inner)) if inner.len() == 1 => as_real(&inner[0])?,
                Some(other) => as_real(other)?,
                None => continue,
            };
            let Some(unit_id) = args.get(1).and_then(|value| as_ref(value).ok()) else {
                continue;
            };
            let Ok(scale) = self.unit_value(unit_id, "METRE", 1000.0, 0) else {
                continue;
            };
            if value.is_finite() && value >= 0.0 && scale.is_finite() && scale > 0.0 {
                maximum = maximum.max(value * scale);
            }
        }
        Ok(maximum)
    }

    /// The size of one unit record in the kernel's units: `si_name` is the SI
    /// base (`METRE` or `RADIAN`) and `si_scale` the kernel units per base unit.
    fn unit_value(
        &self,
        id: usize,
        si_name: &str,
        si_scale: f64,
        depth: usize,
    ) -> Result<f64, ReadError> {
        if depth > 4 {
            return Err(ReadError::Unsupported(
                "a unit defined through more than four conversions".to_string(),
            ));
        }
        let entity = self.entity(id)?;
        if let Some(args) = entity.part("SI_UNIT") {
            let name = match args.get(1) {
                Some(Value::Enum(name)) => name.as_str(),
                _ => return Err(ReadError::Parse("an SI_UNIT has no name".to_string())),
            };
            if name != si_name {
                return Err(ReadError::Unsupported(format!(
                    "the SI unit {name} where {si_name} was expected"
                )));
            }
            let prefix = match args.first() {
                Some(Value::Enum(prefix)) => si_prefix(prefix)
                    .ok_or_else(|| ReadError::Unsupported(format!("the SI prefix {prefix}")))?,
                _ => 1.0,
            };
            return Ok(prefix * si_scale);
        }
        if let Some(args) = entity.part("CONVERSION_BASED_UNIT") {
            let measure = self.entity(as_ref(args.get(1).ok_or_else(|| {
                ReadError::Parse("a CONVERSION_BASED_UNIT has no factor".to_string())
            })?)?)?;
            let factor_args = if measure.name.is_empty() {
                measure
                    .part("MEASURE_WITH_UNIT")
                    .or_else(|| measure.part("LENGTH_MEASURE_WITH_UNIT"))
                    .or_else(|| measure.part("PLANE_ANGLE_MEASURE_WITH_UNIT"))
                    .unwrap_or(&[])
            } else {
                measure.args.as_slice()
            };
            let value = match factor_args.first() {
                Some(Value::Typed(_, inner)) if inner.len() == 1 => as_real(&inner[0])?,
                Some(other) => as_real(other)?,
                None => {
                    return Err(ReadError::Parse(
                        "a unit conversion has no value".to_string(),
                    ));
                }
            };
            let base = as_ref(factor_args.get(1).ok_or_else(|| {
                ReadError::Parse("a unit conversion has no base unit".to_string())
            })?)?;
            let size = value * self.unit_value(base, si_name, si_scale, depth + 1)?;
            if !(size.is_finite() && size > 0.0) {
                return Err(ReadError::Parse(format!("unit #{id} has the size {size}")));
            }
            return Ok(size);
        }
        Err(ReadError::Unsupported(format!(
            "unit #{id}, which is neither an SI unit nor a conversion of one"
        )))
    }

    /// Every solid of the file with each placement it has in the assembly
    /// tree, in a fixed order.
    ///
    /// Representations joined by a plain `SHAPE_REPRESENTATION_RELATIONSHIP`
    /// describe the same part and are merged. A relationship that is the
    /// subject of a `CONTEXT_DEPENDENT_SHAPE_REPRESENTATION`, or that carries a
    /// transformation, and every `MAPPED_ITEM`, places a child part in a parent;
    /// a part used twice yields its solids twice.
    fn solid_instances(&self) -> Result<Vec<(usize, Placement)>, ReadError> {
        let mut ids: Vec<usize> = self.records.keys().copied().collect();
        ids.sort_unstable();
        let mut group: HashMap<usize, usize> = HashMap::new();
        fn root(group: &HashMap<usize, usize>, mut id: usize) -> usize {
            let mut steps = 0;
            while let Some(next) = group.get(&id) {
                if *next == id || steps > 100_000 {
                    break;
                }
                id = *next;
                steps += 1;
            }
            id
        }
        let occurrence_relations: Vec<usize> = ids
            .iter()
            .filter_map(|id| {
                let entity = self.records.get(id)?;
                if entity.name == "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION" {
                    entity.args.first().and_then(|value| as_ref(value).ok())
                } else {
                    None
                }
            })
            .collect();

        // Representation items, and relationships between representations.
        let mut items_of: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut edges: Vec<(usize, usize, Placement)> = Vec::new();
        for &id in &ids {
            let Some(entity) = self.records.get(&id) else {
                continue;
            };
            let relation = if entity.name.ends_with("REPRESENTATION_RELATIONSHIP") {
                Some(entity.args.as_slice())
            } else {
                entity.part("REPRESENTATION_RELATIONSHIP")
            };
            if let Some(args) = relation {
                let child = as_ref(arg_of(args, 2, "REPRESENTATION_RELATIONSHIP")?)?;
                let parent = as_ref(arg_of(args, 3, "REPRESENTATION_RELATIONSHIP")?)?;
                let placement = match entity.part("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION")
                {
                    Some(transform) => Some(self.transformation(as_ref(arg_of(
                        transform,
                        0,
                        "REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION",
                    )?)?)?),
                    None => None,
                };
                let occurrence = occurrence_relations.contains(&id);
                match placement {
                    Some(placement) => edges.push((child, parent, placement)),
                    None if occurrence => edges.push((child, parent, Placement::IDENTITY)),
                    None => {
                        let (a, b) = (root(&group, child), root(&group, parent));
                        if a != b {
                            group.insert(a.max(b), a.min(b));
                        }
                    }
                }
                continue;
            }
            if entity.name.ends_with("REPRESENTATION") && entity.args.len() >= 3 {
                if let (Value::List(items), Value::Ref(_)) = (&entity.args[1], &entity.args[2]) {
                    let refs = items.iter().filter_map(|item| as_ref(item).ok()).collect();
                    items_of.push((id, refs));
                }
            }
        }
        for (holder, items) in &items_of {
            for item in items {
                let Some(entity) = self.records.get(item) else {
                    continue;
                };
                if entity.name != "MAPPED_ITEM" {
                    continue;
                }
                let map = self.entity(as_ref(arg(entity, 1)?)?)?;
                self.expect_name(&map, "REPRESENTATION_MAP")?;
                let origin = self.placement_frame(as_ref(arg(&map, 0)?)?)?;
                let target = self.placement_frame(as_ref(arg(entity, 2)?)?)?;
                let child = as_ref(arg(&map, 1)?)?;
                edges.push((child, *holder, Placement::between(&origin, &target)));
            }
        }

        // Paths from each representation group up to the roots.
        let mut parents: HashMap<usize, Vec<(usize, Placement)>> = HashMap::new();
        for (child, parent, placement) in &edges {
            parents
                .entry(root(&group, *child))
                .or_default()
                .push((root(&group, *parent), *placement));
        }
        let mut solids_seen: Vec<(usize, usize)> = Vec::new();
        let mut result = Vec::new();
        let mut placed: Vec<usize> = Vec::new();
        for (holder, items) in &items_of {
            let holder_group = root(&group, *holder);
            for item in items {
                let Some(entity) = self.records.get(item) else {
                    continue;
                };
                if entity.name != "MANIFOLD_SOLID_BREP" && entity.name != "BREP_WITH_VOIDS" {
                    continue;
                }
                if solids_seen.contains(&(*item, holder_group)) {
                    continue;
                }
                solids_seen.push((*item, holder_group));
                placed.push(*item);
                let mut stack = vec![(holder_group, Placement::IDENTITY, vec![holder_group])];
                while let Some((at, placement, path)) = stack.pop() {
                    match parents.get(&at) {
                        None => result.push((*item, placement)),
                        Some(ups) => {
                            for (up, step) in ups.iter().rev() {
                                if path.contains(up) {
                                    return Err(ReadError::Parse(
                                        "the assembly structure contains a cycle".to_string(),
                                    ));
                                }
                                let mut next_path = path.clone();
                                next_path.push(*up);
                                stack.push((*up, placement.then(step), next_path));
                            }
                        }
                    }
                    if result.len() > 100_000 {
                        return Err(ReadError::Unsupported(
                            "an assembly with more than 100000 solid instances".to_string(),
                        ));
                    }
                }
            }
        }
        // Solids no representation lists (a bare kernel file) stand where they are.
        for &id in &ids {
            if let Some(entity) = self.records.get(&id) {
                if (entity.name == "MANIFOLD_SOLID_BREP" || entity.name == "BREP_WITH_VOIDS")
                    && !placed.contains(&id)
                {
                    result.push((id, Placement::IDENTITY));
                }
            }
        }
        Ok(result)
    }

    /// The placement of an `ITEM_DEFINED_TRANSFORMATION`: it takes the first
    /// axis placement (in the child) onto the second (in the parent).
    fn transformation(&self, id: usize) -> Result<Placement, ReadError> {
        let entity = self.entity(id)?;
        if entity.name != "ITEM_DEFINED_TRANSFORMATION" {
            return Err(ReadError::Unsupported(format!(
                "the assembly transformation {}",
                if entity.name.is_empty() {
                    "complex record"
                } else {
                    entity.name.as_str()
                }
            )));
        }
        let from = self.placement_frame(as_ref(arg(&entity, 2)?)?)?;
        let to = self.placement_frame(as_ref(arg(&entity, 3)?)?)?;
        Ok(Placement::between(&from, &to))
    }

    /// An `AXIS2_PLACEMENT_3D` used to place a part; anything else, such as a
    /// scaling `CARTESIAN_TRANSFORMATION_OPERATOR_3D`, is refused.
    fn placement_frame(&self, id: usize) -> Result<Frame, ReadError> {
        let entity = self.entity(id)?;
        if entity.name != "AXIS2_PLACEMENT_3D" {
            return Err(ReadError::Unsupported(format!(
                "a part placed by {}",
                if entity.name.is_empty() {
                    "a complex record"
                } else {
                    entity.name.as_str()
                }
            )));
        }
        self.frame(id)
    }
}

/// A rigid placement `p -> columns[0] p.x + columns[1] p.y + columns[2] p.z + shift`,
/// from STEP's `ITEM_DEFINED_TRANSFORMATION` and `MAPPED_ITEM`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Placement {
    columns: [Vec3; 3],
    shift: Vec3,
}

impl Placement {
    const IDENTITY: Placement = Placement {
        columns: [
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        ],
        shift: Vec3::new(0.0, 0.0, 0.0),
    };

    fn apply_vector(&self, vector: Vec3) -> Vec3 {
        self.columns[0] * vector.x + self.columns[1] * vector.y + self.columns[2] * vector.z
    }

    fn apply_point(&self, point: Vec3) -> Vec3 {
        self.apply_vector(point) + self.shift
    }

    /// The rigid motion that takes frame `from` onto frame `to` (OCCT's
    /// `gp_Trsf::SetDisplacement`).
    fn between(from: &Frame, to: &Frame) -> Placement {
        let (x1, y1, z1) = (from.x(), from.y(), from.z());
        let (x2, y2, z2) = (to.x(), to.y(), to.z());
        let column = |k: usize| {
            let pick = |v: Vec3| [v.x, v.y, v.z][k];
            x2 * pick(x1) + y2 * pick(y1) + z2 * pick(z1)
        };
        let linear = Placement {
            columns: [column(0), column(1), column(2)],
            shift: Vec3::new(0.0, 0.0, 0.0),
        };
        Placement {
            shift: to.origin() - linear.apply_vector(from.origin()),
            ..linear
        }
    }

    /// `self` first, then `next`.
    fn then(&self, next: &Placement) -> Placement {
        Placement {
            columns: [
                next.apply_vector(self.columns[0]),
                next.apply_vector(self.columns[1]),
                next.apply_vector(self.columns[2]),
            ],
            shift: next.apply_point(self.shift),
        }
    }
}

/// One argument of a partial record, by index.
fn arg_of<'a>(args: &'a [Value], index: usize, what: &str) -> Result<&'a Value, ReadError> {
    args.get(index)
        .ok_or_else(|| ReadError::Parse(format!("{what} needs at least {} arguments", index + 1)))
}

/// The factor of an SI prefix such as `.MILLI.`.
fn si_prefix(prefix: &str) -> Option<f64> {
    Some(match prefix {
        "EXA" => 1e18,
        "PETA" => 1e15,
        "TERA" => 1e12,
        "GIGA" => 1e9,
        "MEGA" => 1e6,
        "KILO" => 1e3,
        "HECTO" => 1e2,
        "DECA" => 1e1,
        "DECI" => 1e-1,
        "CENTI" => 1e-2,
        "MILLI" => 1e-3,
        "MICRO" => 1e-6,
        "NANO" => 1e-9,
        "PICO" => 1e-12,
        "FEMTO" => 1e-15,
        "ATTO" => 1e-18,
        _ => return None,
    })
}

/// Chords per full turn when a face boundary is sampled into its chart.
const CHART_SAMPLES_PER_TURN: f64 = 128.0;

/// A length that represents the surface's own size, used to pick a chord
/// density for a curve whose parameter is not an angle.
///
/// A plane has no intrinsic size and its frame origin may sit far from the
/// face (a writer is free to place it anywhere on the plane), so the edge
/// curve's own extent is the measure there.
fn chart_scale(surface: &FaceSurface, curve: &EdgeCurve, t0: f64, t1: f64) -> f64 {
    match surface {
        FaceSurface::Plane(_) => {
            let mut low = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
            let mut high = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            let mut include = |point: Vec3| {
                low = Vec3::new(low.x.min(point.x), low.y.min(point.y), low.z.min(point.z));
                high = Vec3::new(
                    high.x.max(point.x),
                    high.y.max(point.y),
                    high.z.max(point.z),
                );
            };
            if let EdgeCurve::BSpline(spline) = curve {
                for &pole in spline.poles() {
                    include(pole);
                }
            } else {
                let mut probes_failed = false;
                for k in 0..=32 {
                    let t = t0 + (t1 - t0) * f64::from(k) / 32.0;
                    match curve.point(t) {
                        Ok(point) => include(point),
                        Err(_) => {
                            probes_failed = true;
                            break;
                        }
                    }
                }
                if probes_failed {
                    return 1.0;
                }
            }
            let size = 0.5 * high.distance(low);
            if size.is_finite() { size.max(1.0) } else { 1.0 }
        }
        FaceSurface::Cylinder(cylinder) => cylinder.radius().max(1.0),
        FaceSurface::Cone(cone) => cone.shape().0.max(1.0),
        FaceSurface::Sphere(sphere) => sphere.radius().max(1.0),
        FaceSurface::Torus(torus) => {
            let (major, minor) = torus.radii();
            (major + minor).max(1.0)
        }
        FaceSurface::BSpline(spline) => {
            let mut low = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
            let mut high = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for pole in spline.poles().iter().flatten() {
                low = Vec3::new(low.x.min(pole.x), low.y.min(pole.y), low.z.min(pole.z));
                high = Vec3::new(high.x.max(pole.x), high.y.max(pole.y), high.z.max(pole.z));
            }
            let size = 0.5 * high.distance(low);
            if size.is_finite() { size.max(1.0) } else { 1.0 }
        }
    }
}

/// Which surface parameters wrap around by `2 pi`: `(u, v)`.
fn periodic(surface: &FaceSurface) -> (bool, bool) {
    match surface {
        FaceSurface::Plane(_) => (false, false),
        FaceSurface::Cylinder(_) | FaceSurface::Cone(_) | FaceSurface::Sphere(_) => (true, false),
        FaceSurface::Torus(_) => (true, true),
        FaceSurface::BSpline(_) => (false, false),
    }
}

/// Whether `point` is where `u` is undefined: a sphere's pole or a cone's apex.
fn on_singular_axis(surface: &FaceSurface, point: Vec3) -> bool {
    let (frame, size) = match surface {
        FaceSurface::Sphere(sphere) => (sphere.frame(), sphere.radius()),
        FaceSurface::Cone(cone) => (cone.frame(), 1.0 + (point - cone.frame().origin()).norm()),
        _ => return false,
    };
    let offset = point - frame.origin();
    let radial = offset - frame.z() * offset.dot(frame.z());
    radial.norm() <= 1e-9 * size.max(1.0)
}

/// The value of `value + 2 pi k` nearest to `near`.
fn unwrap_near(value: f64, near: f64) -> f64 {
    value + ((near - value) / TAU).round() * TAU
}

/// The value of `value + period * k` nearest to `near`.
fn unwrap_period(value: f64, near: f64, period: f64) -> f64 {
    value + ((near - value) / period).round() * period
}

/// Whether a B-spline surface is seam-closed in `u` or `v`, and the length
/// of one turn in that parameter. A closed surface repeats the same point,
/// and the same tangents, at the two ends of the parameter range; the seam
/// has two chart copies, just like a cylinder's `u = 0` and `u = 2 pi`.
fn bspline_seam_periods(surface: &FaceSurface) -> (Option<f64>, Option<f64>) {
    let FaceSurface::BSpline(spline) = surface else {
        return (None, None);
    };
    let closed = |in_u: bool| -> Option<f64> {
        let (u0, u1) = spline.domain_u();
        let (v0, v1) = spline.domain_v();
        let span = if in_u { u1 - u0 } else { v1 - v0 };
        if !span.is_finite() || span <= 0.0 {
            return None;
        }
        let (low, high) = if in_u { (v0, v1) } else { (u0, u1) };
        for sample in 0..=8 {
            let t = low + (high - low) * f64::from(sample) / 8.0;
            let (first, last) = if in_u {
                (spline.derivatives(u0, t), spline.derivatives(u1, t))
            } else {
                (spline.derivatives(t, v0), spline.derivatives(t, v1))
            };
            let (first, last) = (first.ok()?, last.ok()?);
            let scale = 1.0
                + first.point.norm().max(last.point.norm())
                + first.du.norm().max(last.du.norm())
                + first.dv.norm().max(last.dv.norm());
            let tolerance = 1e-7 * scale;
            if first.point.distance(last.point) > tolerance
                || first.du.distance(last.du) > tolerance
                || first.dv.distance(last.dv) > tolerance
            {
                return None;
            }
        }
        Some(span)
    };
    (closed(true), closed(false))
}

/// One wire as a closed loop of `(u, v)` points in the surface's chart.
///
/// OCCT writes a periodic face with seam edges: the wire walks the seam once
/// up and once down, `2 pi` apart in the chart, and the face may sit on either
/// side of `u = 0` (or of `v = 0` on a torus). So every periodic parameter is
/// unwrapped continuously along the wire instead of being taken in `[0, 2 pi)`.
/// A sphere's pole or a cone's apex has no `u`: the wire walks along the
/// degenerate chart edge there, from the `u` it arrived with to the `u` it
/// leaves with, and the walk starts just after such a point so that the wire
/// closes through it (a cap bounded by one circle and a seam).
///
/// When the wire comes up a seam to a pole and goes back down the same seam,
/// continuity cannot say on which side the seam's second copy lies; the face's
/// side settles it. A face lies to the left of its wires about its normal, so
/// in the chart it lies left of them when it has the surface's sense and right
/// of them when it does not.
fn chart_loop(
    shape: &Shape,
    surface: &FaceSurface,
    same_sense: bool,
    edges: &[OrientedEdge],
) -> Result<Vec<(f64, f64)>, ReadError> {
    // Exact samples along the wire: the point, whether `u` is undefined there,
    // and the wire position of the edge the sample starts or lies on.
    let mut samples: Vec<(Vec3, bool, usize)> = Vec::new();
    for (position, oriented) in edges.iter().enumerate() {
        let edge = shape.edge(oriented.edge);
        let (mut t0, mut t1) = (edge.first, edge.last);
        if !oriented.forward {
            std::mem::swap(&mut t0, &mut t1);
        }
        let count = match &edge.curve {
            EdgeCurve::Line(_) => 1,
            // A circle's or an ellipse's parameter is an angle, so a whole turn
            // is `2 pi` of parameter whatever the radius.
            EdgeCurve::Circle(_) | EdgeCurve::Ellipse(_) => {
                let count = ((t1 - t0).abs() * CHART_SAMPLES_PER_TURN / TAU).ceil();
                if count.is_finite() {
                    (count as usize).clamp(2, 4096)
                } else {
                    2
                }
            }
            // A B-spline's, hyperbola's and parabola's parameter is an
            // arbitrary curve value, not an angle: its range says nothing
            // about how far the curve goes. Measure the curve instead, and ask
            // for the same chord density a circle of the surface's own size
            // would get.
            EdgeCurve::BSpline(_) | EdgeCurve::Hyperbola(_) | EdgeCurve::Parabola(_) => {
                let scale = chart_scale(surface, &edge.curve, t0, t1);
                let mut length = 0.0;
                let mut last = edge.curve.point(t0)?;
                const PROBES: usize = 32;
                for k in 1..=PROBES {
                    let t = t0 + (t1 - t0) * (k as f64) / (PROBES as f64);
                    let point = edge.curve.point(t)?;
                    length += last.distance(point);
                    last = point;
                }
                let chord = TAU * scale / CHART_SAMPLES_PER_TURN;
                let count = (length / chord).ceil();
                if count.is_finite() {
                    (count as usize).clamp(2, 4096)
                } else {
                    2
                }
            }
        };
        // The last sample of an edge is the first of the next one.
        for k in 0..count {
            let t = t0 + (t1 - t0) * (k as f64) / (count as f64);
            let point = edge.curve.point(t)?;
            samples.push((point, on_singular_axis(surface, point), position));
        }
    }
    if samples.is_empty() {
        return Ok(Vec::new());
    }
    let (u_periodic, v_periodic) = periodic(surface);
    let (seam_u, seam_v) = bspline_seam_periods(surface);
    // Start right after a singular point, if there is one.
    let start = samples
        .iter()
        .position(|(_, singular, _)| *singular)
        .map_or(0, |index| (index + 1) % samples.len());
    let mut points: Vec<(f64, f64)> = Vec::with_capacity(samples.len() + 4);
    let mut previous: Option<(f64, f64)> = None;
    let mut pending_singular: Option<f64> = None;
    // The whole turns to add to `u` on leaving a pole up and down one seam.
    let mut seam_turn = 0.0;
    let mut previous_position = None;
    let side = if same_sense { 1.0 } else { -1.0 };
    for step in 0..samples.len() {
        let (point, singular, position) = samples[(start + step) % samples.len()];
        let arriving = previous_position.replace(position);
        let projection = surface.project_point(point)?;
        let mut v = projection.v;
        if v_periodic {
            if let Some((_, pv)) = previous {
                v = unwrap_near(v, pv);
            }
        } else if let (Some(period), Some((_, pv))) = (seam_v, previous) {
            v = unwrap_period(v, pv, period);
        }
        if singular {
            // Its `u` is the one it was reached with; the one it is left with
            // comes from the next regular sample.
            pending_singular = Some(v);
            if let Some((pu, pv)) = previous {
                points.push((pu, v));
                let leaving = edges[position];
                let back_down_the_seam = arriving.is_some_and(|arriving: usize| {
                    let arriving = edges[arriving];
                    arriving.edge == leaving.edge && arriving.forward != leaving.forward
                });
                if back_down_the_seam {
                    // Up the seam with the face on the left: the face is at
                    // smaller `u`, so the seam comes back a turn lower.
                    let going_up = v > pv;
                    seam_turn = if going_up { -side * TAU } else { side * TAU };
                }
            }
            continue;
        }
        let mut u = projection.u;
        if u_periodic {
            if let Some((pu, _)) = previous {
                u = unwrap_near(u, pu + seam_turn);
            }
        } else if let (Some(period), Some((pu, _))) = (seam_u, previous) {
            u = unwrap_period(u, pu, period);
        }
        seam_turn = 0.0;
        if let Some(sv) = pending_singular.take() {
            points.push((u, sv));
        }
        if points.last().is_none_or(|last| !near_chart(*last, (u, v))) {
            points.push((u, v));
        }
        previous = Some((u, v));
    }
    // A wire that started after a singular point ends on it: its leaving `u`
    // is the first point's.
    if let Some(sv) = pending_singular {
        if let Some(&(first_u, _)) = points.first() {
            points.push((first_u, sv));
        }
    }
    if points.len() >= 2 && near_chart(points[0], points[points.len() - 1]) {
        points.pop();
    }
    // Bring a loop unwrapped across a B-spline seam back into the surface's
    // own parameter range.
    if let FaceSurface::BSpline(spline) = surface {
        for (period, in_u) in [(seam_u, true), (seam_v, false)] {
            let Some(period) = period else {
                continue;
            };
            if points.is_empty() {
                continue;
            }
            let (low, high) = points.iter().fold(
                (f64::INFINITY, f64::NEG_INFINITY),
                |(low, high), &(u, v)| {
                    let value = if in_u { u } else { v };
                    (low.min(value), high.max(value))
                },
            );
            let (domain_low, domain_high) = if in_u {
                spline.domain_u()
            } else {
                spline.domain_v()
            };
            let center = 0.5 * (low + high);
            let domain_center = 0.5 * (domain_low + domain_high);
            let turns = ((domain_center - center) / period).round();
            if turns != 0.0 {
                let shift = turns * period;
                for point in &mut points {
                    if in_u {
                        point.0 += shift;
                    } else {
                        point.1 += shift;
                    }
                }
            }
        }
    }
    Ok(points)
}

fn near_chart(a: (f64, f64), b: (f64, f64)) -> bool {
    let scale =
        a.0.abs()
            .max(a.1.abs())
            .max(b.0.abs())
            .max(b.1.abs())
            .max(1.0);
    (a.0 - b.0).abs() < 1e-12 * scale && (a.1 - b.1).abs() < 1e-12 * scale
}

/// The smallest and largest value one chart coordinate takes on a loop.
fn chart_range(points: &[(f64, f64)], pick: fn(&(f64, f64)) -> f64) -> (f64, f64) {
    points
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), point| {
            (lo.min(pick(point)), hi.max(pick(point)))
        })
}

/// Whether a loop is a whole latitude circle rather than an arc of one.
///
/// `chart_loop` leaves the closing step of a wire out: its last sample is the
/// one before the first, so the loop's `u` span is one sampling step short of
/// `2 pi` however dense the samples are. The span alone therefore cannot say
/// whether the loop goes all the way round, and a B-spline circle (the rim a
/// cylinder leaves on a sphere) is sampled at a chord, not at the chart's
/// sample count. Measured on the circle, a whole turn leaves every gap between
/// neighbouring `u` values about one step; an arc leaves one gap as large as
/// the arc it does not cover.
fn winds_whole_turn(points: &[(f64, f64)]) -> bool {
    if points.len() < 3 {
        return false;
    }
    let mut us: Vec<f64> = points.iter().map(|point| point.0.rem_euclid(TAU)).collect();
    us.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut widest: f64 = 0.0;
    let mut previous = us[us.len() - 1] - TAU;
    for &u in &us {
        widest = widest.max(u - previous);
        previous = u;
    }
    widest <= 1.5 * TAU / (points.len() as f64) + 1e-9
}

/// Whether a loop's samples go all the way round the chart in `u`.
///
/// Unlike `winds_whole_turn`, which compares each gap with the average sample
/// spacing of that one loop, a cone rim graph is stitched from arcs and traced
/// splines sampled at different densities, so the widest gap is measured
/// against the chart's own chord spacing instead.
fn covers_whole_turn(points: &[(f64, f64)]) -> bool {
    if points.len() < 3 {
        return false;
    }
    let mut us: Vec<f64> = points.iter().map(|point| point.0.rem_euclid(TAU)).collect();
    us.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut widest = us[0] + TAU - us[us.len() - 1];
    for pair in us.windows(2) {
        widest = widest.max(pair[1] - pair[0]);
    }
    widest <= 2.5 * TAU / CHART_SAMPLES_PER_TURN + 1e-9
}

/// A cone or cylinder band whose two end circles are separate bounds beside
/// one or more patch loops cut out of the band.
///
/// On the periodic chart a latitude circle unwraps to a horizontal segment
/// spanning a whole turn, which encloses no area; read on their own the patch
/// loops would become the face. Here the two latitude circles give the band's
/// `v` limits, the chart is cut at a `u` outside every patch loop so no patch
/// crosses the seam, and the band is returned as one rectangle with each patch
/// loop as a hole.
fn latitude_band_with_holes(
    shape: &Shape,
    surface: &FaceSurface,
    same_sense: bool,
    loops: &[&[OrientedEdge]],
) -> Result<Option<FaceDomain>, ReadError> {
    let mut latitudes: Vec<f64> = Vec::new();
    let mut holes: Vec<Vec<(f64, f64)>> = Vec::new();
    for edges in loops {
        let points = chart_loop(shape, surface, same_sense, edges)?;
        if points.len() < 3 {
            return Ok(None);
        }
        let (lo_v, hi_v) = chart_range(&points, |point| point.1);
        let tolerance = 1e-7 * (1.0 + lo_v.abs().max(hi_v.abs()));
        if hi_v - lo_v <= tolerance {
            if !winds_whole_turn(&points) {
                return Ok(None);
            }
            latitudes.push(0.5 * (lo_v + hi_v));
        } else {
            let (lo_u, hi_u) = chart_range(&points, |point| point.0);
            if !(hi_u - lo_u).is_finite() || hi_u - lo_u >= TAU - 1e-7 {
                return Ok(None);
            }
            holes.push(points);
        }
    }
    if latitudes.len() != 2 || holes.is_empty() {
        return Ok(None);
    }
    let v0 = latitudes[0].min(latitudes[1]);
    let v1 = latitudes[0].max(latitudes[1]);
    if v1 - v0 <= 1e-9 {
        return Ok(None);
    }
    // The arcs of `u` occupied by the hole loops, reduced to one turn.
    let mut spans: Vec<(f64, f64)> = Vec::new();
    for hole in &holes {
        let (lo_u, hi_u) = chart_range(hole, |point| point.0);
        let start = lo_u.rem_euclid(TAU);
        let end = start + (hi_u - lo_u);
        if end <= TAU {
            spans.push((start, end));
        } else {
            spans.push((start, TAU));
            spans.push((0.0, end - TAU));
        }
    }
    spans.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (start, end) in spans {
        if let Some(last) = merged.last_mut() {
            if start <= last.1 + 1e-12 {
                last.1 = last.1.max(end);
                continue;
            }
        }
        merged.push((start, end));
    }
    // Pick the chart cut in a gap between the hole arcs; if the only gap wraps
    // across `u = 0`, its midpoint still lies outside every hole arc.
    let mut cut = None;
    let mut previous = 0.0;
    let mut linear_gap = false;
    for &(start, end) in &merged {
        if start - previous > 1e-9 {
            cut = Some(0.5 * (previous + start));
            linear_gap = true;
            break;
        }
        previous = previous.max(end);
    }
    if cut.is_none() {
        let first_start = merged.first().map_or(0.0, |span| span.0);
        let last_end = merged.last().map_or(0.0, |span| span.1);
        if first_start > 1e-9 && TAU - last_end > 1e-9 {
            let gap = (TAU - last_end) + first_start;
            cut = Some((last_end + 0.5 * gap).rem_euclid(TAU));
        } else if !linear_gap && TAU - previous > 1e-9 {
            cut = Some(0.5 * (previous + TAU));
        }
    }
    let Some(cut) = cut else {
        return Ok(None);
    };
    let window = (cut, cut + TAU);
    let mut region: Vec<Vec<(f64, f64)>> = Vec::with_capacity(holes.len() + 1);
    let rectangle = vec![(cut, v0), (cut + TAU, v0), (cut + TAU, v1), (cut, v1)];
    region.push(rectangle);
    for mut hole in holes {
        let (lo_u, hi_u) = chart_range(&hole, |point| point.0);
        let shift = whole_turns_into(lo_u, hi_u, window);
        for point in &mut hole {
            point.0 += shift;
        }
        if signed_area(&hole) > 0.0 {
            hole.reverse();
        }
        region.push(hole);
    }
    Ok(Some(FaceDomain::Trimmed { loops: region }))
}

/// The chart region of a cone or cylinder band bounded by one whole latitude
/// circle and one whole-turn graph `v(u)`: the strip between them over one
/// turn of `u`, closed with the two vertical sides at the chart cut.
fn winding_band_domain(
    shape: &Shape,
    surface: &FaceSurface,
    same_sense: bool,
    loops: &[&[OrientedEdge]],
) -> Result<Option<FaceDomain>, ReadError> {
    let mut chart = Vec::with_capacity(loops.len());
    for edges in loops {
        let Ok(points) = chart_loop(shape, surface, same_sense, edges) else {
            return Ok(None);
        };
        if points.len() < 3 {
            return Ok(None);
        }
        chart.push(points);
    }
    let mut latitude: Option<f64> = None;
    let mut graph: Option<&[(f64, f64)]> = None;
    for points in &chart {
        let (low, high) = chart_range(points, |point| point.1);
        let scale = 1.0 + low.abs().max(high.abs());
        if high - low <= 1e-7 * scale {
            if latitude.replace(0.5 * (low + high)).is_some() {
                return Ok(None);
            }
        } else if graph.replace(points.as_slice()).is_some() {
            return Ok(None);
        }
    }
    let (Some(v_lat), Some(points)) = (latitude, graph) else {
        return Ok(None);
    };
    if !covers_whole_turn(points) {
        return Ok(None);
    }
    let first_u = points[0].0;
    let last_u = points[points.len() - 1].0;
    let turn = last_u - first_u;
    if !(0.5 * TAU..1.05 * TAU).contains(&turn.abs()) {
        return Ok(None);
    }
    let direction = if turn > 0.0 { 1.0 } else { -1.0 };
    // A notch cut into the rim can make the wire fold a little in `u`, so the
    // last sample may lie just past the closing copy of the first. Look for a
    // place where the cut does not cross the wire, lift the whole loop into
    // that one-turn window, and close it against the latitude circle.
    let mut lifted = None;
    for start in 0..points.len() {
        let cut = points[start].0;
        let mut trial = Vec::with_capacity(points.len());
        let mut fits = true;
        for step in 0..points.len() {
            let index = (start + step) % points.len();
            let mut u = points[index].0;
            if index < start {
                u += direction * TAU;
            }
            let (low, high) = if direction > 0.0 {
                (cut, cut + TAU)
            } else {
                (cut - TAU, cut)
            };
            let tolerance = 1e-7 * (1.0 + cut.abs());
            if u < low - tolerance || u > high + tolerance {
                fits = false;
                break;
            }
            trial.push((u, points[index].1));
        }
        if fits {
            lifted = Some(trial);
            break;
        }
    }
    let Some(rising) = lifted else {
        return Ok(None);
    };
    let (graph_low, graph_high) = chart_range(&rising, |point| point.1);
    let tolerance = 1e-7 * (1.0 + v_lat.abs().max(graph_low.abs()).max(graph_high.abs()));
    let above = graph_low >= v_lat - tolerance;
    let below = graph_high <= v_lat + tolerance;
    if !above && !below {
        return Ok(None);
    }
    let start = rising[0];
    let end = (start.0 + direction * TAU, start.1);
    let mut polygon = rising;
    polygon.push(end);
    polygon.push((end.0, v_lat));
    polygon.push((start.0, v_lat));
    if signed_area(&polygon) < 0.0 {
        polygon.reverse();
    }
    if !polygon
        .iter()
        .all(|point| point.0.is_finite() && point.1.is_finite())
    {
        return Ok(None);
    }
    Ok(Some(FaceDomain::Trimmed {
        loops: vec![polygon],
    }))
}

/// The latitude of a loop that is a whole latitude circle on a sphere, cone or
/// torus: its chart `v` is constant and it winds one whole turn in `u`.
fn latitude_level(points: &[(f64, f64)]) -> Option<f64> {
    if points.len() < 3 {
        return None;
    }
    let (low, high) = chart_range(points, |point| point.1);
    let scale = 1.0 + low.abs().max(high.abs());
    if high - low > 1e-7 * scale {
        return None;
    }
    if !winds_whole_turn(points) {
        return None;
    }
    Some(0.5 * (low + high))
}

/// Which side of a latitude circle the face lies on in the chart: `+1` for
/// larger `v` and `-1` for smaller. A wire runs counter-clockwise about the
/// face's outward normal, so a circle walking with increasing `u` keeps the
/// face above it when the face has the surface's own sense and below it when
/// not.
fn latitude_side(points: &[(f64, f64)], same_sense: bool) -> f64 {
    if (points[points.len() - 1].0 > points[0].0) == same_sense {
        1.0
    } else {
        -1.0
    }
}

/// The chart loops of a band one turn wide between `v0` and `v1`, with its
/// holes placed inside the band's one-turn window.
///
/// The window starts in the widest `u` gap between the holes, so no hole
/// straddles its edge. `None` means the holes leave no gap (together they
/// cover a whole turn).
struct ChartBand {
    outline: Vec<(f64, f64)>,
    holes: Vec<Vec<(f64, f64)>>,
}

fn band_with_holes(v0: f64, v1: f64, holes: &[Vec<(f64, f64)>]) -> Option<ChartBand> {
    let ranges: Vec<(f64, f64)> = holes
        .iter()
        .map(|hole| chart_range(hole, |point| point.0))
        .collect();
    let mut marks: Vec<f64> = Vec::with_capacity(2 * holes.len());
    for &(low, high) in &ranges {
        let width = high - low;
        if !width.is_finite() || width >= TAU - 1e-9 {
            return None;
        }
        let start = low.rem_euclid(TAU);
        marks.push(start);
        marks.push((start + width).rem_euclid(TAU));
    }
    marks.sort_by(|a, b| a.total_cmp(b));
    let mut best: Option<(f64, f64)> = None;
    for index in 0..marks.len() {
        let start = marks[index];
        let end = if index + 1 < marks.len() {
            marks[index + 1]
        } else {
            marks[0] + TAU
        };
        let middle = 0.5 * (start + end);
        let free = ranges.iter().all(|&(low, high)| {
            let start = low.rem_euclid(TAU);
            let offset = (middle - start).rem_euclid(TAU);
            !(offset > 1e-9 && offset < high - low - 1e-9)
        });
        if free && best.is_none_or(|(widest, _)| end - start > widest) {
            best = Some((end - start, middle));
        }
    }
    let (_, u0) = best?;
    let u1 = u0 + TAU;
    let mut placed: Vec<Vec<(f64, f64)>> = Vec::with_capacity(holes.len());
    for (hole, &(low, high)) in holes.iter().zip(&ranges) {
        let shift = ((u0 + 0.5 * TAU - 0.5 * (low + high)) / TAU).round() * TAU;
        let mut points: Vec<(f64, f64)> = hole.iter().map(|&(u, v)| (u + shift, v)).collect();
        if points.len() >= 2 {
            let last = points[points.len() - 1];
            let first = points[0];
            if (last.0 - first.0).abs() <= f64::EPSILON && (last.1 - first.1).abs() <= f64::EPSILON
            {
                points.pop();
            }
        }
        if points.len() < 3 {
            return None;
        }
        placed.push(points);
    }
    let outline = vec![(u0, v0), (u1, v0), (u1, v1), (u0, v1)];
    Some(ChartBand {
        outline,
        holes: placed,
    })
}

/// The domain of a cone face that is one band between two latitude circles
/// with holes cut through it (a lamp shade with vents, a scoop with its handle
/// opening). The band has no chart area of its own, so it is written as the
/// one-turn rectangle plus its placed holes.
fn cone_band_with_holes_domain(
    shape: &Shape,
    surface: &FaceSurface,
    same_sense: bool,
    loops: &[&[OrientedEdge]],
) -> Result<Option<FaceDomain>, ReadError> {
    if !matches!(surface, FaceSurface::Cone(_)) || loops.len() < 3 {
        return Ok(None);
    }
    let mut chart = Vec::with_capacity(loops.len());
    for edges in loops {
        let Ok(points) = chart_loop(shape, surface, same_sense, edges) else {
            return Ok(None);
        };
        if points.len() < 3 {
            return Ok(None);
        }
        chart.push(points);
    }
    let orientation = if same_sense { 1.0 } else { -1.0 };
    let mut latitudes: Vec<(f64, f64)> = Vec::new();
    let mut holes: Vec<Vec<(f64, f64)>> = Vec::new();
    for points in &chart {
        if let Some(level) = latitude_level(points) {
            latitudes.push((level, latitude_side(points, same_sense)));
        } else if signed_area(points) * orientation < 0.0 {
            holes.push(points.clone());
        } else {
            return Ok(None);
        }
    }
    if latitudes.len() != 2 || holes.is_empty() {
        return Ok(None);
    }
    let below: Vec<f64> = latitudes
        .iter()
        .filter(|(_, side)| *side > 0.0)
        .map(|(level, _)| *level)
        .collect();
    let above: Vec<f64> = latitudes
        .iter()
        .filter(|(_, side)| *side < 0.0)
        .map(|(level, _)| *level)
        .collect();
    let (v0, v1) = match (below.as_slice(), above.as_slice()) {
        ([v0], [v1]) => (*v0, *v1),
        _ => return Ok(None),
    };
    if v1 <= v0 + 1e-9 {
        return Ok(None);
    }
    let tolerance = 1e-7 * (1.0 + v0.abs().max(v1.abs()));
    for hole in &holes {
        let (low, high) = chart_range(hole, |point| point.1);
        if !low.is_finite() || !high.is_finite() || low < v0 - tolerance || high > v1 + tolerance {
            return Ok(None);
        }
    }
    let Some(ChartBand {
        outline,
        holes: shifted,
    }) = band_with_holes(v0, v1, &holes)
    else {
        return Err(ReadError::Unsupported(
            "a cone face has holes that cover its whole turn, so no chart cut between them exists"
                .to_string(),
        ));
    };
    let mut domain_loops = Vec::with_capacity(1 + shifted.len());
    domain_loops.push(outline);
    for mut hole in shifted {
        if signed_area(&hole) > 0.0 {
            hole.reverse();
        }
        domain_loops.push(hole);
    }
    Ok(Some(FaceDomain::Trimmed {
        loops: domain_loops,
    }))
}

/// The domain of a sphere face bounded by latitude circles and other loops:
/// either a strip between a winding loop's graph and one latitude circle (a
/// ball slotted through the pole and fused to a stem), or a pole cap / band
/// between latitude circles with tilted holes cut through it.
fn sphere_latitude_domain(
    shape: &Shape,
    surface: &FaceSurface,
    same_sense: bool,
    loops: &[&[OrientedEdge]],
) -> Result<Option<FaceDomain>, ReadError> {
    if !matches!(surface, FaceSurface::Sphere(_)) || loops.len() < 2 {
        return Ok(None);
    }
    let mut chart = Vec::with_capacity(loops.len());
    for edges in loops {
        let stripped = kern_topo::without_seam_pairs(edges);
        let source: &[OrientedEdge] = if !stripped.is_empty()
            && stripped.len() != edges.len()
            && kern_topo::wire_closes(shape, &stripped)
        {
            &stripped
        } else {
            edges
        };
        let Ok(points) = chart_loop(shape, surface, same_sense, source) else {
            return Ok(None);
        };
        if points.len() < 3 {
            return Ok(None);
        }
        chart.push(points);
    }
    let orientation = if same_sense { 1.0 } else { -1.0 };
    let mut latitudes: Vec<(f64, f64)> = Vec::new();
    let mut windings: Vec<&[(f64, f64)]> = Vec::new();
    let mut holes: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut outers = 0usize;
    for points in &chart {
        if let Some(level) = latitude_level(points) {
            latitudes.push((level, latitude_side(points, same_sense)));
        } else if kern_topo::loop_winds(points) {
            windings.push(points.as_slice());
        } else if signed_area(points) * orientation < 0.0 {
            holes.push(points.clone());
        } else {
            outers += 1;
        }
    }
    if windings.len() == 1 && latitudes.len() == 1 && holes.is_empty() && outers == 0 {
        let points = windings[0];
        if points
            .iter()
            .any(|point| !point.0.is_finite() || !point.1.is_finite())
        {
            return Ok(None);
        }
        if points
            .iter()
            .any(|point| point.1.abs() >= std::f64::consts::FRAC_PI_2 - 1e-9)
        {
            return Ok(None);
        }
        let v_cap = latitudes[0].0;
        let (low, high) = chart_range(points, |point| point.1);
        if !(v_cap < low || v_cap > high) {
            return Ok(None);
        }
        let start_u = points[0].0;
        let start_v = points[0].1;
        let turn = ((points[points.len() - 1].0 - start_u) / TAU).round();
        if turn.abs() != 1.0 {
            return Ok(None);
        }
        let end_u = start_u + turn * TAU;
        // `chart_loop` leaves out the closing sample of the wire; the strip
        // needs the graph to end exactly one turn from where it started, as
        // the boolean's own loop polygon does, so the seam sides are vertical
        // and one full turn apart.
        let mut strip = points.to_vec();
        if !near_chart(strip[strip.len() - 1], (end_u, start_v)) {
            strip.push((end_u, start_v));
        }
        strip.push((end_u, v_cap));
        strip.push((start_u, v_cap));
        if !strip
            .iter()
            .all(|point| point.0.is_finite() && point.1.is_finite())
        {
            return Ok(None);
        }
        if signed_area(&strip) < 0.0 {
            strip.reverse();
        }
        return Ok(Some(FaceDomain::Trimmed { loops: vec![strip] }));
    }
    if !windings.is_empty() || outers > 0 || latitudes.is_empty() || holes.is_empty() {
        return Ok(None);
    }
    latitudes.sort_by(|a, b| a.0.total_cmp(&b.0));
    for pair in latitudes.windows(2) {
        if (pair[1].0 - pair[0].0).abs() <= 1e-9 * (1.0 + pair[0].0.abs()) {
            return Ok(None);
        }
    }
    let mut stops: Vec<f64> = Vec::with_capacity(latitudes.len() + 2);
    stops.push(-std::f64::consts::FRAC_PI_2);
    stops.extend(latitudes.iter().map(|&(level, _)| level));
    stops.push(std::f64::consts::FRAC_PI_2);
    let mut material_strips: Vec<usize> = Vec::new();
    for (index, &(_, side)) in latitudes.iter().enumerate() {
        let strip = if side > 0.0 { index + 1 } else { index };
        if !material_strips.contains(&strip) {
            material_strips.push(strip);
        }
    }
    if material_strips.len() != 1 {
        return Ok(None);
    }
    let strip = material_strips[0];
    let low = stops[strip];
    let high = stops[strip + 1];
    if high - low <= 1e-9 {
        return Ok(None);
    }
    let tolerance = 1e-7 * (1.0 + low.abs().max(high.abs()));
    for hole in &holes {
        let (hole_low, hole_high) = chart_range(hole, |point| point.1);
        if !hole_low.is_finite()
            || !hole_high.is_finite()
            || hole_low < low - tolerance
            || hole_high > high + tolerance
        {
            return Ok(None);
        }
    }
    let Some(ChartBand {
        outline,
        holes: shifted,
    }) = band_with_holes(low, high, &holes)
    else {
        return Err(ReadError::Unsupported(
            "a sphere face has holes that cover its whole turn, so no chart cut between them exists"
                .to_string(),
        ));
    };
    let mut domain_loops = Vec::with_capacity(1 + shifted.len());
    domain_loops.push(outline);
    for mut hole in shifted {
        if signed_area(&hole) > 0.0 {
            hole.reverse();
        }
        domain_loops.push(hole);
    }
    Ok(Some(FaceDomain::Trimmed {
        loops: domain_loops,
    }))
}

/// A B-spline face whose boundary is an axis-aligned rectangle in the
/// surface's own chart, or `None` when the wire traces a curved trim.
fn bspline_rectangle_domain(
    shape: &Shape,
    surface: &FaceSurface,
    same_sense: bool,
    edges: &[OrientedEdge],
) -> Result<Option<FaceDomain>, ReadError> {
    let FaceSurface::BSpline(spline) = surface else {
        return Ok(None);
    };
    let Ok(points) = chart_loop(shape, surface, same_sense, edges) else {
        return Ok(None);
    };
    if points.len() < 4 {
        return Ok(None);
    }
    let (mut u0, mut u1) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut v0, mut v1) = (f64::INFINITY, f64::NEG_INFINITY);
    for &(u, v) in &points {
        if !u.is_finite() || !v.is_finite() {
            return Ok(None);
        }
        u0 = u0.min(u);
        u1 = u1.max(u);
        v0 = v0.min(v);
        v1 = v1.max(v);
    }
    let span = (u1 - u0).max(v1 - v0);
    if !span.is_finite() || span <= 0.0 || !(u1 > u0 && v1 > v0) {
        return Ok(None);
    }
    // The projection of a boundary curve onto an approximating B-spline
    // surface can wobble by a small fraction of the patch size (a hub fillet's
    // circular edge versus its degree-6 Bezier profile wobbles about 1e-6 of
    // the span). A true curved trim leaves the box by a large part of the
    // span, not by this margin.
    let detect = 1e-5 * span;
    let on_side = |u: f64, v: f64| {
        (u - u0).abs() <= detect
            || (u - u1).abs() <= detect
            || (v - v0).abs() <= detect
            || (v - v1).abs() <= detect
    };
    if !points.iter().all(|&(u, v)| on_side(u, v)) {
        return Ok(None);
    }
    for (corner_u, corner_v) in [(u0, v0), (u0, v1), (u1, v0), (u1, v1)] {
        if !points
            .iter()
            .any(|&(u, v)| (u - corner_u).abs() <= detect && (v - corner_v).abs() <= detect)
        {
            return Ok(None);
        }
    }
    // Snap a bound that is a surface knot or domain end to its exact value.
    // The detection tolerance above allows for a profile whose boundary
    // circles are only approximated by the surface; snapping stays strict so
    // a genuine trim near a knot is not moved.
    let snap = 1e-9 * span;
    let snap_to = |value: f64, knots: &[f64]| {
        let mut best = value;
        let mut best_distance = snap;
        for &knot in knots {
            let distance = (value - knot).abs();
            if distance <= best_distance {
                best = knot;
                best_distance = distance;
            }
        }
        best
    };
    let (domain_u0, domain_u1) = spline.domain_u();
    let (domain_v0, domain_v1) = spline.domain_v();
    let u0 = snap_to(u0, spline.expanded_knots_u()).clamp(domain_u0, domain_u1);
    let u1 = snap_to(u1, spline.expanded_knots_u()).clamp(domain_u0, domain_u1);
    let v0 = snap_to(v0, spline.expanded_knots_v()).clamp(domain_v0, domain_v1);
    let v1 = snap_to(v1, spline.expanded_knots_v()).clamp(domain_v0, domain_v1);
    if !(u1 > u0 && v1 > v0) {
        return Ok(None);
    }
    Ok(Some(FaceDomain::Rectangle { u0, u1, v0, v1 }))
}

/// The face's wires in its chart, outer first and counter-clockwise, holes
/// clockwise and moved by whole turns into the outer loop's window.
fn chart_loops(shape: &Shape, face_id: FaceId) -> Result<FaceDomain, ReadError> {
    let face = shape.face(face_id);
    let mut loops = Vec::with_capacity(face.wires.len());
    let mut outer_index = None;
    for wire in &face.wires {
        if let WireKind::Edges(edges) = &wire.kind {
            let points = chart_loop(shape, &face.surface, face.same_sense, edges)?;
            if points.len() >= 3 {
                if wire.outer {
                    outer_index = Some(loops.len());
                }
                loops.push(points);
            }
        }
    }
    if loops.is_empty() {
        return Err(ReadError::Shape(kern_topo::ShapeError::BadFaceDomain {
            face: face_id,
        }));
    }
    // A torus strip between two loops that each wind one whole turn about the
    // same chart angle (a plane cutting a handle, a grip notch in a fillet
    // band) is not a flat chart region: each loop is a sliver at the seam.
    // Joining the two graphs at the seam turns the band into a ribbon polygon
    // the rest of the kernel can read.
    if matches!(
        face.surface,
        FaceSurface::Torus(_) | FaceSurface::Cylinder(_)
    ) {
        let strip = match face.surface {
            FaceSurface::Torus(_) => kern_topo::torus_strip(&loops, face.same_sense),
            _ => kern_topo::periodic_u_strip(&loops, face.same_sense),
        };
        if let Some((ribbon, between)) = strip {
            return Ok(if between {
                FaceDomain::Trimmed {
                    loops: vec![ribbon],
                }
            } else {
                FaceDomain::Complement {
                    loops: vec![ribbon],
                }
            });
        }
    }
    // On a sphere or torus, loops that all keep the face outside them (each
    // runs with the face on its right in the chart, or on its left for a
    // reversed face) remove pieces from the whole surface.
    if matches!(face.surface, FaceSurface::Sphere(_) | FaceSurface::Torus(_)) {
        let side = if face.same_sense { 1.0 } else { -1.0 };
        if loops.iter().all(|points| side * signed_area(points) < 0.0) {
            return Ok(FaceDomain::Complement { loops });
        }
    }
    let outer_index = outer_index.unwrap_or(0);
    loops.swap(0, outer_index);
    if signed_area(&loops[0]) < 0.0 {
        loops[0].reverse();
    }
    for hole in loops.iter_mut().skip(1) {
        if signed_area(hole) > 0.0 {
            hole.reverse();
        }
    }
    let (u_periodic, v_periodic) = periodic(&face.surface);
    let range = |points: &[(f64, f64)], pick: fn(&(f64, f64)) -> f64| {
        points
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(pick(p)), hi.max(pick(p)))
            })
    };
    let (outer_u, outer_v) = (range(&loops[0], |p| p.0), range(&loops[0], |p| p.1));
    for hole in loops.iter_mut().skip(1) {
        let mut shift = (0.0, 0.0);
        if u_periodic {
            let (lo, hi) = range(hole, |p| p.0);
            shift.0 = whole_turns_into(lo, hi, outer_u);
        }
        if v_periodic {
            let (lo, hi) = range(hole, |p| p.1);
            shift.1 = whole_turns_into(lo, hi, outer_v);
        }
        for point in hole.iter_mut() {
            point.0 += shift.0;
            point.1 += shift.1;
        }
    }
    Ok(FaceDomain::Trimmed { loops })
}

/// The multiple of `2 pi` that moves `[lo, hi]` inside `window`, or nearest
/// its middle when it does not fit.
fn whole_turns_into(lo: f64, hi: f64, window: (f64, f64)) -> f64 {
    (-3..=3)
        .map(|turns| f64::from(turns) * TAU)
        .find(|shift| lo + shift >= window.0 - 1e-9 && hi + shift <= window.1 + 1e-9)
        .unwrap_or_else(|| (0.5 * (window.0 + window.1 - lo - hi) / TAU).round() * TAU)
}

/// Whether every point of a face's region on a folded torus is on the near
/// sheet, where the chart is the ordinary torus. The region of a trim lies
/// within its loops' `v` range (a linear function takes its extremes at a
/// polygon's vertices), so checking the loop points is enough; the whole chart
/// and its complement always include the far sheet.
fn folded_torus_face(domain: &FaceDomain, major: f64, minor: f64) -> bool {
    let tolerance = 1e-9 * (1.0 + major + minor);
    let near = |v: f64| major + minor * v.cos() > tolerance;
    match domain {
        FaceDomain::Trimmed { loops } => loops
            .iter()
            .all(|points| points.iter().all(|&(_, v)| near(v))),
        _ => false,
    }
}

/// `point` turned by `angle` about the line through `origin` along the unit
/// `axis`, in the direction the axis points.
fn revolve(point: Vec3, origin: Vec3, axis: Vec3, angle: f64) -> Vec3 {
    let offset = point - origin;
    let (sin, cos) = angle.sin_cos();
    origin + offset * cos + axis.cross(offset) * sin + axis * (axis.dot(offset) * (1.0 - cos))
}

/// The increasing parameter of `point` on a circle.
fn angle_on_circle(circle: &Circle, point: Vec3) -> f64 {
    let frame = circle.frame();
    let offset = point - frame.origin();
    offset.dot(frame.y()).atan2(offset.dot(frame.x()))
}

/// A STEP surface or curve name in words a caller can act on.
fn surface_plain_name(name: &str) -> &'static str {
    match name {
        "SURFACE_OF_LINEAR_EXTRUSION" => "an extruded (linear sweep) surface",
        "SURFACE_OF_REVOLUTION" => "a surface of revolution",
        "B_SPLINE_SURFACE" | "B_SPLINE_SURFACE_WITH_KNOTS" => {
            "a B-spline surface, which a loft or a profile swept along a path is \
             written as, and this reader does not cover it"
        }
        "BEZIER_SURFACE" => "a Bezier surface",
        "RATIONAL_B_SPLINE_SURFACE" => "a rational B-spline surface",
        "ELLIPSE" => "an elliptical curve",
        "B_SPLINE_CURVE" | "B_SPLINE_CURVE_WITH_KNOTS" => "a B-spline curve",
        "RATIONAL_B_SPLINE_CURVE" => "a rational B-spline curve",
        "PARABOLA" => "a parabolic curve",
        "HYPERBOLA" => "a hyperbolic curve",
        "LINE" => "a line",
        _ => "a surface this build does not represent",
    }
}

/// The increasing parameter of `point` on an ellipse.
fn angle_on_ellipse(ellipse: &Ellipse, point: Vec3) -> f64 {
    let frame = ellipse.frame();
    let (major, minor) = ellipse.radii();
    let offset = point - frame.origin();
    let x = offset.dot(frame.x()) / major;
    let y = offset.dot(frame.y()) / minor;
    y.atan2(x)
}

/// The increasing parameter of `point` on a hyperbola.
///
/// A STEP hyperbola is one branch, so a point left of the vertex is not on the
/// curve and is refused instead of being put on the other branch.
fn hyperbola_parameter(hyperbola: &Hyperbola, point: Vec3) -> Result<f64, ReadError> {
    let frame = hyperbola.frame();
    let (major, minor) = hyperbola.radii();
    let offset = point - frame.origin();
    let x = offset.dot(frame.x());
    let y = offset.dot(frame.y());
    let reach = 1e-9 * (1.0 + point.norm().max(major));
    if minor <= reach || x <= major - reach {
        return Err(ReadError::Parse(
            "a hyperbola edge's vertex is not on the hyperbola's branch".to_string(),
        ));
    }
    let parameter = (y / minor).asinh();
    let on_curve = hyperbola.point(parameter)?;
    if on_curve.distance(point) > bspline_vertex_tolerance(point, point) {
        return Err(ReadError::Parse(
            "a hyperbola edge's vertex is not on the hyperbola".to_string(),
        ));
    }
    Ok(parameter)
}

/// The increasing parameter of `point` on a parabola.
fn parabola_parameter(parabola: &Parabola, point: Vec3) -> Result<f64, ReadError> {
    let frame = parabola.frame();
    let offset = point - frame.origin();
    let parameter = offset.dot(frame.y());
    let on_curve = parabola.point(parameter)?;
    if on_curve.distance(point) > bspline_vertex_tolerance(point, point) {
        return Err(ReadError::Parse(
            "a parabola edge's vertex is not on the parabola".to_string(),
        ));
    }
    Ok(parameter)
}

/// How far a vertex may sit off a curve and still count as on it.
///
/// The gap scales with the size of the coordinates the file uses, not with a
/// fixed number: OCCT writes a B-spline and its end vertex as separately
/// rounded doubles, and on a part a few hundred millimetres across the last
/// bits of that rounding are larger than a micrometre. Some exporters coarse
/// the fit further: the plotter's wrist arm stores a B-spline whose first pole
/// sits 1.3 micrometres off its vertex on a 36 mm part, which FreeCAD reads
/// without complaint. A hundred parts per million of the part's size covers
/// that modelling tolerance and still refuses a vertex that was meant for a
/// different curve.
fn bspline_vertex_tolerance(a: Vec3, b: Vec3) -> f64 {
    let size = a.norm().max(b.norm()).max(a.distance(b));
    1e-4 * (1.0 + size)
}

/// The names of a complex record's parts, for a refusal that is never blank.
fn entity_part_names(entity: &Entity) -> String {
    let names: Vec<&str> = entity
        .parts
        .iter()
        .map(|(name, _)| name.as_str())
        .filter(|name| {
            !matches!(
                *name,
                "CURVE" | "BOUNDED_CURVE" | "GEOMETRIC_REPRESENTATION_ITEM"
            )
        })
        .collect();
    if names.is_empty() {
        "an unnamed complex record".to_string()
    } else {
        names.join(" + ")
    }
}

/// The increasing parameter distance from `from` to `to`, in `(0, 2 pi]`.
fn forward_span(from: f64, to: f64) -> Result<f64, ReadError> {
    let mut span = (to - from) % TAU;
    if span < 0.0 {
        span += TAU;
    }
    if span <= 1e-12 {
        return Err(ReadError::Parse(
            "two different vertices have the same angle on one circle".to_string(),
        ));
    }
    Ok(span)
}

/// A planar disk or annulus bounded only by full circles, with the outer one
/// first.
/// The common centre of a face's wires when each is one whole circle.
fn common_circle_center(
    shape: &Shape,
    parsed: &[(WireKind, Vec<OrientedEdge>, f64)],
) -> Option<Vec3> {
    let mut center: Option<(Vec3, f64)> = None;
    for (kind, edges, _) in parsed {
        if !matches!(kind, WireKind::Edges(_)) || edges.len() != 1 {
            return None;
        }
        let edge = shape.edge(edges[0].edge);
        let EdgeCurve::Circle(circle) = &edge.curve else {
            return None;
        };
        if (edge.last - edge.first).abs() < TAU - 1e-9 {
            return None;
        }
        let here = circle.frame().origin();
        match center {
            None => center = Some((here, circle.radius())),
            Some((first, radius)) => {
                if (here - first).norm() > 1e-9 * (1.0 + radius + circle.radius()) {
                    return None;
                }
            }
        }
    }
    center.map(|(point, _)| point)
}

fn plane_circle_domain(shape: &Shape, face: FaceId) -> Option<FaceDomain> {
    let face_data = shape.face(face);
    // The disk and annulus regions are centred on the plane's origin.
    let FaceSurface::Plane(plane) = &face_data.surface else {
        return None;
    };
    let origin = plane.frame().origin();
    let mut radii = Vec::with_capacity(face_data.wires.len());
    for wire in &face_data.wires {
        let WireKind::Edges(edges) = &wire.kind else {
            return None;
        };
        if edges.len() != 1 {
            return None;
        }
        let oriented = edges[0];
        let edge = shape.edge(oriented.edge);
        let EdgeCurve::Circle(circle) = &edge.curve else {
            return None;
        };
        if (edge.last - edge.first).abs() < TAU - 1e-9 {
            return None;
        }
        let radius = circle.radius();
        if (circle.frame().origin() - origin).norm() > 1e-9 * (1.0 + radius) {
            return None;
        }
        radii.push((wire.outer, circle.radius()));
    }
    if radii.len() == 1 {
        let (_, radius) = radii[0];
        return Some(FaceDomain::Disk { radius });
    }
    if radii.len() == 2 {
        let inner = radii.iter().find(|(outer, _)| !*outer)?.1;
        let outer = radii.iter().find(|(outer, _)| *outer)?.1;
        if inner > 0.0 && outer > inner {
            return Some(FaceDomain::Annulus { inner, outer });
        }
    }
    None
}
