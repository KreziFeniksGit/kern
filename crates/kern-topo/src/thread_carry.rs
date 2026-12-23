//! Booleans on threaded solids, by carrying the thread past the operation.
//!
//! The general boolean cannot trim a helical B-spline wall. It does not have
//! to when the other bodies stay clear of the thread: a threaded solid is its
//! plain blank `C` minus a groove `G`, so where nothing else touches `G`,
//! `op(C - G, X)` is `op(C, X) - G`. The thread operation therefore leaves a
//! note on its result (the plain blank and the groove), and a boolean the
//! general builder refuses is done on the blank, after which the same groove
//! is cut again into the cylinder wall that is left.
//!
//! Every condition is proved with a boolean, not guessed. The groove lives in a
//! ring between the thread's root and its crest cylinder. The ring must lie
//! wholly inside the plain result, no fused body may reach into it, and where
//! an end of the thread has disappeared (a bolt head drawn over the first
//! turn) the ring there must be completely filled by one fused body or
//! completely removed. Anything else keeps the original named refusal.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::collections::BTreeSet;
use std::f64::consts::TAU;
use std::sync::Arc;

use kern_math::{Frame, Transform};

use crate::boolean::{BooleanOp, boolean};
use crate::error::ShapeError;
use crate::primitives::make_cylinder;
use crate::region::{signed_area, wire_loop, without_seam_pairs};
use crate::shape::{
    Edge, EdgeCurve, EdgeId, Face, FaceDomain, FaceId, FaceSurface, OrientedEdge, Shape, Solid,
    SolidClass, Vertex, Wire, WireKind,
};
use crate::threads::{Groove, build_groove};
use crate::validate::measure;

/// What a threaded solid was made from. It is only believed while the solid it
/// hangs on still has exactly the boundary it was written for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ThreadNote {
    plain: Shape,
    grooves: Vec<Groove>,
    vertices: Vec<Vertex>,
    edges: Vec<Edge>,
    faces: Vec<Face>,
    solids: Vec<Solid>,
}

impl ThreadNote {
    /// Hang the note for `plain` and `grooves` on the threaded shape.
    pub(crate) fn attach(shape: &mut Shape, plain: &Shape, grooves: Vec<Groove>) {
        let mut plain = plain.clone();
        plain.thread_note = None;
        shape.thread_note = Some(Arc::new(Self {
            plain,
            grooves,
            vertices: shape.vertices.clone(),
            edges: shape.edges.clone(),
            faces: shape.faces.clone(),
            solids: shape.solids.clone(),
        }));
    }

    /// The note of a shape whose boundary is still the one it describes.
    fn of(shape: &Shape) -> Option<&Self> {
        shape.thread_note.as_deref().filter(|note| {
            note.vertices == shape.vertices
                && note.edges == shape.edges
                && note.faces == shape.faces
                && note.solids == shape.solids
        })
    }

    /// Carry the note through a rigid motion; any other placement drops it.
    pub(crate) fn moved(source: &Shape, out: &mut Shape, placement: &Transform) {
        out.thread_note = None;
        if placement.reverses_orientation() || placement.scale() != 1.0 {
            return;
        }
        let Some(note) = Self::of(source) else {
            return;
        };
        let Ok(plain) = crate::transform::transform_shape(&note.plain, placement) else {
            return;
        };
        let mut grooves = note.grooves.clone();
        for groove in &mut grooves {
            let Ok(frame) = Frame::with_x(
                placement.apply_point(groove.frame.origin()),
                placement.apply_vector(groove.frame.z()),
                placement.apply_vector(groove.frame.x()),
            ) else {
                return;
            };
            groove.frame = frame;
        }
        Self::attach(out, &plain, grooves);
    }
}

fn refuse(detail: &str) -> ShapeError {
    ShapeError::UnsupportedFeature {
        detail: detail.to_string(),
    }
}

/// `op(base, tools)` with every carried thread set aside and cut again.
/// `None` when no operand carries a thread.
pub(crate) fn threaded_boolean(
    op: BooleanOp,
    base: &Shape,
    tools: &[Shape],
) -> Option<Result<Shape, ShapeError>> {
    let base_note = ThreadNote::of(base);
    let tool_notes: Vec<Option<&ThreadNote>> = tools.iter().map(ThreadNote::of).collect();
    if base_note.is_none() && tool_notes.iter().all(Option::is_none) {
        return None;
    }
    // Subtracting a threaded body leaves ridges, not a groove, and the shared
    // part of two bodies may end the groove anywhere.
    let allowed = match op {
        BooleanOp::Fuse => true,
        BooleanOp::Cut => tool_notes.iter().all(Option::is_none),
        BooleanOp::Common => false,
    };
    if !allowed {
        return Some(Err(refuse(
            "the thread cannot be carried past this boolean",
        )));
    }
    let plain_of = |shape: &Shape, note: Option<&ThreadNote>| {
        note.map_or_else(|| shape.clone(), |note| note.plain.clone())
    };
    let mut plains = vec![plain_of(base, base_note)];
    plains.extend(tools.iter().zip(&tool_notes).map(|(s, n)| plain_of(s, *n)));
    let mut owners = Vec::new();
    for (index, note) in std::iter::once(&base_note).chain(&tool_notes).enumerate() {
        for groove in note.iter().flat_map(|note| &note.grooves) {
            owners.push((index, groove.clone()));
        }
    }
    Some(carry(op, &plains, owners))
}

fn carry(
    op: BooleanOp,
    plains: &[Shape],
    owners: Vec<(usize, Groove)>,
) -> Result<Shape, ShapeError> {
    let plain = boolean(op, &plains[0], &plains[1..])?;
    let mut out = plain.clone();
    let mut grooves = Vec::with_capacity(owners.len());
    for (owner, groove) in owners {
        let band = find_band(&plain, &groove)?;
        let low = band.low.max(0.0);
        let high = band.high.min(groove.length);
        let scale = 1.0 + groove.radius + groove.length;
        if band.low < -1e-9 * scale || high - low <= 1e-6 * scale {
            return Err(refuse("the threaded wall does not keep its low end"));
        }
        let fused: Vec<&Shape> = if op == BooleanOp::Fuse {
            let others = plains.iter().enumerate();
            others
                .filter(|(i, _)| *i != owner)
                .map(|(_, s)| s)
                .collect()
        } else {
            Vec::new()
        };
        let kept = ring(&groove, low, high)?;
        if !contains(&plain, &kept)? {
            return Err(refuse("the boolean reaches into the thread groove"));
        }
        for body in &fused {
            if !apart(body, &kept)? {
                return Err(refuse("a fused body reaches into the thread groove"));
            }
        }
        for (from, to) in [(0.0, low), (high, groove.length)] {
            if to - from <= 1e-9 * scale {
                continue;
            }
            let lost = ring(&groove, from, to)?;
            let mut settled = op == BooleanOp::Cut && apart(&plain, &lost)?;
            for body in &fused {
                settled = settled || contains(body, &lost)?;
            }
            if !settled {
                return Err(refuse("an end of the thread is only partly covered"));
            }
        }
        let cut = groove.trimmed(low, high)?;
        let (thread, used) = build_groove(&cut, band.high - low)?;
        transplant(&mut out, &groove, &thread, band.high - low)?;
        grooves.push(used);
    }
    let keep: Vec<FaceId> = out
        .solids
        .iter()
        .flat_map(|solid| std::iter::once(&solid.outer).chain(&solid.voids))
        .flat_map(|shell| shell.faces.iter().copied())
        .collect();
    out.retain_faces(&keep);
    out.prune_unused();
    crate::validate::validate(&out)?;
    ThreadNote::attach(&mut out, &plain, grooves);
    Ok(out)
}

/// The tube the groove lives in, with a little clearance beyond its root.
fn ring(groove: &Groove, from: f64, to: f64) -> Result<Shape, ShapeError> {
    let clearance = 1e-3 * groove.radius;
    let (inner, outer) = if groove.internal {
        (groove.radius, groove.radius + groove.depth + clearance)
    } else {
        (groove.radius - groove.depth - clearance, groove.radius)
    };
    let axis = groove.frame.z();
    let start = groove.frame.origin() + axis * from;
    let solid = make_cylinder(outer, to - from, start, axis)?;
    if inner <= 1e-9 * outer {
        return Ok(solid);
    }
    let core = make_cylinder(inner, to - from, start, axis)?;
    boolean(BooleanOp::Cut, &solid, &[core])
}

/// Whether `body` holds the whole of `part`.
fn contains(body: &Shape, part: &Shape) -> Result<bool, ShapeError> {
    match boolean(BooleanOp::Common, body, std::slice::from_ref(part)) {
        Ok(shared) => {
            let whole = measure(part)?.volume;
            Ok((measure(&shared)?.volume - whole).abs() <= 1e-9 * whole)
        }
        Err(ShapeError::EmptyResult) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Whether the two bodies share no volume.
fn apart(body: &Shape, part: &Shape) -> Result<bool, ShapeError> {
    match boolean(BooleanOp::Common, body, std::slice::from_ref(part)) {
        Ok(_) => Ok(false),
        Err(ShapeError::EmptyResult) => Ok(true),
        Err(error) => Err(error),
    }
}

/// The whole cylinder wall the groove is cut into, by its two rim heights.
struct Band {
    face: FaceId,
    low: f64,
    high: f64,
    rims: [BTreeSet<EdgeId>; 2],
}

/// Whether an edge is an arc of the groove's crest circle, and at what height.
fn rim_height(edge: &Edge, groove: &Groove) -> Option<f64> {
    let EdgeCurve::Circle(circle) = &edge.curve else {
        return None;
    };
    let tolerance = 1e-8 * (1.0 + groove.radius + groove.length);
    let axis = groove.frame.z();
    let offset = circle.frame().origin() - groove.frame.origin();
    let height = offset.dot(axis);
    (circle.frame().z().cross(axis).norm() <= 1e-8
        && (offset - axis * height).norm() <= tolerance
        && (circle.radius() - groove.radius).abs() <= tolerance)
        .then_some(height)
}

fn find_band(shape: &Shape, groove: &Groove) -> Result<Band, ShapeError> {
    let tolerance = 1e-8 * (1.0 + groove.radius + groove.length);
    let axis = groove.frame.z();
    let mut found: Option<Band> = None;
    for solid in &shape.solids {
        for &face_id in &solid.outer.faces {
            let face = shape.face(face_id);
            let FaceSurface::Cylinder(wall) = &face.surface else {
                continue;
            };
            let offset = wall.frame().origin() - groove.frame.origin();
            if wall.frame().z().cross(axis).norm() > 1e-8
                || (offset - axis * offset.dot(axis)).norm() > tolerance
                || (wall.radius() - groove.radius).abs() > tolerance
                || face.same_sense == groove.internal
            {
                continue;
            }
            let mut rims: Vec<(f64, f64, BTreeSet<EdgeId>)> = Vec::new();
            let mut whole = true;
            for wire in &face.wires {
                let WireKind::Edges(steps) = &wire.kind else {
                    whole = false;
                    continue;
                };
                for step in without_seam_pairs(steps) {
                    let edge = shape.edge(step.edge);
                    let Some(height) = rim_height(edge, groove) else {
                        whole = false;
                        continue;
                    };
                    let turn = (edge.last - edge.first).abs();
                    match rims.iter_mut().find(|r| (r.0 - height).abs() <= tolerance) {
                        Some(rim) => {
                            rim.1 += turn;
                            rim.2.insert(step.edge);
                        }
                        None => rims.push((height, turn, BTreeSet::from([step.edge]))),
                    }
                }
            }
            rims.sort_by(|a, b| a.0.total_cmp(&b.0));
            // A stretch of the same cylinder beyond the thread is no concern.
            if let (Some(first), Some(last)) = (rims.first(), rims.last()) {
                if last.0 <= tolerance || first.0 >= groove.length - tolerance {
                    continue;
                }
            }
            if !whole
                || rims.len() != 2
                || rims.iter().any(|rim| (rim.1 - TAU).abs() > 1e-7)
                || found.is_some()
            {
                return Err(refuse("the threaded wall is no longer one whole cylinder"));
            }
            let (top, bottom) = (rims.pop(), rims.pop());
            if let (Some(bottom), Some(top)) = (bottom, top) {
                found = Some(Band {
                    face: face_id,
                    low: if bottom.0.abs() <= tolerance {
                        0.0
                    } else {
                        bottom.0
                    },
                    high: top.0,
                    rims: [bottom.2, top.2],
                });
            }
        }
    }
    found.ok_or_else(|| refuse("the threaded wall is gone"))
}

/// Replace the plain wall by the threaded one, and the rim circles in the flat
/// faces at its ends by the thread's own end curves.
fn transplant(
    out: &mut Shape,
    groove: &Groove,
    thread: &Shape,
    height: f64,
) -> Result<(), ShapeError> {
    let band = find_band(out, groove)?;
    let (vertex_base, edge_base) = (out.vertices.len(), out.edges.len());
    for vertex in &thread.vertices {
        out.add_vertex(vertex.point);
    }
    for edge in &thread.edges {
        out.add_edge(
            edge.curve.clone(),
            edge.first,
            edge.last,
            edge.start + vertex_base,
            edge.end + vertex_base,
        );
    }
    let moved = |steps: &[OrientedEdge]| -> Vec<OrientedEdge> {
        let lift = |step: &OrientedEdge| OrientedEdge {
            edge: step.edge + edge_base,
            forward: step.forward,
        };
        steps.iter().map(lift).collect()
    };
    let axis = groove.frame.z();
    let start = groove.frame.origin() + axis * band.low;
    let tolerance = 1e-8 * (1.0 + groove.radius + groove.length);
    let mut wall = Vec::new();
    let mut ends: [Option<Vec<OrientedEdge>>; 2] = [None, None];
    for &face_id in &thread.solid(0).outer.faces {
        let face = thread.face(face_id);
        if let FaceSurface::Plane(plane) = &face.surface {
            let at = (plane.frame().origin() - start).dot(axis);
            let end = [0.0, height]
                .iter()
                .position(|h| (at - h).abs() <= tolerance);
            if let Some(end) = end {
                let rim = face.wires.iter().find(|wire| wire.outer != groove.internal);
                let Some(WireKind::Edges(steps)) = rim.map(|wire| &wire.kind) else {
                    return Err(refuse("a thread end has no rim"));
                };
                if ends[end].replace(moved(steps)).is_some() {
                    return Err(refuse("a thread end has two rims"));
                }
                continue;
            }
        }
        if let FaceSurface::Cylinder(outside) = &face.surface {
            // The throw-away outside of the tube the groove was built in.
            if groove.internal && outside.radius() > groove.radius + groove.depth + tolerance {
                continue;
            }
        }
        let mut wires = Vec::with_capacity(face.wires.len());
        for wire in &face.wires {
            let WireKind::Edges(steps) = &wire.kind else {
                return Err(refuse("a thread face has a point for a boundary"));
            };
            wires.push(Wire {
                outer: wire.outer,
                kind: WireKind::Edges(moved(steps)),
            });
        }
        wall.push(out.add_face(
            face.surface.clone(),
            face.domain.clone(),
            face.same_sense,
            wires,
        ));
    }
    for (rim, steps) in band.rims.iter().zip(ends) {
        let steps = steps.ok_or_else(|| refuse("a thread end is missing"))?;
        replace_rim(out, band.face, rim, steps)?;
    }
    for solid in &mut out.solids {
        if let Some(slot) = solid.outer.faces.iter().position(|&f| f == band.face) {
            solid.outer.faces.splice(slot..=slot, wall.iter().copied());
            solid.class = SolidClass::General;
        }
    }
    Ok(())
}

/// In the one flat face that shares `rim` with the wall, put `steps` in place
/// of the wire that is exactly that rim.
fn replace_rim(
    out: &mut Shape,
    wall: FaceId,
    rim: &BTreeSet<EdgeId>,
    mut steps: Vec<OrientedEdge>,
) -> Result<(), ShapeError> {
    let mut target = None;
    for (face_id, face) in out.faces.iter().enumerate() {
        for (index, wire) in face.wires.iter().enumerate() {
            let WireKind::Edges(old) = &wire.kind else {
                continue;
            };
            let used: BTreeSet<EdgeId> = old.iter().map(|step| step.edge).collect();
            if face_id == wall || used.is_disjoint(rim) {
                continue;
            }
            let flat = matches!(face.surface, FaceSurface::Plane(_));
            if !flat || used != *rim || old.len() != rim.len() || target.is_some() {
                return Err(refuse(
                    "the end of the thread does not sit on one flat face",
                ));
            }
            target = Some((face_id, index, old.clone()));
        }
    }
    let (face_id, index, old) = target.ok_or_else(|| refuse("a thread end has no flat face"))?;
    let surface = out.faces[face_id].surface.clone();
    let turns = |shape: &Shape, wire: &[OrientedEdge]| -> Result<bool, ShapeError> {
        Ok(signed_area(&wire_loop(shape, &surface, wire, RIM_CHORDS)?) > 0.0)
    };
    if turns(out, &old)? != turns(out, &steps)? {
        steps.reverse();
        for step in &mut steps {
            step.forward = !step.forward;
        }
    }
    let mut wires = out.faces[face_id].wires.clone();
    wires[index].kind = WireKind::Edges(steps);
    wires.sort_by_key(|wire| !wire.outer);
    let mut loops = Vec::with_capacity(wires.len());
    for wire in &wires {
        let WireKind::Edges(edges) = &wire.kind else {
            return Err(refuse("a flat face has a point for a boundary"));
        };
        let mut points = wire_loop(out, &surface, edges, RIM_CHORDS)?;
        if (signed_area(&points) > 0.0) != wire.outer {
            points.reverse();
        }
        loops.push(points);
    }
    out.faces[face_id].wires = wires;
    out.set_face_domain(face_id, FaceDomain::Trimmed { loops });
    Ok(())
}

/// Chords per turn in the chart of a flat face that ends a thread.
const RIM_CHORDS: f64 = 192.0;
