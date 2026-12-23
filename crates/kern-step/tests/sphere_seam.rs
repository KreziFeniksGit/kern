//! A sphere face cut by a box is the sphere minus a corner patch, but its
//! boundary loop alone bounds the small patch. The writer adds the seam OCCT's
//! reader uses to pick the kept side; without it the file reads back as the
//! removed octant instead of the 7/8 ball.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{BooleanOp, boolean, make_box, make_sphere, measure};

fn cut_sphere() -> kern_topo::Shape {
    let sphere = make_sphere(5.0, Vec3::new(1.0, 2.0, 3.0)).unwrap();
    let tool = make_box(Vec3::new(5.0, 5.0, 5.0), Vec3::new(1.0, 2.0, 3.0)).unwrap();
    boolean(BooleanOp::Cut, &sphere, &[tool]).unwrap()
}

fn seven_eighths() -> f64 {
    7.0 / 8.0 * 4.0 / 3.0 * PI * 125.0
}

#[test]
fn a_cut_sphere_reads_back_as_the_kept_side() {
    let shape = cut_sphere();
    assert!((measure(&shape).unwrap().volume - seven_eighths()).abs() < 1e-9);

    let text = kern_step::write(&shape).unwrap();
    let back = kern_step::read(&text).unwrap();
    let volume = measure(&back).unwrap().volume;
    assert!(
        (volume - seven_eighths()).abs() < 1e-9,
        "read back as {volume}, expected {}",
        seven_eighths()
    );
}

#[test]
fn writing_a_read_back_cut_sphere_does_not_add_a_second_seam() {
    let text = kern_step::write(&cut_sphere()).unwrap();
    let back = kern_step::read(&text).unwrap();
    let again = kern_step::read(&kern_step::write(&back).unwrap()).unwrap();
    let volume = measure(&again).unwrap().volume;
    assert!(
        (volume - seven_eighths()).abs() < 1e-9,
        "read back as {volume}"
    );
}
