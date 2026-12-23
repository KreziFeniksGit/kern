//! Orthographic projections: every B-rep edge projected exactly, analytic
//! silhouette curves for elementary surfaces, and hidden-line classification
//! by a depth comparison against the projected watertight mesh.

use std::f64::consts::TAU;

use kern_math::Vec3;
use kern_mesh::{MeshOptions, TriangleMesh, mesh_with_options};
use kern_topo::{Face, FaceDomain, FaceSurface, Shape, WireKind};

use crate::curve::{Basis2, Curve3, DrawingCurve, curve3_from_edge, project_curve};
use crate::{DrawError, Drawing, View, diagonal_of, extent};

/// A triangle projected onto the view plane, with the depth of each corner
/// along the direction towards the viewer.
struct ProjectedTriangle {
    a: [f64; 2],
    b: [f64; 2],
    c: [f64; 2],
    da: f64,
    db: f64,
    dc: f64,
    min: [f64; 2],
    max: [f64; 2],
}

/// Depth comparison against every projected mesh triangle.
struct Tracer {
    triangles: Vec<ProjectedTriangle>,
    tolerance: f64,
}

impl Tracer {
    fn new(
        mesh: &TriangleMesh,
        basis: &Basis2,
        view_direction: Vec3,
        diagonal: f64,
        deflection: f64,
    ) -> Self {
        let vertices = mesh.vertices();
        let mut triangles = Vec::with_capacity(mesh.triangles().len());
        for triangle in mesh.triangles() {
            let p = [
                vertices[triangle[0] as usize],
                vertices[triangle[1] as usize],
                vertices[triangle[2] as usize],
            ];
            let q = [
                basis.project(p[0]),
                basis.project(p[1]),
                basis.project(p[2]),
            ];
            let area2 = (q[1][0] - q[0][0]) * (q[2][1] - q[0][1])
                - (q[1][1] - q[0][1]) * (q[2][0] - q[0][0]);
            if area2.abs() <= 1e-24 {
                // Seen edge-on: it covers no area.
                continue;
            }
            let depth = [
                p[0].dot(view_direction),
                p[1].dot(view_direction),
                p[2].dot(view_direction),
            ];
            let min = [
                q[0][0].min(q[1][0]).min(q[2][0]),
                q[0][1].min(q[1][1]).min(q[2][1]),
            ];
            let max = [
                q[0][0].max(q[1][0]).max(q[2][0]),
                q[0][1].max(q[1][1]).max(q[2][1]),
            ];
            triangles.push(ProjectedTriangle {
                a: q[0],
                b: q[1],
                c: q[2],
                da: depth[0],
                db: depth[1],
                dc: depth[2],
                min,
                max,
            });
        }
        Self {
            triangles,
            tolerance: 2.5 * deflection + 1e-6 * diagonal,
        }
    }

    /// Whether the point `point` can be seen from the viewer: no projected
    /// triangle covers it at a depth more than the tolerance in front of it.
    fn visible(&self, point: Vec3, basis: &Basis2, view_direction: Vec3) -> bool {
        let q = basis.project(point);
        let depth = point.dot(view_direction);
        for triangle in &self.triangles {
            if q[0] < triangle.min[0]
                || q[0] > triangle.max[0]
                || q[1] < triangle.min[1]
                || q[1] > triangle.max[1]
            {
                continue;
            }
            let area = (triangle.b[0] - triangle.a[0]) * (triangle.c[1] - triangle.a[1])
                - (triangle.b[1] - triangle.a[1]) * (triangle.c[0] - triangle.a[0]);
            let w0 = ((triangle.b[0] - q[0]) * (triangle.c[1] - q[1])
                - (triangle.b[1] - q[1]) * (triangle.c[0] - q[0]))
                / area;
            let w1 = ((triangle.c[0] - q[0]) * (triangle.a[1] - q[1])
                - (triangle.c[1] - q[1]) * (triangle.a[0] - q[0]))
                / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1e-9 || w1 < -1e-9 || w2 < -1e-9 {
                continue;
            }
            let triangle_depth = w0 * triangle.da + w1 * triangle.db + w2 * triangle.dc;
            if triangle_depth > depth + self.tolerance {
                return false;
            }
        }
        true
    }
}

/// Orthographic projection of `shape` along one of the three standard views.
pub fn projection(shape: &Shape, view: View, hidden: bool) -> Result<Drawing, DrawError> {
    if shape.solids().is_empty() {
        return Err(DrawError::NoSolid);
    }
    let (u_axis, v_axis, view_direction) = view.axes();
    let basis = Basis2 {
        origin: Vec3::ZERO,
        u: u_axis,
        v: v_axis,
    };
    let diagonal = diagonal_of(shape);
    let deflection = (0.002 * diagonal).max(1e-4);
    let options = MeshOptions {
        deflection,
        angle: Some(0.35),
        max_edge: None,
        volume_tolerance: None,
    };
    let mesh =
        mesh_with_options(shape, &options).map_err(|error| DrawError::Mesh(error.to_string()))?;
    let tracer = Tracer::new(&mesh, &basis, view_direction, diagonal, deflection);

    let mut raw: Vec<Curve3> = Vec::new();
    let duplicate_tolerance = 1e-6 * diagonal;

    // Every real edge: a seam that one face shares with itself is not a
    // corner of the part and would draw a spurious line across a smooth face.
    let mut face_users: Vec<Vec<usize>> = vec![Vec::new(); shape.edges().len()];
    for (face_id, face) in shape.faces().iter().enumerate() {
        for wire in &face.wires {
            if let WireKind::Edges(edges) = &wire.kind {
                for oriented in edges {
                    let users = &mut face_users[oriented.edge];
                    if !users.contains(&face_id) {
                        users.push(face_id);
                    }
                }
            }
        }
    }
    for (edge_id, edge) in shape.edges().iter().enumerate() {
        if face_users[edge_id].len() < 2 {
            continue;
        }
        if !edge.first.is_finite()
            || !edge.last.is_finite()
            || (edge.last - edge.first).abs() <= 1e-14
        {
            continue;
        }
        let curve = curve3_from_edge(edge, edge.first, edge.last);
        if is_duplicate(&raw, &curve, duplicate_tolerance) {
            continue;
        }
        raw.push(curve);
    }

    // Analytic silhouettes of elementary curved faces.
    for (face_id, face) in shape.faces().iter().enumerate() {
        let silhouettes = face_silhouettes(shape, face_id, face, view_direction);
        for curve in silhouettes {
            if is_duplicate(&raw, &curve, duplicate_tolerance) {
                continue;
            }
            raw.push(curve);
        }
    }

    let mut curves: Vec<DrawingCurve> = Vec::new();
    let mut visible_length = 0.0;
    let mut hidden_length = 0.0;
    for curve in &raw {
        for piece in split_by_visibility(curve, &tracer, &basis, view_direction) {
            let Some(projected) = project_curve(&piece.curve, &basis) else {
                continue;
            };
            let length = projected.length();
            if length <= 1e-12 {
                continue;
            }
            if piece.hidden {
                hidden_length += length;
            } else {
                visible_length += length;
            }
            if !piece.hidden || hidden {
                curves.push(DrawingCurve {
                    curve: projected,
                    hidden: piece.hidden,
                });
            }
        }
    }

    if curves.is_empty() {
        return Err(DrawError::EmptyDrawing);
    }
    let bbox = extent(&curves);
    Ok(Drawing {
        mode: "projection",
        curves,
        loops: 0,
        area: None,
        loop_area: None,
        perimeter: visible_length,
        hidden_length,
        bbox,
        origin: [0.0, 0.0, 0.0],
        axes: [
            [u_axis.x, u_axis.y, u_axis.z],
            [v_axis.x, v_axis.y, v_axis.z],
        ],
        plane_normal: None,
        hidden_included: hidden,
    })
}

struct Piece {
    curve: Curve3,
    hidden: bool,
}

/// Whether two 3D curves trace the same path, in either direction.
fn is_duplicate(existing: &[Curve3], candidate: &Curve3, tolerance: f64) -> bool {
    let fractions = [0.0, 0.5, 1.0];
    let points = [
        candidate.point(fractions[0]),
        candidate.point(fractions[1]),
        candidate.point(fractions[2]),
    ];
    for other in existing {
        let mut forward = true;
        let mut reverse = true;
        for (k, &fraction) in fractions.iter().enumerate() {
            if other.point(fraction).distance(points[k]) > tolerance {
                forward = false;
            }
            if other.point(1.0 - fraction).distance(points[k]) > tolerance {
                reverse = false;
            }
            if !forward && !reverse {
                break;
            }
        }
        if forward || reverse {
            return true;
        }
    }
    false
}

/// Split one 3D curve into runs of visible and hidden pieces.
fn split_by_visibility(
    curve: &Curve3,
    tracer: &Tracer,
    basis: &Basis2,
    view_direction: Vec3,
) -> Vec<Piece> {
    let segments = match curve {
        Curve3::Line { .. } => 32usize,
        Curve3::Circle { t0, t1, .. } | Curve3::Ellipse { t0, t1, .. } => {
            let turns = ((t1 - t0).abs() / TAU).max(0.2);
            (48.0 * turns).ceil().clamp(8.0, 720.0) as usize
        }
        Curve3::Sampled { points } => points.len().saturating_sub(1).clamp(8, 256),
    };
    let mut flags = Vec::with_capacity(segments);
    for index in 0..segments {
        let fraction = (index as f64 + 0.5) / segments as f64;
        let point = curve.point(fraction);
        flags.push(!tracer.visible(point, basis, view_direction));
    }
    let mut pieces = Vec::new();
    let mut start = 0usize;
    for index in 1..=segments {
        if index == segments || flags[index] != flags[start] {
            let f0 = start as f64 / segments as f64;
            let f1 = index as f64 / segments as f64;
            let sub = curve.sub(f0, f1);
            let hidden = flags[start];
            pieces.push(Piece { curve: sub, hidden });
            start = index;
        }
    }
    pieces
}

/// The silhouette curves of one face for an orthographic view.
fn face_silhouettes(
    shape: &Shape,
    face_id: usize,
    face: &Face,
    view_direction: Vec3,
) -> Vec<Curve3> {
    match &face.surface {
        FaceSurface::Plane(_) | FaceSurface::BSpline(_) => Vec::new(),
        FaceSurface::Cylinder(cylinder) => {
            let frame = cylinder.frame();
            let a = frame.x().dot(view_direction);
            let b = frame.y().dot(view_direction);
            if a.hypot(b) <= 1e-12 {
                // Looking along the axis: the rims are the outline.
                return Vec::new();
            }
            let u0 = (-a).atan2(b);
            let (low, high) = face_v_range(shape, face_id);
            let face = shape.face(face_id);
            let mut out = Vec::new();
            for u in [u0, u0 + std::f64::consts::PI] {
                for (v0, v1) in
                    linear_runs(low, high, |v| kern_topo::face_domain_contains(face, u, v))
                {
                    if let (Ok(p0), Ok(p1)) = (face.surface.point(u, v0), face.surface.point(u, v1))
                    {
                        if p0.distance(p1) > 1e-10 {
                            out.push(Curve3::Line { a: p0, b: p1 });
                        }
                    }
                }
            }
            out
        }
        FaceSurface::Cone(cone) => {
            let frame = cone.frame();
            let a = frame.x().dot(view_direction);
            let b = frame.y().dot(view_direction);
            let c = frame.z().dot(view_direction);
            let (_, half_angle) = cone.shape();
            let (sin_a, cos_a) = half_angle.sin_cos();
            let target = (sin_a / cos_a) * c;
            let radius = a.hypot(b);
            if radius <= 1e-12 || target.abs() > radius * (1.0 + 1e-12) {
                return Vec::new();
            }
            let phi = b.atan2(a);
            let delta = (target / radius).clamp(-1.0, 1.0).acos();
            let (low, high) = face_v_range(shape, face_id);
            let face = shape.face(face_id);
            let mut out = Vec::new();
            for u in [phi + delta, phi - delta] {
                for (v0, v1) in
                    linear_runs(low, high, |v| kern_topo::face_domain_contains(face, u, v))
                {
                    if let (Ok(p0), Ok(p1)) = (face.surface.point(u, v0), face.surface.point(u, v1))
                    {
                        if p0.distance(p1) > 1e-10 {
                            out.push(Curve3::Line { a: p0, b: p1 });
                        }
                    }
                }
            }
            out
        }
        FaceSurface::Sphere(sphere) => {
            let center = sphere.frame().origin();
            let radius = sphere.radius();
            let helper = if view_direction.z.abs() < 0.9 {
                Vec3::Z
            } else {
                Vec3::X
            };
            let e1 = view_direction.cross(helper).normalized().unwrap_or(Vec3::X);
            let e2 = view_direction.cross(e1).normalized().unwrap_or(Vec3::Y);
            let face = shape.face(face_id);
            let runs = circular_runs(|t| {
                let (sin_t, cos_t) = t.sin_cos();
                let point = center + e1 * (radius * cos_t) + e2 * (radius * sin_t);
                match face.surface.project_point(point) {
                    Ok(projection) => {
                        kern_topo::face_domain_contains(face, projection.u, projection.v)
                    }
                    Err(_) => false,
                }
            });
            runs.into_iter()
                .filter(|(t0, t1)| (t1 - t0).abs() > 1e-9)
                .map(|(t0, t1)| Curve3::Circle {
                    center,
                    x: e1,
                    y: e2,
                    radius,
                    t0,
                    t1,
                })
                .collect()
        }
        FaceSurface::Torus(torus) => {
            let frame = torus.frame();
            let xd = frame.x().dot(view_direction);
            let yd = frame.y().dot(view_direction);
            let zd = frame.z().dot(view_direction);
            let face = shape.face(face_id);
            let branch = |u: f64, opposite: bool| -> Option<f64> {
                let (sin_u, cos_u) = u.sin_cos();
                let a = cos_u * xd + sin_u * yd;
                let b = zd;
                if a.hypot(b) <= 1e-15 {
                    return None;
                }
                let v = (-a).atan2(b);
                Some(if opposite {
                    v + std::f64::consts::PI
                } else {
                    v
                })
            };
            let mut out = Vec::new();
            for opposite in [false, true] {
                let runs = circular_runs(|u| match branch(u, opposite) {
                    Some(v) => kern_topo::face_domain_contains(face, u, v),
                    None => false,
                });
                for (u0, u1) in runs {
                    if (u1 - u0).abs() <= 1e-9 {
                        continue;
                    }
                    let pieces = ((u1 - u0).abs() / (TAU / 144.0)).ceil().max(2.0) as usize;
                    let mut points = Vec::with_capacity(pieces + 1);
                    let mut ok = true;
                    for k in 0..=pieces {
                        let u = u0 + (u1 - u0) * k as f64 / pieces as f64;
                        let Some(v) = branch(u, opposite) else {
                            ok = false;
                            break;
                        };
                        match face.surface.point(u, v) {
                            Ok(point) => points.push(point),
                            Err(_) => {
                                ok = false;
                                break;
                            }
                        }
                    }
                    if ok && points.len() >= 2 {
                        out.push(Curve3::Sampled { points });
                    }
                }
            }
            out
        }
    }
}

/// The parameter `v` range a face covers, sampled from its wire edges and its
/// rectangular domain when it has one.
fn face_v_range(shape: &Shape, face_id: usize) -> (f64, f64) {
    let face = shape.face(face_id);
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for wire in &face.wires {
        let WireKind::Edges(edges) = &wire.kind else {
            continue;
        };
        for oriented in edges {
            let edge = shape.edge(oriented.edge);
            for k in 0..=16 {
                let t = edge.first + (edge.last - edge.first) * k as f64 / 16.0;
                if let Ok(point) = edge.curve.point(t) {
                    if let Ok(projection) = face.surface.project_point(point) {
                        low = low.min(projection.v);
                        high = high.max(projection.v);
                    }
                }
            }
        }
    }
    if let FaceDomain::Rectangle { v0, v1, .. } = face.domain {
        low = low.min(v0).min(v1);
        high = high.max(v0).max(v1);
    }
    if !low.is_finite() || !high.is_finite() {
        return (0.0, 0.0);
    }
    if high - low <= 1e-12 * (1.0 + high.abs()) {
        let pad = 1e-6 * (1.0 + high.abs());
        (low - pad, high + pad)
    } else {
        (low, high)
    }
}

/// Runs of `true` along a non-periodic parameter interval, with the boundary
/// of each run located by bisection.
fn linear_runs<F: Fn(f64) -> bool>(low: f64, high: f64, inside: F) -> Vec<(f64, f64)> {
    if high.is_nan() || low.is_nan() || high <= low {
        return Vec::new();
    }
    const SAMPLES: usize = 96;
    let value = |index: usize| low + (high - low) * index as f64 / SAMPLES as f64;
    let flags: Vec<bool> = (0..=SAMPLES).map(|index| inside(value(index))).collect();
    let bisect = |mut a: f64, mut b: f64, a_inside: bool| -> f64 {
        for _ in 0..40 {
            let middle = 0.5 * (a + b);
            if inside(middle) == a_inside {
                a = middle;
            } else {
                b = middle;
            }
        }
        0.5 * (a + b)
    };
    let mut runs = Vec::new();
    let mut run_start = if flags[0] { Some(low) } else { None };
    for index in 1..=SAMPLES {
        match (flags[index - 1], flags[index]) {
            (false, true) => {
                run_start = Some(bisect(value(index - 1), value(index), false));
            }
            (true, false) => {
                if let Some(start) = run_start.take() {
                    let end = bisect(value(index - 1), value(index), true);
                    if end > start {
                        runs.push((start, end));
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(start) = run_start {
        if high > start {
            runs.push((start, high));
        }
    }
    runs
}

/// Runs of `true` around a full turn, returned as unwrapped angle intervals.
/// A run that crosses angle zero comes back as one interval whose end is past
/// `2 pi`.
fn circular_runs<F: Fn(f64) -> bool>(inside: F) -> Vec<(f64, f64)> {
    const SAMPLES: usize = 144;
    let step = TAU / SAMPLES as f64;
    let flags: Vec<bool> = (0..SAMPLES)
        .map(|index| inside(index as f64 * step))
        .collect();
    if flags.iter().all(|&flag| flag) {
        return vec![(0.0, TAU)];
    }
    if flags.iter().all(|&flag| !flag) {
        return Vec::new();
    }
    let bisect = |mut a: f64, mut b: f64, a_inside: bool| -> f64 {
        for _ in 0..40 {
            let middle = 0.5 * (a + b);
            if inside(middle) == a_inside {
                a = middle;
            } else {
                b = middle;
            }
        }
        0.5 * (a + b)
    };
    let start_index = flags.iter().position(|&flag| !flag).unwrap_or(0);
    let base = start_index as f64 * step;
    let mut runs = Vec::new();
    let mut run_start: Option<f64> = None;
    for offset in 1..=SAMPLES {
        let previous = (start_index + offset - 1) % SAMPLES;
        let current = (start_index + offset) % SAMPLES;
        let a = base + (offset - 1) as f64 * step;
        let b = base + offset as f64 * step;
        match (flags[previous], flags[current]) {
            (false, true) => {
                run_start = Some(bisect(a, b, false));
            }
            (true, false) => {
                if let Some(start) = run_start.take() {
                    let end = bisect(a, b, true);
                    if end > start {
                        runs.push((start, end));
                    }
                }
            }
            _ => {}
        }
    }
    runs
}
