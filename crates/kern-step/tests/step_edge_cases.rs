//! STEP edge cases: units, multiple solids, assembly occurrences, colours and
//! names, schema headers, physical-file line shape, number spelling and
//! Windows line endings.  Each test reads a real FreeCAD-written file (or a
//! derived fixture from `evidence/step_import/edge_cases`, built by
//! `tools/step_edge_cases_make.py`) and checks its exact mass properties.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_step::read;
use kern_topo::{bounds, measure};

const BOX_MM: &str = include_str!("../../../evidence/stepimport/corpus/judge_box.step");
const BOX_M: &str = include_str!("../../../evidence/stepimport/corpus/judge_box_in_m.step");
const BOX_INCH: &str = include_str!("../../../evidence/stepimport/corpus/judge_box_in_inch.step");
const COMPOUND_TWO_BOXES: &str =
    include_str!("../../../evidence/stepimport/corpus/x_compound_two_boxes.step");
const ASSEMBLY_TWO: &str =
    include_str!("../../../evidence/stepimport/corpus/x_assembly_two_parts.step");
const ASSEMBLY_SHARED: &str =
    include_str!("../../../evidence/stepimport/corpus/x_assembly_shared.step");
const ASSEMBLY_THREE: &str =
    include_str!("../../../evidence/stepimport/corpus/x_assembly_three_parts.step");
const L_BRACKET_HOLES: &str =
    include_str!("../../../evidence/step_import/corpus/bool_l_bracket_holes.step");
const BOX_CRLF: &str = include_str!("../../../evidence/step_import/edge_cases/box_crlf.step");
const BOX_ONELINE: &str = include_str!("../../../evidence/step_import/edge_cases/box_oneline.step");
const BOX_SCIENTIFIC: &str =
    include_str!("../../../evidence/step_import/edge_cases/box_scientific.step");
const BOX_AP203: &str = include_str!("../../../evidence/step_import/edge_cases/box_ap203.step");
const BOX_AP242: &str = include_str!("../../../evidence/step_import/edge_cases/box_ap242.step");
const BOX_COLORED: &str =
    include_str!("../../../evidence/step_import/edge_cases/box_colored_named.step");

fn assert_rel(actual: f64, expected: f64, tolerance: f64, what: &str) {
    let error = (actual - expected).abs() / expected.abs().max(1e-12);
    assert!(
        error <= tolerance,
        "{what}: {actual} vs {expected} (relative {error:e} > {tolerance:e})"
    );
}

fn assert_near(actual: Vec3, expected: Vec3, tolerance: f64, what: &str) {
    let error = actual.distance(expected);
    assert!(
        error <= tolerance,
        "{what}: {actual} vs {expected} (distance {error:e})"
    );
}

fn assert_bounds(shape: &kern_topo::Shape, low: Vec3, high: Vec3, what: &str) {
    let (got_low, got_high) = bounds(shape).unwrap();
    assert_near(got_low, low, 1e-9, &format!("{what} minimum"));
    assert_near(got_high, high, 1e-9, &format!("{what} maximum"));
}

fn check_box(text: &str, what: &str) {
    let shape = read(text).unwrap();
    assert_eq!(shape.solids().len(), 1, "{what}: solid count");
    assert_eq!(shape.faces().len(), 6, "{what}: face count");
    let mass = measure(&shape).unwrap();
    assert_rel(mass.volume, 3600.0, 1e-12, &format!("{what} volume"));
    assert_rel(mass.area, 2820.0, 1e-12, &format!("{what} area"));
    assert_near(
        mass.center,
        Vec3::new(20.0, 15.0, 1.5),
        1e-12,
        &format!("{what} centre"),
    );
    assert_bounds(&shape, Vec3::ZERO, Vec3::new(40.0, 30.0, 3.0), what);
}

#[test]
fn units_inch_and_metre_are_converted_to_millimetres() {
    assert!(BOX_MM.contains("SI_UNIT(.MILLI.,.METRE.)"));
    assert!(BOX_M.contains("SI_UNIT($,.METRE.)"));
    assert!(BOX_INCH.contains("CONVERSION_BASED_UNIT('INCH'"));

    // The same numeric box 40 x 30 x 3 in each file's own unit.
    let mm = measure(&read(BOX_MM).unwrap()).unwrap();
    assert_rel(mm.volume, 3600.0, 1e-12, "mm volume");
    assert_rel(mm.area, 2820.0, 1e-12, "mm area");

    let metre = read(BOX_M).unwrap();
    assert_eq!(metre.solids().len(), 1);
    let mass_m = measure(&metre).unwrap();
    assert_rel(mass_m.volume, 3600.0e9, 1e-12, "metre volume");
    assert_rel(mass_m.area, 2820.0e6, 1e-12, "metre area");
    assert_bounds(
        &metre,
        Vec3::ZERO,
        Vec3::new(40_000.0, 30_000.0, 3_000.0),
        "metre box",
    );

    let inch = read(BOX_INCH).unwrap();
    assert_eq!(inch.solids().len(), 1);
    let mass_in = measure(&inch).unwrap();
    assert_rel(
        mass_in.volume,
        3600.0 * 25.4_f64.powi(3),
        1e-12,
        "inch volume",
    );
    assert_rel(mass_in.area, 2820.0 * 25.4_f64.powi(2), 1e-12, "inch area");
    assert_bounds(
        &inch,
        Vec3::ZERO,
        Vec3::new(1016.0, 762.0, 76.2),
        "inch box",
    );
}

#[test]
fn multiple_solids_in_one_representation_are_all_read() {
    // Two disjoint boxes in one SHAPE_REPRESENTATION.
    let compound = read(COMPOUND_TWO_BOXES).unwrap();
    assert_eq!(compound.solids().len(), 2);
    assert_eq!(compound.faces().len(), 12);
    let mass = measure(&compound).unwrap();
    assert_rel(mass.volume, 1125.0, 1e-12, "compound volume");
    assert_rel(mass.area, 750.0, 1e-12, "compound area");
    assert_near(
        mass.center,
        Vec3::new(
            6.944_444_444_444_444,
            4.722_222_222_222_222,
            4.722_222_222_222_222,
        ),
        1e-12,
        "compound centre",
    );
    assert_bounds(
        &compound,
        Vec3::ZERO,
        Vec3::new(25.0, 10.0, 10.0),
        "compound",
    );

    // The two disjoint pieces of a real FreeCAD boolean result.
    let bracket = read(L_BRACKET_HOLES).unwrap();
    assert_eq!(bracket.solids().len(), 2);
    let mass = measure(&bracket).unwrap();
    assert_rel(mass.volume, 1_863.995_604_431_917_9, 1e-9, "bracket volume");
    assert_rel(mass.area, 1_533.225_651_045_515_4, 1e-9, "bracket area");
    assert_bounds(&bracket, Vec3::ZERO, Vec3::new(30.0, 24.0, 6.0), "bracket");
}

#[test]
fn assembly_next_assembly_usage_occurrence_transforms_are_applied() {
    for text in [ASSEMBLY_TWO, ASSEMBLY_SHARED, ASSEMBLY_THREE] {
        assert!(text.contains("NEXT_ASSEMBLY_USAGE_OCCURRENCE"));
        assert!(text.contains("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION"));
        assert!(text.contains("ITEM_DEFINED_TRANSFORMATION"));
    }

    // Two parts: a plate at the origin and a tilted pin at (10, 10, 4).
    let two = read(ASSEMBLY_TWO).unwrap();
    assert_eq!(two.solids().len(), 2);
    let mass = measure(&two).unwrap();
    assert_rel(mass.volume, 2_739.292_006_587_698, 1e-9, "two-part volume");
    assert_rel(mass.area, 1_882.743_338_823_081_3, 1e-9, "two-part area");
    assert_near(
        mass.center,
        Vec3::new(
            14.380_693_979_006_733,
            9.745_821_839_124_725,
            2.946_071_165_920_022_5,
        ),
        1e-8,
        "two-part centre",
    );
    assert_bounds(
        &two,
        Vec3::ZERO,
        Vec3::new(30.0, 20.0, 16.302_371_879_407_55),
        "two-part",
    );

    // The same part used twice plus a third part: three instances.
    let shared = read(ASSEMBLY_SHARED).unwrap();
    assert_eq!(shared.solids().len(), 3);
    let mass = measure(&shared).unwrap();
    assert_rel(mass.volume, 3_078.584_013_175_395_3, 1e-9, "shared volume");
    assert_rel(mass.area, 2_165.486_677_646_162, 1e-9, "shared area");
    assert_near(
        mass.center,
        Vec3::new(
            17.204_208_201_794_277,
            8.671_730_817_573_499,
            3.282_645_915_108_778_6,
        ),
        1e-8,
        "shared centre",
    );
    assert_bounds(
        &shared,
        Vec3::new(0.0, -3.0, 0.0),
        Vec3::new(43.0, 20.0, 16.302_371_879_407_55),
        "shared",
    );

    // Three distinct parts, one rotated so the assembly's bounding box is
    // asymmetric about the origin.
    let three = read(ASSEMBLY_THREE).unwrap();
    assert_eq!(three.solids().len(), 3);
    let mass = measure(&three).unwrap();
    assert_rel(
        mass.volume,
        2_973.864_258_055_674_3,
        1e-9,
        "three-part volume",
    );
    assert_rel(mass.area, 2_101.012_612_015_831, 1e-9, "three-part area");
    assert_near(
        mass.center,
        Vec3::new(
            12.157_648_712_870_968,
            9.371_481_244_777_213,
            3.074_516_511_726_114_4,
        ),
        1e-8,
        "three-part centre",
    );
    assert_bounds(
        &three,
        Vec3::new(-18.226_915_579_386_123, 0.0, -0.294_305_745_404_045_2),
        Vec3::new(30.0, 20.0, 16.302_371_879_407_55),
        "three-part",
    );
}

#[test]
fn colours_and_names_are_ignored() {
    assert!(BOX_COLORED.contains("COLOUR_RGB"));
    assert!(BOX_COLORED.contains("STYLED_ITEM"));
    assert!(BOX_COLORED.contains("Red ''Signal'' Box"));
    check_box(BOX_COLORED, "coloured box");
    // Same numbers as the uncoloured original.
    let plain = measure(&read(BOX_MM).unwrap()).unwrap();
    let colored = measure(&read(BOX_COLORED).unwrap()).unwrap();
    assert_rel(colored.volume, plain.volume, 1e-15, "coloured volume");
    assert_rel(colored.area, plain.area, 1e-15, "coloured area");
    assert_near(colored.center, plain.center, 1e-12, "coloured centre");
}

#[test]
fn ap203_ap214_and_ap242_headers_are_accepted() {
    assert!(BOX_MM.contains("AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }"));
    assert!(BOX_AP203.contains("FILE_SCHEMA(('ISO-10303-203'))"));
    assert!(BOX_AP242.contains("AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF"));
    assert!(BOX_AP242.contains("10303 442"));
    for (text, what) in [
        (BOX_MM, "AP214"),
        (BOX_AP203, "AP203"),
        (BOX_AP242, "AP242"),
    ] {
        check_box(text, what);
    }
}

#[test]
fn very_long_lines_are_accepted() {
    assert_eq!(BOX_ONELINE.lines().count(), 1);
    assert!(BOX_ONELINE.len() > 50_000);
    assert!(BOX_ONELINE.contains(&"x".repeat(1000)));
    check_box(BOX_ONELINE, "one-line box");
}

#[test]
fn scientific_numbers_are_parsed() {
    assert!(BOX_SCIENTIFIC.contains("E+0") || BOX_SCIENTIFIC.contains("E-0"));
    assert!(BOX_SCIENTIFIC.contains("e+0") || BOX_SCIENTIFIC.contains("e-0"));
    assert!(BOX_SCIENTIFIC.contains(".E+00"));
    check_box(BOX_SCIENTIFIC, "scientific box");
}

#[test]
fn windows_crlf_line_endings_are_accepted() {
    let crlf = BOX_CRLF.matches("\r\n").count();
    let bare_lf = BOX_CRLF.matches('\n').count();
    assert!(crlf > 100);
    assert_eq!(crlf, bare_lf, "every LF must belong to a CRLF pair");
    check_box(BOX_CRLF, "CRLF box");
}

#[test]
fn data_keyword_in_a_header_string_or_comment_is_not_the_data_section() {
    let altered = BOX_MM
        .replace(
            "FILE_DESCRIPTION(('FreeCAD Model'),'2;1');",
            "FILE_DESCRIPTION(('FreeCAD Model DATA; in header'),'2;1'); /* DATA; */",
        )
        .replace(
            "PRODUCT('Open CASCADE STEP translator 7.8 21',",
            "PRODUCT('DATA; inside a string',",
        );
    assert_ne!(altered, BOX_MM);
    assert!(altered.contains("/* DATA; */"));
    check_box(&altered, "header with DATA keyword");
}
