//! Regression: shelling a cylinder open at both ends builds an exact tube.
//!
//! A cylinder opened at both ends has the full-height inner cylinder, one
//! flat annulus at each end, and no floor disk. The inner seam runs from the
//! low inner circle to the high one. Closed forms:
//!   volume = pi (R^2 - r^2) H
//!   area   = 2 pi (R + r) H + 2 pi (R^2 - r^2), r = R - t.
//! FreeCAD 1.1.4 / OCCT 7.8.1 builds the same shells in
//! `evidence/shell_offset/results.json` (cyl_both_open, cyl_y_axis_both_open)
//! and agrees to better than 1e-14 relative.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_script::{Recipe, build_result};
use kern_topo::measure;

fn check_tube(source: &str, radius: f64, height: f64, thickness: f64) {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    let built = build_result(&recipe).expect("the two-end cylinder shell builds");
    let mass = measure(&built.shape).expect("the tube measures");
    let inner = radius - thickness;
    let volume = PI * (radius * radius - inner * inner) * height;
    let area = 2.0 * PI * (radius + inner) * height + 2.0 * PI * (radius * radius - inner * inner);
    assert!(
        (mass.volume - volume).abs() / volume < 1e-9,
        "volume {} vs {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() / area < 1e-9,
        "area {} vs {area}",
        mass.area
    );
}

#[test]
fn a_cylinder_open_at_both_ends_is_an_exact_tube() {
    check_tube(
        r#"{"ops":[
 {"id":"solid","op":"cylinder","radius":15,"height":30,"at":[0,0,0],
  "dir":[0,0,1],"line":1},
 {"id":"shelled","op":"shell","base":"solid","thickness":2,
  "open_faces":[{"near":[0,0,0]},{"near":[0,0,30]}],"line":2}
],"result":"shelled"}"#,
        15.0,
        30.0,
        2.0,
    );
}

#[test]
fn a_y_axis_cylinder_open_at_both_ends_is_an_exact_tube() {
    check_tube(
        r#"{"ops":[
 {"id":"solid","op":"cylinder","radius":12,"height":26,"at":[0,0,0],
  "dir":[0,1,0],"line":1},
 {"id":"shelled","op":"shell","base":"solid","thickness":3,
  "open_faces":[{"near":[0,0,0]},{"near":[0,26,0]}],"line":2}
],"result":"shelled"}"#,
        12.0,
        26.0,
        3.0,
    );
}
