//! Mass properties of a sphere face bounded by a loop that winds once about a
//! chart pole, and of the common, cut and fuse of two spheres.
//!
//! A loop on a sphere need not be a latitude circle. The lens circle of two
//! spheres, tilted away from the chart's own axis, still winds once about one
//! pole of each cap. The boundary integral `oint G dv` misses the chart period
//! `int A(v) dv` along the seam from the loop to that pole, so before the fix
//! `kern measure` returned the thin band the chart polygon shows: the s1_0077
//! lens measured 1155.6785847 instead of 1177.6583217, while the same lens
//! written to STEP and read back by OCCT measured correctly.
//!
//! The fix adds the period `k int A(v) dv` to a winding loop (`k` is its whole
//! turn) and stores the seam-closed region on the face, so validate, render and
//! mesh see the cap rather than the band. The cap decomposition below is the
//! independent closed form: two spherical caps sharing the radical plane. Every
//! expected number is integrated from that geometry, not copied from the
//! kernel. The two orientations of the same wire, both chart poles, and many
//! random rotations all have to agree with it.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::{PI, TAU};

use kern_math::{Frame, Vec3};
use kern_topo::{
    BooleanOp, FaceDomain, FaceSurface, Shape, ShapeError, boolean, face_triangles, make_cylinder,
    make_sphere, mass_properties, measure, validate,
};

const RA: f64 = 5.0;
const RB: f64 = 7.0;
const D: f64 = 6.0;

/// The tilted axis used throughout: 3-4-5, so the rotated tensors have simple
/// exact components.
const CHAT: Vec3 = Vec3 {
    x: 0.6,
    y: 0.0,
    z: 0.8,
};

/// Volume, area, centre and inertia of a lens about its own axis.
#[derive(Debug, Clone, Copy)]
struct Reference {
    volume: f64,
    area: f64,
    /// Centre of mass along the axis from the first sphere's centre.
    center: f64,
    /// Inertia about a diameter perpendicular to the axis.
    iperp: f64,
    /// Inertia about the axis.
    iaxis: f64,
}

/// Volume, first moment about the sphere centre, `int rho^2` and `int z^2` of a
/// cap of radius `r` and height `k` sitting on the +z pole.
fn cap(r: f64, k: f64) -> (f64, f64, f64, f64) {
    let low = r - k;
    let high = r;
    let volume = PI * (r * r * (high - low) - (high.powi(3) - low.powi(3)) / 3.0);
    let first = PI * (r * r * (high * high - low * low) / 2.0 - (high.powi(4) - low.powi(4)) / 4.0);
    let izz = 0.5
        * PI
        * (r.powi(4) * (high - low) - 2.0 * r * r * (high.powi(3) - low.powi(3)) / 3.0
            + (high.powi(5) - low.powi(5)) / 5.0);
    let z2 = PI * (r * r * (high.powi(3) - low.powi(3)) / 3.0 - (high.powi(5) - low.powi(5)) / 5.0);
    (volume, first, izz, z2)
}

/// The common of two spheres: the cap of the first above the radical plane and
/// the mirror cap of the second below it. The second moment integrals are about
/// the first sphere's centre; `sxx` is `int x^2` (equal to `int y^2`) and `szz`
/// is `int z^2`.
fn lens_reference(ra: f64, rb: f64, d: f64) -> (Reference, f64, f64) {
    let ha = (d * d + ra * ra - rb * rb) / (2.0 * d);
    let ka = ra - ha;
    let kb = rb - (d - ha);
    assert!(ka > 0.0 && kb > 0.0, "the spheres must cross in a lens");

    let (va, ma, izza, za2) = cap(ra, ka);
    let (vb, mb_top, izzb, zb2_top) = cap(rb, kb);
    // The second cap sits on the other side of the first centre: its local z is
    // negative, so its first moment is mirrored, while `int w^2` is not.
    let mb = -mb_top;
    let zb2 = d * d * vb + 2.0 * d * mb + zb2_top;

    let volume = va + vb;
    let mz = ma + mb + d * vb;
    let center = mz / volume;
    let sxx = 0.5 * (izza + izzb);
    let szz = za2 + zb2;
    let iperp = sxx + szz - volume * center * center;
    let iaxis = izza + izzb;
    let area = 2.0 * PI * ra * ka + 2.0 * PI * rb * kb;
    (
        Reference {
            volume,
            area,
            center,
            iperp,
            iaxis,
        },
        sxx,
        szz,
    )
}

/// The first sphere less the lens: the full ball, less the first cap, plus the
/// second cap as the new wall.
fn cut_reference(ra: f64, rb: f64, d: f64) -> Reference {
    let (lens, sxx, szz) = lens_reference(ra, rb, d);
    let ball_volume = 4.0 / 3.0 * PI * ra.powi(3);
    let ball_second = ball_volume * ra * ra / 5.0;
    let volume = ball_volume - lens.volume;
    let center = -lens.center * lens.volume / volume;
    let second_xx = ball_second - sxx;
    let second_zz = ball_second - szz;
    let iperp = second_xx + second_zz - volume * center * center;
    let iaxis = 2.0 * second_xx;
    let cap_a = lens_cap_height(ra, rb, d);
    let cap_b = lens_cap_height(rb, ra, d);
    Reference {
        volume,
        // The first ball loses its cap; the second ball's cap becomes the wall.
        area: 4.0 * PI * ra * ra - 2.0 * PI * ra * cap_a + 2.0 * PI * rb * cap_b,
        center,
        iperp,
        iaxis,
    }
}

/// The two balls less the lens: only their outer caps remain.
fn fuse_reference(ra: f64, rb: f64, d: f64) -> Reference {
    let (lens, sxx, szz) = lens_reference(ra, rb, d);
    let ball_a = 4.0 / 3.0 * PI * ra.powi(3);
    let ball_b = 4.0 / 3.0 * PI * rb.powi(3);
    let second_a = ball_a * ra * ra / 5.0;
    let second_b = ball_b * rb * rb / 5.0;
    let volume = ball_a + ball_b - lens.volume;
    let first = ball_b * d - lens.center * lens.volume;
    let center = first / volume;
    let second_xx = second_a + second_b - sxx;
    // The second ball is centred at `d`, so its `int z^2` gains `d^2 V`.
    let second_zz = second_a + second_b + ball_b * d * d - szz;
    let iperp = second_xx + second_zz - volume * center * center;
    let iaxis = 2.0 * second_xx;
    Reference {
        volume,
        area: 4.0 * PI * (ra * ra + rb * rb) - lens.area,
        center,
        iperp,
        iaxis,
    }
}

/// Height of the cap of the `r` sphere that the lens keeps, with the other
/// sphere at distance `d`.
fn lens_cap_height(r: f64, other: f64, d: f64) -> f64 {
    let h = (d * d + r * r - other * other) / (2.0 * d);
    r - h
}

/// The inertia tensor of an axisymmetric solid with the given diagonal pair,
/// about the unit `axis`, ordered as `kern` reports it.
fn tensor(iperp: f64, iaxis: f64, axis: Vec3) -> [f64; 6] {
    let [x, y, z] = [axis.x, axis.y, axis.z];
    let delta = iaxis - iperp;
    [
        iperp + delta * x * x,
        iperp + delta * y * y,
        iperp + delta * z * z,
        delta * x * y,
        delta * x * z,
        delta * y * z,
    ]
}

fn assert_close(got: f64, want: f64, tolerance: f64, what: &str) {
    assert!(
        (got - want).abs() <= tolerance,
        "{what}: {got} but expected {want}"
    );
}

fn assert_reference(measured: &kern_topo::MassProperties, want: &Reference, axis: Vec3) {
    let scale = want.volume.max(1.0);
    assert_close(measured.volume, want.volume, 1e-9 * scale, "volume");
    assert_close(measured.area, want.area, 1e-9 * scale, "area");
    let center = axis * want.center;
    assert_close(measured.center.x, center.x, 1e-9 * scale, "centre x");
    assert_close(measured.center.y, center.y, 1e-9 * scale, "centre y");
    assert_close(measured.center.z, center.z, 1e-9 * scale, "centre z");
    let expected = tensor(want.iperp, want.iaxis, axis);
    for (index, value) in expected.iter().enumerate() {
        assert_close(
            measured.inertia[index],
            *value,
            1e-9 * want.iperp.abs().max(1.0),
            "inertia",
        );
    }
}

fn common(a: Vec3, b: Vec3) -> Shape {
    let first = make_sphere(RA, a).unwrap();
    let second = make_sphere(RB, b).unwrap();
    boolean(BooleanOp::Common, &first, &[second]).unwrap()
}

#[test]
fn the_coaxial_lens_matches_the_two_cap_integral() {
    let shape = common(Vec3::ZERO, Vec3::new(0.0, 0.0, D));
    let measured = measure(&shape).unwrap();
    let (want, _, _) = lens_reference(RA, RB, D);
    assert_reference(&measured, &want, Vec3::Z);

    // The same numbers in closed form for this pair: 84 pi of volume, 68 pi of
    // area, radius ratio 5/7 and cap heights 4 and 2.
    assert_close(measured.volume, 84.0 * PI, 1e-9, "84 pi");
    assert_close(measured.area, 68.0 * PI, 1e-9, "68 pi");
    assert_close(measured.center.z, 38.0 / 21.0, 1e-12, "38/21");
}

#[test]
fn the_tilted_lens_rotates_that_integral() {
    let axis = CHAT;
    let shape = common(Vec3::ZERO, axis * D);
    let measured = measure(&shape).unwrap();
    let (want, _, _) = lens_reference(RA, RB, D);
    assert_reference(&measured, &want, axis);
}

#[test]
fn the_mirrored_axis_uses_the_other_chart_pole() {
    // A and B swapped along the axis puts the material on the south chart pole
    // of the first cap instead of the north one. The turn and the wire's sense
    // both flip, so the seam has to be added with the same sign.
    let axis = CHAT * -1.0;
    let shape = common(Vec3::ZERO, axis * D);
    let measured = measure(&shape).unwrap();
    let (want, _, _) = lens_reference(RA, RB, D);
    assert_reference(&measured, &want, axis);
}

#[test]
fn swapping_the_operands_keeps_the_same_lens() {
    // The common is symmetric; the second build hands the two caps the opposite
    // wire direction (both loop orientations).
    let first = make_sphere(RA, Vec3::ZERO).unwrap();
    let second = make_sphere(RB, CHAT * D).unwrap();
    let forward = boolean(BooleanOp::Common, &first, std::slice::from_ref(&second)).unwrap();
    let backward = boolean(BooleanOp::Common, &second, &[first]).unwrap();
    let one = measure(&forward).unwrap();
    let two = measure(&backward).unwrap();
    let (want, _, _) = lens_reference(RA, RB, D);
    assert_reference(&one, &want, CHAT);
    assert_reference(&two, &want, CHAT);
    // The two builds trace the same circle from opposite sides, so their
    // internal quadrature differs in the last digits, not in the geometry.
    assert_close(two.volume, one.volume, 1e-9 * one.volume, "volume");
    assert_close(two.area, one.area, 1e-9 * one.area, "area");
}

#[test]
fn a_circle_that_does_not_encline_a_chart_pole_still_uses_the_raw_integral() {
    // The radical plane is x = 0.1, so both caps sit on the equator of their
    // sphere's chart and neither encloses a chart pole. This is the old path
    // and it must keep its exact answer: 6517 pi / 60 of volume, 78.4 pi of
    // area.
    let axis = Vec3::X;
    let shape = common(Vec3::ZERO, axis * 5.0);
    let measured = measure(&shape).unwrap();
    let (want, _, _) = lens_reference(RA, RB, 5.0);
    assert_reference(&measured, &want, axis);
    assert_close(
        measured.volume,
        6517.0 * PI / 60.0,
        1e-9 * 6517.0 * PI / 60.0,
        "6517 pi/60",
    );
    assert_close(measured.area, 78.4 * PI, 1e-9 * 78.4 * PI, "78.4 pi");
}

#[test]
fn the_cut_and_fuse_of_the_same_pair_match_their_cap_differences() {
    let first = make_sphere(RA, Vec3::ZERO).unwrap();
    let second = make_sphere(RB, CHAT * D).unwrap();
    let cut = boolean(BooleanOp::Cut, &first, std::slice::from_ref(&second)).unwrap();
    let fuse = boolean(BooleanOp::Fuse, &first, &[second]).unwrap();

    let cut_want = cut_reference(RA, RB, D);
    assert_reference(&measure(&cut).unwrap(), &cut_want, CHAT);
    assert_close(cut_want.volume, 248.0 * PI / 3.0, 1e-9, "cut volume");
    assert_close(cut_want.area, 88.0 * PI, 1e-9, "cut area");
    assert_close(cut_want.center, -57.0 / 31.0, 1e-12, "cut centre");

    let fuse_want = fuse_reference(RA, RB, D);
    assert_reference(&measure(&fuse).unwrap(), &fuse_want, CHAT);
    assert_close(fuse_want.volume, 540.0 * PI, 1e-9, "fuse volume");
    assert_close(fuse_want.area, 228.0 * PI, 1e-9, "fuse area");
    assert_close(fuse_want.center, 4.8, 1e-12, "fuse centre");
}

#[test]
fn the_lens_is_the_same_in_every_orientation() {
    let (want, _, _) = lens_reference(RA, RB, D);
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((seed >> 11) as f64) / ((1_u64 << 53) as f64)
    };
    let mut axes = vec![Vec3::Z, Vec3::X, CHAT, CHAT * -1.0];
    while axes.len() < 20 {
        let x = 2.0 * next() - 1.0;
        let y = 2.0 * next() - 1.0;
        let z = 2.0 * next() - 1.0;
        let length = (x * x + y * y + z * z).sqrt();
        if length > 0.1 && length <= 1.0 {
            axes.push(Vec3::new(x / length, y / length, z / length));
        }
    }
    for axis in axes {
        let shape = common(Vec3::ZERO, axis * D);
        assert_reference(&measure(&shape).unwrap(), &want, axis);
    }
}

#[test]
fn every_consumer_sees_the_seam_closed_cap() {
    // The face stores the seam as part of its trimmed region. validate sums the
    // same integral `measure` reports, and the triangulator used by render and
    // mesh has to find a non-empty cap, not the thin chart band.
    let shape = common(Vec3::ZERO, CHAT * D);
    let measured = measure(&shape).unwrap();
    let checked = validate(&shape).unwrap();
    assert_close(checked.volume, measured.volume, 1e-12, "validate volume");
    assert_close(checked.area, measured.area, 1e-12, "validate area");

    let mut sphere_faces = 0;
    for (index, face) in shape.faces().iter().enumerate() {
        if !matches!(face.surface, FaceSurface::Sphere(_)) {
            continue;
        }
        sphere_faces += 1;
        let FaceDomain::Trimmed { loops } = &face.domain else {
            panic!("a lens cap is not a trimmed region: {:?}", face.domain);
        };
        assert_eq!(loops.len(), 1, "one cap boundary per face");
        assert!(loops[0].len() > 3, "the stored cap is degenerate");
        let triangles = face_triangles(&shape, index).expect("the cap triangulates");
        assert!(!triangles.is_empty(), "the cap has no triangles");
    }
    assert_eq!(sphere_faces, 2, "the lens has two spherical faces");
}

#[test]
fn the_same_integral_is_the_closed_form_for_the_finding() {
    // The s1_0077 lens: r 8.337 at the origin, r 11.189 at (-4.5, 8, -3).
    let ra = 8.337;
    let rb = 11.189;
    let center_b = Vec3::new(-4.5, 8.0, -3.0);
    let d = center_b.norm();
    let axis = center_b * (1.0 / d);
    let first = make_sphere(ra, Vec3::ZERO).unwrap();
    let second = make_sphere(rb, center_b).unwrap();
    let shape = boolean(BooleanOp::Common, &first, &[second]).unwrap();
    let measured = measure(&shape).unwrap();
    let (want, _, _) = lens_reference(ra, rb, d);
    assert_reference(&measured, &want, axis);
    assert_close(
        measured.volume,
        1177.6583217025764,
        1e-9 * 1177.6583217025764,
        "s1_0077 volume",
    );
    assert_close(
        measured.area,
        579.2992713108678,
        1e-9 * 579.2992713108678,
        "s1_0077 area",
    );
}

#[test]
fn a_sphere_face_with_two_winding_loops_builds_the_band() {
    // A wide tilted bore through the centre of the ball leaves the spherical
    // zone between the two winding boundary loops: sphere radius 5 cut by a
    // radius-4 cylinder along the 3-4-5 axis. The zone spans axis coordinates
    // -3..3, so its exact volume is integral pi(25 - t^2 - 16) dt over that
    // span = 36*pi and its area is the sphere zone 60*pi plus the cylinder
    // side 48*pi = 108*pi. The band used to be refused; it is now built from
    // the two winding loops and must match the closed form.
    let ball = make_sphere(5.0, Vec3::ZERO).unwrap();
    let bore = make_cylinder(
        4.0,
        20.0,
        Vec3::new(-6.0, 0.0, -8.0),
        Vec3::new(0.6, 0.0, 0.8),
    )
    .unwrap();
    let cut = boolean(BooleanOp::Cut, &ball, &[bore]).unwrap();
    validate(&cut).unwrap();
    assert_eq!(cut.solid_count(), 1);
    let measured = measure(&cut).unwrap();
    assert!((measured.volume - 36.0 * PI).abs() <= 1e-9 * 36.0 * PI);
    assert!((measured.area - 108.0 * PI).abs() <= 1e-9 * 108.0 * PI);
}

#[test]
fn the_mass_integral_itself_refuses_a_winding_cylinder() {
    // Cylinder, cone and torus faces share `boundary_moment` with the sphere,
    // but they have no chart period term. A bare winding loop on one is refused
    // rather than integrated as the thin band. Build a cylinder's side with one
    // closed circle at constant height (a zero-area wire) and no seam edge.
    let cylinder = make_cylinder(3.0, 10.0, Vec3::ZERO, Vec3::Z)
        .unwrap()
        .faces()
        .iter()
        .find_map(|face| match &face.surface {
            FaceSurface::Cylinder(cylinder) => Some(*cylinder),
            _ => None,
        })
        .expect("a cylinder has a side face");
    let mut builder = kern_topo::ShapeBuilder::new();
    let edge = builder
        .circle_edge(Frame::new(Vec3::new(0.0, 0.0, 5.0), Vec3::Z).unwrap(), 3.0)
        .unwrap();
    let face = builder.add_face(
        FaceSurface::Cylinder(cylinder),
        FaceDomain::Trimmed {
            loops: vec![vec![(0.0, 5.0), (TAU, 5.0)]],
        },
        true,
        vec![kern_topo::Wire {
            outer: true,
            kind: kern_topo::WireKind::Edges(vec![kern_topo::OrientedEdge {
                edge,
                forward: true,
            }]),
        }],
    );
    builder.add_solid(
        kern_topo::Shell { faces: vec![face] },
        kern_topo::SolidClass::General,
    );
    let shape = builder.finish();
    match mass_properties(&shape) {
        Err(ShapeError::UnsupportedSolid) => {}
        other => panic!("expected UnsupportedSolid, got {:?}", other.is_ok()),
    }
}
