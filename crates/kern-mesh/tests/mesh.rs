//! Phase-4 gate for the mesher: every primitive and both sweeps must give a
//! closed, consistently oriented triangle mesh whose volume matches the exact
//! B-rep volume, and the STL writers must describe the same triangles.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use kern_math::Vec3;
use kern_mesh::{MeshOptions, mesh, mesh_with_options, write_3mf, write_ascii, write_binary};
use kern_topo::{
    Shape, fillet_edge, make_box, make_cone, make_cylinder, make_prism, make_revolve, make_sphere,
    make_torus, measure,
};

fn closed_and_oriented(shape: &Shape) -> (usize, usize) {
    let mesh = mesh(shape, 0.005).unwrap();
    let mut directed: BTreeMap<(u32, u32), i32> = BTreeMap::new();
    for [a, b, c] in mesh.triangles() {
        for edge in [(*a, *b), (*b, *c), (*c, *a)] {
            *directed.entry(edge).or_insert(0) += 1;
        }
    }
    for ((a, b), count) in &directed {
        assert_eq!(
            *count, 1,
            "directed edge {a}->{b} is used {count} times; a closed oriented mesh uses it once"
        );
        assert_eq!(
            directed.get(&(*b, *a)),
            Some(&1),
            "the opposite of directed edge {a}->{b} is missing"
        );
    }
    let volume = mesh.volume();
    let exact = measure(shape).unwrap().volume;
    assert!(
        volume > 0.0,
        "the mesh is inside out: signed volume {volume}"
    );
    let relative = (volume - exact).abs() / exact;
    assert!(
        relative < 1e-2,
        "mesh volume {volume} vs exact {exact} (relative {relative})"
    );
    (mesh.triangles().len(), mesh.vertices().len())
}

#[test]
fn a_cone_grazing_the_top_face_meshes_closed() {
    // The tangent groove's cone face is bounded by a split hyperbola and a
    // base circle touching it at one vertex; it used to be refused by the
    // mesher ("a boundary point lies on another boundary segment").
    let block = make_box(Vec3::new(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let groove = make_cone(2.0, 5.0, 20.0, Vec3::new(10.0, 0.0, 8.0), Vec3::Y).unwrap();
    let part = kern_topo::boolean(kern_topo::BooleanOp::Cut, &block, &[groove]).unwrap();
    let (triangles, vertices) = closed_and_oriented(&part);
    assert!(triangles > 0 && vertices > 0);
}

#[test]
fn primitives_mesh_closed() {
    let shapes = [
        make_box(Vec3::new(40.0, 30.0, 3.0), Vec3::ZERO).unwrap(),
        make_cylinder(5.0, 10.0, Vec3::new(1.0, 2.0, 3.0), Vec3::Z).unwrap(),
        make_sphere(5.0, Vec3::new(1.0, 2.0, 3.0)).unwrap(),
        make_cone(5.0, 2.0, 10.0, Vec3::ZERO, Vec3::Z).unwrap(),
        make_torus(10.0, 2.0, Vec3::ZERO, Vec3::Z).unwrap(),
        // Apex cones close on one degenerate ring.
        make_cone(5.0, 0.0, 10.0, Vec3::ZERO, Vec3::Z).unwrap(),
        make_cone(0.0, 5.0, 10.0, Vec3::ZERO, Vec3::Z).unwrap(),
    ];
    for shape in &shapes {
        let (triangles, vertices) = closed_and_oriented(shape);
        assert!(triangles >= 4, "only {triangles} triangles");
        assert!(vertices >= 4, "only {vertices} vertices");
    }
}

#[test]
fn a_tilted_sphere_lens_meshes_closed() {
    // The lens of r5 at the origin and r7 at 6 * (0.6, 0, 0.8). Its caps wind
    // once about a chart pole, so the mesher has to read the seam-closed trimmed
    // region rather than the thin chart band; the mesh volume guard then checks
    // it against the same exact `measure` the rest of the kernel reports.
    let first = make_sphere(5.0, Vec3::ZERO).unwrap();
    let second = make_sphere(7.0, Vec3::new(3.6, 0.0, 4.8)).unwrap();
    let lens = kern_topo::boolean(kern_topo::BooleanOp::Common, &first, &[second]).unwrap();
    let (triangles, vertices) = closed_and_oriented(&lens);
    assert!(triangles >= 4, "only {triangles} triangles");
    assert!(vertices >= 4, "only {vertices} vertices");
}

#[test]
fn sweeps_mesh_closed() {
    let polygon = [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(20.0, 0.0, 0.0),
        Vec3::new(20.0, 5.0, 0.0),
        Vec3::new(8.0, 5.0, 0.0),
        Vec3::new(8.0, 15.0, 0.0),
        Vec3::new(0.0, 15.0, 0.0),
    ];
    let prism = make_prism(&polygon, Vec3::new(0.0, 0.0, 4.0)).unwrap();
    let ring = [
        Vec3::new(3.0, 0.0, 0.0),
        Vec3::new(5.0, 0.0, 0.0),
        Vec3::new(5.0, 0.0, 2.0),
        Vec3::new(3.0, 0.0, 2.0),
    ];
    let revolve = make_revolve(&ring, Vec3::ZERO, Vec3::Z, 360.0).unwrap();
    for shape in [&prism, &revolve] {
        closed_and_oriented(shape);
    }
}

#[test]
fn stl_writers_describe_every_triangle() {
    let shape = make_torus(10.0, 2.0, Vec3::ZERO, Vec3::Z).unwrap();
    let mesh = mesh(&shape, 0.2).unwrap();
    let ascii = write_ascii(&mesh, "kern");
    assert!(ascii.starts_with("solid kern\n"));
    assert!(ascii.ends_with("endsolid kern\n"));
    assert_eq!(
        ascii.matches("facet normal").count(),
        mesh.triangles().len()
    );
    assert_eq!(ascii.matches("vertex ").count(), 3 * mesh.triangles().len());

    let binary = write_binary(&mesh);
    assert_eq!(binary.len(), 84 + 50 * mesh.triangles().len());
    let count = u32::from_le_bytes([binary[80], binary[81], binary[82], binary[83]]);
    assert_eq!(count as usize, mesh.triangles().len());
}

/// Largest sampled distance from the mesh to the exact curved surface.
///
/// Every triangle is sampled on the barycentric grid with denominator 6
/// (vertices, edge points, centroid and interior points), and each sample is
/// measured to the true cylinder/sphere/torus/fillet surface.
fn sampled_deviation(shape: &Shape, distance: impl Fn(Vec3) -> f64) -> f64 {
    // The CLI's defaults: 0.05 mm deflection plus the 0.1% volume guard.
    let options = MeshOptions {
        deflection: 0.05,
        angle: None,
        max_edge: None,
        volume_tolerance: Some(0.001),
    };
    let mesh = mesh_with_options(shape, &options).unwrap();
    const DENOM: u32 = 6;
    let mut worst = 0.0_f64;
    for [a, b, c] in mesh.triangles() {
        let (pa, pb, pc) = (
            mesh.vertices()[*a as usize],
            mesh.vertices()[*b as usize],
            mesh.vertices()[*c as usize],
        );
        for i in 0..=DENOM {
            for j in 0..=DENOM - i {
                let k = DENOM - i - j;
                let point = (pa * (i as f64) + pb * (j as f64) + pc * (k as f64))
                    * (1.0 / f64::from(DENOM));
                worst = worst.max(distance(point));
            }
        }
    }
    worst
}

fn cylinder_distance(radius: f64, height: f64) -> impl Fn(Vec3) -> f64 {
    move |p| {
        let rho = p.x.hypot(p.y);
        let z_in = p.z.clamp(0.0, height);
        let side = (rho - radius).hypot(p.z - z_in);
        let top = if rho <= radius {
            (p.z - height).abs()
        } else {
            (rho - radius).hypot(p.z - height)
        };
        let bottom = if rho <= radius {
            p.z.abs()
        } else {
            (rho - radius).hypot(p.z)
        };
        side.min(top).min(bottom)
    }
}

fn filleted_cylinder_distance(radius: f64, height: f64, fillet: f64) -> impl Fn(Vec3) -> f64 {
    move |p| {
        let rho = p.x.hypot(p.y);
        let side = (rho - radius).hypot(p.z - p.z.clamp(0.0, height - fillet));
        let inner_top = radius - fillet;
        let top = if rho <= inner_top {
            (p.z - height).abs()
        } else {
            (rho - inner_top).hypot(p.z - height)
        };
        let bottom = if rho <= radius {
            p.z.abs()
        } else {
            (rho - radius).hypot(p.z)
        };
        let dr = rho - inner_top;
        let dz = p.z - (height - fillet);
        let angle = dz.atan2(dr).clamp(0.0, std::f64::consts::FRAC_PI_2);
        let blend = (dr - fillet * angle.cos()).hypot(dz - fillet * angle.sin());
        side.min(top).min(bottom).min(blend)
    }
}

#[test]
fn default_chord_tolerance_keeps_curved_parts_within_0_02_mm() {
    let cylinder = make_cylinder(50.0, 100.0, Vec3::ZERO, Vec3::Z).unwrap();
    let sphere = make_sphere(50.0, Vec3::ZERO).unwrap();
    let torus = make_torus(35.0, 15.0, Vec3::ZERO, Vec3::Z).unwrap();
    let fat_torus = make_torus(30.0, 20.0, Vec3::ZERO, Vec3::Z).unwrap();
    let rim = make_cylinder(40.0, 80.0, Vec3::ZERO, Vec3::Z).unwrap();
    let filleted = fillet_edge(&rim, 8.0, Vec3::new(40.0, 0.0, 80.0)).unwrap();

    type DistanceFn = Box<dyn Fn(Vec3) -> f64>;
    let cases: Vec<(&str, &Shape, DistanceFn)> = vec![
        (
            "cylinder",
            &cylinder,
            Box::new(cylinder_distance(50.0, 100.0)),
        ),
        (
            "sphere",
            &sphere,
            Box::new(|p| (p.x * p.x + p.y * p.y + p.z * p.z).sqrt() - 50.0),
        ),
        (
            "torus",
            &torus,
            Box::new(|p| (p.x.hypot(p.y) - 35.0).hypot(p.z) - 15.0),
        ),
        (
            "fat torus",
            &fat_torus,
            Box::new(|p| (p.x.hypot(p.y) - 30.0).hypot(p.z) - 20.0),
        ),
        (
            "cylinder fillet",
            &filleted,
            Box::new(filleted_cylinder_distance(40.0, 80.0, 8.0)),
        ),
    ];
    for (name, shape, distance) in cases {
        let worst = sampled_deviation(shape, |p| distance(p).abs());
        assert!(
            worst < 0.02,
            "{name}: sampled deviation from the exact surface is {worst} mm at the default 0.05 mm deflection"
        );
    }
}

#[test]
fn three_mf_writer_packages_the_same_mesh_in_millimetres() {
    let shape = make_torus(10.0, 2.0, Vec3::ZERO, Vec3::Z).unwrap();
    let mesh = mesh(&shape, 0.05).unwrap();
    let package = write_3mf(&mesh);
    assert_eq!(write_3mf(&mesh), package, "3MF bytes must be deterministic");

    // Read every stored ZIP entry back from its local header.
    let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut at = 0_usize;
    while package.get(at..at + 4) == Some(&[0x50, 0x4B, 0x03, 0x04]) {
        let u16_at = |offset: usize| {
            u16::from_le_bytes(package[at + offset..at + offset + 2].try_into().unwrap())
        };
        let u32_at = |offset: usize| {
            u32::from_le_bytes(package[at + offset..at + offset + 4].try_into().unwrap())
        };
        assert_eq!(u16_at(8), 0, "zip method must be stored");
        assert_eq!(u16_at(12), 0x0021, "fixed 1980-01-01 date");
        assert_eq!(u32_at(18), u32_at(22), "stored sizes agree");
        let size = u32_at(18) as usize;
        let name_len = u16_at(26) as usize;
        let extra = u16_at(28) as usize;
        let name = String::from_utf8(package[at + 30..at + 30 + name_len].to_vec()).unwrap();
        let start = at + 30 + name_len + extra;
        entries.insert(name, package[start..start + size].to_vec());
        at = start + size;
    }
    // Central directory and end record follow, with three entries.
    assert_eq!(&package[at..at + 4], &[0x50, 0x4B, 0x01, 0x02]);
    let end = package.len() - 22;
    assert_eq!(&package[end..end + 4], &[0x50, 0x4B, 0x05, 0x06]);
    let listed = u16::from_le_bytes(package[end + 10..end + 12].try_into().unwrap());
    assert_eq!(listed, 3);

    let names: Vec<&str> = entries.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        ["3D/3dmodel.model", "[Content_Types].xml", "_rels/.rels"]
    );
    let content_types = String::from_utf8(entries["[Content_Types].xml"].clone()).unwrap();
    assert!(content_types.contains("3dmanufacturing-3dmodel+xml"));
    let rels = String::from_utf8(entries["_rels/.rels"].clone()).unwrap();
    assert!(rels.contains("/3D/3dmodel.model"));

    let model = String::from_utf8(entries["3D/3dmodel.model"].clone()).unwrap();
    assert!(model.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
    assert!(model.contains("<model unit=\"millimeter\""));
    assert_eq!(model.matches("<object id=\"1\" type=\"model\">").count(), 1);
    assert_eq!(model.matches("<item objectid=\"1\"/>").count(), 1);
    assert_eq!(model.matches("<vertex ").count(), mesh.vertices().len());
    assert_eq!(model.matches("<triangle ").count(), mesh.triangles().len());

    let attr = |line: &str, name: &str| -> String {
        let key = format!("{name}=\"");
        let start = line.find(&key).unwrap() + key.len();
        let end = line[start..].find('"').unwrap() + start;
        line[start..end].to_string()
    };
    let vertex_lines: Vec<&str> = model
        .lines()
        .filter(|line| line.trim_start().starts_with("<vertex "))
        .collect();
    assert_eq!(vertex_lines.len(), mesh.vertices().len());
    for (line, point) in vertex_lines.iter().zip(mesh.vertices()) {
        assert_eq!(attr(line, "x").parse::<f64>().unwrap(), point.x);
        assert_eq!(attr(line, "y").parse::<f64>().unwrap(), point.y);
        assert_eq!(attr(line, "z").parse::<f64>().unwrap(), point.z);
    }
    let triangle_lines: Vec<&str> = model
        .lines()
        .filter(|line| line.trim_start().starts_with("<triangle "))
        .collect();
    assert_eq!(triangle_lines.len(), mesh.triangles().len());
    for (line, tri) in triangle_lines.iter().zip(mesh.triangles()) {
        assert_eq!(attr(line, "v1").parse::<u32>().unwrap(), tri[0]);
        assert_eq!(attr(line, "v2").parse::<u32>().unwrap(), tri[1]);
        assert_eq!(attr(line, "v3").parse::<u32>().unwrap(), tri[2]);
    }
    let exact = measure(&shape).unwrap().volume;
    assert!(
        mesh.volume() > 0.0 && (mesh.volume() - exact).abs() < exact * 1e-2,
        "the packaged triangles keep their outward orientation: mesh {} exact {exact}",
        mesh.volume()
    );
}
