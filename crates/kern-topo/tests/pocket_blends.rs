//! Real printed parts whose pocket floor and its four vertical corners are
//! rounded in one call: at every bottom corner of the pocket three concave
//! roundings meet, and OCCT closes that corner with a piece of the sphere
//! tangent to all three cylinders. The kernel builds the mirrored (concave)
//! sphere patch: material on the outside of the sphere, so the face points at
//! its centre and its wire runs the opposite way from the convex patch.
//!
//! Every volume and area is the closed form the geometry gives; each recipe was
//! also built by OpenCASCADE through `evidence/difftest/difftest.py`, which
//! reported exactly these numbers and the same face counts, and its own
//! `check(True)` (BOP) passed on the built solid.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, FaceSurface, Shape, ShapeError, boolean, fillet_edges, make_box, make_cylinder,
    measure, validate,
};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn assert_close(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-9,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

/// An open-top pocket in a box, optionally with holes through its floor.
struct Pocket {
    x: f64,
    y: f64,
    z: f64,
    inner_x: f64,
    inner_y: f64,
    /// Thickness of the material under the pocket.
    floor: f64,
    radius: f64,
    /// Through holes in the floor: `(x, y, radius)`.
    holes: Vec<(f64, f64, f64)>,
}

impl Pocket {
    fn height(&self) -> f64 {
        self.z - self.floor
    }

    fn wall_x(&self) -> f64 {
        (self.x - self.inner_x) / 2.0
    }

    fn wall_y(&self) -> f64 {
        (self.y - self.inner_y) / 2.0
    }

    fn build(&self) -> Shape {
        let block = make_box(at(self.x, self.y, self.z), Vec3::ZERO).unwrap();
        let cavity = make_box(
            at(self.inner_x, self.inner_y, self.height()),
            at(self.wall_x(), self.wall_y(), self.floor),
        )
        .unwrap();
        let tray = boolean(BooleanOp::Cut, &block, &[cavity]).unwrap();
        if self.holes.is_empty() {
            return tray;
        }
        let drills: Vec<Shape> = self
            .holes
            .iter()
            .map(|&(x, y, radius)| {
                make_cylinder(radius, self.z + 2.0, at(x, y, -1.0), Vec3::Z).unwrap()
            })
            .collect();
        boolean(BooleanOp::Cut, &tray, &drills).unwrap()
    }

    /// How much material a hole goes through: the floor if it opens into the
    /// pocket, the whole plate if it is outside the pocket.
    fn hole_length(&self, x: f64, y: f64) -> f64 {
        if x > self.wall_x()
            && x < self.wall_x() + self.inner_x
            && y > self.wall_y()
            && y < self.wall_y() + self.inner_y
        {
            self.floor
        } else {
            self.z
        }
    }

    /// The four floor edges and the four vertical edges of the pocket.
    fn edges(&self) -> [Vec3; 8] {
        let (x0, y0) = (self.wall_x(), self.wall_y());
        let (x1, y1) = (x0 + self.inner_x, y0 + self.inner_y);
        let middle = self.floor + self.height() / 2.0;
        [
            at(x0 + self.inner_x / 2.0, y0, self.floor),
            at(x0 + self.inner_x / 2.0, y1, self.floor),
            at(x0, y0 + self.inner_y / 2.0, self.floor),
            at(x1, y0 + self.inner_y / 2.0, self.floor),
            at(x0, y0, middle),
            at(x1, y0, middle),
            at(x1, y1, middle),
            at(x0, y1, middle),
        ]
    }

    /// The pocket leaves `base`; along every blended edge the section is the
    /// square minus quarter disc `r^2 (1 - pi/4)`, and at each of the four
    /// bottom corners the three sections overlap in the sphere patch's corner
    /// lump. For three concave roundings the lump is *removed* from the sum,
    /// the same `r^3 (2 - 7 pi/12)` the convex three-fillet corner adds back.
    fn volume(&self) -> f64 {
        let r = self.radius;
        let base = self.x * self.y * self.z
            - self.inner_x * self.inner_y * self.height()
            - self
                .holes
                .iter()
                .map(|hole| PI * hole.2 * hole.2 * self.hole_length(hole.0, hole.1))
                .sum::<f64>();
        let lengths = 2.0 * (self.inner_x + self.inner_y) + 4.0 * self.height();
        base + lengths * r * r * (1.0 - PI / 4.0) - 4.0 * r * r * r * (2.0 - 7.0 * PI / 12.0)
    }

    /// Sharp area: top annulus, bottom and pocket floor (less the hole discs),
    /// the outside walls, the pocket walls and the hole walls.
    fn area(&self) -> f64 {
        let r = self.radius;
        let inside: f64 = self
            .holes
            .iter()
            .filter(|hole| self.hole_length(hole.0, hole.1) == self.floor)
            .map(|hole| PI * hole.2 * hole.2)
            .sum();
        let outside: f64 = self
            .holes
            .iter()
            .filter(|hole| self.hole_length(hole.0, hole.1) == self.z)
            .map(|hole| PI * hole.2 * hole.2)
            .sum();
        let hole_walls: f64 = self
            .holes
            .iter()
            .map(|hole| 2.0 * PI * hole.2 * self.hole_length(hole.0, hole.1))
            .sum();
        let sharp = (self.x * self.y - self.inner_x * self.inner_y - outside)
            + (self.x * self.y - inside - outside)
            + 2.0 * (self.x + self.y) * self.z
            + 2.0 * (self.inner_x + self.inner_y) * self.height()
            + (self.inner_x * self.inner_y - inside)
            + hole_walls;
        // The pocket floor loses a band `r` wide, the walls lose a floor strip
        // and two vertical strips each (their `r` squares shared), and the top
        // face gains the four corner wedges the roundings leave beside the
        // rounded opening.
        let floor_loss = 2.0 * (self.inner_x + self.inner_y) * r - 4.0 * r * r;
        let wall_loss = 2.0 * (2.0 * self.height() * r + self.inner_x * r - 2.0 * r * r)
            + 2.0 * (2.0 * self.height() * r + self.inner_y * r - 2.0 * r * r);
        let top_gain = 4.0 * r * r * (1.0 - PI / 4.0);
        // The new surfaces: four floor quarter cylinders (each `r` short at
        // both corners), four vertical quarter cylinders (`r` short at the
        // bottom corner, meeting the top face straight), four sphere octants.
        let rounded = PI * r * (self.inner_x + self.inner_y - 4.0 * r)
            + 2.0 * PI * r * (self.height() - r)
            + 2.0 * PI * r * r;
        sharp - floor_loss - wall_loss + top_gain + rounded
    }

    fn check(&self, shape: &Shape, volume: f64, area: f64) {
        validate(shape).unwrap();
        let mass = measure(shape).unwrap();
        assert_close(mass.volume, volume, "volume");
        assert_close(mass.area, area, "area");
        assert_close(mass.volume, self.volume(), "closed-form volume");
        assert_close(mass.area, self.area(), "closed-form area");
        assert_eq!(shape.solids().len(), 1);
        let (mut planes, mut cylinders, mut spheres) = (0, 0, 0);
        for face in shape.faces() {
            match face.surface {
                FaceSurface::Plane(_) => planes += 1,
                FaceSurface::Cylinder(_) => cylinders += 1,
                FaceSurface::Sphere(_) => spheres += 1,
                _ => {}
            }
        }
        // Four floor roundings and four vertical ones are cylinders; the holes
        // in the floor are cylinders too; the four corner patches are spheres.
        assert_eq!((planes, cylinders, spheres), (11, 8 + self.holes.len(), 4));
        assert_eq!(shape.faces().len(), 23 + self.holes.len());
    }
}

#[test]
fn an_enclosure_rounds_its_pocket_floor_and_corners() {
    // A 60 x 40 x 18 printed enclosure open at the top: a 55 x 35 pocket
    // leaving 2.5 mm walls and floor, with every pocket edge rounded at r = 2.
    // OCCT: volume 13564.8776406983, area 10983.4335690969, 23 faces.
    let pocket = Pocket {
        x: 60.0,
        y: 40.0,
        z: 18.0,
        inner_x: 55.0,
        inner_y: 35.0,
        floor: 2.5,
        radius: 2.0,
        holes: vec![],
    };
    let part = pocket.build();
    let shape = fillet_edges(&part, pocket.radius, &pocket.edges()).unwrap();
    pocket.check(&shape, 13564.8776406983, 10983.4335690969);
}

#[test]
fn a_guide_block_rounds_a_blind_slot() {
    // A 40 x 20 x 12 guide block with a 24 x 6 slot 5 deep in its top face:
    // the slot is a pocket, so its four floor edges and four wall corners are
    // the same eight concave edges, rounded at r = 1.2.
    // OCCT: volume 8903.5650331559, area 3299.2169802665, 23 faces.
    let pocket = Pocket {
        x: 40.0,
        y: 20.0,
        z: 12.0,
        inner_x: 24.0,
        inner_y: 6.0,
        floor: 7.0,
        radius: 1.2,
        holes: vec![],
    };
    let part = pocket.build();
    let shape = fillet_edges(&part, pocket.radius, &pocket.edges()).unwrap();
    pocket.check(&shape, 8903.5650331559, 3299.2169802665);
}

#[test]
fn a_parts_tray_rounds_its_inside_corners() {
    // A 30 x 30 x 10 printed parts tray, 3 mm walls and floor, 24 x 24
    // pocket, every inside edge at r = 1.5.
    // OCCT: volume 5025.6139545591, area 3592.825199431, 23 faces.
    let pocket = Pocket {
        x: 30.0,
        y: 30.0,
        z: 10.0,
        inner_x: 24.0,
        inner_y: 24.0,
        floor: 3.0,
        radius: 1.5,
        holes: vec![],
    };
    let part = pocket.build();
    let shape = fillet_edges(&part, pocket.radius, &pocket.edges()).unwrap();
    pocket.check(&shape, 5025.6139545591, 3592.825199431);
}

#[test]
fn a_battery_box_rounds_its_compartment_around_wire_holes() {
    // A 50 x 35 x 15 printed battery compartment: a 42 x 27 pocket with a
    // 3 mm floor, two 3 mm wire holes through that floor, and the eight pocket
    // edges at r = 2.5. The holes are 13 mm clear of the walls, so they are
    // nowhere near the roundings.
    // OCCT: volume 12838.6003663891, area 7536.5198554173, 25 faces.
    let pocket = Pocket {
        x: 50.0,
        y: 35.0,
        z: 15.0,
        inner_x: 42.0,
        inner_y: 27.0,
        floor: 3.0,
        radius: 2.5,
        holes: vec![(17.0, 17.5, 1.5), (33.0, 17.5, 1.5)],
    };
    let part = pocket.build();
    let shape = fillet_edges(&part, pocket.radius, &pocket.edges()).unwrap();
    pocket.check(&shape, 12838.6003663891, 7536.5198554173);
}

#[test]
fn a_motor_mount_rounds_its_pocket_beside_four_holes() {
    // A 50 x 50 x 8 printed motor mount plate: a 30 x 30 pocket 6 deep, four
    // 3 mm clearance holes through the plate outside the pocket, and the eight
    // pocket edges at r = 2.5. The nearest hole rim is 7.07 mm from the pocket
    // corner, more than the corner patch's 2.5 mm reach plus the hole radius.
    // OCCT: volume 14556.484214046, area 7412.3561342015, 27 faces.
    let pocket = Pocket {
        x: 50.0,
        y: 50.0,
        z: 8.0,
        inner_x: 30.0,
        inner_y: 30.0,
        floor: 2.0,
        radius: 2.5,
        holes: vec![
            (5.0, 5.0, 1.5),
            (45.0, 5.0, 1.5),
            (45.0, 45.0, 1.5),
            (5.0, 45.0, 1.5),
        ],
    };
    let part = pocket.build();
    let shape = fillet_edges(&part, pocket.radius, &pocket.edges()).unwrap();
    pocket.check(&shape, 14556.484214046, 7412.3561342015);
}

#[test]
fn the_same_pocket_blends_the_same_way_in_any_edge_order() {
    // The corner patch only needs the other two roundings to exist by the time
    // the third edge is built, so the order of the edges in the call must not
    // matter: floor loop first, verticals first, interleaved and reversed all
    // give the same shape.
    let pocket = Pocket {
        x: 30.0,
        y: 30.0,
        z: 10.0,
        inner_x: 24.0,
        inner_y: 24.0,
        floor: 3.0,
        radius: 1.5,
        holes: vec![],
    };
    let edges = pocket.edges();
    let orders: [[usize; 8]; 4] = [
        [0, 1, 2, 3, 4, 5, 6, 7],
        [4, 5, 6, 7, 0, 1, 2, 3],
        [0, 4, 1, 5, 2, 6, 3, 7],
        [7, 6, 5, 4, 3, 2, 1, 0],
    ];
    for order in orders {
        let part = pocket.build();
        let shape = fillet_edges(&part, pocket.radius, &order.map(|i| edges[i])).unwrap();
        pocket.check(&shape, 5025.6139545591, 3592.825199431);
    }
}

#[test]
fn a_second_call_cannot_add_the_third_rounding_at_the_corner() {
    // The sphere patch is tangent to the cylinders the *same call* made, so the
    // first call must name all three edges at each corner. With the floor loop
    // in one call and the vertical edges in the next, the corner already has
    // two roundings from an earlier call and the kernel refuses (OCCT would
    // follow them into a different patch).
    let pocket = Pocket {
        x: 30.0,
        y: 30.0,
        z: 10.0,
        inner_x: 24.0,
        inner_y: 24.0,
        floor: 3.0,
        radius: 1.5,
        holes: vec![],
    };
    let edges = pocket.edges();
    let part = pocket.build();
    let grazed = fillet_edges(&part, pocket.radius, &edges[0..4]).unwrap();
    let refused = fillet_edges(&grazed, pocket.radius, &edges[4..8]);
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(detail.contains("earlier calls"), "{detail}");
}
