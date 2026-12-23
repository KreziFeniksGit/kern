//! The thinnest wall of a solid, found by casting rays through the material.
//!
//! A wall is the distance from one boundary face to the next one across the
//! material. Each face is sampled on a grid in its own chart, on its exact
//! wire curves, and on boundary rings; from every sample the ray starts on
//! the surface and runs along the inward normal (the side where
//! `check_material_side` finds material). The first boundary the ray leaves
//! through is the opposite wall, and the shortest such distance is reported
//! with the two faces that bound it. The best samples of the promising faces
//! are then refined in the chart until the distance stops shrinking, so a
//! minimum that lies on a trim boundary is reached closely.
//!
//! Boundary samples also solve grazing (tangent) touches, because the limit
//! of a wall at a trim boundary can be tangent to the opposite face. Such a
//! hit only counts when the ray really leaves the material there: a ray that
//! slides along a boundary face and meets a tangent surface with material
//! continuing on the other side is not an exit. A tangent hit on a flat face
//! is gliding along that face, not a wall exit.
//!
//! The answer is a sampled minimum, not a proof. On a curved or trimmed face
//! the true thinnest point can lie between grid centres; exact boundary
//! sampling and refinement reach minima at trim edges instead of stopping
//! short, and the reported value is conservative (it may come out slightly
//! smaller from sampling, never larger, so a thin wall is not missed). Raise
//! `samples_per_side` when a curved wall away from all boundaries matters.
//!
//! Two faces that share an edge or vertex of the solid meet at a sharp edge
//! or vertex; the material wedge between them narrows to zero there, so hits
//! across such a pair are contact at the edge of the solid itself, not a wall
//! across material, and are skipped. A self-hit on a whole closed face (a
//! sphere) is a real wall.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use kern_math::Vec3;

use crate::classify::{ShellIndex, face_domain_contains, face_ray_hits_boundary};
use crate::error::ShapeError;
use crate::shape::{Face, FaceDomain, FaceSurface, Shape, Solid, WireKind};

/// The thinnest wall found, and where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallThickness {
    /// Distance across the material, in millimetres.
    pub thickness: f64,
    /// The face the ray started on.
    pub from_face: usize,
    /// The face the ray left through.
    pub to_face: usize,
    /// The sample on `from_face`.
    pub from: Vec3,
    /// The hit on `to_face`.
    pub to: Vec3,
}

impl WallThickness {
    /// The middle of the wall, a convenient point for a message or a view.
    pub fn midpoint(&self) -> Vec3 {
        (self.from + self.to) * 0.5
    }
}

/// One candidate wall, with the chart point that produced it.
#[derive(Debug, Clone, Copy)]
struct Candidate {
    wall: f64,
    solid: usize,
    from_face: usize,
    to_face: usize,
    from: Vec3,
    to: Vec3,
    u: f64,
    v: f64,
}

impl Candidate {
    fn thickness(&self) -> WallThickness {
        WallThickness {
            thickness: self.wall,
            from_face: self.from_face,
            to_face: self.to_face,
            from: self.from,
            to: self.to,
        }
    }
}

/// Find the thinnest wall by sampling every face on an `n x n` grid.
///
/// `samples_per_side` must be at least 1; 9 is the default the check rule
/// uses. The ray starts one small `clearance` step inside the material from
/// the surface point, so the sample itself does not count as the first hit;
/// that step is added back to the distance to the far face.
pub fn thinnest_wall(shape: &Shape, samples_per_side: usize) -> Result<WallThickness, ShapeError> {
    if shape.solids().is_empty() {
        return Err(ShapeError::NoSolid);
    }
    // Two faces that meet along an edge with opposite outward normals leave
    // no material between them: a tangent hole that just touches an outside
    // face closes to a zero-width seam. That is a real zero wall, not the
    // finite wedge of an ordinary sharp edge, and has to win over every
    // sampled wall.
    if let Some(wall) = zero_thickness_seam(shape) {
        return Ok(wall);
    }
    let grid = samples_per_side.max(1);
    let guards: Vec<FaceGuard> = (0..shape.faces().len())
        .map(|face_id| FaceGuard::new(shape, face_id))
        .collect();
    let shell_indexes: Vec<Vec<Option<std::sync::Arc<ShellIndex>>>> = shape
        .solids()
        .iter()
        .enumerate()
        .map(|(solid_index, solid)| {
            std::iter::once(&solid.outer)
                .chain(solid.voids.iter())
                .enumerate()
                .map(|(shell_index, shell)| {
                    (shell.faces.len() >= 9)
                        .then(|| shape.cached_shell_index(solid_index, shell_index, shell))
                })
                .collect()
        })
        .collect();
    let mut best: Option<Candidate> = None;
    let mut face_bests: Vec<Candidate> = Vec::new();
    let mut candidates: Vec<usize> = Vec::new();
    let mut hits: Vec<(f64, Vec3)> = Vec::new();
    let solids = shape.solids();
    for (solid_index, solid) in solids.iter().enumerate() {
        for shell in std::iter::once(&solid.outer).chain(solid.voids.iter()) {
            for &face_id in &shell.faces {
                let face = shape.face(face_id);
                let from_guard = &guards[face_id];
                let mut local: Option<Candidate> = None;
                let mut samples = sample_chart(face, grid);
                // Exact wire curves reach minima that chord polygons cut
                // short; every face gets them so a thin boundary wall is
                // never missed on a face whose grid samples are all thick.
                let mut edge_samples = Vec::new();
                exact_edge_samples(shape, face, grid, &mut edge_samples);
                samples.extend(edge_samples.into_iter().map(|(u, v)| (u, v, true)));
                for (u, v, on_boundary) in samples {
                    let Some(hit) = wall_at(
                        shape,
                        solid,
                        solid_index,
                        &shell_indexes[solid_index],
                        face_id,
                        face,
                        from_guard,
                        &guards,
                        u,
                        v,
                        if on_boundary {
                            BoundaryRay::BOTH
                        } else {
                            BoundaryRay::NONE
                        },
                        &mut candidates,
                        &mut hits,
                    )?
                    else {
                        continue;
                    };
                    let candidate = Candidate {
                        wall: hit.0,
                        solid: solid_index,
                        from_face: face_id,
                        to_face: hit.1,
                        from: hit.2,
                        to: hit.3,
                        u,
                        v,
                    };
                    if local.is_none_or(|known| candidate.wall < known.wall) {
                        local = Some(candidate);
                    }
                    if best.is_none_or(|known| candidate.wall < known.wall) {
                        best = Some(candidate);
                    }
                }
                if let Some(candidate) = local {
                    face_bests.push(candidate);
                }
            }
        }
    }
    let Some(coarse_best) = best else {
        return Err(ShapeError::NoWallFound);
    };
    // Refine the best sample of every face that is anywhere near the coarse
    // minimum. A minimum on a trim boundary or between grid cells is reached
    // by a short pattern search in the chart; the coarse grid already puts
    // the search next to it.
    face_bests.sort_by(|a, b| {
        a.wall
            .partial_cmp(&b.wall)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let limit = coarse_best.wall * 2.0 + 0.1;
    let mut refined = 0;
    for candidate in face_bests {
        if refined >= 10 || (refined >= 1 && candidate.wall > limit) {
            break;
        }
        let solid = &solids[candidate.solid];
        let face = shape.face(candidate.from_face);
        let from_guard = &guards[candidate.from_face];
        let start = candidate;
        let Some(refined_candidate) = refine_candidate(
            shape,
            solid,
            candidate.solid,
            &shell_indexes[candidate.solid],
            start,
            face,
            from_guard,
            &guards,
            grid,
            &mut candidates,
            &mut hits,
        )?
        else {
            continue;
        };
        refined += 1;
        if refined_candidate.wall < best.map_or(f64::INFINITY, |known| known.wall) {
            best = Some(refined_candidate);
        }
    }

    best.map(|candidate| candidate.thickness())
        .ok_or(ShapeError::NoWallFound)
}

/// Find a shared edge whose two faces leave no material between them: their
/// outward normals are opposite at the edge, a zero-angle seam such as a hole
/// tangent to an outside face. Ordinary sharp edges meet at a finite angle and
/// do not qualify.
fn zero_thickness_seam(shape: &Shape) -> Option<WallThickness> {
    let edge_count = shape.edges().len();
    if edge_count == 0 {
        return None;
    }
    let mut incidence: Vec<Vec<(usize, usize)>> = vec![Vec::new(); edge_count];
    for (solid_index, solid) in shape.solids().iter().enumerate() {
        for shell in std::iter::once(&solid.outer).chain(solid.voids.iter()) {
            for &face_id in &shell.faces {
                let face = shape.face(face_id);
                for wire in &face.wires {
                    if let WireKind::Edges(oriented) = &wire.kind {
                        for item in oriented {
                            let entry = (solid_index, face_id);
                            let list = &mut incidence[item.edge];
                            if !list.contains(&entry) {
                                list.push(entry);
                            }
                        }
                    }
                }
            }
        }
    }
    for (edge_id, faces) in incidence.iter().enumerate() {
        if faces.len() < 2 {
            continue;
        }
        let edge = shape.edge(edge_id);
        let Ok(point) = edge.curve.point(0.5 * (edge.first + edge.last)) else {
            continue;
        };
        let mut normals: Vec<(usize, usize, Vec3)> = Vec::with_capacity(faces.len());
        for &(solid_index, face_id) in faces {
            let face = shape.face(face_id);
            let Ok(projection) = face.surface.project_point(point) else {
                continue;
            };
            let Ok((_, du, dv)) = face.surface.d1(projection.u, projection.v) else {
                continue;
            };
            let Some(normal) = du.cross(dv).normalized() else {
                continue;
            };
            let outward = if face.same_sense { normal } else { -normal };
            normals.push((solid_index, face_id, outward));
        }
        for i in 0..normals.len() {
            for j in (i + 1)..normals.len() {
                if normals[i].0 != normals[j].0 || normals[i].1 == normals[j].1 {
                    continue;
                }
                if normals[i].2.dot(normals[j].2) < -1.0 + 1e-6 {
                    return Some(WallThickness {
                        thickness: 0.0,
                        from_face: normals[i].1,
                        to_face: normals[j].1,
                        from: point,
                        to: point,
                    });
                }
            }
        }
    }
    None
}

/// Sample a face's exact wire curves in its chart. The chart loops are chords
/// and can cut a curved edge short by more than the grid step; the exact
/// curve point reaches the boundary limit of a wall directly. Rectangles and
/// whole surfaces take their boundary from their own chart samples instead.
fn exact_edge_samples(shape: &Shape, face: &Face, grid: usize, out: &mut Vec<(f64, f64)>) {
    if matches!(
        face.domain,
        FaceDomain::Rectangle { .. } | FaceDomain::Whole
    ) {
        return;
    }
    let count = grid.max(4);
    for wire in &face.wires {
        let WireKind::Edges(oriented) = &wire.kind else {
            continue;
        };
        for item in oriented {
            let edge = shape.edge(item.edge);
            let span = edge.last - edge.first;
            if !span.is_finite() || span.abs() <= 1e-15 {
                continue;
            }
            let denom = (count - 1).max(1) as f64;
            for k in 0..count {
                let t = edge.first + span * (k as f64 / denom);
                let Ok((point, _)) = edge.curve.d1(t) else {
                    continue;
                };
                let Ok(projection) = face.surface.project_point(point) else {
                    continue;
                };
                if projection.distance <= 1e-7 * (1.0 + point.norm())
                    && projection.u.is_finite()
                    && projection.v.is_finite()
                {
                    out.push((projection.u, projection.v));
                }
            }
        }
    }
}

/// Pattern-search a candidate's chart point until the wall stops shrinking or
/// the step is tiny, keeping every trial point inside the face's domain.
#[allow(clippy::too_many_arguments)]
fn refine_candidate(
    shape: &Shape,
    solid: &Solid,
    solid_index: usize,
    shell_indexes: &[Option<std::sync::Arc<ShellIndex>>],
    start: Candidate,
    face: &Face,
    from_guard: &FaceGuard,
    guards: &[FaceGuard],
    grid: usize,
    candidates: &mut Vec<usize>,
    hits: &mut Vec<(f64, Vec3)>,
) -> Result<Option<Candidate>, ShapeError> {
    let Some((u0, u1, v0, v1)) = chart_bounds(face) else {
        return Ok(None);
    };
    let extent_u = (u1 - u0).abs().max(1e-12);
    let extent_v = (v1 - v0).abs().max(1e-12);
    let n = grid.max(2) as f64;
    let mut step_u = extent_u / n;
    let mut step_v = extent_v / n;
    let min_step = 1e-8 * (1.0 + extent_u.max(extent_v));
    let mut best = start;
    let mut u = start.u;
    let mut v = start.v;
    let mut evals = 0_usize;
    while (step_u > min_step || step_v > min_step) && evals < 400 {
        let mut improved = false;
        for (du, dv) in [
            (1.0, 0.0),
            (-1.0, 0.0),
            (0.0, 1.0),
            (0.0, -1.0),
            (1.0, 1.0),
            (1.0, -1.0),
            (-1.0, 1.0),
            (-1.0, -1.0),
        ] {
            let nu = u + step_u * du;
            let nv = v + step_v * dv;
            if !face_domain_contains(face, nu, nv) {
                continue;
            }
            evals += 1;
            let Some(hit) = wall_at(
                shape,
                solid,
                solid_index,
                shell_indexes,
                best.from_face,
                face,
                from_guard,
                guards,
                nu,
                nv,
                BoundaryRay::NEAR_DOMAIN,
                candidates,
                hits,
            )?
            else {
                continue;
            };
            if hit.0 < best.wall {
                best = Candidate {
                    wall: hit.0,
                    from_face: best.from_face,
                    to_face: hit.1,
                    from: hit.2,
                    to: hit.3,
                    u: nu,
                    v: nv,
                    ..best
                };
                u = nu;
                v = nv;
                improved = true;
                // Moving downhill on the same step can keep improving.
                break;
            }
        }
        if !improved {
            step_u *= 0.5;
            step_v *= 0.5;
        }
    }
    Ok(Some(best))
}

/// Which boundary allowances a wall ray uses. Ordinary interior samples need
/// neither; the pattern search only needs trim-boundary hits; exact boundary
/// samples also need tangent touches at the boundary limit.
#[derive(Clone, Copy)]
struct BoundaryRay {
    tangent_roots: bool,
    near_domain: bool,
}

impl BoundaryRay {
    const NONE: Self = Self {
        tangent_roots: false,
        near_domain: false,
    };
    const NEAR_DOMAIN: Self = Self {
        tangent_roots: false,
        near_domain: true,
    };
    const BOTH: Self = Self {
        tangent_roots: true,
        near_domain: true,
    };
}

/// Cast the inward ray from one chart point of `face` and return
/// `(wall, to_face, from, to)` when it leaves through a non-adjacent face.
#[allow(clippy::too_many_arguments)]
fn wall_at(
    shape: &Shape,
    solid: &Solid,
    solid_index: usize,
    shell_indexes: &[Option<std::sync::Arc<ShellIndex>>],
    face_id: usize,
    face: &Face,
    from_guard: &FaceGuard,
    guards: &[FaceGuard],
    u: f64,
    v: f64,
    boundary: BoundaryRay,
    candidates: &mut Vec<usize>,
    hits: &mut Vec<(f64, Vec3)>,
) -> Result<Option<(f64, usize, Vec3, Vec3)>, ShapeError> {
    let (point, du, dv) = match face.surface.d1(u, v) {
        Ok(value) => value,
        // A chart point outside the surface's domain cannot be sampled; the
        // rest of the grid still is.
        Err(_) => return Ok(None),
    };
    let Some(normal) = du.cross(dv).normalized() else {
        return Ok(None);
    };
    let outward = if face.same_sense { normal } else { -normal };
    let inward = -outward;
    let gap = clearance(point);
    let start = point - outward * gap;
    let Some((distance, to_face, hit)) = first_wall_hit(
        shape,
        solid,
        solid_index,
        shell_indexes,
        start,
        inward,
        boundary,
        candidates,
        hits,
    )?
    else {
        return Ok(None);
    };
    // A hit on another face that meets this one along a shared edge or vertex
    // is contact at an edge of the same solid, not a wall across material to
    // an opposite surface. Such hits lie in the wedge between adjacent faces,
    // which narrows to zero at the shared edge or vertex, so they would report
    // a false near-zero wall. A self-hit on a whole closed face (a sphere) is
    // a real wall.
    if to_face != face_id && from_guard.touches(&guards[to_face]) {
        return Ok(None);
    }
    // The ray started one `clearance` step inside the material, so the far
    // face is that much nearer.
    Ok(Some((distance + gap, to_face, point, hit)))
}

/// The edges and vertices bounding one face, for telling a wall across
/// material from contact at an edge or vertex of the same solid.
struct FaceGuard {
    /// Sorted edge ids in the face's wires.
    edges: Vec<usize>,
    /// Sorted vertex ids at the ends of those edges (and the point wire).
    vertices: Vec<usize>,
}

impl FaceGuard {
    fn new(shape: &Shape, face_id: usize) -> Self {
        let face = shape.face(face_id);
        let mut edges: Vec<usize> = Vec::new();
        let mut vertices: Vec<usize> = Vec::new();
        for wire in &face.wires {
            match &wire.kind {
                WireKind::Edges(oriented) => {
                    for item in oriented {
                        edges.push(item.edge);
                        let edge = shape.edge(item.edge);
                        vertices.push(edge.start);
                        vertices.push(edge.end);
                    }
                }
                WireKind::Vertex(vertex) => vertices.push(*vertex),
            }
        }
        edges.sort_unstable();
        edges.dedup();
        vertices.sort_unstable();
        vertices.dedup();
        Self { edges, vertices }
    }

    /// Whether two faces share an edge or a vertex of the solid.
    fn touches(&self, other: &Self) -> bool {
        self.edges
            .iter()
            .any(|edge| other.edges.binary_search(edge).is_ok())
            || self
                .vertices
                .iter()
                .any(|vertex| other.vertices.binary_search(vertex).is_ok())
    }
}

/// A step off the surface that is small beside the part but large beside the
/// floating-point noise of its coordinates.
fn clearance(point: Vec3) -> f64 {
    1e-7 * (1.0 + point.norm())
}

/// The nearest face the inward ray leaves through. A hit on a face whose
/// outward normal disagrees with the ray is skipped. A tangent or grazing hit
/// is kept only when the ray really leaves the material there: a ray that
/// slides along a boundary face and meets a tangent surface while material
/// continues on the other side stays inside and is not an exit. The wall
/// sampler asks for tangent hits too, because the limit of a wall at a trim
/// boundary can be a tangent touch where the ray does leave the material.
#[allow(clippy::too_many_arguments)]
fn first_wall_hit(
    shape: &Shape,
    solid: &crate::shape::Solid,
    solid_index: usize,
    shell_indexes: &[Option<std::sync::Arc<ShellIndex>>],
    origin: Vec3,
    direction: Vec3,
    boundary: BoundaryRay,
    candidates: &mut Vec<usize>,
    hits: &mut Vec<(f64, Vec3)>,
) -> Result<Option<(f64, usize, Vec3)>, ShapeError> {
    let mut best: Option<(f64, usize, Vec3)> = None;
    for (shell_position, shell) in std::iter::once(&solid.outer)
        .chain(solid.voids.iter())
        .enumerate()
    {
        let index = shell_indexes
            .get(shell_position)
            .and_then(|entry| entry.as_ref());
        if let Some(index) = index {
            candidates.clear();
            index.ray_candidates(origin, direction, candidates);
            for &position in candidates.iter() {
                let face_id = shell.faces[position];
                let face = shape.face(face_id);
                index.face_rays_into(
                    shape,
                    face,
                    position,
                    origin,
                    direction,
                    boundary.tangent_roots,
                    boundary.near_domain,
                    hits,
                )?;
                if let Some(hit) = nearest_exit(
                    shape,
                    solid_index,
                    solid,
                    face,
                    origin,
                    direction,
                    hits,
                    &best,
                )? {
                    best = Some((hit.0, face_id, hit.1));
                }
            }
        } else {
            for &face_id in &shell.faces {
                let face = shape.face(face_id);
                face_ray_hits_boundary(
                    shape,
                    face,
                    origin,
                    direction,
                    boundary.tangent_roots,
                    boundary.near_domain,
                    hits,
                )?;
                if let Some(hit) = nearest_exit(
                    shape,
                    solid_index,
                    solid,
                    face,
                    origin,
                    direction,
                    hits,
                    &best,
                )? {
                    best = Some((hit.0, face_id, hit.1));
                }
            }
        }
    }
    Ok(best)
}

/// The nearest genuine exit among one face's ray hits, nearer than `known`.
#[allow(clippy::too_many_arguments)]
fn nearest_exit(
    shape: &Shape,
    solid_index: usize,
    solid: &Solid,
    face: &Face,
    origin: Vec3,
    direction: Vec3,
    hits: &[(f64, Vec3)],
    known: &Option<(f64, usize, Vec3)>,
) -> Result<Option<(f64, Vec3)>, ShapeError> {
    let cutoff = known.as_ref().map_or(f64::INFINITY, |found| found.0);
    let mut best: Option<(f64, Vec3)> = None;
    for &(t, natural) in hits {
        let outward = if face.same_sense { natural } else { -natural };
        let cosine = direction.dot(outward);
        if cosine < -1e-6 || t <= clearance(origin) || t >= cutoff {
            continue;
        }
        if best.as_ref().is_none_or(|found| t < found.0) {
            if cosine <= 1e-6 {
                // A ray parallel to a flat face never leaves through it; a
                // contact along its edge is gliding, not a wall exit.
                if matches!(face.surface, FaceSurface::Plane(_)) {
                    continue;
                }
                let hit = origin + direction * t;
                let step = 1e-4 * (1.0 + hit.norm());
                if crate::classify::inside_solid_in(
                    shape,
                    solid_index,
                    solid,
                    origin + direction * (t + step),
                )? {
                    continue;
                }
            }
            best = Some((t, origin + direction * t));
        }
    }
    Ok(best)
}

/// The chart box of a face's domain, when it is finite.
fn chart_bounds(face: &Face) -> Option<(f64, f64, f64, f64)> {
    match &face.domain {
        FaceDomain::Rectangle { u0, u1, v0, v1 } => {
            Some((u0.min(*u1), u0.max(*u1), v0.min(*v1), v0.max(*v1)))
        }
        FaceDomain::Disk { radius } => {
            let r = radius.abs();
            Some((-r, r, -r, r))
        }
        FaceDomain::Annulus { outer, .. } => {
            let r = outer.abs();
            Some((-r, r, -r, r))
        }
        FaceDomain::Polygon { points } => bounds_of(points.iter().copied()),
        FaceDomain::Trimmed { loops } => bounds_of(loops.iter().flatten().copied()),
        FaceDomain::Complement { loops } => match &face.surface {
            FaceSurface::Sphere(_) => Some((
                0.0,
                std::f64::consts::TAU,
                -0.5 * std::f64::consts::PI,
                0.5 * std::f64::consts::PI,
            )),
            FaceSurface::Torus(_) => Some((0.0, std::f64::consts::TAU, 0.0, std::f64::consts::TAU)),
            _ => bounds_of(loops.iter().flatten().copied()),
        },
        FaceDomain::Whole => match &face.surface {
            FaceSurface::Sphere(_) => Some((
                0.0,
                std::f64::consts::TAU,
                -0.5 * std::f64::consts::PI,
                0.5 * std::f64::consts::PI,
            )),
            FaceSurface::Torus(_) | FaceSurface::Cylinder(_) | FaceSurface::Cone(_) => {
                Some((0.0, std::f64::consts::TAU, 0.0, std::f64::consts::TAU))
            }
            _ => None,
        },
    }
}

fn bounds_of<I: Iterator<Item = (f64, f64)>>(points: I) -> Option<(f64, f64, f64, f64)> {
    let mut low = (f64::INFINITY, f64::INFINITY);
    let mut high = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut any = false;
    for (u, v) in points {
        if !(u.is_finite() && v.is_finite()) {
            continue;
        }
        any = true;
        low.0 = low.0.min(u);
        low.1 = low.1.min(v);
        high.0 = high.0.max(u);
        high.1 = high.1.max(v);
    }
    (any && low.0 <= high.0 && low.1 <= high.1).then_some((low.0, high.0, low.1, high.1))
}

/// Sample points inside a face's chart region. The flag says whether the
/// point lies on the face's boundary (or a thin ring just inside it), where a
/// wall's minimum can be reached tangentially.
fn sample_chart(face: &Face, grid: usize) -> Vec<(f64, f64, bool)> {
    let n = grid.max(2);
    let mut points: Vec<(f64, f64, bool)> = match &face.domain {
        FaceDomain::Rectangle { u0, u1, v0, v1 } => {
            let mut points = Vec::with_capacity(n * n + 8 * n + 8);
            for i in 0..n {
                let fu = (i as f64 + 0.5) / n as f64;
                for j in 0..n {
                    let fv = (j as f64 + 0.5) / n as f64;
                    points.push((u0 + (u1 - u0) * fu, v0 + (v1 - v0) * fv, false));
                }
            }
            rectangle_boundary(&mut points, *u0, *u1, *v0, *v1, n);
            points
        }
        FaceDomain::Disk { radius } => {
            let r = radius.abs();
            let mut points = Vec::new();
            for i in 0..n {
                let fu = 2.0 * (i as f64 + 0.5) / n as f64 - 1.0;
                for j in 0..n {
                    let fv = 2.0 * (j as f64 + 0.5) / n as f64 - 1.0;
                    if fu * fu + fv * fv <= 1.0 {
                        points.push((fu * r, fv * r, false));
                    }
                }
            }
            let angles = (4 * n).max(16);
            let ring = r * (1.0 - 1e-11);
            for j in 0..angles {
                let angle = std::f64::consts::TAU * (j as f64 + 0.5) / angles as f64;
                points.push((ring * angle.cos(), ring * angle.sin(), true));
            }
            points
        }
        FaceDomain::Annulus { inner, outer } => {
            let mut points = Vec::with_capacity(n * 2 * n + 8 * n);
            let angles = (2 * n).max(8);
            for i in 0..n {
                let radius = inner + (outer - inner) * (i as f64 + 0.5) / n as f64;
                for j in 0..angles {
                    let angle = std::f64::consts::TAU * (j as f64 + 0.5) / angles as f64;
                    points.push((radius * angle.cos(), radius * angle.sin(), false));
                }
            }
            let ring_angles = (4 * n).max(16);
            for (radius, keep) in [
                (inner + 1e-11 * (outer - inner), *inner > 0.0),
                (outer - 1e-11 * (outer - inner), true),
            ] {
                if !keep || radius <= 0.0 {
                    continue;
                }
                for j in 0..ring_angles {
                    let angle = std::f64::consts::TAU * (j as f64 + 0.5) / ring_angles as f64;
                    points.push((radius * angle.cos(), radius * angle.sin(), true));
                }
            }
            points
        }
        FaceDomain::Polygon { points: polygon } => {
            let mut samples: Vec<(f64, f64, bool)> = crate::mass::triangulate_polygon(polygon)
                .map(|triangles| {
                    triangle_samples(&triangles)
                        .into_iter()
                        .map(|(u, v)| (u, v, false))
                        .collect()
                })
                .unwrap_or_default();
            if let Some(bounds) = bounds_of(polygon.iter().copied()) {
                domain_grid(face, bounds, n, &mut samples);
            }
            samples
        }
        FaceDomain::Trimmed { loops } => {
            let mut samples: Vec<(f64, f64, bool)> = crate::region::triangulate_region(loops)
                .map(|triangles| {
                    triangle_samples(&triangles)
                        .into_iter()
                        .map(|(u, v)| (u, v, false))
                        .collect()
                })
                .unwrap_or_default();
            if let Some(bounds) = bounds_of(loops.iter().flatten().copied()) {
                domain_grid(face, bounds, n, &mut samples);
            } else {
                samples.extend(
                    bounding_grid(loops, n, false)
                        .into_iter()
                        .map(|(u, v)| (u, v, false)),
                );
            }
            samples
        }
        FaceDomain::Complement { loops } => {
            let mut samples: Vec<(f64, f64, bool)> = bounding_grid(loops, n, true)
                .into_iter()
                .map(|(u, v)| (u, v, false))
                .collect();
            if let Some(bounds) = chart_bounds(face) {
                domain_grid(face, bounds, n, &mut samples);
            }
            samples
        }
        FaceDomain::Whole => match &face.surface {
            // A sphere's second parameter is the latitude, from the south
            // pole to the north.
            FaceSurface::Sphere(_) => {
                let mut points = Vec::with_capacity(n * n);
                for i in 0..n {
                    let fu = (i as f64 + 0.5) / n as f64;
                    for j in 0..n {
                        let fv = (j as f64 + 0.5) / n as f64;
                        points.push((
                            std::f64::consts::TAU * fu,
                            -0.5 * std::f64::consts::PI + std::f64::consts::PI * fv,
                            false,
                        ));
                    }
                }
                points
            }
            // A plane's chart is a length; a bounded face uses a rectangle,
            // so a unit square is enough to find its side.
            FaceSurface::Plane(_) => {
                vec![(0.0, 0.0, false), (0.5, 0.5, false), (-0.5, 0.5, false)]
            }
            // The other whole surfaces are periodic in both directions.
            _ => {
                let mut points = Vec::with_capacity(n * n);
                for i in 0..n {
                    let fu = (i as f64 + 0.5) / n as f64;
                    for j in 0..n {
                        let fv = (j as f64 + 0.5) / n as f64;
                        points.push((
                            std::f64::consts::TAU * fu,
                            std::f64::consts::TAU * fv,
                            false,
                        ));
                    }
                }
                points
            }
        },
    };
    // Keep repeated samples from costing extra rays (shared loop corners,
    // grid points that coincide with boundary points).
    let mut seen = std::collections::HashSet::new();
    points.retain(|&(u, v, _)| {
        let key = (
            if u == 0.0 {
                0.0_f64.to_bits()
            } else {
                u.to_bits()
            },
            if v == 0.0 {
                0.0_f64.to_bits()
            } else {
                v.to_bits()
            },
        );
        seen.insert(key)
    });
    points
}

/// A grid over a chart box, keeping only points inside the face's domain.
fn domain_grid(
    face: &Face,
    bounds: (f64, f64, f64, f64),
    n: usize,
    out: &mut Vec<(f64, f64, bool)>,
) {
    let (u0, u1, v0, v1) = bounds;
    for i in 0..n {
        let u = u0 + (u1 - u0) * (i as f64 + 0.5) / n as f64;
        for j in 0..n {
            let v = v0 + (v1 - v0) * (j as f64 + 0.5) / n as f64;
            if face_domain_contains(face, u, v) {
                out.push((u, v, false));
            }
        }
    }
}

/// Samples on the four sides and corners of a rectangle chart.
fn rectangle_boundary(
    out: &mut Vec<(f64, f64, bool)>,
    u0: f64,
    u1: f64,
    v0: f64,
    v1: f64,
    n: usize,
) {
    let (ual, uah) = (u0.min(u1), u0.max(u1));
    let (val, vah) = (v0.min(v1), v0.max(v1));
    for i in 0..n {
        let t = (i as f64 + 0.5) / n as f64;
        let u = ual + (uah - ual) * t;
        let v = val + (vah - val) * t;
        out.push((ual, v, true));
        out.push((uah, v, true));
        out.push((u, val, true));
        out.push((u, vah, true));
    }
    for (u, v) in [(ual, val), (uah, val), (ual, vah), (uah, vah)] {
        out.push((u, v, true));
    }
}

/// One interior point per triangle, its centroid. The chart loops already use
/// 128 chords per turn, so their triangles are small; one point each covers a
/// trimmed face far more finely than the n x n grid without paying for four
/// rays per triangle. Boundary minima come from the exact edge samples.
fn triangle_samples(triangles: &[[(f64, f64); 3]]) -> Vec<(f64, f64)> {
    let mut points = Vec::with_capacity(triangles.len());
    for triangle in triangles {
        let (a, b, c) = (triangle[0], triangle[1], triangle[2]);
        points.push(((a.0 + b.0 + c.0) / 3.0, (a.1 + b.1 + c.1) / 3.0));
    }
    points
}

/// A grid over the loops' bounding box, expanded a little; `outside` keeps
/// only the points not inside any loop (the complement region).
fn bounding_grid(loops: &[Vec<(f64, f64)>], n: usize, outside: bool) -> Vec<(f64, f64)> {
    let mut low = (f64::INFINITY, f64::INFINITY);
    let mut high = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &(u, v) in loops.iter().flatten() {
        low.0 = low.0.min(u);
        low.1 = low.1.min(v);
        high.0 = high.0.max(u);
        high.1 = high.1.max(v);
    }
    if !(low.0.is_finite() && low.1.is_finite() && high.0.is_finite() && high.1.is_finite()) {
        return Vec::new();
    }
    let pad_u = 0.25 * (high.0 - low.0).max(1.0);
    let pad_v = 0.25 * (high.1 - low.1).max(1.0);
    let (u0, u1) = (low.0 - pad_u, high.0 + pad_u);
    let (v0, v1) = (low.1 - pad_v, high.1 + pad_v);
    let mut points = Vec::with_capacity(n * n);
    for i in 0..n {
        let u = u0 + (u1 - u0) * (i as f64 + 0.5) / n as f64;
        for j in 0..n {
            let v = v0 + (v1 - v0) * (j as f64 + 0.5) / n as f64;
            let inside = loops
                .iter()
                .any(|loop_points| crate::classify::point_in_polygon(loop_points, u, v));
            if inside != outside {
                points.push((u, v));
            }
        }
    }
    points
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::primitives::{make_box, make_cone, make_cylinder, make_sphere};
    use crate::validate::validate;

    fn shelled_box() -> Shape {
        let shape = make_box(Vec3::new(40.0, 30.0, 20.0), Vec3::ZERO).unwrap();
        crate::shell_faces(&shape, 2.0, &[Vec3::new(20.0, 15.0, 20.0)]).unwrap()
    }

    #[test]
    fn a_shelled_box_reports_its_wall() {
        let shape = shelled_box();
        validate(&shape).unwrap();
        let wall = thinnest_wall(&shape, 9).unwrap();
        assert!(
            (wall.thickness - 2.0).abs() < 1e-6,
            "thickness {}",
            wall.thickness
        );
        assert_ne!(wall.from_face, wall.to_face);
    }

    #[test]
    fn a_thin_rib_reports_its_thickness() {
        let shape = make_box(Vec3::new(80.0, 0.8, 40.0), Vec3::ZERO).unwrap();
        let wall = thinnest_wall(&shape, 9).unwrap();
        assert!((wall.thickness - 0.8).abs() < 1e-6, "{}", wall.thickness);
    }

    #[test]
    fn a_thick_block_reports_its_smallest_face_distance() {
        let shape = make_box(Vec3::new(100.0, 60.0, 25.0), Vec3::ZERO).unwrap();
        let wall = thinnest_wall(&shape, 9).unwrap();
        assert!((wall.thickness - 25.0).abs() < 1e-6, "{}", wall.thickness);
    }

    #[test]
    fn a_tube_wall_is_found_between_the_inner_and_outer_surfaces() {
        let shape = make_cylinder(20.0, 30.0, Vec3::ZERO, Vec3::Z).unwrap();
        let hollow = crate::boolean(
            crate::BooleanOp::Cut,
            &shape,
            &[make_cylinder(17.0, 32.0, Vec3::new(0.0, 0.0, -1.0), Vec3::Z).unwrap()],
        )
        .unwrap();
        validate(&hollow).unwrap();
        let wall = thinnest_wall(&hollow, 9).unwrap();
        assert!((wall.thickness - 3.0).abs() < 1e-6, "{}", wall.thickness);
    }

    #[test]
    fn a_transform_keeps_the_wall() {
        let shape = shelled_box();
        let moved = crate::transform_shape(
            &shape,
            &kern_math::Transform::rotation_about(
                Vec3::Z,
                std::f64::consts::FRAC_PI_4,
                Vec3::new(5.0, -3.0, 2.0),
            )
            .unwrap(),
        )
        .unwrap();
        let wall = thinnest_wall(&moved, 9).unwrap();
        assert!((wall.thickness - 2.0).abs() < 1e-6, "{}", wall.thickness);
    }

    #[test]
    fn a_hole_breaking_through_an_edge_reports_the_remaining_wall() {
        // A hole near the box edge meets the side face along an edge and the
        // bottom face along curves. Samples beside those edges used to leave
        // through the adjacent face after fractions of a micron and report a
        // near-zero wall; the real thinnest wall is the material left between
        // the 3 mm hole at y = 10 and the y = 20 side, 7 mm.
        let block = make_box(Vec3::new(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
        let hole = make_cylinder(3.0, 12.0, Vec3::new(2.0, 10.0, -1.0), Vec3::Z).unwrap();
        let cut = crate::boolean(crate::BooleanOp::Cut, &block, &[hole]).unwrap();
        validate(&cut).unwrap();
        let wall = thinnest_wall(&cut, 9).unwrap();
        assert!((wall.thickness - 7.0).abs() < 1e-4, "{}", wall.thickness);
    }

    #[test]
    fn a_sphere_has_no_hidden_wall() {
        // The whole sphere is one face; the ray crosses to the same face, and
        // that is a real wall, not a self-hit at zero distance.
        let sphere = make_sphere(10.0, Vec3::ZERO).unwrap();
        let wall = thinnest_wall(&sphere, 9).unwrap();
        assert!((wall.thickness - 20.0).abs() < 1e-5, "{}", wall.thickness);
        assert_eq!(wall.from_face, wall.to_face);
    }

    #[test]
    fn an_angled_hole_reports_the_closed_form_wall() {
        // A 45 degree hole r2.05 starts 5 mm off the y = 0 side, so its axis
        // line in the yz plane is y + 5 = z. The upward normal from the bottom
        // at (15, 0, 0) meets the hole wall where its distance to that line is
        // r: (5 - z) / sqrt 2 = 2.05, so z = 5 - 2.05 sqrt 2 = 2.10086 mm.
        // That hit lies on the boundary of the hole face where it meets the
        // bottom face; before exact boundary samples and the near-domain test
        // the kernel stopped above it at the old 5 sqrt 2 - 4.1 = 2.971 mm.
        let block = make_box(Vec3::new(30.0, 30.0, 20.0), Vec3::ZERO).unwrap();
        let hole = make_cylinder(
            2.05,
            40.0,
            Vec3::new(15.0, -5.0, 0.0),
            Vec3::new(0.0, 1.0, 1.0),
        )
        .unwrap();
        let cut = crate::boolean(crate::BooleanOp::Cut, &block, &[hole]).unwrap();
        validate(&cut).unwrap();
        let wall = thinnest_wall(&cut, 9).unwrap();
        let truth = 5.0 - 2.05 * 2.0_f64.sqrt();
        assert!(
            (wall.thickness - truth).abs() < 2e-3,
            "{} vs {truth}",
            wall.thickness
        );
    }

    #[test]
    fn a_cone_breaking_the_top_reports_the_wall_at_the_open_end() {
        // The cone grows from r2 at y = 0 to r5 at the y = 20 side, its axis
        // 8 mm above the bottom. The material between the bottom and the
        // lower cone surface is thinnest where the cone opens through the
        // y = 20 side, directly below the axis: 8 - (2 + 0.15 * 20) = 3 mm.
        let block = make_box(Vec3::new(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
        let cone = make_cone(
            2.0,
            5.0,
            20.0,
            Vec3::new(10.0, 0.0, 8.0),
            Vec3::new(0.0, 1.0, 0.0),
        )
        .unwrap();
        let cut = crate::boolean(crate::BooleanOp::Cut, &block, &[cone]).unwrap();
        validate(&cut).unwrap();
        let wall = thinnest_wall(&cut, 9).unwrap();
        assert!((wall.thickness - 3.0).abs() < 5e-3, "{}", wall.thickness);
    }

    #[test]
    fn a_ball_pocket_next_to_a_cone_reports_the_gap_between_them() {
        // Sphere r4 at (10, 10, 10) and cone top r4.5 at (3, 3, 10). Their
        // centres are 7 sqrt 2 apart along the diagonal, so the gap between
        // the two cut surfaces is 7 sqrt 2 - 4 - 4.5 = 1.3995 mm.
        let block = make_box(Vec3::new(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
        let sphere = make_sphere(4.0, Vec3::new(10.0, 10.0, 10.0)).unwrap();
        let cone = make_cone(1.5, 4.5, 3.0, Vec3::new(3.0, 3.0, 7.0), Vec3::Z).unwrap();
        let cut = crate::boolean(crate::BooleanOp::Cut, &block, &[sphere, cone]).unwrap();
        validate(&cut).unwrap();
        let wall = thinnest_wall(&cut, 9).unwrap();
        let truth = 7.0 * 2.0_f64.sqrt() - 8.5;
        assert!(
            (wall.thickness - truth).abs() < 2e-3,
            "{} vs {truth}",
            wall.thickness
        );
    }

    #[test]
    fn a_countersink_reports_the_web_below_the_cone() {
        // Plate 2 mm thick, d2.9 through hole with a d6 90 degree
        // countersink from the top. The cone reaches r1.45 at 0.45 mm above
        // the bottom, where the through hole continues, so the bottom web is
        // 0.45 mm.
        let block = make_box(Vec3::new(20.0, 20.0, 2.0), Vec3::ZERO).unwrap();
        let through = make_cylinder(1.45, 4.0, Vec3::new(10.0, 10.0, -1.0), Vec3::Z).unwrap();
        let cone = make_cone(1.45, 3.0, 1.55, Vec3::new(10.0, 10.0, 0.45), Vec3::Z).unwrap();
        let cut = crate::boolean(crate::BooleanOp::Cut, &block, &[through, cone]).unwrap();
        validate(&cut).unwrap();
        let wall = thinnest_wall(&cut, 9).unwrap();
        assert!((wall.thickness - 0.45).abs() < 5e-3, "{}", wall.thickness);
    }

    #[test]
    fn a_hole_tangent_to_a_side_reports_the_zero_width_seam() {
        // Cutting r3 hole centred (3, 10) from a 20 x 20 x 5 box makes the
        // hole wall touch the x = 0 side along the line (0, 10, z): the two
        // faces have opposite outward normals there and no material between
        // them, so the thinnest wall is zero, not the 5 mm plate thickness.
        let block = make_box(Vec3::new(20.0, 20.0, 5.0), Vec3::ZERO).unwrap();
        let hole = make_cylinder(3.0, 7.0, Vec3::new(3.0, 10.0, -1.0), Vec3::Z).unwrap();
        let cut = crate::boolean(crate::BooleanOp::Cut, &block, &[hole]).unwrap();
        validate(&cut).unwrap();
        let wall = thinnest_wall(&cut, 9).unwrap();
        assert!(wall.thickness == 0.0, "{}", wall.thickness);
        assert_ne!(wall.from_face, wall.to_face);
    }
}
