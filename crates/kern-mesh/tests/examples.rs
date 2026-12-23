//! Every part the repository ships as an example must come out of `kern mesh`
//! as a printable solid, not only the hand-written shapes in `printable.rs`.
//!
//! Each `examples/*/*.json` and `examples/parts/*/*.json` recipe is built,
//! meshed at a 0.005 mm chord tolerance, written as binary STL, and read back
//! the way a slicer reads it: corners rounded to single precision and welded by
//! position. The triangles must be watertight, consistently wound outward, free
//! of degenerate and duplicate facets, and enclose the exact volume within
//! 0.1%. At 0.05 mm the chord tolerance alone is worth up to a percent, so the
//! 0.1% bar is only meaningful on a mesh this fine; the tool that runs the same
//! check over the benchmark parts is `evidence/printable/check.py`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use kern_script::{Recipe, build_result};

type Corner = [u32; 3];

/// The chord tolerance this test meshes at, in millimetres.
const DEFLECTION: f64 = 0.005;

/// How far the mesh volume may sit from the exact volume, as a fraction.
const VOLUME_FRACTION: f64 = 1e-3;

struct Facet {
    normal: [f32; 3],
    corners: [Corner; 3],
}

fn facets_of(stl: &[u8]) -> Vec<Facet> {
    assert!(stl.len() >= 84, "an STL shorter than its header");
    let count = u32::from_le_bytes(stl[80..84].try_into().unwrap()) as usize;
    assert_eq!(
        stl.len(),
        84 + 50 * count,
        "the STL length disagrees with its triangle count"
    );
    let word = |at: usize| {
        let value = f32::from_le_bytes(stl[at..at + 4].try_into().unwrap());
        // Adding zero turns -0.0 into 0.0, so the two weld.
        (value + 0.0).to_bits()
    };
    (0..count)
        .map(|triangle| {
            let base = 84 + 50 * triangle;
            let normal = std::array::from_fn(|axis| word(base + 4 * axis));
            let coordinates: [[u32; 3]; 3] = std::array::from_fn(|corner| {
                std::array::from_fn(|axis| word(base + 12 + 12 * corner + 4 * axis))
            });
            let f = |bits: u32| f32::from_bits(bits);
            Facet {
                normal: normal.map(f),
                corners: coordinates,
            }
        })
        .collect()
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn check(name: &str, path: &Path) {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{name}: {path:?}: {e}"));
    let recipe = Recipe::parse(&text).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let built = build_result(&recipe).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let exact = kern_topo::measure(&built.shape).unwrap().volume;
    let mesh = kern_mesh::mesh(&built.shape, DEFLECTION).unwrap_or_else(|e| panic!("{name}: {e}"));
    let facets = facets_of(&kern_mesh::write_binary(&mesh));
    assert!(!facets.is_empty(), "{name}: no triangles");

    let mut edges: BTreeMap<(Corner, Corner), usize> = BTreeMap::new();
    let mut seen: BTreeMap<[Corner; 3], usize> = BTreeMap::new();
    let mut signed_volume = 0.0;
    for facet in &facets {
        let [a, b, c] = facet.corners;
        assert!(
            a != b && b != c && c != a,
            "{name}: a triangle repeats a corner"
        );
        let mut sorted = [a, b, c];
        sorted.sort();
        *seen.entry(sorted).or_default() += 1;
        for edge in [(a, b), (b, c), (c, a)] {
            *edges.entry(edge).or_default() += 1;
        }

        // The stored normal is a unit vector along the winding, which is what a
        // slicer uses to decide which side is outside.
        let position = |corner: Corner| -> [f64; 3] {
            // Recover the coordinate from the bits the STL stores.
            [
                f64::from(f32::from_bits(corner[0])),
                f64::from(f32::from_bits(corner[1])),
                f64::from(f32::from_bits(corner[2])),
            ]
        };
        let (pa, pb, pc) = (position(a), position(b), position(c));
        let winding = cross(
            [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]],
            [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]],
        );
        let length = dot(winding, winding).sqrt();
        assert!(length > 0.0, "{name}: a triangle has no area");
        let stored = [
            f64::from(facet.normal[0]),
            f64::from(facet.normal[1]),
            f64::from(facet.normal[2]),
        ];
        let stored_length = dot(stored, stored);
        assert!(
            (stored_length - 1.0).abs() < 1e-4,
            "{name}: a stored normal is not a unit vector ({stored:?})"
        );
        assert!(
            dot(stored, winding) / length > 0.999,
            "{name}: a stored normal points against its winding"
        );
        signed_volume += dot(pa, cross(pb, pc)) / 6.0;
    }
    for (&(a, b), &count) in &edges {
        assert_eq!(count, 1, "{name}: a directed edge is used {count} times");
        assert!(edges.contains_key(&(b, a)), "{name}: an edge is open");
    }
    for (triangle, &count) in &seen {
        assert_eq!(
            count, 1,
            "{name}: a triangle is written {count} times: {triangle:?}"
        );
    }
    assert!(
        signed_volume > 0.0,
        "{name}: the winding encloses a negative volume ({signed_volume})"
    );
    let error = (signed_volume - exact).abs();
    assert!(
        error <= VOLUME_FRACTION * exact,
        "{name}: the mesh volume {signed_volume} is {:.3}% away from the exact {exact}",
        100.0 * error / exact
    );
    assert!(
        (mesh.volume() - signed_volume).abs() <= VOLUME_FRACTION * exact,
        "{name}: the STL volume {signed_volume} disagrees with the mesher's {}",
        mesh.volume()
    );
}

/// Recipe files that are a part: `<dir>/<dir>.json`, one level deep. A folder
/// that holds parts instead of being one (`examples/parts`) has no recipe of
/// its own and is skipped; the exact counts in the test guard against a glob
/// that matches nothing.
fn recipes_in(folder: &Path, into: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(folder)
        .unwrap_or_else(|e| panic!("{folder:?}: {e}"))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    entries.sort();
    for directory in entries {
        let name = directory.file_name().unwrap().to_string_lossy().to_string();
        let recipe = directory.join(format!("{name}.json"));
        if recipe.is_file() {
            into.push(recipe);
        }
    }
}

#[test]
fn every_example_part_is_a_printable_solid() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut shipped = Vec::new();
    recipes_in(&root, &mut shipped);
    let mut printable = Vec::new();
    recipes_in(&root.join("parts"), &mut printable);

    // A glob that quietly matches nothing would pass forever.
    assert_eq!(
        shipped.len(),
        5,
        "expected the five top-level examples, found {shipped:?}"
    );
    assert_eq!(
        printable.len(),
        33,
        "expected the thirty-three part examples, found {printable:?}"
    );

    for path in shipped.iter().chain(printable.iter()) {
        let name = path
            .parent()
            .and_then(|parent| parent.file_name())
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        check(&name, path);
    }
}
