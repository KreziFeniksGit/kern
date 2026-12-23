//! A circular edge between two coaxial surfaces of revolution is blended by
//! exact surfaces of revolution: a plane square to the axis, a cylinder, a
//! cone, a sphere centred on the axis, or a torus coaxial with it. Either side
//! may be lateral, so a cylinder-cone shoulder, a cone-cone ridge, a concave
//! neck, and a rounded cap all blend the same way.
//!
//! The ball rolls along the rim, so its centre traces a circle about the same
//! axis and the fillet is a torus; a chamfer is the cone (or cylinder) through
//! the two trim circles. Every number below is a closed form from Pappus'
//! theorem: the removed (or added) ring is a plane section rotated about the
//! axis, so its volume is `2 pi` times its area times its centroid radius.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, Edge, EdgeCurve, Shape, ShapeError, boolean, chamfer_edge, chamfer_edges,
    fillet_edge, fillet_edges, make_box, make_cylinder, make_revolve, make_revolve_profile,
    validate,
};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn assert_close(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-6,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

/// The circular edge of `shape` with this radius, centred at this height.
fn rim(shape: &Shape, radius: f64, z: f64) -> &Edge {
    shape
        .edges()
        .iter()
        .find(|edge| {
            matches!(&edge.curve, EdgeCurve::Circle(circle)
                if (circle.radius() - radius).abs() < 1e-12
                    && (circle.frame().origin().z - z).abs() < 1e-12)
        })
        .expect("the rim is a circle")
}

/// A point on the rim halfway between two of the sixty-four chord samples, so
/// the picker has to measure the curve and not an approximation of it.
fn between_samples(edge: &Edge) -> Vec3 {
    edge.point(edge.first + (edge.last - edge.first) * 7.5 / 64.0)
        .unwrap()
}

#[test]
fn chamfer_a_cylinder_rim_is_an_exact_cone() {
    let (radius, height, d) = (5.0, 10.0, 1.0);
    let shape = make_cylinder(radius, height, Vec3::ZERO, Vec3::Z).unwrap();
    let near = between_samples(rim(&shape, radius, height));
    let chamfered = chamfer_edge(&shape, d, near).unwrap();
    let checked = validate(&chamfered).unwrap();

    // The section is the right triangle with legs `d` whose centroid is at
    // radius radius - d / 3.
    let removed = PI * d * d * (radius - d / 3.0);
    assert_close(
        checked.volume,
        PI * radius * radius * height - removed,
        "volume",
    );
    let band = PI * (2.0 * radius - d) * d * 2.0_f64.sqrt();
    let area =
        2.0 * PI * radius * (height - d) + PI * (radius - d).powi(2) + band + PI * radius * radius;
    assert_close(checked.area, area, "area");
    assert_eq!(chamfered.faces().len(), 4);
    assert_eq!(chamfered.solids().len(), 1);
}

#[test]
fn fillet_a_cylinder_rim_is_an_exact_torus() {
    let (radius, height, r) = (5.0, 10.0, 1.0);
    let shape = make_cylinder(radius, height, Vec3::ZERO, Vec3::Z).unwrap();
    let near = between_samples(rim(&shape, radius, height));
    let filleted = fillet_edge(&shape, r, near).unwrap();
    let checked = validate(&filleted).unwrap();

    // The section is a square minus the quarter disc of the tube.
    let square = r * r;
    let disc = PI * r * r / 4.0;
    let corner = radius - r + 4.0 * r / (3.0 * PI);
    let removed = 2.0 * PI * (square * (radius - r / 2.0) - disc * corner);
    assert_close(
        checked.volume,
        PI * radius * radius * height - removed,
        "volume",
    );
    // The tube band is 2 pi r (major + r cos v) integrated over the quarter.
    let band = 2.0 * PI * r * ((radius - r) * PI / 2.0 + r);
    let area =
        2.0 * PI * radius * (height - r) + PI * (radius - r).powi(2) + band + PI * radius * radius;
    assert_close(checked.area, area, "area");
    assert_eq!(filleted.faces().len(), 4);
    assert_eq!(filleted.solids().len(), 1);
}

#[test]
fn fillet_a_hole_rim_removes_a_quarter_torus() {
    let (side, thickness, hole, r) = (20.0, 5.0, 2.25, 0.5);
    let plate = make_box(at(side, side, thickness), Vec3::ZERO).unwrap();
    let drill = make_cylinder(hole, thickness + 2.0, at(10.0, 10.0, -1.0), Vec3::Z).unwrap();
    let drilled = boolean(BooleanOp::Cut, &plate, &[drill]).unwrap();
    let filleted = fillet_edge(&drilled, r, at(10.0, 10.0 + hole, thickness)).unwrap();
    let checked = validate(&filleted).unwrap();

    // The corner opens into the hole, so the fillet takes away the same
    // square-minus-quarter-disc ring as an outer rim, measured from the wall
    // outward instead of from the outer radius inward.
    let square = r * r;
    let disc = PI * r * r / 4.0;
    let corner = hole + r;
    let removed = 2.0 * PI * (square * (hole + r / 2.0) - disc * (corner - 4.0 * r / (3.0 * PI)));
    let solid = side * side * thickness - PI * hole * hole * thickness;
    assert_close(checked.volume, solid - removed, "volume");
    assert_eq!(filleted.faces().len(), 8);
    assert_eq!(filleted.solids().len(), 1);
}

#[test]
fn fillet_a_concave_step_adds_a_quarter_torus() {
    // A tube whose outer wall steps from r = 10 down to r = 7 over the middle
    // band leaves a concave circular edge at (7, 2): near it the solid fills
    // everything except the quadrant `r > 7, z > 2`. A fillet there rolls its
    // ball in that void and fills the corner, so the volume grows instead of
    // shrinking.
    let (inner, outer, step, f) = (3.0, 10.0, 7.0, 1.0);
    let profile = [
        at(inner, 0.0, 0.0),
        at(outer, 0.0, 0.0),
        at(outer, 0.0, 2.0),
        at(step, 0.0, 2.0),
        at(step, 0.0, 8.0),
        at(outer, 0.0, 8.0),
        at(outer, 0.0, 10.0),
        at(inner, 0.0, 10.0),
    ];
    let shape = make_revolve(&profile, Vec3::ZERO, Vec3::Z, 360.0).unwrap();
    let near = between_samples(rim(&shape, step, 2.0));
    let filleted = fillet_edge(&shape, f, near).unwrap();
    let checked = validate(&filleted).unwrap();

    // Base volume: outer radius 10 outside the band (4 high) and 7 inside it
    // (6 high), bore radius 3 throughout.
    let base =
        PI * (outer * outer - inner * inner) * 4.0 + PI * (step * step - inner * inner) * 6.0;
    // The added section is the f x f square at the corner minus the quarter
    // disc of radius f; Pappus gives its volume from the centroid radius.
    let centroid_volume = f * f * (step + f / 2.0 - (PI / 4.0) * (step + f) + f / 3.0);
    assert_close(checked.volume, base + 2.0 * PI * centroid_volume, "volume");
    assert_eq!(filleted.solids().len(), 1);
}

/// The seam of a cylinder is the line where its parameter wraps. The solid is
/// smooth across it, so a fillet or a chamfer there has no corner to work on
/// and the seam is not a real edge of the solid. OCCT 7.8.1 refuses it ("no
/// suitable edges for chamfer or fillet"), and so does the kernel; a silent
/// no-op would tell the caller a fillet was made when nothing changed.
#[test]
fn blending_a_cylinder_seam_is_refused() {
    let (radius, height) = (5.0, 10.0);
    let shape = make_cylinder(radius, height, Vec3::ZERO, Vec3::Z).unwrap();
    let seam = shape
        .edges()
        .iter()
        .find(|edge| matches!(edge.curve, EdgeCurve::Line(_)))
        .expect("the cylinder side has a seam line");
    let near = seam.point(0.5 * (seam.first + seam.last)).unwrap();

    for result in [
        fillet_edge(&shape, 1.0, near),
        chamfer_edge(&shape, 1.0, near),
    ] {
        let Err(ShapeError::InvalidParameter { name, reason, .. }) = result else {
            panic!("{result:?}");
        };
        assert_eq!(name, "near");
        assert!(reason.contains("seam"), "{reason}");
    }
}

/// The same for the seam line of a drilled hole: the hole wall is one cylinder
/// and its seam is not a real edge of the part.
#[test]
fn blending_the_seam_of_a_drilled_hole_is_refused() {
    let (side, thickness, hole) = (20.0, 5.0, 2.25);
    let plate = make_box(at(side, side, thickness), Vec3::ZERO).unwrap();
    let drill = make_cylinder(hole, thickness + 2.0, at(10.0, 10.0, -1.0), Vec3::Z).unwrap();
    let drilled = boolean(BooleanOp::Cut, &plate, &[drill]).unwrap();
    let near = at(10.0 + hole, 10.0, 0.5 * thickness);

    for result in [
        fillet_edge(&drilled, 0.5, near),
        chamfer_edge(&drilled, 0.5, near),
    ] {
        let Err(ShapeError::InvalidParameter { name, reason, .. }) = result else {
            panic!("{result:?}");
        };
        assert_eq!(name, "near");
        assert!(reason.contains("seam"), "{reason}");
    }
}

/// A seam named together with a real edge is dropped, as OCCT drops it: the
/// `makeChamfer`/`makeFillet` call ignores the seam edge as long as one real
/// edge gives it a contour, so the real blend is the one that runs.
#[test]
fn a_seam_named_with_a_real_edge_is_skipped() {
    let (radius, height) = (5.0, 10.0);
    let shape = make_cylinder(radius, height, Vec3::ZERO, Vec3::Z).unwrap();
    let seam = shape
        .edges()
        .iter()
        .find(|edge| matches!(edge.curve, EdgeCurve::Line(_)))
        .expect("the cylinder side has a seam line");
    let seam_near = seam.point(0.5 * (seam.first + seam.last)).unwrap();
    let rim_near = between_samples(rim(&shape, radius, height));

    let alone = fillet_edge(&shape, 1.0, rim_near).unwrap();
    let together = fillet_edges(&shape, 1.0, &[rim_near, seam_near]).unwrap();
    let (one, two) = (validate(&alone).unwrap(), validate(&together).unwrap());
    assert_close(two.volume, one.volume, "volume");
    assert_close(two.area, one.area, "area");
    assert_eq!(together.faces().len(), alone.faces().len());

    let alone = chamfer_edge(&shape, 1.0, rim_near).unwrap();
    let together = chamfer_edges(&shape, 1.0, &[rim_near, seam_near]).unwrap();
    let (one, two) = (validate(&alone).unwrap(), validate(&together).unwrap());
    assert_close(two.volume, one.volume, "volume");
    assert_close(two.area, one.area, "area");
    assert_eq!(together.faces().len(), alone.faces().len());
}

/// The same cylinder built downward, so its rim circles are framed with the
/// axis pointing the other way. The blend is a property of the solid, not of
/// the circle's parameter direction: the chamfer must remove the same ring and
/// the fillet the same quarter torus, and the results must be the same solid.
#[test]
fn a_downward_built_cylinder_blends_the_same_way() {
    let (radius, height, d, r) = (5.0, 10.0, 1.0, 1.0);
    let up = make_cylinder(radius, height, Vec3::ZERO, Vec3::Z).unwrap();
    let down = make_cylinder(radius, height, at(0.0, 0.0, height), -Vec3::Z).unwrap();
    let down_top = between_samples(rim(&down, radius, height));

    let chamfered_up = chamfer_edge(&up, d, between_samples(rim(&up, radius, height))).unwrap();
    let chamfered_down = chamfer_edge(&down, d, down_top).unwrap();
    let checked_up = validate(&chamfered_up).unwrap();
    let checked_down = validate(&chamfered_down).unwrap();
    assert_close(checked_down.volume, checked_up.volume, "chamfer volume");
    assert_close(checked_down.area, checked_up.area, "chamfer area");
    assert_eq!(chamfered_down.faces().len(), chamfered_up.faces().len());

    let filleted_up = fillet_edge(&up, r, between_samples(rim(&up, radius, height))).unwrap();
    let filleted_down = fillet_edge(&down, r, down_top).unwrap();
    let checked_up = validate(&filleted_up).unwrap();
    let checked_down = validate(&filleted_down).unwrap();
    assert_close(checked_down.volume, checked_up.volume, "fillet volume");
    assert_close(checked_down.area, checked_up.area, "fillet area");
    assert_eq!(filleted_down.faces().len(), filleted_up.faces().len());

    // Pin the exact values too, so a mirrored cone cannot match by symmetry:
    // the chamfer removes `pi d^2 (radius - d/3)` and the fillet the
    // square-minus-quarter-disc ring.
    assert_close(
        validate(&chamfered_down).unwrap().volume,
        PI * radius * radius * height - PI * d * d * (radius - d / 3.0),
        "chamfer volume closed form",
    );
}

/// `∫ r²/2 dz` along a straight segment in the `(r, z)` half-plane, which turns
/// a closed plane region into the volume of its revolution (`2 pi` times it).
fn line_term(a: (f64, f64), b: (f64, f64)) -> f64 {
    0.5 * (b.1 - a.1) * (a.0 * a.0 + a.0 * b.0 + b.0 * b.0) / 3.0
}

/// The same integral along a circular arc, from angle `a0` to `a1`.
fn arc_term(center: (f64, f64), radius: f64, a0: f64, a1: f64) -> f64 {
    let (cr, _) = center;
    let primitive = |t: f64| {
        let s = t.sin();
        0.5 * radius
            * (cr * cr * s
                + cr * radius * (t + 0.5 * (2.0 * t).sin())
                + radius * radius * (s - s * s * s / 3.0))
    };
    primitive(a1) - primitive(a0)
}

#[test]
fn fillet_a_cylinder_cone_shoulder_is_an_exact_torus() {
    // A spindle: wall r = 20 up to z = 10, then a shoulder in to r = 8 at
    // z = 18. The wall and shoulder meet at a convex circular edge.
    let (radius, height, top, top_z, fillet) = (20.0, 10.0, 8.0, 18.0, 2.0);
    let profile = [
        at(0.0, 0.0, 0.0),
        at(radius, 0.0, 0.0),
        at(radius, 0.0, height),
        at(top, 0.0, top_z),
        at(top, 0.0, 24.0),
        at(0.0, 0.0, 24.0),
    ];
    let shape = make_revolve(&profile, Vec3::ZERO, Vec3::Z, 360.0).unwrap();
    let near = between_samples(rim(&shape, radius, height));
    let filleted = fillet_edge(&shape, fillet, near).unwrap();
    let checked = validate(&filleted).unwrap();

    // The shoulder's direction is (-12, 8), so its unit normal is
    // (8, 12) / sqrt(208). Centre: r = radius - fillet, and
    // 8 (radius - fillet) + 12 z - 280 = -fillet sqrt(208).
    let shoulder = 208.0_f64.sqrt();
    let z_center = height + fillet * (8.0 - shoulder) / 12.0;
    let center = (radius - fillet, z_center);
    let v = 12.0_f64.atan2(8.0);
    let tangent = (
        center.0 + fillet * 8.0 / shoulder,
        center.1 + fillet * 12.0 / shoulder,
    );
    let corner = (radius, height);
    let term = line_term(corner, (radius, z_center))
        + arc_term(center, fillet, 0.0, v)
        + line_term(tangent, corner);
    let removed = -2.0 * PI * term;
    // Two cones (r 10 -> 20 and back) plus the wall, shoulder, and top tube.
    let base = PI * 6048.0;
    assert_close(checked.volume, base - removed, "volume");

    // The wall loses its last `fillet` of height, the shoulder starts at the
    // tangent point, and the tube between them is a torus band.
    let slant = ((tangent.0 - top).powi(2) + (top_z - tangent.1).powi(2)).sqrt();
    let band = 2.0 * PI * fillet * ((radius - fillet) * v + fillet * v.sin());
    let area = PI * radius * radius
        + 2.0 * PI * radius * z_center
        + band
        + PI * (tangent.0 + top) * slant
        + 2.0 * PI * top * 6.0
        + PI * top * top;
    assert_close(checked.area, area, "area");
    assert_eq!(filleted.faces().len(), 6);
    assert_eq!(filleted.solids().len(), 1);
}

#[test]
fn chamfer_a_cylinder_cone_shoulder_is_an_exact_cone() {
    let (radius, height, top, top_z, d) = (20.0, 10.0, 8.0, 18.0, 1.0);
    let profile = [
        at(0.0, 0.0, 0.0),
        at(radius, 0.0, 0.0),
        at(radius, 0.0, height),
        at(top, 0.0, top_z),
        at(top, 0.0, 24.0),
        at(0.0, 0.0, 24.0),
    ];
    let shape = make_revolve(&profile, Vec3::ZERO, Vec3::Z, 360.0).unwrap();
    let near = between_samples(rim(&shape, radius, height));
    let chamfered = chamfer_edge(&shape, d, near).unwrap();
    let checked = validate(&chamfered).unwrap();

    let shoulder = 208.0_f64.sqrt();
    let shoulder_trim = (radius - 12.0 * d / shoulder, height + 8.0 * d / shoulder);
    // The flat cuts the triangle between the edge and its two trims.
    let section = 0.5 * d * (12.0 * d / shoulder);
    let centroid = (radius + radius + shoulder_trim.0) / 3.0;
    let removed = 2.0 * PI * section * centroid;
    assert_close(checked.volume, PI * 6048.0 - removed, "volume");
    assert_eq!(chamfered.faces().len(), 6);
    assert_eq!(chamfered.solids().len(), 1);
}

#[test]
fn fillet_a_concave_cylinder_cone_neck_adds_an_exact_torus() {
    // The same spindle, blended at the concave neck (8, 18) instead.
    let (radius, height, top, top_z, fillet) = (20.0, 10.0, 8.0, 18.0, 1.5);
    let profile = [
        at(0.0, 0.0, 0.0),
        at(radius, 0.0, 0.0),
        at(radius, 0.0, height),
        at(top, 0.0, top_z),
        at(top, 0.0, 24.0),
        at(0.0, 0.0, 24.0),
    ];
    let shape = make_revolve(&profile, Vec3::ZERO, Vec3::Z, 360.0).unwrap();
    let near = between_samples(rim(&shape, top, top_z));
    let filleted = fillet_edge(&shape, fillet, near).unwrap();
    let checked = validate(&filleted).unwrap();

    // The ball sits in the void: centre at r = top + fillet, a distance
    // `fillet` off the shoulder on its open side, so
    // 8 (top + fillet) + 12 z - 280 = fillet sqrt(208).
    let shoulder = 208.0_f64.sqrt();
    let z_center = top_z + fillet * (shoulder - 8.0) / 12.0;
    let center = (top + fillet, z_center);
    let v = 12.0_f64.atan2(8.0);
    let wall_trim = (top, z_center);
    let cone_trim = (
        center.0 - fillet * 8.0 / shoulder,
        center.1 - fillet * 12.0 / shoulder,
    );
    let corner = (top, top_z);
    let term = line_term(corner, wall_trim)
        + arc_term(center, fillet, PI, PI + v)
        + line_term(cone_trim, corner);
    let added = -2.0 * PI * term;
    let base = PI * 6048.0;
    assert_close(checked.volume, base + added, "volume");

    let slant = ((radius - cone_trim.0).powi(2) + (height - cone_trim.1).powi(2)).sqrt();
    let band = 2.0 * PI * fillet * ((top + fillet) * v - fillet * v.sin());
    let area = PI * radius * radius
        + 2.0 * PI * radius * height
        + PI * (radius + cone_trim.0) * slant
        + band
        + 2.0 * PI * top * (24.0 - z_center)
        + PI * top * top;
    assert_close(checked.area, area, "area");
    assert_eq!(filleted.faces().len(), 6);
    assert_eq!(filleted.solids().len(), 1);
}

fn bicone() -> (Shape, f64) {
    let profile = [
        at(0.0, 0.0, 0.0),
        at(10.0, 0.0, 0.0),
        at(20.0, 0.0, 10.0),
        at(10.0, 0.0, 20.0),
        at(0.0, 0.0, 20.0),
    ];
    let shape = make_revolve(&profile, Vec3::ZERO, Vec3::Z, 360.0).unwrap();
    let base = 2.0 * PI * 10.0 / 3.0 * 700.0;
    (shape, base)
}

#[test]
fn fillet_a_cone_cone_ridge_is_an_exact_torus() {
    let (shape, base) = bicone();
    let fillet = 2.0;
    let near = between_samples(rim(&shape, 20.0, 10.0));
    let filleted = fillet_edge(&shape, fillet, near).unwrap();
    let checked = validate(&filleted).unwrap();

    // Both cones slope at 45 degrees, so the two trim points are at the same
    // radius and the ball centre is on the ridge's height.
    let root = std::f64::consts::SQRT_2;
    let center = (20.0 - fillet * root, 10.0);
    let low = (center.0 + fillet / root, 10.0 - fillet / root);
    let high = (center.0 + fillet / root, 10.0 + fillet / root);
    let corner = (20.0, 10.0);
    let term = line_term(corner, low)
        + arc_term(center, fillet, -PI / 4.0, PI / 4.0)
        + line_term(high, corner);
    let removed = -2.0 * PI * term;
    assert_close(checked.volume, base - removed, "volume");

    let low_slant = ((low.0 - 10.0).powi(2) + low.1.powi(2)).sqrt();
    let high_slant = ((high.0 - 10.0).powi(2) + (20.0 - high.1).powi(2)).sqrt();
    let band = 2.0 * PI * fillet * (center.0 * PI / 2.0 + fillet * root);
    let area = PI * 100.0
        + PI * (10.0 + low.0) * low_slant
        + band
        + PI * (high.0 + 10.0) * high_slant
        + PI * 100.0;
    assert_close(checked.area, area, "area");
    assert_eq!(filleted.faces().len(), 5);
    assert_eq!(filleted.solids().len(), 1);
}

#[test]
fn chamfer_a_cone_cone_ridge_leaves_a_cylinder_band() {
    let (shape, base) = bicone();
    let d = 2.0;
    let near = between_samples(rim(&shape, 20.0, 10.0));
    let chamfered = chamfer_edge(&shape, d, near).unwrap();
    let checked = validate(&chamfered).unwrap();

    // Two equal distances on two mirrors of the same slope meet at one
    // radius, so the flat is a cylinder band rather than a cone.
    let root = std::f64::consts::SQRT_2;
    let low = (20.0 - d / root, 10.0 - d / root);
    let high = (20.0 - d / root, 10.0 + d / root);
    let section = 0.5 * (high.1 - low.1) * (20.0 - low.0);
    let centroid = (20.0 + low.0 + high.0) / 3.0;
    assert_close(
        checked.volume,
        base - 2.0 * PI * section * centroid,
        "volume",
    );

    let low_slant = ((low.0 - 10.0).powi(2) + low.1.powi(2)).sqrt();
    let high_slant = ((high.0 - 10.0).powi(2) + (20.0 - high.1).powi(2)).sqrt();
    let band = 2.0 * PI * low.0 * (high.1 - low.1);
    let area = PI * 100.0
        + PI * (10.0 + low.0) * low_slant
        + band
        + PI * (high.0 + 10.0) * high_slant
        + PI * 100.0;
    assert_close(checked.area, area, "area");
    assert_eq!(chamfered.faces().len(), 5);
    assert_eq!(chamfered.solids().len(), 1);
}
/// Build a revolved profile from `(radius, height)` corners. `arcs` gives one
/// point on the arc for the segment that starts at each corner.
fn revolved(corners: &[(f64, f64)], arcs: &[(usize, (f64, f64))]) -> Shape {
    let points: Vec<Vec3> = corners.iter().map(|&(r, z)| at(r, 0.0, z)).collect();
    let mut through: Vec<Option<Vec3>> = vec![None; corners.len()];
    for &(index, (r, z)) in arcs {
        through[index] = Some(at(r, 0.0, z));
    }
    make_revolve_profile(&points, &through, Vec3::ZERO, Vec3::Z, 360.0).unwrap()
}

/// A rim beside a sphere blends exactly, because the sphere is centred on the
/// rim's axis: the trim is one of its latitudes, so it still has a place in the
/// sphere's chart. The ball centre is where the offset sphere and the offset
/// plane (or cylinder) meet, and each trim is the point on the surface nearest
/// that centre. Every reference number below is OCCT 7.8.1 through FreeCAD
/// 1.1.4, which is the judge for this feature.
#[test]
fn blends_beside_a_sphere_match_occt() {
    // A rounded cap on a flat: a bottom plane to the equator, a sphere band up
    // to z = 6, and a top plane. Its volume is pi * (600 - 72).
    let angle = 0.5 * (6.0_f64).atan2(8.0);
    let dome = revolved(
        &[(0.0, 0.0), (10.0, 0.0), (8.0, 6.0), (0.0, 6.0)],
        &[(1, (10.0 * angle.cos(), 10.0 * angle.sin()))],
    );
    let bottom = between_samples(rim(&dome, 10.0, 0.0));
    let top = between_samples(rim(&dome, 8.0, 6.0));

    let filleted = fillet_edge(&dome, 1.0, bottom).unwrap();
    let checked = validate(&filleted).unwrap();
    assert_close(
        checked.volume,
        1643.195897947668,
        "dome bottom fillet volume",
    );
    assert_close(checked.area, 861.082252327539, "dome bottom fillet area");
    assert_eq!(filleted.faces().len(), 4);
    assert_eq!(filleted.solids().len(), 1);

    let chamfered = chamfer_edge(&dome, 1.0, bottom).unwrap();
    let checked = validate(&chamfered).unwrap();
    assert_close(
        checked.volume,
        1627.959544237606,
        "dome bottom chamfer volume",
    );
    assert_close(checked.area, 851.829635411372, "dome bottom chamfer area");
    assert_eq!(chamfered.faces().len(), 4);

    let filleted = fillet_edge(&dome, 1.0, top).unwrap();
    let checked = validate(&filleted).unwrap();
    assert_close(checked.volume, 1656.70901295671, "dome top fillet volume");
    assert_close(checked.area, 888.108498584089, "dome top fillet area");

    let chamfered = chamfer_edge(&dome, 1.0, top).unwrap();
    let checked = validate(&chamfered).unwrap();
    assert_close(checked.volume, 1637.874453527736, "dome top chamfer volume");
    assert_close(checked.area, 879.320826648246, "dome top chamfer area");

    // A ball on a narrow stem: radius 5 up to z = 10 - sqrt(39), a sphere of
    // radius 8 centred at z = 10 up to z = 15, then the top plane. The junction
    // is a concave rim, so its blends add material; the top rim is convex.
    let zj = 10.0 - 39.0_f64.sqrt();
    let rtop = 39.0_f64.sqrt();
    let mid = 0.5 * ((zj - 10.0).atan2(5.0) + 5.0_f64.atan2(rtop));
    let knob = revolved(
        &[(0.0, 0.0), (5.0, 0.0), (5.0, zj), (rtop, 15.0), (0.0, 15.0)],
        &[(2, (8.0 * mid.cos(), 10.0 + 8.0 * mid.sin()))],
    );
    let junction = between_samples(rim(&knob, 5.0, zj));
    let top = between_samples(rim(&knob, rtop, 15.0));

    let filleted = fillet_edge(&knob, 1.0, junction).unwrap();
    let checked = validate(&filleted).unwrap();
    assert_close(
        checked.volume,
        2170.815420987024,
        "knob junction fillet volume",
    );
    assert_close(checked.area, 882.553914950153, "knob junction fillet area");
    assert_eq!(filleted.faces().len(), 5);

    let chamfered = chamfer_edge(&knob, 1.0, junction).unwrap();
    let checked = validate(&chamfered).unwrap();
    assert_close(
        checked.volume,
        2181.754081446371,
        "knob junction chamfer volume",
    );
    assert_close(checked.area, 880.752155959963, "knob junction chamfer area");

    let filleted = fillet_edge(&knob, 1.0, top).unwrap();
    let checked = validate(&filleted).unwrap();
    assert_close(checked.volume, 2168.430011321482, "knob top fillet volume");
    assert_close(checked.area, 881.307381090776, "knob top fillet area");

    let chamfered = chamfer_edge(&knob, 1.0, top).unwrap();
    let checked = validate(&chamfered).unwrap();
    assert_close(checked.volume, 2153.79239466639, "knob top chamfer volume");
    assert_close(checked.area, 874.313285707114, "knob top chamfer area");
}

/// A rim beside a torus blends the same way when the torus is coaxial with the
/// rim: the meridian profile is a circle, the ball centre is where the offset
/// circle meets the other offset profile, and the trim is the radial point on
/// the tube. A chamfer takes its distance as a chord along the tube, which is
/// what OCCT's builder does; a flat distance past the tube's far side is
/// refused, and OCCT refuses it too.
#[test]
fn blends_beside_a_torus_match_occt() {
    // A pad: floor to r = 12, then a quarter torus of tube radius 2 (major 10)
    // up to r = 10 at z = 2, then the top plane.
    let root = std::f64::consts::SQRT_2;
    let pad = revolved(
        &[(0.0, 0.0), (12.0, 0.0), (10.0, 2.0), (0.0, 2.0)],
        &[(1, (10.0 + root, root))],
    );
    let near = between_samples(rim(&pad, 12.0, 0.0));

    let filleted = fillet_edge(&pad, 0.5, near).unwrap();
    let checked = validate(&filleted).unwrap();
    assert_close(checked.volume, 835.961706396614, "torus pad fillet volume");
    assert_close(checked.area, 965.508918289659, "torus pad fillet area");
    assert_eq!(filleted.faces().len(), 4);

    let chamfered = chamfer_edge(&pad, 0.5, near).unwrap();
    let checked = validate(&chamfered).unwrap();
    assert_close(checked.volume, 832.867307758314, "torus pad chamfer volume");
    assert_close(checked.area, 963.129911396161, "torus pad chamfer area");

    let chamfered = chamfer_edge(&pad, 1.0, near).unwrap();
    let checked = validate(&chamfered).unwrap();
    assert_close(
        checked.volume,
        804.055449231790,
        "torus pad wide chamfer volume",
    );
    assert_close(
        checked.area,
        928.678050626756,
        "torus pad wide chamfer area",
    );

    // A radius of 1 would reach the far side of the tube (v = 90 degrees), so
    // there is no strip left to keep. OCCT's `makeFillet` fails this call as
    // well.
    let Err(error) = fillet_edge(&pad, 1.0, near) else {
        panic!("a fillet that eats the whole tube must be refused");
    };
    assert!(error.to_string().contains("circular blend"), "{error}");

    // A shaft with a torus groove: r = 10 to z = 4, a cone in to the groove
    // rim, a torus of tube radius 2 (major 8) across the top, then r = 8 -/+
    // sqrt(2) up to z = 8. Both groove rims are concave, so their blends add
    // material.
    let r1 = 8.0 + root;
    let r2 = 8.0 - root;
    let z1 = 4.0 + root;
    let groove = revolved(
        &[
            (0.0, 0.0),
            (10.0, 0.0),
            (10.0, 4.0),
            (r1, z1),
            (r2, z1),
            (r2, 8.0),
            (0.0, 8.0),
        ],
        &[(3, (8.0, 6.0))],
    );
    let lower = between_samples(rim(&groove, r1, z1));
    let upper = between_samples(rim(&groove, r2, z1));

    let filleted = fillet_edge(&groove, 1.0, lower).unwrap();
    let checked = validate(&filleted).unwrap();
    assert_close(
        checked.volume,
        2084.827362119743,
        "torus groove lower fillet volume",
    );
    assert_close(
        checked.area,
        1059.485290050953,
        "torus groove lower fillet area",
    );
    assert_eq!(filleted.faces().len(), 7);

    let chamfered = chamfer_edge(&groove, 1.0, lower).unwrap();
    let checked = validate(&chamfered).unwrap();
    assert_close(
        checked.volume,
        2065.237718701983,
        "torus groove lower chamfer volume",
    );
    assert_close(
        checked.area,
        1051.823814229101,
        "torus groove lower chamfer area",
    );

    let filleted = fillet_edge(&groove, 1.0, upper).unwrap();
    let checked = validate(&filleted).unwrap();
    assert_close(
        checked.volume,
        2103.988365621333,
        "torus groove upper fillet volume",
    );
    assert_close(
        checked.area,
        1012.926089413928,
        "torus groove upper fillet area",
    );

    let chamfered = chamfer_edge(&groove, 1.0, upper).unwrap();
    let checked = validate(&chamfered).unwrap();
    assert_close(
        checked.volume,
        2101.857874776665,
        "torus groove upper chamfer volume",
    );
    assert_close(
        checked.area,
        1017.955668468269,
        "torus groove upper chamfer area",
    );
}

/// A groove chamfer may be wide enough that its trim on the torus passes the
/// top of the tube (v > 90 degrees) while still leaving part of the torus face
/// (its far side is v = 135 degrees). That is still one exact cone band: the
/// trim is the chord point on the meridian circle, past the top but inside the
/// face. OCCT 7.8.1 builds the same solid with a B-spline face; volume and
/// area agree to a few parts in `1e9`.
#[test]
fn a_torus_trim_past_the_tube_top_is_still_exact() {
    let groove = revolved(
        &[
            (0.0, 0.0),
            (19.752_938_981_021_547, 0.0),
            (19.752_938_981_021_547, 9.420_937_939_979_869),
            (17.073_343_222_302_107, 10.732_858_078_029_64),
            (14.449_502_946_202_564, 10.732_858_078_029_64),
            (14.449_502_946_202_564, 18.551_370_937_099_69),
            (0.0, 18.551_370_937_099_69),
        ],
        &[(3, (15.761_423_084_252_336, 11.276_273_191_960_238))],
    );
    // Tube radius 1.8553, so a 1.68 chord turns 53.8 degrees: the rim sits at
    // 45 degrees and the trim at 98.8.
    let near = between_samples(rim(&groove, 17.073_343_222_302_107, 10.732_858_078_029_64));
    let chamfered = chamfer_edge(&groove, 1.68, near).unwrap();
    let checked = validate(&chamfered).unwrap();
    assert_close(
        checked.volume,
        18_129.153_607_749_16,
        "torus trim past the top volume",
    );
    assert_close(
        checked.area,
        4_386.291_973_689_988_5,
        "torus trim past the top area",
    );
    assert_eq!(chamfered.faces().len(), 7);
}

/// A base plate with a central boss, drilled by a polar pattern of six holes.
/// The cut splits the boss cylinder's seam line at z = 9 into two pieces, a
/// 1 mm piece from the base rim and the rest up to the top. The blend at the
/// boss base must treat both seam pieces as the chart cut, not as a boundary
/// of the lateral face, and shorten the seam chain past the junction.
fn six_hole_boss() -> Shape {
    let plate = make_cylinder(35.0, 8.0, Vec3::ZERO, Vec3::Z).unwrap();
    let boss = make_cylinder(15.0, 14.0, at(0.0, 0.0, 8.0), Vec3::Z).unwrap();
    let body = boolean(BooleanOp::Fuse, &plate, &[boss]).unwrap();
    let mut holes = Vec::new();
    for step in 0..6 {
        let angle = PI * step as f64 / 3.0;
        holes.push(
            make_cylinder(
                3.3,
                10.0,
                at(27.0 * angle.cos(), 27.0 * angle.sin(), -1.0),
                Vec3::Z,
            )
            .unwrap(),
        );
    }
    boolean(BooleanOp::Cut, &body, &holes).unwrap()
}

#[test]
fn a_fillet_at_a_boss_base_passes_a_split_seam() {
    let drilled = six_hole_boss();
    // The seam of the boss cylinder really is in two pieces.
    let seam_pieces = drilled
        .edges()
        .iter()
        .filter(|edge| {
            matches!(&edge.curve, EdgeCurve::Line(_))
                && (drilled.vertex(edge.start).point.x - 15.0).abs() < 1e-9
                && drilled.vertex(edge.start).point.y.abs() < 1e-9
                && (drilled.vertex(edge.end).point.x - 15.0).abs() < 1e-9
                && drilled.vertex(edge.end).point.y.abs() < 1e-9
        })
        .count();
    assert_eq!(seam_pieces, 2);

    let filleted = fillet_edge(&drilled, 3.0, at(-15.0, 0.0, 8.0)).unwrap();
    let checked = validate(&filleted).unwrap();
    // Plate and boss, less six holes, plus the square-minus-quarter-disc ring
    // the concave fillet adds at the boss base.
    let base = PI * 35.0 * 35.0 * 8.0 + PI * 15.0 * 15.0 * 14.0;
    let holes = 6.0 * PI * 3.3 * 3.3 * 8.0;
    let r: f64 = 3.0;
    let ring = r * r * (15.0 + r / 2.0) - (PI * r * r / 4.0) * (15.0 + r - 4.0 * r / (3.0 * PI));
    assert_close(
        checked.volume,
        base - holes + 2.0 * PI * ring,
        "split seam fillet volume",
    );
    assert_eq!(filleted.solids().len(), 1);
}

#[test]
fn a_chamfer_at_a_boss_base_passes_a_split_seam() {
    let drilled = six_hole_boss();
    let chamfered = chamfer_edge(&drilled, 3.0, at(-15.0, 0.0, 8.0)).unwrap();
    let checked = validate(&chamfered).unwrap();
    let base = PI * 35.0 * 35.0 * 8.0 + PI * 15.0 * 15.0 * 14.0;
    let holes = 6.0 * PI * 3.3 * 3.3 * 8.0;
    let d: f64 = 3.0;
    // Triangular section with legs d, centroid at radius 15 + d/3.
    let ring = 2.0 * PI * (15.0 + d / 3.0) * (d * d / 2.0);
    assert_close(
        checked.volume,
        base - holes + ring,
        "split seam chamfer volume",
    );
    assert_eq!(chamfered.solids().len(), 1);
}
