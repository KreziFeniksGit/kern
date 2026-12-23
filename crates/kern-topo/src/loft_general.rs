//! General lofts between planar sections: polygons, circles and mixed
//! circle/polygon sequences, ruled or smooth.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use kern_math::{BSplineCurve, BSplineSurface, Frame, KnotData, MAX_DEGREE, Plane, Vec3};

use crate::error::ShapeError;
use crate::loft::{bad, check_polygon, corners, make_loft, newell, polygon_face, unsupported};
use crate::shape::{
    EdgeCurve, EdgeId, FaceDomain, FaceSurface, OrientedEdge, Shape, ShapeBuilder, Shell,
    SolidClass, VertexId, Wire, WireKind,
};

/// Loft through two or more planar sections, each given as corners plus an
/// optional `arc_through` point for the segment starting at that corner.
///
/// Plain corners form a polygon section; sections whose arcs make a full
/// circle are accepted, as are mixed circle/polygon sequences, matching
/// `Part.makeLoft` with `ruled` selecting ruled bands or a smooth loft.
pub fn make_loft_general(
    sections: &[(Vec<Vec3>, Vec<Option<Vec3>>)],
    ruled: bool,
) -> Result<Shape, ShapeError> {
    if sections.len() < 2 {
        return bad(format!(
            "a loft needs at least two sections; got {}",
            sections.len()
        ));
    }
    let any_arc = sections
        .iter()
        .any(|(_, through)| through.iter().any(Option::is_some));
    if !any_arc {
        let plain: Vec<Vec<Vec3>> = sections.iter().map(|(points, _)| points.clone()).collect();
        return polygon_loft(&plain, ruled);
    }
    crate::loft_mixed::curved_loft(sections, ruled)
}

// ---------------------------------------------------------------------------
// Pure polygon lofts
// ---------------------------------------------------------------------------

fn polygon_loft(sections: &[Vec<Vec3>], ruled: bool) -> Result<Shape, ShapeError> {
    // The legacy builder performs every section and ordering check and gives
    // exact planar faces whenever every ruled band is planar. For a smooth
    // loft through three or more sections its planar faces are not the smooth
    // surface, so its successful result is ignored in that case.
    let legacy = make_loft(sections);
    if ruled {
        match legacy {
            Ok(shape) => return Ok(shape),
            Err(ShapeError::UnsupportedFeature { .. }) => {}
            Err(error) => return Err(error),
        }
    } else {
        match legacy {
            Ok(_) => {}
            Err(ShapeError::UnsupportedFeature { .. }) => {}
            Err(error) => return Err(error),
        }
    }

    let mut cleaned: Vec<Vec<Vec3>> = Vec::with_capacity(sections.len());
    let mut normals: Vec<Vec3> = Vec::with_capacity(sections.len());
    let mut centroids: Vec<Vec3> = Vec::with_capacity(sections.len());
    let mut scale = 1.0_f64;
    for (index, section) in sections.iter().enumerate() {
        let points = corners(section);
        let (normal, centroid, section_scale) =
            check_polygon(&points, &format!("section {}", index + 1))?;
        scale = scale.max(section_scale);
        cleaned.push(points);
        normals.push(normal);
        centroids.push(centroid);
    }
    let count = cleaned[0].len();
    for (index, points) in cleaned.iter().enumerate().skip(1) {
        if points.len() != count {
            return bad(format!(
                "section {} has {} corners but section 1 has {}; every loft section needs \
                 the same number of corners, in matching order",
                index + 1,
                points.len(),
                count
            ));
        }
    }
    let last = cleaned.len() - 1;
    let span = centroids[last] - centroids[0];
    let Some(direction) = span.normalized() else {
        return bad(
            "the loft's first and last sections have the same centre, so the loft has no \
             direction"
                .to_string(),
        );
    };
    let tol = 1e-7 * scale;
    for (index, normal) in normals.iter().enumerate() {
        if normal.dot(direction) <= 1e-9 {
            return bad(format!(
                "section {} is wound the wrong way or faces across the loft (its normal \
                 points {:.3e} along the loft direction); list the corners of every section \
                 in the same direction, counter-clockwise when seen from the last section",
                index + 1,
                normal.dot(direction)
            ));
        }
    }
    for i in 0..last {
        let low = &cleaned[i];
        let high = &cleaned[i + 1];
        for (j, point) in high.iter().enumerate() {
            let distance = (*point - low[0]).dot(normals[i]);
            if distance <= tol {
                return bad(format!(
                    "section {} corner {} is not strictly ahead of section {} (its signed \
                     distance from that section's plane is {distance:.6} mm); consecutive \
                     sections must be ordered along the loft without touching or crossing",
                    i + 2,
                    j + 1,
                    i + 1
                ));
            }
        }
        for (j, point) in low.iter().enumerate() {
            let distance = (*point - high[0]).dot(normals[i + 1]);
            if distance >= -tol {
                return bad(format!(
                    "section {} corner {} is not strictly behind section {} (its signed \
                     distance from that section's plane is {distance:.6} mm); consecutive \
                     sections must be ordered along the loft without touching or crossing",
                    i + 1,
                    j + 1,
                    i + 2
                ));
            }
        }
    }

    if ruled || cleaned.len() == 2 {
        ruled_polygon_fallback(&cleaned, &normals, scale)
    } else {
        smooth_polygon(&cleaned, &normals, scale)
    }
}

fn check_corner_links(
    low: &[Vec3],
    high: &[Vec3],
    i: usize,
    j: usize,
    scale: f64,
) -> Result<(), ShapeError> {
    let next = (j + 1) % low.len();
    let link_tol = 1e-9 * scale;
    if (high[j] - low[j]).norm() <= link_tol {
        return bad(format!(
            "section {} corner {} coincides with section {} corner {}; corresponding \
             corners must stay apart",
            i + 2,
            j + 1,
            i + 1,
            j + 1
        ));
    }
    if (high[next] - low[next]).norm() <= link_tol {
        return bad(format!(
            "section {} corner {} coincides with section {} corner {}; corresponding \
             corners must stay apart",
            i + 2,
            next + 1,
            i + 1,
            next + 1
        ));
    }
    Ok(())
}

pub(crate) fn section_cap(
    builder: &mut ShapeBuilder,
    ring: &[VertexId],
    points: &[Vec3],
    normal: Vec3,
    reverse: bool,
) -> Result<usize, ShapeError> {
    let outward = if reverse { -normal } else { normal };
    let frame = Frame::with_x(points[0], outward, points[1] - points[0])?;
    let mut path = ring.to_vec();
    if reverse {
        path.reverse();
    }
    polygon_face(builder, &path, FaceSurface::Plane(Plane::new(frame)))
}

fn polygon_cap_domains(
    builder: &mut ShapeBuilder,
    first: &[Vec3],
    first_ring: &[VertexId],
    first_normal: Vec3,
    last_points: &[Vec3],
    last_ring: &[VertexId],
    last_normal: Vec3,
) -> Result<(usize, usize), ShapeError> {
    let first_face = section_cap(builder, first_ring, first, first_normal, true)?;
    let last_face = section_cap(builder, last_ring, last_points, last_normal, false)?;
    Ok((first_face, last_face))
}

#[allow(clippy::too_many_arguments)]
fn ruled_band_face(
    builder: &mut ShapeBuilder,
    low: &[Vec3],
    high: &[Vec3],
    low_ids: &[VertexId],
    high_ids: &[VertexId],
    low_normal: Vec3,
    high_normal: Vec3,
    band: usize,
    j: usize,
    scale: f64,
    knots: &KnotData,
) -> Result<(usize, bool), ShapeError> {
    let count = low.len();
    let next = (j + 1) % count;
    check_corner_links(low, high, band, j, scale)?;
    let a = low[j];
    let b = low[next];
    let c = high[next];
    let d = high[j];
    let edge = b - a;
    let link_a = d - a;
    let normal_raw = edge.cross(link_a);
    let normal_norm = normal_raw.norm();
    if !normal_norm.is_finite() || normal_norm <= 1e-12 * edge.norm() * link_a.norm().max(1e-300) {
        return bad(format!(
            "the loft face between section {} corners {}-{} and section {} corners {}-{} \
             has zero area; corresponding corners and sides must not be collinear",
            band + 1,
            j + 1,
            next + 1,
            band + 2,
            j + 1,
            next + 1
        ));
    }
    let unit = normal_raw * (1.0 / normal_norm);
    let quad = [a, b, c, d];
    if newell(&quad).dot(unit) <= 0.0 {
        return bad(format!(
            "the loft face between section {} side {}-{} and section {} side {}-{} folds \
             over itself; list corresponding corners of consecutive sections in the same \
             order",
            band + 1,
            j + 1,
            next + 1,
            band + 2,
            j + 1,
            next + 1
        ));
    }
    let poles = vec![vec![a, d], vec![b, c]];
    let surface = BSplineSurface::new(1, 1, poles, None, knots, knots)?;
    let derivatives = surface.derivatives(0.5, 0.5)?;
    let (du, dv) = (derivatives.du, derivatives.dv);
    let normal = du.cross(dv);
    let edge_low = b - a;
    let edge_high = c - d;
    let outward_want = edge_low.cross(low_normal) + edge_high.cross(high_normal);
    let dot_out = normal.dot(outward_want);
    if dot_out.abs() <= 1e-12 * normal.norm() * outward_want.norm() {
        return bad(format!(
            "the loft face between section {} side {}-{} and section {} side {}-{} has \
             zero area or folds over itself",
            band + 1,
            j + 1,
            next + 1,
            band + 2,
            j + 1,
            next + 1
        ));
    }
    let same_sense = dot_out > 0.0;
    let wire = vec![
        builder.line_walk(low_ids[j], low_ids[next])?,
        builder.line_walk(low_ids[next], high_ids[next])?,
        builder.line_walk(high_ids[next], high_ids[j])?,
        builder.line_walk(high_ids[j], low_ids[j])?,
    ];
    let face = builder.add_face(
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
    );
    Ok((face, same_sense))
}

fn ruled_polygon_fallback(
    cleaned: &[Vec<Vec3>],
    normals: &[Vec3],
    scale: f64,
) -> Result<Shape, ShapeError> {
    let count = cleaned[0].len();
    let mut builder = ShapeBuilder::new();
    let rings: Vec<Vec<VertexId>> = cleaned
        .iter()
        .map(|section| {
            section
                .iter()
                .map(|point| builder.vertex_at(*point))
                .collect()
        })
        .collect();
    let mut faces = Vec::new();
    let (bottom, top) = polygon_cap_domains(
        &mut builder,
        &cleaned[0],
        &rings[0],
        normals[0],
        &cleaned[cleaned.len() - 1],
        &rings[cleaned.len() - 1],
        normals[cleaned.len() - 1],
    )?;
    faces.push(bottom);
    faces.push(top);
    let knots = KnotData::new(vec![0.0, 1.0], vec![2, 2]);
    let mut first_sense: Option<bool> = None;
    for band in 0..cleaned.len() - 1 {
        for j in 0..count {
            let (face, same_sense) = ruled_band_face(
                &mut builder,
                &cleaned[band],
                &cleaned[band + 1],
                &rings[band],
                &rings[band + 1],
                normals[band],
                normals[band + 1],
                band,
                j,
                scale,
                &knots,
            )?;
            match first_sense {
                None => first_sense = Some(same_sense),
                Some(expected) if expected != same_sense => {
                    return bad(format!(
                        "the ruled loft side at section {} corner span {}-{} faces the \
                         opposite way from the other sides; the sections twist too far \
                         and the loft would fold through itself",
                        band + 1,
                        j + 1,
                        (j + 1) % count + 1
                    ));
                }
                _ => {}
            }
            faces.push(face);
        }
    }
    let mut shape = builder.finish();
    shape.add_solid(Shell { faces }, SolidClass::General);
    crate::validate::validate_topology(&shape)?;
    Ok(shape)
}

pub(crate) fn binomial(n: usize, k: usize) -> f64 {
    if k > n {
        return 0.0;
    }
    let k = k.min(n - k);
    let mut value = 1.0_f64;
    for i in 0..k {
        value = value * (n - i) as f64 / (i + 1) as f64;
    }
    value
}

pub(crate) fn solve_bernstein(
    degree: usize,
    parameters: &[f64],
    points: &[Vec3],
) -> Result<Vec<Vec3>, ShapeError> {
    let n = degree;
    let count = n + 1;
    let mut matrix = vec![vec![0.0_f64; count]; count];
    let mut rhs: Vec<[f64; 3]> = points
        .iter()
        .map(|point| [point.x, point.y, point.z])
        .collect();
    for (row, &t) in parameters.iter().enumerate() {
        for (k, entry) in matrix[row].iter_mut().enumerate() {
            *entry = binomial(n, k) * t.powi(k as i32) * (1.0 - t).powi((n - k) as i32);
        }
    }
    for column in 0..count {
        let mut pivot = column;
        for row in column + 1..count {
            if matrix[row][column].abs() > matrix[pivot][column].abs() {
                pivot = row;
            }
        }
        if !matrix[pivot][column].is_finite() || matrix[pivot][column].abs() <= 1e-14 {
            return Err(ShapeError::UnsupportedFeature {
                detail: "the smooth loft interpolation through the section stations is \
                         singular; give sections whose positions do not repeat"
                    .to_string(),
            });
        }
        if pivot != column {
            matrix.swap(pivot, column);
            rhs.swap(pivot, column);
        }
        let diagonal = matrix[column][column];
        for row in column + 1..count {
            let factor = matrix[row][column] / diagonal;
            if factor == 0.0 {
                continue;
            }
            matrix[row][column] = 0.0;
            for entry in column + 1..count {
                matrix[row][entry] -= factor * matrix[column][entry];
            }
            for slot in 0..3 {
                rhs[row][slot] -= factor * rhs[column][slot];
            }
        }
    }
    let mut poles = vec![Vec3::ZERO; count];
    for row in (0..count).rev() {
        let mut value = [rhs[row][0], rhs[row][1], rhs[row][2]];
        for column in row + 1..count {
            let coefficient = matrix[row][column];
            let pole = poles[column];
            value[0] -= coefficient * pole.x;
            value[1] -= coefficient * pole.y;
            value[2] -= coefficient * pole.z;
        }
        let diagonal = matrix[row][row];
        poles[row] = Vec3::new(
            value[0] / diagonal,
            value[1] / diagonal,
            value[2] / diagonal,
        );
    }
    Ok(poles)
}

fn smooth_parameters(cleaned: &[Vec<Vec3>]) -> Result<Vec<f64>, ShapeError> {
    let sections = cleaned.len();
    let count = cleaned[0].len();
    let mut distances = Vec::with_capacity(sections - 1);
    for i in 0..sections - 1 {
        let mut sum = 0.0_f64;
        for j in 0..count {
            sum += cleaned[i + 1][j].distance(cleaned[i][j]).powi(2);
        }
        sum += cleaned[i + 1][0].distance(cleaned[i][0]).powi(2);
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
    let mut parameters = vec![0.0_f64; sections];
    let mut running = 0.0_f64;
    for i in 0..distances.len() {
        running += distances[i];
        parameters[i + 1] = running / total;
    }
    Ok(parameters)
}

fn smooth_polygon(
    cleaned: &[Vec<Vec3>],
    normals: &[Vec3],
    scale: f64,
) -> Result<Shape, ShapeError> {
    let sections = cleaned.len();
    let count = cleaned[0].len();
    if sections - 1 > MAX_DEGREE {
        return unsupported(format!(
            "a smooth loft through {} sections would need a degree {} B-spline surface, \
             above the kernel's degree limit of {MAX_DEGREE}; use a ruled loft or fewer \
             sections",
            sections,
            sections - 1
        ));
    }
    let degree_v = sections - 1;
    let parameters = smooth_parameters(cleaned)?;
    // A trajectory for each corner: it interpolates that corner's points at
    // the chord-sum section parameters and has no interior knots (Bezier).
    let mut trajectories: Vec<Vec<Vec3>> = Vec::with_capacity(count);
    for j in 0..count {
        let points: Vec<Vec3> = cleaned.iter().map(|section| section[j]).collect();
        trajectories.push(solve_bernstein(degree_v, &parameters, &points)?);
    }
    let knots_v = KnotData::new(vec![0.0, 1.0], vec![sections, sections]);
    let knots_u = KnotData::new(vec![0.0, 1.0], vec![2, 2]);

    let mut builder = ShapeBuilder::new();
    let rings: Vec<Vec<VertexId>> = cleaned
        .iter()
        .map(|section| {
            section
                .iter()
                .map(|point| builder.vertex_at(*point))
                .collect()
        })
        .collect();
    let mut trajectory_edges: Vec<EdgeId> = Vec::with_capacity(count);
    for j in 0..count {
        let curve = BSplineCurve::new(degree_v, trajectories[j].clone(), None, &knots_v)?;
        let edge = builder.add_edge(
            EdgeCurve::BSpline(curve),
            0.0,
            1.0,
            rings[0][j],
            rings[sections - 1][j],
        );
        trajectory_edges.push(edge);
    }
    let mut faces = Vec::new();
    let (bottom, top) = polygon_cap_domains(
        &mut builder,
        &cleaned[0],
        &rings[0],
        normals[0],
        &cleaned[sections - 1],
        &rings[sections - 1],
        normals[sections - 1],
    )?;
    faces.push(bottom);
    faces.push(top);

    let mut first_sense: Option<bool> = None;
    for j in 0..count {
        let next = (j + 1) % count;
        for band in 0..sections - 1 {
            check_corner_links(&cleaned[band], &cleaned[band + 1], band, j, scale)?;
        }
        let poles = vec![trajectories[j].clone(), trajectories[next].clone()];
        let surface = BSplineSurface::new(1, degree_v, poles, None, &knots_u, &knots_v)?;
        let derivatives = surface.derivatives(0.5, 0.5)?;
        let (du, dv) = (derivatives.du, derivatives.dv);
        let normal = du.cross(dv);
        let edge_low = cleaned[0][next] - cleaned[0][j];
        let edge_high = cleaned[sections - 1][next] - cleaned[sections - 1][j];
        let outward_want = edge_low.cross(normals[0]) + edge_high.cross(normals[sections - 1]);
        let dot_out = normal.dot(outward_want);
        if dot_out.abs() <= 1e-12 * normal.norm() * outward_want.norm() {
            return bad(format!(
                "the smooth loft side between corners {}-{} has zero area or folds over \
                 itself at mid-height; check that the sections stay in matching order",
                j + 1,
                next + 1
            ));
        }
        let same_sense = dot_out > 0.0;
        match first_sense {
            None => first_sense = Some(same_sense),
            Some(expected) if expected != same_sense => {
                return bad(format!(
                    "the smooth loft side between corners {}-{} faces the opposite way from \
                     the other sides; the sections twist too far and the canopy would fold \
                     through itself",
                    j + 1,
                    next + 1
                ));
            }
            _ => {}
        }
        // Check the lateral surface does not fold: its normal keeps the same
        // side over a grid of parameters.
        for iu in 1..5 {
            for iv in 1..11 {
                let u = iu as f64 / 5.0;
                let v = iv as f64 / 11.0;
                let derivatives = surface.derivatives(u, v)?;
                let local = derivatives.du.cross(derivatives.dv);
                if local.norm() <= 1e-12 * scale * scale || local.dot(normal) <= 0.0 {
                    return bad(format!(
                        "the smooth loft side between corners {}-{} folds over itself \
                         between the sections; check the section order and twisting",
                        j + 1,
                        next + 1
                    ));
                }
            }
        }
        let wire = vec![
            builder.line_walk(rings[0][j], rings[0][next])?,
            OrientedEdge {
                edge: trajectory_edges[next],
                forward: true,
            },
            builder.line_walk(rings[sections - 1][next], rings[sections - 1][j])?,
            OrientedEdge {
                edge: trajectory_edges[j],
                forward: false,
            },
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
    let mut shape = builder.finish();
    shape.add_solid(Shell { faces }, SolidClass::General);
    crate::validate::validate_topology(&shape)?;
    Ok(shape)
}
