//! Blends on edges that exist only after a boolean: the rim left by a
//! counterbore, the base of a boss on a plate, the four edges where a pocket
//! floor meets its walls, and the outer edges of a box with a hole drilled
//! through it.
//!
//! A blend never sees the boolean: it works on the faces the boolean left
//! behind, which is why these cases are worth pinning separately. Most numbers
//! are closed forms from Pappus' theorem (a plane section rotated about the
//! axis gives `2 pi` times its area times its centroid radius) plus the corner
//! measure `r^3 (5/3 - pi/2)` that the two-blend corner tests already use; the
//! groove rounding is pinned to the OpenCASCADE values instead.
//! Each recipe was also built by OpenCASCADE through
//! `evidence/difftest/difftest.py --replay`; it reported the same volume, area
//! and face count to the printed digits.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, FaceSurface, Shape, ShapeError, boolean, chamfer_edge, chamfer_edges, fillet_edge,
    fillet_edges, make_box, make_cylinder, measure, validate,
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

/// A box with a hole drilled all the way through it along z.
fn drilled_box(side: f64, height: f64, hole: f64) -> Shape {
    let block = make_box(at(side, side, height), Vec3::ZERO).unwrap();
    let drill = make_cylinder(
        hole,
        height + 2.0,
        at(side / 2.0, side / 2.0, -1.0),
        Vec3::Z,
    )
    .unwrap();
    boolean(BooleanOp::Cut, &block, &[drill]).unwrap()
}

#[test]
fn four_vertical_fillets_on_a_box_with_a_hole() {
    let (side, height, hole, r) = (10.0, 10.0, 1.0, 0.5);
    let drilled = drilled_box(side, height, hole);
    let shape = fillet_edges(
        &drilled,
        r,
        &[
            at(0.0, 0.0, 5.0),
            at(side, 0.0, 5.0),
            at(side, side, 5.0),
            at(0.0, side, 5.0),
        ],
    )
    .unwrap();
    let checked = validate(&shape).unwrap();

    // Each 10 mm edge loses a `10 r^2 (1 - pi/4)` wedge; the hole is 5 mm away
    // from every one of them, so it only takes its own `pi hole^2 height`.
    let volume =
        side * side * height - PI * hole * hole * height - 4.0 * height * r * r * (1.0 - PI / 4.0);
    assert_close(checked.volume, volume, "volume");
    // The side of the box loses two `10 r` strips per edge and gains the
    // quarter cylinder `(pi/2) r 10`; the top and bottom faces each lose the
    // square-minus-quarter-disc cap at every corner; the hole adds its wall and
    // takes its two discs.
    let base =
        2.0 * side * side + 4.0 * side * height + 2.0 * PI * hole * height - 2.0 * PI * hole * hole;
    let area = base + 4.0 * height * r * (PI / 2.0 - 2.0) - 8.0 * r * r * (1.0 - PI / 4.0);
    assert_close(checked.area, area, "area");
    assert_eq!(shape.faces().len(), 11);
    assert_eq!(shape.solids().len(), 1);
}

#[test]
fn four_top_fillets_on_a_box_with_a_hole() {
    let (side, height, hole, r) = (10.0, 10.0, 1.0, 1.0);
    let drilled = drilled_box(side, height, hole);
    let shape = fillet_edges(
        &drilled,
        r,
        &[
            at(side / 2.0, 0.0, height),
            at(side, side / 2.0, height),
            at(side / 2.0, side, height),
            at(0.0, side / 2.0, height),
        ],
    )
    .unwrap();
    let checked = validate(&shape).unwrap();

    // The four top edges of a plain cube are `1000 - 40 r^2 (1 - pi/4) +
    // 4 r^3 (5/3 - pi/2)`; the hole, whose rim is 4 mm inside the trimmed top
    // face, only takes `pi hole^2 height`. Two fillets meet at every corner of
    // the top face, which is now an outer wire around a hole.
    let volume =
        side * side * height - PI * hole * hole * height - 4.0 * side * r * r * (1.0 - PI / 4.0)
            + 4.0 * r * r * r * (5.0 / 3.0 - PI / 2.0);
    assert_close(checked.volume, volume, "volume");
    assert_eq!(shape.faces().len(), 11);
    assert_eq!(shape.solids().len(), 1);
    assert_eq!(
        shape
            .faces()
            .iter()
            .filter(|face| matches!(face.surface, FaceSurface::Cylinder(_)))
            .count(),
        5
    );
}

#[test]
fn four_top_chamfers_on_a_box_with_a_hole() {
    let (side, height, hole, d) = (10.0, 10.0, 1.0, 0.5);
    let drilled = drilled_box(side, height, hole);
    let shape = chamfer_edges(
        &drilled,
        d,
        &[
            at(side / 2.0, 0.0, height),
            at(side, side / 2.0, height),
            at(side / 2.0, side, height),
            at(0.0, side / 2.0, height),
        ],
    )
    .unwrap();
    let checked = validate(&shape).unwrap();

    // Each 10 mm edge loses the right triangle `10 d^2 / 2`; two flats meet at
    // every corner of the top face and leave a ridge, which gives back
    // `d^3 / 3` per corner (the four-top-edge cube reading is `981 + 1/3` at
    // d = 1). The hole is far from the trimmed top face and takes only its own
    // `pi hole^2 height`.
    let volume = side * side * height - PI * hole * hole * height - 4.0 * side * d * d / 2.0
        + 4.0 * d * d * d / 3.0;
    assert_close(checked.volume, volume, "volume");
    assert_eq!(shape.faces().len(), 11);
    assert_eq!(shape.solids().len(), 1);
    let planes = shape
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::Plane(_)))
        .count();
    let cylinders = shape
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::Cylinder(_)))
        .count();
    assert_eq!((planes, cylinders), (10, 1), "four flats and the hole wall");
}

#[test]
fn a_counterbore_floor_fillet_adds_a_ring() {
    // A 20 x 20 x 4 plate, a 2 mm hole through it, and a 3.5 mm counterbore
    // 1.5 mm deep. The floor's outer rim at r = 3.5, z = 2.5 is concave, so the
    // fillet fills the corner instead of cutting it away.
    let (side, thickness, hole, bore, floor, r) = (20.0, 4.0, 2.0, 3.5, 2.5, 0.5);
    let plate = make_box(at(side, side, thickness), Vec3::ZERO).unwrap();
    let drill = make_cylinder(hole, thickness + 2.0, at(10.0, 10.0, -1.0), Vec3::Z).unwrap();
    let counterbore =
        make_cylinder(bore, thickness - floor, at(10.0, 10.0, floor), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &plate, &[drill, counterbore]).unwrap();
    let shape = fillet_edge(&cut, r, at(10.0, 10.0 + bore, floor)).unwrap();
    let checked = validate(&shape).unwrap();

    // The added section is the `r x r` square at the corner minus the quarter
    // disc of radius r; its centroid sits `r / (6 (1 - pi/4))` from the
    // section's inner corner, so Pappus gives the ring volume at radius
    // `bore - r + r / (6 (1 - pi/4))`.
    let square = r * r;
    let disc = PI * r * r / 4.0;
    let centroid = r / (6.0 * (1.0 - PI / 4.0));
    let added = 2.0 * PI * (bore - r + centroid) * (square - disc);
    let volume = side * side * thickness
        - PI * hole * hole * thickness
        - PI * (bore * bore - hole * hole) * (thickness - floor)
        + added;
    assert_close(checked.volume, volume, "volume");
    assert_eq!(shape.faces().len(), 10);
    assert_eq!(shape.solids().len(), 1);
    let tori = shape
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::Torus(_)))
        .count();
    assert_eq!(tori, 1, "the concave rim is a quarter torus");
}

#[test]
fn a_pocket_floor_loop_fillet_adds_a_ring() {
    // A 20 x 20 x 10 plate with a 10 x 10 pocket 5 mm deep. The four edges where
    // the floor meets the walls are concave, and all four are filleted in one
    // call, so four cylinder patches meet in a corner piece at each floor
    // corner.
    let (side, height, pocket_side, depth, r) = (20.0, 10.0, 10.0, 5.0, 1.0);
    let plate = make_box(at(side, side, height), Vec3::ZERO).unwrap();
    let pocket = make_box(
        at(pocket_side, pocket_side, depth),
        at(
            (side - pocket_side) / 2.0,
            (side - pocket_side) / 2.0,
            height - depth,
        ),
    )
    .unwrap();
    let cut = boolean(BooleanOp::Cut, &plate, &[pocket]).unwrap();
    let shape = fillet_edges(
        &cut,
        r,
        &[
            at(10.0, 5.0, 5.0),
            at(5.0, 10.0, 5.0),
            at(10.0, 15.0, 5.0),
            at(15.0, 10.0, 5.0),
        ],
    )
    .unwrap();
    let checked = validate(&shape).unwrap();

    // The four 10 mm edges add `4 * 10 r^2 (1 - pi/4)` strips. Each floor
    // corner is the convex corner of the pocket seen from the material, so the
    // two strips overlap there by `r^3 (5/3 - pi/2)`: the same measure as the
    // window-rim loop, subtracted rather than added.
    let floor = side * side * height - pocket_side * pocket_side * depth;
    let volume = floor + 4.0 * pocket_side * r * r * (1.0 - PI / 4.0)
        - 4.0 * r * r * r * (5.0 / 3.0 - PI / 2.0);
    assert_close(checked.volume, volume, "volume");
    assert_eq!(shape.faces().len(), 15);
    assert_eq!(shape.solids().len(), 1);
}

#[test]
fn a_boss_base_loop_fillet_adds_a_ring() {
    // A 10 x 10 x 8 boss standing on a 40 x 30 x 10 plate, sunk 2 mm into it.
    // The four edges where the boss walls meet the plate are concave; all four
    // are filleted in one call.
    let (plate_x, plate_y, plate_z) = (40.0, 30.0, 10.0);
    let (boss, boss_height, sink, r) = (10.0, 8.0, 2.0, 1.0);
    let plate = make_box(at(plate_x, plate_y, plate_z), Vec3::ZERO).unwrap();
    let block = make_box(at(boss, boss, boss_height), at(10.0, 10.0, plate_z - sink)).unwrap();
    let fused = boolean(BooleanOp::Fuse, &plate, &[block]).unwrap();
    let shape = fillet_edges(
        &fused,
        r,
        &[
            at(10.0, 15.0, plate_z),
            at(20.0, 15.0, plate_z),
            at(15.0, 10.0, plate_z),
            at(15.0, 20.0, plate_z),
        ],
    )
    .unwrap();
    let checked = validate(&shape).unwrap();

    // The fused solid is plate 12000 plus boss 800 less the 10 x 10 x 2 they
    // share. The four 10 mm edges add `4 * 10 r^2 (1 - pi/4)`; at each base
    // corner the two strips leave a gap, filled by the corner piece
    // `r^3 (5/3 - pi/2)`.
    let fused_volume = plate_x * plate_y * plate_z + boss * boss * boss_height - boss * boss * sink;
    let volume = fused_volume
        + 4.0 * boss * r * r * (1.0 - PI / 4.0)
        + 4.0 * r * r * r * (5.0 / 3.0 - PI / 2.0);
    assert_close(checked.volume, volume, "volume");
    assert_eq!(shape.faces().len(), 15);
    assert_eq!(shape.solids().len(), 1);
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, checked.volume, "the same volume twice");
}

#[test]
fn a_round_boss_base_fillet_adds_a_ring() {
    // A 5 mm round boss 6 mm tall standing on a 40 x 30 x 10 plate. The circle
    // where the boss wall meets the plate top is concave and is a whole rim
    // between a plane and a cylinder, so the ball rolls in the notch and the
    // blend is a quarter torus. FreeCAD 1.1.4 on the same recipe gives volume
    // 12487.424709238 and area 3969.270672107.
    let (plate_x, plate_y, plate_z) = (40.0, 30.0, 10.0);
    let (boss, boss_height, r) = (5.0, 6.0, 1.5);
    let plate = make_box(at(plate_x, plate_y, plate_z), Vec3::ZERO).unwrap();
    let tool = make_cylinder(boss, boss_height, at(20.0, 15.0, plate_z), Vec3::Z).unwrap();
    let fused = boolean(BooleanOp::Fuse, &plate, &[tool]).unwrap();
    let shape = fillet_edge(&fused, r, at(20.0, 15.0 + boss, plate_z)).unwrap();
    let checked = validate(&shape).unwrap();

    // The added section is the `r x r` square at the corner minus the quarter
    // disc centred on the square's far corner; its centroid is
    // `r (5/6 - pi/4) / (1 - pi/4)` from the boss wall, so Pappus gives the ring
    // volume at radius `boss + centroid`.
    let square = r * r;
    let disc = PI * r * r / 4.0;
    let centroid = r * (5.0 / 6.0 - PI / 4.0) / (1.0 - PI / 4.0);
    let fused_volume = plate_x * plate_y * plate_z + PI * boss * boss * boss_height;
    let volume = fused_volume + 2.0 * PI * (boss + centroid) * (square - disc);
    assert_close(checked.volume, volume, "volume");

    // Area: the plate top loses the annulus `boss..boss+r`, the boss wall loses
    // `2 pi boss r`, and the quarter torus adds `pi^2 r (boss + r) - 2 pi r^2`.
    let fused_area = 2.0 * plate_x * plate_y
        + 2.0 * (plate_x + plate_y) * plate_z
        + 2.0 * PI * boss * boss_height;
    let area = fused_area - PI * ((boss + r) * (boss + r) - boss * boss) - 2.0 * PI * boss * r
        + PI * PI * r * (boss + r)
        - 2.0 * PI * r * r;
    assert_close(checked.area, area, "area");
    assert_eq!(shape.faces().len(), 9);
    assert_eq!(shape.solids().len(), 1);
    let tori = shape
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::Torus(_)))
        .count();
    assert_eq!(tori, 1, "the concave circular rim is a quarter torus");
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, checked.volume, "the same volume twice");
}

#[test]
fn a_straight_edge_beside_a_groove_wall_is_rounded() {
    // A cylindrical groove cut into a plate leaves two straight convex edges
    // where its wall meets the top face, with the groove's cylindrical wall
    // beside each one. The ball rolls between the plane and the cylinder, so
    // its centre line is a line parallel to the edge: 1.2 below the top face
    // and 6.2 from the groove's axis. The groove's end arcs are shortened to
    // the new tangent points. OCCT 7.8.1 (FreeCAD 1.1) gives the same volume
    // and area to the printed digits for one edge and for both in one call.
    let plate = make_box(at(40.0, 30.0, 10.0), Vec3::ZERO).unwrap();
    let groove = make_cylinder(5.0, 42.0, at(-1.0, 15.0, 13.0), Vec3::X).unwrap();
    let cut = boolean(BooleanOp::Cut, &plate, &[groove]).unwrap();
    let one = fillet_edge(&cut, 1.2, at(20.0, 11.0, 10.0)).unwrap();
    validate(&one).unwrap();
    let mass = measure(&one).unwrap();
    assert_close(mass.volume, 11551.068415088, "one edge volume");
    assert_close(mass.area, 3825.568205352, "one edge area");
    let both = fillet_edges(&cut, 1.2, &[at(20.0, 11.0, 10.0), at(20.0, 19.0, 10.0)]).unwrap();
    validate(&both).unwrap();
    let mass = measure(&both).unwrap();
    assert_close(mass.volume, 11549.432048178, "both edges volume");
    assert_close(mass.area, 3822.583084404, "both edges area");
    assert_eq!(both.faces().len(), 10);
    assert_eq!(both.solids().len(), 1);
    let cylinders = both
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::Cylinder(_)))
        .count();
    assert_eq!(cylinders, 3, "the groove wall and the two roundings");
}

#[test]
fn a_straight_edge_beside_a_ridge_is_rounded_past_the_end_arc() {
    // A half-round ridge fused on a plate leaves the same kind of concave
    // straight edge as a groove, but the exposed cylinder carries on past the
    // plate's end face while the end arc stops there. The rounding's tangent
    // point lies just beyond that arc, *on* the cylinder face, so the arc is
    // lengthened instead of shortened. OCCT 7.8.1 (FreeCAD 1.1) gives the same
    // volume, area and face counts for one edge and for both in one call.
    let plate = make_box(at(35.4, 30.8, 8.5), Vec3::ZERO).unwrap();
    let ridge = make_cylinder(4.99, 37.4, at(-1.0, 15.4, 6.32), Vec3::X).unwrap();
    let fused = boolean(BooleanOp::Fuse, &plate, &[ridge]).unwrap();
    let one = fillet_edge(&fused, 0.98, at(23.7, 19.888618941278, 8.5)).unwrap();
    validate(&one).unwrap();
    let mass = measure(&one).unwrap();
    assert_close(mass.volume, 10065.670829929, "one edge volume");
    assert_close(mass.area, 3478.483388338, "one edge area");
    assert_eq!(one.faces().len(), 11);
    let both = fillet_edges(
        &fused,
        0.98,
        &[
            at(23.7, 19.888618941278, 8.5),
            at(17.21, 10.911381058722, 8.5),
        ],
    )
    .unwrap();
    validate(&both).unwrap();
    let mass = measure(&both).unwrap();
    assert_close(mass.volume, 10067.493262700, "both edges volume");
    assert_close(mass.area, 3474.655594806, "both edges area");
    assert_eq!(both.faces().len(), 12);
    assert_eq!(both.solids().len(), 1);
    let cylinders = both
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::Cylinder(_)))
        .count();
    assert_eq!(cylinders, 3, "the ridge and the two roundings");
}

#[test]
fn a_counterbore_floor_chamfer_fills_the_notch() {
    // The same 20 x 20 x 4 plate, 2 mm hole and 3.5 mm counterbore as the
    // fillet test, but the concave floor rim is chamfered at d = 0.5. OCCT
    // fills a concave corner with the flat (it adds material, as the fillet
    // does), so the new solid is the sharp one plus the ring swept by the
    // right triangle between the flat and the corner, not minus it.
    let (side, thickness, hole, bore, floor, d) = (20.0, 4.0, 2.0, 3.5, 2.5, 0.5);
    let plate = make_box(at(side, side, thickness), Vec3::ZERO).unwrap();
    let drill = make_cylinder(hole, thickness + 2.0, at(10.0, 10.0, -1.0), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &plate, &[drill]).unwrap();
    let counterbore =
        make_cylinder(bore, thickness - floor, at(10.0, 10.0, floor), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &cut, &[counterbore]).unwrap();
    let shape = chamfer_edge(&cut, d, at(10.0, 10.0 + bore, floor)).unwrap();
    let checked = validate(&shape).unwrap();

    // The added section is the right triangle with both legs `d`; its centroid
    // sits `(bore - d + bore + bore) / 3 = bore - d / 3` from the axis, so
    // Pappus gives the ring `pi d^2 (bore - d / 3)`.
    let sharp = side * side * thickness
        - PI * hole * hole * thickness
        - PI * (bore * bore - hole * hole) * (thickness - floor);
    let added = PI * d * d * (bore - d / 3.0);
    assert_close(checked.volume, sharp + added, "volume");

    // Area: the floor loses the strip `pi (bore^2 - (bore - d)^2)`, the bore
    // wall loses `2 pi bore d`, and the cone band adds `pi (2 bore - d) d sqrt
    // 2`, its two rim radii `bore` and `bore - d` times the slant `d sqrt 2`.
    let base = 2.0 * side * side - PI * (hole * hole + bore * bore)
        + 4.0 * side * thickness
        + PI * (thickness - floor) * 2.0 * bore
        + PI * floor * 2.0 * hole
        + PI * (bore * bore - hole * hole);
    let area = base - PI * (bore * bore - (bore - d) * (bore - d)) - 2.0 * PI * bore * d
        + PI * (2.0 * bore - d) * d * 2.0f64.sqrt();
    assert_close(checked.area, area, "area");
    assert_eq!(shape.faces().len(), 10);
    assert_eq!(shape.solids().len(), 1);
    let cones = shape
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::Cone(_)))
        .count();
    assert_eq!(cones, 1, "the concave rim's chamfer is a cone band");
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, checked.volume, "the same volume twice");
}

#[test]
fn a_fillet_that_would_erase_the_boss_top_refuses() {
    // A 20 x 20 x 4 plate with a 4 mm boss 6 mm tall and a 1.5 mm hole through
    // both. A fillet of 2.5 on the hole's top rim would put its new rim
    // 1.5 + 2.5 = 4.0 from the axis, exactly on the boss wall, so the boss top
    // would keep no strip of material at all. OCCT refuses this recipe too
    // (`BRep_API: command not done`), and kern now says why instead of writing
    // a self-intersecting face.
    let plate = make_box(at(20.0, 20.0, 4.0), Vec3::ZERO).unwrap();
    let boss = make_cylinder(4.0, 6.0, at(10.0, 10.0, 4.0), Vec3::Z).unwrap();
    let fused = boolean(BooleanOp::Fuse, &plate, &[boss]).unwrap();
    let drill = make_cylinder(1.5, 12.0, at(10.0, 10.0, -1.0), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &fused, &[drill]).unwrap();
    let refused = fillet_edge(&cut, 2.5, at(10.0, 11.5, 10.0));
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(detail.contains("does not fit"), "{detail}");
}

#[test]
fn a_chamfer_that_would_erase_the_counterbore_floor_refuses() {
    // The counterbore floor is the 2 mm to 3.5 mm annulus; a chamfer of 1.5
    // moves the floor's outer rim to exactly the drill's 2 mm radius and leaves
    // no floor. That is the same zero-width boundary as the boss top above.
    let plate = make_box(at(20.0, 20.0, 4.0), Vec3::ZERO).unwrap();
    let drill = make_cylinder(2.0, 6.0, at(10.0, 10.0, -1.0), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &plate, &[drill]).unwrap();
    let counterbore = make_cylinder(3.5, 1.5, at(10.0, 10.0, 2.5), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &cut, &[counterbore]).unwrap();
    let refused = chamfer_edge(&cut, 1.5, at(10.0, 13.5, 2.5));
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(detail.contains("does not fit"), "{detail}");
}

#[test]
fn a_hole_rim_chamfer_removes_a_cone_ring() {
    // The top rim of a drilled 2 mm hole is a convex corner between the plate's
    // top face and the bore wall, so a chamfer cuts a cone band that opens
    // outward as it rises: from r = 2 at z = 3.5 to r = 2.5 at z = 4.
    let (side, thickness, hole, d) = (20.0, 4.0, 2.0, 0.5);
    let drilled = drilled_box(side, thickness, hole);
    let shape = chamfer_edge(&drilled, d, at(10.0, 10.0 + hole, thickness)).unwrap();
    let checked = validate(&shape).unwrap();

    // The removed section is the right triangle with both legs `d`, whose
    // centroid is (hole + (hole + d) + hole) / 3 = hole + d / 3 from the axis;
    // Pappus gives `pi d^2 (hole + d / 3)`.
    let sharp = side * side * thickness - PI * hole * hole * thickness;
    let removed = PI * d * d * (hole + d / 3.0);
    assert_close(checked.volume, sharp - removed, "volume");

    // Area: the top loses the ring `pi ((hole + d)^2 - hole^2)`, the bore wall
    // loses the band `2 pi hole d`, and the cone adds the frustum's lateral
    // area `pi (2 hole + d) d sqrt 2` (mean circumference times slant).
    let base = 2.0 * (side * side - PI * hole * hole)
        + 4.0 * side * thickness
        + 2.0 * PI * hole * thickness;
    let area = base - PI * ((hole + d) * (hole + d) - hole * hole) - 2.0 * PI * hole * d
        + PI * (2.0 * hole + d) * d * 2.0f64.sqrt();
    assert_close(checked.area, area, "area");
    assert_eq!(shape.faces().len(), 8);
    assert_eq!(shape.solids().len(), 1);
    let cones = shape
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::Cone(_)))
        .count();
    assert_eq!(cones, 1, "the hole rim's chamfer is a cone band");
}

#[test]
fn a_counterbore_rim_chamfer_removes_a_cone_ring() {
    // The same plate, hole and counterbore as the floor fillet and floor
    // chamfer tests, but this time the counterbore's *top* rim (r = 3.5, z = 4)
    // is chamfered at d = 0.5. That rim is convex like a hole rim, only larger,
    // so the flat takes material away: from r = 4 at the top face down to
    // r = 3.5 on the counterbore wall.
    let (side, thickness, hole, bore, floor, d) = (20.0, 4.0, 2.0, 3.5, 2.5, 0.5);
    let plate = make_box(at(side, side, thickness), Vec3::ZERO).unwrap();
    let drill = make_cylinder(hole, thickness + 2.0, at(10.0, 10.0, -1.0), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &plate, &[drill]).unwrap();
    let counterbore =
        make_cylinder(bore, thickness - floor, at(10.0, 10.0, floor), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &cut, &[counterbore]).unwrap();
    let shape = chamfer_edge(&cut, d, at(10.0, 10.0 + bore, thickness)).unwrap();
    let checked = validate(&shape).unwrap();

    // The removed ring is the same right triangle at centroid radius
    // `bore + d / 3`, so `pi d^2 (bore + d / 3)`.
    let sharp = side * side * thickness
        - PI * hole * hole * thickness
        - PI * (bore * bore - hole * hole) * (thickness - floor);
    let removed = PI * d * d * (bore + d / 3.0);
    assert_close(checked.volume, sharp - removed, "volume");

    // Area: the top face loses `pi ((bore + d)^2 - bore^2)`, the counterbore
    // wall loses `2 pi bore d` of height, and the cone adds
    // `pi (2 bore + d) d sqrt 2`.
    let base = (side * side - PI * bore * bore)
        + (side * side - PI * hole * hole)
        + 4.0 * side * thickness
        + PI * (thickness - floor) * 2.0 * bore
        + PI * floor * 2.0 * hole
        + PI * (bore * bore - hole * hole);
    let area = base - PI * ((bore + d) * (bore + d) - bore * bore) - 2.0 * PI * bore * d
        + PI * (2.0 * bore + d) * d * 2.0f64.sqrt();
    assert_close(checked.area, area, "area");
    assert_eq!(shape.faces().len(), 10);
    assert_eq!(shape.solids().len(), 1);
    let cones = shape
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::Cone(_)))
        .count();
    assert_eq!(cones, 1, "the counterbore rim's chamfer is a cone band");
}

#[test]
fn a_counterbore_rim_chamfer_that_would_erase_the_step_is_refused() {
    // A 40 x 30 x 8 plate with a 2 mm hole and a 4 mm counterbore 2 deep. The
    // counterbore wall is 2 mm tall, so a chamfer on its top rim takes 1.9 mm
    // of it at most: the trim then lies 0.1 mm above the step. OCCT 7.8.1
    // builds that (volume 9371.523485477479, area 3597.256026833043) and
    // refuses d = 2 exactly with "BRep_API: command not done". Kern must
    // refuse the same size by name instead of letting the trim run past the
    // wall and leave no strip of the counterbore face.
    let (length, width, thickness) = (40.0, 30.0, 8.0);
    let (hole, bore, depth) = (2.0, 4.0, 2.0);
    let plate = make_box(at(length, width, thickness), Vec3::ZERO).unwrap();
    let drill = make_cylinder(hole, thickness + 2.0, at(12.0, 12.0, -1.0), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &plate, &[drill]).unwrap();
    let counterbore = make_cylinder(
        bore,
        depth + 1.0,
        at(12.0, 12.0, thickness - depth),
        Vec3::Z,
    )
    .unwrap();
    let cut = boolean(BooleanOp::Cut, &cut, &[counterbore]).unwrap();
    let rim = at(12.0, 12.0 + bore, thickness);

    let d = 1.9;
    let shape = chamfer_edge(&cut, d, rim).unwrap();
    let checked = validate(&shape).unwrap();
    let sharp = length * width * thickness
        - PI * hole * hole * thickness
        - PI * (bore * bore - hole * hole) * depth;
    let removed = PI * d * d * (bore + d / 3.0);
    assert_close(checked.volume, sharp - removed, "volume");
    assert_eq!(shape.faces().len(), 10);

    let error = chamfer_edge(&cut, depth, rim).unwrap_err();
    match error {
        ShapeError::UnsupportedFeature { detail } => assert!(
            detail.contains("far end") && detail.contains("cylinder"),
            "the refusal should name the counterbore wall: {detail}"
        ),
        other => panic!("expected a named refusal, got {other:?}"),
    }
}

#[test]
fn a_pocket_floor_chamfer_adds_a_prism() {
    // A 20 x 20 x 10 block with a 10 x 10 pocket 5 deep. One floor edge of the
    // pocket is chamfered at d = 0.75. The corner is concave there, so the
    // flat fills the notch (it adds material) and stops on the two pocket walls
    // that bound the edge, which is the case a single straight edge has and the
    // four-edge loop does not.
    let (side, height, pocket, depth, d) = (20.0, 10.0, 10.0, 5.0, 0.75);
    let block = make_box(at(side, side, height), Vec3::ZERO).unwrap();
    let cut = boolean(
        BooleanOp::Cut,
        &block,
        &[make_box(at(pocket, pocket, depth), at(5.0, 5.0, height - depth)).unwrap()],
    )
    .unwrap();
    let shape = chamfer_edge(&cut, d, at(10.0, 5.0, height - depth)).unwrap();
    let checked = validate(&shape).unwrap();

    // The added section is the right triangle `d^2 / 2` swept along the whole
    // 10 mm edge, so the volume grows by `10 d^2 / 2`.
    let sharp = side * side * height - pocket * pocket * depth;
    assert_close(checked.volume, sharp + pocket * d * d / 2.0, "volume");

    // Area: the floor loses the strip `pocket d` and the wall loses the same;
    // each of the two walls that bound the edge loses the triangle `d^2 / 2`
    // that the new material fills, and the flat adds its `pocket d sqrt 2`.
    let base = side * side - pocket * pocket
        + side * side
        + 4.0 * side * height
        + pocket * pocket
        + 4.0 * pocket * depth;
    let area = base - 2.0 * pocket * d - d * d + pocket * d * 2.0f64.sqrt();
    assert_close(checked.area, area, "area");
    assert_eq!(shape.faces().len(), 12);
    assert_eq!(shape.solids().len(), 1);
}

#[test]
fn a_tray_blends_its_top_rim_and_its_vertical_edges_in_one_call() {
    // An open box: 40 x 30 x 12 outside, a 36 x 26 cavity 2 mm in from every
    // side and open at the top, and two 2 mm holes through its 2 mm bottom.
    // One call rounds the four outside vertical edges and the four edges of
    // the top rim at r = 1. At each of the four top corners three rounded
    // edges meet, so the corner is closed by the sphere-octant patch the
    // three-fillet cube corner uses; the top face is an annulus, and the
    // holes in the bottom are 8 mm clear of every blend.
    let (x, y, z, wall, hole) = (40.0, 30.0, 12.0, 2.0, 2.0);
    let (inner_x, inner_y) = (x - 2.0 * wall, y - 2.0 * wall);
    let r = 1.0;
    let block = make_box(at(x, y, z), Vec3::ZERO).unwrap();
    let cavity = make_box(at(inner_x, inner_y, z - wall), at(wall, wall, wall)).unwrap();
    let tray = boolean(BooleanOp::Cut, &block, &[cavity]).unwrap();
    let holes = [
        make_cylinder(hole, wall + 2.0, at(x / 2.0 - 10.0, y / 2.0, -1.0), Vec3::Z).unwrap(),
        make_cylinder(hole, wall + 2.0, at(x / 2.0 + 10.0, y / 2.0, -1.0), Vec3::Z).unwrap(),
    ];
    let part = boolean(BooleanOp::Cut, &tray, &holes).unwrap();
    let shape = fillet_edges(
        &part,
        r,
        &[
            at(0.0, 0.0, z / 2.0),
            at(x, 0.0, z / 2.0),
            at(x, y, z / 2.0),
            at(0.0, y, z / 2.0),
            at(x / 2.0, 0.0, z),
            at(x / 2.0, y, z),
            at(0.0, y / 2.0, z),
            at(x, y / 2.0, z),
        ],
    )
    .unwrap();
    let checked = validate(&shape).unwrap();

    // Volume: every rounded edge takes the square-minus-quarter-disc section
    // `r^2 (1 - pi/4)` along its whole length, `4 * 12 + 2 * 40 + 2 * 30 = 188`
    // in all. At each top corner the three sections overlap, and the material
    // the three roundings leave in the `r` cube is the octant `pi r^3 / 6`, so
    // the corner correction is `r^3 (3 (1 - pi/4) - 1 + pi/6) = r^3 (2 - 7
    // pi/12)`, added back four times.
    let base = x * y * z - inner_x * inner_y * (z - wall) - 2.0 * PI * hole * hole * wall;
    let corners = 4.0;
    let lengths = 2.0 * (x + y) + 4.0 * z;
    let section = r * r * (1.0 - PI / 4.0);
    let corner = (r * r * r) * (2.0 - 7.0 * PI / 12.0);
    assert_close(
        checked.volume,
        base - lengths * section + corners * corner,
        "volume",
    );

    // Area: the sharp tray is the bottom `x y` minus two discs, the cavity
    // floor `inner_x inner_y` minus the same two discs, the hole walls
    // `2 * 2 pi hole wall`, the cavity walls, the top annulus and the outside
    // walls: 5320 exactly. Each outside wall loses its two vertical strips and
    // its top strip, less the two `r^2` corners they share (228 in all); the
    // top face loses the `r` strip of its whole outer loop, `2 (x + y) - 4`,
    // because the two straight trims meet at the corner point; the bottom
    // face loses `4 (r^2 - pi r^2 / 4)` where the vertical roundings cut it.
    // The rounded surfaces are four vertical quarter cylinders `11` long, four
    // horizontal ones `2 * 38 + 2 * 28 = 132` long and four sphere octants:
    // `(pi/2) r (44 + 132) + 4 pi r^2 / 2 = 91 pi`.
    let sharp = (x * y - 2.0 * PI * hole * hole)
        + (inner_x * inner_y - 2.0 * PI * hole * hole)
        + 2.0 * 2.0 * PI * hole * wall
        + 2.0 * (inner_x + inner_y) * (z - wall)
        + (x * y - inner_x * inner_y)
        + 2.0 * (x + y) * z;
    assert_close(sharp, 5320.0, "the sharp tray's area");
    let walls_loss = 2.0 * (2.0 * z + x - 2.0 * r * r) + 2.0 * (2.0 * z + y - 2.0 * r * r);
    let top_loss = 2.0 * (x + y) - 4.0 * r * r;
    let bottom_loss = 4.0 * r * r * (1.0 - PI / 4.0);
    let rounded = PI / 2.0 * r * (4.0 * (z - r) + 2.0 * (x - 2.0 * r) + 2.0 * (y - 2.0 * r))
        + 4.0 * PI * r * r / 2.0;
    assert_close(
        checked.area,
        sharp - walls_loss - top_loss - bottom_loss + rounded,
        "area",
    );
    assert_eq!(shape.faces().len(), 25);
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
    assert_eq!((planes, cylinders, spheres), (11, 10, 4));
}

#[test]
fn a_tray_chamfers_its_top_rim_and_its_vertical_edges_in_one_call() {
    // The same open box, now chamfered at d = 0.5 on the four outside vertical
    // edges and the four top rim edges in one call. At each top corner three
    // flats meet and the corner is closed by the equilateral triangle the
    // three-chamfer cube corner uses, side `d sqrt 2`.
    let (x, y, z, wall, hole) = (40.0, 30.0, 12.0, 2.0, 2.0);
    let (inner_x, inner_y) = (x - 2.0 * wall, y - 2.0 * wall);
    let d = 0.5;
    let block = make_box(at(x, y, z), Vec3::ZERO).unwrap();
    let cavity = make_box(at(inner_x, inner_y, z - wall), at(wall, wall, wall)).unwrap();
    let tray = boolean(BooleanOp::Cut, &block, &[cavity]).unwrap();
    let holes = [
        make_cylinder(hole, wall + 2.0, at(x / 2.0 - 10.0, y / 2.0, -1.0), Vec3::Z).unwrap(),
        make_cylinder(hole, wall + 2.0, at(x / 2.0 + 10.0, y / 2.0, -1.0), Vec3::Z).unwrap(),
    ];
    let part = boolean(BooleanOp::Cut, &tray, &holes).unwrap();
    let shape = chamfer_edges(
        &part,
        d,
        &[
            at(0.0, 0.0, z / 2.0),
            at(x, 0.0, z / 2.0),
            at(x, y, z / 2.0),
            at(0.0, y, z / 2.0),
            at(x / 2.0, 0.0, z),
            at(x / 2.0, y, z),
            at(0.0, y / 2.0, z),
            at(x, y / 2.0, z),
        ],
    )
    .unwrap();
    let checked = validate(&shape).unwrap();

    // Each flat takes the right triangle `d^2 / 2` along its edge, and at each
    // of the four top corners the `d` cube keeps the tetrahedron `d^3 / 6`
    // instead of the independent `3 d^3 / 2`, so the corner correction is
    // `2 d^3 / 3` per corner.
    let base = x * y * z - inner_x * inner_y * (z - wall) - 2.0 * PI * hole * hole * wall;
    let lengths = 2.0 * (x + y) + 4.0 * z;
    assert_close(
        checked.volume,
        base - lengths * d * d / 2.0 + 4.0 * 2.0 * d * d * d / 3.0,
        "volume",
    );

    // Area: the sharp tray is 5320. The outside walls each lose their two
    // vertical `z d` strips and their `x d` or `y d` top strip, less the
    // `d^2` corners shared with the vertical strips; the top face loses
    // `d` around its outer loop with the four `d^2` corners fully gone; the
    // bottom face loses the triangle `d^2 / 2` at each corner. The flats are
    // the vertical ones `z - d` long, the top ones `x - 2d` or `y - 2d` long,
    // each `d sqrt 2` wide, plus four triangles of area `sqrt 3 / 2 d^2`.
    let walls_loss =
        2.0 * (2.0 * z * d + x * d - 2.0 * d * d) + 2.0 * (2.0 * z * d + y * d - 2.0 * d * d);
    let top_loss = 2.0 * (x + y) * d - 4.0 * d * d;
    let bottom_loss = 4.0 * d * d / 2.0;
    let flats = d * 2.0f64.sqrt() * (4.0 * (z - d) + 2.0 * (x - 2.0 * d) + 2.0 * (y - 2.0 * d))
        + 4.0 * 3.0f64.sqrt() / 2.0 * d * d;
    assert_close(
        checked.area,
        5320.0 - walls_loss - top_loss - bottom_loss + flats,
        "area",
    );
    assert_eq!(shape.faces().len(), 25);
    assert_eq!(shape.solids().len(), 1);
    let (mut planes, mut cylinders) = (0, 0);
    for face in shape.faces() {
        match face.surface {
            FaceSurface::Plane(_) => planes += 1,
            FaceSurface::Cylinder(_) => cylinders += 1,
            _ => {}
        }
    }
    assert_eq!((planes, cylinders), (23, 2), "only the holes stay round");
}

#[test]
fn a_second_fillet_call_rounds_the_hole_rims_of_the_tray() {
    // The same tray as above, blended in two calls: first the outside vertical
    // edges and the top rim at r = 1, then the four rims of the two bottom
    // holes (bottom face and cavity floor) at s = 0.5. The second call works
    // because those rims are 8 mm and more away from the first blends, so no
    // corner is shared; the hole rims are the quarter-torus case.
    let (x, y, z, wall, hole) = (40.0, 30.0, 12.0, 2.0, 2.0);
    let (inner_x, inner_y) = (x - 2.0 * wall, y - 2.0 * wall);
    let (r, s) = (1.0, 0.5);
    let block = make_box(at(x, y, z), Vec3::ZERO).unwrap();
    let cavity = make_box(at(inner_x, inner_y, z - wall), at(wall, wall, wall)).unwrap();
    let tray = boolean(BooleanOp::Cut, &block, &[cavity]).unwrap();
    let holes = [
        make_cylinder(hole, wall + 2.0, at(x / 2.0 - 10.0, y / 2.0, -1.0), Vec3::Z).unwrap(),
        make_cylinder(hole, wall + 2.0, at(x / 2.0 + 10.0, y / 2.0, -1.0), Vec3::Z).unwrap(),
    ];
    let part = boolean(BooleanOp::Cut, &tray, &holes).unwrap();
    let outside = fillet_edges(
        &part,
        r,
        &[
            at(0.0, 0.0, z / 2.0),
            at(x, 0.0, z / 2.0),
            at(x, y, z / 2.0),
            at(0.0, y, z / 2.0),
            at(x / 2.0, 0.0, z),
            at(x / 2.0, y, z),
            at(0.0, y / 2.0, z),
            at(x, y / 2.0, z),
        ],
    )
    .unwrap();
    let shape = fillet_edges(
        &outside,
        s,
        &[
            at(x / 2.0 - 10.0, y / 2.0 + hole, 0.0),
            at(x / 2.0 + 10.0, y / 2.0 + hole, 0.0),
            at(x / 2.0 - 10.0, y / 2.0 + hole, wall),
            at(x / 2.0 + 10.0, y / 2.0 + hole, wall),
        ],
    )
    .unwrap();
    let checked = validate(&shape).unwrap();

    // The first call's volume as in the test above; then each hole rim loses
    // the square-minus-quarter-disc ring of the circle_blends hole-rim test,
    // `2 pi (s^2 (hole + s/2) - (pi s^2/4) (hole + s - 4s/(3 pi)))`, four times.
    let base = x * y * z - inner_x * inner_y * (z - wall) - 2.0 * PI * hole * hole * wall;
    let lengths = 2.0 * (x + y) + 4.0 * z;
    let tray_volume =
        base - lengths * r * r * (1.0 - PI / 4.0) + 4.0 * (r * r * r) * (2.0 - 7.0 * PI / 12.0);
    let ring = 2.0
        * PI
        * (s * s * (hole + s / 2.0) - (PI * s * s / 4.0) * (hole + s - 4.0 * s / (3.0 * PI)));
    assert_close(checked.volume, tray_volume - 4.0 * ring, "volume");

    // Area: the tray's `4952 + 91 pi`, less four times the rim's `plane ring
    // + wall band - torus band`, `pi ((hole + s)^2 - hole^2) + 2 pi hole s
    // - pi^2 s (hole + s - 2s/pi)`.
    let rim_area = PI * ((hole + s) * (hole + s) - hole * hole) + 2.0 * PI * hole * s
        - PI * PI * s * (hole + s - 2.0 * s / PI);
    assert_close(checked.area, 4952.0 + 91.0 * PI - 4.0 * rim_area, "area");
    assert_eq!(shape.faces().len(), 29);
    assert_eq!(shape.solids().len(), 1);
    let (mut planes, mut cylinders, mut spheres, mut tori) = (0, 0, 0, 0);
    for face in shape.faces() {
        match face.surface {
            FaceSurface::Plane(_) => planes += 1,
            FaceSurface::Cylinder(_) => cylinders += 1,
            FaceSurface::Sphere(_) => spheres += 1,
            FaceSurface::Torus(_) => tori += 1,
            _ => {}
        }
    }
    assert_eq!((planes, cylinders, spheres, tori), (11, 10, 4, 4));
}

#[test]
fn a_tray_takes_vertical_corner_rounds_bigger_than_its_walls() {
    // The same tray with only the four outside vertical edges rounded, at
    // r = 2.5: bigger than the 2 mm wall. That is fine because those edges
    // only border the two outside walls; the top face keeps the quarter discs
    // and the cavity is 8 mm away. (Filleting the top rim too does not fit:
    // see the refusal test below.)
    let (x, y, z, wall, hole) = (40.0, 30.0, 12.0, 2.0, 2.0);
    let (inner_x, inner_y) = (x - 2.0 * wall, y - 2.0 * wall);
    let r = 2.5;
    let block = make_box(at(x, y, z), Vec3::ZERO).unwrap();
    let cavity = make_box(at(inner_x, inner_y, z - wall), at(wall, wall, wall)).unwrap();
    let tray = boolean(BooleanOp::Cut, &block, &[cavity]).unwrap();
    let holes = [
        make_cylinder(hole, wall + 2.0, at(x / 2.0 - 10.0, y / 2.0, -1.0), Vec3::Z).unwrap(),
        make_cylinder(hole, wall + 2.0, at(x / 2.0 + 10.0, y / 2.0, -1.0), Vec3::Z).unwrap(),
    ];
    let part = boolean(BooleanOp::Cut, &tray, &holes).unwrap();
    let shape = fillet_edges(
        &part,
        r,
        &[
            at(0.0, 0.0, z / 2.0),
            at(x, 0.0, z / 2.0),
            at(x, y, z / 2.0),
            at(0.0, y, z / 2.0),
        ],
    )
    .unwrap();
    let checked = validate(&shape).unwrap();

    // The four full-height roundings take `z r^2 (1 - pi/4)` each; the top and
    // bottom faces each keep only the quarter disc at a corner, so each loses
    // `r^2 (1 - pi/4)` there too. The area is the sharp 5320 less the two
    // `z r` strips each outside wall loses (no top strip to share now) and the
    // eight corner pieces, plus four quarter cylinders `z` long.
    let base = x * y * z - inner_x * inner_y * (z - wall) - 2.0 * PI * hole * hole * wall;
    let section = r * r * (1.0 - PI / 4.0);
    assert_close(checked.volume, base - 4.0 * z * section, "volume");
    let area = 5320.0 - 4.0 * 2.0 * z * r - 8.0 * section + 4.0 * PI / 2.0 * r * z;
    assert_close(checked.area, area, "area");
    assert_eq!(shape.faces().len(), 17);
    assert_eq!(shape.solids().len(), 1);
}

#[test]
fn a_tray_fillet_under_the_wall_thickness_matches_occt() {
    // The sphere octant at each top corner is centred `r` in from both walls
    // and `r` below the top, and the blend lies on the corner side of its
    // tangent lines. While `r < wall` those tangent lines stop short of the
    // cavity walls, so the rounding never reaches the cavity corner. OCCT
    // builds r = 1.5 on this 2 mm wall and reports volume 4901.217898512661
    // and area 5195.75881374443 with 25 faces.
    let (x, y, z, wall, hole) = (40.0, 30.0, 12.0, 2.0, 2.0);
    let (inner_x, inner_y) = (x - 2.0 * wall, y - 2.0 * wall);
    let block = make_box(at(x, y, z), Vec3::ZERO).unwrap();
    let cavity = make_box(at(inner_x, inner_y, z - wall), at(wall, wall, wall)).unwrap();
    let tray = boolean(BooleanOp::Cut, &block, &[cavity]).unwrap();
    let holes = [
        make_cylinder(hole, wall + 2.0, at(x / 2.0 - 10.0, y / 2.0, -1.0), Vec3::Z).unwrap(),
        make_cylinder(hole, wall + 2.0, at(x / 2.0 + 10.0, y / 2.0, -1.0), Vec3::Z).unwrap(),
    ];
    let part = boolean(BooleanOp::Cut, &tray, &holes).unwrap();
    let shape = fillet_edges(
        &part,
        1.5,
        &[
            at(0.0, 0.0, z / 2.0),
            at(x, 0.0, z / 2.0),
            at(x, y, z / 2.0),
            at(0.0, y, z / 2.0),
            at(x / 2.0, 0.0, z),
            at(x / 2.0, y, z),
            at(0.0, y / 2.0, z),
            at(x, y / 2.0, z),
        ],
    )
    .unwrap();
    let checked = validate(&shape).unwrap();
    assert_close(checked.volume, 4901.217898512661, "volume");
    assert_close(checked.area, 5195.75881374443, "area");
    assert_eq!(shape.faces().len(), 25);
    assert_eq!(shape.solids().len(), 1);
}

#[test]
fn a_tray_fillet_that_would_cut_the_cavity_corner_refuses() {
    // The cavity is 2 mm in from each outer face, so once the radius passes
    // the wall thickness the tangent lines run past the cavity corner and the
    // rounding reaches the cavity's vertical edge and rim. At r = 2.2 the
    // kernel refuses rather than writing a shape OCCT would build with extra
    // trims (OCCT also declines this radius).
    let (x, y, z, wall, hole) = (40.0, 30.0, 12.0, 2.0, 2.0);
    let (inner_x, inner_y) = (x - 2.0 * wall, y - 2.0 * wall);
    let block = make_box(at(x, y, z), Vec3::ZERO).unwrap();
    let cavity = make_box(at(inner_x, inner_y, z - wall), at(wall, wall, wall)).unwrap();
    let tray = boolean(BooleanOp::Cut, &block, &[cavity]).unwrap();
    let holes = [
        make_cylinder(hole, wall + 2.0, at(x / 2.0 - 10.0, y / 2.0, -1.0), Vec3::Z).unwrap(),
        make_cylinder(hole, wall + 2.0, at(x / 2.0 + 10.0, y / 2.0, -1.0), Vec3::Z).unwrap(),
    ];
    let part = boolean(BooleanOp::Cut, &tray, &holes).unwrap();
    let refused = fillet_edges(
        &part,
        2.2,
        &[
            at(0.0, 0.0, z / 2.0),
            at(x, 0.0, z / 2.0),
            at(x, y, z / 2.0),
            at(0.0, y, z / 2.0),
            at(x / 2.0, 0.0, z),
            at(x / 2.0, y, z),
            at(0.0, y / 2.0, z),
            at(x, y / 2.0, z),
        ],
    );
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(
        detail.contains("runs through the material it removes"),
        "{detail}"
    );
}

#[test]
fn the_same_tray_radius_fits_when_the_walls_are_thicker() {
    // The tray from the test above with 4 mm side walls (the cavity is still
    // open at the top, with a 2 mm bottom). The same r = 1.5 now fits: the
    // sphere octant at each top corner is `r` in from both outside walls, and
    // the 4 mm wall leaves room for it before the cavity edge.
    let (x, y, z, wall, hole, floor) = (40.0, 30.0, 12.0, 4.0, 2.0, 2.0);
    let (inner_x, inner_y) = (x - 2.0 * wall, y - 2.0 * wall);
    let r = 1.5;
    let block = make_box(at(x, y, z), Vec3::ZERO).unwrap();
    let cavity = make_box(at(inner_x, inner_y, z - floor), at(wall, wall, floor)).unwrap();
    let tray = boolean(BooleanOp::Cut, &block, &[cavity]).unwrap();
    let holes = [
        make_cylinder(
            hole,
            floor + 2.0,
            at(x / 2.0 - 10.0, y / 2.0, -1.0),
            Vec3::Z,
        )
        .unwrap(),
        make_cylinder(
            hole,
            floor + 2.0,
            at(x / 2.0 + 10.0, y / 2.0, -1.0),
            Vec3::Z,
        )
        .unwrap(),
    ];
    let part = boolean(BooleanOp::Cut, &tray, &holes).unwrap();
    let shape = fillet_edges(
        &part,
        r,
        &[
            at(0.0, 0.0, z / 2.0),
            at(x, 0.0, z / 2.0),
            at(x, y, z / 2.0),
            at(0.0, y, z / 2.0),
            at(x / 2.0, 0.0, z),
            at(x / 2.0, y, z),
            at(0.0, y / 2.0, z),
            at(x, y / 2.0, z),
        ],
    )
    .unwrap();
    let checked = validate(&shape).unwrap();

    // All the same section and corner terms as the 2 mm wall tray; only the
    // base volume and the sharp area change with the wall.
    let base = x * y * z - inner_x * inner_y * (z - floor) - 2.0 * PI * hole * hole * floor;
    let lengths = 2.0 * (x + y) + 4.0 * z;
    let section = r * r * (1.0 - PI / 4.0);
    let corner = r * r * r * (2.0 - 7.0 * PI / 12.0);
    assert_close(
        checked.volume,
        base - lengths * section + 4.0 * corner,
        "volume",
    );

    // The sharp area: bottom and cavity floor each lose two discs, the hole
    // walls are `4 pi hole floor` (two holes), then the cavity walls, the top
    // annulus `x y - inner_x inner_y` and the outside walls.
    let sharp = (x * y - 2.0 * PI * hole * hole)
        + (inner_x * inner_y - 2.0 * PI * hole * hole)
        + 2.0 * 2.0 * PI * hole * floor
        + 2.0 * (inner_x + inner_y) * (z - floor)
        + (x * y - inner_x * inner_y)
        + 2.0 * (x + y) * z;
    assert_close(sharp, 5160.0, "the sharp tray's area");
    let walls_loss =
        2.0 * (2.0 * z * r + x * r - 2.0 * r * r) + 2.0 * (2.0 * z * r + y * r - 2.0 * r * r);
    let top_loss = 2.0 * (x + y) * r - 4.0 * r * r;
    let bottom_loss = 4.0 * r * r * (1.0 - PI / 4.0);
    let rounded = PI / 2.0 * r * (4.0 * (z - r) + 2.0 * (x - 2.0 * r) + 2.0 * (y - 2.0 * r))
        + 4.0 * PI * r * r / 2.0;
    assert_close(
        checked.area,
        sharp - walls_loss - top_loss - bottom_loss + rounded,
        "area",
    );
    assert_eq!(shape.faces().len(), 25);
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
    assert_eq!((planes, cylinders, spheres), (11, 10, 4));
}

#[test]
fn a_rim_fillet_as_wide_as_the_wall_refuses() {
    // On the 2 mm tray, r = 2 is exactly the wall thickness: the top rim
    // blend would eat the whole 2 mm annulus and its inner edge would land on
    // the cavity opening, so the top face would have no material left between
    // its wires. OCCT does not complete this fillet either (`StdFail_NotDone`
    // from BRep_API), and the kernel refuses it.
    let (x, y, z, wall, hole) = (40.0, 30.0, 12.0, 2.0, 2.0);
    let (inner_x, inner_y) = (x - 2.0 * wall, y - 2.0 * wall);
    let block = make_box(at(x, y, z), Vec3::ZERO).unwrap();
    let cavity = make_box(at(inner_x, inner_y, z - wall), at(wall, wall, wall)).unwrap();
    let tray = boolean(BooleanOp::Cut, &block, &[cavity]).unwrap();
    let holes = [
        make_cylinder(hole, wall + 2.0, at(x / 2.0 - 10.0, y / 2.0, -1.0), Vec3::Z).unwrap(),
        make_cylinder(hole, wall + 2.0, at(x / 2.0 + 10.0, y / 2.0, -1.0), Vec3::Z).unwrap(),
    ];
    let part = boolean(BooleanOp::Cut, &tray, &holes).unwrap();
    let refused = fillet_edges(
        &part,
        2.0,
        &[
            at(0.0, 0.0, z / 2.0),
            at(x, 0.0, z / 2.0),
            at(x, y, z / 2.0),
            at(0.0, y, z / 2.0),
            at(x / 2.0, 0.0, z),
            at(x / 2.0, y, z),
            at(0.0, y / 2.0, z),
            at(x, y / 2.0, z),
        ],
    );
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    // The shape is refused either way: a 2 mm rim fillet on a 2 mm wall leaves
    // the top face with no material between its wires. The feature's own check
    // words that as "no material between"; the wire-clearance pass in
    // `validate` can see the same zero-width face first and report the blend's
    // failed validity check instead. Both are refusals of this shape, so the
    // test accepts either wording without loosening what it asserts (an
    // `UnsupportedFeature` refusal, not a wrong answer).
    assert!(
        detail.contains("no material between")
            || detail.contains("did not pass the validity check"),
        "{detail}"
    );
}

#[test]
fn a_fillet_that_passes_the_boss_wall_refuses() {
    // p21_00138: an r6 boss on a plate, counterbored r4.5. A fillet of 2 on
    // the counterbore's top rim opens that rim to 6.5, half a millimetre past
    // the boss wall, so the blend would cut through the boss side. OCCT
    // refuses the feature (`StdFail_NotDone`) and calls the shape this kernel
    // used to write invalid, with a self-intersecting wire on the boss top.
    let plate = make_box(at(135.0, 65.0, 7.0), at(-67.5, -32.5, 0.0)).unwrap();
    let boss = make_cylinder(6.0, 10.0, at(-19.0, 0.0, 7.0), Vec3::Z).unwrap();
    let fused = boolean(BooleanOp::Fuse, &plate, &[boss]).unwrap();
    let recess = make_cylinder(4.5, 3.5, at(-19.0, 0.0, 14.5), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &fused, &[recess]).unwrap();
    let refused = fillet_edge(&cut, 2.0, at(-23.5, 0.0, 17.0));
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(detail.contains("does not fit"), "{detail}");
}

#[test]
fn a_chamfer_that_reaches_the_boss_wall_refuses() {
    // p22_00328: a 1.5 mm drill through an r4 boss. A chamfer of 2.5 on the
    // drill's top rim opens it to exactly 4.0, the boss radius, so the boss top
    // would keep a zero-width ring between the chamfer and the wall. OCCT
    // refuses this feature and calls the old shape invalid (`Invalid
    // imbrication of wires`).
    let plate = make_box(at(140.0, 60.0, 6.5), at(-70.0, -30.0, 0.0)).unwrap();
    let boss = make_cylinder(4.0, 13.0, at(-11.5, 11.5, 6.5), Vec3::Z).unwrap();
    let fused = boolean(BooleanOp::Fuse, &plate, &[boss]).unwrap();
    let drill = make_cylinder(1.5, 21.5, at(-11.5, 11.5, -1.0), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &fused, &[drill]).unwrap();
    let refused = chamfer_edge(&cut, 2.5, at(-13.0, 11.5, 19.5));
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(detail.contains("does not fit"), "{detail}");
}

#[test]
fn a_fillet_between_two_holes_that_touch_refuses() {
    // p23_00077: two r2.5 holes with centres 7 mm apart. A fillet of 2 on one
    // bottom rim opens it to 4.5, exactly reaching the neighbour's wall
    // (4.5 + 2.5 = 7), so the bottom face would be pinched to a point. OCCT
    // completes this blend but its own BOP check calls the pinched face
    // invalid, so the conservative answer here is to refuse.
    let plate = make_box(at(80.0, 50.0, 4.5), at(-40.0, -25.0, 0.0)).unwrap();
    let first = make_cylinder(2.5, 6.5, at(0.0, 0.0, -1.0), Vec3::Z).unwrap();
    let second = make_cylinder(2.5, 6.5, at(4.949747, -4.949747, -1.0), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &plate, &[first, second]).unwrap();
    let refused = fillet_edge(&cut, 2.0, at(2.449747, -4.949747, 0.0));
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(detail.contains("does not fit"), "{detail}");
}

#[test]
fn a_fillet_wider_than_the_boss_top_ring_refuses() {
    // p24_00436: a boss with a counterbore leaves a 1.5 mm ring on its top. A
    // fillet of 2.5 on the boss's outer top rim reaches 2.5 inward, past the
    // counterbore's 3.5 mm rim, so the ring would be crossed. OCCT refuses the
    // whole feature too (`StdFail_NotDone`).
    let plate = make_box(at(20.0, 20.0, 4.0), at(0.0, 0.0, 0.0)).unwrap();
    let boss = make_cylinder(5.0, 5.0, at(10.0, 10.0, 4.0), Vec3::Z).unwrap();
    let fused = boolean(BooleanOp::Fuse, &plate, &[boss]).unwrap();
    let counterbore = make_cylinder(3.5, 2.0, at(10.0, 10.0, 7.0), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &fused, &[counterbore]).unwrap();
    // Thirty degrees off the seam, so the selector names only the outer rim.
    let refused = fillet_edge(&cut, 2.5, at(10.0 + 5.0 * 3.0f64.sqrt() / 2.0, 12.5, 9.0));
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(detail.contains("does not fit"), "{detail}");
}

#[test]
fn a_counterbore_rim_fillet_wider_than_the_boss_wall_refuses() {
    // p29_00330: a 4.5 mm counterbore in a 5.5 mm boss leaves a 1 mm wall. A
    // fillet of 1.5 on the counterbore's top rim opens it to exactly 6.0,
    // half a millimetre past the boss wall. OCCT refuses the feature.
    let plate = make_box(at(20.0, 20.0, 4.0), at(0.0, 0.0, 0.0)).unwrap();
    let boss = make_cylinder(5.5, 5.0, at(10.0, 10.0, 4.0), Vec3::Z).unwrap();
    let fused = boolean(BooleanOp::Fuse, &plate, &[boss]).unwrap();
    let counterbore = make_cylinder(4.5, 2.0, at(10.0, 10.0, 7.0), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &fused, &[counterbore]).unwrap();
    let refused = fillet_edge(&cut, 1.5, at(10.0 + 4.5 * 3.0f64.sqrt() / 2.0, 12.25, 9.0));
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(detail.contains("does not fit"), "{detail}");
}

#[test]
fn a_fillet_that_fills_the_counterbore_shoulder_refuses() {
    // p21_00467: an r4 drill with an r5.5 counterbore leaves a 1.5 mm shoulder
    // ring, and a fillet of 1.5 on the shoulder's inner rim fills the ring
    // corner to corner, leaving the shoulder no flat at all. OCCT refuses the
    // feature (`StdFail_NotDone`) and calls the old shape invalid.
    let plate = make_box(at(20.0, 20.0, 6.0), at(-10.0, -10.0, 0.0)).unwrap();
    let drill = make_cylinder(4.0, 10.0, at(0.0, 0.0, -1.0), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &plate, &[drill]).unwrap();
    let counterbore = make_cylinder(5.5, 2.0, at(0.0, 0.0, 4.0), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &cut, &[counterbore]).unwrap();
    // Thirty degrees off the seam, so the selector names only the shoulder's
    // inner circle.
    let refused = fillet_edge(&cut, 1.5, at(2.0 * 3.0f64.sqrt(), 2.0, 4.0));
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(detail.contains("does not fit"), "{detail}");
}

#[test]
fn roundings_that_meet_across_a_narrow_face_are_a_size_refusal() {
    // The tutorial's plate: 60 x 40 x 5, rounded on all four vertical edges.
    // Each 21 mm rounding alone fits on the 40 mm side, but two of them need
    // 42 mm, so the second would reach past the cylinder of the first. That is
    // a radius too large for the face (FILLET_TOO_LARGE), not a missing blend
    // patch: the cylinder it meets is this feature's own earlier blend.
    let plate = make_box(at(60.0, 40.0, 5.0), Vec3::ZERO).unwrap();
    let refused = fillet_edges(
        &plate,
        21.0,
        &[
            at(60.0, 0.0, 2.5),
            at(60.0, 40.0, 2.5),
            at(0.0, 40.0, 2.5),
            at(0.0, 0.0, 2.5),
        ],
    );
    let Err(ShapeError::InvalidParameter { name, .. }) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(name, "radius");
}

#[test]
fn a_cut_tangent_to_an_inside_rounding_builds_the_exact_l() {
    // The X motor mount's alternate order: fillet the inside corner of an L
    // first, then cut the relief box whose walls are the L's own two walls, so
    // both walls are tangent to the 1.5 mm rounding. The box removes exactly
    // the material the rounding added: a 10 x 20 x 10 plus 20 x 10 x 10 L
    // (3000 mm3) with a 1.5 mm inside fillet is 3004.828541 mm3, and the cut
    // brings it back to 3000 mm3, 1400 mm2, one valid solid, as OCCT builds
    // it. The rounding's cylinder patch has no kept boundary at all, so the
    // cut drops it instead of keeping a zero-width sliver; earlier this was
    // refused because an empty kept patch was read as the complement of its
    // boundary loop.
    let arm = make_box(at(10.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let cheek = make_box(at(20.0, 10.0, 10.0), at(0.0, 10.0, 0.0)).unwrap();
    let l = boolean(BooleanOp::Fuse, &arm, &[cheek]).unwrap();
    let filleted = fillet_edge(&l, 1.5, at(10.0, 10.0, 5.0)).unwrap();
    let added = validate(&filleted).unwrap();
    // The quarter-round bump: r^2 (1 - pi/4) over the 10 mm corner.
    assert_close(
        added.volume,
        3000.0 + 10.0 * 1.5 * 1.5 * (1.0 - PI / 4.0),
        "filleted volume",
    );
    let relief = make_box(at(12.0, 11.0, 12.0), at(10.0, -1.0, -1.0)).unwrap();
    let cut = boolean(BooleanOp::Cut, &filleted, &[relief]).unwrap();
    let mass = validate(&cut).unwrap();
    assert_eq!(cut.solids().len(), 1);
    assert_close(mass.volume, 3000.0, "cut volume");
    assert_close(mass.area, 1400.0, "cut area");
    assert!(
        cut.faces()
            .iter()
            .all(|face| matches!(face.surface, FaceSurface::Plane(_))),
        "the cut removes the whole quarter-round cylinder face"
    );
}

#[test]
fn a_groove_tangent_to_the_bottom_splits_and_both_pieces_fillet() {
    // p64_00037: a 35 x 39 x 9.5 plate with a radius-6.5 groove whose axis
    // is at z = 6.5, so the groove bottom is tangent to the plate's bottom
    // plane at x = 17.5. The cut leaves two solids touching along that
    // tangent line, and the two top edges of the groove are rounded in one
    // call. FreeCAD 1.1 / OpenCASCADE on the same recipe gives 2 solids,
    // volume 8843.716665373495, area 4409.464352276519 and 14 faces.
    let plate = make_box(at(35.0, 39.0, 9.5), Vec3::ZERO).unwrap();
    let groove = make_cylinder(6.5, 41.0, at(17.5, -1.0, 6.5), Vec3::Y).unwrap();
    let cut = boolean(BooleanOp::Cut, &plate, &[groove]).unwrap();
    assert_eq!(cut.solids().len(), 2, "the tangent groove splits the plate");
    assert_close(
        validate(&cut).unwrap().volume,
        8914.092578005246,
        "cut volume",
    );

    let filleted = fillet_edges(
        &cut,
        1.5,
        &[
            at(11.733718702664602, 19.5, 9.5),
            at(23.266281297335397, 19.5, 9.5),
        ],
    )
    .unwrap();
    let checked = validate(&filleted).unwrap();
    assert_eq!(filleted.solids().len(), 2);
    assert_eq!(filleted.faces().len(), 14);
    assert_close(checked.volume, 8843.716665373495, "volume");
    assert_close(checked.area, 4409.464352276519, "area");
}

#[test]
fn a_blend_names_edges_on_more_than_one_solid_of_a_split_shape() {
    // A box cut in two by a spanning box leaves two solids. Rounding one top
    // edge of each, or chamfering both, must leave both solids in the result.
    let block = make_box(at(20.0, 10.0, 10.0), Vec3::ZERO).unwrap();
    let splitter = make_box(at(2.0, 20.0, 20.0), at(9.0, -5.0, -5.0)).unwrap();
    let cut = boolean(BooleanOp::Cut, &block, &[splitter]).unwrap();
    assert_eq!(cut.solids().len(), 2);

    let filleted = fillet_edge(&cut, 1.0, at(0.0, 5.0, 10.0)).unwrap();
    assert_eq!(filleted.solids().len(), 2);
    assert_eq!(filleted.faces().len(), 13);
    let volume = 1800.0 - 10.0 * (1.0 - PI / 4.0);
    let area = 1120.0 - 2.0 * 10.0 + 1.0 * PI / 2.0 * 10.0 - 2.0 * (1.0 - PI / 4.0);
    let checked = validate(&filleted).unwrap();
    assert_close(checked.volume, volume, "filleted volume");
    assert_close(checked.area, area, "filleted area");

    let chamfered = chamfer_edges(&cut, 1.0, &[at(0.0, 5.0, 10.0), at(20.0, 5.0, 10.0)]).unwrap();
    assert_eq!(chamfered.solids().len(), 2);
    assert_eq!(chamfered.faces().len(), 14);
    let checked = validate(&chamfered).unwrap();
    assert_close(checked.volume, 1800.0 - 10.0, "chamfered volume");
    let per_edge = 2.0 * 10.0 - 10.0 * 2.0_f64.sqrt() + 1.0;
    assert_close(checked.area, 1120.0 - 2.0 * per_edge, "chamfered area");
}
