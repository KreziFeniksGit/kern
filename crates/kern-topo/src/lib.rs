//! The boundary representation of the kern kernel.
//!
//! `shape` holds shared vertices, edges, faces, shells and solids; `primitives`
//! builds the five elementary solids; `validate` proves a shape is a closed
//! solid; `mass` integrates volume, area, centre of mass and inertia; and
//! `classify` answers "is this point inside".
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

mod boolean;
mod classify;
mod csg;
mod curved;
mod draft;
mod error;
mod features;
mod loft;
mod loft_general;
mod loft_mixed;
mod mass;
mod min_wall;
mod primitives;
mod profile;
mod region;
mod shape;
mod surface_bounds;
mod sweeps;
mod thread_carry;
mod threads;
mod transform;
mod validate;

pub use boolean::{BooleanOp, boolean};
pub use classify::{
    boundary_exit_distance, face_domain_contains, inside_class, inside_shape, inside_solid,
    is_inside, ray_face_hit,
};
pub use csg::bounds;
pub use curved::{make_circle_loft, make_round_sweep, make_round_sweep_twisted};
pub use draft::draft_shape;
pub use error::ShapeError;
pub use features::{
    ChamferEdge, ChamferSize, all_edge_points, chamfer_edge, chamfer_edges, chamfer_edges_with,
    face_edge_points, fillet_edge, fillet_edge_variable, fillet_edges, fillet_edges_variable,
    shell_face, shell_faces,
};
pub use loft::{make_loft, make_sweep, make_sweep_twisted};
pub use loft_general::make_loft_general;
pub use mass::{MassProperties, face_area, mass_properties, solid_volume, triangulate_polygon};
pub use min_wall::{WallThickness, thinnest_wall};
pub use primitives::{make_box, make_cone, make_cylinder, make_sphere, make_torus};
pub use profile::{
    make_prism_profile, make_prism_profile_chained, make_prism_profile_hole,
    make_prism_profile_hole_chained, make_revolve_profile,
};
pub use region::{
    face_loops, face_region_loops, face_triangles, face_wire_loop, loop_winds, periodic_u_strip,
    region_interior_points, signed_area, torus_strip, triangulate_region, winding_region,
    wire_closes, without_seam_pairs,
};
pub use shape::{
    Edge, EdgeCurve, EdgeId, Face, FaceDomain, FaceId, FaceSurface, OrientedEdge, ProfileSegment,
    Shape, ShapeBuilder, Shell, Solid, SolidClass, Vertex, VertexId, Wire, WireKind, line_loop,
};
pub use surface_bounds::bspline_extreme_parameters;
pub use sweeps::{make_prism, make_revolve};
pub use threads::{ThreadHand, ThreadProfile, make_thread};
pub use transform::transform_shape;
pub use validate::{
    Validation, measure, validate, validate_mass, validate_mass_with_uncertainty,
    validate_topology, validate_with_mass, validate_with_mass_and_uncertainty,
};

/// Worker threads used by the parallel mass integration. `KERN_THREADS`
/// selects the count (1 keeps the computation strictly serial); unset or
/// invalid means all available cores. The first call also installs the rayon
/// global pool with that many threads.
pub fn thread_count() -> usize {
    static THREADS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *THREADS.get_or_init(|| {
        let count = std::env::var("KERN_THREADS")
            .ok()
            .and_then(|value| value.trim().parse::<usize>().ok())
            .filter(|&value| value >= 1)
            .unwrap_or_else(|| {
                std::thread::available_parallelism()
                    .map(|value| value.get())
                    .unwrap_or(1)
            });
        let _ = rayon::ThreadPoolBuilder::new()
            .num_threads(count)
            .build_global();
        count
    })
}
