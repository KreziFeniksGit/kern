//! Booleans on a generated gear build exactly and quickly.
//!
//! A gear's perimeter is a many-sided prism whose faces meet at shallow
//! creases; both the profile prism classification and the face-domain probe
//! are exercised by fusing a hub and cutting bores and set-screw holes through
//! it. Before the profile prism and domain-aware classification this either
//! refused with a vague unsupported-solid error or never finished.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::{FaceSurface, Shape, measure};

const GEAR_SOLID: &str = r#"
{
 "ops": [
  {"id": "g", "op": "gear", "module": 1.5, "teeth": 24, "thickness": 6}
 ],
 "result": "g"
}
"#;

const GEAR_BORED: &str = r#"
{
 "ops": [
  {"id": "g", "op": "gear", "module": 1.5, "teeth": 24, "thickness": 6, "bore": 5}
 ],
 "result": "g"
}
"#;

const GEAR_FUSE_HUB: &str = r#"
{
 "ops": [
  {"id": "b", "op": "gear", "module": 1.5, "teeth": 24, "thickness": 6},
  {"id": "p", "op": "cylinder", "radius": 7, "height": 6, "at": [0, 0, 6]},
  {"id": "u", "op": "fuse", "base": "b", "tools": ["p"]}
 ],
 "result": "u"
}
"#;

const GEAR_FUSE_HUB_OVERLAP: &str = r#"
{
 "ops": [
  {"id": "b", "op": "gear", "module": 1.5, "teeth": 24, "thickness": 6},
  {"id": "p", "op": "cylinder", "radius": 7, "height": 7, "at": [0, 0, 5]},
  {"id": "u", "op": "fuse", "base": "b", "tools": ["p"]}
 ],
 "result": "u"
}
"#;

const GEAR_BORED_FUSE_HUB: &str = r#"
{
 "ops": [
  {"id": "b", "op": "gear", "module": 1.5, "teeth": 24, "thickness": 6, "bore": 5},
  {"id": "p", "op": "cylinder", "radius": 7, "height": 6, "at": [0, 0, 6]},
  {"id": "u", "op": "fuse", "base": "b", "tools": ["p"]}
 ],
 "result": "u"
}
"#;

const GEAR_BORED_FUSE_HUB_OVERLAP: &str = r#"
{
 "ops": [
  {"id": "b", "op": "gear", "module": 1.5, "teeth": 24, "thickness": 6, "bore": 5},
  {"id": "p", "op": "cylinder", "radius": 7, "height": 7, "at": [0, 0, 5]},
  {"id": "u", "op": "fuse", "base": "b", "tools": ["p"]}
 ],
 "result": "u"
}
"#;

const GEAR8_FUSE_HUB: &str = r#"
{
 "ops": [
  {"id": "b", "op": "gear", "module": 2, "teeth": 8, "thickness": 6},
  {"id": "p", "op": "cylinder", "radius": 3, "height": 7, "at": [0, 0, 5]},
  {"id": "u", "op": "fuse", "base": "b", "tools": ["p"]}
 ],
 "result": "u"
}
"#;

const GEAR_HUB: &str = r#"
{
 "ops": [
  {"id": "g", "op": "gear", "module": 1.5, "teeth": 24, "thickness": 6, "bore": 5, "line": 1},
  {"id": "hub", "op": "cylinder", "radius": 7, "height": 6, "at": [0, 0, 6], "line": 2},
  {"id": "gh", "op": "fuse", "base": "g", "tools": ["hub"], "line": 3},
  {"id": "shaft", "op": "hole", "base": "gh", "diameter": 5, "at": [0, 0, 12], "line": 4},
  {"id": "set", "op": "hole", "base": "shaft", "diameter": 2.5, "at": [7, 0, 9],
   "dir": [-1, 0, 0], "depth": 5, "line": 5}
 ],
 "result": "set"
}
"#;

const GEAR_CUT: &str = r#"
{
 "ops": [
  {"id": "b", "op": "gear", "module": 1.5, "teeth": 24, "thickness": 6},
  {"id": "p", "op": "cylinder", "radius": 2.5, "height": 8, "at": [0, 0, -1]},
  {"id": "u", "op": "cut", "base": "b", "tools": ["p"]}
 ],
 "result": "u"
}
"#;

fn assert_close(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-7,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

fn cylinders_of_radius(shape: &Shape, radius: f64) -> usize {
    shape
        .faces()
        .iter()
        .filter(|face| {
            matches!(&face.surface, FaceSurface::Cylinder(cylinder)
                if (cylinder.radius() - radius).abs() < 1e-6)
        })
        .count()
}

fn built(recipe: &str) -> (Shape, kern_topo::MassProperties) {
    let recipe = Recipe::parse(recipe).expect("the gear recipe parses");
    let built = build_result(&recipe).expect("the gear solid is built");
    let mass = measure(&built.shape).expect("the gear measures");
    (built.shape, mass)
}

#[test]
fn a_solid_gear_has_no_hidden_bore_and_cutting_one_matches_freecad() {
    let (solid, mass) = built(GEAR_SOLID);
    // FreeCAD 1.1.4 building the same recipe with tools/fc2.py gear_solid.
    assert_close(mass.volume, 5_991.983_596_063_515, "solid volume");
    assert_close(mass.area, 3_415.531_451_529_869, "solid area");
    assert_eq!(solid.solids().len(), 1);
    assert_eq!(
        cylinders_of_radius(&solid, 2.5),
        0,
        "a gear without 'bore' must not have a 5 mm hole"
    );
    let (bored, bored_mass) = built(GEAR_BORED);
    assert_close(bored_mass.volume, 5_874.173_871_553_926, "bored volume");
    assert_close(bored_mass.area, 3_470.509_322_967_875, "bored area");
    assert!(cylinders_of_radius(&bored, 2.5) >= 1);
    // FreeCAD cutting a radius 2.5 cylinder from the solid gear removes the
    // same material as the built-in bore.
    let (cut, cut_mass) = built(GEAR_CUT);
    assert_close(cut_mass.volume, 5_874.173_871_553_926, "cut volume");
    assert_close(cut_mass.area, 3_470.509_322_967_874_6, "cut area");
    assert!(cylinders_of_radius(&cut, 2.5) >= 1);
    assert_close(
        mass.volume - cut_mass.volume,
        std::f64::consts::PI * 2.5 * 2.5 * 6.0,
        "material removed by the bore",
    );
}

#[test]
fn a_fused_hub_on_a_solid_gear_does_not_create_a_bore() {
    // FreeCAD 1.1.4 building the same recipes independently with tools/fc2.py
    // gear_solid and a cylinder fuse. Both hub positions give the same union:
    // the lower part of the overlapping hub lies inside the gear.
    let (shape, mass) = built(GEAR_FUSE_HUB);
    assert_close(mass.volume, 6_915.611_836_218_952, "hub volume");
    assert_close(mass.area, 3_679.425_234_431_572, "hub area");
    assert_eq!(shape.solids().len(), 1);
    assert_eq!(cylinders_of_radius(&shape, 2.5), 0);
    let (overlap, overlap_mass) = built(GEAR_FUSE_HUB_OVERLAP);
    assert_close(
        overlap_mass.volume,
        6_915.611_836_218_952,
        "overlap hub volume",
    );
    assert_close(overlap_mass.area, 3_679.425_234_431_572, "overlap hub area");
    assert_eq!(overlap.solids().len(), 1);
    assert_eq!(cylinders_of_radius(&overlap, 2.5), 0);
}

#[test]
fn a_fused_hub_on_a_bored_gear_keeps_the_bore_open() {
    // FreeCAD 1.1.4 building the same recipes (bore 5 in the gear, solid hub
    // r7 on top): the hub adds pi*7^2*6 = 923.628 on top of the bored gear,
    // not on top of the solid gear. Filling the bore would give 6915.6118.
    let (shape, mass) = built(GEAR_BORED_FUSE_HUB);
    assert_close(mass.volume, 6_797.802_111_709_299, "bored hub volume");
    assert_close(mass.area, 3_773.673_014_039_267, "bored hub area");
    assert_eq!(shape.solids().len(), 1);
    assert!(cylinders_of_radius(&shape, 2.5) >= 1);
    let (overlap, overlap_mass) = built(GEAR_BORED_FUSE_HUB_OVERLAP);
    assert_close(
        overlap_mass.volume,
        6_817.437_065_794_245,
        "bored overlap volume",
    );
    assert_close(
        overlap_mass.area,
        3_757.965_050_771_318,
        "bored overlap area",
    );
    assert_eq!(overlap.solids().len(), 1);
    assert!(cylinders_of_radius(&overlap, 2.5) >= 1);
    let (_, solid_mass) = built(GEAR_FUSE_HUB);
    assert_close(
        solid_mass.volume - mass.volume,
        std::f64::consts::PI * 2.5 * 2.5 * 6.0,
        "the bore volume stays absent when the hub is fused",
    );
}

#[test]
fn an_eight_tooth_gear_with_an_overlapping_hub_matches_freecad() {
    let (shape, mass) = built(GEAR8_FUSE_HUB);
    // FreeCAD 1.1.4: 8-tooth m2 h6 gear plus a r3 hub from z5 to z12.
    assert_close(mass.volume, 1_303.254_084_025_538, "volume");
    assert_close(mass.area, 1_110.078_756_447_171, "area");
    assert_eq!(shape.solids().len(), 1);
}

#[test]
fn a_gear_with_a_fused_hub_and_set_screw_hole_builds() {
    let (shape, mass) = built(GEAR_HUB);
    // FreeCAD 1.1.4 building the same recipe independently with the 200-chord
    // uniform-radius flank profile of tools/fc2.py gear_solid.
    assert_close(mass.volume, 6_657.643_740_628_861, "volume");
    assert_close(mass.area, 3_854.837_118_672_533_5, "area");
    assert_close(mass.center.x, -0.015_759_972_320_348_214, "centre x");
    assert_close(mass.center.y, 0.0, "centre y");
    assert_close(mass.center.z, 3.706_078_757_511_06, "centre z");
    assert_close(mass.inertia[0], 544_171.720_137_424_1, "Ixx");
    assert_close(mass.inertia[1], 543_647.598_490_488_5, "Iyy");
    assert_close(mass.inertia[2], 997_985.202_116_512_3, "Izz");
    assert_close(mass.inertia[4], 555.460_905_798_357_8, "Ixz");
    assert_eq!(shape.solids().len(), 1);
    assert!(
        cylinders_of_radius(&shape, 2.5) >= 1,
        "the shaft bore is present"
    );
    assert!(
        cylinders_of_radius(&shape, 1.25) >= 1,
        "the set-screw hole is present"
    );
}

#[test]
fn a_gear_with_a_cylindrical_bore_cut_builds() {
    let (shape, mass) = built(GEAR_CUT);
    // FreeCAD 1.1.4 building the same recipe independently with the 200-chord
    // uniform-radius flank profile of tools/fc2.py gear_solid.
    assert_close(mass.volume, 5_874.173_871_553_926, "volume");
    assert_close(mass.area, 3_470.509_322_967_874_6, "area");
    assert!(cylinders_of_radius(&shape, 2.5) >= 1);
}
