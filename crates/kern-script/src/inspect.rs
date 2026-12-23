//! Inspection: what a shape is made of, in enough detail for a caller to pick
//! a face or an edge.
//!
//! An agent that wants a fillet needs an edge to name. The kernel finds an edge
//! or a face by a point that lies on it, so every face and edge reported here
//! carries a `near` point on itself: the caller copies that array into a
//! `{"near": [...]}` selector and the kernel picks the same entity.
//!
//! Names come from [`crate::history`]: `plate.zmax`, `hole.side`, `f.cylinder`.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, TAU};

use kern_math::Vec3;
use kern_topo::{
    Edge, EdgeCurve, FaceDomain, FaceId, FaceSurface, Shape, WireKind, bounds, face_area,
    triangulate_polygon, triangulate_region,
};
use serde_json::{Value, json};

use crate::answers::attach_solid_warnings;
use crate::error::KernelError;
use crate::history::{History, build_history};
use crate::recipe::Recipe;

/// What part of a shape to report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    /// Counts, size, validity and mass properties.
    Summary,
    /// The summary and every named face.
    Faces,
    /// The summary and every named edge.
    Edges,
    /// The summary, every face and every edge.
    All,
}

impl Detail {
    /// Read a `what` argument. `None` and `"all"` mean everything.
    pub fn parse(what: Option<&str>) -> Result<Self, KernelError> {
        match what.unwrap_or("all") {
            "summary" => Ok(Self::Summary),
            "faces" | "face" => Ok(Self::Faces),
            "edges" | "edge" => Ok(Self::Edges),
            "all" => Ok(Self::All),
            other => Err(KernelError::bad_input(
                "",
                0,
                format!(
                    "inspect's 'what' is '{other}', but it takes 'summary', 'faces', 'edges' \
                     or 'all' (the default). Use 'edges' to choose an edge for a fillet or \
                     chamfer, 'faces' to choose an opening for a shell."
                ),
            )),
        }
    }

    fn wants_faces(self) -> bool {
        matches!(self, Self::Faces | Self::All)
    }

    fn wants_edges(self) -> bool {
        matches!(self, Self::Edges | Self::All)
    }
}

/// A JSON report about the shape a recipe builds.
pub fn inspect_report(recipe: &Recipe, detail: Detail) -> Result<String, KernelError> {
    let history = build_history(recipe)?;
    let shape = &history.shape;
    let report = json!({
        "ok": true,
        "result": history.result_id,
        "line": history.result_line,
        "solids": shape.solid_count(),
        "faces": shape.faces().len(),
        "edges": shape.edges().len(),
        "vertices": shape.vertices().len(),
        "valid": true,
        "volume": history.mass.volume,
        "area": history.mass.area,
        "size": size_of(shape),
        "bbox": bbox_of(shape),
    });
    let mut report = report;
    attach_solid_warnings(&mut report, shape.solid_count());
    let (faces, edges) = entity_lists(&history, detail);
    if detail.wants_faces() {
        report["face_list"] = faces;
    }
    if detail.wants_edges() {
        report["edge_list"] = edges;
    }
    serde_json::to_string(&report).map_err(|error| {
        KernelError::bad_input("", 0, format!("cannot format the inspection: {error}"))
    })
}

/// The `face_list` and `edge_list` of an inspection, shared by the command
/// line and the MCP tool; a list `detail` does not ask for is `null`.
pub fn entity_lists(history: &History, detail: Detail) -> (Value, Value) {
    let shape = &history.shape;
    let faces = if detail.wants_faces() {
        Value::Array(face_list(shape, &history.face_names))
    } else {
        Value::Null
    };
    let edges = if detail.wants_edges() {
        Value::Array(edge_list(shape, &history.face_names, &history.edge_names))
    } else {
        Value::Null
    };
    (faces, edges)
}

fn size_of(shape: &Shape) -> Option<Value> {
    let (low, high) = bounds(shape).ok()?;
    let size = high - low;
    Some(json!([size.x, size.y, size.z]))
}

fn bbox_of(shape: &Shape) -> Option<Value> {
    let (low, high) = bounds(shape).ok()?;
    Some(json!({
        "min": [low.x, low.y, low.z],
        "max": [high.x, high.y, high.z],
    }))
}

/// Every face with its name, area, outward normal and a point on it.
pub(crate) fn face_list(shape: &Shape, names: &[String]) -> Vec<Value> {
    let mut faces = Vec::with_capacity(names.len());
    for (id, name) in names.iter().enumerate() {
        let face = shape.face(id);
        let area = face_area(shape, id).ok();
        let (u, v) = domain_point(&face.surface, &face.domain);
        let near = face.surface.point(u, v).ok();
        let normal = surface_normal(&face.surface, u, v)
            .map(|normal| if face.same_sense { normal } else { -normal });
        let mut item = json!({
            "name": name,
            "kind": face.surface.kind(),
            "area": area,
            "near": near.map(point_json),
            "outward": normal.map(point_json),
        });
        item["geometry"] = surface_json(&face.surface);
        faces.push(item);
    }
    faces
}

/// Every edge with its name, length, endpoints, adjacent faces and a point on
/// it that a selector can use.
pub(crate) fn edge_list(shape: &Shape, face_names: &[String], edge_names: &[String]) -> Vec<Value> {
    let mut users: BTreeMap<usize, Vec<(FaceId, bool)>> = BTreeMap::new();
    for (id, face) in shape.faces().iter().enumerate() {
        for wire in &face.wires {
            if let WireKind::Edges(oriented) = &wire.kind {
                for item in oriented {
                    users.entry(item.edge).or_default().push((id, item.forward));
                }
            }
        }
    }
    let mut edges = Vec::with_capacity(edge_names.len());
    for (id, name) in edge_names.iter().enumerate() {
        let edge = shape.edge(id);
        let near = edge.point(0.5 * (edge.first + edge.last)).ok();
        let mut adjacent: Vec<(FaceId, bool)> = users.get(&id).cloned().unwrap_or_default();
        adjacent.sort_unstable_by_key(|(face, _)| *face);
        adjacent.dedup_by_key(|(face, _)| *face);
        // A seam is where one face meets itself: it is a real edge of the
        // boundary representation but not a corner of the part, so it has no
        // dihedral angle and a blend cannot start there.
        let seam = adjacent.len() < 2;
        let faces: Vec<&String> = adjacent
            .iter()
            .filter_map(|(face, _)| face_names.get(*face))
            .collect();
        let normals: Vec<Vec3> = match near {
            Some(middle) => adjacent
                .iter()
                .filter_map(|(face, _)| outward_at(shape, *face, middle))
                .collect(),
            None => Vec::new(),
        };
        let angle = match normals.as_slice() {
            [one, two] => Some(dihedral(*one, *two)),
            _ => None,
        };
        let convex = match (near, normals.as_slice(), adjacent.first()) {
            (Some(_), [one, two], Some((_, forward))) => convexity(edge, *forward, *one, *two),
            _ => None,
        };
        edges.push(json!({
            "name": name,
            "kind": curve_kind(&edge.curve),
            "length": edge_length(edge),
            "near": near.map(point_json),
            "start": edge.point(edge.first).ok().map(point_json),
            "end": edge.point(edge.last).ok().map(point_json),
            "faces": faces,
            "seam": seam,
            "angle_deg": angle,
            "convex": convex,
        }));
    }
    edges
}

fn point_json(point: Vec3) -> Value {
    json!([point.x, point.y, point.z])
}

fn curve_kind(curve: &EdgeCurve) -> &'static str {
    match curve {
        EdgeCurve::Line(_) => "line",
        EdgeCurve::Circle(_) => "circle",
        EdgeCurve::Ellipse(_) => "ellipse",
        EdgeCurve::Hyperbola(_) => "hyperbola",
        EdgeCurve::Parabola(_) => "parabola",
        EdgeCurve::BSpline(_) => "spline",
    }
}

/// The angle in degrees between the outward normals of the two faces at an
/// edge. A sharp box edge reads 90; a tangent edge reads 0 or 180.
fn dihedral(one: Vec3, two: Vec3) -> f64 {
    one.dot(two).clamp(-1.0, 1.0).acos().to_degrees()
}

/// The outward normal of one face at the point of the face closest to `point`.
fn outward_at(shape: &Shape, face_id: FaceId, point: Vec3) -> Option<Vec3> {
    let face = shape.face(face_id);
    let projection = face.surface.project_point(point).ok()?;
    let normal = surface_normal(&face.surface, projection.u, projection.v)?;
    Some(if face.same_sense { normal } else { -normal })
}

/// The unit normal of the surface's chart at `(u, v)`.
fn surface_normal(surface: &FaceSurface, u: f64, v: f64) -> Option<Vec3> {
    let (_, du, dv) = surface.d1(u, v).ok()?;
    let normal = du.cross(dv);
    let length = normal.norm();
    if length > 0.0 && length.is_finite() {
        Some(normal * (1.0 / length))
    } else {
        None
    }
}

/// Whether an edge is convex: true when the material is on one side of the
/// two faces' common tangent plane, false at an inside corner.
///
/// The bisector of the two outward normals cannot decide this: at a 90 degree
/// inside corner (an L's inner edge) the bisector also points into the air, so
/// an inside test calls the edge convex. The tangent instead is a local
/// witness: walk the edge the way one adjacent face's wire walks it (the face
/// interior is on the left), and the edge turns away from the other face's
/// outward side exactly when `(n1 x n2) . t` is positive. Swapping the two
/// faces flips both the normal order and the tangent, so the sign holds.
fn convexity(edge: &Edge, forward: bool, one: Vec3, two: Vec3) -> Option<bool> {
    let cross = one.cross(two);
    let length = cross.norm();
    if !length.is_finite() || length < 1e-9 {
        // The faces are tangent (or the normals are parallel): the edge is not
        // a corner, so neither flag is right and the caller gets `null`.
        return None;
    }
    let middle = 0.5 * (edge.first + edge.last);
    let (_, tangent) = edge.curve.d1(middle).ok()?;
    let tangent = if forward { tangent } else { -tangent };
    let along = tangent.norm();
    if !along.is_finite() || along < 1e-12 {
        return None;
    }
    let value = cross.dot(tangent) / (length * along);
    if !value.is_finite() || value.abs() < 1e-6 {
        return None;
    }
    Some(value > 0.0)
}

/// A point in the surface's parameters that lies inside the face's region.
fn domain_point(surface: &FaceSurface, domain: &FaceDomain) -> (f64, f64) {
    match domain {
        FaceDomain::Rectangle { u0, u1, v0, v1 } => (0.5 * (u0 + u1), 0.5 * (v0 + v1)),
        FaceDomain::Disk { .. } => (0.0, 0.0),
        FaceDomain::Annulus { inner, outer } => (0.5 * (inner + outer), 0.0),
        FaceDomain::Polygon { points } => {
            region_point(std::slice::from_ref(points), || triangulate_polygon(points))
        }
        FaceDomain::Trimmed { loops } => region_point(loops, || triangulate_region(loops)),
        FaceDomain::Complement { loops } => complement_point(surface, loops),
        FaceDomain::Whole => {
            let (u0, u1, v0, v1) = natural_range(surface);
            (0.5 * (u0 + u1), 0.5 * (v0 + v1))
        }
    }
}

/// Boundary points up to which a region is triangulated to find a point in it.
/// Ear clipping is quadratic in them: a plate with 200 holes has over ten
/// thousand and took seconds per face, for a single point.
const TRIANGULATED_POINTS: usize = 1000;

/// A point well inside a region bounded by `loops`, outer loop first.
///
/// `triangulate` is only called for a boundary small enough for it, or when
/// the linear scan finds nothing.
fn region_point(
    loops: &[Vec<(f64, f64)>],
    triangulate: impl FnOnce() -> Option<Vec<[(f64, f64); 3]>>,
) -> (f64, f64) {
    let points: usize = loops.iter().map(Vec::len).sum();
    let point = if points <= TRIANGULATED_POINTS {
        inside_triangle(triangulate()).or_else(|| scanned_point(loops))
    } else {
        scanned_point(loops).or_else(|| inside_triangle(triangulate()))
    };
    point.unwrap_or((0.0, 0.0))
}

/// The point farthest from the boundary among the middles of the widest gaps
/// on a fixed set of lines across the region. Linear in the boundary points.
fn scanned_point(loops: &[Vec<(f64, f64)>]) -> Option<(f64, f64)> {
    const LINES: usize = 32;
    let sides = || {
        loops.iter().flat_map(|points| {
            let next = points.iter().cycle().skip(1);
            points.iter().copied().zip(next.copied())
        })
    };
    let (low, high) = sides().fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), (a, _)| {
        (low.min(a.1), high.max(a.1))
    });
    let mut best: Option<(f64, (f64, f64))> = None;
    for line in 0..LINES {
        let v = low + (high - low) * (line as f64 + 0.5) / LINES as f64;
        let mut crossings: Vec<f64> = sides()
            .filter(|(a, b)| (a.1 > v) != (b.1 > v))
            .map(|(a, b)| a.0 + (v - a.1) / (b.1 - a.1) * (b.0 - a.0))
            .collect();
        crossings.sort_unstable_by(f64::total_cmp);
        // Between an odd crossing and the next one the line is inside.
        let widest = crossings
            .chunks_exact(2)
            .map(|gap| (gap[1] - gap[0], 0.5 * (gap[0] + gap[1])))
            .max_by(|one, two| one.0.total_cmp(&two.0));
        let Some((_, u)) = widest else {
            continue;
        };
        let clearance = sides()
            .map(|(a, b)| squared_distance((u, v), a, b))
            .fold(f64::INFINITY, f64::min);
        if clearance > 0.0 && best.is_none_or(|(seen, _)| clearance > seen) {
            best = Some((clearance, (u, v)));
        }
    }
    best.map(|(_, point)| point)
}

/// The squared distance from a point to the segment from `a` to `b`.
fn squared_distance(point: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let along = (b.0 - a.0, b.1 - a.1);
    let to = (point.0 - a.0, point.1 - a.1);
    let length = along.0 * along.0 + along.1 * along.1;
    let t = if length > 0.0 {
        ((to.0 * along.0 + to.1 * along.1) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (to.0 - t * along.0).powi(2) + (to.1 - t * along.1).powi(2)
}

/// The centroid of the largest parameter triangle, which is inside the region.
fn inside_triangle(triangles: Option<Vec<[(f64, f64); 3]>>) -> Option<(f64, f64)> {
    let triangles = triangles?;
    let mut best: Option<(f64, (f64, f64))> = None;
    for triangle in triangles {
        let [a, b, c] = triangle;
        let area = ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).abs();
        if best.is_none_or(|(seen, _)| area > seen) {
            best = Some((area, ((a.0 + b.0 + c.0) / 3.0, (a.1 + b.1 + c.1) / 3.0)));
        }
    }
    best.map(|(_, point)| point)
}

/// A point of the whole chart that is not inside any removed loop.
fn complement_point(surface: &FaceSurface, loops: &[Vec<(f64, f64)>]) -> (f64, f64) {
    let (u0, u1, v0, v1) = natural_range(surface);
    const STEPS: usize = 9;
    for i in 1..STEPS {
        for j in 1..STEPS {
            let u = u0 + (u1 - u0) * i as f64 / STEPS as f64;
            let v = v0 + (v1 - v0) * j as f64 / STEPS as f64;
            if !loops
                .iter()
                .any(|loop_points| point_in_loop(u, v, loop_points))
            {
                return (u, v);
            }
        }
    }
    (0.5 * (u0 + u1), 0.5 * (v0 + v1))
}

fn point_in_loop(u: f64, v: f64, points: &[(f64, f64)]) -> bool {
    let mut inside = false;
    let mut previous = match points.last() {
        Some(point) => *point,
        None => return false,
    };
    for &point in points {
        let crosses = (point.1 > v) != (previous.1 > v);
        if crosses {
            let t = (v - point.1) / (previous.1 - point.1);
            if u < point.0 + t * (previous.0 - point.0) {
                inside = !inside;
            }
        }
        previous = point;
    }
    inside
}

fn natural_range(surface: &FaceSurface) -> (f64, f64, f64, f64) {
    match surface {
        FaceSurface::Sphere(_) => (0.0, TAU, -FRAC_PI_2, FRAC_PI_2),
        FaceSurface::Torus(_) => (0.0, TAU, 0.0, TAU),
        _ => (0.0, TAU, 0.0, TAU),
    }
}

/// The exact-ish length of an edge, by Gauss quadrature over its pieces.
fn edge_length(edge: &Edge) -> Option<f64> {
    const NODES: [(f64, f64); 8] = [
        (-0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
        (-0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
        (-0.525_532_409_916_329, 0.313_706_645_877_887_3),
        (-0.183_434_642_495_649_8, 0.362_683_783_378_362),
        (0.183_434_642_495_649_8, 0.362_683_783_378_362),
        (0.525_532_409_916_329, 0.313_706_645_877_887_3),
        (0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
        (0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
    ];
    let (low, high) = if edge.first <= edge.last {
        (edge.first, edge.last)
    } else {
        (edge.last, edge.first)
    };
    if !low.is_finite() || !high.is_finite() || high <= low {
        return None;
    }
    let pieces = match edge.curve {
        EdgeCurve::Line(_) => 1,
        EdgeCurve::Circle(_) | EdgeCurve::Ellipse(_) => {
            ((high - low) / FRAC_PI_2).ceil().max(1.0) as usize
        }
        EdgeCurve::Hyperbola(_) | EdgeCurve::Parabola(_) | EdgeCurve::BSpline(_) => 16,
    };
    let mut length = 0.0;
    for piece in 0..pieces {
        let a = low + (high - low) * piece as f64 / pieces as f64;
        let b = low + (high - low) * (piece + 1) as f64 / pieces as f64;
        let half = 0.5 * (b - a);
        let middle = 0.5 * (a + b);
        for &(node, weight) in &NODES {
            let (_, tangent) = edge.curve.d1(middle + half * node).ok()?;
            length += weight * half * tangent.norm();
        }
    }
    Some(length)
}

fn surface_json(surface: &FaceSurface) -> Value {
    match surface {
        FaceSurface::Plane(plane) => json!({
            "origin": point_json(plane.frame().origin()),
            "normal": point_json(plane.frame().z()),
        }),
        FaceSurface::Cylinder(cylinder) => json!({
            "origin": point_json(cylinder.frame().origin()),
            "axis": point_json(cylinder.frame().z()),
            "radius": cylinder.radius(),
        }),
        FaceSurface::Cone(cone) => {
            let (radius, half_angle) = cone.shape();
            json!({
                "origin": point_json(cone.frame().origin()),
                "axis": point_json(cone.frame().z()),
                "radius": radius,
                "half_angle_deg": half_angle.to_degrees(),
            })
        }
        FaceSurface::Sphere(sphere) => json!({
            "center": point_json(sphere.frame().origin()),
            "radius": sphere.radius(),
        }),
        FaceSurface::Torus(torus) => {
            let (major, minor) = torus.radii();
            json!({
                "center": point_json(torus.frame().origin()),
                "axis": point_json(torus.frame().z()),
                "major_radius": major,
                "minor_radius": minor,
            })
        }
        FaceSurface::BSpline(surface) => {
            let (degree_u, degree_v) = surface.degrees();
            let (poles_u, poles_v) = surface.pole_counts();
            let (u0, u1) = surface.domain_u();
            let (v0, v1) = surface.domain_v();
            json!({
                "degree_u": degree_u,
                "degree_v": degree_v,
                "poles_u": poles_u,
                "poles_v": poles_v,
                "rational": surface.is_rational(),
                "domain_u": [u0, u1],
                "domain_v": [v0, v1],
            })
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn recipe(value: serde_json::Value) -> Recipe {
        Recipe::parse(&value.to_string()).unwrap()
    }

    fn report(value: serde_json::Value, detail: Detail) -> Value {
        let text = inspect_report(&recipe(value), detail).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn a_box_reports_its_six_named_faces_and_twelve_edges() {
        let answer = report(
            json!({
                "ops": [{"id": "a", "op": "box", "size": [10, 20, 30], "line": 1}],
                "result": "a"
            }),
            Detail::All,
        );
        assert_eq!(answer["faces"], 6);
        assert_eq!(answer["edges"], 12);
        assert_eq!(answer["size"], json!([10.0, 20.0, 30.0]));
        let faces = answer["face_list"].as_array().unwrap();
        assert_eq!(faces.len(), 6);
        for face in faces {
            assert_eq!(face["kind"], "plane");
            let area = face["area"].as_f64().unwrap();
            assert!(area > 0.0);
            assert_eq!(face["near"].as_array().unwrap().len(), 3);
        }
        let edges = answer["edge_list"].as_array().unwrap();
        assert_eq!(edges.len(), 12);
        for edge in edges {
            let length = edge["length"].as_f64().unwrap();
            assert!(
                (length - 10.0).abs() < 1e-9
                    || (length - 20.0).abs() < 1e-9
                    || (length - 30.0).abs() < 1e-9
            );
            assert_eq!(edge["kind"], "line");
            assert_eq!(edge["faces"].as_array().unwrap().len(), 2);
        }
    }

    #[test]
    fn a_hole_reports_a_circular_rim_that_can_be_filleted() {
        let answer = report(
            json!({
                "ops": [
                    {"id": "plate", "op": "box", "size": [40, 40, 5], "line": 1},
                    {"id": "hole", "op": "cylinder", "radius": 3, "height": 5, "at": [20, 20, 0], "line": 2},
                    {"id": "part", "op": "cut", "base": "plate", "tools": ["hole"], "line": 3}
                ],
                "result": "part"
            }),
            Detail::Edges,
        );
        let edges = answer["edge_list"].as_array().unwrap();
        let circle = edges.iter().find(|edge| edge["kind"] == "circle").unwrap();
        let length = circle["length"].as_f64().unwrap();
        assert!((length - TAU * 3.0).abs() < 1e-6, "{length}");
    }

    /// A square plate with `count` x `count` round holes, as chart loops.
    fn drilled(count: usize) -> Vec<Vec<(f64, f64)>> {
        let side = 10.0 * count as f64;
        let mut loops = vec![vec![(0.0, 0.0), (side, 0.0), (side, side), (0.0, side)]];
        for hole in 0..count * count {
            let (row, column) = (hole / count, hole % count);
            let centre = (10.0 * column as f64 + 5.0, 10.0 * row as f64 + 5.0);
            loops.push(
                (0..64)
                    .map(|step| -TAU * step as f64 / 64.0)
                    .map(|turn| (centre.0 + 3.0 * turn.cos(), centre.1 + 3.0 * turn.sin()))
                    .collect(),
            );
        }
        loops
    }

    /// `kern inspect --json` took 26 s on a disc with 200 holes because each
    /// drilled face was triangulated for its `near` point. This proves the
    /// quadratic step is not reached, without a clock.
    #[test]
    #[allow(clippy::panic)]
    fn a_face_with_many_holes_is_not_triangulated_for_its_near_point() {
        for count in [4, 14, 40] {
            let loops = drilled(count);
            let triangulated = std::cell::Cell::new(false);
            let (u, v) = region_point(&loops, || {
                triangulated.set(true);
                None
            });
            assert!(!triangulated.get(), "{count} x {count} holes: triangulated");
            assert!(point_in_loop(u, v, &loops[0]), "({u}, {v})");
            for hole in &loops[1..] {
                assert!(!point_in_loop(u, v, hole), "({u}, {v}) is in a hole");
            }
            let clearance = loops
                .iter()
                .flat_map(|points| points.windows(2))
                .map(|side| squared_distance((u, v), side[0], side[1]))
                .fold(f64::INFINITY, f64::min);
            assert!(clearance.sqrt() > 1.0, "{}", clearance.sqrt());
        }
    }

    #[test]
    fn a_small_or_untriangulable_region_still_has_a_near_point() {
        let loops = drilled(2);
        let exact = region_point(&loops, || triangulate_region(&loops));
        assert_eq!(Some(exact), inside_triangle(triangulate_region(&loops)));
        let (u, v) = region_point(&loops, || None);
        assert!(point_in_loop(u, v, &loops[0]));
        assert!(!loops[1..].iter().any(|hole| point_in_loop(u, v, hole)));
    }

    /// Every face of a plate with 200 holes is listed, and each `near` point
    /// is on its own face.
    #[test]
    fn a_plate_with_200_holes_lists_every_face_with_a_point_on_it() {
        let recipe = recipe(json!({
            "ops": [
                {"id": "disc", "op": "cylinder", "radius": 120, "height": 5, "line": 1},
                {"id": "drill", "op": "cylinder", "radius": 1.5, "height": 7,
                 "at": [100, 0, -1], "line": 2},
                {"id": "part", "op": "polar", "base": "disc", "tool": "drill",
                 "count": 200, "mode": "cut", "line": 3}
            ],
            "result": "part"
        }));
        let history = build_history(&recipe).unwrap();
        let (faces, edges) = entity_lists(&history, Detail::All);
        let faces = faces.as_array().unwrap();
        assert_eq!(faces.len(), history.shape.faces().len());
        assert_eq!(edges.as_array().unwrap().len(), history.shape.edges().len());
        for (id, item) in faces.iter().enumerate() {
            let face = history.shape.face(id);
            let near: Vec<f64> = serde_json::from_value(item["near"].clone()).unwrap();
            let near = Vec3::new(near[0], near[1], near[2]);
            let foot = face.surface.project_point(near).unwrap();
            assert!((foot.point - near).norm() < 1e-9, "{item}");
            if matches!(face.surface, FaceSurface::Plane(_)) {
                assert!(
                    kern_topo::face_domain_contains(face, foot.u, foot.v),
                    "{item}"
                );
            }
        }
    }

    #[test]
    fn the_near_point_of_an_edge_selects_that_edge() {
        let value = json!({
            "ops": [{"id": "a", "op": "box", "size": [10, 20, 30], "line": 1}],
            "result": "a"
        });
        let answer = report(value.clone(), Detail::Edges);
        let edges = answer["edge_list"].as_array().unwrap();
        let edge = &edges[0];
        let near = edge["near"].as_array().unwrap();
        let near = [
            near[0].as_f64().unwrap(),
            near[1].as_f64().unwrap(),
            near[2].as_f64().unwrap(),
        ];
        let fillet = recipe(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [10, 20, 30], "line": 1},
                {"id": "f", "op": "fillet", "base": "a", "radius": 1.0,
                 "edges": [{"near": near}], "line": 2}
            ],
            "result": "f"
        }));
        crate::build_result(&fillet).unwrap();
    }
}
