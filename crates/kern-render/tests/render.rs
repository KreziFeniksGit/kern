//! What the picture must show, checked on small parts built from recipes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_render::{RenderError, Rendering, render};
use kern_script::{Recipe, Shape, build_result};

fn shape(recipe: &str) -> Shape {
    build_result(&Recipe::parse(recipe).unwrap()).unwrap().shape
}

fn picture(recipe: &str) -> Rendering {
    render(&shape(recipe), "part").unwrap()
}

const BLOCK: &str = r#"{"ops": [
    {"id": "a", "op": "box", "size": [40, 30, 10], "line": 1}
], "result": "a"}"#;

const PLATE_WITH_HOLE: &str = r#"{"ops": [
    {"id": "a", "op": "box", "size": [40, 30, 10], "line": 1},
    {"id": "h", "op": "cylinder", "radius": 5, "height": 20, "at": [20, 15, -5], "line": 2},
    {"id": "p", "op": "cut", "base": "a", "tools": ["h"], "line": 3}
], "result": "p"}"#;

/// The RGB rows of a PNG this crate wrote: one IDAT, filter 2 on every row.
fn pixels(rendering: &Rendering) -> Vec<u8> {
    let png = &rendering.png;
    let mut at = 8;
    loop {
        let length = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
        if &png[at + 4..at + 8] == b"IDAT" {
            let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&png[at + 8..at + 8 + length])
                .unwrap();
            let stride = rendering.width * 3;
            let mut rgb = vec![0u8; stride * rendering.height];
            for (y, line) in raw.chunks_exact(stride + 1).enumerate() {
                assert_eq!(line[0], 2);
                for x in 0..stride {
                    let above = if y == 0 { 0 } else { rgb[(y - 1) * stride + x] };
                    rgb[y * stride + x] = line[x + 1].wrapping_add(above);
                }
            }
            return rgb;
        }
        at += 12 + length;
    }
}

fn pixel(rendering: &Rendering, x: usize, y: usize) -> [u8; 3] {
    let rgb = pixels(rendering);
    let at = (y * rendering.width + x) * 3;
    [rgb[at], rgb[at + 1], rgb[at + 2]]
}

fn assert_box(rendering: &Rendering, min: [f64; 3], max: [f64; 3], tolerance: f64) {
    for axis in 0..3 {
        assert!(
            (rendering.min[axis] - min[axis]).abs() <= tolerance
                && (rendering.max[axis] - max[axis]).abs() <= tolerance,
            "got {:?} .. {:?}, wanted {min:?} .. {max:?}",
            rendering.min,
            rendering.max
        );
    }
}

/// The middle of the drawing area of the top view.
const TOP_CENTRE: (usize, usize) = (340, 306);

#[test]
fn the_file_is_a_png_of_the_stated_size() {
    let out = picture(BLOCK);
    assert!(out.png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(&out.png[12..16], b"IHDR");
    let width = u32::from_be_bytes(out.png[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(out.png[20..24].try_into().unwrap());
    assert_eq!((width, height), (1280, 1098));
    assert_eq!((out.width, out.height), (1280, 1098));
}

#[test]
fn the_same_part_gives_the_same_bytes() {
    assert_eq!(picture(PLATE_WITH_HOLE).png, picture(PLATE_WITH_HOLE).png);
}

#[test]
fn a_block_has_its_own_size() {
    let out = picture(BLOCK);
    assert_box(&out, [0.0; 3], [40.0, 30.0, 10.0], 1e-6);
    assert!(
        out.summary()
            .starts_with("size X 40 x Y 30 x Z 10 mm, from (0, 0, 0) to (40, 30, 10).")
    );
}

#[test]
fn a_through_hole_shows_the_background() {
    let solid = pixel(&picture(BLOCK), TOP_CENTRE.0, TOP_CENTRE.1);
    let holed = pixel(&picture(PLATE_WITH_HOLE), TOP_CENTRE.0, TOP_CENTRE.1);
    assert_eq!(holed, [255, 255, 255]);
    assert!(solid != holed && solid[2] > solid[0], "{solid:?}");
}

#[test]
fn a_blind_hole_does_not_show_the_background() {
    let out = picture(
        r#"{"ops": [
        {"id": "a", "op": "box", "size": [40, 30, 10], "line": 1},
        {"id": "h", "op": "cylinder", "radius": 5, "height": 20, "at": [20, 15, 4], "line": 2},
        {"id": "p", "op": "cut", "base": "a", "tools": ["h"], "line": 3}
    ], "result": "p"}"#,
    );
    let floor = pixel(&out, TOP_CENTRE.0, TOP_CENTRE.1);
    assert!(floor != [255, 255, 255] && floor[2] > floor[0], "{floor:?}");
}

#[test]
fn dimensions_are_drawn_in_their_colour() {
    let out = picture(BLOCK);
    let rgb = pixels(&out);
    let red = rgb
        .chunks_exact(3)
        .filter(|p| p[0] > 140 && p[1] < 90 && p[2] < 70)
        .count();
    assert!(red > 500, "{red}");
}

#[test]
fn a_cylinder_is_measured_over_its_curve() {
    let out = picture(
        r#"{"ops": [
        {"id": "a", "op": "cylinder", "radius": 7, "height": 12, "line": 1}
    ], "result": "a"}"#,
    );
    assert_box(&out, [-7.0, -7.0, 0.0], [7.0, 7.0, 12.0], 0.01);
}

#[test]
fn a_cone_with_an_apex_draws() {
    let out = picture(
        r#"{"ops": [
        {"id": "a", "op": "cone", "radius1": 8, "radius2": 0, "height": 15, "line": 1}
    ], "result": "a"}"#,
    );
    assert_box(&out, [-8.0, -8.0, 0.0], [8.0, 8.0, 15.0], 0.01);
}

#[test]
fn a_whole_sphere_draws() {
    let out = picture(
        r#"{"ops": [
        {"id": "a", "op": "sphere", "radius": 9, "line": 1}
    ], "result": "a"}"#,
    );
    assert_box(&out, [-9.0; 3], [9.0; 3], 0.02);
}

#[test]
fn a_whole_torus_draws_with_its_hole() {
    let out = picture(
        r#"{"ops": [
        {"id": "a", "op": "torus", "radius1": 20, "radius2": 4, "line": 1}
    ], "result": "a"}"#,
    );
    assert_box(&out, [-24.0, -24.0, -4.0], [24.0, 24.0, 4.0], 0.05);
    assert_eq!(pixel(&out, TOP_CENTRE.0, TOP_CENTRE.1), [255, 255, 255]);
}

#[test]
fn a_cut_sphere_is_measured_as_cut_not_as_whole() {
    let out = picture(
        r#"{"ops": [
        {"id": "s", "op": "sphere", "radius": 10, "line": 1},
        {"id": "b", "op": "box", "size": [40, 40, 20], "at": [-20, -20, -20], "line": 2},
        {"id": "p", "op": "cut", "base": "s", "tools": ["b"], "line": 3}
    ], "result": "p"}"#,
    );
    assert_box(&out, [-10.0, -10.0, 0.0], [10.0, 10.0, 10.0], 0.02);
}

#[test]
fn a_plain_gear_draws_its_spline_flanks() {
    // A gear flank is one B-spline patch per side; drawn as a single quad it
    // was a chord across the whole tooth and the faces enclosed 3 % too
    // little, so the volume self-check refused the picture.
    let out = picture(
        r#"{"ops": [
        {"id": "g", "op": "gear", "module": 1, "teeth": 20, "thickness": 5}
    ], "result": "g"}"#,
    );
    assert_box(&out, [-11.0, -11.0, 0.0], [11.0, 11.0, 5.0], 0.01);
}

#[test]
fn a_threaded_bolt_draws_with_its_helical_flanks() {
    // Helical ribbon faces and their trimmed cylinder crests bent across a
    // straight cell edge, so the drawn faces missed the solid's volume.
    let out = picture(
        r#"{"ops": [
        {"id": "shaft", "op": "cylinder", "radius": 4, "height": 30, "line": 1},
        {"id": "bolt", "op": "thread", "base": "shaft", "pitch": 1.25,
         "depth": 0.6765823467065926, "length": 22, "internal": false,
         "hand": "right", "profile": "iso", "line": 2}
    ], "result": "bolt"}"#,
    );
    assert_box(&out, [-4.0, -4.0, 0.0], [4.0, 4.0, 30.0], 0.01);
}

#[test]
fn an_internal_thread_draws_with_its_trimmed_flanks() {
    let out = picture(
        r#"{"ops": [
        {"id": "blank", "op": "revolve", "angle_deg": 360, "line": 1,
         "polygon": [[3, 0, 0], [6, 0, 0], [6, 0, 6], [3, 0, 6]]},
        {"id": "nut", "op": "thread", "base": "blank", "pitch": 1,
         "depth": 0.5412658773652741, "internal": true, "hand": "right",
         "profile": "iso", "line": 2}
    ], "result": "nut"}"#,
    );
    assert_box(&out, [-6.0, -6.0, 0.0], [6.0, 6.0, 6.0], 0.01);
    assert_eq!(pixel(&out, TOP_CENTRE.0, TOP_CENTRE.1), [255, 255, 255]);
}

#[test]
fn a_shape_with_no_solid_is_refused() {
    assert_eq!(render(&Shape::new(), "nothing"), Err(RenderError::NoSolid));
}
