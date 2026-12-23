//! A boolean part is the same part at every size.
//!
//! Ten recipes that cover the common cuts and fuses are built at 0.001x,
//! 0.01x, 1x, 100x and 10000x. The volume has to scale by exactly the cube of
//! the factor and the area by its square, to `1e-9` relative. The 3 m plate
//! with a hole used to be refused because the chart-area threshold in
//! `emit_faces` was `1e-12` of the square of the model diagonal squared again,
//! an absolute length that outgrew a real hole band.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{BooleanOp, Shape, boolean, make_box, make_cylinder, make_prism, measure};

const SCALES: [f64; 5] = [0.001, 0.01, 1.0, 100.0, 10000.0];

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn plate(size: (f64, f64, f64), centre: (f64, f64)) -> Shape {
    let (w, d, t) = size;
    make_box(at(w, d, t), at(centre.0 - 0.5 * w, centre.1 - 0.5 * d, 0.0)).unwrap()
}

fn hole(x: f64, y: f64, radius: f64, height: f64, z: f64) -> Shape {
    make_cylinder(radius, height, at(x, y, z), Vec3::Z).unwrap()
}

/// One part, all lengths multiplied by `s`.
fn part(index: usize, s: f64) -> Shape {
    let m = |v: f64| v * s;
    match index {
        0 => {
            // Plate with four through holes.
            let base = plate((m(100.0), m(80.0), m(10.0)), (0.0, 0.0));
            let tools: Vec<Shape> = [(-20.0, -15.0), (20.0, -15.0), (-20.0, 15.0), (20.0, 15.0)]
                .iter()
                .map(|&(x, y)| hole(m(x), m(y), m(5.0), m(14.0), m(-2.0)))
                .collect();
            boolean(BooleanOp::Cut, &base, &tools).unwrap()
        }
        1 => {
            // Plate, a boss fused on top, a bore through both.
            let base = plate((m(100.0), m(80.0), m(10.0)), (0.0, 0.0));
            let boss = hole(0.0, 0.0, m(10.0), m(15.0), m(10.0));
            let body = boolean(BooleanOp::Fuse, &base, &[boss]).unwrap();
            let bore = hole(0.0, 0.0, m(4.0), m(30.0), m(-2.0));
            boolean(BooleanOp::Cut, &body, &[bore]).unwrap()
        }
        2 => {
            // Plate with a rectangular slot cut through.
            let base = plate((m(120.0), m(100.0), m(8.0)), (0.0, 0.0));
            let slot = make_prism(
                &[
                    at(m(-30.0), m(-6.0), m(-2.0)),
                    at(m(30.0), m(-6.0), m(-2.0)),
                    at(m(30.0), m(6.0), m(-2.0)),
                    at(m(-30.0), m(6.0), m(-2.0)),
                ],
                at(0.0, 0.0, m(12.0)),
            )
            .unwrap();
            boolean(BooleanOp::Cut, &base, &[slot]).unwrap()
        }
        3 => {
            // Plate with a counterbore over a through hole.
            let base = plate((m(100.0), m(80.0), m(10.0)), (0.0, 0.0));
            let through = hole(0.0, 0.0, m(3.0), m(14.0), m(-2.0));
            let counter = hole(0.0, 0.0, m(6.0), m(5.0), m(6.0));
            boolean(BooleanOp::Cut, &base, &[through, counter]).unwrap()
        }
        4 => {
            // Two overlapping blocks fused.
            let one = make_box(at(m(40.0), m(40.0), m(40.0)), at(0.0, 0.0, 0.0)).unwrap();
            let two =
                make_box(at(m(40.0), m(40.0), m(40.0)), at(m(20.0), m(20.0), m(20.0))).unwrap();
            boolean(BooleanOp::Fuse, &one, &[two]).unwrap()
        }
        5 => {
            // A block cut by a smaller block through its middle.
            let base = make_box(
                at(m(60.0), m(60.0), m(60.0)),
                at(m(-30.0), m(-30.0), m(-30.0)),
            )
            .unwrap();
            let tool = make_box(
                at(m(20.0), m(80.0), m(20.0)),
                at(m(-10.0), m(-40.0), m(-10.0)),
            )
            .unwrap();
            boolean(BooleanOp::Cut, &base, &[tool]).unwrap()
        }
        6 => {
            // A cylinder with a coaxial bore.
            let base = make_cylinder(m(20.0), m(30.0), at(0.0, 0.0, 0.0), Vec3::Z).unwrap();
            let bore = hole(0.0, 0.0, m(8.0), m(34.0), m(-2.0));
            boolean(BooleanOp::Cut, &base, &[bore]).unwrap()
        }
        7 => {
            // A cylinder slotted across its axis.
            let base = make_cylinder(m(20.0), m(30.0), at(0.0, 0.0, 0.0), Vec3::Z).unwrap();
            let slot = make_box(
                at(m(10.0), m(50.0), m(50.0)),
                at(m(-5.0), m(-25.0), m(12.0)),
            )
            .unwrap();
            boolean(BooleanOp::Cut, &base, &[slot]).unwrap()
        }
        8 => {
            // A plate with three drilled bosses and three holes.
            let base = plate((m(120.0), m(100.0), m(8.0)), (0.0, 0.0));
            let mut bosses = Vec::new();
            for x in [-35.0, 0.0, 35.0] {
                bosses.push(hole(m(x), 0.0, m(8.0), m(12.0), m(8.0)));
            }
            let body = boolean(BooleanOp::Fuse, &base, &bosses).unwrap();
            let mut holes = Vec::new();
            for x in [-35.0, 0.0, 35.0] {
                holes.push(hole(m(x), 0.0, m(3.0), m(24.0), m(-2.0)));
            }
            boolean(BooleanOp::Cut, &body, &holes).unwrap()
        }
        _ => {
            // The common volume of two offset blocks.
            let one = make_box(at(m(30.0), m(30.0), m(30.0)), at(0.0, 0.0, 0.0)).unwrap();
            let two =
                make_box(at(m(30.0), m(30.0), m(30.0)), at(m(15.0), m(15.0), m(15.0))).unwrap();
            boolean(BooleanOp::Common, &one, &[two]).unwrap()
        }
    }
}

#[test]
fn a_part_is_the_same_part_at_every_size() {
    for index in 0..10 {
        let base = measure(&part(index, 1.0)).unwrap();
        assert!(base.volume > 0.0, "part {index} has no volume");
        for &scale in &SCALES {
            let scaled = measure(&part(index, scale)).unwrap();
            let want = base.volume * scale * scale * scale;
            let error = (scaled.volume - want).abs() / want;
            assert!(
                error <= 1e-9,
                "part {index} at x{scale}: volume {:.12e}, want {:.12e}, relative error {error:.2e}",
                scaled.volume,
                want
            );
            let want_area = base.area * scale * scale;
            let area_error = (scaled.area - want_area).abs() / want_area;
            assert!(
                area_error <= 1e-9,
                "part {index} at x{scale}: area {:.12e}, want {:.12e}, relative error {area_error:.2e}",
                scaled.area,
                want_area
            );
        }
    }
}

#[test]
fn a_three_metre_plate_with_a_hole_builds() {
    // The case from `w1_scale_cut_threshold`, at its exact numbers.
    let base = make_box(at(3000.0, 3000.0, 10.0), at(-1500.0, -1500.0, 0.0)).unwrap();
    let hole = make_cylinder(150.0, 10.0, at(0.0, 0.0, 0.0), Vec3::Z).unwrap();
    let part: Shape = boolean(BooleanOp::Cut, &base, &[hole]).unwrap();
    let mass = measure(&part).unwrap();
    let want = 3000.0 * 3000.0 * 10.0 - std::f64::consts::PI * 150.0 * 150.0 * 10.0;
    let error = (mass.volume - want).abs() / want;
    assert!(
        error <= 1e-12,
        "volume {:.9}, want {:.9}",
        mass.volume,
        want
    );
}
