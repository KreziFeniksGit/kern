//! OCCT writes the surface of a revolved arc as `SURFACE_OF_REVOLUTION`, not
//! as a torus, even when the profile is a circular arc about a parallel axis
//! and the surface is a torus patch. The reader turns it into the torus it is;
//! these files pin the exact volume and area, and the face sense for a profile
//! whose frame winds the other way.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::f64::consts::PI;

const SPOOL: &str = include_str!("data/revolved_spool.step");
const SPOOL_FLIPPED: &str = include_str!("data/revolved_spool_flipped.step");

/// Radius of the profile arc.
const ARC: f64 = 7.25;
/// Distance from the arc's centre to the chord where it meets radius 10.
const CHORD: f64 = 5.25;
/// Distance from the arc's centre to the axis.
const OFFSET: f64 = 4.75;
/// Height of the spool.
const HEIGHT: f64 = 10.0;
/// Radius of the two flat caps.
const CAP: f64 = 10.0;

/// The solid is a cylinder of radius 10 and height 10 plus the bulge the arc
/// sweeps: Pappus gives `2 pi` times the first moment of the circular segment
/// about the axis.
fn spool_volume() -> f64 {
    let half = (ARC * ARC - CHORD * CHORD).sqrt();
    let first = 2.0 / 3.0 * half * half * half;
    let area = ARC * ARC * (CHORD / ARC).acos() - CHORD * half;
    PI * CAP * CAP * HEIGHT + 2.0 * PI * (first + OFFSET * area)
}

/// The same for area: caps, plus `2 pi` times the first moment of the arc's
/// length about the axis (`x ds`, with `ds = ARC d(v)`).
fn spool_area() -> f64 {
    let half_angle = (CHORD / ARC).acos();
    let half = (ARC * ARC - CHORD * CHORD).sqrt();
    2.0 * PI * CAP * CAP + 2.0 * PI * ARC * (OFFSET * 2.0 * half_angle + 2.0 * half)
}

fn close(got: f64, want: f64) -> bool {
    (got - want).abs() <= 1e-9 * want.abs().max(1.0)
}

#[test]
fn a_revolved_arc_reads_as_the_torus_it_is() {
    let shape = kern_step::read(SPOOL).unwrap();
    let mass = kern_topo::measure(&shape).unwrap();
    assert!(
        close(mass.volume, spool_volume()),
        "volume {}, expected {}",
        mass.volume,
        spool_volume()
    );
    assert!(
        close(mass.area, spool_area()),
        "area {}, expected {}",
        mass.area,
        spool_area()
    );
}

#[test]
fn a_profile_whose_frame_winds_the_other_way_keeps_its_face_sense() {
    // The same file with the profile circle's axis flipped: the same surface,
    // but its chart's normal is now opposite to the torus's. The face's
    // `same_sense` has to be inverted with it, or the solid comes out inside
    // out.
    let shape = kern_step::read(SPOOL_FLIPPED).unwrap();
    let mass = kern_topo::measure(&shape).unwrap();
    assert!(mass.volume > 0.0, "volume {}", mass.volume);
    assert!(
        close(mass.volume, spool_volume()),
        "volume {}, expected {}",
        mass.volume,
        spool_volume()
    );
}
