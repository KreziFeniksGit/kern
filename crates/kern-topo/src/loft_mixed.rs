//! General lofts with circular and mixed circle/polygon sections.
//!
//! The section correspondence follows OCCT `BRepFill_CompatibleWires`
//! (`SameNumberByPolarMethod`): when the sections do not share the same edge
//! count or are all C1, every station vertex is projected along a radial ray
//! from the next section's curve centroid, inserting new vertices on the
//! pierced section with the same ten-percent edge-parameter snap window.
//! Lateral faces are the same clamped Bezier fits of each span that
//! `BRepOffsetAPI_ThruSections` builds: a single Bezier span in v with
//! chord-length section parameters for a smooth loft, and one bilinear-in-v
//! surface per station span for a ruled loft. Exact circular rims and planar
//! caps are kept exact.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::f64::consts::TAU;

use kern_math::{BSplineCurve, BSplineSurface, Circle, Frame, KnotData, MAX_DEGREE, Plane, Vec3};

use crate::curved::{Seg, circle_profile, close_profile, make_circle_loft, plane_of, segments_in};
use crate::error::ShapeError;
use crate::loft::{bad, check_polygon, corners, unsupported};
use crate::loft_general::{binomial, solve_bernstein};
use crate::shape::{
    EdgeCurve, EdgeId, FaceDomain, FaceSurface, OrientedEdge, Shape, ShapeBuilder, Shell,
    SolidClass, VertexId, Wire, WireKind,
};

type P2 = (f64, f64);

fn sub(a: P2, b: P2) -> P2 {
    (a.0 - b.0, a.1 - b.1)
}

fn cross(a: P2, b: P2) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

fn dist(a: P2, b: P2) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn seg_length(seg: &Seg) -> f64 {
    match *seg {
        Seg::Line { a, b } => dist(a, b),
        Seg::Arc { sweep, .. } => sweep.abs(),
    }
}

fn seg_start(seg: &Seg) -> P2 {
    match *seg {
        Seg::Line { a, .. } => a,
        Seg::Arc { a, .. } => a,
    }
}

fn seg_point_at(seg: &Seg, s: f64) -> P2 {
    match *seg {
        Seg::Line { a, b } => {
            let length = dist(a, b);
            let t = if length > 0.0 {
                (s / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        }
        Seg::Arc {
            center,
            radius,
            start,
            sweep,
            ..
        } => {
            let dir = if sweep >= 0.0 { 1.0 } else { -1.0 };
            let angle = start + dir * s;
            (
                center.0 + radius * angle.cos(),
                center.1 + radius * angle.sin(),
            )
        }
    }
}

fn seg_param_of(seg: &Seg, point: P2) -> f64 {
    match *seg {
        Seg::Line { a, b } => {
            let e = sub(b, a);
            let length2 = e.0 * e.0 + e.1 * e.1;
            if length2 <= 0.0 {
                return 0.0;
            }
            let p = sub(point, a);
            ((p.0 * e.0 + p.1 * e.1) / length2).clamp(0.0, 1.0) * length2.sqrt()
        }
        Seg::Arc {
            center,
            radius: _,
            start,
            sweep,
            ..
        } => {
            let raw = (point.1 - center.1).atan2(point.0 - center.0);
            let total = sweep.abs();
            let value = if sweep >= 0.0 {
                (raw - start).rem_euclid(TAU)
            } else {
                (start - raw).rem_euclid(TAU)
            };
            if total >= TAU - 1e-9 && value > TAU - 1e-12 {
                total
            } else {
                value.min(total)
            }
        }
    }
}

/// A section plane placed in the shared two-dimensional chart.
struct Section {
    segs: Vec<Seg>,
    height: f64,
}

#[derive(Clone, Copy)]
struct Piece {
    seg: usize,
    s0: f64,
    s1: f64,
}

struct Wire2 {
    verts: Vec<usize>,
    pieces: Vec<Piece>,
    center: P2,
}

struct ParsedLoft {
    sections: Vec<Section>,
    normal: Vec3,
    origin: Vec3,
    x: Vec3,
    y: Vec3,
    scale: f64,
}

fn parse_sections(sections: &[(Vec<Vec3>, Vec<Option<Vec3>>)]) -> Result<ParsedLoft, ShapeError> {
    if sections.len() < 2 {
        return bad(format!(
            "a loft needs at least two sections; got {}",
            sections.len()
        ));
    }
    if sections.len() - 1 > MAX_DEGREE {
        return unsupported(format!(
            "a smooth loft through {} sections would need degree {} in v, above the \
             kernel's degree limit of {MAX_DEGREE}; use a ruled loft or fewer sections",
            sections.len(),
            sections.len() - 1
        ));
    }
    let mut first_origin = Vec3::ZERO;
    let mut first_normal = Vec3::ZERO;
    let mut scale = 1.0_f64;
    let mut pending: Vec<(Vec<Vec3>, Vec<Option<Vec3>>)> = Vec::with_capacity(sections.len());
    let mut frame: Option<Frame> = None;

    for (index, (raw_corners, raw_through)) in sections.iter().enumerate() {
        let (closed, through) = close_profile(raw_corners, raw_through);
        for point in closed
            .iter()
            .copied()
            .chain(through.iter().flatten().copied())
        {
            if !point.is_finite() {
                return Err(ShapeError::NotFinite);
            }
            scale = scale
                .max(point.x.abs())
                .max(point.y.abs())
                .max(point.z.abs());
        }
        let any_arc = through.iter().any(Option::is_some);
        let planar = if any_arc {
            match circle_profile(&closed, &through) {
                Ok(Ok(_circle)) => {}
                Ok(Err(reason)) => {
                    return unsupported(format!(
                        "loft section {} uses arc_through entries but is not a single full \
                         circle ({reason}); a curved loft section that is not a full circle \
                         would need a B-spline surface, which this kernel does not build. Use \
                         plain corners for a polygon loft, or make every section a full circle.",
                        index + 1
                    ));
                }
                Err(error) => return Err(error),
            }
            plane_of(&closed, &through)?
        } else {
            let points = corners(&closed);
            let (normal, _centroid, section_scale) =
                check_polygon(&points, &format!("section {}", index + 1))?;
            scale = scale.max(section_scale);
            crate::curved::Planar {
                origin: points[0],
                normal,
            }
        };
        if index == 0 {
            first_origin = planar.origin;
            first_normal = planar.normal;
            frame = Some(Frame::new(first_origin, first_normal)?);
        } else {
            let dot = planar.normal.dot(first_normal);
            if dot < -1.0 + 1e-7 {
                return bad(format!(
                    "loft section {} is wound the wrong way: its normal points against \
                     section 1's normal; list the corners of every section in the same \
                     direction",
                    index + 1
                ));
            }
            if dot < 1.0 - 1e-7 {
                return unsupported(format!(
                    "loft section {} is tilted {:.3} degrees from section 1; a loft between \
                     non-parallel sections is a general B-spline surface, which this kernel \
                     does not build. Keep every section parallel.",
                    index + 1,
                    dot.clamp(-1.0, 1.0).acos().to_degrees()
                ));
            }
        }
        pending.push((closed, through));
    }
    let base = match frame {
        Some(frame) => frame,
        None => return bad("the loft has no sections".to_string()),
    };
    let (x, y) = (base.x(), base.y());
    let tol = 1e-7 * scale;
    let mut parsed = Vec::with_capacity(sections.len());
    let mut previous_height: Option<f64> = None;
    for (index, (closed, through)) in pending.iter().enumerate() {
        let height = if index == 0 {
            0.0
        } else {
            (closed[0] - first_origin).dot(first_normal)
        };
        if let Some(previous) = previous_height {
            if height <= previous + tol {
                return bad(format!(
                    "loft section {} is not strictly ahead of section {} along the loft \
                     direction (their separation is {:.6} mm); consecutive sections must be \
                     ordered along the loft without touching or crossing",
                    index + 1,
                    index,
                    height - previous
                ));
            }
        }
        previous_height = Some(height);
        let segs = segments_in(closed, through, first_origin, x, y)?;
        parsed.push(Section { segs, height });
    }
    Ok(ParsedLoft {
        sections: parsed,
        normal: first_normal,
        origin: first_origin,
        x,
        y,
        scale,
    })
}

impl ParsedLoft {
    fn point3(&self, section: usize, point: P2) -> Vec3 {
        self.origin
            + self.x * point.0
            + self.y * point.1
            + self.normal * self.sections[section].height
    }

    fn seg(&self, section: usize, seg: usize) -> &Seg {
        &self.sections[section].segs[seg]
    }
}

struct Universe {
    points: Vec<P2>,
    wires_of: Vec<usize>,
}

impl Universe {
    fn new() -> Self {
        Self {
            points: Vec::new(),
            wires_of: Vec::new(),
        }
    }

    fn add(&mut self, point: P2, wire: usize) -> usize {
        let id = self.points.len();
        self.points.push(point);
        self.wires_of.push(wire);
        id
    }

    fn search_root(&self, vertex: usize, map: &[Vec<usize>]) -> Option<usize> {
        for (key, list) in map.iter().enumerate() {
            if list.contains(&vertex) {
                return Some(key);
            }
        }
        None
    }
}

/// The arc-length-weighted centroid of a section outline, which is the point
/// OCCT's `BRepGProp` linear properties give for a single closed circle edge
/// and, for split outlines, the centre of mass of the wire.
fn wire_center(section: &Section, pieces: &[Piece]) -> P2 {
    let mut sum = (0.0, 0.0);
    let mut total = 0.0_f64;
    for piece in pieces {
        let seg = &section.segs[piece.seg];
        let length = match *seg {
            Seg::Line { .. } => {
                let a = seg_point_at(seg, piece.s0);
                let b = seg_point_at(seg, piece.s1);
                dist(a, b)
            }
            Seg::Arc { radius, .. } => radius * (piece.s1 - piece.s0).abs(),
        };
        if length <= 0.0 {
            continue;
        }
        let average = match *seg {
            Seg::Line { .. } => {
                let a = seg_point_at(seg, piece.s0);
                let b = seg_point_at(seg, piece.s1);
                ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)
            }
            Seg::Arc {
                center,
                radius,
                start,
                sweep,
                ..
            } => {
                let dir = if sweep >= 0.0 { 1.0 } else { -1.0 };
                let t0 = start + dir * piece.s0;
                let t1 = start + dir * piece.s1;
                let mid = (t0 + t1) * 0.5;
                let half = (t1 - t0) * 0.5;
                let factor = if half.abs() > 1e-12 {
                    half.sin() / half
                } else {
                    1.0 - half * half / 6.0
                };
                (
                    center.0 + radius * mid.cos() * factor,
                    center.1 + radius * mid.sin() * factor,
                )
            }
        };
        sum.0 += average.0 * length;
        sum.1 += average.1 * length;
        total += length;
    }
    if total > 0.0 {
        (sum.0 / total, sum.1 / total)
    } else {
        (0.0, 0.0)
    }
}

fn initial_wires(parsed: &ParsedLoft, universe: &mut Universe) -> Vec<Wire2> {
    let mut wires = Vec::with_capacity(parsed.sections.len());
    for (wire_index, section) in parsed.sections.iter().enumerate() {
        let mut verts = Vec::with_capacity(section.segs.len());
        let mut pieces = Vec::with_capacity(section.segs.len());
        for (seg_index, seg) in section.segs.iter().enumerate() {
            let point = seg_start(seg);
            verts.push(universe.add(point, wire_index));
            pieces.push(Piece {
                seg: seg_index,
                s0: 0.0,
                s1: seg_length(seg),
            });
        }
        let center = wire_center(section, &pieces);
        wires.push(Wire2 {
            verts,
            pieces,
            center,
        });
    }
    wires
}

struct RayHit {
    piece: usize,
    s: f64,
    point: P2,
    t: f64,
}

fn ray_piece_hit(seg: &Seg, piece: Piece, center: P2, pnew: P2) -> Option<(f64, f64, P2)> {
    let direction = sub(pnew, center);
    if direction.0 == 0.0 && direction.1 == 0.0 {
        return None;
    }
    match *seg {
        Seg::Line { .. } => {
            let a = seg_point_at(seg, piece.s0);
            let b = seg_point_at(seg, piece.s1);
            let edge = sub(b, a);
            let denom = cross(direction, edge);
            let scale = direction.0.hypot(direction.1) * edge.0.hypot(edge.1);
            if denom.abs() <= 1e-14 * scale {
                return None;
            }
            let diff = sub(a, center);
            let t = cross(diff, edge) / denom;
            let u = cross(diff, direction) / denom;
            if t < -1e-9 || !(-1e-9..=1.0 + 1e-9).contains(&u) {
                return None;
            }
            let u = u.clamp(0.0, 1.0);
            let s = piece.s0 + (piece.s1 - piece.s0) * u;
            Some((t, s, seg_point_at(seg, s)))
        }
        Seg::Arc {
            center: arc_center,
            radius,
            ..
        } => {
            let ox = center.0 - arc_center.0;
            let oy = center.1 - arc_center.1;
            let a = direction.0 * direction.0 + direction.1 * direction.1;
            let b = 2.0 * (ox * direction.0 + oy * direction.1);
            let c = ox * ox + oy * oy - radius * radius;
            let disc = b * b - 4.0 * a * c;
            if disc < -1e-12 * (b * b + a * c).abs() {
                return None;
            }
            let root = disc.max(0.0).sqrt();
            let mut best: Option<(f64, f64, P2)> = None;
            for t in [(-b - root) / (2.0 * a), (-b + root) / (2.0 * a)] {
                if t < -1e-9 {
                    continue;
                }
                let point = (center.0 + direction.0 * t, center.1 + direction.1 * t);
                let mut s = seg_param_of(seg, point);
                if (s - piece.s0).abs() > 1e-8 && (s - piece.s1).abs() > 1e-8 {
                    // A full circle reports its seam as either 0 or TAU.
                    if s < 1e-8 && piece.s1 >= TAU - 1e-8 {
                        s = TAU;
                    }
                }
                if s < piece.s0 - 1e-8 || s > piece.s1 + 1e-8 {
                    continue;
                }
                let s = s.clamp(piece.s0, piece.s1);
                let point = seg_point_at(seg, s);
                let candidate = (t, s, point);
                best = Some(match best {
                    None => candidate,
                    Some(old) => {
                        let dc = dist(candidate.2, pnew);
                        let do_ = dist(old.2, pnew);
                        if dc < do_ - 1e-12 || ((dc - do_).abs() <= 1e-12 && candidate.0 < old.0) {
                            candidate
                        } else {
                            old
                        }
                    }
                });
            }
            best
        }
    }
}

fn intersect_ray(
    target: usize,
    center: P2,
    pnew: P2,
    parsed: &ParsedLoft,
    wires: &mut [Wire2],
    universe: &mut Universe,
    map: &[Vec<usize>],
) -> Result<usize, ShapeError> {
    let count = wires[target].pieces.len();
    let mut best: Option<RayHit> = None;
    let pieces = wires[target].pieces.clone();
    for (idx, piece) in pieces.into_iter().enumerate().take(count) {
        let seg = parsed.seg(target, piece.seg);
        if let Some((t, s, point)) = ray_piece_hit(seg, piece, center, pnew) {
            let hit = RayHit {
                piece: idx,
                s,
                point,
                t,
            };
            best = Some(match best {
                None => hit,
                Some(old) => {
                    let dc = dist(hit.point, pnew);
                    let do_ = dist(old.point, pnew);
                    if dc < do_ - 1e-12 || ((dc - do_).abs() <= 1e-12 && hit.t < old.t) {
                        hit
                    } else {
                        old
                    }
                }
            });
        }
    }
    let Some(hit) = best else {
        return bad(format!(
            "loft section {} does not close around the correspondence ray; check that every \
             section is a simple closed outline and they are roughly aligned",
            target + 1
        ));
    };
    let n = wires[target].verts.len();
    let piece = wires[target].pieces[hit.piece];
    let seg = parsed.seg(target, piece.seg);
    let start_vid = wires[target].verts[hit.piece];
    let end_vid = wires[target].verts[(hit.piece + 1) % n];
    let tol = 1e-7_f64.max(0.1 * (piece.s1 - piece.s0).abs());
    let near_start = (hit.s - piece.s0).abs() < tol;
    let near_end = (piece.s1 - hit.s).abs() < tol;
    let candidate = if near_start {
        Some(start_vid)
    } else if near_end {
        Some(end_vid)
    } else {
        None
    };
    if let Some(vid) = candidate {
        if universe.search_root(vid, map).is_none() {
            return Ok(vid);
        }
        if (hit.s - piece.s0).abs() <= 1e-11 || (piece.s1 - hit.s).abs() <= 1e-11 {
            return Ok(vid);
        }
    }
    let s = hit.s.clamp(piece.s0, piece.s1);
    let point = seg_point_at(seg, s);
    let vid = universe.add(point, target);
    wires[target].pieces[hit.piece] = Piece {
        seg: piece.seg,
        s0: piece.s0,
        s1: s,
    };
    wires[target].pieces.insert(
        hit.piece + 1,
        Piece {
            seg: piece.seg,
            s0: s,
            s1: piece.s1,
        },
    );
    wires[target].verts.insert(hit.piece + 1, vid);
    Ok(vid)
}

fn seg_tangent(seg: &Seg, s: f64, forward: bool) -> P2 {
    match *seg {
        Seg::Line { a, b } => {
            let e = sub(b, a);
            let len = e.0.hypot(e.1);
            let sign = if forward { 1.0 } else { -1.0 };
            if len > 0.0 {
                (sign * e.0 / len, sign * e.1 / len)
            } else {
                (0.0, 0.0)
            }
        }
        Seg::Arc { start, sweep, .. } => {
            let dir = if sweep >= 0.0 { 1.0 } else { -1.0 };
            let angle = start + dir * s;
            let sign = if forward { dir } else { -dir };
            (-sign * angle.sin(), sign * angle.cos())
        }
    }
}

fn align_wire(wire: &mut Wire2, expected: &[usize], index: usize) -> Result<(), ShapeError> {
    if wire.verts.len() != expected.len() {
        return bad(format!(
            "loft sections could not be matched: section {} has {} stations after matching \
             but section 1 has {}",
            index + 1,
            wire.verts.len(),
            expected.len()
        ));
    }
    let Some(start) = wire.verts.iter().position(|v| *v == expected[0]) else {
        return bad(format!(
            "loft section {} has no matching start station for section 1",
            index + 1
        ));
    };
    let count = wire.verts.len();
    let verts: Vec<usize> = (0..count)
        .map(|k| wire.verts[(start + k) % count])
        .collect();
    let pieces: Vec<Piece> = (0..count)
        .map(|k| wire.pieces[(start + k) % count])
        .collect();
    if verts != expected {
        return bad(format!(
            "loft section {} lists its corners in a different order from section 1 after \
             matching; check that every section is wound the same way and lies in a parallel \
             plane",
            index + 1
        ));
    }
    wire.verts = verts;
    wire.pieces = pieces;
    Ok(())
}

fn polar_match(
    parsed: &ParsedLoft,
    wires: &mut [Wire2],
    universe: &mut Universe,
) -> Result<(), ShapeError> {
    let n = wires.len();
    let mut rmap: Vec<Vec<usize>> = vec![Vec::new(); universe.points.len()];
    for i in (1..n).rev() {
        let source_verts = wires[i].verts.clone();
        for vi in source_verts {
            if rmap.len() < universe.points.len() {
                rmap.resize(universe.points.len(), Vec::new());
            }
            rmap[vi].clear();
            let pi = universe.points[vi];
            let pnew = (
                pi.0 + wires[i - 1].center.0 - wires[i].center.0,
                pi.1 + wires[i - 1].center.1 - wires[i].center.1,
            );
            if dist(pnew, wires[i - 1].center) > 1e-7 {
                let center = wires[i - 1].center;
                let hit = intersect_ray(i - 1, center, pnew, parsed, wires, universe, &rmap)?;
                if rmap.len() < universe.points.len() {
                    rmap.resize(universe.points.len(), Vec::new());
                }
                rmap[vi].push(hit);
            }
        }
    }
    let root_order = wires[0].verts.clone();
    let mut mapvlv: Vec<Vec<usize>> = vec![Vec::new(); universe.points.len()];
    for root in &root_order {
        mapvlv[*root].push(*root);
        let mut current = *root;
        let mut count = 1;
        while let Some(key) = universe.search_root(current, &rmap) {
            if count >= n {
                break;
            }
            if !mapvlv[*root].contains(&key) {
                mapvlv[*root].push(key);
            }
            count += 1;
            if key == *root {
                break;
            }
            current = key;
        }
    }
    for i in 0..n - 1 {
        let source_verts = wires[i].verts.clone();
        for vi in source_verts {
            let Some(root) = universe.search_root(vi, &mapvlv) else {
                continue;
            };
            let already = wires[i + 1].verts.iter().any(|v| mapvlv[root].contains(v));
            if already {
                continue;
            }
            let pi = universe.points[vi];
            let pnew = (
                pi.0 + wires[i + 1].center.0 - wires[i].center.0,
                pi.1 + wires[i + 1].center.1 - wires[i].center.1,
            );
            if dist(pnew, wires[i + 1].center) > 1e-7 {
                let center = wires[i + 1].center;
                let hit = intersect_ray(i + 1, center, pnew, parsed, wires, universe, &mapvlv)?;
                mapvlv[root].push(hit);
            }
        }
    }
    for (i, wire) in wires.iter_mut().enumerate() {
        let mut expected = Vec::with_capacity(root_order.len());
        for (j, root) in root_order.iter().enumerate() {
            let mut matches = mapvlv[*root]
                .iter()
                .copied()
                .filter(|v| universe.wires_of[*v] == i);
            let Some(first) = matches.next() else {
                return bad(format!(
                    "loft section {} has no station corresponding to station {} of section 1; \
                     the sections have incompatible outlines",
                    i + 1,
                    j + 1
                ));
            };
            if matches.any(|v| v != first) {
                return bad(format!(
                    "loft section {} has more than one station corresponding to station {} \
                     of section 1; the sections have incompatible outlines",
                    i + 1,
                    j + 1
                ));
            }
            expected.push(first);
        }
        align_wire(wire, &expected, i)?;
    }
    Ok(())
}

/// Fit one wire piece with a clamped Bezier curve. Straight pieces stay
/// degree one; an arc gets the lowest degree whose Chebyshev-node
/// interpolation error on the arc stays below `5.5e-8` mm. OCCT's
/// `GeomConvert_ApproxCurve` stops at `Precision::Confusion` (1e-7 mm); its
/// error estimate is a little larger than Chebyshev interpolation, and this
/// threshold reproduces the OCCT degree choices seen in FreeCAD's
/// `Part.makeLoft` surfaces (for example degree 9 for a 112.62 degree arc of
/// radius 5 but degree 8 at radius 3, and degree 10 for a 149 degree arc of
/// radius 4).
fn fit_piece(
    parsed: &ParsedLoft,
    section: usize,
    piece: Piece,
) -> Result<(usize, Vec<Vec3>), ShapeError> {
    let seg = parsed.seg(section, piece.seg);
    let start = parsed.point3(section, seg_point_at(seg, piece.s0));
    let end = parsed.point3(section, seg_point_at(seg, piece.s1));
    if matches!(seg, Seg::Line { .. }) {
        return Ok((1, vec![start, end]));
    }
    let eval = |u: f64| -> Vec3 {
        let s = piece.s0 + (piece.s1 - piece.s0) * u;
        parsed.point3(section, seg_point_at(seg, s))
    };
    let max_degree = 16.min(MAX_DEGREE);
    for degree in 2..=max_degree {
        let nodes: Vec<f64> = (0..=degree)
            .map(|k| 0.5 - 0.5 * (std::f64::consts::PI * k as f64 / degree as f64).cos())
            .collect();
        let points: Vec<Vec3> = nodes.iter().map(|&u| eval(u)).collect();
        let poles = solve_bernstein(degree, &nodes, &points)?;
        let mut worst = 0.0_f64;
        let samples = 4 * degree + 8;
        for sample in 0..=samples {
            let u = sample as f64 / samples as f64;
            let mut value = Vec3::ZERO;
            for (k, pole) in poles.iter().enumerate() {
                let basis =
                    binomial(degree, k) * u.powi(k as i32) * (1.0 - u).powi((degree - k) as i32);
                value = value + *pole * basis;
            }
            worst = worst.max(value.distance(eval(u)));
        }
        if worst <= 5.5e-8 {
            return Ok((degree, poles));
        }
    }
    let degree = max_degree;
    let nodes: Vec<f64> = (0..=degree)
        .map(|k| 0.5 - 0.5 * (std::f64::consts::PI * k as f64 / degree as f64).cos())
        .collect();
    let points: Vec<Vec3> = nodes.iter().map(|&u| eval(u)).collect();
    let poles = solve_bernstein(degree, &nodes, &points)?;
    Ok((degree, poles))
}

fn elevated(poles: &[Vec3], target: usize) -> Vec<Vec3> {
    let mut current = poles.to_vec();
    let mut degree = poles.len().saturating_sub(1);
    while degree < target {
        let d = degree;
        let mut next = Vec::with_capacity(d + 2);
        next.push(current[0]);
        for k in 1..=d {
            let alpha = k as f64 / (d + 1) as f64;
            let pole = current[k - 1] * alpha + current[k] * (1.0 - alpha);
            next.push(pole);
        }
        next.push(current[d]);
        current = next;
        degree += 1;
    }
    current
}

/// The circle a section traces, if every segment is an arc on one circle.
fn section_circle(section: &Section, scale: f64) -> Option<(P2, f64)> {
    let mut center: Option<P2> = None;
    let mut radius = 0.0_f64;
    let mut total = 0.0_f64;
    for seg in &section.segs {
        let Seg::Arc {
            center: c,
            radius: r,
            sweep,
            ..
        } = *seg
        else {
            return None;
        };
        match center {
            None => {
                center = Some(c);
                radius = r;
            }
            Some(first) => {
                let tol = 1e-7 * (scale + radius + r);
                if dist(first, c) > tol || (radius - r).abs() > tol {
                    return None;
                }
            }
        }
        total += sweep;
    }
    let center = center?;
    if radius <= 0.0 || (total.abs() - TAU).abs() > 1e-6 {
        return None;
    }
    Some((center, radius))
}

fn oriented(
    builder: &ShapeBuilder,
    edge: EdgeId,
    from: VertexId,
    to: VertexId,
) -> Result<OrientedEdge, ShapeError> {
    let stored = builder.shape().edge(edge);
    if stored.start == from && stored.end == to {
        Ok(OrientedEdge {
            edge,
            forward: true,
        })
    } else if stored.end == from && stored.start == to {
        Ok(OrientedEdge {
            edge,
            forward: false,
        })
    } else {
        bad("an internal loft rim edge does not meet its stations".to_string())
    }
}

fn tangent3(parsed: &ParsedLoft, section: usize, piece: Piece) -> Vec3 {
    let seg = parsed.seg(section, piece.seg);
    let middle = 0.5 * (piece.s0 + piece.s1);
    let tangent = seg_tangent(seg, middle, true);
    parsed.x * tangent.0 + parsed.y * tangent.1
}

#[allow(clippy::too_many_arguments)]
fn circle_cap(
    builder: &mut ShapeBuilder,
    parsed: &ParsedLoft,
    section: usize,
    center: P2,
    radius: f64,
    ring: &[VertexId],
    rims: &[EdgeId],
    top: bool,
    normal: Vec3,
) -> Result<usize, ShapeError> {
    let center3 = parsed.point3(section, center);
    let axis = if top { normal } else { -normal };
    let frame = Frame::with_x(center3, axis, parsed.x)?;
    let count = ring.len();
    let mut wire = Vec::with_capacity(count);
    if top {
        for j in 0..count {
            let next = (j + 1) % count;
            wire.push(oriented(builder, rims[j], ring[j], ring[next])?);
        }
    } else {
        for j in (0..count).rev() {
            let next = (j + 1) % count;
            wire.push(oriented(builder, rims[j], ring[next], ring[j])?);
        }
    }
    Ok(builder.add_face(
        FaceSurface::Plane(Plane::new(frame)),
        FaceDomain::Disk { radius },
        true,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(wire),
        }],
    ))
}

fn polygon_cap(
    builder: &mut ShapeBuilder,
    parsed: &ParsedLoft,
    section: usize,
    ring: &[VertexId],
    rims: &[EdgeId],
    top: bool,
    normal: Vec3,
) -> Result<usize, ShapeError> {
    let outward = if top { normal } else { -normal };
    let corners2: Vec<P2> = parsed.sections[section]
        .segs
        .iter()
        .map(seg_start)
        .collect();
    if corners2.len() < 3 {
        return bad(format!(
            "loft section {} has {} corners; a polygon cap needs at least three",
            section + 1,
            corners2.len()
        ));
    }
    let corners3: Vec<Vec3> = corners2
        .iter()
        .map(|point| parsed.point3(section, *point))
        .collect();
    let frame = Frame::with_x(corners3[0], outward, corners3[1] - corners3[0])?;
    let mut points: Vec<P2> = corners3
        .iter()
        .map(|point| {
            let offset = *point - corners3[0];
            (offset.dot(frame.x()), offset.dot(frame.y()))
        })
        .collect();
    if !top {
        points.reverse();
    }
    let count = ring.len();
    let mut wire = Vec::with_capacity(count);
    if top {
        for j in 0..count {
            let next = (j + 1) % count;
            wire.push(oriented(builder, rims[j], ring[j], ring[next])?);
        }
    } else {
        for j in (0..count).rev() {
            let next = (j + 1) % count;
            wire.push(oriented(builder, rims[j], ring[next], ring[j])?);
        }
    }
    Ok(builder.add_face(
        FaceSurface::Plane(Plane::new(frame)),
        FaceDomain::Polygon { points },
        true,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(wire),
        }],
    ))
}

/// Loft through planar sections that include at least one full circle.
pub(crate) fn curved_loft(
    sections: &[(Vec<Vec3>, Vec<Option<Vec3>>)],
    ruled: bool,
) -> Result<Shape, ShapeError> {
    // Exact coaxial circle lofts keep their cylinders/cones and disks. For
    // three or more smooth coaxial circles OCCT builds a free-form surface,
    // so only the ruled and two-section cases delegate.
    if ruled || sections.len() == 2 {
        if let Ok(shape) = make_circle_loft(sections) {
            return Ok(shape);
        }
    }
    let parsed = parse_sections(sections)?;
    let section_count = parsed.sections.len();
    let normal = parsed.normal;
    let scale = parsed.scale;
    let mut universe = Universe::new();
    let mut wires = initial_wires(&parsed, &mut universe);
    polar_match(&parsed, &mut wires, &mut universe)?;
    let station_count = wires[0].verts.len();
    if station_count == 0 {
        return bad("the loft's first section has no stations to loft from".to_string());
    }
    for (index, wire) in wires.iter().enumerate() {
        if wire.verts.len() != station_count || wire.pieces.len() != station_count {
            return bad(format!(
                "loft section {} has {} stations but section 1 has {}; the sections could \
                 not be matched station for station",
                index + 1,
                wire.verts.len(),
                station_count
            ));
        }
    }
    let mut fits: Vec<Vec<(usize, Vec<Vec3>)>> = Vec::with_capacity(section_count);
    for (index, wire) in wires.iter().enumerate() {
        let mut row = Vec::with_capacity(station_count);
        for piece in &wire.pieces {
            row.push(fit_piece(&parsed, index, *piece)?);
        }
        fits.push(row);
    }
    let ruled_mode = ruled || section_count == 2;
    let degree_v = section_count - 1;
    if !ruled_mode && degree_v > MAX_DEGREE {
        return unsupported(format!(
            "a smooth loft through {} sections would need degree {} in v, above the \
             kernel's degree limit of {MAX_DEGREE}; use a ruled loft or fewer sections",
            section_count, degree_v
        ));
    }
    let smooth_degree = if ruled_mode {
        0
    } else {
        fits.iter()
            .flatten()
            .map(|(degree, _)| *degree)
            .max()
            .unwrap_or(1)
            .min(MAX_DEGREE)
    };
    let mut curve_params = vec![0.0_f64; section_count];
    if !ruled_mode {
        let mut profiles: Vec<Vec<Vec3>> = Vec::with_capacity(section_count);
        for section_fits in &fits {
            let mut profile: Vec<Vec3> = Vec::new();
            for (k, (_, poles)) in section_fits.iter().enumerate() {
                let raised = elevated(poles, smooth_degree);
                if k == 0 {
                    profile.extend(raised);
                } else {
                    profile.extend(raised.into_iter().skip(1));
                }
            }
            profiles.push(profile);
        }
        let mut distances = Vec::with_capacity(section_count - 1);
        for i in 0..section_count - 1 {
            let mut sum = 0.0_f64;
            for (a, b) in profiles[i].iter().zip(profiles[i + 1].iter()) {
                sum += a.distance(*b).powi(2);
            }
            let distance = sum.sqrt();
            if !distance.is_finite() || distance <= 0.0 {
                return bad(
                    "consecutive sections of the smooth loft coincide; the smooth loft needs \
                     distinct section positions"
                        .to_string(),
                );
            }
            distances.push(distance);
        }
        let total: f64 = distances.iter().sum();
        let mut running = 0.0_f64;
        for i in 0..distances.len() {
            running += distances[i];
            curve_params[i + 1] = running / total;
        }
    }
    let mut builder = ShapeBuilder::new();
    let mut verts: Vec<Vec<VertexId>> = Vec::with_capacity(section_count);
    for (section_index, wire) in wires.iter().enumerate() {
        let mut row = Vec::with_capacity(station_count);
        for vid in &wire.verts {
            let point2 = universe.points[*vid];
            row.push(builder.vertex_at(parsed.point3(section_index, point2)));
        }
        verts.push(row);
    }
    let link_tol = 1e-9 * scale;
    for band in 0..section_count - 1 {
        for j in 0..station_count {
            let low = builder.point_of(verts[band][j]);
            let high = builder.point_of(verts[band + 1][j]);
            if low.distance(high) <= link_tol {
                return bad(format!(
                    "section {} station {} coincides with section {} station {}; \
                     corresponding stations must stay apart",
                    band + 2,
                    j + 1,
                    band + 1,
                    j + 1
                ));
            }
        }
    }
    let mut rims: Vec<Vec<EdgeId>> = Vec::with_capacity(section_count);
    for section_index in 0..section_count {
        let mut row = Vec::with_capacity(station_count);
        for k in 0..station_count {
            let next = (k + 1) % station_count;
            let piece = wires[section_index].pieces[k];
            let seg = parsed.seg(section_index, piece.seg);
            let edge = match *seg {
                Seg::Line { .. } => {
                    builder.line_between(verts[section_index][k], verts[section_index][next])?
                }
                Seg::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                    ..
                } => {
                    let dir = if sweep >= 0.0 { 1.0 } else { -1.0 };
                    let t0 = start + dir * piece.s0;
                    let t1 = start + dir * piece.s1;
                    let center3 = parsed.point3(section_index, center);
                    let frame = Frame::with_x(center3, normal, parsed.x)?;
                    let curve = Circle::new(frame, radius)?;
                    if t1 >= t0 {
                        builder.add_edge(
                            EdgeCurve::Circle(curve),
                            t0,
                            t1,
                            verts[section_index][k],
                            verts[section_index][next],
                        )
                    } else {
                        builder.add_edge(
                            EdgeCurve::Circle(curve),
                            t1,
                            t0,
                            verts[section_index][next],
                            verts[section_index][k],
                        )
                    }
                }
            };
            row.push(edge);
        }
        rims.push(row);
    }
    let links: Vec<Vec<EdgeId>> = if ruled_mode {
        let mut all = Vec::with_capacity(section_count - 1);
        for band in 0..section_count - 1 {
            let mut row = Vec::with_capacity(station_count);
            for j in 0..station_count {
                row.push(builder.line_between(verts[band][j], verts[band + 1][j])?);
            }
            all.push(row);
        }
        all
    } else {
        let knots_v = KnotData::new(vec![0.0, 1.0], vec![section_count, section_count]);
        let mut row = Vec::with_capacity(station_count);
        for j in 0..station_count {
            let points: Vec<Vec3> = (0..section_count)
                .map(|i| builder.point_of(verts[i][j]))
                .collect();
            let poles = solve_bernstein(degree_v, &curve_params, &points)?;
            let curve = BSplineCurve::new(degree_v, poles, None, &knots_v)?;
            let edge = builder.add_edge(
                EdgeCurve::BSpline(curve),
                0.0,
                1.0,
                verts[0][j],
                verts[section_count - 1][j],
            );
            row.push(edge);
        }
        vec![row]
    };
    let circles: Vec<Option<(P2, f64)>> = (0..section_count)
        .map(|i| section_circle(&parsed.sections[i], scale))
        .collect();
    let mut faces: Vec<usize> = Vec::new();
    let bottom = match circles[0] {
        Some((center, radius)) => circle_cap(
            &mut builder,
            &parsed,
            0,
            center,
            radius,
            &verts[0],
            &rims[0],
            false,
            normal,
        )?,
        None => polygon_cap(&mut builder, &parsed, 0, &verts[0], &rims[0], false, normal)?,
    };
    faces.push(bottom);
    let last = section_count - 1;
    let top = match circles[last] {
        Some((center, radius)) => circle_cap(
            &mut builder,
            &parsed,
            last,
            center,
            radius,
            &verts[last],
            &rims[last],
            true,
            normal,
        )?,
        None => polygon_cap(
            &mut builder,
            &parsed,
            last,
            &verts[last],
            &rims[last],
            true,
            normal,
        )?,
    };
    faces.push(top);
    let mut first_sense: Option<bool> = None;
    if ruled_mode {
        let knots_v = KnotData::new(vec![0.0, 1.0], vec![2, 2]);
        for band in 0..section_count - 1 {
            for k in 0..station_count {
                let next = (k + 1) % station_count;
                let low_degree = fits[band][k].0;
                let high_degree = fits[band + 1][k].0;
                let degree = low_degree.max(high_degree).min(MAX_DEGREE);
                let low = elevated(&fits[band][k].1, degree);
                let high = elevated(&fits[band + 1][k].1, degree);
                let poles: Vec<Vec<Vec3>> = (0..=degree).map(|m| vec![low[m], high[m]]).collect();
                let knots_u = KnotData::new(vec![0.0, 1.0], vec![degree + 1, degree + 1]);
                let surface = BSplineSurface::new(degree, 1, poles, None, &knots_u, &knots_v)?;
                let derivatives = surface.derivatives(0.5, 0.5)?;
                let face_normal = derivatives.du.cross(derivatives.dv);
                let t_low = tangent3(&parsed, band, wires[band].pieces[k]);
                let t_high = tangent3(&parsed, band + 1, wires[band + 1].pieces[k]);
                let want = t_low.cross(normal) + t_high.cross(normal);
                let dot_out = face_normal.dot(want);
                if dot_out.abs() <= 1e-12 * face_normal.norm() * want.norm().max(1e-300) {
                    return bad(format!(
                        "the ruled loft face between section {} span {}-{} and section {} \
                         span {}-{} has zero area or folds over itself; check that the \
                         sections stay in matching order",
                        band + 1,
                        k + 1,
                        next + 1,
                        band + 2,
                        k + 1,
                        next + 1
                    ));
                }
                let same_sense = dot_out > 0.0;
                match first_sense {
                    None => first_sense = Some(same_sense),
                    Some(expected) if expected != same_sense => {
                        return bad(format!(
                            "the ruled loft face between section {} span {}-{} faces the \
                             opposite way from the other faces; the sections twist too far \
                             and the loft would fold through itself",
                            band + 1,
                            k + 1,
                            next + 1
                        ));
                    }
                    _ => {}
                }
                for iu in 1..3 {
                    for iv in 1..3 {
                        let u = iu as f64 / 3.0;
                        let v = iv as f64 / 3.0;
                        let local = surface.derivatives(u, v)?;
                        let local_normal = local.du.cross(local.dv);
                        if local_normal.norm() <= 1e-12 * scale * scale
                            || local_normal.dot(face_normal) <= 0.0
                        {
                            return bad(format!(
                                "the ruled loft face between section {} span {}-{} folds \
                                 over itself between the sections; check the section order \
                                 and twisting",
                                band + 1,
                                k + 1,
                                next + 1
                            ));
                        }
                    }
                }
                let wire = vec![
                    oriented(&builder, rims[band][k], verts[band][k], verts[band][next])?,
                    oriented(
                        &builder,
                        links[band][next],
                        verts[band][next],
                        verts[band + 1][next],
                    )?,
                    oriented(
                        &builder,
                        rims[band + 1][k],
                        verts[band + 1][next],
                        verts[band + 1][k],
                    )?,
                    oriented(&builder, links[band][k], verts[band + 1][k], verts[band][k])?,
                ];
                faces.push(builder.add_face(
                    FaceSurface::BSpline(surface),
                    FaceDomain::Rectangle {
                        u0: 0.0,
                        u1: 1.0,
                        v0: 0.0,
                        v1: 1.0,
                    },
                    same_sense,
                    vec![Wire {
                        outer: true,
                        kind: WireKind::Edges(wire),
                    }],
                ));
            }
        }
    } else {
        let knots_u = KnotData::new(vec![0.0, 1.0], vec![smooth_degree + 1, smooth_degree + 1]);
        let knots_v = KnotData::new(vec![0.0, 1.0], vec![section_count, section_count]);
        for k in 0..station_count {
            let next = (k + 1) % station_count;
            let raised: Vec<Vec<Vec3>> = (0..section_count)
                .map(|i| elevated(&fits[i][k].1, smooth_degree))
                .collect();
            let mut poles: Vec<Vec<Vec3>> = Vec::with_capacity(smooth_degree + 1);
            for m in 0..=smooth_degree {
                let points: Vec<Vec3> = raised.iter().map(|poles| poles[m]).collect();
                poles.push(solve_bernstein(degree_v, &curve_params, &points)?);
            }
            let surface =
                BSplineSurface::new(smooth_degree, degree_v, poles, None, &knots_u, &knots_v)?;
            let derivatives = surface.derivatives(0.5, 0.5)?;
            let face_normal = derivatives.du.cross(derivatives.dv);
            let t_low = tangent3(&parsed, 0, wires[0].pieces[k]);
            let t_high = tangent3(&parsed, last, wires[last].pieces[k]);
            let want = t_low.cross(normal) + t_high.cross(normal);
            let dot_out = face_normal.dot(want);
            if dot_out.abs() <= 1e-12 * face_normal.norm() * want.norm().max(1e-300) {
                return bad(format!(
                    "the smooth loft face on span {}-{} has zero area or folds over itself \
                     at mid-height; check that the sections stay in matching order",
                    k + 1,
                    next + 1
                ));
            }
            let same_sense = dot_out > 0.0;
            match first_sense {
                None => first_sense = Some(same_sense),
                Some(expected) if expected != same_sense => {
                    return bad(format!(
                        "the smooth loft face on span {}-{} faces the opposite way from \
                         the other faces; the sections twist too far and the loft would \
                         fold through itself",
                        k + 1,
                        next + 1
                    ));
                }
                _ => {}
            }
            let su = 4usize;
            let sv = 4 * degree_v;
            for iu in 1..su {
                for iv in 1..sv {
                    let u = iu as f64 / su as f64;
                    let v = iv as f64 / sv as f64;
                    let local = surface.derivatives(u, v)?;
                    let local_normal = local.du.cross(local.dv);
                    if local_normal.norm() <= 1e-12 * scale * scale
                        || local_normal.dot(face_normal) <= 0.0
                    {
                        return bad(format!(
                            "the smooth loft face on span {}-{} folds over itself between \
                             the sections; check the section order and twisting",
                            k + 1,
                            next + 1
                        ));
                    }
                }
            }
            let wire = vec![
                oriented(&builder, rims[0][k], verts[0][k], verts[0][next])?,
                oriented(&builder, links[0][next], verts[0][next], verts[last][next])?,
                oriented(&builder, rims[last][k], verts[last][next], verts[last][k])?,
                oriented(&builder, links[0][k], verts[last][k], verts[0][k])?,
            ];
            faces.push(builder.add_face(
                FaceSurface::BSpline(surface),
                FaceDomain::Rectangle {
                    u0: 0.0,
                    u1: 1.0,
                    v0: 0.0,
                    v1: 1.0,
                },
                same_sense,
                vec![Wire {
                    outer: true,
                    kind: WireKind::Edges(wire),
                }],
            ));
        }
    }
    let mut shape = builder.finish();
    shape.add_solid(Shell { faces }, SolidClass::General);
    crate::validate::validate_topology(&shape)?;
    Ok(shape)
}
