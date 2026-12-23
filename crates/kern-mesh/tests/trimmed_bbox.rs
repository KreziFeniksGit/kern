//! A cut whose tool sticks out through a curved face must not enlarge the
//! part's bounding box: the box is the box of the kept part, not of the
//! tool's full surface or of the bounding rectangle of a trimmed chart loop.
//!
//! The thirteen recipes are the round-2 report's affected parts (problem 3),
//! with FreeCAD's tight boxes as the expected values. FreeCAD reports the two
//! sphere/torus parts with its own `1e-7` gap noise (`-1e-7` and `20.0000001`
//! where the exact box is `0..20`); the exact box is used here, and the
//! comparison is to `1e-9` millimetres.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use serde_json::{Value, json};

/// FreeCAD's boxes are exact to `1e-9` mm on these parts.
const SLACK: f64 = 1e-9;

fn check_box(name: &str, recipe: Value, low: [f64; 3], high: [f64; 3]) -> kern_topo::Shape {
    let recipe: Recipe = serde_json::from_value(recipe)
        .unwrap_or_else(|error| panic!("{name}: recipe does not parse: {error}"));
    let built = build_result(&recipe).unwrap_or_else(|error| panic!("{name}: {error:?}"));
    let (got_low, got_high) = kern_topo::bounds(&built.shape)
        .unwrap_or_else(|error| panic!("{name}: bounds failed: {error:?}"));
    let got_low = [got_low.x, got_low.y, got_low.z];
    let got_high = [got_high.x, got_high.y, got_high.z];
    for axis in 0..3 {
        assert!(
            (got_low[axis] - low[axis]).abs() <= SLACK,
            "{name}: low axis {axis} is {:.12}, expected {:.12}",
            got_low[axis],
            low[axis]
        );
        assert!(
            (got_high[axis] - high[axis]).abs() <= SLACK,
            "{name}: high axis {axis} is {:.12}, expected {:.12}",
            got_high[axis],
            high[axis]
        );
    }
    built.shape
}

#[test]
fn the_thirteen_round_two_cut_parts_keep_the_base_box() {
    let box20 = [0.0, 0.0, 0.0];
    let hi20 = [20.0, 20.0, 10.0];
    let hi20z5 = [20.0, 20.0, 5.0];
    let hi30 = [30.0, 30.0, 20.0];
    let cases: Vec<(&str, Value, [f64; 3], [f64; 3])> = vec![
        (
            "bugs_bp_cone_edge",
            json!({"ops":[
                {"id":"a","op":"box","size":[20,20,10],"at":[0,0,0]},
                {"id":"c","op":"cone","radius1":1.5,"radius2":4.5,"height":3,"at":[3,3,7],"dir":[0,0,1]},
                {"id":"p","op":"cut","base":"a","tools":["c"]}
            ]}),
            box20,
            hi20,
        ),
        (
            "bugs_cone_edge_x",
            json!({"ops":[
                {"id":"a","op":"box","size":[20,20,10],"at":[0,0,0]},
                {"id":"c","op":"cone","radius1":1.5,"radius2":4.5,"height":3,"at":[3,10,7],"dir":[0,0,1]},
                {"id":"p","op":"cut","base":"a","tools":["c"]}
            ]}),
            box20,
            hi20,
        ),
        (
            "bugs_cone_y_top",
            json!({"ops":[
                {"id":"a","op":"box","size":[20,20,10],"at":[0,0,0]},
                {"id":"c","op":"cone","radius1":2,"radius2":5,"height":20,"at":[10,0,8],"dir":[0,1,0]},
                {"id":"p","op":"cut","base":"a","tools":["c"]}
            ]}),
            box20,
            hi20,
        ),
        (
            "bugs_csk_near_edge",
            json!({"ops":[
                {"id":"a","op":"box","size":[20,20,5],"at":[0,0,0]},
                {"id":"c","op":"cone","radius1":1.6,"radius2":4.0,"height":2.4,"at":[2.5,10,2.6],"dir":[0,0,1]},
                {"id":"h","op":"cylinder","radius":1.6,"height":7,"at":[2.5,10,-1],"dir":[0,0,1]},
                {"id":"p","op":"cut","base":"a","tools":["c","h"]}
            ]}),
            box20,
            hi20z5,
        ),
        (
            "r_angled_hole",
            json!({"ops":[
                {"id":"a","op":"box","size":[30,30,20],"at":[0,0,0]},
                {"id":"h","op":"cylinder","radius":2.05,"height":40,"at":[15,-5,0],"dir":[0,1,1]},
                {"id":"p","op":"cut","base":"a","tools":["h"]}
            ]}),
            box20,
            hi30,
        ),
        (
            "r_ball_pocket",
            json!({"ops":[
                {"id":"a","op":"box","size":[20,20,10],"at":[0,0,0]},
                {"id":"s","op":"sphere","radius":4,"at":[10,10,10]},
                {"id":"c","op":"cone","radius1":1.5,"radius2":4.5,"height":3,"at":[3,3,7],"dir":[0,0,1]},
                {"id":"p","op":"cut","base":"a","tools":["s","c"]}
            ]}),
            box20,
            hi20,
        ),
        (
            "r2_bp_both_in",
            json!({"ops":[
                {"id":"a","op":"box","size":[20,20,10],"at":[0,0,0]},
                {"id":"s","op":"sphere","radius":4,"at":[10,10,10]},
                {"id":"c","op":"cone","radius1":1.5,"radius2":4.5,"height":3,"at":[4,15,7],"dir":[0,0,1]},
                {"id":"p","op":"cut","base":"a","tools":["s","c"]}
            ]}),
            box20,
            hi20,
        ),
        (
            "r2_bp_cone_edge",
            json!({"ops":[
                {"id":"a","op":"box","size":[20,20,10],"at":[0,0,0]},
                {"id":"c","op":"cone","radius1":1.5,"radius2":4.5,"height":3,"at":[3,3,7],"dir":[0,0,1]},
                {"id":"p","op":"cut","base":"a","tools":["c"]}
            ]}),
            box20,
            hi20,
        ),
        (
            "r2_cone_edge_x",
            json!({"ops":[
                {"id":"a","op":"box","size":[20,20,10],"at":[0,0,0]},
                {"id":"c","op":"cone","radius1":1.5,"radius2":4.5,"height":3,"at":[3,10,7],"dir":[0,0,1]},
                {"id":"p","op":"cut","base":"a","tools":["c"]}
            ]}),
            box20,
            hi20,
        ),
        (
            "r2_sphere_edge",
            json!({"ops":[
                {"id":"a","op":"box","size":[20,20,10],"at":[0,0,0]},
                {"id":"s","op":"sphere","radius":4,"at":[2,10,10]},
                {"id":"p","op":"cut","base":"a","tools":["s"]}
            ]}),
            box20,
            hi20,
        ),
        (
            "r3_cone_y_top",
            json!({"ops":[
                {"id":"a","op":"box","size":[20,20,10],"at":[0,0,0]},
                {"id":"c","op":"cone","radius1":2,"radius2":5,"height":20,"at":[10,0,8],"dir":[0,1,0]},
                {"id":"p","op":"cut","base":"a","tools":["c"]}
            ]}),
            box20,
            hi20,
        ),
        (
            "r3_csk_near_edge",
            json!({"ops":[
                {"id":"a","op":"box","size":[20,20,5],"at":[0,0,0]},
                {"id":"c","op":"cone","radius1":1.6,"radius2":4.0,"height":2.4,"at":[2.5,10,2.6],"dir":[0,0,1]},
                {"id":"h","op":"cylinder","radius":1.6,"height":7,"at":[2.5,10,-1],"dir":[0,0,1]},
                {"id":"p","op":"cut","base":"a","tools":["c","h"]}
            ]}),
            box20,
            hi20z5,
        ),
        (
            "r3_torus_side",
            json!({"ops":[
                {"id":"a","op":"box","size":[20,20,10],"at":[0,0,0]},
                {"id":"t","op":"torus","radius1":6,"radius2":2,"at":[3,10,5]},
                {"id":"p","op":"cut","base":"a","tools":["t"]}
            ]}),
            box20,
            hi20,
        ),
    ];
    for (name, recipe, low, high) in cases {
        check_box(name, recipe, low, high);
    }
}

#[test]
fn cut_tools_crossing_curved_faces_stay_inside_the_base_box() {
    // A deterministic spread of cuts whose tool pokes out through a box face
    // near a curved surface: vertical cones off the top and side, spheres at
    // the top edge, tori through a side, and a tilted cylinder out the bottom.
    let base = json!({"id":"a","op":"box","size":[20,20,10],"at":[0,0,0]});
    let mut recipes: Vec<(String, Value)> = Vec::new();
    for (index, &(ax, ay, z0, r1, r2)) in [
        (2.4, 9.0, 6.8, 1.4, 4.4),
        (3.6, 11.5, 7.2, 1.7, 4.7),
        (1.8, 6.0, 6.5, 1.3, 4.1),
        (2.5, 13.0, 6.9, 1.6, 4.8),
    ]
    .iter()
    .enumerate()
    {
        recipes.push((
            format!("vertical_cone_{index}"),
            json!({"ops":[
                base,
                {"id":"t","op":"cone","radius1":r1,"radius2":r2,"height":3,"at":[ax,ay,z0],"dir":[0,0,1]},
                {"id":"p","op":"cut","base":"a","tools":["t"]}
            ]}),
        ));
    }
    for (index, &(ax, z0, r1, r2)) in [
        (9.0, 8.2, 2.1, 5.0),
        (11.2, 8.6, 1.9, 5.1),
        (8.4, 7.8, 2.3, 4.8),
    ]
    .iter()
    .enumerate()
    {
        recipes.push((
            format!("side_cone_{index}"),
            json!({"ops":[
                base,
                {"id":"t","op":"cone","radius1":r1,"radius2":r2,"height":20,"at":[ax,0,z0],"dir":[0,1,0]},
                {"id":"p","op":"cut","base":"a","tools":["t"]}
            ]}),
        ));
    }
    for (index, &(cx, cy, cz, r)) in [
        (2.2, 10.0, 10.0, 3.8),
        (2.6, 8.0, 9.7, 4.4),
        (1.9, 12.0, 9.5, 4.1),
    ]
    .iter()
    .enumerate()
    {
        recipes.push((
            format!("edge_sphere_{index}"),
            json!({"ops":[
                base,
                {"id":"t","op":"sphere","radius":r,"at":[cx,cy,cz]},
                {"id":"p","op":"cut","base":"a","tools":["t"]}
            ]}),
        ));
    }
    for (index, &(cx, cy, major, minor)) in [
        (3.0, 10.0, 6.0, 2.0),
        (2.6, 9.0, 5.8, 1.8),
        (3.4, 11.5, 6.2, 2.1),
    ]
    .iter()
    .enumerate()
    {
        recipes.push((
            format!("side_torus_{index}"),
            json!({"ops":[
                base,
                {"id":"t","op":"torus","radius1":major,"radius2":minor,"at":[cx,cy,5.0]},
                {"id":"p","op":"cut","base":"a","tools":["t"]}
            ]}),
        ));
    }
    for (index, &(cx, r)) in [(12.0, 2.1), (8.5, 1.9), (16.0, 2.4)].iter().enumerate() {
        recipes.push((
            format!("tilted_cylinder_{index}"),
            json!({"ops":[
                {"id":"a","op":"box","size":[30,30,20],"at":[0,0,0]},
                {"id":"t","op":"cylinder","radius":r,"height":45,"at":[cx,-5,0],"dir":[0,1,1]},
                {"id":"p","op":"cut","base":"a","tools":["t"]}
            ]}),
        ));
    }
    for (name, recipe) in recipes {
        let high = if name.starts_with("tilted") {
            [30.0, 30.0, 20.0]
        } else {
            [20.0, 20.0, 10.0]
        };
        check_box(&name, recipe, [0.0, 0.0, 0.0], high);
    }
}
