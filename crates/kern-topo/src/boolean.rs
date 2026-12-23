//! Boolean operations on solids.
//!
//! Ported from the meaning of OCCT `src/BOPAlgo/BOPAlgo_BOP.cxx` and
//! `src/BOPDS/BOPDS_DS.cxx` (tag V7_8_1), which split the arguments' faces
//! along their intersection curves and keep the pieces that are inside or
//! outside the other argument. Changed for Rust on 2026-12-14: when both sides
//! are plain boxes, the arguments are partitioned by every face plane, each
//! cell is decided with an exact point test, and the kept cells next to each
//! plane are merged into one planar face per connected area, holes included.
//! That union of cells is exactly the boolean, so volume, area, centre of mass
//! and inertia come out exact. Everything else goes to `csg`, which extracts
//! the boundary of the CSG expression from its elementary surfaces. The result
//! always carries the recursive `SolidClass`, so a later `inside` test and a
//! later boolean can use it without rebuilding anything.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::collections::{HashMap, HashSet};

use kern_math::{Frame, Plane, Vec3};

use crate::error::ShapeError;
use crate::shape::{
    FaceDomain, FaceSurface, Shape, ShapeBuilder, Shell, SolidClass, Wire, WireKind, line_loop,
};

/// Which cells of the partitioned space belong to the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BooleanOp {
    /// `base` without every tool.
    Cut,
    /// `base` plus every tool.
    Fuse,
    /// The points in `base` and in every tool.
    Common,
}

impl BooleanOp {
    /// The word a recipe uses for this operation.
    pub fn name(self) -> &'static str {
        match self {
            Self::Cut => "cut",
            Self::Fuse => "fuse",
            Self::Common => "common",
        }
    }
}

/// The lowest and highest corner of a box.
type Box3 = (Vec3, Vec3);

/// The one box a shape must be for this operation.
fn one_box(shape: &Shape) -> Result<Box3, ShapeError> {
    let [solid] = shape.solids() else {
        return Err(ShapeError::UnsupportedSolid);
    };
    match &solid.class {
        SolidClass::Box { origin, size } => Ok((*origin, *origin + *size)),
        _ => Err(ShapeError::UnsupportedSolid),
    }
}

/// Apply `op` to a box `base` and box `tools`.
///
/// Every input must be exactly one solid whose class is still a box. The
/// result is a closed polyhedral solid built on the plane grid of all the
/// arguments; a result with no material is `ShapeError::EmptyResult`.
pub fn boolean(op: BooleanOp, base: &Shape, tools: &[Shape]) -> Result<Shape, ShapeError> {
    match boolean_impl(op, base, tools, true) {
        Err(ShapeError::EmptyResult) => Err(ShapeError::EmptyResult),
        // A helical wall the general builder cannot trim may still be carried
        // past the operation; if not, the first refusal is the answer.
        Err(first) => match crate::thread_carry::threaded_boolean(op, base, tools) {
            Some(Ok(shape)) => Ok(shape),
            Some(Err(_)) => Err(with_thread_advice(first)),
            None => Err(first),
        },
        Ok(shape) => Ok(shape),
    }
}

/// Say what a threaded solid can take when a boolean on one is refused.
fn with_thread_advice(error: ShapeError) -> ShapeError {
    match error {
        ShapeError::UnsupportedFeature { detail } => ShapeError::UnsupportedFeature {
            detail: format!(
                "{detail}; a threaded solid can be fused with, or cut by, bodies that stay clear \
                 of its grooves or cover an end of the thread completely, but it cannot be cut \
                 across its threads or used as a cutting tool. For a threaded hole, bore a plain \
                 hole and fuse in a tube with an internal thread"
            ),
        },
        other => other,
    }
}

/// The body of [`boolean`], with `distribute` false while resolving a
/// multi-solid base in one go for a fallback.
fn boolean_impl(
    op: BooleanOp,
    base: &Shape,
    tools: &[Shape],
    distribute: bool,
) -> Result<Shape, ShapeError> {
    if tools.is_empty() {
        return Err(ShapeError::InvalidParameter {
            name: "tools",
            value: 0.0,
            reason: "a boolean needs at least one tool",
        });
    }
    if op == BooleanOp::Cut
        && (has_bspline_face(base) || tools.iter().any(has_bspline_face))
        && let Some(result) = crate::curved::cut_coaxial_tubes(base, tools)?
    {
        return Ok(result);
    }
    // Cutting or intersecting a base that already holds several solids (for
    // example the pieces a tangent contact left, or a shape a previous cut
    // split) is distributive: `(A1 + A2) op T = (A1 op T) + (A2 op T)` because
    // the pieces have disjoint interiors. Doing each piece on its own keeps a
    // tool that meets one piece from re-deriving the tangent contacts between
    // the other pieces.
    // A union with an operand that holds several solids is also distributive.
    // Fusing one tool solid at a time lets a piece that is wholly inside the
    // base drop out (or a tangent contact between two pieces take the exact
    // class path) before the next piece is added.
    if distribute && op == BooleanOp::Fuse && tools.iter().any(|tool| tool.solids().len() > 1) {
        let distributed = (|| -> Result<Shape, ShapeError> {
            let mut current = base.clone();
            for tool in tools {
                if tool.solids().len() > 1 {
                    let mut pieces: Vec<(f64, Shape)> = (0..tool.solids().len())
                        .map(|index| {
                            let piece = crate::features::extract_solid(tool, index);
                            let volume = crate::mass_properties(&piece)
                                .map(|mass| mass.volume.abs())
                                .unwrap_or(0.0);
                            (volume, piece)
                        })
                        .collect();
                    pieces.sort_by(|a, b| b.0.total_cmp(&a.0));
                    for (_, piece) in pieces {
                        current = boolean(BooleanOp::Fuse, &current, &[piece])?;
                    }
                } else {
                    current = boolean(BooleanOp::Fuse, &current, std::slice::from_ref(tool))?;
                }
            }
            Ok(current)
        })();
        if let Ok(result) = distributed {
            return Ok(result);
        }
        // Pieces that meet the base only together can refuse when fused one
        // by one; let the unsplit path answer the same operation, keeping the
        // refusal from the unsplit path if it also cannot build it.
        return boolean_impl(op, base, tools, false);
    }
    if distribute && base.solids().len() > 1 && matches!(op, BooleanOp::Cut | BooleanOp::Common) {
        let mut parts = Vec::new();
        for index in 0..base.solids().len() {
            let piece = crate::features::extract_solid(base, index);
            match boolean(op, &piece, tools) {
                Ok(result) if !result.solids().is_empty() => parts.push(result),
                Ok(_) | Err(ShapeError::EmptyResult) => {}
                Err(_) => {
                    // A piece can refuse a tangent contact the unsplit base
                    // carries past the probe; let the unsplit path answer
                    // instead, so its named refusal and result stay
                    // unchanged.
                    return boolean_impl(op, base, tools, false);
                }
            }
        }
        if parts.is_empty() {
            return Err(ShapeError::EmptyResult);
        }
        return Ok(crate::features::merge_shapes(parts));
    }
    let base_box = one_box(base);
    let tool_boxes: Result<Vec<Box3>, ShapeError> = tools.iter().map(one_box).collect();
    match (base_box, tool_boxes) {
        (Ok(base_box), Ok(tool_boxes)) => {
            let class = boolean_class(op, base, tools)?;
            box_boolean(op, base_box, &tool_boxes, &class)
        }
        _ => {
            // A boolean of primitive operands keeps its exact recursive class
            // and takes the class-driven builder, as it always has. A fillet,
            // chamfer or shell result only has `SolidClass::General`, so the
            // operation takes the shape-driven builder: the surfaces come from
            // the operands' exact faces and membership from their shapes.
            let class = boolean_class(op, base, tools)?;
            if let Some(result) = box_class_fast_path(op, &class)? {
                return Ok(result);
            }
            if class_is_exact(&class) {
                crate::csg::build(&class)
            } else {
                // A compound whose leaves all still describe membership
                // exactly keeps that expression on the built solid, so later
                // membership tests (and later booleans) can use the cheap
                // class test instead of ray casting the B-rep.
                let stored = if class_is_evaluable(&class)
                    && std::iter::once(base)
                        .chain(tools)
                        .all(|shape| shape.solids().iter().all(|solid| solid.voids.is_empty()))
                {
                    class
                } else {
                    SolidClass::General
                };
                crate::csg::build_operands(op, base, tools, stored)
            }
        }
    }
}

/// Whether any face of the shape is a general B-spline patch.
fn has_bspline_face(shape: &Shape) -> bool {
    shape
        .faces()
        .iter()
        .any(|face| matches!(face.surface, FaceSurface::BSpline(_)))
}

/// Whether every leaf of the class is a primitive or a boolean of primitives.
fn class_is_exact(class: &SolidClass) -> bool {
    match class {
        SolidClass::General | SolidClass::ProfilePrism { .. } => false,
        SolidClass::Fuse(parts) | SolidClass::Common(parts) => parts.iter().all(class_is_exact),
        SolidClass::Cut(base, tools) => class_is_exact(base) && tools.iter().all(class_is_exact),
        _ => true,
    }
}

/// Whether every leaf of the class can answer a membership test without the
/// shape's faces.
fn class_is_evaluable(class: &SolidClass) -> bool {
    match class {
        SolidClass::General => false,
        SolidClass::Fuse(parts) | SolidClass::Common(parts) => parts.iter().all(class_is_evaluable),
        SolidClass::Cut(base, tools) => {
            class_is_evaluable(base) && tools.iter().all(class_is_evaluable)
        }
        _ => true,
    }
}

/// The recursive class of `op(base, tools)`.
fn boolean_class(op: BooleanOp, base: &Shape, tools: &[Shape]) -> Result<SolidClass, ShapeError> {
    let base_class = class_of_shape(base)?;
    let mut tool_classes = Vec::with_capacity(tools.len());
    for tool in tools {
        tool_classes.push(class_of_shape(tool)?);
    }
    let class = match op {
        BooleanOp::Cut => SolidClass::Cut(Box::new(base_class), tool_classes),
        BooleanOp::Fuse => {
            let mut parts = Vec::with_capacity(1 + tool_classes.len());
            parts.push(base_class);
            parts.extend(tool_classes);
            SolidClass::Fuse(parts)
        }
        BooleanOp::Common => {
            let mut parts = Vec::with_capacity(1 + tool_classes.len());
            parts.push(base_class);
            parts.extend(tool_classes);
            SolidClass::Common(parts)
        }
    };
    Ok(simplify_class(class))
}

/// Whether the exact solid `inner` lies wholly inside the exact solid `outer`.
///
/// Only the pairs the class simplifier can settle exactly are answered here:
/// axis-aligned boxes and a sphere around an axis-aligned box. A box inside a
/// sphere holds when all eight corners are in the closed ball, because the
/// squared distance is convex and reaches its maximum over a box at a corner.
fn class_contains(outer: &SolidClass, inner: &SolidClass) -> bool {
    match (outer, inner) {
        (
            SolidClass::Box {
                origin: outer_origin,
                size: outer_size,
            },
            SolidClass::Box {
                origin: inner_origin,
                size: inner_size,
            },
        ) => {
            let outer_high = *outer_origin + *outer_size;
            let inner_high = *inner_origin + *inner_size;
            let scale = 1.0
                + outer_high.x.abs()
                + outer_high.y.abs()
                + outer_high.z.abs()
                + outer_origin.x.abs()
                + outer_origin.y.abs()
                + outer_origin.z.abs();
            let eps = 1e-12 * scale;
            inner_origin.x >= outer_origin.x - eps
                && inner_origin.y >= outer_origin.y - eps
                && inner_origin.z >= outer_origin.z - eps
                && inner_high.x <= outer_high.x + eps
                && inner_high.y <= outer_high.y + eps
                && inner_high.z <= outer_high.z + eps
        }
        (SolidClass::Sphere { center, radius }, SolidClass::Box { origin, size }) => {
            let radius = *radius + 1e-12 * (1.0 + radius.abs());
            let limit = radius * radius;
            let high = *origin + *size;
            let mut inside = true;
            for x in [origin.x, high.x] {
                for y in [origin.y, high.y] {
                    for z in [origin.z, high.z] {
                        let offset = Vec3::new(x, y, z) - *center;
                        if offset.dot(offset) > limit * (1.0 + 1e-12) {
                            inside = false;
                        }
                    }
                }
            }
            inside
        }
        _ => false,
    }
}

/// Flatten nested unions or intersections so containment can be tested between
/// their primitive parts.
fn flatten_class(class: SolidClass, into: &mut Vec<SolidClass>, common: bool) {
    match class {
        SolidClass::Fuse(parts) if !common => {
            for part in parts {
                flatten_class(part, into, false);
            }
        }
        SolidClass::Common(parts) if common => {
            for part in parts {
                flatten_class(part, into, true);
            }
        }
        other => into.push(other),
    }
}

/// Remove redundant operands from a boolean class: a union part contained in
/// another part adds nothing, and an intersection part contained in another
/// part is already the answer. Keeping the class free of hidden operands also
/// keeps a later boolean from rebuilding surfaces that no result face uses
/// (for example a fused box wholly inside another box, or a box wholly inside
/// the sphere it was intersected with).
fn simplify_class(class: SolidClass) -> SolidClass {
    match class {
        SolidClass::Fuse(parts) => {
            let mut flat = Vec::new();
            for part in parts {
                flatten_class(simplify_class(part), &mut flat, false);
            }
            let mut kept: Vec<SolidClass> = Vec::new();
            for part in flat {
                if kept.iter().any(|other| class_contains(other, &part)) {
                    continue;
                }
                kept.retain(|other| !class_contains(&part, other));
                kept.push(part);
            }
            if kept.len() == 1 {
                kept.remove(0)
            } else {
                SolidClass::Fuse(kept)
            }
        }
        SolidClass::Common(parts) => {
            let mut flat = Vec::new();
            for part in parts {
                flatten_class(simplify_class(part), &mut flat, true);
            }
            let mut kept: Vec<SolidClass> = Vec::new();
            for part in flat {
                if kept.iter().any(|other| class_contains(&part, other)) {
                    continue;
                }
                kept.retain(|other| !class_contains(other, &part));
                kept.push(part);
            }
            if kept.len() == 1 {
                kept.remove(0)
            } else {
                SolidClass::Common(kept)
            }
        }
        SolidClass::Cut(base, tools) => SolidClass::Cut(
            Box::new(simplify_class(*base)),
            tools.into_iter().map(simplify_class).collect(),
        ),
        other => other,
    }
}

/// The class of a shape, which may be a boolean expression already.
fn class_of_shape(shape: &Shape) -> Result<SolidClass, ShapeError> {
    match shape.solids() {
        [] => Err(ShapeError::NoSolid),
        [one] => Ok(one.class.clone()),
        many => {
            let mut parts = Vec::with_capacity(many.len());
            for solid in many {
                parts.push(solid.class.clone());
            }
            Ok(SolidClass::Fuse(parts))
        }
    }
}

/// The box-only path: partition space by every argument's planes and keep the
/// cells the operation keeps.
fn box_boolean(
    op: BooleanOp,
    base: Box3,
    tool_boxes: &[Box3],
    class: &SolidClass,
) -> Result<Shape, ShapeError> {
    let xs = planes(base, tool_boxes, 0);
    let ys = planes(base, tool_boxes, 1);
    let zs = planes(base, tool_boxes, 2);
    let nx = xs.len() - 1;
    let ny = ys.len() - 1;
    let nz = zs.len() - 1;

    let mut inside = vec![false; nx * ny * nz];
    let cell = |i: usize, j: usize, k: usize| (i * ny + j) * nz + k;
    for i in 0..nx {
        for j in 0..ny {
            for k in 0..nz {
                let point = Vec3::new(
                    0.5 * (xs[i] + xs[i + 1]),
                    0.5 * (ys[j] + ys[j + 1]),
                    0.5 * (zs[k] + zs[k + 1]),
                );
                let in_base = inside_box(base, point);
                let in_tools = tool_boxes.iter().all(|&tool| inside_box(tool, point));
                let any_tool = tool_boxes.iter().any(|&tool| inside_box(tool, point));
                inside[cell(i, j, k)] = match op {
                    BooleanOp::Cut => in_base && !any_tool,
                    BooleanOp::Fuse => in_base || any_tool,
                    BooleanOp::Common => in_base && in_tools,
                };
            }
        }
    }
    assemble_box_result(class, [xs, ys, zs], inside)
}

/// Turn a classified plane grid into the merged-face box solid.
fn assemble_box_result(
    class: &SolidClass,
    grids: [Vec<f64>; 3],
    inside: Vec<bool>,
) -> Result<Shape, ShapeError> {
    let nx = grids[0].len() - 1;
    let ny = grids[1].len() - 1;
    let nz = grids[2].len() - 1;
    let cell = |i: usize, j: usize, k: usize| (i * ny + j) * nz + k;
    if !inside.iter().any(|&kept| kept) {
        return Err(ShapeError::EmptyResult);
    }

    // Group the kept cells into connected components: two cells belong
    // together when they share a face. Each component becomes one solid, so a
    // fuse of two boxes that do not touch is two solids.
    let mut parent: Vec<usize> = (0..inside.len()).collect();
    for i in 0..nx {
        for j in 0..ny {
            for k in 0..nz {
                let here = cell(i, j, k);
                if !inside[here] {
                    continue;
                }
                if i + 1 < nx && inside[cell(i + 1, j, k)] {
                    union(&mut parent, here, cell(i + 1, j, k));
                }
                if j + 1 < ny && inside[cell(i, j + 1, k)] {
                    union(&mut parent, here, cell(i, j + 1, k));
                }
                if k + 1 < nz && inside[cell(i, j, k + 1)] {
                    union(&mut parent, here, cell(i, j, k + 1));
                }
            }
        }
    }
    for index in 0..parent.len() {
        let root = root_of(&mut parent, index);
        parent[index] = root;
    }

    let counts = [nx, ny, nz];
    // Whether the cell with these grid indices is kept. A cell outside the
    // grid is not kept, so the outermost planes still become faces.
    let kept_cell = |[i, j, k]: [isize; 3]| -> bool {
        if i < 0 || j < 0 || k < 0 {
            return false;
        }
        let (i, j, k) = (i as usize, j as usize, k as usize);
        if i >= nx || j >= ny || k >= nz {
            return false;
        }
        inside[cell(i, j, k)]
    };

    // One merged face per plane side and per connected piece of kept cells,
    // not one quad per cell side. A straight run of a face has to be one edge:
    // a cut that only crosses a neighbouring face's plane used to leave a
    // vertex in the middle of an untouched corner edge, and a later fillet
    // could then not tell which edge to blend.
    let mut planes: Vec<PlaneFace> = Vec::new();
    for axis in 0..3 {
        let first = (axis + 1) % 3;
        let second = (axis + 2) % 3;
        let (wide, tall) = (counts[first], counts[second]);
        let mut cells = vec![false; wide * tall];
        let mut seen = vec![false; wide * tall];
        let mut piece = vec![false; wide * tall];
        for plane in 0..grids[axis].len() {
            for positive in [true, false] {
                cells.fill(false);
                for u in 0..wide {
                    for v in 0..tall {
                        let mut low = [0isize; 3];
                        let mut high = [0isize; 3];
                        low[first] = u as isize;
                        low[second] = v as isize;
                        high[first] = u as isize;
                        high[second] = v as isize;
                        low[axis] = plane as isize - 1;
                        high[axis] = plane as isize;
                        let low_kept = kept_cell(low);
                        let high_kept = kept_cell(high);
                        cells[u * tall + v] = if positive {
                            low_kept && !high_kept
                        } else {
                            high_kept && !low_kept
                        };
                    }
                }
                // A plane can hold pieces of two solids that do not touch, so
                // each piece becomes its own face and finds its own solid.
                seen.fill(false);
                for start in 0..cells.len() {
                    if !cells[start] || seen[start] {
                        continue;
                    }
                    piece.fill(false);
                    let mut stack = vec![start];
                    seen[start] = true;
                    piece[start] = true;
                    let mut source = None;
                    while let Some(index) = stack.pop() {
                        let (u, v) = (index / tall, index % tall);
                        if source.is_none() {
                            let mut kept = [0usize; 3];
                            kept[first] = u;
                            kept[second] = v;
                            kept[axis] = if positive { plane - 1 } else { plane };
                            source = Some(kept);
                        }
                        let neighbours = [
                            (u > 0).then(|| index - tall),
                            (u + 1 < wide).then(|| index + tall),
                            (v > 0).then(|| index - 1),
                            (v + 1 < tall).then(|| index + 1),
                        ];
                        for neighbour in neighbours.into_iter().flatten() {
                            if cells[neighbour] && !seen[neighbour] {
                                seen[neighbour] = true;
                                piece[neighbour] = true;
                                stack.push(neighbour);
                            }
                        }
                    }
                    let loops = trace_region(&piece, wide, tall);
                    if loops.is_empty() {
                        continue;
                    }
                    if let Some(source) = source {
                        planes.push(PlaneFace {
                            axis,
                            plane,
                            positive,
                            source,
                            loops,
                        });
                    }
                }
            }
        }
    }

    // The grid points where some face's boundary turns. A point in the middle
    // of a straight run is left out of a merged wire unless another face needs
    // it there, so two faces that meet still meet vertex for vertex.
    let mut corners: HashSet<[usize; 3]> = HashSet::new();
    for plane in &planes {
        for points in &plane.loops {
            for index in 0..points.len() {
                let previous = points[(index + points.len() - 1) % points.len()];
                let next = points[(index + 1) % points.len()];
                if !straight_through(previous, points[index], next) {
                    corners.insert(lattice_point(plane.axis, plane.plane, points[index]));
                }
            }
        }
    }

    let mut builder = ShapeBuilder::new();
    // One face list per component root, keyed in the order the roots appear.
    let mut components: Vec<(usize, Vec<usize>)> = Vec::new();
    for plane in &planes {
        let loops: Vec<Vec<(usize, usize)>> = plane
            .loops
            .iter()
            .map(|points| {
                points
                    .iter()
                    .copied()
                    .enumerate()
                    .filter(|&(index, point)| {
                        let previous = points[(index + points.len() - 1) % points.len()];
                        let next = points[(index + 1) % points.len()];
                        !straight_through(previous, point, next)
                            || corners.contains(&lattice_point(plane.axis, plane.plane, point))
                    })
                    .map(|(_, point)| point)
                    .collect()
            })
            .collect();
        let face = plane_face(&mut builder, plane, &loops, &grids)?;
        let root = parent[cell(plane.source[0], plane.source[1], plane.source[2])];
        match components.iter_mut().find(|(key, _)| *key == root) {
            Some((_, list)) => list.push(face),
            None => components.push((root, vec![face])),
        }
    }

    // A result with several solids cannot store the whole boolean class on
    // each solid: that class describes all the pieces together. A later
    // boolean distributes over a multi-solid base by extracting each solid and
    // rebuilding its class, so a copied whole-result class would rebuild the
    // whole result once per piece and double the mass. Each piece carries
    // `General` (membership read from its own faces) when there is more than
    // one; a single solid keeps the exact recursive class of the result.
    let several = components.len() > 1;
    for (_, faces) in components {
        let shell = Shell { faces };
        let solid_class = if several {
            SolidClass::General
        } else {
            class.clone()
        };
        builder.add_solid(shell, solid_class);
    }
    Ok(builder.finish())
}

/// Box leaves above which a nested union or cut of boxes is classified on
/// their shared plane grid with a difference-array coverage sweep instead of
/// the general CSG patch builder.
const BOX_FAST_PATH_LEAVES: usize = 2000;
/// Refuse the dense grid when its cells would take too much memory; such a
/// model falls back to the general builder.
const BOX_FAST_PATH_CELLS: usize = 8_000_000;

/// Classify a large nested union or cut of axis-aligned boxes directly on the
/// plane grid of all boxes.
///
/// Sequential pattern operations store their result as a nested class, so a
/// later pattern over a long fuse or cut sees a class whose leaves are
/// thousands of boxes. The general CSG builder searches every pair of
/// surfaces; on the shared box grid each box marks its block of cells in a 3D
/// difference array, so building `inside` costs O(boxes + grid) instead of
/// O(boxes * grid). Boxes themselves need no splitting: their faces are
/// already on the grid planes. Returns `None` when the class is not of this
/// shape or is too small for the sweep to matter.
fn box_class_fast_path(op: BooleanOp, class: &SolidClass) -> Result<Option<Shape>, ShapeError> {
    let (base, tools, union_all) = match op {
        BooleanOp::Fuse => {
            let mut boxes = Vec::new();
            if !flatten_box_fuse(class, &mut boxes) {
                return Ok(None);
            }
            if boxes.len() < BOX_FAST_PATH_LEAVES {
                return Ok(None);
            }
            let base = boxes[0];
            (base, boxes.split_off(1), true)
        }
        BooleanOp::Cut => {
            let mut tools = Vec::new();
            let Some(base) = flatten_box_cut(class, &mut tools) else {
                return Ok(None);
            };
            if tools.len() + 1 < BOX_FAST_PATH_LEAVES {
                return Ok(None);
            }
            (base, tools, false)
        }
        BooleanOp::Common => return Ok(None),
    };
    let all_boxes: Vec<Box3> = std::iter::once(base).chain(tools.iter().copied()).collect();
    let xs = planes(base, &all_boxes[1..], 0);
    let ys = planes(base, &all_boxes[1..], 1);
    let zs = planes(base, &all_boxes[1..], 2);
    let nx = xs.len() - 1;
    let ny = ys.len() - 1;
    let nz = zs.len() - 1;
    let Some(cells) = nx.checked_mul(ny).and_then(|n| n.checked_mul(nz)) else {
        return Ok(None);
    };
    if cells > BOX_FAST_PATH_CELLS {
        return Ok(None);
    }
    let mut scale = 1.0_f64;
    for &(low, high) in &all_boxes {
        for point in [low, high] {
            scale = scale
                .max(point.x.abs())
                .max(point.y.abs())
                .max(point.z.abs());
        }
    }
    let tolerance = 1e-12 * scale;
    let grids: [&[f64]; 3] = [&xs, &ys, &zs];
    let dims = [nx + 1, ny + 1, nz + 1];
    let mut counts = vec![0_i32; dims[0] * dims[1] * dims[2]];
    let index3 = |i: usize, j: usize, k: usize| (i * dims[1] + j) * dims[2] + k;
    let marked: &[Box3] = if union_all { &all_boxes } else { &tools };
    for &(low, high) in marked {
        let Some(lo) = grid_corner(grids, low, tolerance) else {
            return Ok(None);
        };
        let Some(hi) = grid_corner(grids, high, tolerance) else {
            return Ok(None);
        };
        if lo[0] >= hi[0] || lo[1] >= hi[1] || lo[2] >= hi[2] {
            continue;
        }
        for &(i, sign_i) in &[(lo[0], 1_i32), (hi[0], -1_i32)] {
            for &(j, sign_j) in &[(lo[1], 1_i32), (hi[1], -1_i32)] {
                for &(k, sign_k) in &[(lo[2], 1_i32), (hi[2], -1_i32)] {
                    counts[index3(i, j, k)] += sign_i * sign_j * sign_k;
                }
            }
        }
    }
    // Prefix sums along each axis turn corner marks into per-cell counts.
    for i in 0..dims[0] {
        for j in 0..dims[1] {
            for k in 1..dims[2] {
                let here = index3(i, j, k);
                let before = index3(i, j, k - 1);
                counts[here] += counts[before];
            }
        }
    }
    for i in 0..dims[0] {
        for j in 1..dims[1] {
            for k in 0..dims[2] {
                let here = index3(i, j, k);
                let before = index3(i, j - 1, k);
                counts[here] += counts[before];
            }
        }
    }
    for i in 1..dims[0] {
        for j in 0..dims[1] {
            for k in 0..dims[2] {
                let here = index3(i, j, k);
                let before = index3(i - 1, j, k);
                counts[here] += counts[before];
            }
        }
    }
    let mut inside = vec![false; cells];
    for i in 0..nx {
        for j in 0..ny {
            for k in 0..nz {
                let cover = counts[index3(i, j, k)];
                inside[(i * ny + j) * nz + k] = if union_all {
                    cover > 0
                } else {
                    let point = Vec3::new(
                        0.5 * (xs[i] + xs[i + 1]),
                        0.5 * (ys[j] + ys[j + 1]),
                        0.5 * (zs[k] + zs[k + 1]),
                    );
                    inside_box(base, point) && cover == 0
                };
            }
        }
    }
    Ok(Some(assemble_box_result(class, [xs, ys, zs], inside)?))
}

/// Flatten a nested union of boxes into its leaves.
fn flatten_box_fuse(class: &SolidClass, out: &mut Vec<Box3>) -> bool {
    match class {
        SolidClass::Box { origin, size } => {
            out.push((*origin, *origin + *size));
            true
        }
        SolidClass::Fuse(parts) => parts.iter().all(|part| flatten_box_fuse(part, out)),
        _ => false,
    }
}

/// Flatten a nested cut rooted at one box into the base box and every tool
/// box. Cutting a cut by more boxes removes the union of every tool, so the
/// nested tools are collected into one list.
fn flatten_box_cut(class: &SolidClass, tools: &mut Vec<Box3>) -> Option<Box3> {
    match class {
        SolidClass::Cut(base, parts) => {
            let base_box = flatten_box_cut(base, tools)?;
            for part in parts {
                match part {
                    SolidClass::Box { origin, size } => {
                        tools.push((*origin, *origin + *size));
                    }
                    _ => return None,
                }
            }
            Some(base_box)
        }
        SolidClass::Box { origin, size } => Some((*origin, *origin + *size)),
        _ => None,
    }
}

/// The grid corner index nearest `point`, when the grid has that corner.
fn grid_corner(grids: [&[f64]; 3], point: Vec3, tolerance: f64) -> Option<[usize; 3]> {
    let values = [point.x, point.y, point.z];
    let mut out = [0usize; 3];
    for axis in 0..3 {
        let grid = grids[axis];
        let value = values[axis];
        let pos = grid.partition_point(|&entry| entry < value);
        let mut best: Option<usize> = None;
        for candidate in [pos.saturating_sub(1), pos.min(grid.len() - 1)] {
            if (grid[candidate] - value).abs() <= 4.0 * tolerance
                && best.is_none_or(|current| {
                    (grid[candidate] - value).abs() < (grid[current] - value).abs()
                })
            {
                best = Some(candidate);
            }
        }
        out[axis] = best?;
    }
    Some(out)
}

/// The distinct coordinate values of every argument along one axis.
///
/// Coordinates that agree up to floating-point round-off are one plane. Two
/// boxes that meet on a shared face can write that face as `a + size` in one
/// operand and the literal corner in the next; those differ by an ulp, and a
/// grid that kept both would leave a zero-width sliver cell between them and
/// split the result into two shells touching face to face. A real gap (the
/// smallest tiny-gap case is a micrometre) is many orders above this
/// tolerance, so it stays a gap.
fn planes(base: Box3, tools: &[Box3], axis: usize) -> Vec<f64> {
    let mut values = Vec::with_capacity(2 + 2 * tools.len());
    let corner = |point: Vec3, axis: usize| match axis {
        0 => point.x,
        1 => point.y,
        _ => point.z,
    };
    values.push(corner(base.0, axis));
    values.push(corner(base.1, axis));
    for &(low, high) in tools {
        values.push(corner(low, axis));
        values.push(corner(high, axis));
    }
    let mut scale = 1.0_f64;
    for &(low, high) in std::iter::once(&base).chain(tools.iter()) {
        for point in [low, high] {
            scale = scale
                .max(point.x.abs())
                .max(point.y.abs())
                .max(point.z.abs());
        }
    }
    let tolerance = 1e-12 * scale;
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut distinct: Vec<f64> = Vec::with_capacity(values.len());
    let mut index = 0;
    while index < values.len() {
        let first = values[index];
        let mut sum = 0.0;
        let mut count = 0_usize;
        while index < values.len() && values[index] - first <= tolerance {
            sum += values[index];
            count += 1;
            index += 1;
        }
        distinct.push(sum / count as f64);
    }
    distinct
}

/// Whether `point` is inside (or on) a box.
fn inside_box((low, high): Box3, point: Vec3) -> bool {
    point.x >= low.x
        && point.x <= high.x
        && point.y >= low.y
        && point.y <= high.y
        && point.z >= low.z
        && point.z <= high.z
}

fn root_of(parent: &mut [usize], mut index: usize) -> usize {
    while parent[index] != index {
        parent[index] = parent[parent[index]];
        index = parent[index];
    }
    index
}

fn union(parent: &mut [usize], a: usize, b: usize) {
    let root_a = root_of(parent, a);
    let root_b = root_of(parent, b);
    if root_a != root_b {
        parent[root_b] = root_a;
    }
}

/// A grid point on a plane, in the two axes that span it.
type GridPoint = (usize, usize);

/// One walked side of a cell: where it starts, where it ends, and whether it
/// has been used by a loop already.
type Segment = (GridPoint, GridPoint, bool);

/// One boundary face of the partition: the merged kept area of one plane side.
struct PlaneFace {
    /// Axis the plane is perpendicular to: 0 for x, 1 for y, 2 for z.
    axis: usize,
    /// Index of the plane's value in that axis's grid.
    plane: usize,
    /// Whether the outward normal points along the positive axis.
    positive: bool,
    /// One kept cell next to the plane, to find the solid the face belongs to.
    source: [usize; 3],
    /// Boundary loops as grid-point indices in the two other axes, cyclic with
    /// the plane's axis.
    loops: Vec<Vec<(usize, usize)>>,
}

/// The lattice point of a grid point on a plane.
fn lattice_point(axis: usize, plane: usize, point: (usize, usize)) -> [usize; 3] {
    let mut corner = [0usize; 3];
    corner[axis] = plane;
    corner[(axis + 1) % 3] = point.0;
    corner[(axis + 2) % 3] = point.1;
    corner
}

/// Whether `from` -> `here` -> `to` continues in the same direction.
fn straight_through(from: (usize, usize), here: (usize, usize), to: (usize, usize)) -> bool {
    let inbound = (
        here.0 as isize - from.0 as isize,
        here.1 as isize - from.1 as isize,
    );
    let outbound = (
        to.0 as isize - here.0 as isize,
        to.1 as isize - here.1 as isize,
    );
    inbound.0 * outbound.1 - inbound.1 * outbound.0 == 0
        && inbound.0 * outbound.0 + inbound.1 * outbound.1 > 0
}

/// The boundary loops of a set of unit cells, as grid-point indices.
///
/// Each loop is walked with the cells on its left, so a loop around the outside
/// runs counter-clockwise and a loop around a hole runs clockwise. At a point
/// where two pieces of the set only touch diagonally the walk takes the
/// leftmost edge, which traces them as two loops sharing that point.
fn trace_region(cells: &[bool], wide: usize, tall: usize) -> Vec<Vec<(usize, usize)>> {
    let filled = |u: isize, v: isize| -> bool {
        if u < 0 || v < 0 {
            return false;
        }
        let (u, v) = (u as usize, v as usize);
        if u >= wide || v >= tall {
            return false;
        }
        cells[u * tall + v]
    };
    let mut segments: Vec<Segment> = Vec::new();
    for u in 0..wide {
        for v in 0..tall {
            if !cells[u * tall + v] {
                continue;
            }
            // The lower, upper, left and right side of this cell, each one
            // walked so that the cell is on its left.
            if !filled(u as isize, v as isize - 1) {
                segments.push(((u, v), (u + 1, v), false));
            }
            if !filled(u as isize, v as isize + 1) {
                segments.push(((u + 1, v + 1), (u, v + 1), false));
            }
            if !filled(u as isize - 1, v as isize) {
                segments.push(((u, v + 1), (u, v), false));
            }
            if !filled(u as isize + 1, v as isize) {
                segments.push(((u + 1, v), (u + 1, v + 1), false));
            }
        }
    }
    let mut leaving: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (index, segment) in segments.iter().enumerate() {
        leaving.entry(segment.0).or_default().push(index);
    }
    let mut starts: Vec<(usize, usize)> = leaving.keys().copied().collect();
    starts.sort_by_key(|&(u, v)| (v, u));
    let mut loops: Vec<Vec<(usize, usize)>> = Vec::new();
    for start in starts {
        while leaving
            .get(&start)
            .is_some_and(|list| list.iter().any(|&index| !segments[index].2))
        {
            let Some(&first) = leaving
                .get(&start)
                .and_then(|list| list.iter().find(|&&index| !segments[index].2))
            else {
                break;
            };
            let mut points = vec![start];
            let mut at = start;
            let mut current = first;
            let mut incoming: (isize, isize);
            loop {
                segments[current].2 = true;
                let to = segments[current].1;
                incoming = (to.0 as isize - at.0 as isize, to.1 as isize - at.1 as isize);
                at = to;
                if at == start {
                    break;
                }
                points.push(at);
                let next = leaving.get(&at).and_then(|list| {
                    let mut best: Option<(i32, usize)> = None;
                    for &index in list {
                        if segments[index].2 {
                            continue;
                        }
                        let to = segments[index].1;
                        let step = (to.0 as isize - at.0 as isize, to.1 as isize - at.1 as isize);
                        let rank = turn_rank(incoming, step);
                        if best.is_none_or(|(known, _)| rank > known) {
                            best = Some((rank, index));
                        }
                    }
                    best.map(|(_, index)| index)
                });
                let Some(next) = next else {
                    break;
                };
                current = next;
            }
            if points.len() >= 3 {
                loops.push(points);
            }
        }
    }
    loops
}

/// How far the walk turns from `incoming` to `outgoing`: 2 is a left turn, 1
/// straight on, 0 a right turn and 3 back the way it came.
fn turn_rank(incoming: (isize, isize), outgoing: (isize, isize)) -> i32 {
    let cross = incoming.0 * outgoing.1 - incoming.1 * outgoing.0;
    let dot = incoming.0 * outgoing.0 + incoming.1 * outgoing.1;
    if dot > 0 {
        1
    } else if cross > 0 {
        2
    } else if cross < 0 {
        0
    } else {
        3
    }
}

/// One merged planar face from loops of grid points on a plane.
fn plane_face(
    builder: &mut ShapeBuilder,
    plane: &PlaneFace,
    loops: &[Vec<(usize, usize)>],
    grids: &[Vec<f64>; 3],
) -> Result<usize, ShapeError> {
    let axis = plane.axis;
    let first = (axis + 1) % 3;
    let second = (axis + 2) % 3;
    let units = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), Vec3::Z];
    let normal = units[axis] * if plane.positive { 1.0 } else { -1.0 };
    // The plane's chart starts at the lowest grid point the region touches, so
    // an untouched face of an operand keeps that operand's own frame, and with
    // it the operand's name in `kern-script`.
    let mut min_u = usize::MAX;
    let mut min_v = usize::MAX;
    for &(u, v) in loops.iter().flatten() {
        min_u = min_u.min(u);
        min_v = min_v.min(v);
    }
    if loops.is_empty() {
        return Err(ShapeError::DegenerateEdge);
    }
    let mut origin = [0.0; 3];
    origin[axis] = grids[axis][plane.plane];
    origin[first] = grids[first][min_u];
    origin[second] = grids[second][min_v];
    let origin = Vec3::new(origin[0], origin[1], origin[2]);
    // A box's faces run along their chart X from the lowest corner: for the
    // side facing +X that is the next axis, for the side facing -X it is the
    // one after, so the chart X and Y swap over. A loop traced with the
    // material on its left is counter-clockwise about the outward normal, so a
    // negative-side loop is walked the other way round to match the swap.
    let chart_x = if plane.positive { first } else { second };
    let frame = Frame::with_x(origin, normal, units[chart_x])?;
    let mut world_loops: Vec<Vec<Vec3>> = Vec::with_capacity(loops.len());
    let mut chart_loops: Vec<Vec<(f64, f64)>> = Vec::with_capacity(loops.len());
    for points in loops {
        let mut points = points.clone();
        if !plane.positive {
            points.reverse();
        }
        let chart = points
            .iter()
            .map(|&(u, v)| {
                let across = grids[first][u] - grids[first][min_u];
                let along = grids[second][v] - grids[second][min_v];
                if plane.positive {
                    (across, along)
                } else {
                    (along, across)
                }
            })
            .collect();
        let world = points
            .iter()
            .map(|&(u, v)| {
                let mut coordinates = [0.0; 3];
                coordinates[axis] = grids[axis][plane.plane];
                coordinates[first] = grids[first][u];
                coordinates[second] = grids[second][v];
                Vec3::new(coordinates[0], coordinates[1], coordinates[2])
            })
            .collect();
        chart_loops.push(chart);
        world_loops.push(world);
    }
    // Every loop around the outside is counter-clockwise, every loop around a
    // hole clockwise; each hole belongs to the smallest outside loop round it.
    let areas: Vec<f64> = chart_loops
        .iter()
        .map(|points| signed_area(points))
        .collect();
    let mut order: Vec<(usize, Vec<usize>)> = (0..loops.len())
        .filter(|&index| areas[index] > 0.0)
        .map(|index| (index, Vec::new()))
        .collect();
    if order.is_empty() {
        return Err(ShapeError::DegenerateEdge);
    }
    for index in 0..loops.len() {
        if areas[index] >= 0.0 {
            continue;
        }
        let Some(inside) = loop_interior(&chart_loops[index]) else {
            return Err(ShapeError::DegenerateEdge);
        };
        let mut owner: Option<usize> = None;
        for (slot, &(outer, _)) in order.iter().enumerate() {
            if point_inside(inside, &chart_loops[outer])
                && owner.is_none_or(|best| areas[outer] < areas[order[best].0])
            {
                owner = Some(slot);
            }
        }
        let Some(slot) = owner else {
            return Err(ShapeError::DegenerateEdge);
        };
        order[slot].1.push(index);
    }
    let mut wires = Vec::with_capacity(loops.len());
    let mut chart = Vec::with_capacity(loops.len());
    for (outer, holes) in order {
        let members =
            std::iter::once((outer, true)).chain(holes.into_iter().map(|hole| (hole, false)));
        for (index, outside) in members {
            let vertices: Vec<_> = world_loops[index]
                .iter()
                .map(|&point| builder.vertex_at(point))
                .collect();
            let wire = line_loop(builder, &vertices)?;
            wires.push(Wire {
                outer: outside,
                kind: WireKind::Edges(wire),
            });
            chart.push(chart_loops[index].clone());
        }
    }
    Ok(builder.add_face(
        FaceSurface::Plane(Plane::new(frame)),
        FaceDomain::Trimmed { loops: chart },
        true,
        wires,
    ))
}

/// A point strictly inside a polygon, found by a scanline across its middle.
fn loop_interior(points: &[(f64, f64)]) -> Option<(f64, f64)> {
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for &(_, v) in points {
        low = low.min(v);
        high = high.max(v);
    }
    if !(low.is_finite() && high.is_finite() && high > low) {
        return None;
    }
    for fraction in [0.5, 0.25, 0.75, 0.375, 0.625, 0.1, 0.9] {
        let row = low + (high - low) * fraction;
        let mut crossings = Vec::new();
        for index in 0..points.len() {
            let (x0, y0) = points[index];
            let (x1, y1) = points[(index + 1) % points.len()];
            if (y0 <= row) == (y1 <= row) {
                continue;
            }
            let t = (row - y0) / (y1 - y0);
            crossings.push(x0 + (x1 - x0) * t);
        }
        crossings.sort_by(|a, b| a.total_cmp(b));
        let mut best: Option<(f64, f64)> = None;
        for pair in crossings.chunks_exact(2) {
            let width = pair[1] - pair[0];
            if width > 0.0 && best.is_none_or(|(known, _)| width > known) {
                best = Some((width, 0.5 * (pair[0] + pair[1])));
            }
        }
        if let Some((_, x)) = best {
            return Some((x, row));
        }
    }
    None
}

/// Whether `point` is inside the polygon, by the crossings rule.
fn point_inside(point: (f64, f64), polygon: &[(f64, f64)]) -> bool {
    let mut inside = false;
    for index in 0..polygon.len() {
        let (x0, y0) = polygon[index];
        let (x1, y1) = polygon[(index + 1) % polygon.len()];
        if (y0 > point.1) != (y1 > point.1) {
            let x = x0 + (point.1 - y0) * (x1 - x0) / (y1 - y0);
            if x > point.0 {
                inside = !inside;
            }
        }
    }
    inside
}

/// Twice the signed area of a polygon, positive when counter-clockwise.
fn signed_area(points: &[(f64, f64)]) -> f64 {
    let mut sum = 0.0;
    for i in 0..points.len() {
        let (x0, y0) = points[i];
        let (x1, y1) = points[(i + 1) % points.len()];
        sum += x0 * y1 - x1 * y0;
    }
    sum
}
