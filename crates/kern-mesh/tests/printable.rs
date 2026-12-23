//! Parts made the way the owner makes them, from a recipe, must come out as a
//! closed STL. The closedness check here is its own: it reads the binary STL
//! bytes back and joins corners by their single-precision position, as a
//! slicer does.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use kern_script::{Recipe, build_result};
use serde_json::{Value, json};

type Corner = [u32; 3];

fn corners_of(stl: &[u8]) -> Vec<[Corner; 3]> {
    let count = u32::from_le_bytes(stl[80..84].try_into().unwrap()) as usize;
    assert_eq!(stl.len(), 84 + 50 * count);
    let word = |at: usize| {
        let value = f32::from_le_bytes(stl[at..at + 4].try_into().unwrap());
        (value + 0.0).to_bits()
    };
    (0..count)
        .map(|t| {
            let base = 84 + 50 * t + 12;
            std::array::from_fn(|c| std::array::from_fn(|x| word(base + 12 * c + 4 * x)))
        })
        .collect()
}

fn assert_printable(name: &str, ops: Value, deflection: f64) {
    let mut ops = ops;
    for (line, op) in ops.as_array_mut().unwrap().iter_mut().enumerate() {
        op["line"] = json!(line + 1);
    }
    let result = ops.as_array().unwrap().last().unwrap()["id"].clone();
    let text = json!({ "ops": ops, "result": result }).to_string();
    let recipe = Recipe::parse(&text).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let built = build_result(&recipe).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let mesh = kern_mesh::mesh(&built.shape, deflection).unwrap_or_else(|e| panic!("{name}: {e}"));

    let mut edges: BTreeMap<(Corner, Corner), usize> = BTreeMap::new();
    for [a, b, c] in corners_of(&kern_mesh::write_binary(&mesh)) {
        assert!(a != b && b != c && c != a, "{name}: degenerate triangle");
        for edge in [(a, b), (b, c), (c, a)] {
            *edges.entry(edge).or_default() += 1;
        }
    }
    for (&(a, b), &n) in &edges {
        assert_eq!(n, 1, "{name}: an edge is used twice the same way");
        assert!(edges.contains_key(&(b, a)), "{name}: an edge is open");
    }

    let exact = kern_topo::measure(&built.shape).unwrap();
    let error = (mesh.volume() - exact.volume).abs();
    assert!(
        error <= exact.area * deflection,
        "{name}: volume {} against {}",
        mesh.volume(),
        exact.volume
    );
}

fn cube(id: &str, size: [f64; 3], at: [f64; 3]) -> Value {
    json!({"id": id, "op": "box", "size": size, "at": at})
}

fn cylinder(id: &str, radius: f64, height: f64, at: [f64; 3], dir: [f64; 3]) -> Value {
    json!({"id": id, "op": "cylinder", "radius": radius, "height": height, "at": at, "dir": dir})
}

fn ball(id: &str, radius: f64, at: [f64; 3]) -> Value {
    json!({"id": id, "op": "sphere", "radius": radius, "at": at})
}

fn combine(id: &str, op: &str, base: &str, tools: &[&str]) -> Value {
    json!({"id": id, "op": op, "base": base, "tools": tools})
}

const Z: [f64; 3] = [0.0, 0.0, 1.0];

// Root cause: each face sampled its own boundary, so the plate and the wall of
// a hole through it disagreed about the points of the circle they share.
// A sweep whose lateral face winds a whole turn round its own B-spline
// domain (the parameter range is [0, 1], not 0..2pi) used to close its loop
// with a chord across the chart; it has to be cut open through a shared boundary
// vertex and meshed closed.
#[test]
fn a_winding_round_sweep_meshes_strictly_manifold() {
    let text = json!({"result": "pipe", "ops": [
        {"id": "tube", "line": 1, "op": "sweep",
         "profile": [[-12.0, 0.0, 0.0], {"arc_through": [0.0, -12.0, 0.0]},
                     [12.0, 0.0, 0.0], {"arc_through": [0.0, 12.0, 0.0]}],
         "path": [[0.0, 0.0, 0.0], [30.0, 0.0, 60.0]]},
        {"id": "bore", "line": 2, "op": "sweep",
         "profile": [[-8.0, 0.0, 0.0], {"arc_through": [0.0, -8.0, 0.0]},
                     [8.0, 0.0, 0.0], {"arc_through": [0.0, 8.0, 0.0]}],
         "path": [[-0.5, 0.0, -1.0], [30.5, 0.0, 61.0]]},
        {"id": "pipe", "line": 3, "op": "cut", "base": "tube", "tools": ["bore"]},
    ]})
    .to_string();
    let built = build_result(&Recipe::parse(&text).unwrap()).unwrap();
    let options = kern_mesh::MeshOptions {
        deflection: 0.05,
        angle: None,
        max_edge: None,
        volume_tolerance: Some(0.001),
    };
    strictly_printable("pipe sweep", &built.shape, &options);
}

// Round 23 `repro_twisted_sweep.json`: a twisted straight square sweep has
// bilinear ruled B-spline sides. Refining their normal turn without checking
// that the chord leaves the surface kept bisecting rulings toward the fixed
// boundary edges until the chart grid collapsed.
#[test]
fn a_twisted_straight_sweep_meshes_strictly_manifold() {
    let text = json!({"result": "bar", "ops": [
        {"id": "bar", "line": 1, "op": "sweep",
         "profile": [[-4.0, -2.0, 0.0], [4.0, -2.0, 0.0],
                     [4.0, 2.0, 0.0], [-4.0, 2.0, 0.0]],
         "path": [[0.0, 0.0, 0.0], [0.0, 0.0, 10.0]],
         "twist_deg": 90}
    ]})
    .to_string();
    let built = build_result(&Recipe::parse(&text).unwrap()).unwrap();
    let options = kern_mesh::MeshOptions {
        deflection: 0.05,
        angle: None,
        max_edge: None,
        volume_tolerance: Some(0.001),
    };
    strictly_printable("twisted sweep", &built.shape, &options);
}

// A box cutting a torus trims the torus face so its boundary runs through an
// interior tangent extreme of the chart; that extreme used to be inserted on
// top of a boundary segment and stop the triangulation.
#[test]
fn a_box_cut_torus_meshes_strictly_manifold() {
    let text = json!({"result": "p", "ops": [
        {"id": "a", "line": 1, "op": "box", "size": [20, 20, 10]},
        {"id": "t", "line": 2, "op": "torus", "radius1": 6, "radius2": 2, "at": [3, 10, 5]},
        {"id": "p", "line": 3, "op": "cut", "base": "a", "tools": ["t"]},
    ]})
    .to_string();
    let built = build_result(&Recipe::parse(&text).unwrap()).unwrap();
    let options = kern_mesh::MeshOptions::new(0.05);
    strictly_printable("box cut torus", &built.shape, &options);
}

// A sphere cut by a cylinder tangent to its side has a bounding box rounded to
// the true sphere limits, not to the cylinder's flat sides.
#[test]
fn a_sphere_side_cut_has_the_exact_bounding_box() {
    let text = json!({"result": "body", "ops": [
        {"id": "a", "line": 1, "op": "sphere", "at": [0, 0, 10], "radius": 10},
        {"id": "h", "line": 2, "op": "cylinder", "at": [-15, 0, 10], "radius": 5,
         "height": 30, "dir": [1, 0, 0]},
        {"id": "body", "line": 3, "op": "cut", "base": "a", "tools": ["h"]},
    ]})
    .to_string();
    let built = build_result(&Recipe::parse(&text).unwrap()).unwrap();
    let (low, high) = kern_topo::bounds(&built.shape).unwrap();
    let half = 5.0 * 3.0_f64.sqrt();
    assert!((low.x + half).abs() < 1e-9, "{low:?} {high:?}");
    assert!((high.x - half).abs() < 1e-9, "{low:?} {high:?}");
}

// `angle` and `max_edge` must actually refine the mesh and keep it closed;
// the volume must stay within the requested share of the exact volume.
#[test]
fn angle_and_max_edge_refine_the_mesh() {
    let text = json!({"result": "s", "ops": [ball("s", 10.0, [0.0; 3])]}).to_string();
    let built = build_result(&Recipe::parse(&text).unwrap()).unwrap();
    let plain =
        kern_mesh::mesh_with_options(&built.shape, &kern_mesh::MeshOptions::new(0.05)).unwrap();
    let options = kern_mesh::MeshOptions {
        deflection: 0.05,
        angle: Some(12.0_f64.to_radians()),
        max_edge: Some(4.0),
        volume_tolerance: Some(0.001),
    };
    let refined = strictly_printable("sphere options", &built.shape, &options);
    assert!(refined.triangles().len() > plain.triangles().len());
    for [a, b, c] in refined.triangles() {
        for (p, q) in [(*a, *b), (*b, *c), (*c, *a)] {
            let length = (refined.vertices()[p as usize] - refined.vertices()[q as usize]).norm();
            assert!(length <= 4.0 + 1e-9, "edge length {length}");
        }
    }
}

fn strictly_printable(
    name: &str,
    shape: &kern_topo::Shape,
    options: &kern_mesh::MeshOptions,
) -> kern_mesh::TriangleMesh {
    let mesh =
        kern_mesh::mesh_with_options(shape, options).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut directed: BTreeMap<(Corner, Corner), usize> = BTreeMap::new();
    let mut undirected: BTreeMap<(Corner, Corner), usize> = BTreeMap::new();
    for [a, b, c] in corners_of(&kern_mesh::write_binary(&mesh)) {
        assert!(a != b && b != c && c != a, "{name}: degenerate triangle");
        for (u, v) in [(a, b), (b, c), (c, a)] {
            *directed.entry((u, v)).or_default() += 1;
            *undirected.entry((u.min(v), u.max(v))).or_default() += 1;
        }
    }
    for (&(a, b), &n) in &directed {
        assert_eq!(n, 1, "{name}: an edge is used twice the same way");
        assert_eq!(
            directed.get(&(b, a)).copied(),
            Some(1),
            "{name}: an edge is open"
        );
    }
    for &n in undirected.values() {
        assert_eq!(n, 2, "{name}: an edge is shared by {n} triangles");
    }
    let exact = kern_topo::measure(shape).unwrap();
    let error = (mesh.volume() - exact.volume).abs();
    assert!(
        error <= exact.volume.abs() * 0.001 + 1e-9,
        "{name}: volume {} against {}",
        mesh.volume(),
        exact.volume
    );
    mesh
}

#[test]
fn a_plate_with_holes() {
    assert_printable(
        "plate",
        json!([
            cube("plate", [80.0, 50.0, 5.0], [0.0; 3]),
            cylinder("a", 2.25, 9.0, [6.0, 6.0, -2.0], Z),
            cylinder("b", 7.0, 9.0, [40.0, 25.0, -2.0], Z),
            combine("part", "cut", "plate", &["a", "b"]),
        ]),
        0.05,
    );
}

#[test]
fn a_stepped_shaft() {
    assert_printable(
        "shaft",
        json!([
            cylinder("a", 8.0, 20.0, [0.0; 3], Z),
            cylinder("b", 5.0, 40.0, [0.0; 3], Z),
            combine("part", "fuse", "a", &["b"]),
        ]),
        0.05,
    );
}

#[test]
fn a_hole_drilled_across_a_round_bar() {
    assert_printable(
        "cross drilled",
        json!([
            cylinder("bar", 10.0, 40.0, [0.0; 3], Z),
            cylinder("drill", 4.0, 40.0, [-20.0, 0.0, 20.0], [1.0, 0.0, 0.0]),
            combine("part", "cut", "bar", &["drill"]),
        ]),
        0.05,
    );
}

// Root cause: faces whose region is "a rectangle minus holes" were refused.
#[test]
fn an_open_shell_with_a_port() {
    assert_printable(
        "shell",
        json!([
            cube("b", [80.0, 50.0, 30.0], [0.0; 3]),
            {"id": "s", "op": "shell", "base": "b", "thickness": 2,
             "open_faces": [{"near": [40, 25, 30]}]},
            cube("usb", [4.0, 10.0, 5.0], [-1.0, 20.0, 8.0]),
            cylinder("h", 1.6, 4.0, [10.0, 10.0, -1.0], Z),
            combine("part", "cut", "s", &["usb", "h"]),
        ]),
        0.05,
    );
}

// Root cause: a sphere cut open was gridded as if it were whole.
#[test]
fn a_dome_cap_with_a_hole() {
    assert_printable(
        "dome",
        json!([
            ball("s", 20.0, [0.0; 3]),
            cube("half", [50.0, 50.0, 25.0], [-25.0, -25.0, 0.0]),
            combine("hemi", "common", "s", &["half"]),
            ball("void", 18.0, [0.0; 3]),
            combine("cup", "cut", "hemi", &["void"]),
            cylinder("hole", 3.0, 15.0, [0.0, 0.0, 10.0], Z),
            combine("part", "cut", "cup", &["hole"]),
        ]),
        0.05,
    );
}

// Root cause: the two circles that cut a torus in half bound either half, and
// the mesher filled whichever had the wider gap, not the one on the face's side.
#[test]
fn half_a_torus() {
    for z in [0.0, -20.0] {
        assert_printable(
            "half torus",
            json!([
                {"id": "t", "op": "torus", "radius1": 20, "radius2": 5},
                cube("b", [80.0, 80.0, 20.0], [-40.0, -40.0, z]),
                combine("part", "cut", "t", &["b"]),
            ]),
            0.05,
        );
    }
}

#[test]
fn cones_to_a_point_either_way_up() {
    for (bottom, top) in [(10.0, 0.0), (0.0, 10.0), (10.0, 4.0)] {
        assert_printable(
            "cone",
            json!([{"id": "c", "op": "cone", "radius1": bottom, "radius2": top, "height": 20}]),
            0.05,
        );
    }
}

#[test]
fn spheres_with_holes() {
    assert_printable(
        "bored through",
        json!([
            ball("s", 10.0, [0.0; 3]),
            cylinder("b", 4.0, 40.0, [0.0, 0.0, -20.0], Z),
            combine("part", "cut", "s", &["b"]),
        ]),
        0.05,
    );
    assert_printable(
        "bored blind",
        json!([
            ball("s", 10.0, [0.0; 3]),
            cylinder("b", 3.0, 40.0, [0.0, 0.0, 3.0], Z),
            combine("part", "cut", "s", &["b"]),
        ]),
        0.05,
    );
    assert_printable(
        "octant",
        json!([
            ball("s", 10.0, [0.0; 3]),
            cube("b", [20.0; 3], [0.0; 3]),
            combine("part", "common", "s", &["b"]),
        ]),
        0.05,
    );
}

#[test]
fn a_closed_cavity() {
    assert_printable(
        "hollow ball",
        json!([
            ball("s", 10.0, [0.0; 3]),
            ball("void", 7.0, [0.0; 3]),
            combine("part", "cut", "s", &["void"]),
        ]),
        0.05,
    );
}

#[test]
fn a_filleted_rim() {
    assert_printable(
        "rim",
        json!([
            cylinder("c", 10.0, 20.0, [0.0; 3], Z),
            {"id": "part", "op": "fillet", "base": "c", "radius": 2,
             "edges": [{"near": [0, 10, 20]}]},
        ]),
        0.05,
    );
}

#[test]
fn shells_round_and_filleted() {
    assert_printable(
        "cup",
        json!([
            cylinder("c", 15.0, 25.0, [0.0; 3], Z),
            {"id": "part", "op": "shell", "base": "c", "thickness": 2,
             "open_faces": [{"near": [0, 0, 25]}]},
        ]),
        0.05,
    );
    assert_printable(
        "filleted box shell",
        json!([
            cube("b", [40.0, 30.0, 20.0], [0.0; 3]),
            {"id": "f", "op": "fillet", "base": "b", "radius": 4,
             "edges": [{"near": [0, 0, 10]}, {"near": [40, 0, 10]},
                       {"near": [40, 30, 10]}, {"near": [0, 30, 10]}]},
            {"id": "part", "op": "shell", "base": "f", "thickness": 2,
             "open_faces": [{"near": [20, 15, 20]}]},
        ]),
        0.05,
    );
}

// The chords of the outside of the wall dip further in than the wall is thick.
#[test]
fn a_wall_thinner_than_the_deflection() {
    assert_printable(
        "thin tube",
        json!([
            cylinder("a", 10.0, 20.0, [0.0; 3], Z),
            cylinder("b", 9.98, 40.0, [0.0, 0.0, -10.0], Z),
            combine("part", "cut", "a", &["b"]),
        ]),
        0.2,
    );
    assert_printable(
        "eccentric tube",
        json!([
            cylinder("a", 10.0, 20.0, [0.0; 3], Z),
            cylinder("b", 8.0, 40.0, [1.95, 0.0, -10.0], Z),
            combine("part", "cut", "a", &["b"]),
        ]),
        0.3,
    );
}

#[test]
fn two_bodies_in_one_file() {
    assert_printable(
        "two solids",
        json!([
            cube("a", [10.0; 3], [0.0; 3]),
            cube("b", [10.0; 3], [20.0, 0.0, 0.0]),
            combine("part", "fuse", "a", &["b"]),
        ]),
        0.05,
    );
}

// A hole that just grazes the side of a block is a valid closed solid with a
// zero-width tangent wall (FreeCAD/OCCT build it too). It meshes: the two
// sheets that meet along the tangent line share two triangles on it, each
// edge is used once each way, and no edge is open.
#[test]
fn a_hole_tangent_to_a_side_meshes_with_the_tangent_seam_closed() {
    let text = json!({"result": "part", "ops": [
        {"id": "a", "line": 1, "op": "box", "size": [10, 10, 10]},
        {"id": "h", "line": 2, "op": "cylinder", "radius": 2, "height": 12, "at": [2, 5, -1]},
        {"id": "part", "line": 3, "op": "cut", "base": "a", "tools": ["h"]},
    ]})
    .to_string();
    let built = build_result(&Recipe::parse(&text).unwrap()).unwrap();
    let mesh = kern_mesh::mesh(&built.shape, 0.05).unwrap();
    let exact = kern_topo::measure(&built.shape).unwrap();
    assert!(
        (mesh.volume() - exact.volume).abs() <= exact.area * 0.05,
        "mesh volume {} against {}",
        mesh.volume(),
        exact.volume
    );
    let mut edges: BTreeMap<(Corner, Corner), usize> = BTreeMap::new();
    for [a, b, c] in corners_of(&kern_mesh::write_binary(&mesh)) {
        assert!(a != b && b != c && c != a);
        for edge in [(a, b), (b, c), (c, a)] {
            *edges.entry(edge).or_default() += 1;
        }
    }
    for (&(a, b), &count) in &edges {
        assert_eq!(
            edges.get(&(b, a)).copied().unwrap_or(0),
            count,
            "an edge is open or uneven"
        );
    }
    let a = [0.0_f32.to_bits(), 5.0_f32.to_bits(), 0.0_f32.to_bits()];
    let b = [0.0_f32.to_bits(), 5.0_f32.to_bits(), 10.0_f32.to_bits()];
    assert_eq!(edges.get(&(a, b)).copied(), Some(1), "tangent line up");
    assert_eq!(edges.get(&(b, a)).copied(), Some(1), "tangent line down");
}

// The default is a chord tolerance, so a finer one has to buy accuracy: each
// halving of the deflection must bring the mesh volume closer to the exact
// volume, and the FDM default must be close.
#[test]
fn a_finer_deflection_gets_closer_to_the_exact_volume() {
    let text = json!({"result": "s", "ops": [ball("s", 10.0, [0.0; 3])]}).to_string();
    let built = build_result(&Recipe::parse(&text).unwrap()).unwrap();
    let exact = kern_topo::measure(&built.shape).unwrap().volume;
    let errors: Vec<f64> = [0.4, 0.2, 0.1, 0.05, 0.025]
        .into_iter()
        .map(|deflection| {
            let mesh = kern_mesh::mesh(&built.shape, deflection).unwrap();
            (mesh.volume() - exact).abs()
        })
        .collect();
    assert!(
        errors.windows(2).all(|pair| pair[1] < pair[0]),
        "volume errors did not shrink: {errors:?}"
    );
    assert!(
        errors.last().unwrap() < &(0.005 * exact),
        "0.025 mm left an error of {}, against a volume of {exact}",
        errors.last().unwrap()
    );
}

/// A bore as wide as its plate is thick leaves a band whose loop runs along
/// the only meridian both ends share.
#[test]
fn a_bore_flush_with_two_sides_of_its_plate() {
    assert_printable(
        "a bore flush with two sides of its plate",
        json!([{"id": "plate", "op": "box", "size": [45, 35, 5]}, {"id": "knuckle", "op": "cylinder", "radius": 6, "height": 20, "at": [0, 35, 2.5], "dir": [1, 0, 0]}, {"id": "body", "op": "fuse", "base": "plate", "tools": ["knuckle"]}, {"id": "bore", "op": "cylinder", "radius": 2.5, "height": 22, "at": [-1, 35, 2.5], "dir": [1, 0, 0]}, {"id": "hinged", "op": "cut", "base": "body", "tools": ["bore"]}, {"id": "holes", "op": "hole", "base": "hinged", "diameter": 5, "positions": [[32, 15, 5], [32, 26, 5]], "depth": 5}]),
        0.05,
    );
}

/// A hole whose edge only touches the end circle of a tube: chords of the
/// circle on a ring chart used to cut across the hole.
#[test]
fn a_cross_hole_that_grazes_the_rim_of_a_tube() {
    assert_printable(
        "a cross hole that grazes the rim of a tube",
        json!([{"id": "bar", "op": "cylinder", "radius": 15, "height": 20}, {"id": "bore", "op": "cylinder", "radius": 8, "height": 22, "at": [0, 0, -1]}, {"id": "tube", "op": "cut", "base": "bar", "tools": ["bore"]}, {"id": "part", "op": "hole", "base": "tube", "diameter": 20, "depth": 7.5, "positions": [[15, 0, 10], [-15, 0, 10]]}]),
        0.05,
    );
}

#[test]
fn two_equal_bars_that_meet_in_a_corner() {
    assert_printable(
        "two equal bars that meet in a corner",
        json!([{"id": "bar", "op": "cylinder", "at": [0.0, 10.0, 10.0], "radius": 4.0, "height": 24.0, "dir": [1.0, 0.0, 0.0]}, {"id": "riser", "op": "cylinder", "at": [20.0, 10.0, 10.0], "radius": 4.0, "height": 16.0, "dir": [0.0, 0.0, 1.0]}, {"id": "body", "op": "fuse", "base": "bar", "tools": ["riser"]}]),
        0.05,
    );
}

#[test]
fn a_hole_through_a_torus_band_on_its_cut() {
    assert_printable(
        "a hole through a torus band on its cut",
        json!([{"id": "b", "op": "cylinder", "radius": 10, "height": 6, "at": [0, 0, 0], "dir": [0, 0, 1]}, {"id": "f", "op": "fillet", "base": "b", "radius": 1.5, "edges": [{"near": [0, 10, 6]}]}, {"id": "c", "op": "cylinder", "radius": 0.3, "height": 4, "at": [7, 0, 5.2], "dir": [1, 0, 0]}, {"id": "u", "op": "cut", "base": "f", "tools": ["c"]}]),
        0.05,
    );
}

/// Each round is given as two arcs through rounded points, on two circles a
/// hair apart; the moved arcs must still meet where the arcs do.
#[test]
fn a_stadium_box_whose_rounds_are_two_arcs_each() {
    assert_printable(
        "a stadium box whose rounds are two arcs each",
        json!([{"id": "body", "op": "prism", "polygon": [[-8.0, -5.0, 0], [8.0, -5.0, 0], {"arc_through": [11.5355339, -3.5355339, 0]}, [13.0, 0, 0], {"arc_through": [11.5355339, 3.5355339, 0]}, [8.0, 5.0, 0], [-8.0, 5.0, 0], {"arc_through": [-11.5355339, 3.5355339, 0]}, [-13.0, 0, 0], {"arc_through": [-11.5355339, -3.5355339, 0]}], "vector": [0, 0, 10.0]}, {"id": "part", "op": "shell", "base": "body", "thickness": 1.0, "open_faces": [{"near": [0, 0, 10.0]}]}]),
        0.05,
    );
}

/// The lower ring keeps the band outside the upper one, although a probe also
/// reads the band inside it as a face; volume and mesh must agree on which.
#[test]
fn two_stacked_rings_with_a_cone_through_them() {
    assert_printable(
        "two stacked rings with a cone through them",
        json!([{"id": "a", "op": "torus", "radius1": 5.8707, "radius2": 2.4897, "at": [-1.1899, 1.2742, 0.8614], "dir": [0.0, 0.0, 1.0]}, {"id": "b", "op": "torus", "radius1": 5.8707, "radius2": 2.5843, "at": [-1.1899, 1.2742, 0.5360687957644718], "dir": [0.0, 0.0, 1.0]}, {"id": "c", "op": "cone", "radius1": 4.8118, "radius2": 1.8939, "height": 9.5281, "at": [-0.2458, 3.4421, -0.64965], "dir": [0.0, 0.0, 1.0]}, {"id": "t1", "op": "fuse", "base": "a", "tools": ["b"]}, {"id": "t2", "op": "fuse", "base": "c", "tools": ["t1"]}]),
        0.05,
    );
}
