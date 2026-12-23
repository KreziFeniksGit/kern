//! Names and history for the shapes a recipe builds.
//!
//! Every face, edge and vertex of the result carries a name whose first part
//! is the operation that made it, for example `plate.zmax` or `hole.side`.
//! The name travels through a boolean by matching the exact surface (or curve,
//! or point) to the input entity, so it never depends on the order the
//! boolean happens to store faces in, nor on memory addresses. An entity with
//! no ancestor in the inputs is named after the operation that generated it.
//!
//! This is the AI-facing layer of the kernel: a check or an error can point at
//! `hole3.side` and the operation on line 42 that made it.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::f64::consts::TAU;

use kern_math::{Plane, Vec3};
use kern_topo::{
    FaceDomain, FaceId, FaceSurface, Shape, face_region_loops, face_triangles,
    region_interior_points,
};

use crate::error::KernelError;
use crate::recipe::{Op, OpKind, Recipe, build_all, result_line, validation_failure};

/// Why an input entity disappeared, or how many of them survived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputHistory {
    /// The id of the input operation.
    pub id: String,
    /// How many of its faces still exist in the output.
    pub kept: usize,
    /// How many faces it had.
    pub total: usize,
}

/// What one operation did to its inputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpHistory {
    /// The operation's id.
    pub id: String,
    /// The operation's word, such as `cut`.
    pub kind: &'static str,
    /// The script line.
    pub line: u32,
    /// For a derived shape, one entry per input; empty for a primitive.
    pub inputs: Vec<InputHistory>,
    /// Faces that are on no input surface (a fillet wall, a traced cut wall).
    /// For a primitive, the number of faces it made.
    pub new_faces: usize,
}

/// The result of a recipe with every entity named, plus the history of each
/// operation.
#[derive(Debug, Clone)]
pub struct History {
    /// The id of the result operation.
    pub result_id: String,
    /// The script line of the result operation.
    pub result_line: u32,
    /// The validated result shape.
    pub shape: Shape,
    /// The mass properties integrated while validating the result.
    pub mass: kern_topo::MassProperties,
    /// One name per face, in face-id order.
    pub face_names: Vec<String>,
    /// One name per edge, in edge-id order.
    pub edge_names: Vec<String>,
    /// One name per vertex, in vertex-id order.
    pub vertex_names: Vec<String>,
    /// Every operation, in recipe order.
    pub ops: Vec<OpHistory>,
}

impl History {
    /// The face id called `name`, if the result has it.
    pub fn face_named(&self, name: &str) -> Option<usize> {
        self.face_names
            .iter()
            .position(|candidate| candidate == name)
    }

    /// The script line of the operation that made the entity called `name`.
    ///
    /// A name starts with the id of the operation that made it, so the line is
    /// the line of that operation. Returns `None` when the name is not one of
    /// the result's faces.
    pub fn face_line(&self, name: &str) -> Option<u32> {
        self.face_named(name)?;
        let origin = name.split_once('.').map_or(name, |(origin, _)| origin);
        self.ops.iter().find(|op| op.id == origin).map(|op| op.line)
    }

    /// A short plain-text report: the result, its named faces, and what each
    /// operation kept or made.
    ///
    /// The report is a few lines, not a dump: an agent pays for every token.
    pub fn report(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "result {} (line {}): {} solid(s), {} faces, {} edges, {} vertices\n",
            self.result_id,
            self.result_line,
            self.shape.solid_count(),
            self.face_names.len(),
            self.edge_names.len(),
            self.vertex_names.len(),
        ));
        out.push_str("faces:\n");
        for name in &self.face_names {
            out.push_str(&format!("  {name}\n"));
        }
        out.push_str("history:\n");
        for op in &self.ops {
            if op.inputs.is_empty() {
                out.push_str(&format!(
                    "  {} {} (line {}): {} faces\n",
                    op.kind, op.id, op.line, op.new_faces
                ));
                continue;
            }
            let parts: Vec<String> = op
                .inputs
                .iter()
                .map(|input| format!("{} keeps {}/{} faces", input.id, input.kept, input.total))
                .collect();
            out.push_str(&format!(
                "  {} {} (line {}): {}; {} new face(s)\n",
                op.kind,
                op.id,
                op.line,
                parts.join(", "),
                op.new_faces
            ));
        }
        out
    }
}

/// A shape together with the name of every entity.
struct NamedShape {
    shape: Shape,
    faces: Vec<String>,
    edges: Vec<String>,
    vertices: Vec<String>,
    cache: RefCell<FaceCache>,
}

/// The expensive per-face lookups done while matching output faces to their
/// input faces. A boolean result can have several faces on one input surface
/// and one output face can match several inputs; triangulating a trimmed face
/// is the costly part, so each face is triangulated and sampled once.
/// A face triangle in the surface's `(u, v)` chart.
type ChartTriangle = [(f64, f64); 3];

#[derive(Default)]
struct FaceCache {
    samples: Vec<Option<Vec<Vec3>>>,
    triangles: Vec<Option<Vec<ChartTriangle>>>,
}

impl FaceCache {
    fn for_shape(shape: &Shape) -> Self {
        let count = shape.faces().len();
        Self {
            samples: vec![None; count],
            triangles: vec![None; count],
        }
    }

    fn triangles(&mut self, shape: &Shape, face_id: FaceId) -> Option<Vec<ChartTriangle>> {
        if let Some(cached) = &self.triangles[face_id] {
            return Some(cached.clone());
        }
        let triangles = face_triangles(shape, face_id).ok()?;
        self.triangles[face_id] = Some(triangles.clone());
        Some(triangles)
    }

    fn samples(&mut self, shape: &Shape, face_id: FaceId) -> Vec<Vec3> {
        if let Some(cached) = &self.samples[face_id] {
            return cached.clone();
        }
        let points = face_samples(shape, face_id, self);
        self.samples[face_id] = Some(points.clone());
        points
    }
}

/// Build a recipe, name every entity of the result, and record the history.
pub fn build_history(recipe: &Recipe) -> Result<History, KernelError> {
    let mut shapes: Vec<Option<(String, Shape)>> =
        build_all(recipe)?.into_iter().map(Some).collect();
    let mut named: Vec<NamedShape> = Vec::with_capacity(recipe.ops.len());
    let mut ops: Vec<OpHistory> = Vec::with_capacity(recipe.ops.len());

    for (index, op) in recipe.ops.iter().enumerate() {
        let Some((_, shape)) = shapes[index].take() else {
            return Err(KernelError::bad_input(
                &op.id,
                op.line,
                "the operation's shape was not built.".to_string(),
            ));
        };
        let input_ids = op.kind.inputs();
        if input_ids.is_empty() {
            let faces = primitive_face_names(op, &shape);
            let made = faces.len();
            named.push(named_with(op, shape, faces));
            ops.push(OpHistory {
                id: op.id.clone(),
                kind: op.kind.name(),
                line: op.line,
                inputs: Vec::new(),
                new_faces: made,
            });
            continue;
        }

        let inputs: Vec<&NamedShape> = input_ids
            .iter()
            .filter_map(|id| {
                recipe
                    .ops
                    .iter()
                    .position(|candidate| candidate.id == *id)
                    .and_then(|position| named.get(position))
            })
            .collect();
        let mut covered: Vec<Vec<bool>> = inputs
            .iter()
            .map(|input| vec![false; input.shape.faces().len()])
            .collect();
        let mut faces: Vec<String> = Vec::with_capacity(shape.faces().len());
        let mut new_faces = 0;
        let mut output_cache = FaceCache::for_shape(&shape);
        // A boolean can only keep, split or drop its operands' faces, so an
        // output face on a surface that only one input face carries is always
        // a piece of that face. Other operations can create a new face on a
        // surface another face already lies on, so they run the region test.
        let subset_shortcut = matches!(
            op.kind,
            OpKind::Cut { .. } | OpKind::Fuse { .. } | OpKind::Common { .. }
        );
        for (face_id, face) in shape.faces().iter().enumerate() {
            match inherited_face(
                &shape,
                face_id,
                &face.surface,
                &inputs,
                &mut covered,
                &mut output_cache,
                subset_shortcut,
            ) {
                Some(name) => faces.push(name),
                None => {
                    new_faces += 1;
                    faces.push(format!("{}.{}", op.id, face.surface.kind()));
                }
            }
        }
        let mut inputs_history = Vec::with_capacity(inputs.len());
        for (index, (id, input)) in input_ids.iter().zip(&inputs).enumerate() {
            inputs_history.push(InputHistory {
                id: (*id).to_string(),
                kept: covered[index].iter().filter(|seen| **seen).count(),
                total: input.faces.len(),
            });
        }
        dedupe(&mut faces, &face_keys(&shape));
        let mut edges: Vec<String> = Vec::with_capacity(shape.edges().len());
        for edge in shape.edges() {
            match inherited_edge(&edge.curve, &inputs) {
                Some(name) => edges.push(name),
                None => edges.push(format!("{}.edge", op.id)),
            }
        }
        dedupe(&mut edges, &edge_keys(&shape));
        let mut vertices: Vec<String> = Vec::with_capacity(shape.vertices().len());
        for vertex in shape.vertices() {
            match inherited_vertex(vertex.point, &inputs) {
                Some(name) => vertices.push(name),
                None => vertices.push(format!("{}.vertex", op.id)),
            }
        }
        dedupe(&mut vertices, &vertex_keys(&shape));

        // Keep the triangles and samples already computed for this shape so
        // naming the next operation can test its input faces without
        // triangulating them again.
        named.push(NamedShape {
            shape,
            faces,
            edges,
            vertices,
            cache: RefCell::new(output_cache),
        });
        ops.push(OpHistory {
            id: op.id.clone(),
            kind: op.kind.name(),
            line: op.line,
            inputs: inputs_history,
            new_faces,
        });
    }

    let result_id = recipe
        .result_id()
        .ok_or_else(|| KernelError::bad_input("", 0, "the recipe has no operations to name."))?;
    let position = recipe
        .ops
        .iter()
        .position(|op| op.id == result_id)
        .ok_or_else(|| {
            KernelError::unknown_reference(
                result_id,
                0,
                format!("the recipe asks for the result '{result_id}', but it was not built."),
            )
        })?;
    let result = named.swap_remove(position);
    let line = result_line(recipe, result_id);
    let (_, mass) = kern_topo::validate_with_mass(&result.shape).map_err(|error| {
        let refusal = validation_failure(result_id, line, error);
        crate::suggest::blame_outline(recipe, refusal)
    })?;

    Ok(History {
        result_id: result_id.to_string(),
        result_line: line,
        shape: result.shape,
        mass,
        face_names: result.faces,
        edge_names: result.edges,
        vertex_names: result.vertices,
        ops,
    })
}

/// The name of every face of a primitive, from its surface and the operation's
/// own frame. A primitive never depends on face order.
fn primitive_face_names(op: &Op, shape: &Shape) -> Vec<String> {
    shape
        .faces()
        .iter()
        .map(|face| {
            let role = match (&face.surface, &op.kind) {
                (FaceSurface::Plane(plane), OpKind::Box { .. }) => box_plane_name(plane),
                (
                    FaceSurface::Plane(plane),
                    OpKind::Cylinder {
                        height, at, dir, ..
                    },
                ) if !dir_is_zero(*dir) => cap_name(*at, *dir, *height, plane.frame().origin()),
                (
                    FaceSurface::Plane(plane),
                    OpKind::Cone {
                        height, at, dir, ..
                    },
                ) if !dir_is_zero(*dir) => cap_name(*at, *dir, *height, plane.frame().origin()),
                (FaceSurface::Plane(plane), OpKind::Prism { vector, .. })
                    if !dir_is_zero(*vector) && plane_is_cap(plane, *vector) =>
                {
                    cap_name([0.0, 0.0, 0.0], *vector, 1.0, plane.frame().origin())
                }
                (FaceSurface::Cylinder(_), _) => "side".to_string(),
                (FaceSurface::Cone(_), _) => "side".to_string(),
                (FaceSurface::Sphere(_), _) => "surface".to_string(),
                (FaceSurface::Torus(_), _) => "surface".to_string(),
                (FaceSurface::BSpline(_), _) => "surface".to_string(),
                (FaceSurface::Plane(_), OpKind::Prism { .. }) => "side".to_string(),
                (FaceSurface::Plane(_), _) => "cap".to_string(),
            };
            format!("{}.{}", op.id, role)
        })
        .collect()
}

/// The dominant axis of a box plane's normal, with `min` for a negative normal.
fn box_plane_name(plane: &Plane) -> String {
    let normal = plane.frame().z();
    let (x, y, z) = (normal.x.abs(), normal.y.abs(), normal.z.abs());
    let (axis, value) = if x >= y && x >= z {
        ("x", normal.x)
    } else if y >= z {
        ("y", normal.y)
    } else {
        ("z", normal.z)
    };
    format!("{axis}{}", if value >= 0.0 { "max" } else { "min" })
}

fn plane_is_cap(plane: &Plane, vector: [f64; 3]) -> bool {
    let normal = plane.frame().z();
    let vector = Vec3::new(vector[0], vector[1], vector[2]);
    let along = vector.norm();
    along > 0.0 && (normal.dot(vector).abs() / along) > 0.9
}

fn dir_is_zero(vector: [f64; 3]) -> bool {
    let vector = Vec3::new(vector[0], vector[1], vector[2]);
    !vector.is_finite() || vector.norm() == 0.0
}

/// `bottom` or `top` for a plane cap of a body growing along `dir`.
fn cap_name(at: [f64; 3], dir: [f64; 3], height: f64, origin: Vec3) -> String {
    let at = Vec3::new(at[0], at[1], at[2]);
    let dir = Vec3::new(dir[0], dir[1], dir[2]);
    let unit = dir * (1.0 / dir.norm());
    let base = at.dot(unit);
    let top = (at + unit * height).dot(unit);
    let plane = origin.dot(unit);
    if (plane - base).abs() <= (plane - top).abs() {
        "bottom".to_string()
    } else {
        "top".to_string()
    }
}

fn named_with(op: &Op, shape: Shape, mut faces: Vec<String>) -> NamedShape {
    dedupe(&mut faces, &face_keys(&shape));
    let mut edges: Vec<String> = (0..shape.edges().len())
        .map(|_| format!("{}.edge", op.id))
        .collect();
    dedupe(&mut edges, &edge_keys(&shape));
    let mut vertices: Vec<String> = (0..shape.vertices().len())
        .map(|_| format!("{}.vertex", op.id))
        .collect();
    dedupe(&mut vertices, &vertex_keys(&shape));
    let cache = RefCell::new(FaceCache::for_shape(&shape));
    NamedShape {
        shape,
        faces,
        edges,
        vertices,
        cache,
    }
}

/// The name of the input face whose region this output face covers.
///
/// Matching the exact surface is not enough. A boolean may re-frame a plane
/// that two operands share (both cheeks of the motor mount sit on `x = 182`),
/// so the bottom cheek's output face carries the top cheek's plane struct and
/// would inherit `cheek_top.*`. The regions still differ, so the surface match
/// is only a candidate filter and the face must also share area with the input
/// face.
#[allow(clippy::too_many_arguments)]
fn inherited_face(
    shape: &Shape,
    face_id: FaceId,
    surface: &FaceSurface,
    inputs: &[&NamedShape],
    covered: &mut [Vec<bool>],
    output_cache: &mut FaceCache,
    subset_shortcut: bool,
) -> Option<String> {
    let mut candidates: Vec<(usize, usize)> = Vec::new();
    for (index, input) in inputs.iter().enumerate() {
        for (source, face) in input.shape.faces().iter().enumerate() {
            if same_surface(&face.surface, surface) {
                candidates.push((index, source));
            }
        }
    }
    // An output face of a boolean on a surface that only one input face
    // carries can only be a piece of that face; no region test (and no
    // triangulation of the trimmed face) is needed to name it. Only when
    // several inputs share one surface must the regions decide which one the
    // output face came from.
    if subset_shortcut {
        if let [(index, source)] = candidates.as_slice() {
            covered[*index][*source] = true;
            return Some(inputs[*index].faces[*source].clone());
        }
    }
    let mut names: Vec<&str> = Vec::new();
    let mut samples: Option<Vec<Vec3>> = None;
    for (index, source) in candidates {
        let input = inputs[index];
        let points = samples.get_or_insert_with(|| output_cache.samples(shape, face_id));
        let mut input_cache = input.cache.borrow_mut();
        if shares_region(points, &input.shape, source, &mut input_cache) {
            covered[index][source] = true;
            names.push(&input.faces[source]);
        }
    }
    names.sort_unstable();
    names.first().map(|name| (*name).to_string())
}

/// Whether two surfaces are the same point set, ignoring how each one is
/// parameterized or where its frame's origin happens to sit.
fn same_surface(one: &FaceSurface, two: &FaceSurface) -> bool {
    const TOLERANCE: f64 = 1e-8;
    match (one, two) {
        (FaceSurface::Plane(one), FaceSurface::Plane(two)) => {
            let normal = one.frame().z();
            normal.dot(two.frame().z()).abs() >= 1.0 - 1e-12
                && (two.frame().origin() - one.frame().origin())
                    .dot(normal)
                    .abs()
                    <= TOLERANCE * (1.0 + one.frame().origin().norm())
        }
        (FaceSurface::Cylinder(one), FaceSurface::Cylinder(two)) => {
            (one.radius() - two.radius()).abs() <= TOLERANCE * one.radius().max(1.0)
                && same_axis_line(one.frame(), two.frame())
        }
        (FaceSurface::Cone(one), FaceSurface::Cone(two)) => {
            let (radius, angle) = one.shape();
            let (other_radius, other_angle) = two.shape();
            let axis = one.frame().z();
            let same_side = axis.dot(two.frame().z());
            (radius - other_radius).abs() <= TOLERANCE * radius.max(1.0)
                && (angle - other_angle * same_side.signum()).abs() <= TOLERANCE
                && same_axis_line(one.frame(), two.frame())
                && (cone_apex(one) - cone_apex(two)).norm()
                    <= TOLERANCE * (1.0 + cone_apex(one).norm())
        }
        (FaceSurface::Sphere(one), FaceSurface::Sphere(two)) => {
            one.frame().origin().distance(two.frame().origin()) <= TOLERANCE
                && (one.radius() - two.radius()).abs() <= TOLERANCE * one.radius().max(1.0)
        }
        (FaceSurface::Torus(one), FaceSurface::Torus(two)) => {
            let (major, minor) = one.radii();
            let (other_major, other_minor) = two.radii();
            (major - other_major).abs() <= TOLERANCE * major.max(1.0)
                && (minor - other_minor).abs() <= TOLERANCE * minor.max(1.0)
                && same_axis_line(one.frame(), two.frame())
        }
        _ => false,
    }
}

/// Whether two frames describe the same line as their Z axis.
fn same_axis_line(one: &kern_math::Frame, two: &kern_math::Frame) -> bool {
    const TOLERANCE: f64 = 1e-8;
    let axis = one.z();
    if axis.dot(two.z()).abs() < 1.0 - 1e-12 {
        return false;
    }
    let delta = two.origin() - one.origin();
    (delta - axis * delta.dot(axis)).norm() <= TOLERANCE * (1.0 + delta.norm())
}

fn cone_apex(cone: &kern_math::Cone) -> Vec3 {
    let (radius, half_angle) = cone.shape();
    cone.frame().origin() - cone.frame().z() * (radius / half_angle.tan())
}

/// Whether the output face and the input face have area in common.
///
/// One interior point of the output face is enough: a boolean can only keep,
/// split or drop an input face, so a surviving output face always lies inside
/// one of the input regions. Sampling several triangles keeps the test honest
/// for a face split into a thin sliver plus a broad piece.
fn shares_region(
    points: &[Vec3],
    input: &Shape,
    input_face: FaceId,
    input_cache: &mut FaceCache,
) -> bool {
    for &point in points {
        if input_contains(input, input_face, point, input_cache) {
            return true;
        }
    }
    false
}

/// A handful of points strictly inside a face, in world space.
fn face_samples(shape: &Shape, face_id: FaceId, cache: &mut FaceCache) -> Vec<Vec3> {
    let face = shape.face(face_id);
    let mut points = Vec::new();
    // A trimmed face only needs a few interior points here. Scanning its
    // stored chart loops finds them without ear-clipping a region that can
    // have hundreds of holes; the levels are the same even-odd region the
    // triangulator covers.
    if matches!(face.domain, FaceDomain::Trimmed { .. }) {
        if let Ok(loops) = face_region_loops(shape, face_id) {
            for (u, v) in region_interior_points(&loops, 16) {
                if let Ok(point) = face.surface.point(u, v) {
                    points.push(point);
                }
            }
        }
    }
    if points.is_empty() {
        if let Some(mut triangles) = cache.triangles(shape, face_id) {
            triangles.sort_by(|a, b| {
                triangle_area(b)
                    .partial_cmp(&triangle_area(a))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            for triangle in triangles.into_iter().take(16) {
                let [a, b, c] = triangle;
                let u = (a.0 + b.0 + c.0) / 3.0;
                let v = (a.1 + b.1 + c.1) / 3.0;
                if let Ok(point) = face.surface.point(u, v) {
                    points.push(point);
                }
            }
        }
    }
    if points.is_empty() {
        // A whole sphere or torus has no trim to triangulate.
        if let Ok(point) = face.surface.point(0.0, 0.0) {
            points.push(point);
        }
    }
    points
}

fn triangle_area(triangle: &[(f64, f64); 3]) -> f64 {
    let [a, b, c] = *triangle;
    ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).abs()
}

/// Whether `point` lies on the face's surface inside its region.
fn input_contains(input: &Shape, face_id: FaceId, point: Vec3, cache: &mut FaceCache) -> bool {
    let face = input.face(face_id);
    let Ok(projection) = face.surface.project_point(point) else {
        return false;
    };
    let (u, v) = (projection.u, projection.v);
    let periodic_u = !matches!(face.surface, FaceSurface::Plane(_));
    let periodic_v = matches!(face.surface, FaceSurface::Torus(_));
    match &face.domain {
        FaceDomain::Rectangle { u0, u1, v0, v1 } => {
            in_interval(u, *u0, *u1, periodic_u) && in_interval(v, *v0, *v1, periodic_v)
        }
        FaceDomain::Disk { radius } => u * u + v * v <= radius * radius * (1.0 + 1e-9) + 1e-12,
        FaceDomain::Annulus { inner, outer } => {
            let squared = u * u + v * v;
            squared >= inner * inner * (1.0 - 1e-9) - 1e-12
                && squared <= outer * outer * (1.0 + 1e-9) + 1e-12
        }
        FaceDomain::Polygon { points } => point_in_polygon(points, u, v),
        FaceDomain::Whole => true,
        FaceDomain::Trimmed { .. } => cache.triangles(input, face_id).is_some_and(|triangles| {
            triangles
                .iter()
                .any(|triangle| point_in_triangle(triangle, u, v, periodic_u, periodic_v))
        }),
        FaceDomain::Complement { loops } => !loops
            .iter()
            .any(|points| point_in_polygon_wrapped(points, u, v, periodic_u, periodic_v)),
    }
}

fn in_interval(value: f64, low: f64, high: f64, periodic: bool) -> bool {
    let slack = 1e-6 * (1.0 + value.abs() + low.abs() + high.abs());
    if value >= low - slack && value <= high + slack {
        return true;
    }
    if !periodic || high - low >= TAU - slack {
        return periodic && high - low >= TAU - slack;
    }
    let base = ((value - low) / TAU).floor();
    [base - 1.0, base, base + 1.0].iter().any(|&shift| {
        let moved = value - shift * TAU;
        moved >= low - slack && moved <= high + slack
    })
}

fn point_in_polygon(points: &[(f64, f64)], u: f64, v: f64) -> bool {
    let mut inside = false;
    let mut previous = points.len().wrapping_sub(1);
    for current in 0..points.len() {
        let (a, b) = (points[current], points[previous]);
        if (a.1 > v) != (b.1 > v) && u < (b.0 - a.0) * (v - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
        previous = current;
    }
    inside
}

fn point_in_polygon_wrapped(
    points: &[(f64, f64)],
    u: f64,
    v: f64,
    periodic_u: bool,
    periodic_v: bool,
) -> bool {
    for du in turns(periodic_u) {
        for dv in turns(periodic_v) {
            if point_in_polygon(points, u + du * TAU, v + dv * TAU) {
                return true;
            }
        }
    }
    false
}

fn point_in_triangle(
    triangle: &[(f64, f64); 3],
    u: f64,
    v: f64,
    periodic_u: bool,
    periodic_v: bool,
) -> bool {
    for du in turns(periodic_u) {
        for dv in turns(periodic_v) {
            let (u, v) = (u + du * TAU, v + dv * TAU);
            let [a, b, c] = *triangle;
            let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
            if area.abs() <= 1e-15 {
                continue;
            }
            let first = ((b.0 - u) * (c.1 - v) - (b.1 - v) * (c.0 - u)) / area;
            let second = ((c.0 - u) * (a.1 - v) - (c.1 - v) * (a.0 - u)) / area;
            let third = 1.0 - first - second;
            if first >= -1e-9 && second >= -1e-9 && third >= -1e-9 {
                return true;
            }
        }
    }
    false
}

fn turns(periodic: bool) -> &'static [f64] {
    if periodic { &[-1.0, 0.0, 1.0] } else { &[0.0] }
}

fn inherited_edge(curve: &kern_topo::EdgeCurve, inputs: &[&NamedShape]) -> Option<String> {
    let mut names: Vec<&str> = Vec::new();
    for input in inputs {
        for (edge, name) in input.shape.edges().iter().zip(&input.edges) {
            if &edge.curve == curve {
                names.push(name);
            }
        }
    }
    names.sort_unstable();
    names.first().map(|name| (*name).to_string())
}

fn inherited_vertex(point: Vec3, inputs: &[&NamedShape]) -> Option<String> {
    let mut names: Vec<&str> = Vec::new();
    for input in inputs {
        for (vertex, name) in input.shape.vertices().iter().zip(&input.vertices) {
            if (vertex.point - point).norm() <= 1e-9 {
                names.push(name);
            }
        }
    }
    names.sort_unstable();
    names.first().map(|name| (*name).to_string())
}

/// Add `#2`, `#3`, ... to repeated names, ordering the group by geometry so
/// the suffix never depends on arena order.
fn dedupe(names: &mut [String], keys: &[String]) {
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, name) in names.iter().enumerate() {
        groups.entry(name.clone()).or_default().push(index);
    }
    for (name, indices) in groups {
        if indices.len() <= 1 {
            continue;
        }
        let mut ordered = indices;
        ordered.sort_by(|a, b| keys[*a].cmp(&keys[*b]));
        for (number, index) in ordered.into_iter().enumerate().skip(1) {
            names[index] = format!("{name}#{}", number + 1);
        }
    }
}

fn face_keys(shape: &Shape) -> Vec<String> {
    (0..shape.faces().len())
        .map(|id| {
            let face = shape.face(id);
            let (u, v) = face_center(face);
            let (kind, frame) = match &face.surface {
                FaceSurface::Plane(plane) => ("plane", plane.frame().origin()),
                FaceSurface::Cylinder(cylinder) => ("cylinder", cylinder.frame().origin()),
                FaceSurface::Cone(cone) => ("cone", cone.frame().origin()),
                FaceSurface::Sphere(sphere) => ("sphere", sphere.frame().origin()),
                FaceSurface::Torus(torus) => ("torus", torus.frame().origin()),
                FaceSurface::BSpline(_) => ("b-spline surface", Vec3::ZERO),
            };
            format!(
                "{kind}:{:.9}:{:.9}:{:.9}:{:.9}:{:.9}",
                frame.x, frame.y, frame.z, u, v
            )
        })
        .collect()
}

/// A point in the face's parameter space that lies inside the region, used
/// only to order two faces with the same name consistently.
fn face_center(face: &kern_topo::Face) -> (f64, f64) {
    match &face.domain {
        FaceDomain::Rectangle { u0, u1, v0, v1 } => (0.5 * (u0 + u1), 0.5 * (v0 + v1)),
        FaceDomain::Disk { .. } | FaceDomain::Whole => (0.0, 0.0),
        FaceDomain::Annulus { inner, outer } => (0.5 * (inner + outer), 0.0),
        FaceDomain::Polygon { points } => mean(points),
        FaceDomain::Trimmed { loops } | FaceDomain::Complement { loops } => {
            loops.first().map_or((0.0, 0.0), |points| mean(points))
        }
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

fn edge_keys(shape: &Shape) -> Vec<String> {
    (0..shape.edges().len())
        .map(|id| {
            let edge = shape.edge(id);
            let middle = 0.5 * (edge.first + edge.last);
            match edge.curve.point(middle) {
                Ok(point) => format!("{:.9}:{:.9}:{:.9}", point.x, point.y, point.z),
                Err(_) => String::new(),
            }
        })
        .collect()
}

fn vertex_keys(shape: &Shape) -> Vec<String> {
    shape
        .vertices()
        .iter()
        .map(|vertex| {
            format!(
                "{:.9}:{:.9}:{:.9}",
                vertex.point.x, vertex.point.y, vertex.point.z
            )
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn recipe(value: serde_json::Value) -> Recipe {
        Recipe::parse(&value.to_string()).unwrap()
    }

    #[test]
    fn a_cut_keeps_the_name_of_every_face_it_came_from() {
        let history = build_history(&recipe(json!({
            "ops": [
                {"id": "plate", "op": "box", "size": [10, 10, 10], "at": [-5, -5, -5], "line": 1},
                {"id": "hole", "op": "cylinder", "radius": 1, "height": 20,
                 "at": [0, 0, -10], "line": 2},
                {"id": "part", "op": "cut", "base": "plate", "tools": ["hole"], "line": 3}
            ],
            "result": "part"
        })))
        .unwrap();
        assert_eq!(history.result_id, "part");
        assert_eq!(history.result_line, 3);
        for wanted in [
            "plate.xmin",
            "plate.xmax",
            "plate.ymin",
            "plate.ymax",
            "plate.zmin",
            "plate.zmax",
        ] {
            assert!(history.face_named(wanted).is_some(), "missing {wanted}");
        }
        assert!(
            history
                .face_names
                .iter()
                .any(|name| name.starts_with("hole.side"))
        );
        let mut unique = history.face_names.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(
            unique.len(),
            history.face_names.len(),
            "names must be unique"
        );
    }

    #[test]
    fn a_named_face_remembers_the_line_that_made_it() {
        let history = build_history(&recipe(json!({
            "ops": [
                {"id": "plate", "op": "box", "size": [4, 4, 4], "line": 7},
                {"id": "hole", "op": "cylinder", "radius": 1, "height": 8,
                 "at": [2, 2, -2], "line": 9},
                {"id": "part", "op": "cut", "base": "plate", "tools": ["hole"], "line": 11}
            ],
            "result": "part"
        })))
        .unwrap();
        assert_eq!(history.face_line("plate.xmin"), Some(7));
        assert!(
            history
                .face_names
                .iter()
                .any(|name| name.starts_with("hole.side"))
        );
        assert_eq!(history.face_line("nope"), None);
    }

    #[test]
    fn a_fillet_wall_is_named_after_the_fillet() {
        let history = build_history(&recipe(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [10, 10, 10], "line": 1},
                {"id": "f", "op": "fillet", "base": "a", "radius": 1.0,
                 "edges": [{"near": [10, 0, 5]}], "line": 2}
            ],
            "result": "f"
        })))
        .unwrap();
        assert!(
            history.face_names.iter().any(|name| name == "f.cylinder"),
            "{:?}",
            history.face_names
        );
        let op = history.ops.iter().find(|op| op.id == "f").unwrap();
        assert_eq!(op.new_faces, 1);
        assert_eq!(op.inputs.len(), 1);
        assert_eq!(op.inputs[0].kept, 6);
        assert_eq!(op.inputs[0].total, 6);
    }

    #[test]
    fn the_report_is_short_and_lists_the_names() {
        let history = build_history(&recipe(json!({
            "ops": [{"id": "a", "op": "box", "size": [2, 3, 4], "line": 1}],
            "result": "a"
        })))
        .unwrap();
        let text = history.report();
        assert!(
            text.starts_with("result a (line 1): 1 solid(s), 6 faces"),
            "{text}"
        );
        assert!(text.contains("a.xmin"), "{text}");
        assert!(text.contains("box a (line 1): 6 faces"), "{text}");
    }
}
