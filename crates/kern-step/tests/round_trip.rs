//! The phase-8 reader gate: every shape the writer can make survives a STEP
//! round trip with its surfaces, topology and mass properties intact.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_step::{ReadError, read, write};
use kern_topo::{
    BooleanOp, boolean, chamfer_edge, fillet_edge, make_box, make_cone, make_cylinder, make_prism,
    make_sphere, make_torus, measure,
};

fn round_trip(shape: &kern_topo::Shape) -> kern_topo::Shape {
    let text = write(shape).unwrap();
    read(&text).unwrap()
}

fn surface_kinds(shape: &kern_topo::Shape) -> Vec<&'static str> {
    let mut kinds: Vec<&'static str> = shape
        .faces()
        .iter()
        .map(|face| face.surface.kind())
        .collect();
    kinds.sort_unstable();
    kinds
}

fn assert_same_shape(before: &kern_topo::Shape, after: &kern_topo::Shape, tolerance: f64) {
    assert_eq!(before.solid_count(), after.solid_count(), "solid count");
    assert_eq!(before.faces().len(), after.faces().len(), "face count");
    assert_eq!(before.edges().len(), after.edges().len(), "edge count");
    assert_eq!(
        before.vertices().len(),
        after.vertices().len(),
        "vertex count"
    );
    assert_eq!(surface_kinds(before), surface_kinds(after), "surface kinds");
    let one = measure(before).unwrap();
    let two = measure(after).unwrap();
    let volume_error = (one.volume - two.volume).abs() / one.volume.max(1.0);
    let area_error = (one.area - two.area).abs() / one.area.max(1.0);
    assert!(
        volume_error <= tolerance,
        "volume {} became {} ({volume_error:e})",
        one.volume,
        two.volume
    );
    assert!(
        area_error <= tolerance,
        "area {} became {} ({area_error:e})",
        one.area,
        two.area
    );
}

#[test]
fn a_box_round_trips() {
    let shape = make_box(Vec3::new(40.0, 30.0, 3.0), Vec3::new(1.0, 2.0, 3.0)).unwrap();
    assert_same_shape(&shape, &round_trip(&shape), 1e-9);
}

#[test]
fn an_extruded_circle_is_read_as_the_same_cylinder() {
    // OCCT may write the wall of a plain cylinder as the circle swept along
    // its own normal instead of as CYLINDRICAL_SURFACE. The fixture is the
    // judge's own cylinder with only that one surface entity changed.
    let shape = read(include_str!("data/extruded_circle_cylinder.step")).unwrap();
    let expected = make_cylinder(5.0, 10.0, Vec3::new(1.0, 2.0, 3.0), Vec3::Z).unwrap();
    assert_same_shape(&expected, &shape, 1e-9);
}

#[test]
fn a_slanted_cylinder_round_trips() {
    let shape = make_cylinder(
        5.0,
        10.0,
        Vec3::new(1.0, 2.0, -4.0),
        Vec3::new(1.0, 1.0, 1.0),
    )
    .unwrap();
    assert_same_shape(&shape, &round_trip(&shape), 1e-6);
}

#[test]
fn a_cone_with_two_radii_round_trips() {
    let shape = make_cone(
        5.0,
        2.0,
        10.0,
        Vec3::new(-3.0, 1.0, 0.0),
        Vec3::new(0.0, 1.0, 2.0),
    )
    .unwrap();
    assert_same_shape(&shape, &round_trip(&shape), 1e-6);
}

#[test]
fn a_cone_with_an_apex_round_trips() {
    let shape = make_cone(5.0, 0.0, 10.0, Vec3::ZERO, Vec3::Z).unwrap();
    assert_same_shape(&shape, &round_trip(&shape), 1e-6);
}

#[test]
fn a_sphere_round_trips() {
    let shape = make_sphere(5.0, Vec3::new(2.0, -3.0, 4.0)).unwrap();
    assert_same_shape(&shape, &round_trip(&shape), 1e-9);
}

#[test]
fn a_tilted_sphere_lens_round_trips() {
    // Each cap is bounded by a loop that winds once about a chart pole. The
    // reader has to recognise the seam again on the circle it rebuilds, or the
    // re-read lens would measure the thin chart band instead of the cap.
    let first = make_sphere(5.0, Vec3::ZERO).unwrap();
    let second = make_sphere(7.0, Vec3::new(3.6, 0.0, 4.8)).unwrap();
    let lens = boolean(BooleanOp::Common, &first, &[second]).unwrap();
    assert_same_shape(&lens, &round_trip(&lens), 1e-6);
    let after = round_trip(&lens);
    let mass = measure(&after).unwrap();
    let expected = 84.0 * std::f64::consts::PI;
    assert!(
        (mass.volume - expected).abs() <= 1e-6 * expected,
        "the re-read lens measures {} instead of {expected}",
        mass.volume
    );
}

#[test]
fn a_torus_round_trips() {
    let shape = make_torus(
        10.0,
        2.0,
        Vec3::new(1.0, 1.0, 1.0),
        Vec3::new(0.0, 1.0, 0.0),
    )
    .unwrap();
    assert_same_shape(&shape, &round_trip(&shape), 1e-9);
}

#[test]
fn an_l_shaped_prism_round_trips() {
    let polygon = [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(10.0, 0.0, 0.0),
        Vec3::new(10.0, 6.0, 0.0),
        Vec3::new(4.0, 6.0, 0.0),
        Vec3::new(4.0, 3.0, 0.0),
        Vec3::new(0.0, 3.0, 0.0),
    ];
    let shape = make_prism(&polygon, Vec3::new(0.0, 0.0, 5.0)).unwrap();
    assert_same_shape(&shape, &round_trip(&shape), 1e-9);
}

#[test]
fn a_plate_with_a_hole_round_trips() {
    let plate = make_box(Vec3::new(20.0, 20.0, 2.0), Vec3::new(-10.0, -10.0, 0.0)).unwrap();
    let drill = make_cylinder(3.0, 6.0, Vec3::new(0.0, 0.0, -2.0), Vec3::Z).unwrap();
    let shape = boolean(BooleanOp::Cut, &plate, &[drill]).unwrap();
    // The hole boundary is a chord polygon in the stored region, so the
    // internal quadrature is a few parts in 10^5 off; the STEP file keeps the
    // exact circle. The tolerance only has to cover that approximation.
    assert_same_shape(&shape, &round_trip(&shape), 2e-4);
}

#[test]
fn the_oval_of_two_unequal_perpendicular_holes_round_trips() {
    // The cut leaves quartic intersection curves; each kept arc becomes an
    // interpolating B-spline edge, which the reader has to rebuild.
    let block = make_box(Vec3::new(20.0, 20.0, 20.0), Vec3::new(-10.0, -10.0, -10.0)).unwrap();
    let along_x = make_cylinder(2.0, 30.0, Vec3::new(-15.0, 0.0, 0.0), Vec3::X).unwrap();
    let along_z = make_cylinder(3.0, 30.0, Vec3::new(0.0, 0.0, -15.0), Vec3::Z).unwrap();
    let shape = boolean(BooleanOp::Cut, &block, &[along_x, along_z]).unwrap();
    assert!(
        shape
            .edges()
            .iter()
            .any(|edge| matches!(edge.curve, kern_topo::EdgeCurve::BSpline(_)))
    );
    // Before reading, the face regions were sampled from the exact CSG curves
    // at a finer rate; after reading they are rebuilt from the written wires.
    assert_same_shape(&shape, &round_trip(&shape), 5e-3);
}

#[test]
fn a_lone_sphere_and_a_lone_torus_keep_their_whole_faces() {
    for shape in [
        make_sphere(2.0, Vec3::ZERO).unwrap(),
        make_torus(5.0, 1.0, Vec3::ZERO, Vec3::Z).unwrap(),
    ] {
        let after = round_trip(&shape);
        assert_eq!(after.faces().len(), 1);
        assert!(matches!(
            after.faces()[0].domain,
            kern_topo::FaceDomain::Whole
        ));
    }
}

#[test]
fn a_cylinder_keeps_disk_caps() {
    let shape = make_cylinder(5.0, 10.0, Vec3::ZERO, Vec3::Z).unwrap();
    let after = round_trip(&shape);
    let disks = after
        .faces()
        .iter()
        .filter(|face| matches!(face.domain, kern_topo::FaceDomain::Disk { .. }))
        .count();
    assert_eq!(disks, 2, "the two flat caps must stay exact disks");
}

#[test]
fn a_filleted_rim_round_trips() {
    // The fillet round a whole circular rim is a torus band bounded by two
    // latitude circles and nothing else. Read as a trim, those two chart lines
    // enclose no area and the re-read face loses its material; the band is a
    // chart rectangle.
    let shape = make_cylinder(12.0, 8.0, Vec3::ZERO, Vec3::Z).unwrap();
    let rounded = fillet_edge(&shape, 3.0, Vec3::new(-12.0, 0.0, 8.0)).unwrap();
    assert!(
        rounded
            .faces()
            .iter()
            .any(|face| matches!(face.surface, kern_topo::FaceSurface::Torus(_))),
        "the fillet must make a torus band"
    );
    assert_same_shape(&rounded, &round_trip(&rounded), 1e-6);
}

#[test]
fn a_chamfered_hole_round_trips() {
    // The chamfer round a whole circular hole is a cone band bounded by two
    // latitude circles and nothing else. Read as a trim, those two chart lines
    // enclose no area and the mass gate refuses the re-read face; the band is a
    // chart rectangle.
    let plate = make_box(Vec3::new(20.0, 20.0, 6.0), Vec3::new(-10.0, -10.0, 0.0)).unwrap();
    let drill = make_cylinder(3.0, 8.0, Vec3::new(0.0, 0.0, -1.0), Vec3::Z).unwrap();
    let holed = boolean(BooleanOp::Cut, &plate, &[drill]).unwrap();
    let beveled = chamfer_edge(&holed, 1.0, Vec3::new(-3.0, 0.0, 0.0)).unwrap();
    assert!(
        beveled
            .faces()
            .iter()
            .any(|face| matches!(face.surface, kern_topo::FaceSurface::Cone(_))),
        "the chamfer must make a cone band"
    );
    assert_same_shape(&beveled, &round_trip(&beveled), 1e-6);
}

#[test]
fn a_dome_bored_from_the_top_round_trips() {
    // The outer surface of a hemisphere with a hole cut into its top is the
    // part of the sphere between the equator and the hole's rim: two latitude
    // circles and nothing else. That is a chart rectangle, not a trim; read as
    // a trim, the two loops each wind a whole turn and the winding rule refused
    // the whole solid, so kern could not open a file it had just written.
    let sphere = make_sphere(20.0, Vec3::ZERO).unwrap();
    let half = make_box(Vec3::new(50.0, 50.0, 25.0), Vec3::new(-25.0, -25.0, 0.0)).unwrap();
    let dome = boolean(BooleanOp::Common, &sphere, &[half]).unwrap();
    let drill = make_cylinder(3.0, 15.0, Vec3::new(0.0, 0.0, 10.0), Vec3::Z).unwrap();
    let bored = boolean(BooleanOp::Cut, &dome, &[drill]).unwrap();
    assert_same_shape(&bored, &round_trip(&bored), 1e-6);
}

#[test]
fn a_groove_cut_by_a_coaxial_torus_round_trips() {
    // The groove face is a torus band bounded by the two latitude circles
    // where the tube meets the cylinder. Those two circles also bound the
    // narrow band through the tube's outer equator, which is air here, so the
    // reader has to use the wires' direction to pick the wide band that
    // carries the material. Picking the wrong one leaves the face off the
    // solid's boundary and the file is refused.
    let disc = make_cylinder(10.0, 12.0, Vec3::ZERO, Vec3::Z).unwrap();
    let groove = make_torus(9.5, 2.0, Vec3::new(0.0, 0.0, 6.0), Vec3::Z).unwrap();
    let shape = boolean(BooleanOp::Cut, &disc, &[groove]).unwrap();
    assert_same_shape(&shape, &round_trip(&shape), 2e-4);
}

#[test]
fn a_mug_handle_torus_band_round_trips() {
    // The kept half of the handle ring is bounded by two circles that each wind
    // the tube angle once. STEP writes both circles as closed wires; read as
    // flat chart polygons they are slivers at the seam, so the reader has to
    // rebuild the band between them or the re-read mug loses the handle.
    let body = make_cylinder(40.0, 90.0, Vec3::ZERO, Vec3::Z).unwrap();
    let cup = kern_topo::shell_face(&body, 3.0, Vec3::new(0.0, 0.0, 90.0)).unwrap();
    let ring = make_torus(25.0, 5.0, Vec3::new(40.0, 0.0, 45.0), Vec3::Y).unwrap();
    let keep = make_box(Vec3::new(40.0, 20.0, 90.0), Vec3::new(38.0, -10.0, 0.0)).unwrap();
    let handle = boolean(BooleanOp::Common, &ring, &[keep]).unwrap();
    let mug = boolean(BooleanOp::Fuse, &cup, &[handle]).unwrap();
    assert_same_shape(&mug, &round_trip(&mug), 1e-6);
}

#[test]
fn a_grip_knob_torus_band_round_trips() {
    // The rim fillet is a quarter torus band whose two boundary loops each wind
    // the ring angle once (the eight grip cuts scallop one of them). Read as
    // flat chart polygons they enclose no area, so the reader has to rebuild
    // the strip; without it the file was refused outright.
    let body = make_cylinder(15.0, 12.0, Vec3::ZERO, Vec3::Z).unwrap();
    let filleted =
        fillet_edge(&body, 2.0, Vec3::new(8.104534588022, 12.622064772118, 12.0)).unwrap();
    let grips = [
        Vec3::new(15.877078561028, 3.21844315888, -2.0),
        Vec3::new(8.951006933427, 13.502572898442, -2.0),
        Vec3::new(-3.21844315888, 15.877078561028, -2.0),
        Vec3::new(-13.502572898442, 8.951006933427, -2.0),
        Vec3::new(-15.877078561028, -3.21844315888, -2.0),
        Vec3::new(-8.951006933427, -13.502572898442, -2.0),
        Vec3::new(3.21844315888, -15.877078561028, -2.0),
        Vec3::new(13.502572898442, -8.951006933427, -2.0),
    ];
    let tools: Vec<kern_topo::Shape> = grips
        .iter()
        .map(|&corner| make_cylinder(2.0, 20.0, corner, Vec3::Z).unwrap())
        .collect();
    let scalloped = boolean(BooleanOp::Cut, &filleted, &tools).unwrap();
    let bore = make_cylinder(3.0, 10.0, Vec3::new(0.0, 0.0, -1.0), Vec3::Z).unwrap();
    let keyway = make_box(Vec3::new(8.0, 6.4, 14.0), Vec3::new(-4.0, -4.0, -2.0)).unwrap();
    let hole = boolean(BooleanOp::Common, &bore, &[keyway]).unwrap();
    let knob = boolean(BooleanOp::Cut, &scalloped, &[hole]).unwrap();
    assert_same_shape(&knob, &round_trip(&knob), 1e-6);
}

#[test]
fn a_cone_that_grazes_the_top_face_round_trips() {
    // A cone r 2 to r 5 along +Y grazes the top face z = 10 at one point. The
    // exact hyperbola on the top plane is split at that vertex, the top face
    // splits in two and the cone's base circle touches the cut wire at the
    // same vertex. FreeCAD 1.1.4 reads the same recipe back as one valid solid
    // of 8 faces, 18 edges and 11 vertices with volume 3329.3921658275544.
    let block = make_box(Vec3::new(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let groove = make_cone(2.0, 5.0, 20.0, Vec3::new(10.0, 0.0, 8.0), Vec3::Y).unwrap();
    let shape = boolean(BooleanOp::Cut, &block, &[groove]).unwrap();
    assert_eq!(shape.faces().len(), 8, "face count");
    assert_eq!(shape.edges().len(), 18, "edge count");
    assert_eq!(shape.vertices().len(), 11, "vertex count");
    let text = write(&shape).unwrap();
    assert_eq!(
        text.matches("HYPERBOLA('',").count(),
        2,
        "the split hyperbola must be written as two exact halves"
    );
    let after = read(&text).unwrap();
    assert_same_shape(&shape, &after, 1e-6);
    let mass = measure(&after).unwrap();
    // FreeCAD 1.1 / OCCT 7.8.1 direct build of the same cut.
    let occt_direct = 3329.3921658275544;
    let relative = (mass.volume - occt_direct).abs() / occt_direct;
    assert!(
        relative <= 1e-6,
        "the round trip volume {} is {relative:e} from OCCT's direct {occt_direct}",
        mass.volume
    );
}

#[test]
fn a_cone_breakout_writes_the_exact_hyperbola_and_round_trips() {
    // The cone-plane crossing is an exact hyperbola, so the boolean itself
    // carries the hyperbola edge (not a traced cubic B-spline through hundreds
    // of points), and the file carries HYPERBOLA plus the two latitude CIRCLEs
    // and nothing traced.
    let plate = make_box(Vec3::new(30.0, 30.0, 13.5), Vec3::ZERO).unwrap();
    let hole = make_cone(2.0, 5.5, 32.0, Vec3::new(26.5, -1.0, 6.0), Vec3::Y).unwrap();
    let shape = boolean(BooleanOp::Cut, &plate, &[hole]).unwrap();
    assert!(
        shape.edges().iter().any(|edge| matches!(
            edge.curve,
            kern_topo::EdgeCurve::Hyperbola(_) | kern_topo::EdgeCurve::Parabola(_)
        )),
        "the boolean must keep the cone-plane crossing as an exact conic"
    );
    assert!(
        !shape
            .edges()
            .iter()
            .any(|edge| matches!(edge.curve, kern_topo::EdgeCurve::BSpline(_))),
        "the cone-plane crossing must not be traced as a spline"
    );
    let text = write(&shape).unwrap();
    assert!(
        text.contains("HYPERBOLA('',"),
        "no exact hyperbola in the file"
    );
    assert!(
        !text.contains("B_SPLINE_CURVE"),
        "the cone-plane crossing must not be exported as a spline"
    );
    assert!(text.len() < 20_000, "the file grew to {} bytes", text.len());
    let after = read(&text).unwrap();
    assert_same_shape(&shape, &after, 2e-8);
    let mass = measure(&after).unwrap();
    // FreeCAD 1.1 / OCCT 7.8.1 direct build of the same cut.
    let occt_direct = 10811.487922031969;
    let relative = (mass.volume - occt_direct).abs() / occt_direct;
    assert!(
        relative <= 1e-9,
        "the round trip volume {} is {relative:e} from OCCT's direct {occt_direct}",
        mass.volume
    );
}

#[test]
fn a_cone_grazing_the_top_face_round_trips() {
    // The small circle of the groove touches z = 10 at one point, so the top
    // plane splits into two lobes there and the cone face is bounded by one
    // wire that includes the full small circle at the tangency vertex. The
    // written file must keep the exact conics and read back to the same solid.
    let block = make_box(Vec3::new(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let groove = make_cone(2.0, 5.0, 20.0, Vec3::new(10.0, 0.0, 8.0), Vec3::Y).unwrap();
    let shape = boolean(BooleanOp::Cut, &block, &[groove]).unwrap();
    assert!(
        shape
            .faces()
            .iter()
            .any(|face| matches!(face.surface, kern_topo::FaceSurface::Cone(_)))
    );
    let text = write(&shape).unwrap();
    assert!(
        text.contains("HYPERBOLA('',"),
        "no exact hyperbola in the file"
    );
    assert!(
        !text.contains("B_SPLINE_CURVE"),
        "the cone-plane crossing must not be exported as a spline"
    );
    let after = read(&text).unwrap();
    let mass = measure(&after).unwrap();
    // FreeCAD 1.1.4 / OCCT 7.8.1 direct build of the same cut.
    let (volume, area) = (3329.3921658275544, 1728.892661931284);
    assert!(
        (mass.volume - volume).abs() <= 1e-9 * volume,
        "round trip volume {} differs from OCCT's {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-9 * area,
        "round trip area {} differs from OCCT's {area}",
        mass.area
    );
}

#[test]
fn a_hyperbola_edge_across_its_vertex_is_split_in_the_file() {
    // A box fused onto a cone leaves the cone cut by the box side plane as one
    // hyperbola arc from y = -7 to y = +7 that passes through the hyperbola's
    // own vertex at y = 0. OCCT's STEP reader turns a whole hyperbola edge
    // into a 2D curve on the cone face, and across the vertex that conversion
    // drifts further from the surface than the file's tolerance allows, so
    // OCCT's BOP check rejects the solid (`xh03_feed_scoop`). Export splits the
    // edge at the vertex, as OCCT's own writer does, so each half stays
    // accurate and the BOP check is clean.
    let cone = make_cone(30.0, 45.0, 50.0, Vec3::ZERO, Vec3::Z).unwrap();
    let handle = make_box(Vec3::new(58.1, 14.0, 8.0), Vec3::new(41.9, -7.0, 38.0)).unwrap();
    let shape = boolean(BooleanOp::Fuse, &cone, &[handle]).unwrap();
    assert!(
        shape
            .edges()
            .iter()
            .any(|edge| matches!(edge.curve, kern_topo::EdgeCurve::BSpline(_))),
        "the boolean must still trace the cone-plane crossing as a spline"
    );
    let text = write(&shape).unwrap();
    assert!(
        text.contains("HYPERBOLA('',"),
        "no exact hyperbola in the file"
    );
    assert!(
        !text.contains("B_SPLINE_CURVE"),
        "the cone-plane crossings must not be exported as splines"
    );
    assert_eq!(
        text.matches("VERTEX_POINT('',").count(),
        shape.vertices().len() + 1,
        "the hyperbola arc across its vertex must be split at the vertex"
    );
    assert_eq!(
        text.matches("EDGE_CURVE('',").count(),
        shape.edges().len() + 1,
        "the split arc is two edges sharing the one hyperbola curve"
    );
    let after = read(&text).unwrap();
    let mass = measure(&after).unwrap();
    // FreeCAD 1.1 / OCCT 7.8.1 direct build of the same fuse.
    let occt_volume = 230276.817418676;
    let occt_area = 24076.3347600707;
    let volume_error = (mass.volume - occt_volume).abs() / occt_volume;
    let area_error = (mass.area - occt_area).abs() / occt_area;
    assert!(
        volume_error <= 1e-9,
        "the round trip volume {} is {volume_error:e} from OCCT's direct {occt_volume}",
        mass.volume
    );
    assert!(
        area_error <= 1e-9,
        "the round trip area {} is {area_error:e} from OCCT's direct {occt_area}",
        mass.area
    );
}

#[test]
fn cone_cuts_through_faces_keep_exact_conics_and_round_trip() {
    // A cone cut through a box face keeps its crossing with each plane as an
    // exact conic. Twenty-seven placements cover the tangency cases (a groove
    // whose small rim grazes a top edge or corner, or a side face) and the
    // transverse ones (a hole opening through a face in a circle or ellipse),
    // on every face and along tilted axes. Each written STEP reads back in
    // FreeCAD 1.1.4 / OCCT 7.8.1 with `isValid() == True`; the volume and area
    // below are FreeCAD's direct build of the same cut.
    type ConeCase = (&'static str, f64, f64, f64, [f64; 3], [f64; 3], f64, f64);
    let h = std::f64::consts::FRAC_1_SQRT_2;
    let cases: [ConeCase; 27] = [
        (
            "ytop_x10",
            2.0,
            5.0,
            20.0,
            [10.0, 0.0, 8.0],
            [0.0, 1.0, 0.0],
            3329.3921658275544,
            1728.892661931284,
        ),
        (
            "ytop_x6",
            2.0,
            5.0,
            20.0,
            [6.0, 0.0, 8.0],
            [0.0, 1.0, 0.0],
            3329.392165827575,
            1728.8926619312747,
        ),
        (
            "ytop_x14",
            2.0,
            5.0,
            20.0,
            [14.0, 0.0, 8.0],
            [0.0, 1.0, 0.0],
            3329.392165827552,
            1728.892661931285,
        ),
        (
            "ytop_r15",
            1.5,
            4.5,
            22.0,
            [9.0, 0.0, 8.5],
            [0.0, 1.0, 0.0],
            3560.3561150780147,
            1705.2065691461198,
        ),
        (
            "ytop_r25",
            2.5,
            6.0,
            18.0,
            [11.0, 0.0, 7.5],
            [0.0, 1.0, 0.0],
            3103.6269035437026,
            1892.5381057168092,
        ),
        (
            "ytop_ang1",
            2.0,
            5.0,
            21.0,
            [10.0, 0.0, 8.0],
            [0.6, 0.8, 0.0],
            3511.657268957678,
            1696.0452584834493,
        ),
        (
            "ytop_ang2",
            2.0,
            5.0,
            23.0,
            [5.0, 0.0, 8.0],
            [0.5, 0.866025403784439, 0.0],
            3266.4824594690745,
            1795.938812748227,
        ),
        (
            "ybot_x10",
            2.0,
            5.0,
            20.0,
            [10.0, 20.0, 8.0],
            [0.0, -1.0, 0.0],
            3329.3921658201652,
            1728.8926619369388,
        ),
        (
            "ybot_ang",
            2.0,
            4.0,
            22.0,
            [14.0, 20.0, 8.0],
            [-0.4, -0.916515138991168, 0.0],
            3457.201425604821,
            1794.5477996652446,
        ),
        (
            "xtop_y10",
            2.0,
            5.0,
            20.0,
            [0.0, 10.0, 8.0],
            [1.0, 0.0, 0.0],
            3329.3921658275535,
            1728.892661931284,
        ),
        (
            "xtop_ang",
            2.0,
            5.0,
            22.0,
            [0.0, 7.0, 8.0],
            [0.9, 0.435889894354067, 0.0],
            3292.8526168786825,
            1788.41207919428,
        ),
        (
            "xbot_y10",
            2.0,
            5.0,
            20.0,
            [20.0, 10.0, 8.0],
            [-1.0, 0.0, 0.0],
            3329.3921658201652,
            1728.892661936939,
        ),
        (
            "xbot_ang",
            2.0,
            5.0,
            22.0,
            [20.0, 13.0, 8.0],
            [-0.8, 0.6, 0.0],
            3724.564728268942,
            1653.9681728863295,
        ),
        (
            "corner_00",
            2.0,
            5.0,
            20.0,
            [0.0, 0.0, 8.0],
            [h, h, 0.0],
            3342.3259678254217,
            1817.6743844682787,
        ),
        (
            "corner_200",
            2.0,
            5.0,
            20.0,
            [20.0, 0.0, 8.0],
            [-h, h, 0.0],
            3342.3259678253653,
            1817.6743844683144,
        ),
        (
            "corner_020",
            2.0,
            5.0,
            20.0,
            [0.0, 20.0, 8.0],
            [h, -h, 0.0],
            3342.3259678253794,
            1817.6743844683083,
        ),
        (
            "corner_2020",
            2.0,
            5.0,
            20.0,
            [20.0, 20.0, 8.0],
            [-h, -h, 0.0],
            3342.3259678253644,
            1817.6743844683178,
        ),
        (
            "ytop_r1",
            1.0,
            3.0,
            24.0,
            [10.0, 0.0, 9.0],
            [0.0, 1.0, 0.0],
            3818.071167752443,
            1680.3775990398617,
        ),
        (
            "ytop_r3",
            3.0,
            6.0,
            20.0,
            [10.0, 0.0, 7.0],
            [0.0, 1.0, 0.0],
            2846.511190046949,
            1774.669938677765,
        ),
        (
            "ytop_thin",
            1.5,
            2.5,
            24.0,
            [10.0, 0.0, 8.5],
            [0.0, 1.0, 0.0],
            3781.419245344135,
            1723.7251721861053,
        ),
        (
            "side_tan_y0",
            2.0,
            5.0,
            20.0,
            [5.0, -2.0, 5.0],
            [1.0, 0.0, 0.0],
            3932.6408081672453,
            1599.7429080509569,
        ),
        (
            "side_tan_x0",
            2.0,
            5.0,
            20.0,
            [-2.0, 5.0, 5.0],
            [0.0, 1.0, 0.0],
            3932.6408081672416,
            1599.742908050952,
        ),
        (
            "vert_top",
            2.0,
            4.0,
            10.0,
            [10.0, 10.0, 5.0],
            [0.0, 0.0, 1.0],
            3900.5162326363234,
            1664.3872479541212,
        ),
        (
            "vert_off",
            1.5,
            3.5,
            14.0,
            [6.0, 14.0, 2.0],
            [0.0, 0.0, 1.0],
            3889.4244871450774,
            1690.3039737271606,
        ),
        (
            "vert_big",
            3.0,
            7.0,
            10.0,
            [10.0, 10.0, 4.0],
            [0.0, h, h],
            3431.3788945617403,
            1774.9247910470358,
        ),
        (
            "tilt_yz",
            2.0,
            4.0,
            12.0,
            [10.0, 5.0, 4.0],
            [0.0, 0.447213595499958, 0.894427190999916],
            3857.7959083460237,
            1689.3591632878606,
        ),
        (
            "tilt_xz",
            2.0,
            4.0,
            24.0,
            [2.0, 10.0, 2.0],
            [0.8, 0.0, 0.6],
            3715.0091324423106,
            1782.6566141219748,
        ),
    ];
    let block = make_box(Vec3::new(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    for (name, r1, r2, height, at, dir, volume, area) in cases {
        let cone = make_cone(
            r1,
            r2,
            height,
            Vec3::new(at[0], at[1], at[2]),
            Vec3::new(dir[0], dir[1], dir[2]),
        )
        .unwrap();
        let shape = boolean(BooleanOp::Cut, &block, &[cone])
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let text = write(&shape).unwrap();
        assert!(
            !text.contains("B_SPLINE_CURVE"),
            "{name}: a cone cut was exported as a spline"
        );
        let after = read(&text).unwrap_or_else(|error| panic!("{name}: {error}"));
        let mass = measure(&after).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(
            (mass.volume - volume).abs() <= 1e-9 * volume,
            "{name}: volume {} differs from FreeCAD's {volume}",
            mass.volume
        );
        assert!(
            (mass.area - area).abs() <= 1e-9 * area,
            "{name}: area {} differs from FreeCAD's {area}",
            mass.area
        );
    }
}

#[test]
fn junk_is_refused_without_a_shape() {
    let error = read("this is not a STEP file").unwrap_err();
    assert!(matches!(error, ReadError::Parse(_)), "{error}");
}

#[test]
fn an_unknown_surface_is_named() {
    let text = "\
ISO-10303-21;
HEADER;
ENDSEC;
DATA;
#1 = B_SPLINE_SURFACE('',#2,2);
#2 = CARTESIAN_POINT('',(0.,0.,0.));
#3 = VERTEX_POINT('',#2);
#4 = VERTEX_LOOP('',#3);
#5 = FACE_BOUND('',#4,.T.);
#6 = ADVANCED_FACE('',(#5),#1,.T.);
#7 = CLOSED_SHELL('',(#6));
#8 = MANIFOLD_SOLID_BREP('',#7);
ENDSEC;
END-ISO-10303-21;
";
    let error = read(text).unwrap_err();
    assert!(matches!(error, ReadError::Unsupported(_)), "{error}");
    assert!(error.to_string().contains("B-spline surface"), "{error}");
    assert!(
        error.to_string().contains("loft"),
        "the refusal should say which construction is missing: {error}"
    );
}

#[test]
fn a_tilted_boss_round_trips_after_a_scale_and_a_shift() {
    // A turned and scaled part keeps its planes and its cylinder exact, so the
    // written file describes the same surfaces rather than a mesh of them.
    let plate = make_box(Vec3::new(60.0, 40.0, 6.0), Vec3::ZERO).unwrap();
    let boss = make_cylinder(6.0, 20.0, Vec3::new(30.0, 20.0, 6.0), Vec3::Z).unwrap();
    let tilted = kern_topo::transform_shape(
        &boss,
        &kern_math::Transform::rotation_about(
            Vec3::X,
            35.0_f64.to_radians(),
            Vec3::new(30.0, 20.0, 6.0),
        )
        .unwrap(),
    )
    .unwrap();
    let body = boolean(BooleanOp::Fuse, &plate, &[tilted]).unwrap();
    let moved = kern_topo::transform_shape(
        &body,
        &kern_math::Transform::translation(Vec3::new(-10.0, 5.0, 2.0))
            .then(&kern_math::Transform::uniform_scale(1.5).unwrap()),
    )
    .unwrap();
    assert_same_shape(&moved, &round_trip(&moved), 1e-6);
}
