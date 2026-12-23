//! Fold the writer's split strips of a ruled degree-(1,1) polyline face back
//! into the one face it came from, and the pieces of the polyline edges they
//! share with their neighbours back into one edge per original curve.
//!
//! OCCT's default mass integration uses one fixed-order Gauss rule per
//! B-spline face, so the writer has to write a long polyline face as short
//! strips for FreeCAD to measure it accurately. A kernel read-back should
//! still see the single face the user modelled.

use std::collections::{HashMap, HashSet};

use kern_math::Vec3;

use super::{Entity, Value, as_bool, as_list, as_real, as_ref, as_usize};

/// One strip face the writer cut from a ruled polyline face.
struct Chunk {
    face: usize,
    loop_id: usize,
    same_sense: bool,
    /// Pole point records, two per row.
    poles: Vec<[usize; 2]>,
    v_mults: Vec<usize>,
    v_knots: Vec<f64>,
    /// The four loop uses: edge record id and oriented-edge direction.
    items: Vec<(usize, bool)>,
    /// The side edge at the first and last row of this strip.
    row0_edge: usize,
    rowlast_edge: usize,
}

/// One `EDGE_CURVE` record and the point records its two vertices resolve to.
struct EdgeInfo {
    id: usize,
    start_vertex: usize,
    end_vertex: usize,
    curve: usize,
    same_sense: bool,
    start_point: usize,
    end_point: usize,
}

/// A full degree-1 polyline curve that the writer cut into edge pieces.
struct PolylineChain {
    merged_id: usize,
    pieces: Vec<usize>,
}

#[derive(Default)]
struct MergePlan {
    entities: Vec<(usize, Entity)>,
    loop_updates: Vec<(usize, Vec<usize>)>,
    shell_updates: Vec<(usize, Vec<Value>)>,
    removed_faces: Vec<usize>,
}

fn vertex_point(records: &HashMap<usize, Entity>, vertex: usize) -> Option<usize> {
    let entity = records.get(&vertex)?;
    if entity.name != "VERTEX_POINT" {
        return None;
    }
    as_ref(entity.args.get(1)?).ok()
}

fn edge_info(records: &HashMap<usize, Entity>, edge: usize) -> Option<EdgeInfo> {
    let entity = records.get(&edge)?;
    if entity.name != "EDGE_CURVE" || entity.args.len() < 5 {
        return None;
    }
    let start_vertex = as_ref(entity.args.get(1)?).ok()?;
    let end_vertex = as_ref(entity.args.get(2)?).ok()?;
    let curve = as_ref(entity.args.get(3)?).ok()?;
    let same_sense = as_bool(entity.args.get(4)?).ok()?;
    let start_point = vertex_point(records, start_vertex)?;
    let end_point = vertex_point(records, end_vertex)?;
    Some(EdgeInfo {
        id: edge,
        start_vertex,
        end_vertex,
        curve,
        same_sense,
        start_point,
        end_point,
    })
}

fn point_position(records: &HashMap<usize, Entity>, point: usize) -> Option<Vec3> {
    let entity = records.get(&point)?;
    if entity.name != "CARTESIAN_POINT" {
        return None;
    }
    let coordinates = as_list(entity.args.get(1)?).ok()?;
    if coordinates.len() != 3 {
        return None;
    }
    Some(Vec3::new(
        as_real(&coordinates[0]).ok()?,
        as_real(&coordinates[1]).ok()?,
        as_real(&coordinates[2]).ok()?,
    ))
}

fn rows_match(records: &HashMap<usize, Entity>, a: [usize; 2], b: [usize; 2]) -> bool {
    let mut scale = 1.0_f64;
    let mut points = Vec::with_capacity(4);
    for point in [a[0], a[1], b[0], b[1]] {
        let Some(position) = point_position(records, point) else {
            return false;
        };
        scale = scale.max(position.norm());
        points.push(position);
    }
    let tolerance = 1e-9 * scale;
    points[0].distance(points[2]) <= tolerance && points[1].distance(points[3]) <= tolerance
}

fn integer_list(value: &Value) -> Option<Vec<usize>> {
    as_list(value)
        .ok()?
        .iter()
        .map(|item| as_usize(item).ok())
        .collect()
}

fn real_list(value: &Value) -> Option<Vec<f64>> {
    as_list(value)
        .ok()?
        .iter()
        .map(|item| as_real(item).ok())
        .collect()
}

fn reference_grid(value: &Value) -> Option<Vec<Vec<usize>>> {
    let rows = as_list(value).ok()?;
    let mut grid = Vec::with_capacity(rows.len());
    for row in rows {
        let cells = as_list(row).ok()?;
        let mut resolved = Vec::with_capacity(cells.len());
        for cell in cells {
            resolved.push(as_ref(cell).ok()?);
        }
        grid.push(resolved);
    }
    Some(grid)
}

/// A degree-1 non-rational B-spline curve: the profile edges the writer cuts
/// at the strip rows keep sharing one such record.
fn is_polyline_curve(entity: &Entity) -> bool {
    entity.name == "B_SPLINE_CURVE_WITH_KNOTS"
        && entity.args.len() >= 8
        && as_usize(&entity.args[1]).ok() == Some(1)
}

/// The degree-3 collinear B-spline the writer adds across the interior strip
/// boundaries. Its exact signature keeps ordinary ruled faces from being
/// folded together on a read.
fn is_side_curve(records: &HashMap<usize, Entity>, curve_id: usize) -> bool {
    let Some(curve) = records.get(&curve_id) else {
        return false;
    };
    if curve.name != "B_SPLINE_CURVE_WITH_KNOTS" || curve.args.len() < 8 {
        return false;
    }
    if as_usize(&curve.args[1]).ok() != Some(3) {
        return false;
    }
    let Some(poles) = curve.args.get(2).and_then(|value| as_list(value).ok()) else {
        return false;
    };
    if poles.len() != 11 {
        return false;
    }
    let Some(point_ids) = poles
        .iter()
        .map(|pole| as_ref(pole).ok())
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    let Some(mults) = curve.args.get(6).and_then(integer_list) else {
        return false;
    };
    if mults != [4, 1, 1, 1, 1, 1, 1, 1, 4] {
        return false;
    }
    let Some(knots) = curve.args.get(7).and_then(real_list) else {
        return false;
    };
    if knots.len() != 9
        || knots
            .iter()
            .enumerate()
            .any(|(index, knot)| (*knot - index as f64).abs() > 1e-12)
    {
        return false;
    }
    let Some(points) = point_ids
        .iter()
        .map(|point| point_position(records, *point))
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    let Some(&start) = points.first() else {
        return false;
    };
    let Some(&end) = points.last() else {
        return false;
    };
    let span = end - start;
    if span.norm() <= 0.0 {
        return false;
    }
    let scale = points
        .iter()
        .fold(1.0_f64, |scale, point| scale.max(point.norm()));
    points.iter().enumerate().all(|(index, point)| {
        let expected = start + span * (index as f64 / 10.0);
        point.distance(expected) <= 1e-9 * scale
    })
}

fn is_side_edge(records: &HashMap<usize, Entity>, edge: &EdgeInfo) -> bool {
    edge.same_sense && is_side_curve(records, edge.curve)
}

fn is_chunk_surface(records: &HashMap<usize, Entity>, surface_id: usize) -> bool {
    let Some(entity) = records.get(&surface_id) else {
        return false;
    };
    if entity.name != "B_SPLINE_SURFACE_WITH_KNOTS" || entity.args.len() < 12 {
        return false;
    }
    as_usize(&entity.args[1]).ok() == Some(1)
        && as_usize(&entity.args[2]).ok() == Some(1)
        && reference_grid(&entity.args[3])
            .is_some_and(|rows| rows.len() >= 2 && rows.iter().all(|row| row.len() == 2))
}

fn chunk_face(records: &HashMap<usize, Entity>, face_id: usize) -> Option<Chunk> {
    let entity = records.get(&face_id)?;
    if entity.name != "ADVANCED_FACE" || entity.args.len() < 4 {
        return None;
    }
    let bounds = as_list(entity.args.get(1)?).ok()?;
    if bounds.len() != 1 {
        return None;
    }
    let bound_id = as_ref(&bounds[0]).ok()?;
    let bound = records.get(&bound_id)?;
    if bound.name != "FACE_BOUND" && bound.name != "FACE_OUTER_BOUND" {
        return None;
    }
    if !as_bool(bound.args.get(2)?).ok()? {
        return None;
    }
    let loop_id = as_ref(bound.args.get(1)?).ok()?;
    let loop_entity = records.get(&loop_id)?;
    if loop_entity.name != "EDGE_LOOP" {
        return None;
    }
    let uses = as_list(loop_entity.args.get(1)?).ok()?;
    if uses.len() != 4 {
        return None;
    }
    let mut items = Vec::with_capacity(4);
    for use_value in uses {
        let oriented_id = as_ref(use_value).ok()?;
        let oriented = records.get(&oriented_id)?;
        if oriented.name != "ORIENTED_EDGE" || oriented.args.len() < 5 {
            return None;
        }
        let edge_id = as_ref(oriented.args.get(3)?).ok()?;
        let flag = as_bool(oriented.args.get(4)?).ok()?;
        items.push((edge_id, flag));
    }
    let surface_id = as_ref(entity.args.get(2)?).ok()?;
    if !is_chunk_surface(records, surface_id) {
        return None;
    }
    let surface = records.get(&surface_id)?;
    let grid = reference_grid(surface.args.get(3)?)?;
    let mut poles = Vec::with_capacity(grid.len());
    let mut pole_positions = Vec::with_capacity(grid.len());
    let mut scale = 1.0_f64;
    for row in &grid {
        if row.len() != 2 {
            return None;
        }
        let first = *row.first()?;
        let second = *row.get(1)?;
        let first_position = point_position(records, first)?;
        let second_position = point_position(records, second)?;
        scale = scale.max(first_position.norm()).max(second_position.norm());
        poles.push([first, second]);
        pole_positions.push([first_position, second_position]);
    }
    if poles.len() < 2 {
        return None;
    }
    let u_mults = integer_list(surface.args.get(8)?)?;
    let v_mults = integer_list(surface.args.get(9)?)?;
    let u_knots = real_list(surface.args.get(10)?)?;
    let v_knots = real_list(surface.args.get(11)?)?;
    if u_mults.len() != poles.len()
        || u_mults.first() != Some(&2)
        || u_mults.last() != Some(&2)
        || u_mults[1..u_mults.len() - 1]
            .iter()
            .any(|count| *count != 1)
        || u_knots.len() != poles.len()
        || u_knots
            .iter()
            .enumerate()
            .any(|(index, knot)| (*knot - index as f64).abs() > 1e-12)
        || v_mults != [2, 2]
        || v_knots.len() != 2
        || v_knots[0].abs() > 1e-12
        || (v_knots[1] - 1.0).abs() > 1e-12
    {
        return None;
    }
    let same_sense = as_bool(entity.args.get(3)?).ok()?;
    let mut edges = Vec::with_capacity(4);
    let mut edge_positions = Vec::with_capacity(4);
    for &(edge_id, _) in &items {
        let edge = edge_info(records, edge_id)?;
        let start = point_position(records, edge.start_point)?;
        let end = point_position(records, edge.end_point)?;
        scale = scale.max(start.norm()).max(end.norm());
        edge_positions.push((start, end));
        edges.push(edge);
    }
    let tolerance = 1e-9 * scale;
    let first_row = pole_positions[0];
    let last_row = *pole_positions.last()?;
    let same_point = |a: Vec3, b: Vec3| a.distance(b) <= tolerance;
    if same_point(first_row[0], first_row[1])
        || same_point(last_row[0], last_row[1])
        || (same_point(first_row[0], last_row[0]) && same_point(first_row[1], last_row[1]))
    {
        return None;
    }
    let segment_param = |point: Vec3, pair: [Vec3; 2]| -> Option<f64> {
        let delta = pair[1] - pair[0];
        let length2 = delta.dot(delta);
        if length2 <= tolerance * tolerance {
            return None;
        }
        let value = (point - pair[0]).dot(delta) / length2;
        if point.distance(pair[0] + delta * value) <= tolerance {
            Some(value)
        } else {
            None
        }
    };
    let at = |pair: [Vec3; 2], value: f64| pair[0] + (pair[1] - pair[0]) * value;
    let mut sides = Vec::new();
    let mut profiles = Vec::new();
    for (index, edge) in edges.iter().enumerate() {
        let curve = records.get(&edge.curve)?;
        if is_polyline_curve(curve) {
            profiles.push(index);
        } else if curve.name == "LINE" || is_side_curve(records, edge.curve) {
            sides.push(index);
        } else {
            return None;
        }
    }
    if sides.len() != 2 || profiles.len() != 2 {
        return None;
    }
    // A strip may come from a face trimmed in v (a boolean cut the cap of a
    // ruled flank short): its side edges then span only [low_v, high_v] of
    // the surface, not the full [0, 1]. Recover that range from the side
    // edge endpoints on the first and last rows.
    let mut row_side = [0usize; 2];
    let mut seen_rows = [false; 2];
    let mut range: Option<(f64, f64)> = None;
    for &index in &sides {
        let (start, end) = edge_positions[index];
        let mut found: Option<(usize, f64, f64)> = None;
        for (slot, pair) in [(0usize, first_row), (1usize, last_row)] {
            if let (Some(a), Some(b)) = (segment_param(start, pair), segment_param(end, pair)) {
                if found.is_some() {
                    return None;
                }
                found = Some((slot, a, b));
            }
        }
        let (slot, a, b) = found?;
        if seen_rows[slot] {
            return None;
        }
        seen_rows[slot] = true;
        let low = a.min(b);
        let high = a.max(b);
        if high - low <= 1e-9 || low < -1e-8 || high > 1.0 + 1e-8 {
            return None;
        }
        match range {
            Some((existing_low, existing_high)) => {
                if (existing_low - low).abs() > 1e-8 || (existing_high - high).abs() > 1e-8 {
                    return None;
                }
            }
            None => range = Some((low, high)),
        }
        row_side[slot] = edges[index].id;
    }
    if !seen_rows[0] || !seen_rows[1] {
        return None;
    }
    let (low_v, high_v) = range?;
    let corners = [
        (at(first_row, low_v), at(last_row, low_v)),
        (at(first_row, high_v), at(last_row, high_v)),
    ];
    let mut profile_matches = [false; 2];
    for &index in &profiles {
        let (start, end) = edge_positions[index];
        let mut matched: Option<usize> = None;
        for (slot, &(first, last)) in corners.iter().enumerate() {
            if (same_point(start, first) && same_point(end, last))
                || (same_point(start, last) && same_point(end, first))
            {
                if matched.is_some() {
                    return None;
                }
                matched = Some(slot);
            }
        }
        let slot = matched?;
        if profile_matches[slot] {
            return None;
        }
        profile_matches[slot] = true;
    }
    if !profile_matches[0] || !profile_matches[1] {
        return None;
    }
    Some(Chunk {
        face: face_id,
        loop_id,
        same_sense,
        poles,
        v_mults,
        v_knots,
        items,
        row0_edge: row_side[0],
        rowlast_edge: row_side[1],
    })
}

fn push_entity(plan: &mut MergePlan, next_id: &mut usize, name: &str, args: Vec<Value>) -> usize {
    let id = *next_id;
    *next_id += 1;
    plan.entities.push((
        id,
        Entity {
            name: name.to_string(),
            args,
            parts: Vec::new(),
        },
    ));
    id
}

fn surface_entity(rows: &[[usize; 2]], v_mults: &[usize], v_knots: &[f64]) -> Entity {
    let mut u_mults = vec![1usize; rows.len()];
    if let Some(first) = u_mults.first_mut() {
        *first = 2;
    }
    if let Some(last) = u_mults.last_mut() {
        *last = 2;
    }
    let grid = Value::List(
        rows.iter()
            .map(|row| Value::List(row.iter().copied().map(Value::Ref).collect()))
            .collect(),
    );
    Entity {
        name: "B_SPLINE_SURFACE_WITH_KNOTS".to_string(),
        args: vec![
            Value::Text(String::new()),
            Value::Integer(1),
            Value::Integer(1),
            grid,
            Value::Enum("UNSPECIFIED".to_string()),
            Value::Enum("F".to_string()),
            Value::Enum("F".to_string()),
            Value::Enum("F".to_string()),
            Value::List(
                u_mults
                    .into_iter()
                    .map(|count| Value::Integer(count as i64))
                    .collect(),
            ),
            Value::List(
                v_mults
                    .iter()
                    .map(|count| Value::Integer(*count as i64))
                    .collect(),
            ),
            Value::List(
                (0..rows.len())
                    .map(|index| Value::Real(index as f64))
                    .collect(),
            ),
            Value::List(v_knots.iter().copied().map(Value::Real).collect()),
            Value::Enum("UNSPECIFIED".to_string()),
        ],
        parts: Vec::new(),
    }
}

fn oriented_entity(edge: usize, forward: bool) -> Entity {
    Entity {
        name: "ORIENTED_EDGE".to_string(),
        args: vec![
            Value::Text(String::new()),
            Value::Star,
            Value::Star,
            Value::Ref(edge),
            Value::Enum(if forward { "T" } else { "F" }.to_string()),
        ],
        parts: Vec::new(),
    }
}

enum LoopFold {
    Untouched,
    Invalid,
    Folded(Vec<(usize, bool)>),
}

fn fold_loop(
    records: &HashMap<usize, Entity>,
    loop_id: usize,
    piece_map: &HashMap<usize, (usize, usize)>,
    chains: &[PolylineChain],
) -> LoopFold {
    let fold = || -> Option<LoopFold> {
        let entity = records.get(&loop_id)?;
        let uses = as_list(entity.args.get(1)?).ok()?;
        let mut items: Vec<(usize, bool)> = Vec::with_capacity(uses.len());
        let mut touches_split = false;
        for use_value in uses {
            let oriented_id = as_ref(use_value).ok()?;
            let oriented = records.get(&oriented_id)?;
            if oriented.name != "ORIENTED_EDGE" || oriented.args.len() < 5 {
                return None;
            }
            let edge_id = as_ref(oriented.args.get(3)?).ok()?;
            let flag = as_bool(oriented.args.get(4)?).ok()?;
            if piece_map.contains_key(&edge_id) {
                touches_split = true;
            }
            items.push((edge_id, flag));
        }
        if !touches_split {
            return Some(LoopFold::Untouched);
        }
        let mut mapped: Vec<(usize, bool)> = Vec::with_capacity(items.len());
        let mut chain_counts: HashMap<usize, usize> = HashMap::new();
        let mut chain_flags: HashMap<usize, bool> = HashMap::new();
        for &(edge_id, flag) in &items {
            if let Some(&(merged, chain_index)) = piece_map.get(&edge_id) {
                *chain_counts.entry(chain_index).or_insert(0) += 1;
                if let Some(existing) = chain_flags.insert(chain_index, flag) {
                    if existing != flag {
                        return None;
                    }
                }
                mapped.push((merged, flag));
            } else {
                mapped.push((edge_id, flag));
            }
        }
        for (&chain_index, &count) in &chain_counts {
            if count != chains.get(chain_index)?.pieces.len() {
                return None;
            }
        }
        let mut collapsed: Vec<(usize, bool)> = Vec::new();
        for item in mapped {
            if collapsed.last() != Some(&item) {
                collapsed.push(item);
            }
        }
        while collapsed.len() > 1 && collapsed.first() == collapsed.last() {
            collapsed.pop();
        }
        if collapsed.is_empty() {
            return None;
        }
        for &chain_index in chain_counts.keys() {
            let merged = chains.get(chain_index)?.merged_id;
            if collapsed.iter().filter(|(edge, _)| *edge == merged).count() != 1 {
                return None;
            }
        }
        Some(LoopFold::Folded(collapsed))
    };
    fold().unwrap_or(LoopFold::Invalid)
}

/// Fold the writer's split strips back into their original faces and edges.
pub(super) fn merge_split_polyline_faces(records: &mut HashMap<usize, Entity>) {
    let Some(plan) = plan_merge(records) else {
        return;
    };
    for (id, entity) in plan.entities {
        records.insert(id, entity);
    }
    for (loop_id, oriented_edges) in plan.loop_updates {
        if let Some(entity) = records.get_mut(&loop_id) {
            entity.args[1] = Value::List(oriented_edges.into_iter().map(Value::Ref).collect());
        }
    }
    for (shell_id, items) in plan.shell_updates {
        if let Some(entity) = records.get_mut(&shell_id) {
            entity.args[1] = Value::List(items);
        }
    }
    for face_id in plan.removed_faces {
        records.remove(&face_id);
    }
}

fn plan_merge(records: &HashMap<usize, Entity>) -> Option<MergePlan> {
    let mut face_ids: Vec<usize> = records
        .iter()
        .filter(|(_, entity)| entity.name == "ADVANCED_FACE")
        .map(|(id, _)| *id)
        .collect();
    face_ids.sort_unstable();
    let mut candidates = Vec::new();
    for face_id in face_ids {
        if let Some(candidate) = chunk_face(records, face_id) {
            candidates.push(candidate);
        }
    }
    if candidates.len() < 2 {
        return None;
    }
    let mut candidate_index: HashMap<usize, usize> = HashMap::new();
    for (index, candidate) in candidates.iter().enumerate() {
        candidate_index.insert(candidate.face, index);
    }

    // Link strips that share one of the writer's interior side edges.
    let mut next: HashMap<usize, usize> = HashMap::new();
    let mut previous: HashMap<usize, usize> = HashMap::new();
    for first in &candidates {
        let shared = edge_info(records, first.rowlast_edge)?;
        if !is_side_edge(records, &shared) {
            continue;
        }
        let mut matches = candidates.iter().filter(|second| {
            second.face != first.face
                && second.row0_edge == first.rowlast_edge
                && second.same_sense == first.same_sense
                && second.v_mults == first.v_mults
                && second.v_knots == first.v_knots
                && match (second.poles.first(), first.poles.last()) {
                    (Some(joined), Some(previous)) => rows_match(records, *joined, *previous),
                    _ => false,
                }
        });
        let second = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        let first_flag = first
            .items
            .iter()
            .find(|(edge, _)| *edge == first.rowlast_edge)?
            .1;
        let second_flag = second
            .items
            .iter()
            .find(|(edge, _)| *edge == second.row0_edge)?
            .1;
        if first_flag == second_flag {
            return None;
        }
        if next.insert(first.face, second.face).is_some()
            || previous.insert(second.face, first.face).is_some()
        {
            return None;
        }
    }
    if next.is_empty() {
        return None;
    }
    let mut grouped_faces: HashSet<usize> = next.keys().copied().collect();
    grouped_faces.extend(next.values().copied());
    let mut starts: Vec<usize> = grouped_faces
        .iter()
        .copied()
        .filter(|face| !previous.contains_key(face))
        .collect();
    starts.sort_unstable();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut visited_faces: HashSet<usize> = HashSet::new();
    for start in starts {
        let mut group = Vec::new();
        let mut current = start;
        loop {
            if !visited_faces.insert(current) || !grouped_faces.contains(&current) {
                return None;
            }
            group.push(current);
            if let Some(&following) = next.get(&current) {
                current = following;
            } else {
                break;
            }
        }
        if group.len() < 2 {
            return None;
        }
        groups.push(group);
    }
    if visited_faces.len() != grouped_faces.len() {
        return None;
    }

    // Collect every profile curve used by the grouped strips.
    let mut relevant_curves: HashSet<usize> = HashSet::new();
    for face in &grouped_faces {
        let chunk = &candidates[*candidate_index.get(face)?];
        for &(edge_id, _) in &chunk.items {
            let edge = edge_info(records, edge_id)?;
            if records.get(&edge.curve).is_some_and(is_polyline_curve) {
                relevant_curves.insert(edge.curve);
            }
        }
    }
    if relevant_curves.is_empty() {
        return None;
    }

    let mut edges_by_curve: HashMap<usize, Vec<EdgeInfo>> = HashMap::new();
    for (&edge_id, entity) in records {
        if entity.name != "EDGE_CURVE" || entity.args.len() < 5 {
            continue;
        }
        let Ok(curve_id) = as_ref(&entity.args[3]) else {
            continue;
        };
        if !relevant_curves.contains(&curve_id) {
            continue;
        }
        let Some(edge) = edge_info(records, edge_id) else {
            continue;
        };
        if !edge.same_sense {
            continue;
        }
        edges_by_curve.entry(curve_id).or_default().push(edge);
    }
    let mut curve_ids: Vec<usize> = edges_by_curve
        .iter()
        .filter(|(_, edges)| edges.len() >= 2)
        .map(|(curve, _)| *curve)
        .collect();
    curve_ids.sort_unstable();
    if curve_ids.len() != relevant_curves.len() {
        return None;
    }

    let mut plan = MergePlan::default();
    let mut next_id = records.keys().copied().max()? + 1;
    let mut chains: Vec<PolylineChain> = Vec::new();
    let mut piece_map: HashMap<usize, (usize, usize)> = HashMap::new();
    for curve_id in curve_ids {
        let edges = edges_by_curve.get(&curve_id)?;
        let curve = records.get(&curve_id)?;
        let curve_points = as_list(curve.args.get(2)?).ok()?;
        if curve_points.len() < 2 {
            return None;
        }
        let first_pole = as_ref(curve_points.first()?).ok()?;
        let last_pole = as_ref(curve_points.last()?).ok()?;
        let first_position = point_position(records, first_pole)?;
        let last_position = point_position(records, last_pole)?;
        if first_position.distance(last_position) <= 1e-12 * first_position.norm().max(1.0) {
            return None;
        }
        let mut start_map: HashMap<usize, usize> = HashMap::new();
        let mut end_map: HashMap<usize, usize> = HashMap::new();
        for (index, edge) in edges.iter().enumerate() {
            if start_map.insert(edge.start_vertex, index).is_some()
                || end_map.insert(edge.end_vertex, index).is_some()
            {
                return None;
            }
        }
        let chain_starts: Vec<usize> = (0..edges.len())
            .filter(|&index| !end_map.contains_key(&edges[index].start_vertex))
            .collect();
        let chain_ends: Vec<usize> = (0..edges.len())
            .filter(|&index| !start_map.contains_key(&edges[index].end_vertex))
            .collect();
        if chain_starts.len() != 1 || chain_ends.len() != 1 {
            return None;
        }
        let start_index = chain_starts[0];
        let end_index = chain_ends[0];
        let mut order = Vec::with_capacity(edges.len());
        let mut seen: HashSet<usize> = HashSet::new();
        let mut current = start_index;
        loop {
            if !seen.insert(current) {
                return None;
            }
            order.push(edges[current].id);
            if let Some(&following) = start_map.get(&edges[current].end_vertex) {
                current = following;
            } else {
                break;
            }
        }
        if order.len() != edges.len() || order.last() != Some(&edges[end_index].id) {
            return None;
        }
        let first_edge = &edges[start_index];
        let last_edge = &edges[end_index];
        let first_start = point_position(records, first_edge.start_point)?;
        let last_end = point_position(records, last_edge.end_point)?;
        let mut scale = 1.0_f64;
        for position in [first_position, last_position, first_start, last_end] {
            scale = scale.max(position.norm());
        }
        let tolerance = 1e-9 * scale;
        let forward = first_start.distance(first_position) <= tolerance
            && last_end.distance(last_position) <= tolerance;
        let reverse = first_start.distance(last_position) <= tolerance
            && last_end.distance(first_position) <= tolerance;
        if !forward && !reverse {
            return None;
        }
        let merged_id = push_entity(
            &mut plan,
            &mut next_id,
            "EDGE_CURVE",
            vec![
                Value::Text(String::new()),
                Value::Ref(first_edge.start_vertex),
                Value::Ref(last_edge.end_vertex),
                Value::Ref(curve_id),
                Value::Enum("T".to_string()),
            ],
        );
        let chain_index = chains.len();
        for piece in &order {
            if piece_map.insert(*piece, (merged_id, chain_index)).is_some() {
                return None;
            }
        }
        chains.push(PolylineChain {
            merged_id,
            pieces: order,
        });
    }
    if chains.is_empty() {
        return None;
    }

    let mut chunk_loops: HashSet<usize> = HashSet::new();
    let mut face_replacements: HashMap<usize, usize> = HashMap::new();
    for group in &groups {
        let first = &candidates[*candidate_index.get(&group[0])?];
        let same_sense = first.same_sense;
        let v_mults = first.v_mults.clone();
        let v_knots = first.v_knots.clone();
        let mut combined_rows: Vec<[usize; 2]> = Vec::new();
        for (position, face_id) in group.iter().enumerate() {
            let chunk = &candidates[*candidate_index.get(face_id)?];
            if chunk.same_sense != same_sense
                || chunk.v_mults != v_mults
                || chunk.v_knots != v_knots
            {
                return None;
            }
            if position == 0 {
                combined_rows.extend(chunk.poles.iter().copied());
            } else {
                let (Some(joined), Some(previous)) = (chunk.poles.first(), combined_rows.last())
                else {
                    return None;
                };
                if !rows_match(records, *joined, *previous) {
                    return None;
                }
                combined_rows.extend(chunk.poles[1..].iter().copied());
            }
        }
        let mut uses: HashMap<usize, usize> = HashMap::new();
        for face_id in group {
            let chunk = &candidates[*candidate_index.get(face_id)?];
            for &(edge, _) in &chunk.items {
                *uses.entry(edge).or_insert(0) += 1;
            }
        }
        for (&edge_id, &count) in &uses {
            if count == 2 {
                let edge = edge_info(records, edge_id)?;
                if !is_side_edge(records, &edge) {
                    return None;
                }
            } else if count != 1 {
                return None;
            }
        }
        let mut boundary: Vec<(usize, bool)> = Vec::new();
        for face_id in group {
            let chunk = &candidates[*candidate_index.get(face_id)?];
            for &item in &chunk.items {
                if uses.get(&item.0) == Some(&1) {
                    boundary.push(item);
                }
            }
        }
        let mut by_start: HashMap<usize, usize> = HashMap::new();
        let mut ends: Vec<usize> = Vec::with_capacity(boundary.len());
        for (index, &(edge_id, forward)) in boundary.iter().enumerate() {
            let edge = edge_info(records, edge_id)?;
            let (from, to) = if forward {
                (edge.start_vertex, edge.end_vertex)
            } else {
                (edge.end_vertex, edge.start_vertex)
            };
            if by_start.insert(from, index).is_some() {
                return None;
            }
            ends.push(to);
        }
        let first_start = *by_start.keys().min()?;
        let mut ordered: Vec<usize> = Vec::with_capacity(boundary.len());
        let mut seen: HashSet<usize> = HashSet::new();
        let mut current = first_start;
        loop {
            let &index = by_start.get(&current)?;
            if !seen.insert(index) {
                return None;
            }
            ordered.push(index);
            current = ends[index];
            if current == first_start {
                break;
            }
        }
        if ordered.len() != boundary.len() {
            return None;
        }
        let ordered_uses: Vec<(usize, bool)> =
            ordered.iter().map(|&index| boundary[index]).collect();
        let mut mapped: Vec<(usize, bool)> = Vec::with_capacity(ordered_uses.len());
        let mut chain_counts: HashMap<usize, usize> = HashMap::new();
        let mut chain_flags: HashMap<usize, bool> = HashMap::new();
        for &(edge_id, flag) in &ordered_uses {
            if let Some(&(merged, chain_index)) = piece_map.get(&edge_id) {
                *chain_counts.entry(chain_index).or_insert(0) += 1;
                if let Some(existing) = chain_flags.insert(chain_index, flag) {
                    if existing != flag {
                        return None;
                    }
                }
                mapped.push((merged, flag));
            } else {
                mapped.push((edge_id, flag));
            }
        }
        for (&chain_index, &count) in &chain_counts {
            if count != chains.get(chain_index)?.pieces.len() {
                return None;
            }
        }
        let mut collapsed: Vec<(usize, bool)> = Vec::new();
        for item in mapped {
            if collapsed.last() != Some(&item) {
                collapsed.push(item);
            }
        }
        while collapsed.len() > 1 && collapsed.first() == collapsed.last() {
            collapsed.pop();
        }
        if collapsed.len() != 4 {
            return None;
        }
        for &chain_index in chain_counts.keys() {
            let merged = chains.get(chain_index)?.merged_id;
            if collapsed.iter().filter(|(edge, _)| *edge == merged).count() != 1 {
                return None;
            }
        }

        let surface_id = push_entity(
            &mut plan,
            &mut next_id,
            "B_SPLINE_SURFACE_WITH_KNOTS",
            surface_entity(&combined_rows, &v_mults, &v_knots).args,
        );
        let mut oriented_ids = Vec::with_capacity(collapsed.len());
        for &(edge, flag) in &collapsed {
            oriented_ids.push(push_entity(
                &mut plan,
                &mut next_id,
                "ORIENTED_EDGE",
                oriented_entity(edge, flag).args,
            ));
        }
        let merged_loop = push_entity(
            &mut plan,
            &mut next_id,
            "EDGE_LOOP",
            vec![
                Value::Text(String::new()),
                Value::List(oriented_ids.into_iter().map(Value::Ref).collect()),
            ],
        );
        let bound_id = push_entity(
            &mut plan,
            &mut next_id,
            "FACE_BOUND",
            vec![
                Value::Text(String::new()),
                Value::Ref(merged_loop),
                Value::Enum("T".to_string()),
            ],
        );
        let merged_face = push_entity(
            &mut plan,
            &mut next_id,
            "ADVANCED_FACE",
            vec![
                Value::Text(String::new()),
                Value::List(vec![Value::Ref(bound_id)]),
                Value::Ref(surface_id),
                Value::Enum(if same_sense { "T" } else { "F" }.to_string()),
            ],
        );
        for face_id in group {
            let chunk = &candidates[*candidate_index.get(face_id)?];
            face_replacements.insert(chunk.face, merged_face);
            chunk_loops.insert(chunk.loop_id);
            plan.removed_faces.push(chunk.face);
        }
    }

    // Rewrite every other loop that walks a split polyline edge as one edge.
    let mut loop_ids: Vec<usize> = records
        .iter()
        .filter(|(id, entity)| entity.name == "EDGE_LOOP" && !chunk_loops.contains(id))
        .map(|(id, _)| *id)
        .collect();
    loop_ids.sort_unstable();
    for loop_id in loop_ids {
        let collapsed = match fold_loop(records, loop_id, &piece_map, &chains) {
            LoopFold::Untouched => continue,
            LoopFold::Invalid => return None,
            LoopFold::Folded(collapsed) => collapsed,
        };
        let mut oriented_ids = Vec::with_capacity(collapsed.len());
        for &(edge, flag) in &collapsed {
            oriented_ids.push(push_entity(
                &mut plan,
                &mut next_id,
                "ORIENTED_EDGE",
                oriented_entity(edge, flag).args,
            ));
        }
        plan.loop_updates.push((loop_id, oriented_ids));
    }

    // Replace each run of strip faces in its shell with the folded face.
    let mut shell_ids: Vec<usize> = records
        .iter()
        .filter(|(_, entity)| entity.name == "CLOSED_SHELL" || entity.name == "OPEN_SHELL")
        .map(|(id, _)| *id)
        .collect();
    shell_ids.sort_unstable();
    for shell_id in shell_ids {
        let entity = records.get(&shell_id)?;
        let items = as_list(entity.args.get(1)?).ok()?;
        let mut changed = false;
        let mut seen: HashSet<usize> = HashSet::new();
        let mut updated = Vec::with_capacity(items.len());
        for item in items {
            if let Ok(face_id) = as_ref(item) {
                if let Some(&merged) = face_replacements.get(&face_id) {
                    changed = true;
                    if seen.insert(merged) {
                        updated.push(Value::Ref(merged));
                    }
                    continue;
                }
            }
            updated.push(item.clone());
        }
        if changed {
            plan.shell_updates.push((shell_id, updated));
        }
    }
    if plan.shell_updates.is_empty() {
        return None;
    }
    Some(plan)
}
