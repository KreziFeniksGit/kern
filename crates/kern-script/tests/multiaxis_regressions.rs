//! Regression tests for the multi-axis recipe suite (`evidence/multiaxis40`).
//!
//! Each test pins a recipe that used to be wrong or refused:
//!
//! * `m03` and `m07` cut oblique cylinders through boxes. The oval intersection
//!   parameterisation used to ignore the angle between the cylinder axis and
//!   the other surface's normal, so the hole boundary and volume came out
//!   wrong. The pinned numbers are the FreeCAD references, which now agree to
//!   better than 3e-8 relative.
//! * `m22` fuses a ball to a plate, cuts a square pocket down into the ball and
//!   drills a coaxial hole through the middle. The sphere's boundary is one
//!   winding loop plus the latitude circles left by the pocket and hole; the
//!   sphere face build must split it into the surviving strips and caps. The
//!   pinned values are the independent boundary-integral reference in
//!   `evidence/multiaxis40/analytic_ref.json`.
//! * `m24` bores two radial counterbored holes into a ball fused to a plate.
//!   A radial counterbore on a sphere is the exact curved seat now accepted:
//!   the hole axis passes through the sphere centre, so the sphere and the
//!   counterbore cylinder meet in circles. Countersinks on a sphere and
//!   off-centre counterbores stay refused by name.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::excessive_precision
)]

use kern_script::{Recipe, build_result};
use kern_topo::{measure, validate};

fn build(source: &str) -> kern_script::BuiltShape {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    build_result(&recipe).expect("the part is a valid closed solid")
}

fn refuse(source: &str) -> kern_script::KernelError {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    build_result(&recipe).expect_err("the part is refused")
}

fn assert_properties(built: &kern_script::BuiltShape, volume: f64, area: f64, tolerance: f64) {
    validate(&built.shape).expect("the part is a valid closed solid");
    let mass = measure(&built.shape).expect("the part measures");
    let volume_error = (mass.volume - volume).abs() / volume;
    assert!(
        volume_error <= tolerance,
        "volume {} should be {volume} (relative error {volume_error:e})",
        mass.volume
    );
    let area_error = (mass.area - area).abs() / area;
    assert!(
        area_error <= tolerance,
        "area {} should be {area} (relative error {area_error:e})",
        mass.area
    );
}

const M22_SPHERE_TOP_POCKET_PLATE: &str = r#"{
 "ops": [
  {"id": "plate", "op": "box", "size": [50, 40, 8], "at": [0, 0, 0]},
  {"id": "ball", "op": "sphere", "radius": 16, "at": [25, 20, 8]},
  {"id": "fused", "op": "fuse", "base": "plate", "tools": ["ball"]},
  {"id": "pocket", "op": "box", "size": [20, 20, 18], "at": [15, 10, 18]},
  {"id": "hole", "op": "cylinder", "radius": 3, "height": 50,
   "at": [25, 20, -5], "dir": [0, 0, 1]},
  {"id": "body", "op": "cut", "base": "fused", "tools": ["pocket", "hole"]}
 ],
 "result": "body"
}"#;

#[test]
fn a_ball_between_a_pocket_and_a_hole_keeps_only_its_surviving_sphere_strips() {
    let built = build(M22_SPHERE_TOP_POCKET_PLATE);
    assert_eq!(built.shape.solid_count(), 1, "one solid");
    // Independent boundary-integral reference (analytic_ref.json); FreeCAD
    // agrees to 3e-10 relative.
    assert_properties(&built, 25134.407570670377, 6913.048359196671, 1e-7);
}

const M24_SPHERE_CURVED_CBORE_HOLES: &str = r#"{
 "ops": [
  {"id": "plate", "op": "box", "size": [60, 60, 10], "at": [-30, -30, -10]},
  {"id": "ball", "op": "sphere", "radius": 20, "at": [0, 0, 0]},
  {"id": "fused", "op": "fuse", "base": "plate", "tools": ["ball"]},
  {"id": "h1", "op": "hole", "base": "fused", "diameter": 4.0,
   "face": [14.142136, 0, 14.142136],
   "positions": [[14.142136, 0, 14.142136], [-14.142136, 0, 14.142136]],
   "counterbore": {"diameter": 8, "depth": 3}},
  {"id": "bottom", "op": "cylinder", "radius": 8, "height": 20,
   "at": [0, 0, -15], "dir": [0, 0, 1]},
  {"id": "body", "op": "cut", "base": "h1", "tools": ["bottom"]}
 ],
 "result": "body"
}"#;

#[test]
fn radial_counterbores_on_a_ball_cut_exact_circular_seats() {
    let built = build(M24_SPHERE_CURVED_CBORE_HOLES);
    assert_eq!(built.shape.solid_count(), 1, "one solid");
    // FreeCAD reference; the boolean is exact up to OCCT's 3e-7 agreement.
    assert_properties(&built, 53219.73634830086, 13055.814080907074, 1e-6);
}

#[test]
fn a_countersink_or_off_centre_counterbore_on_a_sphere_is_still_refused() {
    let countersink = refuse(
        r#"{"ops": [
            {"id": "ball", "op": "sphere", "radius": 10, "at": [0, 0, 0]},
            {"id": "bore", "op": "hole", "base": "ball", "diameter": 2,
             "at": [0, 0, 10],
             "countersink": {"diameter": 4, "angle_deg": 90}}
        ], "result": "bore"}"#,
    );
    assert_eq!(countersink.code.as_str(), "NOT_IMPLEMENTED");
    assert!(
        countersink.message.contains("countersink") && countersink.message.contains("sphere"),
        "{}",
        countersink.message
    );

    let off_centre = refuse(
        r#"{"ops": [
            {"id": "ball", "op": "sphere", "radius": 10, "at": [0, 0, 0]},
            {"id": "bore", "op": "hole", "base": "ball", "diameter": 2,
             "at": [0, 0, 10], "dir": [0.2, 0, -1],
             "counterbore": {"diameter": 4, "depth": 2}}
        ], "result": "bore"}"#,
    );
    assert_eq!(off_centre.code.as_str(), "NOT_IMPLEMENTED");
    assert!(
        off_centre.message.contains("counterbore") && off_centre.message.contains("sphere"),
        "{}",
        off_centre.message
    );
}

// Round 24's two curved-face counterbore refusals are kept by name: an
// off-axis counterbore on a sphere meets it in a quartic curve, and a radial
// counterbore on a cylinder meets it in a bicylindric curve, neither of which
// is an elementary trim this kernel builds.
#[test]
fn off_axis_sphere_and_radial_cylinder_counterbores_are_refused_by_name() {
    let ball = refuse(
        r#"{"ops": [
            {"id": "ball", "op": "sphere", "radius": 10, "at": [0, 0, 10]},
            {"id": "part", "op": "hole", "base": "ball", "diameter": 4, "depth": 8,
             "at": [6, 0, 18], "dir": [0, 0, -1],
             "counterbore": {"diameter": 6, "depth": 2}}
        ], "result": "part"}"#,
    );
    assert_eq!(ball.code.as_str(), "NOT_IMPLEMENTED");
    assert!(
        ball.message.contains("counterbore") && ball.message.contains("sphere"),
        "{}",
        ball.message
    );

    let tube = refuse(
        r#"{"ops": [
            {"id": "post", "op": "cylinder", "radius": 10, "height": 20},
            {"id": "part", "op": "hole", "base": "post", "diameter": 4, "depth": 8,
             "at": [10, 0, 10], "dir": [-1, 0, 0],
             "counterbore": {"diameter": 6, "depth": 2}}
        ], "result": "part"}"#,
    );
    assert_eq!(tube.code.as_str(), "NOT_IMPLEMENTED");
    assert!(
        tube.message.contains("counterbore") && tube.message.contains("cylinder"),
        "{}",
        tube.message
    );
}

const M03_BLOCK_THREE_OBLIQUE_HOLES: &str = r#"{
 "ops": [
  {"id": "block", "op": "box", "size": [50, 50, 25], "at": [0, 0, 0]},
  {"id": "h1", "op": "cylinder", "radius": 3.0, "height": 80.0,
   "at": [-1.6666666666800012, -1.6666666666800012, -1.3333333333200006],
   "dir": [0.666666666667, 0.666666666667, 0.333333333333]},
  {"id": "h2", "op": "cylinder", "radius": 2.5, "height": 80.0,
   "at": [44.46657053568, -7.444284226160001, -0.9777136904799999],
   "dir": [-0.486664263392, 0.811107105654, 0.324442842262]},
  {"id": "h3", "op": "cylinder", "radius": 2.0, "height": 80.0,
   "at": [14.63357889304, 42.277368511640006, -22.55473702324],
   "dir": [0.259160527674, -0.431934212791, 0.863868425581]},
  {"id": "c1", "op": "cut", "base": "block", "tools": ["h1", "h2", "h3"]},
  {"id": "body", "op": "hole", "base": "c1", "diameter": 3.0,
   "at": [40, 10, 25], "counterbore": {"diameter": 6, "depth": 4}}
 ],
 "result": "body"
}"#;

#[test]
fn three_oblique_holes_through_a_block_cut_their_exact_ovals() {
    let built = build(M03_BLOCK_THREE_OBLIQUE_HOLES);
    assert_eq!(built.shape.solid_count(), 1, "one solid");
    // FreeCAD reference; agreement better than 3e-8 relative.
    assert_properties(&built, 58893.33069530049, 12418.294836881716, 1e-7);
}

const M07_CUBE_THREE_SPATIAL_PORTS: &str = r#"{
 "ops": [
  {"id": "cube", "op": "box", "size": [40, 40, 40], "at": [0, 0, 0]},
  {"id": "h1", "op": "cylinder", "radius": 2.5, "height": 70,
   "at": [-0.20725942165000077, -0.20725942165000077, -0.20725942165000077],
   "dir": [0.57735026919, 0.57735026919, 0.57735026919]},
  {"id": "h2", "op": "cylinder", "radius": 2.0, "height": 70,
   "at": [43.981604843979994, 3.212876609235, 0.8147161248299994],
   "dir": [-0.685188709828, 0.479632096879, 0.548150967862]},
  {"id": "h3", "op": "cylinder", "radius": 1.8, "height": 70,
   "at": [15.099019705895, 44.50490147049, -4.504901470490001],
   "dir": [0.140028008403, -0.700140042014, 0.700140042014]},
  {"id": "body", "op": "cut", "base": "cube", "tools": ["h1", "h2", "h3"]}
 ],
 "result": "body"
}"#;

#[test]
fn three_spatial_ports_through_a_cube_keep_the_centred_volume() {
    let built = build(M07_CUBE_THREE_SPATIAL_PORTS);
    assert_eq!(built.shape.solid_count(), 1, "one solid");
    // FreeCAD reference; agreement better than 3e-8 relative.
    assert_properties(&built, 61522.83517260322, 11664.466971132277, 1e-7);
}

const PLACED_M26_BALL_SOCKET: &str = r##"{
 "ops": [
  {"id": "base__local", "op": "box", "size": [60, 50, 12], "at": [0, 0, 0]},
  {"id": "base__mirror", "op": "mirror", "base": "base__local",
   "at": [12.058884589210344, 9.204474268769935, -11.384465157684161],
   "normal": [-0.9527792446068785, -0.2391481595621695, -0.1871359634714113]},
  {"id": "base__rotate", "op": "rotate", "base": "base__mirror",
   "angle_deg": 132.41844026788112, "at": [0, 0, 0],
   "dir": [-0.2851201066539158, 0.28839530113151285, -0.9140758584860031]},
  {"id": "base", "op": "translate", "base": "base__rotate",
   "offset": [-364.87273061762653, -558.567108157045, 331.3822365598388]},
  {"id": "ball", "op": "sphere", "radius": 15,
   "at": [-346.5238992959162, -551.359272798935, 320.75680333110273]},
  {"id": "fused", "op": "fuse", "base": "base", "tools": ["ball"]},
  {"id": "socket", "op": "sphere", "radius": 12,
   "at": [-335.3073749216774, -549.5161709957779, 330.5441705309837]},
  {"id": "axial", "op": "cylinder", "radius": 3, "height": 50,
   "at": [-359.2359602533868, -553.4481215091797, 309.66445383790426],
   "dir": [0.7477682916159181, 0.12287345354380882, 0.6524911466587335]},
  {"id": "cross", "op": "cylinder", "radius": 2, "height": 70,
   "at": [-342.978546683649, -585.6034375095549, 327.7401877632121],
   "dir": [-0.03720136392627052, 0.9889367163214657, -0.14359745691809048]},
  {"id": "body", "op": "cut", "base": "fused",
   "tools": ["socket", "axial", "cross"]}
 ],
 "result": "body"
}"##;

#[test]
fn a_mirrored_and_rotated_ball_socket_with_cross_holes_measures_right() {
    // Placed variant of m26: the sphere face is a winding pole cap with a
    // contractible hole loop, far from the origin and in a mirrored frame.
    // Reference is the original FreeCAD m26 numbers transformed by the same
    // rigid placement (evidence/multiaxis_rigid).
    let built = build(PLACED_M26_BALL_SOCKET);
    assert_eq!(built.shape.solid_count(), 1, "one solid");
    assert_properties(&built, 40142.09388163366, 9951.153912754922, 1e-6);
}

#[test]
fn quarter_turned_and_mirrored_boxes_still_fuse_along_shared_faces() {
    // A right-angle rotation must stay exact: a tilted matrix turns the shared
    // face between plate and wall into near-coincident planes and the boolean
    // used to see zero-length slivers.
    let turned = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "size": [70, 40, 12], "at": [0, 0, 0]},
            {"id": "wall", "op": "box", "size": [12, 40, 30], "at": [0, 0, 12]},
            {"id": "p2", "op": "rotate", "base": "plate", "angle_deg": 90,
             "at": [0, 0, 0], "dir": [0, 0, 1]},
            {"id": "w2", "op": "rotate", "base": "wall", "angle_deg": 90,
             "at": [0, 0, 0], "dir": [0, 0, 1]},
            {"id": "f", "op": "fuse", "base": "p2", "tools": ["w2"]}
        ], "result": "f"}"#,
    );
    assert_properties(&turned, 48000.0, 11360.0, 1e-9);
    let mass = measure(&turned.shape).expect("the turned union measures");
    let center = mass.center;
    assert!((center.x + 20.0).abs() < 1e-8, "{}", center.x);
    assert!((center.y - 26.3).abs() < 1e-8, "{}", center.y);
    assert!((center.z - 12.3).abs() < 1e-8, "{}", center.z);

    // Mirroring a box keeps it a box in the opposite frame, and cutting a
    // reflected oblique through it must match the unreflected cut reflected.
    let mirrored = build(
        r#"{"ops": [
            {"id": "block", "op": "box", "size": [40, 30, 20], "at": [0, 0, 0]},
            {"id": "m", "op": "mirror", "base": "block",
             "at": [5, 5, 5], "normal": [1, 2, 3]},
            {"id": "hole", "op": "cylinder", "radius": 4, "height": 60,
             "at": [13.4, 4.2, -3.1], "dir": [0.3, -0.7, 0.648074069840786]},
            {"id": "mh", "op": "mirror", "base": "hole",
             "at": [5, 5, 5], "normal": [1, 2, 3]},
            {"id": "body", "op": "cut", "base": "m", "tools": ["mh"]}
        ], "result": "body"}"#,
    );
    validate(&mirrored.shape).expect("the mirrored cut is a valid solid");
    let mass = measure(&mirrored.shape).expect("the mirrored cut measures");
    // Exact: 40*30*20 minus the portion of the cylinder passing through the
    // mirrored box. Pinned from the same solid cut without the mirror.
    let plain = build(
        r#"{"ops": [
            {"id": "block", "op": "box", "size": [40, 30, 20], "at": [0, 0, 0]},
            {"id": "hole", "op": "cylinder", "radius": 4, "height": 60,
             "at": [13.4, 4.2, -3.1], "dir": [0.3, -0.7, 0.648074069840786]},
            {"id": "body", "op": "cut", "base": "block", "tools": ["hole"]}
        ], "result": "body"}"#,
    );
    let plain_mass = measure(&plain.shape).expect("the plain cut measures");
    assert!((mass.volume - plain_mass.volume).abs() <= 1e-7 * plain_mass.volume);
    assert!((mass.area - plain_mass.area).abs() <= 1e-7 * plain_mass.area);
}
