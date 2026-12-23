//! A STEP AP214 reader and writer for the boundary representation.
//!
//! `read` turns a STEP file back into the same `Shape` the kernel works with;
//! `write` emits the file. The reader understands the entity subset this
//! writer produces (and the subset OCCT produces for the same shapes): the five
//! elementary surfaces, lines, circles, ellipses, B-splines, edge and vertex
//! loops, closed shells, manifold solids and solids with void shells. Anything
//! else is a named refusal.
//!
//! Ported from the entity layout of OCCT `src/STEPControl/STEPControl_Writer.cxx`,
//! `src/TopoDSToStep/TopoDSToStep_MakeManifoldSolidBrep.cxx`,
//! `src/TopoDSToStep/TopoDSToStep_MakeBrepWithVoids.cxx`,
//! `src/GeomToStep/GeomToStep_MakeSurface.cxx` and
//! `GeomToStep_MakeCurve.cxx` (tag V7_8_1). Changed for Rust on 2026-12-14:
//! text is built in one pass through an id table instead of OCCT's transient
//! shape/entity maps, and numbers are written as shortest round-trip decimals.
//!
//! The output is a `MANIFOLD_SOLID_BREP` (or a `BREP_WITH_VOIDS` around one
//! outer and any number of void shells) inside an
//! `ADVANCED_BREP_SHAPE_REPRESENTATION`, with exact planes, cylinders, cones,
//! spheres and tori, and exact lines, circles and ellipses. No surface is
//! approximated, and shared edges and vertices stay shared, so a reader
//! (OCCT, FreeCAD, any CAD program) sees a closed solid.
//!
//! The entity layout follows the shape OCCT's own STEP writer produces, which
//! is the layout its reader is most thoroughly tested against.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

mod conic;
mod reader;

pub use reader::{ReadError, read, read_shape};

use std::collections::HashMap;

use kern_math::{BSplineCurve, BSplineSurface, Circle, Frame, KnotData, Sphere, Vec3};
use kern_topo::{
    EdgeCurve, Face, FaceDomain, FaceSurface, OrientedEdge, Shape, ShapeError, WireKind,
};

/// Why a STEP file could not be written.
#[derive(Debug, Clone, PartialEq)]
pub enum StepError {
    /// There is no solid to write.
    NoSolid,
    /// The shape layer refused a value while the file was being built.
    Shape(ShapeError),
    /// A planned split piece of an edge could not be found.
    Split,
}

impl From<ShapeError> for StepError {
    fn from(error: ShapeError) -> Self {
        Self::Shape(error)
    }
}

impl std::fmt::Display for StepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSolid => write!(f, "there is no solid to write"),
            Self::Shape(error) => write!(f, "shape: {error}"),
            Self::Split => write!(f, "a planned split edge piece is missing"),
        }
    }
}

impl std::error::Error for StepError {}

/// Write `shape` as one STEP file's text.
pub fn write(shape: &Shape) -> Result<String, StepError> {
    Ok(build_model(shape)?.finish())
}

/// Why STEP text could not be streamed into a sink.
#[derive(Debug)]
pub enum StreamError {
    /// The shape could not be represented as STEP.
    Step(StepError),
    /// The sink refused the text while it was being written.
    Io(std::io::Error),
}

impl From<StepError> for StreamError {
    fn from(error: StepError) -> Self {
        Self::Step(error)
    }
}

impl From<std::io::Error> for StreamError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl std::fmt::Display for StreamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Step(error) => error.fmt(f),
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for StreamError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Step(error) => Some(error),
            Self::Io(error) => Some(error),
        }
    }
}

/// Write `shape` as one STEP file's text into `out`, returning the number of
/// bytes written. The text is byte for byte what [`write`] returns, written in
/// buffered chunks so a large file needs no second copy in memory.
pub fn write_to<W: std::io::Write>(shape: &Shape, out: &mut W) -> Result<u64, StreamError> {
    let model = build_model(shape)?;
    Ok(model.write_to(out)?)
}

/// One face split into strips along a ruled polyline B-spline surface.
struct SplitChunk {
    surface: BSplineSurface,
    edges: Vec<SplitChunkEdge>,
}

#[derive(Clone, Copy)]
enum SplitChunkEdge {
    /// One piece of a shape edge that the exporter cuts at the chunk rows.
    ShapePiece {
        edge: usize,
        piece: usize,
        forward: bool,
    },
    /// A new vertical side edge created at an interior chunk boundary.
    NewSide { side: usize, forward: bool },
}

/// Extra topology the STEP exporter adds without changing the kernel shape:
/// splits of ruled polyline faces and edges, and the high-order side curves
/// whose parameter-space images make OCCT's fixed-order mass integration
/// accurate on those strips.
#[derive(Default)]
struct SplitPlan {
    faces: HashMap<usize, Vec<SplitChunk>>,
    edge_splits: HashMap<usize, Vec<Vec3>>,
    /// New side edges, each from column 0 to column 1.
    new_sides: Vec<(Vec3, Vec3)>,
}

/// Whether `expanded` is the clamped degree-1 knot vector of a polyline with
/// one span per pole segment.
fn is_polyline_knot_vector(expanded: &[f64], poles: usize) -> bool {
    if poles < 2 {
        return false;
    }
    let distinct = distinct_knots(expanded);
    distinct.len() == poles
        && distinct[0].1 == 2
        && distinct[poles - 1].1 == 2
        && distinct[1..poles - 1].iter().all(|(_, count)| *count == 1)
}

/// Boundaries `[0, ..., n]` of chunks of spans `spans`: at most 19 spans per
/// chunk, and a span clearly longer than the median (a radial root segment,
/// for example) is a chunk of its own. Keeping long spans apart from the many
/// tiny spans keeps each chunk's Gauss nodes spread over its knot breaks.
fn split_boundaries(spans: &[f64]) -> Vec<usize> {
    const MAX_SPANS: usize = 19;
    let n = spans.len();
    if n == 0 {
        return vec![0];
    }
    let mut sorted = spans.to_vec();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[n / 2];
    let is_long = |len: f64| median > 0.0 && len > 2.0 * median;
    let mut bounds = vec![0usize];
    let mut index = 0usize;
    while index < n {
        if is_long(spans[index]) {
            index += 1;
            bounds.push(index);
            continue;
        }
        let start = index;
        let mut taken = 0usize;
        while index < n && taken < MAX_SPANS && !is_long(spans[index]) {
            index += 1;
            taken += 1;
        }
        if index > start {
            bounds.push(index);
        }
    }
    bounds
}

/// A clamped degree-1 row slice of `spline` as its own B-spline surface.
fn split_surface_chunk(
    spline: &BSplineSurface,
    start: usize,
    end: usize,
) -> Option<BSplineSurface> {
    if spline.is_rational() {
        return None;
    }
    let (degree_u, degree_v) = spline.degrees();
    let (poles_u, _) = spline.pole_counts();
    if (degree_u, degree_v) != (1, 1)
        || start >= end
        || end >= poles_u
        || !is_polyline_knot_vector(spline.expanded_knots_u(), poles_u)
        || !is_polyline_knot_vector(spline.expanded_knots_v(), spline.pole_counts().1)
    {
        return None;
    }
    let distinct_u = distinct_knots(spline.expanded_knots_u());
    let distinct_v = distinct_knots(spline.expanded_knots_v());
    let u_knots: Vec<f64> = distinct_u[start..=end]
        .iter()
        .map(|(knot, _)| *knot)
        .collect();
    if u_knots.len() < 2 {
        return None;
    }
    let mut u_mults = vec![1usize; u_knots.len()];
    u_mults[0] = 2;
    if let Some(last) = u_mults.last_mut() {
        *last = 2;
    }
    let v_knots: Vec<f64> = distinct_v.iter().map(|(knot, _)| *knot).collect();
    let v_mults: Vec<usize> = distinct_v.iter().map(|(_, count)| *count).collect();
    let poles = spline.poles()[start..=end].to_vec();
    BSplineSurface::new(
        degree_u,
        degree_v,
        poles,
        None,
        &KnotData::new(u_knots, u_mults),
        &KnotData::new(v_knots, v_mults),
    )
    .ok()
}

/// A straight segment as an exact degree-3 B-spline with 8 uniform spans.
/// Its 11 collinear poles keep the geometry a line, while the knot count makes
/// OCCT's parameter-space curve an order-61 B-spline in its GProp integration.
fn side_bspline(start: Vec3, end: Vec3) -> Result<BSplineCurve, ShapeError> {
    const POLES: usize = 11;
    let mut poles = Vec::with_capacity(POLES);
    for index in 0..POLES {
        let t = index as f64 / (POLES - 1) as f64;
        poles.push(start + (end - start) * t);
    }
    let knots = KnotData::new(
        (0..=8).map(|index| index as f64).collect(),
        vec![4, 1, 1, 1, 1, 1, 1, 1, 4],
    );
    BSplineCurve::new(3, poles, None, &knots).map_err(ShapeError::Math)
}

/// Chunks, edge split points and new sides planned for one face.
type SplitFaceParts = (Vec<SplitChunk>, Vec<(usize, Vec<Vec3>)>, Vec<(Vec3, Vec3)>);

/// Plan the split of one ruled polyline face, if it qualifies.
fn split_face_candidate(
    shape: &Shape,
    face: &Face,
    spline: &BSplineSurface,
) -> Option<SplitFaceParts> {
    if spline.is_rational() {
        return None;
    }
    let (degree_u, degree_v) = spline.degrees();
    let (poles_u, poles_v) = spline.pole_counts();
    if (degree_u, degree_v) != (1, 1)
        || poles_v != 2
        || poles_u <= 33
        || !is_polyline_knot_vector(spline.expanded_knots_u(), poles_u)
        || !is_polyline_knot_vector(spline.expanded_knots_v(), poles_v)
    {
        return None;
    }
    if face.wires.len() != 1 || !face.wires[0].outer {
        return None;
    }
    let WireKind::Edges(oriented) = &face.wires[0].kind else {
        return None;
    };
    if oriented.len() != 4 {
        return None;
    }
    let poles = spline.poles();
    let mut scale = 1.0_f64;
    for row in poles {
        for pole in row {
            scale = scale.max(pole.norm());
        }
    }
    let tol = 1e-9 * scale;
    let surface_point = |row: usize, v: f64| -> Vec3 {
        if v == 0.0 {
            poles[row][0]
        } else if v == 1.0 {
            poles[row][1]
        } else {
            poles[row][0] + (poles[row][1] - poles[row][0]) * v
        }
    };
    let solve_v = |curve_poles: &[Vec3], row_increases: bool| -> Option<f64> {
        let mut value: Option<f64> = None;
        for (index, point) in curve_poles.iter().enumerate() {
            let row = if row_increases {
                index
            } else {
                poles_u - 1 - index
            };
            let start = poles[row][0];
            let delta = poles[row][1] - start;
            let length2 = delta.dot(delta);
            if length2 <= tol * tol {
                if point.distance(start) > tol {
                    return None;
                }
                continue;
            }
            let v = (*point - start).dot(delta) / length2;
            if point.distance(start + delta * v) > tol {
                return None;
            }
            match value {
                Some(first) if (first - v).abs() > 1e-8 => return None,
                Some(_) => {}
                None => value = Some(v),
            }
        }
        value
    };
    let parse_u = |curve: &BSplineCurve, edge: &kern_topo::Edge| -> Option<(bool, f64)> {
        let curve_poles = curve.poles();
        if curve_poles.len() != poles_u {
            return None;
        }
        let mut found: Option<(bool, f64)> = None;
        for row_increases in [true, false] {
            let Some(v) = solve_v(curve_poles, row_increases) else {
                continue;
            };
            if !(-1e-8..=1.0 + 1e-8).contains(&v) {
                continue;
            }
            let start_row = if row_increases { 0 } else { poles_u - 1 };
            let end_row = poles_u - 1 - start_row;
            let edge_start = shape.vertex(edge.start).point;
            let edge_end = shape.vertex(edge.end).point;
            if edge_start.distance(surface_point(start_row, v)) <= tol
                && edge_end.distance(surface_point(end_row, v)) <= tol
            {
                if found.is_some() {
                    return None;
                }
                found = Some((!row_increases, v));
            }
        }
        found
    };

    #[derive(Clone, Copy)]
    enum WireKindInfo {
        U {
            edge_starts_last: bool,
        },
        V {
            row: usize,
            traversal_lo_to_hi: bool,
        },
    }
    struct WireItem {
        edge: usize,
        forward: bool,
        info: WireKindInfo,
    }
    #[derive(Clone, Copy)]
    enum ParsedKind {
        U { row_starts_last: bool, v: f64 },
        V { start: Vec3, end: Vec3 },
    }
    struct ParsedItem {
        edge: usize,
        forward: bool,
        kind: ParsedKind,
    }
    let mut parsed = Vec::with_capacity(4);
    for item in oriented {
        let edge = shape.edges().get(item.edge)?;
        let oriented_start = if item.forward { edge.start } else { edge.end };
        let oriented_end = if item.forward { edge.end } else { edge.start };
        let start_point = shape.vertex(oriented_start).point;
        let end_point = shape.vertex(oriented_end).point;
        let kind = match &edge.curve {
            EdgeCurve::BSpline(curve) => {
                let (first, last) = curve.domain();
                if curve.degree() != 1
                    || curve.is_rational()
                    || curve.poles().len() != poles_u
                    || (edge.first - first).abs() > 1e-9
                    || (edge.last - last).abs() > 1e-9
                {
                    return None;
                }
                let (row_starts_last, v) = parse_u(curve, edge)?;
                ParsedKind::U { row_starts_last, v }
            }
            EdgeCurve::Line(_) => ParsedKind::V {
                start: start_point,
                end: end_point,
            },
            _ => return None,
        };
        parsed.push(ParsedItem {
            edge: item.edge,
            forward: item.forward,
            kind,
        });
    }
    let mut u_params: Vec<(bool, f64)> = parsed
        .iter()
        .filter_map(|item| match item.kind {
            ParsedKind::U { row_starts_last, v } => Some((row_starts_last, v)),
            ParsedKind::V { .. } => None,
        })
        .collect();
    let v_count = parsed.len() - u_params.len();
    if u_params.len() != 2 || v_count != 2 {
        return None;
    }
    u_params.sort_by(|a, b| a.1.total_cmp(&b.1));
    let low_v = u_params[0].1;
    let high_v = u_params[1].1;
    if high_v - low_v <= 1e-9 || low_v < -1e-8 || high_v > 1.0 + 1e-8 {
        return None;
    }
    let near = |a: Vec3, b: Vec3| a.distance(b) <= tol;
    let row_traversal = |start: Vec3, end: Vec3, row: usize| -> Option<bool> {
        let low = surface_point(row, low_v);
        let high = surface_point(row, high_v);
        if near(start, low) && near(end, high) {
            Some(true)
        } else if near(start, high) && near(end, low) {
            Some(false)
        } else {
            None
        }
    };
    let mut items = Vec::with_capacity(4);
    let mut row0_traversal: Option<bool> = None;
    let mut rowlast_traversal: Option<bool> = None;
    for item in &parsed {
        let info = match item.kind {
            ParsedKind::U {
                row_starts_last, ..
            } => WireKindInfo::U {
                edge_starts_last: row_starts_last,
            },
            ParsedKind::V { start, end } => {
                let zero = row_traversal(start, end, 0);
                let last = row_traversal(start, end, poles_u - 1);
                match (zero, last) {
                    (Some(traversal), None) => {
                        if row0_traversal.replace(traversal).is_some() {
                            return None;
                        }
                        WireKindInfo::V {
                            row: 0,
                            traversal_lo_to_hi: traversal,
                        }
                    }
                    (None, Some(traversal)) => {
                        if rowlast_traversal.replace(traversal).is_some() {
                            return None;
                        }
                        WireKindInfo::V {
                            row: poles_u - 1,
                            traversal_lo_to_hi: traversal,
                        }
                    }
                    _ => return None,
                }
            }
        };
        items.push(WireItem {
            edge: item.edge,
            forward: item.forward,
            info,
        });
    }
    if row0_traversal.is_none() || rowlast_traversal.is_none() {
        return None;
    }

    let mut spans = Vec::with_capacity(poles_u - 1);
    for row in 0..poles_u - 1 {
        let mut sum = 0.0;
        for col in 0..2 {
            sum += poles[row + 1][col].distance(poles[row][col]);
        }
        let span = sum / 2.0;
        if !span.is_finite() || span < 0.0 {
            return None;
        }
        spans.push(span);
    }
    if spans.iter().all(|span| *span == 0.0) {
        return None;
    }
    let bounds = split_boundaries(&spans);
    let chunks_count = bounds.len() - 1;
    if chunks_count <= 1 {
        return None;
    }
    let boundaries: Vec<usize> = bounds[1..bounds.len() - 1].to_vec();

    let mut edge_splits = Vec::new();
    for item in &items {
        if let WireKindInfo::U { edge_starts_last } = item.info {
            let edge = shape.edges().get(item.edge)?;
            let EdgeCurve::BSpline(curve) = &edge.curve else {
                return None;
            };
            let mut points: Vec<Vec3> = boundaries
                .iter()
                .map(|&row| {
                    let index = if edge_starts_last {
                        poles_u - 1 - row
                    } else {
                        row
                    };
                    curve.poles()[index]
                })
                .collect();
            if edge_starts_last {
                points.reverse();
            }
            edge_splits.push((item.edge, points));
        }
    }
    let mut new_sides: Vec<(Vec3, Vec3)> = Vec::new();
    let mut local_side_index: HashMap<([u64; 3], [u64; 3]), usize> = HashMap::new();
    let mut row_side: HashMap<usize, usize> = HashMap::new();
    for &row in &boundaries {
        let from = surface_point(row, low_v);
        let to = surface_point(row, high_v);
        let key = (point_key(from), point_key(to));
        let index = match local_side_index.get(&key) {
            Some(&index) => index,
            None => {
                let index = new_sides.len();
                new_sides.push((from, to));
                local_side_index.insert(key, index);
                index
            }
        };
        row_side.insert(row, index);
    }

    let v_row0_traversal = items.iter().find_map(|item| match item.info {
        WireKindInfo::V {
            row: 0,
            traversal_lo_to_hi,
        } => Some(traversal_lo_to_hi),
        _ => None,
    })?;
    let v_rowlast_traversal = items.iter().find_map(|item| match item.info {
        WireKindInfo::V {
            row,
            traversal_lo_to_hi,
        } if row == poles_u - 1 => Some(traversal_lo_to_hi),
        _ => None,
    })?;

    let mut chunks = Vec::with_capacity(chunks_count);
    for (chunk_index, window) in bounds.windows(2).enumerate() {
        let start = window[0];
        let end = window[1];
        let surface = split_surface_chunk(spline, start, end)?;
        let mut edges = Vec::with_capacity(4);
        for item in &items {
            match item.info {
                WireKindInfo::U {
                    edge_starts_last, ..
                } => {
                    let piece = if edge_starts_last {
                        chunks_count - 1 - chunk_index
                    } else {
                        chunk_index
                    };
                    edges.push(SplitChunkEdge::ShapePiece {
                        edge: item.edge,
                        piece,
                        forward: item.forward,
                    });
                }
                WireKindInfo::V { row: 0, .. } => {
                    if start == 0 {
                        edges.push(SplitChunkEdge::ShapePiece {
                            edge: item.edge,
                            piece: 0,
                            forward: item.forward,
                        });
                    } else {
                        edges.push(SplitChunkEdge::NewSide {
                            side: *row_side.get(&start)?,
                            forward: v_row0_traversal,
                        });
                    }
                }
                WireKindInfo::V { row, .. } if row == poles_u - 1 => {
                    if end == poles_u - 1 {
                        edges.push(SplitChunkEdge::ShapePiece {
                            edge: item.edge,
                            piece: 0,
                            forward: item.forward,
                        });
                    } else {
                        edges.push(SplitChunkEdge::NewSide {
                            side: *row_side.get(&end)?,
                            forward: v_rowlast_traversal,
                        });
                    }
                }
                _ => return None,
            }
        }
        chunks.push(SplitChunk { surface, edges });
    }
    Some((chunks, edge_splits, new_sides))
}

fn plan_step_splits(shape: &Shape) -> SplitPlan {
    let mut plan = SplitPlan::default();
    let mut side_index: HashMap<([u64; 3], [u64; 3]), usize> = HashMap::new();
    for (face_index, face) in shape.faces().iter().enumerate() {
        let FaceSurface::BSpline(spline) = &face.surface else {
            continue;
        };
        let Some((mut chunks, edge_splits, new_sides)) = split_face_candidate(shape, face, spline)
        else {
            continue;
        };
        if edge_splits
            .iter()
            .any(|(edge, _)| plan.edge_splits.contains_key(edge))
        {
            continue;
        }
        let mut remap = Vec::with_capacity(new_sides.len());
        for (from, to) in new_sides {
            let key = (point_key(from), point_key(to));
            let index = match side_index.get(&key) {
                Some(&index) => index,
                None => {
                    let index = plan.new_sides.len();
                    plan.new_sides.push((from, to));
                    side_index.insert(key, index);
                    index
                }
            };
            remap.push(index);
        }
        for chunk in &mut chunks {
            for edge in &mut chunk.edges {
                if let SplitChunkEdge::NewSide { side, .. } = edge {
                    *side = remap[*side];
                }
            }
        }
        for (edge, points) in edge_splits {
            plan.edge_splits.insert(edge, points);
        }
        plan.faces.insert(face_index, chunks);
    }
    plan
}

/// Build the STEP entity model of `shape`.
fn build_model(shape: &Shape) -> Result<Model, StepError> {
    if shape.solids().is_empty() {
        return Err(StepError::NoSolid);
    }

    let mut model = Model::with_capacity(shape);
    let split_plan = plan_step_splits(shape);

    // ---- product and presentation header -------------------------------
    let application = model.reserve();
    let context = model.reserve();
    let definition_representation = model.reserve();
    let product_definition_shape = model.reserve();
    let product_definition = model.reserve();
    let product_formation = model.reserve();
    let product = model.reserve();
    let product_context = model.reserve();
    let definition_context = model.reserve();
    let representation = model.reserve();
    let root = placement(&mut model, Vec3::ZERO, Vec3::Z, Vec3::new(1.0, 0.0, 0.0));
    let representation_context = model.reserve();
    let length_unit = model.reserve();
    let angle_unit = model.reserve();
    let solid_angle_unit = model.reserve();
    let uncertainty = model.reserve();

    model.put_str(
        application,
        "APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2)",
    );
    model.put_str(
        context,
        "APPLICATION_CONTEXT('core data for automotive mechanical design processes')",
    );
    model.put_fmt(
        definition_representation,
        format_args!(
            "SHAPE_DEFINITION_REPRESENTATION({},{})",
            r(product_definition_shape),
            r(representation)
        ),
    );
    model.put_fmt(
        product_definition_shape,
        format_args!("PRODUCT_DEFINITION_SHAPE('','',{})", r(product_definition)),
    );
    model.put_fmt(
        product_definition,
        format_args!(
            "PRODUCT_DEFINITION('design','',{}, {})",
            r(product_formation),
            r(definition_context)
        ),
    );
    model.put_fmt(
        product_formation,
        format_args!("PRODUCT_DEFINITION_FORMATION('','',{})", r(product)),
    );
    model.put_fmt(
        product,
        format_args!("PRODUCT('kern','kern','',({}))", r(product_context)),
    );
    model.put_fmt(
        product_context,
        format_args!("PRODUCT_CONTEXT('',{},'mechanical')", r(context)),
    );
    model.put_fmt(
        definition_context,
        format_args!(
            "PRODUCT_DEFINITION_CONTEXT('part definition',{},'design')",
            r(context)
        ),
    );
    model.put_fmt(
        representation_context,
        format_args!(
            "( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT(({})) \
             GLOBAL_UNIT_ASSIGNED_CONTEXT(({},{},{})) REPRESENTATION_CONTEXT('Context #1',\
             '3D Context with UNIT and UNCERTAINTY') )",
            r(uncertainty),
            r(length_unit),
            r(angle_unit),
            r(solid_angle_unit)
        ),
    );
    model.put_str(
        length_unit,
        "( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) )",
    );
    model.put_str(
        angle_unit,
        "( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) )",
    );
    model.put_str(
        solid_angle_unit,
        "( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() )",
    );
    model.put_fmt(
        uncertainty,
        format_args!(
            "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),{},\
             'distance_accuracy_value','confusion accuracy')",
            r(length_unit)
        ),
    );

    // ---- shared geometry ------------------------------------------------
    let mut vertices = Vec::with_capacity(shape.vertices().len());
    for vertex in shape.vertices() {
        vertices.push(vertex_point(&mut model, vertex.point));
    }
    let mut split_vertices: HashMap<[u64; 3], usize> = HashMap::new();

    // A full turn of a circle on a sphere has an exact image in the sphere's
    // own parameters only when it is a circle of latitude (a horizontal chart
    // line) or a meridian-type great circle (a vertical chart line). Any other
    // full circle winds once through the whole `u` range, so the STEP reader
    // must cut it at the `u` seam and rebuild the parameter-space curve from
    // the 3D circle, end to end; the two ends miss by a sliver and the face
    // comes back short along the hole (on the valve body the sphere face lost
    // 0.03 mm^2 of area and the solid 0.225 mm^3, a NEAR-MISS at 2.1e-06
    // relative). Writing such an edge as the interpolating spline of its own
    // exact circle lets the reader project a curve it handles to the accuracy the
    // file declares; the samples lie on the circle to rounding, so the edge
    // itself is still exact. An open arc keeps real vertices at both ends,
    // which the reader projects without a seam, so it stays a `CIRCLE`; so do
    // latitude and meridian circles, whose chart images are straight lines.
    let written_spheres: Vec<Option<Sphere>> = shape
        .faces()
        .iter()
        .map(|face| match &face.surface {
            FaceSurface::Sphere(sphere) => Some(written_sphere(shape, face, sphere)),
            _ => None,
        })
        .collect();
    let mut spherical: HashMap<usize, Vec<&Sphere>> = HashMap::new();
    let mut edge_faces: HashMap<usize, Vec<usize>> = HashMap::new();
    for (face_index, face) in shape.faces().iter().enumerate() {
        if let Some(sphere) = &written_spheres[face_index] {
            for wire in &face.wires {
                if let WireKind::Edges(oriented) = &wire.kind {
                    for item in oriented {
                        spherical.entry(item.edge).or_default().push(sphere);
                    }
                }
            }
        }
        for wire in &face.wires {
            if let WireKind::Edges(oriented) = &wire.kind {
                for item in oriented {
                    let faces = edge_faces.entry(item.edge).or_default();
                    if !faces.contains(&face_index) {
                        faces.push(face_index);
                    }
                }
            }
        }
    }

    enum WrittenEdge {
        One(usize),
        Two { first: usize, second: usize },
        Many(Vec<usize>),
    }

    let mut edges: Vec<WrittenEdge> = Vec::with_capacity(shape.edges().len());
    for (index, edge) in shape.edges().iter().enumerate() {
        let recovered = match &edge.curve {
            EdgeCurve::BSpline(_) => edge_faces
                .get(&index)
                .and_then(|faces| recover_conic(shape, edge, faces)),
            _ => None,
        };
        let split = match (&recovered, &edge.curve) {
            (Some(conic), _) => {
                let start = shape.vertex(edge.start).point;
                let end = shape.vertex(edge.end).point;
                conic
                    .open_range(start, end)
                    .and_then(|(first, last)| conic.split_point(first, last))
            }
            (None, EdgeCurve::Hyperbola(hyperbola)) => {
                let (major, minor) = hyperbola.radii();
                let conic = conic::StepConic::Hyperbola {
                    frame: *hyperbola.frame(),
                    major,
                    minor,
                };
                conic.split_point(edge.first, edge.last)
            }
            (None, EdgeCurve::Parabola(parabola)) => {
                let conic = conic::StepConic::Parabola {
                    frame: *parabola.frame(),
                    focal: parabola.focal(),
                };
                conic.split_point(edge.first, edge.last)
            }
            _ => None,
        };
        let curve = if let Some(conic) = recovered {
            write_conic(&mut model, &conic)
        } else {
            match &edge.curve {
                EdgeCurve::Line(line) => {
                    let origin = point(&mut model, line.origin());
                    let axis = direction(&mut model, line.direction());
                    let vector = model.add_fmt(format_args!("VECTOR('',{},1.)", r(axis)));
                    model.add_fmt(format_args!("LINE('',{}, {})", r(origin), r(vector)))
                }
                EdgeCurve::Circle(circle) => match spherical.get(&index) {
                    Some(spheres)
                        if full_turn(edge.first, edge.last)
                            && spheres.iter().any(|sphere| {
                                !latitude_of(circle, sphere) && !meridian_of(circle, sphere)
                            }) =>
                    {
                        bspline_curve(&mut model, &circle_spline(circle, edge.first, edge.last)?)
                    }
                    _ => circle_curve(&mut model, circle),
                },
                EdgeCurve::BSpline(curve) => bspline_curve(&mut model, curve),
                EdgeCurve::Ellipse(ellipse) => {
                    let frame = ellipse.frame();
                    let placement = placement(&mut model, frame.origin(), frame.z(), frame.x());
                    let (major, minor) = ellipse.radii();
                    model.add_fmt(format_args!(
                        "ELLIPSE('',{},{},{})",
                        r(placement),
                        real(major),
                        real(minor)
                    ))
                }
                EdgeCurve::Hyperbola(hyperbola) => {
                    let frame = hyperbola.frame();
                    let placement = placement(&mut model, frame.origin(), frame.z(), frame.x());
                    let (major, minor) = hyperbola.radii();
                    model.add_fmt(format_args!(
                        "HYPERBOLA('',{},{},{})",
                        r(placement),
                        real(major),
                        real(minor)
                    ))
                }
                EdgeCurve::Parabola(parabola) => {
                    let frame = parabola.frame();
                    let placement = placement(&mut model, frame.origin(), frame.z(), frame.x());
                    model.add_fmt(format_args!(
                        "PARABOLA('',{},{})",
                        r(placement),
                        real(parabola.focal())
                    ))
                }
            }
        };
        // A full turn of an ellipse on a cylinder winds once through the
        // cylinder's periodic parameter space, and OCCT's STEP reader
        // approximates its projected p-curve across the surface seam. On a
        // swept handle that cost the two end ellipse edges 1.9e-6 of the
        // volume. Cutting each full ellipse into four open quarter arcs keeps
        // the exact same ELLIPSE curve, gives the reader real end vertices and
        // keeps each piece well inside the file's accuracy.
        //
        let mut split_points: Vec<Vec3> = if split.is_some() {
            split.into_iter().collect()
        } else if matches!(&edge.curve, EdgeCurve::Ellipse(_)) && full_turn(edge.first, edge.last) {
            (1..4)
                .map(|piece| {
                    let t = edge.first + (edge.last - edge.first) * f64::from(piece) / 4.0;
                    edge.curve.point(t).map_err(ShapeError::Math)
                })
                .collect::<Result<_, _>>()?
        } else {
            Vec::new()
        };
        if split_points.is_empty() {
            if let Some(planned) = split_plan.edge_splits.get(&index) {
                split_points.extend(planned.iter().copied());
            }
        }
        let written = if split_points.is_empty() {
            WrittenEdge::One(model.add_fmt(format_args!(
                "EDGE_CURVE('',{},{},{},.T.)",
                r(vertices[edge.start]),
                r(vertices[edge.end]),
                r(curve)
            )))
        } else if split_points.len() == 1 {
            let mid = vertex_from_point(&mut model, &mut split_vertices, split_points[0]);
            let first = model.add_fmt(format_args!(
                "EDGE_CURVE('',{},{},{},.T.)",
                r(vertices[edge.start]),
                r(mid),
                r(curve)
            ));
            let second = model.add_fmt(format_args!(
                "EDGE_CURVE('',{},{},{},.T.)",
                r(mid),
                r(vertices[edge.end]),
                r(curve)
            ));
            WrittenEdge::Two { first, second }
        } else {
            let mut pieces = Vec::with_capacity(split_points.len() + 1);
            let mut from = vertices[edge.start];
            for split_point in split_points {
                let to = vertex_from_point(&mut model, &mut split_vertices, split_point);
                pieces.push(model.add_fmt(format_args!(
                    "EDGE_CURVE('',{},{},{},.T.)",
                    r(from),
                    r(to),
                    r(curve)
                )));
                from = to;
            }
            pieces.push(model.add_fmt(format_args!(
                "EDGE_CURVE('',{},{},{},.T.)",
                r(from),
                r(vertices[edge.end]),
                r(curve)
            )));
            WrittenEdge::Many(pieces)
        };
        edges.push(written);
    }
    let mut new_side_ids = Vec::with_capacity(split_plan.new_sides.len());
    for &(from, to) in &split_plan.new_sides {
        let start = vertex_from_point(&mut model, &mut split_vertices, from);
        let end = vertex_from_point(&mut model, &mut split_vertices, to);
        let spline = side_bspline(from, to)?;
        let curve = bspline_curve(&mut model, &spline);
        new_side_ids.push(model.add_fmt(format_args!(
            "EDGE_CURVE('',{},{},{},.T.)",
            r(start),
            r(end),
            r(curve)
        )));
    }

    let mut faces: Vec<Vec<usize>> = Vec::with_capacity(shape.faces().len());
    for (face_index, face) in shape.faces().iter().enumerate() {
        if let Some(chunks) = split_plan.faces.get(&face_index) {
            let sense = if face.same_sense { ".T." } else { ".F." };
            let mut face_ids = Vec::with_capacity(chunks.len());
            for chunk in chunks {
                let surface = raw_bspline_surface(&mut model, &chunk.surface);
                let mut items = Vec::with_capacity(chunk.edges.len());
                for edge in &chunk.edges {
                    match *edge {
                        SplitChunkEdge::ShapePiece {
                            edge,
                            piece,
                            forward,
                        } => {
                            let id = match &edges[edge] {
                                WrittenEdge::One(only) => {
                                    if piece != 0 {
                                        return Err(StepError::Split);
                                    }
                                    *only
                                }
                                WrittenEdge::Two { first, second } => match piece {
                                    0 => *first,
                                    1 => *second,
                                    _ => return Err(StepError::Split),
                                },
                                WrittenEdge::Many(pieces) => {
                                    *pieces.get(piece).ok_or(StepError::Split)?
                                }
                            };
                            let flag = if forward { ".T." } else { ".F." };
                            items.push(model.add_fmt(format_args!(
                                "ORIENTED_EDGE('',*,*,{}, {})",
                                r(id),
                                flag
                            )));
                        }
                        SplitChunkEdge::NewSide { side, forward } => {
                            let id = *new_side_ids.get(side).ok_or(StepError::Split)?;
                            let flag = if forward { ".T." } else { ".F." };
                            items.push(model.add_fmt(format_args!(
                                "ORIENTED_EDGE('',*,*,{}, {})",
                                r(id),
                                flag
                            )));
                        }
                    }
                }
                let loop_id = model.add_fmt(format_args!("EDGE_LOOP('',({}))", join(&items)));
                let bound = model.add_fmt(format_args!("FACE_BOUND('',{}, .T.)", r(loop_id)));
                face_ids.push(model.add_fmt(format_args!(
                    "ADVANCED_FACE('',({}),{}, {})",
                    r(bound),
                    r(surface),
                    sense
                )));
            }
            faces.push(face_ids);
            continue;
        }
        let surface = match &written_spheres[face_index] {
            Some(sphere) => {
                let frame = sphere.frame();
                let placement = placement(&mut model, frame.origin(), frame.z(), frame.x());
                model.add_fmt(format_args!(
                    "SPHERICAL_SURFACE('',{},{})",
                    r(placement),
                    real(sphere.radius())
                ))
            }
            None => surface(&mut model, &face.surface)?,
        };
        let mut bounds = Vec::with_capacity(face.wires.len());
        for wire in &face.wires {
            let loop_id = match &wire.kind {
                WireKind::Vertex(vertex) => {
                    model.add_fmt(format_args!("VERTEX_LOOP('',{})", r(vertices[*vertex])))
                }
                WireKind::Edges(oriented) => {
                    // A reader has to choose a side of a closed loop on a
                    // closed surface. OCCT's files make that choice with a
                    // seam that starts the wire at the sphere's parameter seam
                    // and walks back along it; its reader follows that. The
                    // booleans store only the removed loop, so add the seam
                    // here. It is an out-and-back spike, used by this one face.
                    let seam = match (
                        &face.domain,
                        written_spheres[face_index].as_ref(),
                        face.wires.len(),
                    ) {
                        (FaceDomain::Complement { .. }, Some(sphere), 1)
                            if wire.outer && !has_doubled_edge(oriented) =>
                        {
                            seam_for(shape, sphere, oriented)
                        }
                        _ => None,
                    };
                    let mut items = Vec::with_capacity(oriented.len() + 2);
                    let seam_edge = seam.as_ref().map(|seam| {
                        let pole = point(&mut model, seam.pole);
                        let pole = model.add_fmt(format_args!("VERTEX_POINT('',{})", r(pole)));
                        let curve = circle_curve(&mut model, &seam.circle);
                        model.add_fmt(format_args!(
                            "EDGE_CURVE('',{},{},{},.T.)",
                            r(pole),
                            r(vertices[seam.vertex]),
                            r(curve)
                        ))
                    });
                    if let Some(edge) = seam_edge {
                        items.push(
                            model.add_fmt(format_args!("ORIENTED_EDGE('',*,*,{}, .T.)", r(edge))),
                        );
                    }
                    let start = seam.as_ref().map_or(0, |seam| seam.rotate);
                    for offset in 0..oriented.len() {
                        let item = &oriented[(start + offset) % oriented.len()];
                        let flag = if item.forward { ".T." } else { ".F." };
                        match &edges[item.edge] {
                            WrittenEdge::One(edge) => {
                                items.push(model.add_fmt(format_args!(
                                    "ORIENTED_EDGE('',*,*,{}, {})",
                                    r(*edge),
                                    flag
                                )));
                            }
                            WrittenEdge::Two { first, second } if item.forward => {
                                items.push(model.add_fmt(format_args!(
                                    "ORIENTED_EDGE('',*,*,{}, .T.)",
                                    r(*first)
                                )));
                                items.push(model.add_fmt(format_args!(
                                    "ORIENTED_EDGE('',*,*,{}, .T.)",
                                    r(*second)
                                )));
                            }
                            WrittenEdge::Two { first, second } => {
                                items.push(model.add_fmt(format_args!(
                                    "ORIENTED_EDGE('',*,*,{}, .F.)",
                                    r(*second)
                                )));
                                items.push(model.add_fmt(format_args!(
                                    "ORIENTED_EDGE('',*,*,{}, .F.)",
                                    r(*first)
                                )));
                            }
                            WrittenEdge::Many(pieces) if item.forward => {
                                for piece in pieces {
                                    items.push(model.add_fmt(format_args!(
                                        "ORIENTED_EDGE('',*,*,{}, .T.)",
                                        r(*piece)
                                    )));
                                }
                            }
                            WrittenEdge::Many(pieces) => {
                                for piece in pieces.iter().rev() {
                                    items.push(model.add_fmt(format_args!(
                                        "ORIENTED_EDGE('',*,*,{}, .F.)",
                                        r(*piece)
                                    )));
                                }
                            }
                        }
                    }
                    if let Some(edge) = seam_edge {
                        items.push(
                            model.add_fmt(format_args!("ORIENTED_EDGE('',*,*,{}, .F.)", r(edge))),
                        );
                    }
                    model.add_fmt(format_args!("EDGE_LOOP('',({}))", join(&items)))
                }
            };
            bounds.push(model.add_fmt(format_args!("FACE_BOUND('',{}, .T.)", r(loop_id))));
        }
        let sense = if face.same_sense { ".T." } else { ".F." };
        let face = model.add_fmt(format_args!(
            "ADVANCED_FACE('',({}),{}, {})",
            join(&bounds),
            r(surface),
            sense
        ));
        faces.push(vec![face]);
    }

    // ---- solids ----------------------------------------------------------
    let mut solids = Vec::with_capacity(shape.solids().len());
    for solid in shape.solids() {
        let shell = closed_shell(&mut model, &solid.outer, &faces)?;
        if solid.voids.is_empty() {
            solids.push(model.add_fmt(format_args!("MANIFOLD_SOLID_BREP('',{})", r(shell))));
        } else {
            // A void shell is written with the faces' own senses, which already
            // point away from the material into the hollow; `ORIENTED_CLOSED_SHELL`
            // therefore carries them as they are.
            let mut voids = Vec::with_capacity(solid.voids.len());
            for void in &solid.voids {
                let inner = closed_shell(&mut model, void, &faces)?;
                voids.push(
                    model.add_fmt(format_args!("ORIENTED_CLOSED_SHELL('',*,{},.T.)", r(inner))),
                );
            }
            solids.push(model.add_fmt(format_args!(
                "BREP_WITH_VOIDS('',{},({}))",
                r(shell),
                join(&voids)
            )));
        }
    }

    let mut items = Vec::with_capacity(solids.len() + 1);
    items.push(root);
    items.extend(solids.iter().copied());
    model.put_fmt(
        representation,
        format_args!(
            "ADVANCED_BREP_SHAPE_REPRESENTATION('',({}),{})",
            join(&items),
            r(representation_context)
        ),
    );
    let category = model.add_fmt(format_args!(
        "PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,({}))",
        r(product)
    ));
    let _ = category;

    Ok(model)
}

fn closed_shell(
    model: &mut Model,
    shell: &kern_topo::Shell,
    faces: &[Vec<usize>],
) -> Result<usize, StepError> {
    let mut items = Vec::with_capacity(shell.faces.len());
    for face in &shell.faces {
        let ids = faces
            .get(*face)
            .ok_or(StepError::Shape(ShapeError::FreeFace {
                face: *face,
                shells: 0,
            }))?;
        items.extend(ids.iter().copied());
    }
    Ok(model.add_fmt(format_args!("CLOSED_SHELL('',({}))", join(&items))))
}

/// Recover the exact conic for a traced B-spline edge that borders exactly one
/// plane face and one cone face.
fn recover_conic(
    shape: &Shape,
    edge: &kern_topo::Edge,
    faces: &[usize],
) -> Option<conic::StepConic> {
    if faces.len() != 2 {
        return None;
    }
    let one = &shape.faces()[faces[0]].surface;
    let two = &shape.faces()[faces[1]].surface;
    let (plane, cone) = match (one, two) {
        (FaceSurface::Plane(plane), FaceSurface::Cone(cone))
        | (FaceSurface::Cone(cone), FaceSurface::Plane(plane)) => (plane, cone),
        _ => return None,
    };
    let EdgeCurve::BSpline(spline) = &edge.curve else {
        return None;
    };
    conic::exact_plane_cone(
        plane,
        cone,
        spline,
        edge.first,
        edge.last,
        edge.start == edge.end,
    )
}

/// Write a recovered conic as the STEP entity its kernel type uses.
fn write_conic(model: &mut Model, conic: &conic::StepConic) -> usize {
    match conic {
        conic::StepConic::Circle { frame, radius } => {
            let placement = placement(model, frame.origin(), frame.z(), frame.x());
            model.add_fmt(format_args!(
                "CIRCLE('',{},{})",
                r(placement),
                real(*radius)
            ))
        }
        conic::StepConic::Ellipse {
            frame,
            major,
            minor,
        } => {
            let placement = placement(model, frame.origin(), frame.z(), frame.x());
            model.add_fmt(format_args!(
                "ELLIPSE('',{},{},{})",
                r(placement),
                real(*major),
                real(*minor)
            ))
        }
        conic::StepConic::Hyperbola {
            frame,
            major,
            minor,
        } => {
            let placement = placement(model, frame.origin(), frame.z(), frame.x());
            model.add_fmt(format_args!(
                "HYPERBOLA('',{},{},{})",
                r(placement),
                real(*major),
                real(*minor)
            ))
        }
        conic::StepConic::Parabola { frame, focal } => {
            let placement = placement(model, frame.origin(), frame.z(), frame.x());
            model.add_fmt(format_args!(
                "PARABOLA('',{},{})",
                r(placement),
                real(*focal)
            ))
        }
    }
}

fn circle_curve(model: &mut Model, circle: &Circle) -> usize {
    let frame = circle.frame();
    let placement = placement(model, frame.origin(), frame.z(), frame.x());
    model.add_fmt(format_args!(
        "CIRCLE('',{},{})",
        r(placement),
        real(circle.radius())
    ))
}

/// Whether an edge with circle parameters `first..last` walks a whole turn.
fn full_turn(first: f64, last: f64) -> bool {
    ((last - first).abs() - std::f64::consts::TAU).abs() <= 1e-9
}

/// Whether `circle` is one of `sphere`'s circles of latitude, the only circles
/// whose parameter-space image on the sphere is a straight line.
fn latitude_of(circle: &Circle, sphere: &Sphere) -> bool {
    let axis = sphere.frame().z();
    let scale = sphere.radius().max(1.0);
    if circle.frame().z().cross(axis).norm() > 1e-9 {
        return false;
    }
    let offset = circle.frame().origin() - sphere.frame().origin();
    (offset - axis * offset.dot(axis)).norm() <= 1e-9 * scale
}

/// Whether `circle` is a meridian-type great circle of `sphere`: its plane
/// holds the sphere's axis, so its parameter-space image is a line of constant
/// `u`.
fn meridian_of(circle: &Circle, sphere: &Sphere) -> bool {
    let axis = sphere.frame().z();
    let normal = circle.frame().z();
    let scale = sphere.radius().max(1.0);
    if normal.dot(axis).abs() > 1e-9 {
        return false;
    }
    let offset = circle.frame().origin() - sphere.frame().origin();
    offset.dot(normal).abs() <= 1e-9 * scale
}

/// An interpolating spline through points sampled from an exact circle arc.
///
/// One sample per `TAU / 2048` of the arc keeps the cubic interpolation within
/// a few parts in 10^12 of the circle, far below the 1e-7 the file declares as
/// its accuracy; the interpolation error falls as the fourth power of the
/// sample spacing, so this is what holds a read-back volume to 1e-9.
fn circle_spline(circle: &Circle, first: f64, last: f64) -> Result<BSplineCurve, StepError> {
    let steps = ((last - first).abs() / (std::f64::consts::TAU / 2048.0)).ceil();
    let steps = if steps.is_finite() {
        (steps as usize).max(2)
    } else {
        2
    };
    let mut points = Vec::with_capacity(steps + 1);
    for step in 0..=steps {
        let t = first + (last - first) * step as f64 / steps as f64;
        points.push(circle.point(t).map_err(ShapeError::Math)?);
    }
    BSplineCurve::interpolate(&points, 3).map_err(|error| ShapeError::Math(error).into())
}

/// Whether a wire walks some edge both forward and backward: the seam an OCCT
/// writer adds to cut a closed chart open.
fn has_doubled_edge(oriented: &[OrientedEdge]) -> bool {
    use std::collections::HashMap;
    let mut ways: HashMap<usize, [bool; 2]> = HashMap::new();
    for item in oriented {
        ways.entry(item.edge).or_default()[usize::from(item.forward)] = true;
    }
    ways.values().any(|walks| walks[0] && walks[1])
}

/// Pick the frame a spherical face is written in.
///
/// A circle on a sphere has a straight parameter-space image only when it is
/// a latitude (its plane normal is the sphere axis) or a meridian great circle
/// (its plane contains the axis). Any other circle crosses the parameter chart
/// obliquely, and OCCT's STEP reader projects it into parameter space with a
/// small error; an intersection circle of two spheres can then bias the face
/// area by several parts per million. The sphere's axis is not part of its
/// geometry, so when a boundary circle's plane normal makes every boundary
/// circle of the face a latitude or meridian line, and the stored frame does
/// not, write the surface in that frame. A face whose circles cannot all be
/// chart lines keeps the stored frame: a mix of latitude circles and winding
/// circles does not describe the same trim on the periodic chart. Ties,
/// complementary or multi-loop faces and faces with any non-circular edge keep
/// the stored frame. A multi-loop face keeps its stored frame because a full
/// hole that winds about the seam must stay a spline for exact round trips.
fn written_sphere(shape: &Shape, face: &Face, sphere: &Sphere) -> Sphere {
    // A complementary face with one bare loop is written with a seam spike
    // from the pole of the stored frame; OCCT's reader picks the kept side of
    // the loop from that spike, and rotating the frame can make it pick the
    // opposite side. Keep the stored frame for complementary faces.
    if matches!(face.domain, FaceDomain::Complement { .. }) || face.wires.len() != 1 {
        return *sphere;
    }
    let center = sphere.frame().origin();
    let radius = sphere.radius();
    let scale = radius.max(1.0);
    let tolerance = 1e-8 * scale;
    let mut seen: Vec<usize> = Vec::new();
    let mut circles: Vec<Circle> = Vec::new();
    for wire in &face.wires {
        let WireKind::Edges(oriented) = &wire.kind else {
            continue;
        };
        for item in oriented {
            if seen.contains(&item.edge) {
                continue;
            }
            seen.push(item.edge);
            let edge = shape.edge(item.edge);
            let EdgeCurve::Circle(circle) = &edge.curve else {
                return *sphere;
            };
            let normal = circle.frame().z();
            let offset = circle.frame().origin() - center;
            if offset.cross(normal).norm() > tolerance {
                continue;
            }
            let reach = offset.dot(offset) + circle.radius() * circle.radius();
            if (reach - radius * radius).abs() > 1e-8 * scale * scale {
                continue;
            }
            circles.push(*circle);
        }
    }
    let bad_count = |axis: Vec3| {
        circles
            .iter()
            .filter(|circle| {
                let normal = circle.frame().z();
                let offset = circle.frame().origin() - center;
                let latitude = normal.cross(axis).norm() <= 1e-9;
                let meridian =
                    normal.dot(axis).abs() <= 1e-9 && offset.dot(normal).abs() <= tolerance;
                !(latitude || meridian)
            })
            .count()
    };
    let original_axis = sphere.frame().z();
    let original_bad = bad_count(original_axis);
    let mut best_axis = original_axis;
    let mut best_hint = sphere.frame().x();
    let mut best_bad = original_bad;
    for circle in &circles {
        let axis = circle.frame().z();
        let bad = bad_count(axis);
        if bad < best_bad {
            best_bad = bad;
            best_axis = axis;
            best_hint = circle.frame().x();
        }
    }
    if best_bad >= original_bad || best_bad > 0 {
        return *sphere;
    }
    let Ok(frame) = Frame::with_x(center, best_axis, best_hint) else {
        return *sphere;
    };
    let Ok(rotated) = Sphere::new(frame, radius) else {
        return *sphere;
    };
    rotated
}

/// The seam that tells a STEP reader which side of a loop on a sphere is the
/// face: from the south pole along the surface's `+X` parameter seam to a
/// vertex of the loop, and back. OCCT's reader uses the first edge of the wire
/// for this, so the returned `rotate` makes that seam vertex the wire's start.
struct SphereSeam {
    vertex: usize,
    rotate: usize,
    circle: Circle,
    pole: Vec3,
}

fn seam_for(shape: &Shape, sphere: &Sphere, oriented: &[OrientedEdge]) -> Option<SphereSeam> {
    let frame = sphere.frame();
    let center = frame.origin();
    let radius = sphere.radius();
    let tolerance = 1e-8 * radius.max(1.0);
    let mut candidate = None;
    for (rotate, item) in oriented.iter().enumerate() {
        let edge = shape.edge(item.edge);
        let vertex = if item.forward { edge.start } else { edge.end };
        let point = shape.vertex(vertex).point;
        let relative = point - center;
        // The sphere's parameter seam is the half-plane of the frame's +X.
        if relative.dot(frame.y()).abs() <= tolerance
            && relative.dot(frame.x()) > 0.0
            && (relative.norm() - radius).abs() <= tolerance
        {
            candidate = Some((rotate, vertex, relative));
            break;
        }
    }
    let (rotate, vertex, relative) = candidate?;
    let x = relative.normalized()?;
    // The frame's Y points at the north pole, so the south pole is at -pi/2
    // and the short arc to the seam vertex runs in increasing parameter, the
    // way OCCT's own writer lays it out. The opposite normal made OCCT pick
    // the other side of the loop.
    let normal = x.cross(frame.z()).normalized()?;
    let seam_frame = Frame::with_x(center, normal, x).ok()?;
    let circle = Circle::new(seam_frame, radius).ok()?;
    Some(SphereSeam {
        vertex,
        rotate,
        circle,
        pole: center - frame.z() * radius,
    })
}

/// Write a B-spline (or NURBS) curve, with the knot multiplicities that the
/// expanded knot vector implies.
fn bspline_curve(model: &mut Model, curve: &kern_math::BSplineCurve) -> usize {
    let poles: Vec<usize> = curve
        .poles()
        .iter()
        .map(|pole| point(model, *pole))
        .collect();
    let distinct = distinct_knots(curve.expanded_knots());
    let values = curve_knot_values(curve, &distinct);
    let multiplicities: Vec<String> = distinct
        .iter()
        .map(|(_, count)| count.to_string())
        .collect();
    let knots: Vec<String> = distinct
        .iter()
        .enumerate()
        .map(|(index, (knot, _))| {
            real_string(values.as_ref().map_or(*knot, |values| values[index]))
        })
        .collect();
    if let Some(weights) = curve.weights() {
        let values: Vec<String> = weights.iter().map(|weight| real_string(*weight)).collect();
        // A rational B-spline is a complex record: the weights belong to the
        // `RATIONAL_B_SPLINE_CURVE` part, not to an extra argument of
        // `B_SPLINE_CURVE_WITH_KNOTS`. OCCT ignores an unknown trailing
        // argument there, which silently drops every weight on read-back.
        model.add_fmt(format_args!(
            "( BOUNDED_CURVE() B_SPLINE_CURVE({},({}),.UNSPECIFIED.,.F.,.F.) \
             B_SPLINE_CURVE_WITH_KNOTS(({}),({}),.UNSPECIFIED.) CURVE() \
             GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_CURVE(({})) \
             REPRESENTATION_ITEM('') )",
            curve.degree(),
            join(&poles),
            multiplicities.join(","),
            knots.join(","),
            values.join(",")
        ))
    } else {
        model.add_fmt(format_args!(
            "B_SPLINE_CURVE_WITH_KNOTS('',{},({}),.UNSPECIFIED.,.F.,.F.,({}),({}),.UNSPECIFIED.)",
            curve.degree(),
            join(&poles),
            multiplicities.join(","),
            knots.join(",")
        ))
    }
}

/// The distinct knots of an expanded knot vector and their multiplicities.
fn distinct_knots(expanded: &[f64]) -> Vec<(f64, usize)> {
    let mut distinct: Vec<(f64, usize)> = Vec::new();
    for &knot in expanded {
        if let Some(last) = distinct.last_mut() {
            if last.0 == knot {
                last.1 += 1;
                continue;
            }
        }
        distinct.push((knot, 1));
    }
    distinct
}

/// Reparameterize a clamped degree-1 knot vector with equal width per span.
///
/// A degree-1 B-spline is its control polygon, so moving its distinct knots
/// while keeping the multiplicities only reparameterizes each linear span and
/// leaves the curve or surface point set unchanged. OCCT's default `BRepGProp`
/// path (`Eps >= 1`) samples a degree-1 p-curve with one fixed-order uniform
/// Gauss rule over the whole trim range, ignoring interior knots. Spacing the
/// spans equally gives every span the same share of the rule's nodes even when
/// one span (such as the radial root-to-base segment of an undercut gear
/// flank) is much longer than its neighbours; spacing them by geometric length
/// crowded the short spans into a few nodes and cost a gear about 2.5e-5 of its
/// volume. Returns `None` unless the knots are the standard clamped degree-1
/// polyline form or a span has zero length.
fn polyline_knot_values(
    pole_count: usize,
    degree: usize,
    distinct: &[(f64, usize)],
    spans: &[f64],
) -> Option<Vec<f64>> {
    if degree != 1
        || pole_count < 2
        || distinct.len() != pole_count
        || spans.len() + 1 != pole_count
    {
        return None;
    }
    if distinct[0].1 != 2 || distinct[pole_count - 1].1 != 2 {
        return None;
    }
    if distinct[1..pole_count - 1]
        .iter()
        .any(|(_, count)| *count != 1)
    {
        return None;
    }
    if spans.iter().any(|span| !span.is_finite() || *span <= 0.0) {
        return None;
    }
    let mut values = Vec::with_capacity(pole_count);
    for index in 0..pole_count {
        values.push(index as f64);
    }
    Some(values)
}

/// Reparameterized distinct knot values for a non-rational degree-1 curve.
fn curve_knot_values(curve: &BSplineCurve, distinct: &[(f64, usize)]) -> Option<Vec<f64>> {
    if curve.weights().is_some() {
        return None;
    }
    let poles = curve.poles();
    let spans: Vec<f64> = poles
        .windows(2)
        .map(|pair| pair[1].distance(pair[0]))
        .collect();
    polyline_knot_values(poles.len(), curve.degree(), distinct, &spans)
}

/// Reparameterized distinct knot values for a non-rational degree-1 surface
/// direction, using the mean pole-segment length across the other direction.
fn surface_knot_values(
    spline: &BSplineSurface,
    distinct_u: &[(f64, usize)],
    distinct_v: &[(f64, usize)],
) -> (Option<Vec<f64>>, Option<Vec<f64>>) {
    if spline.is_rational() {
        return (None, None);
    }
    let (degree_u, degree_v) = spline.degrees();
    let (poles_u, poles_v) = spline.pole_counts();
    let poles = spline.poles();
    let mut u_values = None;
    let mut v_values = None;
    if degree_u == 1 && poles_u >= 2 {
        let mut spans = Vec::with_capacity(poles_u - 1);
        for row in 0..poles_u - 1 {
            let mut sum = 0.0;
            for column in 0..poles_v {
                sum += poles[row + 1][column].distance(poles[row][column]);
            }
            spans.push(sum / poles_v as f64);
        }
        u_values = polyline_knot_values(poles_u, degree_u, distinct_u, &spans);
    }
    if degree_v == 1 && poles_v >= 2 {
        let mut spans = Vec::with_capacity(poles_v - 1);
        for column in 0..poles_v - 1 {
            let mut sum = 0.0;
            for row in poles.iter().take(poles_u) {
                sum += row[column + 1].distance(row[column]);
            }
            spans.push(sum / poles_u as f64);
        }
        v_values = polyline_knot_values(poles_v, degree_v, distinct_v, &spans);
    }
    (u_values, v_values)
}

/// A rational B-spline grown by the reader from a `SURFACE_OF_REVOLUTION`:
/// the profile curve, the axis point and the axis direction needed to write
/// it back as the exact surface OCCT wrote.
struct RevolutionSurface {
    profile: BSplineCurve,
    location: Vec3,
    direction: Vec3,
}

/// Recover the profile and axis when `spline` is the reader's exact
/// quarter-turn rational conversion of a B-spline surface of revolution.
/// The conversion has nine rows in `u` at the four quarter turns, even rows
/// unrotated control points and odd rows scaled by `sqrt(2)/2`; `row 0` is
/// the profile itself and rows `2` and `4` are it turned by a quarter and a
/// half turn about the axis.
fn revolution_from_bspline(spline: &BSplineSurface) -> Option<RevolutionSurface> {
    use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI, TAU};
    let (degree_u, degree_v) = spline.degrees();
    let (poles_u, poles_v) = spline.pole_counts();
    if degree_u != 2 || poles_u != 9 || poles_v < degree_v + 1 {
        return None;
    }
    let expected_knots = [
        0.0,
        0.0,
        0.0,
        FRAC_PI_2,
        FRAC_PI_2,
        PI,
        PI,
        3.0 * FRAC_PI_2,
        3.0 * FRAC_PI_2,
        TAU,
        TAU,
        TAU,
    ];
    let knots_u = spline.expanded_knots_u();
    if knots_u.len() != expected_knots.len()
        || knots_u
            .iter()
            .zip(expected_knots)
            .any(|(actual, expected)| (actual - expected).abs() > 1e-12)
    {
        return None;
    }
    let weights = spline.weights()?;
    if weights.len() != 9 {
        return None;
    }
    let profile_weights = &weights[0];
    if profile_weights.len() != poles_v
        || profile_weights
            .iter()
            .any(|weight| !weight.is_finite() || *weight <= 0.0)
    {
        return None;
    }
    for (row, weight_row) in weights.iter().enumerate() {
        if weight_row.len() != poles_v {
            return None;
        }
        let factor = if row % 2 == 0 { 1.0 } else { FRAC_1_SQRT_2 };
        for (weight, profile_weight) in weight_row.iter().zip(profile_weights) {
            let expected = factor * profile_weight;
            if (weight - expected).abs() > 1e-12 * expected.max(1.0) {
                return None;
            }
        }
    }
    // Distinct knots and multiplicities of the profile in v.
    let mut knots: Vec<f64> = Vec::new();
    let mut multiplicities: Vec<usize> = Vec::new();
    for &knot in spline.expanded_knots_v() {
        if let Some(last) = knots.last() {
            if *last == knot {
                if let Some(count) = multiplicities.last_mut() {
                    *count += 1;
                }
                continue;
            }
        }
        knots.push(knot);
        multiplicities.push(1);
    }
    let knots_v = KnotData::new(knots, multiplicities);
    let plain = profile_weights.iter().all(|weight| *weight == 1.0);
    let profile = BSplineCurve::new(
        degree_v,
        spline.poles()[0].clone(),
        if plain {
            None
        } else {
            Some(profile_weights.clone())
        },
        &knots_v,
    )
    .ok()?;
    let poles = spline.poles();
    let mut midpoints = Vec::with_capacity(poles_v);
    let mut direction_sum = Vec3::ZERO;
    for column in 0..poles_v {
        let start = poles[0][column];
        let quarter = poles[2][column];
        let half = poles[4][column];
        let middle = (start + half) * 0.5;
        let radial = start - middle;
        let turned = quarter - middle;
        direction_sum = direction_sum + radial.cross(turned);
        midpoints.push(middle);
    }
    let direction = direction_sum.normalized()?;
    let location = midpoints[0];
    let scale = 1.0
        + poles
            .iter()
            .flat_map(|row| row.iter())
            .map(|pole| pole.norm())
            .fold(0.0_f64, f64::max)
        + location.norm();
    let tolerance = 1e-8 * scale;
    for &middle in &midpoints {
        let offset = middle - location;
        let off_axis = offset - direction * offset.dot(direction);
        if off_axis.norm() > tolerance {
            return None;
        }
    }
    for (row, row_poles) in poles.iter().enumerate() {
        let angle = row as f64 * PI / 4.0;
        let (sin, cos) = angle.sin_cos();
        let factor = if row % 2 == 0 { 1.0 } else { FRAC_1_SQRT_2 };
        for (column, &pole) in row_poles.iter().enumerate() {
            let start = poles[0][column];
            let middle = midpoints[column];
            let radial = start - middle;
            let turned = radial * cos + direction.cross(radial) * sin;
            let expected = middle + turned * (1.0 / factor);
            if pole.distance(expected) > tolerance {
                return None;
            }
        }
    }
    Some(RevolutionSurface {
        profile,
        location,
        direction,
    })
}

/// An exact ellipse (or circle, when `major == minor`) swept along a
/// direction: what OCCT's `SURFACE_OF_LINEAR_EXTRUSION` of an `ELLIPSE` or
/// `CIRCLE` holds.
struct ExtrusionSurface {
    frame: Frame,
    major: f64,
    minor: f64,
    direction: Vec3,
}

impl ExtrusionSurface {
    /// Whether the profile is a circle, which STEP writes as `CIRCLE`.
    fn is_circle(&self) -> bool {
        (self.major - self.minor).abs() <= 1e-9 * self.major.max(1.0)
    }
}

/// Recover the ellipse and sweep direction when `spline` is the reader's
/// exact rational tensor-product conversion of a surface of linear extrusion
/// of an ellipse: degree `(2, 1)`, nine rows in `u` (four quarter arcs with
/// weights `1, sqrt(1/2), 1, ...`) and two poles in `v` whose difference is
/// the same sweep vector in every row.
///
/// Only this exact standard form is recognized; any other B-spline (a
/// general NURBS profile, a different knot layout, a different parametrization)
/// is left as a B-spline and written as one.
fn extrusion_from_bspline(spline: &BSplineSurface) -> Option<ExtrusionSurface> {
    use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI, TAU};
    let (degree_u, degree_v) = spline.degrees();
    let (poles_u, poles_v) = spline.pole_counts();
    if degree_u != 2 || degree_v != 1 || poles_u != 9 || poles_v != 2 {
        return None;
    }
    // The same four quarter arcs come either with angle knots `0..2pi` or
    // reparametrized to `0..1`; both describe the identical profile curve.
    let expected_angle_knots = [
        0.0,
        0.0,
        0.0,
        FRAC_PI_2,
        FRAC_PI_2,
        PI,
        PI,
        3.0 * FRAC_PI_2,
        3.0 * FRAC_PI_2,
        TAU,
        TAU,
        TAU,
    ];
    let expected_unit_knots = [
        0.0, 0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0, 1.0, 1.0,
    ];
    let knots_u = spline.expanded_knots_u();
    let matches_knots = |expected: &[f64]| {
        knots_u.len() == expected.len()
            && knots_u
                .iter()
                .zip(expected)
                .all(|(actual, expected)| (actual - expected).abs() <= 1e-12)
    };
    if !matches_knots(&expected_angle_knots) && !matches_knots(&expected_unit_knots) {
        return None;
    }
    let weights = spline.weights()?;
    if weights.len() != poles_u {
        return None;
    }
    for (row, weight_row) in weights.iter().enumerate() {
        if weight_row.len() != poles_v {
            return None;
        }
        let expected = if row % 2 == 0 { 1.0 } else { FRAC_1_SQRT_2 };
        if weight_row
            .iter()
            .any(|weight| (weight - expected).abs() > 1e-12 * expected.max(1.0))
        {
            return None;
        }
    }
    let poles = spline.poles();
    if poles.len() != poles_u {
        return None;
    }
    let row_scale = poles
        .iter()
        .flat_map(|row| row.iter())
        .map(|pole| pole.norm())
        .fold(0.0_f64, f64::max);
    if !row_scale.is_finite() {
        return None;
    }
    let sweep = poles[0][1] - poles[0][0];
    let rough_tolerance = 1e-8 * (1.0 + row_scale + sweep.norm());
    if sweep.norm() <= 1e-12 * (1.0 + row_scale) {
        return None;
    }
    for row in poles {
        if row.len() != 2 || (row[1] - row[0] - sweep).norm() > rough_tolerance {
            return None;
        }
    }
    let profile: Vec<Vec3> = poles.iter().map(|row| row[0]).collect();
    let center = (profile[0] + profile[4]) * 0.5;
    let rx = profile[0] - center;
    let ry = profile[2] - center;
    let major = rx.norm();
    let minor = ry.norm();
    if !(major > 0.0 && minor > 0.0) || major + rough_tolerance < minor {
        return None;
    }
    let x = rx * (1.0 / major);
    let y = ry * (1.0 / minor);
    if x.dot(y).abs() > 1e-8 {
        return None;
    }
    let z = x.cross(y).normalized()?;
    let tolerance = 1e-8 * (1.0 + row_scale + center.norm() + sweep.norm());
    let pattern = [
        (1.0, 0.0),
        (1.0, 1.0),
        (0.0, 1.0),
        (-1.0, 1.0),
        (-1.0, 0.0),
        (-1.0, -1.0),
        (0.0, -1.0),
        (1.0, -1.0),
        (1.0, 0.0),
    ];
    for (index, &pole) in profile.iter().enumerate() {
        let (sx, sy) = pattern[index];
        let expected = center + x * (major * sx) + y * (minor * sy);
        if pole.distance(expected) > tolerance {
            return None;
        }
    }
    let frame = Frame::with_x(center, z, x).ok()?;
    Some(ExtrusionSurface {
        frame,
        major,
        minor,
        direction: sweep.normalized()?,
    })
}

fn surface(model: &mut Model, surface: &FaceSurface) -> Result<usize, StepError> {
    Ok(match surface {
        FaceSurface::Plane(plane) => {
            let frame = plane.frame();
            let placement = placement(model, frame.origin(), frame.z(), frame.x());
            model.add_fmt(format_args!("PLANE('',{})", r(placement)))
        }
        FaceSurface::Cylinder(cylinder) => {
            let frame = cylinder.frame();
            let placement = placement(model, frame.origin(), frame.z(), frame.x());
            model.add_fmt(format_args!(
                "CYLINDRICAL_SURFACE('',{},{})",
                r(placement),
                real(cylinder.radius())
            ))
        }
        FaceSurface::Cone(cone) => {
            let frame = cone.frame();
            let (radius, half_angle) = cone.shape();
            // STEP wants a positive semi-angle, so a cone that narrows along
            // its own Z is written from the same origin with Z reversed.
            let (axis, semi_angle) = if half_angle >= 0.0 {
                (frame.z(), half_angle)
            } else {
                (-frame.z(), -half_angle)
            };
            let placement = placement(model, frame.origin(), axis, frame.x());
            model.add_fmt(format_args!(
                "CONICAL_SURFACE('',{},{},{})",
                r(placement),
                real(radius),
                real(semi_angle)
            ))
        }
        FaceSurface::Sphere(sphere) => {
            let frame = sphere.frame();
            let placement = placement(model, frame.origin(), frame.z(), frame.x());
            model.add_fmt(format_args!(
                "SPHERICAL_SURFACE('',{},{})",
                r(placement),
                real(sphere.radius())
            ))
        }
        FaceSurface::Torus(torus) => {
            let frame = torus.frame();
            let placement = placement(model, frame.origin(), frame.z(), frame.x());
            let (major, minor) = torus.radii();
            model.add_fmt(format_args!(
                "TOROIDAL_SURFACE('',{},{},{})",
                r(placement),
                real(major),
                real(minor)
            ))
        }
        FaceSurface::BSpline(spline) => {
            if let Some(revolved) = revolution_from_bspline(spline) {
                let profile = bspline_curve(model, &revolved.profile);
                let origin = point(model, revolved.location);
                let axis = direction(model, revolved.direction);
                let axis = model.add_fmt(format_args!(
                    "AXIS1_PLACEMENT('',{}, {})",
                    r(origin),
                    r(axis)
                ));
                return Ok(model.add_fmt(format_args!(
                    "SURFACE_OF_REVOLUTION('',{}, {})",
                    r(profile),
                    r(axis)
                )));
            }
            if let Some(extrusion) = extrusion_from_bspline(spline) {
                let frame = &extrusion.frame;
                let origin = point(model, frame.origin());
                let normal = direction(model, frame.z());
                let reference = direction(model, frame.x());
                let ellipse_placement = model.add_fmt(format_args!(
                    "AXIS2_PLACEMENT_3D('',{},{},{})",
                    r(origin),
                    r(normal),
                    r(reference)
                ));
                let profile = if extrusion.is_circle() {
                    model.add_fmt(format_args!(
                        "CIRCLE('',{},{})",
                        r(ellipse_placement),
                        real(extrusion.major)
                    ))
                } else {
                    model.add_fmt(format_args!(
                        "ELLIPSE('',{},{},{})",
                        r(ellipse_placement),
                        real(extrusion.major),
                        real(extrusion.minor)
                    ))
                };
                let sweep_direction = direction(model, extrusion.direction);
                let sweep = model.add_fmt(format_args!("VECTOR('',{},1.)", r(sweep_direction)));
                return Ok(model.add_fmt(format_args!(
                    "SURFACE_OF_LINEAR_EXTRUSION('',{}, {})",
                    r(profile),
                    r(sweep)
                )));
            }
            raw_bspline_surface(model, spline)
        }
    })
}

/// Write a B-spline surface as itself, without trying to recover an extrusion
/// or revolution.
fn raw_bspline_surface(model: &mut Model, spline: &BSplineSurface) -> usize {
    let (degree_u, degree_v) = spline.degrees();
    let poles_grid: Vec<String> = spline
        .poles()
        .iter()
        .map(|row| {
            let poles: Vec<usize> = row.iter().map(|pole| point(model, *pole)).collect();
            format!("({})", join(&poles))
        })
        .collect();
    let distinct_u = distinct_knots(spline.expanded_knots_u());
    let distinct_v = distinct_knots(spline.expanded_knots_v());
    let (u_values, v_values) = surface_knot_values(spline, &distinct_u, &distinct_v);
    let format_knots = |distinct: &[(f64, usize)], values: Option<&[f64]>| {
        let multiplicities: Vec<String> = distinct
            .iter()
            .map(|(_, count)| count.to_string())
            .collect();
        let knots: Vec<String> = distinct
            .iter()
            .enumerate()
            .map(|(index, (knot, _))| real_string(values.map_or(*knot, |values| values[index])))
            .collect();
        (multiplicities.join(","), knots.join(","))
    };
    let (u_mults, u_knots) = format_knots(&distinct_u, u_values.as_deref());
    let (v_mults, v_knots) = format_knots(&distinct_v, v_values.as_deref());
    if let Some(weights) = spline.weights() {
        let weights_grid: Vec<String> = weights
            .iter()
            .map(|row| {
                let values: Vec<String> = row.iter().map(|weight| real_string(*weight)).collect();
                format!("({})", values.join(","))
            })
            .collect();
        model.add_fmt(format_args!(
            "( BOUNDED_SURFACE() B_SPLINE_SURFACE({},{},({}),.UNSPECIFIED.,.F.,.F.,.F.) \
             B_SPLINE_SURFACE_WITH_KNOTS(({}),({}),({}),({}),.UNSPECIFIED.) \
             GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_SURFACE(({})) \
             REPRESENTATION_ITEM('') SURFACE() )",
            degree_u,
            degree_v,
            poles_grid.join(","),
            u_mults,
            v_mults,
            u_knots,
            v_knots,
            weights_grid.join(",")
        ))
    } else {
        model.add_fmt(format_args!(
            "B_SPLINE_SURFACE_WITH_KNOTS('',{},{},({}),.UNSPECIFIED.,.F.,.F.,.F.,\
             ({}),({}),({}),({}),.UNSPECIFIED.)",
            degree_u,
            degree_v,
            poles_grid.join(","),
            u_mults,
            v_mults,
            u_knots,
            v_knots
        ))
    }
}

fn vertex_point(model: &mut Model, point3: Vec3) -> usize {
    let cartesian = point(model, point3);
    model.add_fmt(format_args!("VERTEX_POINT('',{})", r(cartesian)))
}

fn point_key(point3: Vec3) -> [u64; 3] {
    let bits = |value: f64| {
        if value == 0.0 {
            0.0_f64.to_bits()
        } else {
            value.to_bits()
        }
    };
    [bits(point3.x), bits(point3.y), bits(point3.z)]
}

fn point(model: &mut Model, point3: Vec3) -> usize {
    let key = point_key(point3);
    if let Some(&id) = model.points.get(&key) {
        return id;
    }
    let id = model.add_fmt(format_args!(
        "CARTESIAN_POINT('',({},{},{}))",
        real(point3.x),
        real(point3.y),
        real(point3.z)
    ));
    model.points.insert(key, id);
    id
}

/// A `VERTEX_POINT` for `point3`, shared through `cache` so split curves and
/// the side edges joining their ends use the same vertex.
fn vertex_from_point(
    model: &mut Model,
    cache: &mut HashMap<[u64; 3], usize>,
    point3: Vec3,
) -> usize {
    let key = point_key(point3);
    if let Some(&id) = cache.get(&key) {
        return id;
    }
    let cartesian = point(model, point3);
    let id = model.add_fmt(format_args!("VERTEX_POINT('',{})", r(cartesian)));
    cache.insert(key, id);
    id
}

fn direction(model: &mut Model, vector: Vec3) -> usize {
    let unit = vector.normalized().unwrap_or(Vec3::Z);
    model.add_fmt(format_args!(
        "DIRECTION('',({},{},{}))",
        real(unit.x),
        real(unit.y),
        real(unit.z)
    ))
}

fn placement(model: &mut Model, origin: Vec3, axis: Vec3, reference: Vec3) -> usize {
    let origin = point(model, origin);
    let axis = direction(model, axis);
    let reference = direction(model, reference);
    model.add_fmt(format_args!(
        "AXIS2_PLACEMENT_3D('',{},{},{})",
        r(origin),
        r(axis),
        r(reference)
    ))
}

/// A STEP real: shortest round-trip text, always with a decimal point, with an
/// upper-case exponent as ISO 10303-21 writes it.
///
/// Written straight into the record being formatted; the shortest decimal is
/// still Rust's own `Debug` formatting for `f64`, captured in a stack buffer so
/// no heap string is built per number.
struct Real(f64);

struct StackText {
    bytes: [u8; 64],
    len: usize,
}

impl std::fmt::Write for StackText {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        let bytes = text.as_bytes();
        if self.len + bytes.len() > self.bytes.len() {
            return Err(std::fmt::Error);
        }
        self.bytes[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Ok(())
    }
}

impl std::fmt::Display for Real {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let value = self.0;
        if value == 0.0 {
            return f.write_str("0.");
        }
        let mut text = StackText {
            bytes: [0; 64],
            len: 0,
        };
        {
            use std::fmt::Write as _;
            write!(&mut text, "{value:?}")?;
        }
        let raw = &text.bytes[..text.len];
        let raw = std::str::from_utf8(raw).map_err(|_| std::fmt::Error)?;
        if let Some(position) = raw.find(['e', 'E']) {
            let (mantissa, exponent) = raw.split_at(position);
            f.write_str(mantissa)?;
            if !mantissa.contains('.') {
                f.write_str(".")?;
            }
            f.write_str("E")?;
            let mut upper = [0_u8; 16];
            let exponent = exponent.as_bytes();
            let exponent = &exponent[1..];
            if exponent.len() > upper.len() {
                return Err(std::fmt::Error);
            }
            for (slot, &byte) in upper.iter_mut().zip(exponent) {
                *slot = byte.to_ascii_uppercase();
            }
            let upper =
                std::str::from_utf8(&upper[..exponent.len()]).map_err(|_| std::fmt::Error)?;
            f.write_str(upper)
        } else {
            f.write_str(raw)?;
            if !raw.contains('.') {
                f.write_str(".")?;
            }
            Ok(())
        }
    }
}

fn real_string(value: f64) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = write!(&mut out, "{}", Real(value));
    out
}

/// A decimal entity reference, `#` followed by the one-based id.
struct Ref(usize);

impl std::fmt::Display for Ref {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut digits = [0_u8; 20];
        let mut position = digits.len();
        let mut value = self.0 + 1;
        loop {
            position -= 1;
            digits[position] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        f.write_str("#")?;
        let digits = std::str::from_utf8(&digits[position..]).map_err(|_| std::fmt::Error)?;
        f.write_str(digits)
    }
}

/// A comma-separated list of entity references, written without the temporary
/// vector of strings and joined copy this used to build.
struct Join<'a>(&'a [usize]);

impl std::fmt::Display for Join<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (index, &id) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str(",")?;
            }
            write!(f, "{}", Ref(id))?;
        }
        Ok(())
    }
}

fn join(items: &[usize]) -> Join<'_> {
    Join(items)
}

fn r(id: usize) -> Ref {
    Ref(id)
}

fn real(value: f64) -> Real {
    Real(value)
}

/// Entity storage. Ids are zero-based internally and written one-based.
///
/// The text of every body entity is appended once to one arena; the record
/// table only keeps the span of each entity, so adding an entity allocates no
/// per-record `String` and the final file is assembled in one pre-sized buffer.
#[derive(Debug, Default)]
struct Model {
    arena: String,
    records: Vec<Record>,
    /// One `CARTESIAN_POINT` record per exact coordinate triple, so shared
    /// vertices, curve poles and surface poles are not written repeatedly.
    points: HashMap<[u64; 3], usize>,
}

#[derive(Debug, Clone, Copy)]
enum Record {
    Pending,
    Span { start: usize, end: usize },
}

/// The header text every STEP file this writer emits starts with.
const STEP_HEADER: &str = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('kern B-rep'),'2;1');\nFILE_NAME('kern.step','2026-12-14T00:00:00',('kern'),('kern'),'kern 0.1','kern','');\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));\nENDSEC;\nDATA;\n";

/// The trailer text every STEP file this writer emits ends with.
const STEP_FOOTER: &str = "ENDSEC;\nEND-ISO-10303-21;\n";

impl Model {
    fn with_capacity(shape: &Shape) -> Self {
        let arena = shape
            .vertices()
            .len()
            .saturating_mul(96)
            .saturating_add(shape.edges().len().saturating_mul(192))
            .saturating_add(shape.faces().len().saturating_mul(512));
        let records = shape
            .vertices()
            .len()
            .saturating_mul(2)
            .saturating_add(shape.edges().len().saturating_mul(4))
            .saturating_add(shape.faces().len().saturating_mul(18));
        Self {
            arena: String::with_capacity(arena),
            records: Vec::with_capacity(records),
            ..Self::default()
        }
    }

    fn reserve(&mut self) -> usize {
        self.records.push(Record::Pending);
        self.records.len() - 1
    }

    // Writing to a String only fails if its formatter returns an error, which
    // none of the formatters used here do.
    #[allow(clippy::expect_used)]
    fn add_fmt(&mut self, args: std::fmt::Arguments<'_>) -> usize {
        let start = self.arena.len();
        {
            use std::fmt::Write as _;
            let _ = self.arena.write_fmt(args);
        }
        let end = self.arena.len();
        self.records.push(Record::Span { start, end });
        self.records.len() - 1
    }

    // Same as `add_fmt`: writing to a String cannot fail.
    #[allow(clippy::expect_used)]
    fn put_fmt(&mut self, id: usize, args: std::fmt::Arguments<'_>) {
        let start = self.arena.len();
        {
            use std::fmt::Write as _;
            let _ = self.arena.write_fmt(args);
        }
        let end = self.arena.len();
        self.records[id] = Record::Span { start, end };
    }

    fn put_str(&mut self, id: usize, text: &str) {
        let start = self.arena.len();
        self.arena.push_str(text);
        let end = self.arena.len();
        self.records[id] = Record::Span { start, end };
    }

    #[cfg(test)]
    fn text(&self, id: usize) -> Option<&str> {
        match self.records.get(id) {
            Some(Record::Span { start, end }) => Some(&self.arena[*start..*end]),
            _ => None,
        }
    }

    fn finish(self) -> String {
        let mut out = String::with_capacity(self.arena.len() + self.records.len() * 12 + 256);
        out.push_str(STEP_HEADER);
        for (index, record) in self.records.iter().enumerate() {
            out.push('#');
            push_number(&mut out, index + 1);
            match record {
                Record::Span { start, end } => {
                    out.push_str(" = ");
                    out.push_str(&self.arena[*start..*end]);
                    out.push_str(";\n");
                }
                Record::Pending => out.push_str(" = ;\n"),
            }
        }
        out.push_str(STEP_FOOTER);
        out
    }

    fn write_to<W: std::io::Write>(self, sink: &mut W) -> std::io::Result<u64> {
        const CHUNK: usize = 1 << 20;
        fn flush<W: std::io::Write>(
            sink: &mut W,
            buffer: &mut Vec<u8>,
            written: &mut u64,
        ) -> std::io::Result<()> {
            sink.write_all(buffer)?;
            *written += buffer.len() as u64;
            buffer.clear();
            Ok(())
        }
        let mut buffer: Vec<u8> = Vec::with_capacity(CHUNK + 64 * 1024);
        let mut written = 0_u64;
        buffer.extend_from_slice(STEP_HEADER.as_bytes());
        let arena = self.arena.as_bytes();
        for (index, record) in self.records.iter().enumerate() {
            buffer.push(b'#');
            push_number_bytes(&mut buffer, index + 1);
            match record {
                Record::Span { start, end } => {
                    buffer.extend_from_slice(b" = ");
                    buffer.extend_from_slice(&arena[*start..*end]);
                    buffer.extend_from_slice(b";\n");
                }
                Record::Pending => buffer.extend_from_slice(b" = ;\n"),
            }
            if buffer.len() >= CHUNK {
                flush(sink, &mut buffer, &mut written)?;
            }
        }
        buffer.extend_from_slice(STEP_FOOTER.as_bytes());
        flush(sink, &mut buffer, &mut written)?;
        Ok(written)
    }
}

/// Append `value` in decimal to a byte buffer.
fn push_number_bytes(out: &mut Vec<u8>, value: usize) {
    let mut digits = [0_u8; 20];
    let mut position = digits.len();
    let mut value = value;
    loop {
        position -= 1;
        digits[position] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    out.extend_from_slice(&digits[position..]);
}

/// Append `value` in decimal, the way `format!("#{}", value)` writes it.
fn push_number(out: &mut String, value: usize) {
    let mut digits = [0_u8; 20];
    let mut position = digits.len();
    let mut value = value;
    loop {
        position -= 1;
        digits[position] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    if let Ok(text) = std::str::from_utf8(&digits[position..]) {
        out.push_str(text);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use kern_math::{BSplineCurve, KnotData, Vec3};

    #[test]
    fn a_rational_bspline_is_written_as_the_standard_complex_record() {
        let poles = vec![
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 0.0),
        ];
        let weights = Some(vec![1.0, 0.5_f64.sqrt(), 1.0]);
        let knots = KnotData::new(vec![0.0, 1.0], vec![3, 3]);
        let curve = BSplineCurve::new(2, poles, weights, &knots).unwrap();
        let mut model = Model::default();
        let id = bspline_curve(&mut model, &curve);
        let record = model.text(id).unwrap();
        assert!(
            record.contains("BOUNDED_CURVE() B_SPLINE_CURVE("),
            "{record}"
        );
        assert!(
            record.contains("B_SPLINE_CURVE_WITH_KNOTS((3,3),(0.,1.0),.UNSPECIFIED.)"),
            "{record}"
        );
        assert!(
            record.contains("RATIONAL_B_SPLINE_CURVE((1.0,0.7071067811865476,1.0))"),
            "{record}"
        );
        assert!(
            record.contains("GEOMETRIC_REPRESENTATION_ITEM()"),
            "{record}"
        );
        assert!(!record.starts_with("B_SPLINE_CURVE_WITH_KNOTS"), "{record}");
        assert!(record.ends_with("REPRESENTATION_ITEM('') )"), "{record}");
    }

    #[test]
    fn a_plain_bspline_stays_a_single_record_with_its_knots() {
        let poles = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
        ];
        let knots = KnotData::new(vec![0.0, 1.0], vec![3, 3]);
        let curve = BSplineCurve::new(2, poles, None, &knots).unwrap();
        let mut model = Model::default();
        let id = bspline_curve(&mut model, &curve);
        let record = model.text(id).unwrap();
        assert!(
            record.starts_with("B_SPLINE_CURVE_WITH_KNOTS('',2,"),
            "{record}"
        );
        assert!(!record.contains("RATIONAL"), "{record}");
    }
}
