//! Gear variants: straight spur gears across tooth counts and modules, a gear
//! with bore, keyway and set-screw hole, a meshing pair at the centre
//! distance, and a rack prism.
//!
//! FreeCAD references are built by the worker 6 tools/fc2.py recipe builder
//! (`gear_solid` / `build`) with the same 200-chord uniform-radius involute
//! profile in `crates/kern-script/src/gear.rs`. The numerical references below
//! are FreeCAD 1.1.4 measurements of those recipes. Gear variants this build
//! does not make (helical, bevel, worm, internal, a dedicated rack op) are
//! refused by name with `NOT_IMPLEMENTED`.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{ErrorCode, KernelError, Recipe, build_result};
use kern_topo::{Shape, measure, validate};

fn build(recipe_text: &str) -> Result<Shape, KernelError> {
    let recipe = Recipe::parse(recipe_text)?;
    Ok(build_result(&recipe)?.shape)
}

fn close(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-6,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

fn close_vec(got: &[f64], want: &[f64], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}: length");
    let scale = want
        .iter()
        .fold(1.0_f64, |largest, value| largest.max(value.abs()));
    for (index, (a, b)) in got.iter().zip(want).enumerate() {
        let error = (a - b).abs() / scale;
        assert!(
            error <= 1e-6,
            "{what}[{index}]: got {a:.12}, want {b:.12}, relative error {error:.2e}"
        );
    }
}

fn spur_recipe(module: f64, teeth: u32, thickness: f64, bore: Option<f64>) -> String {
    let bore = match bore {
        Some(diameter) => format!(r#", "bore": {diameter}"#),
        None => String::new(),
    };
    format!(
        r#"{{"ops": [{{"id": "g", "op": "gear", "module": {module}, "teeth": {teeth}, "thickness": {thickness}{bore}}}], "result": "g"}}"#
    )
}

#[test]
fn non_spur_and_unbuilt_gear_operations_are_refused_by_name() {
    let cases = [
        ("rack", "prism"),
        ("rack_gear", "prism"),
        ("helical_gear", "spur"),
        ("herringbone_gear", "spur"),
        ("helical", "spur"),
        ("bevel_gear", "spur"),
        ("bevel", "spur"),
        ("worm", "spur"),
        ("worm_gear", "spur"),
        ("internal_gear", "external"),
        ("ring_gear", "external"),
        ("gear_pair", "two 'gear' operations"),
    ];
    for (name, hint) in cases {
        let text =
            format!(r#"{{"ops": [{{"id": "g", "op": "{name}", "line": 3}}], "result": "g"}}"#);
        let error = Recipe::parse(&text)
            .err()
            .unwrap_or_else(|| panic!("{name} must be refused"));
        assert_eq!(error.code, ErrorCode::NotImplemented, "{name}: {error:?}");
        assert_eq!(error.op, "g", "{name}");
        assert_eq!(error.line, 3, "{name}");
        assert!(
            error.message.contains(hint),
            "{name} refusal should point at {hint}: {}",
            error.message
        );
    }
}

#[test]
fn gear_limits_are_refused_with_bad_input() {
    // Fewer than 4 teeth, more than 200 teeth, a non-positive module, a zero
    // thickness, an impossible pressure angle and a bore through the root
    // circle are all named refusals, not wrong solids.
    let cases = [
        spur_recipe(1.5, 3, 6.0, None),
        spur_recipe(1.5, 201, 6.0, None),
        spur_recipe(0.0, 24, 6.0, None),
        spur_recipe(-1.5, 24, 6.0, None),
        spur_recipe(1.5, 24, 0.0, None),
        spur_recipe(1.5, 24, 6.0, Some(50.0)),
        r#"{"ops": [{"id": "g", "op": "gear", "module": 1.5, "teeth": 24, "thickness": 6, "pressure_angle_deg": 50}], "result": "g"}"#.to_string(),
    ];
    for text in cases {
        let error = build(&text)
            .err()
            .unwrap_or_else(|| panic!("{text} must be refused"));
        assert_eq!(error.code, ErrorCode::BadInput, "{text}: {error:?}");
    }
}

#[test]
fn spur_gears_cover_the_tooth_range_with_valid_closed_solids() {
    // 6..60 teeth is the requested range; the extremes, the middle and
    // several undercut tooth counts must all build a valid single solid with
    // the exact tip, root and face bounds.
    for teeth in [6_u32, 7, 8, 10, 12, 14, 17, 20, 24, 30, 40, 50, 60] {
        let module = 1.5;
        let thickness = 6.0;
        let text = spur_recipe(module, teeth, thickness, None);
        let shape = build(&text).unwrap_or_else(|error| panic!("{teeth} teeth: {error:?}"));
        assert_eq!(shape.solids().len(), 1, "{teeth} teeth");
        validate(&shape).unwrap_or_else(|error| panic!("{teeth} teeth invalid: {error:?}"));
        let teeth_f = f64::from(teeth);
        let tip = 1.5 * (teeth_f / 2.0 + 1.0);
        let mass = measure(&shape).unwrap_or_else(|error| panic!("{teeth} teeth: {error:?}"));
        assert!(
            mass.volume > 0.0 && mass.volume.is_finite(),
            "{teeth} teeth"
        );
        let (low, high) = kern_topo::bounds(&shape).expect("the gear has bounds");
        // Tooth 0 is centred on +X, so the maximum x is the tip radius. Teeth
        // are at 360/teeth degree steps, so for most counts no tooth points
        // along Y and the y extent is smaller than the tip radius.
        assert!(
            (high.x - tip).abs() <= 1e-9,
            "{teeth} teeth tip x: got {}, want {tip}",
            high.x
        );
        assert_eq!((low.z, high.z), (0.0, thickness), "{teeth} teeth z bounds");
        for value in [low.x, low.y, high.y] {
            assert!(
                value.abs() <= tip + 1e-9,
                "{teeth} teeth bound {value} exceeds tip radius {tip}"
            );
        }
    }
}

#[test]
fn different_modules_scale_the_same_profile() {
    // For a fixed tooth count the gear is a uniform scale of itself: volume
    // scales with module^3, area with module^2, and the tip radius is
    // module * (teeth / 2 + 1).
    let base = build(&spur_recipe(1.0, 12, 3.0, None)).unwrap();
    let base_mass = measure(&base).unwrap();
    for (module, thickness) in [(0.5, 1.5), (1.25, 3.75), (2.0, 6.0), (3.0, 9.0)] {
        let shape = build(&spur_recipe(module, 12, thickness, None)).unwrap();
        validate(&shape).unwrap();
        let mass = measure(&shape).unwrap();
        close(
            mass.volume,
            base_mass.volume * module.powi(3),
            "scaled volume",
        );
        close(mass.area, base_mass.area * module.powi(2), "scaled area");
        let (low, high) = kern_topo::bounds(&shape).unwrap();
        let tip = module * (12.0 / 2.0 + 1.0);
        assert!((high.x - tip).abs() < 1e-9 && (low.x + tip).abs() < 1e-9);
    }
}

fn check_against_freecad(text: &str, fc: &[f64]) {
    // fc: volume, area, center x/y/z, inertia Ixx Iyy Izz Ixy Ixz Iyz.
    let shape = build(text).unwrap_or_else(|error| panic!("build failed: {error:?}"));
    assert_eq!(shape.solids().len(), 1);
    validate(&shape).unwrap_or_else(|error| panic!("invalid solid: {error:?}"));
    let mass = measure(&shape).unwrap();
    close(mass.volume, fc[0], "volume");
    close(mass.area, fc[1], "area");
    close_vec(
        &[mass.center.x, mass.center.y, mass.center.z],
        &fc[2..5],
        "centre",
    );
    close_vec(&mass.inertia, &fc[5..11], "inertia");
}

#[test]
fn spur_gear_variants_match_freecad_including_the_range_extremes() {
    // FreeCAD 1.1.4 building the same recipes via the fast ordered-edge
    // gear builder (same points and arcs as tools/fc2.py gear_solid, edges in
    // known order). Existing worker 6 references already cover m1.25 t12,
    // m1.5 t9/t18, m1 t10/t14 and m2 t10; these add the 6- and 60-tooth
    // extremes and the module range 0.5..3.
    let cases: [(&str, f64, u32, [f64; 11]); 4] = [
        (
            "m1.5 t6",
            1.5,
            6,
            [
                356.289_064_830_828_47,
                460.532_300_545_813_5,
                1.826_752_514_418_64e-15,
                1.316_176_692_182_17e-15,
                2.999_999_999_999_996,
                3_433.204_946_367_576_7,
                3_433.204_946_367_590_3,
                4_728.675_503_750_173,
                -4.991_562_718_714_7e-13,
                9.698_908_343_125_34e-13,
                1.472_599_819_862_81e-12,
            ],
        ),
        (
            "m0.5 t12",
            0.5,
            12,
            [
                162.210_602_892_709_7,
                289.934_701_811_874_73,
                4.984_308_448_252_5e-16,
                -1.250_869_162_246_21e-16,
                3.000_000_000_000_004,
                872.866_926_012_932_7,
                872.866_926_012_934_1,
                772.470_234_669_619_2,
                -2.016_165_012_719_28e-13,
                3.863_576_125_695_55e-13,
                4.307_665_335_545_6e-14,
            ],
        ),
        (
            "m3 t12",
            3.0,
            12,
            [
                5_839.581_704_137_549,
                3_361.714_239_798_359_4,
                -2.907_355_908_606_82e-15,
                -2.293_600_291_512_85e-15,
                3.000_000_000_000_021_3,
                518_079.457_178_324_87,
                518_079.457_178_325_9,
                1_001_121.424_131_827_4,
                -1.386_979_420_203_72e-10,
                -2.933_120_413_217_73e-11,
                7.867_129_170_335_8e-11,
            ],
        ),
        (
            "m1.5 t60",
            1.5,
            60,
            [
                37_976.299_650_468_995,
                16_089.376_647_439_763,
                -3.089_837_328_680_15e-14,
                3.359_468_659_478_42e-14,
                2.999_999_999_999_97,
                19_313_578.606_953_405,
                19_313_578.606_953_3,
                38_399_299.416_002_99,
                -3.204_490_894_859_23e-9,
                -6.423_761_078_622_16e-9,
                3.172_317_519_783_93e-9,
            ],
        ),
    ];
    for (_name, module, teeth, expected) in cases {
        check_against_freecad(&spur_recipe(module, teeth, 6.0, None), &expected);
    }
}

#[test]
fn a_gear_with_bore_keyway_and_set_screw_hole_matches_freecad() {
    let text = r#"{
      "ops": [
        {"id": "g", "op": "gear", "module": 1.5, "teeth": 24, "thickness": 8, "bore": 6},
        {"id": "hub", "op": "cylinder", "radius": 9, "height": 4, "at": [0, 0, 8]},
        {"id": "gh", "op": "fuse", "base": "g", "tools": ["hub"]},
        {"id": "shaft", "op": "hole", "base": "gh", "diameter": 6, "at": [0, 0, 12]},
        {"id": "key", "op": "box", "size": [2, 1.2, 14], "at": [-1, 2.4, -1]},
        {"id": "gk", "op": "cut", "base": "shaft", "tools": ["key"]},
        {"id": "set", "op": "hole", "base": "gk", "diameter": 3, "at": [9, 0, 10],
         "dir": [-1, 0, 0], "depth": 7}
      ],
      "result": "set"
    }"#;
    // FreeCAD 1.1.4 building the same recipe with tools/fc2.py gear_solid
    // (the fast ordered-edge gear, no removeSplitter; the set-screw tool
    // starts tangent to the hub surface, so OCC's boolean result differs from
    // kern by about 4e-7 relative, within the 1e-6 gate).
    check_against_freecad(
        text,
        &[
            8_609.267_444_819_681,
            4_342.941_150_013_112,
            -0.029_557_657_134_459_43,
            -0.005_984_257_233_229_28,
            4.597_022_312_368_468,
            741_038.032_601_970_2,
            739_576.637_399_248_9,
            1_340_027.687_028_552_2,
            1.522_866_852_176_827_2,
            1_374.893_866_454_482_3,
            72.281_744_272_197_53,
        ],
    );
}

#[test]
fn a_gear_pair_at_the_centre_distance_matches_freecad_and_keeps_two_solids() {
    // Two straight spur gears, m1.5 z20 + z31, bore 5, 6 thick. Centre
    // distance = m(z1+z2)/2 = 38.25. The mate is rotated by 180 + 180/z2 =
    // 185.80645161290323 degrees so a tooth of the pinion faces a gap of the
    // wheel, then translated to [38.25, 0, 0].
    let text = r#"{
      "ops": [
        {"id": "a", "op": "gear", "module": 1.5, "teeth": 20, "thickness": 6, "bore": 5},
        {"id": "b0", "op": "gear", "module": 1.5, "teeth": 31, "thickness": 6, "bore": 5},
        {"id": "b1", "op": "rotate", "base": "b0", "angle_deg": 185.80645161290323,
         "at": [0, 0, 0], "dir": [0, 0, 1]},
        {"id": "b", "op": "translate", "base": "b1", "offset": [38.25, 0, 0]},
        {"id": "pair", "op": "fuse", "base": "a", "tools": ["b"]}
      ],
      "result": "pair"
    }"#;
    let shape = build(text).unwrap_or_else(|error| panic!("pair failed: {error:?}"));
    assert_eq!(shape.solids().len(), 2, "a meshing pair stays two solids");
    validate(&shape).unwrap_or_else(|error| panic!("pair invalid: {error:?}"));
    let mass = measure(&shape).unwrap();
    // FreeCAD 1.1.4 building the same recipe with tools/fc2.py gear_solid,
    // rotate, translate and fuse; FreeCAD's `a.common(b)` volume is 0, so there
    // is no volumetric interference at the standard centre distance.
    let fc = [
        13_960.845_122_990_022,
        7_845.014_745_820_832,
        27.235_173_556_847_215,
        4.876_517_747_784_971e-16,
        2.999_999_999_999_964,
        1_638_807.646_242_432_8,
        5_826_931.485_182_437,
        7_381_974.060_686_905,
        7.476_198_421_655_801e-10,
        6.758_346_740_911_158e-9,
        2.833_788_320_954_245e-11,
    ];
    close(mass.volume, fc[0], "pair volume");
    close(mass.area, fc[1], "pair area");
    close_vec(
        &[mass.center.x, mass.center.y, mass.center.z],
        &fc[2..5],
        "pair centre",
    );
    close_vec(&mass.inertia, &fc[5..11], "pair inertia");
    // Each gear alone contributes its own solid volume; the fuse adds no
    // material and cuts none away.
    let a = measure(&build(&spur_recipe(1.5, 20, 6.0, Some(5.0))).unwrap()).unwrap();
    let b = measure(&build(&spur_recipe(1.5, 31, 6.0, Some(5.0))).unwrap()).unwrap();
    close(
        mass.volume,
        a.volume + b.volume,
        "pair volume is the sum of both gears",
    );
}

#[test]
fn the_rack_prism_matches_freecad() {
    let text = include_str!("../../../examples/parts/rack_gear/rack_gear.json");
    // FreeCAD 1.1.4 building the same prism recipe with the tools/fc2.py
    // prism builder (Part.Face(wire(polygon)).extrude(vector), then two holes).
    check_against_freecad(
        text,
        &[
            27_524.782_986_569_273,
            8_862.684_770_371_172,
            50.000_000_000_000_014,
            9.999_999_999_999_995,
            7.100_446_219_456_184,
            1_412_908.589_688_018_4,
            23_031_165.481_773_45,
            23_483_469.782_132_67,
            -7.450_580_596_923_83e-9,
            3.725_290_298_461_91e-9,
            -6.984_919_309_616_09e-10,
        ],
    );
}
