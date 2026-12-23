//! Regression: v0.1 scorecard fixes for three named cases.
//!
//! - `s3_0349` (fuzz seed 3): a cone fused around its middle by a torus keeps
//!   two bands, above and below the tube. Each band between consecutive
//!   latitude circles is now probed and kept, so the recipe builds again with
//!   the same exact volume and area as before the refusal regression.
//! - `s4_0088` (fuzz seed 4): the sphere cut grazes the box face at a single
//!   point that is one of the whole-patch probe points. The probe-stability
//!   guard skips that contact probe (it is not a stable side sample), so the
//!   cut leaves the base unchanged and the recipe builds a valid closed solid
//!   with the measured volume and area below instead of refusing; it must not
//!   write a wrong solid.
//! - `s4_0337` (fuzz seed 4): fusing a small sphere into a torus leaves a torus
//!   loop that spans more than half the tube; it stays a named NOT_IMPLEMENTED
//!   refusal instead of writing an approximate solid.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{ErrorCode, Recipe, build_result};
use kern_topo::{measure, validate};

const S3_0349: &str = r#"{"ops":[{"id":"a","op":"cone","radius1":4.9277,"radius2":2.7979,"height":4.3751,"at":[0.0,0.0,-2.18755],"dir":[0.0,0.0,1.0]},{"id":"b","op":"torus","radius1":4.7947,"radius2":1.6046,"at":[0.0,0.0,0.0],"dir":[0.0,0.0,1.0]},{"id":"c","op":"sphere","radius":3.3293,"at":[0.0,0.0,-0.55717]},{"id":"d","op":"sphere","radius":2.8002,"at":[0.0,0.0,1.10748]},{"id":"t1","op":"fuse","base":"a","tools":["b"]},{"id":"t2","op":"cut","base":"t1","tools":["c"]},{"id":"t3","op":"common","base":"t2","tools":["d"]}],"result":"t3"}"#;
const S4_0088: &str = r#"{"ops":[{"id":"a","op":"cone","radius1":4.6168,"radius2":1.9883,"height":4.5111,"at":[0.0,-2.25555,0.0],"dir":[0.0,1.0,0.0]},{"id":"b","op":"torus","radius1":4.1503,"radius2":1.9309,"at":[0.0,0.0,0.0],"dir":[0.0,1.0,0.0]},{"id":"c","op":"cylinder","radius":3.3918,"height":7.0301,"at":[-3.330235,-6.691417,3.090701],"dir":[-0.369238,0.833432,-0.411163]},{"id":"d","op":"box","size":[7.2461,8.4173,4.879],"at":[1.66017,-1.72185,3.860745]},{"id":"e","op":"box","size":[4.3625,8.6048,7.1716],"at":[-2.440763,-4.000488,-5.303695]},{"id":"f","op":"sphere","radius":1.6012,"at":[0.05897,4.13767,6.708662]},{"id":"g","op":"cone","radius1":1.8652,"radius2":1.5644,"height":6.8834,"at":[0.0,-9.13895,0.0],"dir":[0.0,1.0,0.0]},{"id":"t1","op":"common","base":"a","tools":["b"]},{"id":"t2","op":"common","base":"t1","tools":["c"]},{"id":"t3","op":"fuse","base":"t2","tools":["d"]},{"id":"t4","op":"fuse","base":"t3","tools":["e"]},{"id":"t5","op":"cut","base":"t4","tools":["f"]},{"id":"t6","op":"cut","base":"t5","tools":["g"]}],"result":"t6"}"#;
const S4_0337: &str = r#"{"ops":[{"id":"a","op":"sphere","radius":0.0418,"at":[0.0,0.0,0.0]},{"id":"b","op":"torus","radius1":0.0956,"radius2":0.0378,"at":[0.009231,0.079063,0.0],"dir":[0.0,0.0,1.0]},{"id":"c","op":"cylinder","radius":22.8398,"height":45.5274,"at":[6.29587,-3.60378,21.564833],"dir":[-0.275475,0.156731,-0.948446]},{"id":"d","op":"sphere","radius":37.6565,"at":[6.29587,-3.60378,21.564833]},{"id":"e","op":"cylinder","radius":47.0152,"height":46.2459,"at":[-6.245785,3.531771,-21.615428],"dir":[-0.27547487646304386,0.1567309297138736,-0.9484455746687289]},{"id":"f","op":"box","size":[0.0517,0.0682,0.1178],"at":[-0.016619,0.044963,-0.1556]},{"id":"g","op":"box","size":[0.0517,0.0682,0.1178],"at":[-0.016619,0.044963,-0.1556]},{"id":"t1","op":"fuse","base":"a","tools":["b"]},{"id":"t2","op":"cut","base":"c","tools":["t1"]},{"id":"t3","op":"common","base":"t2","tools":["d"]},{"id":"t4","op":"common","base":"t3","tools":["e"]},{"id":"t5","op":"cut","base":"t4","tools":["f"]},{"id":"t6","op":"cut","base":"t5","tools":["g"]}],"result":"t6"}"#;

#[test]
fn s3_0349_cone_bands_build_with_the_same_exact_measurements() {
    let recipe = Recipe::parse(S3_0349).expect("s3_0349 parses");
    let built = build_result(&recipe).expect("s3_0349 builds");
    validate(&built.shape).expect("s3_0349 is a valid solid");
    let mass = measure(&built.shape).expect("s3_0349 measures");
    let volume = 4.604033282962108_f64;
    let area = 45.94956997490487_f64;
    assert!(
        (mass.volume - volume).abs() <= 1e-12 * volume,
        "volume {} vs {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-12 * area,
        "area {} vs {area}",
        mass.area
    );
}

#[test]
fn s4_0088_grazing_sphere_builds_a_valid_solid() {
    let recipe = Recipe::parse(S4_0088).expect("s4_0088 parses");
    let built = build_result(&recipe).expect("s4_0088 builds");
    validate(&built.shape).expect("s4_0088 is a valid solid");
    let mass = measure(&built.shape).expect("s4_0088 measures");
    let volume = 561.2463321331812_f64;
    let area = 579.9555284126444_f64;
    assert!(
        (mass.volume - volume).abs() <= 1e-9 * volume,
        "volume {} vs {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-9 * area,
        "area {} vs {area}",
        mass.area
    );
}

/// A box notch cut into a shelled cylinder's wall. With the box top level
/// with the cup rim its top plane is coplanar with the rim and the cut must
/// still build the same valid solid as FreeCAD.
fn shelled_wall_notch(at: [f64; 3]) -> String {
    format!(
        r#"{{"ops":[{{"id":"disc","line":1,"op":"cylinder","radius":30,"height":12}},{{"id":"cup","line":2,"op":"shell","base":"disc","thickness":2,"open_faces":[{{"near":[0,0,12]}}]}},{{"id":"notch","line":3,"op":"box","size":[10,8,6],"at":[{},{},{}]}},{{"id":"cover","line":4,"op":"cut","base":"cup","tools":["notch"]}}],"result":"cover"}}"#,
        at[0], at[1], at[2]
    )
}

#[test]
fn shelled_wall_notch_level_with_the_rim_builds_a_valid_solid() {
    // FreeCAD 1.1: volume 9202.806846178104, area 9604.029112599201 for both
    // placements; the box starts at x=22 or x=24 and covers the same wall
    // band between radii 28 and 30.
    for at in [[22.0, -4.0, 6.0], [24.0, -4.0, 6.0]] {
        let text = shelled_wall_notch(at);
        let recipe = Recipe::parse(&text).expect("shelled wall notch parses");
        let built = build_result(&recipe).expect("shelled wall notch builds");
        validate(&built.shape).expect("shelled wall notch is a valid solid");
        let mass = measure(&built.shape).expect("shelled wall notch measures");
        let volume = 9202.806846178104_f64;
        let area = 9604.0291125992_f64;
        assert!(
            (mass.volume - volume).abs() <= 1e-12 * volume,
            "at {at:?}: volume {} vs {volume}",
            mass.volume
        );
        assert!(
            (mass.area - area).abs() <= 1e-12 * area,
            "at {at:?}: area {} vs {area}",
            mass.area
        );
    }
}

#[test]
fn shelled_wall_notch_below_the_rim_keeps_its_measurements() {
    // FreeCAD 1.1: volume 9218.858080919390, area 9616.041822675430.
    let text = shelled_wall_notch([22.0, -4.0, 7.0]);
    let recipe = Recipe::parse(&text).expect("shelled wall notch parses");
    let built = build_result(&recipe).expect("shelled wall notch builds");
    validate(&built.shape).expect("shelled wall notch is a valid solid");
    let mass = measure(&built.shape).expect("shelled wall notch measures");
    let volume = 9218.85808091939_f64;
    let area = 9616.04182267543_f64;
    assert!(
        (mass.volume - volume).abs() <= 1e-12 * volume,
        "volume {} vs {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-12 * area,
        "area {} vs {area}",
        mass.area
    );
}

#[test]
fn s4_0337_stays_refused_naming_the_torus_face() {
    let recipe = Recipe::parse(S4_0337).expect("s4_0337 parses");
    let error = build_result(&recipe).expect_err("s4_0337 must be refused, not built");
    assert_eq!(error.code, ErrorCode::NotImplemented);
    assert_eq!(error.op, "t1");
    assert_eq!(
        error.message,
        "'t1' (fuse) cannot be built by this kernel yet: the part of the torus face left after the fuse is bounded by a loop that winds around the torus, crosses a chart seam or spans a whole turn, without being a latitude circle or one side of a band between two such loops, which this build does not trim."
    );
}
