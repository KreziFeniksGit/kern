//! The boundary representation: shared vertices, edges and faces, alone or
//! grouped into solids.
//!
//! Ported from OCCT `src/TopoDS/TopoDS_Shape.hxx`, `src/TopoDS/TopoDS_TShape.hxx`,
//! `src/BRep/BRep_TVertex.hxx`, `BRep_TEdge.hxx`, `BRep_TFace.hxx` (tag V7_8_1).
//! Changed for Rust on 2026-12-14: ids into arenas instead of handles, owned
//! data instead of shared pointers, and an explicit kind on every child.
//!
//! This follows the idea of OCCT's `TopoDS`/`BRep` data (a shape record with
//! geometry and children), not its C++ shape: ids index arenas owned by one
//! `Shape`, children are ids, and no handle is ever cloned behind the caller's
//! back. A `Face` owns its surface and the wires that trim it; an `Edge` owns a
//! 3D curve and its parameter range. Two faces that meet share the same edge id,
//! which is what makes a closed shell checkable.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::collections::HashMap;
use std::f64::consts::TAU;

use kern_math::{
    BSplineCurve, BSplineSurface, Circle, Cone, Cylinder, Ellipse, Frame, Hyperbola, Line,
    MathError, Parabola, Plane, Sphere, SurfaceProjection, Torus, Vec3,
};

use crate::error::ShapeError;

/// A vertex in the arena.
pub type VertexId = usize;
/// An edge in the arena.
pub type EdgeId = usize;
/// A face in the arena.
pub type FaceId = usize;

/// One vertex: a point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    /// The point.
    pub point: Vec3,
}

/// The 3D curve an edge lies on.
#[derive(Debug, Clone, PartialEq)]
pub enum EdgeCurve {
    /// A line.
    Line(Line),
    /// A circle.
    Circle(Circle),
    /// An ellipse.
    Ellipse(Ellipse),
    /// A hyperbola.
    Hyperbola(Hyperbola),
    /// A parabola.
    Parabola(Parabola),
    /// A B-spline curve, used for an intersection curve that is not a conic.
    BSpline(BSplineCurve),
}

impl EdgeCurve {
    /// Point at parameter `t`.
    pub fn point(&self, t: f64) -> Result<Vec3, MathError> {
        match self {
            Self::Line(curve) => curve.point(t),
            Self::Circle(curve) => curve.point(t),
            Self::Ellipse(curve) => curve.point(t),
            Self::Hyperbola(curve) => curve.point(t),
            Self::Parabola(curve) => curve.point(t),
            Self::BSpline(curve) => curve.point(t),
        }
    }

    /// Point and first derivative at `t`.
    pub fn d1(&self, t: f64) -> Result<(Vec3, Vec3), MathError> {
        match self {
            Self::Line(curve) => curve.d1(t),
            Self::Circle(curve) => curve.d1(t),
            Self::Ellipse(curve) => curve.d1(t),
            Self::Hyperbola(curve) => curve.d1(t),
            Self::Parabola(curve) => curve.d1(t),
            Self::BSpline(curve) => curve.d1(t),
        }
    }

    /// Point, first and second derivative at `t`.
    pub fn d2(&self, t: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        match self {
            Self::Line(curve) => curve.d2(t),
            Self::Circle(curve) => curve.d2(t),
            Self::Ellipse(curve) => curve.d2(t),
            Self::Hyperbola(curve) => curve.d2(t),
            Self::Parabola(curve) => curve.d2(t),
            Self::BSpline(curve) => curve.d2(t),
        }
    }
}

/// One edge: a curve trimmed to `[first, last]`, with its two end vertices.
///
/// A closed edge (a full circle, for example) has the same vertex at both ends.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    /// The underlying curve.
    pub curve: EdgeCurve,
    /// First parameter of the piece that exists.
    pub first: f64,
    /// Last parameter of the piece that exists.
    pub last: f64,
    /// Vertex at `first`, where a forward traversal starts.
    pub start: VertexId,
    /// Vertex at `last`, where a forward traversal ends.
    pub end: VertexId,
}

impl Edge {
    /// Point at `t`, clamped to the edge's range.
    pub fn point(&self, t: f64) -> Result<Vec3, MathError> {
        self.curve.point(t.clamp(self.first, self.last))
    }

    /// The vertex a forward traversal starts at.
    pub fn vertex_at_start(&self) -> VertexId {
        self.start
    }

    /// The vertex a forward traversal ends at.
    pub fn vertex_at_end(&self) -> VertexId {
        self.end
    }
}

/// The exact surface a face lies on.
#[derive(Debug, Clone, PartialEq)]
pub enum FaceSurface {
    /// A plane.
    Plane(Plane),
    /// A cylinder.
    Cylinder(Cylinder),
    /// A cone.
    Cone(Cone),
    /// A sphere.
    Sphere(Sphere),
    /// A torus.
    Torus(Torus),
    /// A general tensor-product B-spline or NURBS surface patch.
    BSpline(BSplineSurface),
}

impl FaceSurface {
    /// Point at `(u, v)`.
    pub fn point(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        match self {
            Self::Plane(surface) => surface.point(u, v),
            Self::Cylinder(surface) => surface.point(u, v),
            Self::Cone(surface) => surface.point(u, v),
            Self::Sphere(surface) => surface.point(u, v),
            Self::Torus(surface) => surface.point(u, v),
            Self::BSpline(surface) => surface.point(u, v),
        }
    }

    /// Point, `dS/du` and `dS/dv` at `(u, v)`.
    pub fn d1(&self, u: f64, v: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        match self {
            Self::Plane(surface) => surface.d1(u, v),
            Self::Cylinder(surface) => surface.d1(u, v),
            Self::Cone(surface) => surface.d1(u, v),
            Self::Sphere(surface) => surface.d1(u, v),
            Self::Torus(surface) => surface.d1(u, v),
            Self::BSpline(surface) => surface.first_derivatives(u, v),
        }
    }

    /// The closest point on the surface to `query`.
    pub fn project_point(&self, query: Vec3) -> Result<SurfaceProjection, MathError> {
        match self {
            Self::Plane(surface) => surface.project_point(query),
            Self::Cylinder(surface) => surface.project_point(query),
            Self::Cone(surface) => surface.project_point(query),
            Self::Sphere(surface) => surface.project_point(query),
            Self::Torus(surface) => surface.project_point(query),
            Self::BSpline(surface) => surface.project_point(query),
        }
    }

    /// Whether `u`, and whether `v`, wraps around by a full turn (`2 pi`).
    ///
    /// A B-spline surface has no stored periodicity: it is periodic when its
    /// domain is one full turn and its two boundary curves coincide, which is
    /// how a revolved B-spline profile is built and how OCCT writes one.
    pub fn periodic(&self) -> (bool, bool) {
        match self {
            Self::Plane(_) => (false, false),
            Self::Cylinder(_) | Self::Cone(_) | Self::Sphere(_) => (true, false),
            Self::Torus(_) => (true, true),
            Self::BSpline(surface) => {
                let (u0, u1) = surface.domain_u();
                let (v0, v1) = surface.domain_v();
                let turn = |first: f64, last: f64| {
                    (last - first - std::f64::consts::TAU).abs()
                        <= 1e-9 * (1.0 + first.abs().max(last.abs()))
                };
                let closed = |across: &dyn Fn(f64) -> bool| {
                    let mut meets = true;
                    for k in 0..=8 {
                        if !across(k as f64 / 8.0) {
                            meets = false;
                            break;
                        }
                    }
                    meets
                };
                let closed_u = turn(u0, u1)
                    && closed(&|t| {
                        let v = v0 + (v1 - v0) * t;
                        match (surface.point(u0, v), surface.point(u1, v)) {
                            (Ok(a), Ok(b)) => {
                                a.is_finite()
                                    && b.is_finite()
                                    && a.distance(b) <= 1e-7 * (1.0 + a.norm().max(b.norm()))
                            }
                            _ => false,
                        }
                    });
                let closed_v = turn(v0, v1)
                    && closed(&|t| {
                        let u = u0 + (u1 - u0) * t;
                        match (surface.point(u, v0), surface.point(u, v1)) {
                            (Ok(a), Ok(b)) => {
                                a.is_finite()
                                    && b.is_finite()
                                    && a.distance(b) <= 1e-7 * (1.0 + a.norm().max(b.norm()))
                            }
                            _ => false,
                        }
                    });
                (closed_u, closed_v)
            }
        }
    }

    /// A short name for error messages and tests.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Plane(_) => "plane",
            Self::Cylinder(_) => "cylinder",
            Self::Cone(_) => "cone",
            Self::Sphere(_) => "sphere",
            Self::Torus(_) => "torus",
            Self::BSpline(_) => "b-spline surface",
        }
    }
}

/// The part of a surface a face occupies. Primitives use rectangles in the
/// surface's own parameter space, circular disks on planes, and whole spheres
/// and tori; the sweeps add annular planes and simple polygons; general
/// trimmed regions arrive with the booleans.
#[derive(Debug, Clone, PartialEq)]
pub enum FaceDomain {
    /// `u0 <= u <= u1`, `v0 <= v <= v1`.
    Rectangle {
        /// Lower u.
        u0: f64,
        /// Upper u.
        u1: f64,
        /// Lower v.
        v0: f64,
        /// Upper v.
        v1: f64,
    },
    /// A disk of this radius around `(0, 0)` in the surface's parameters. Only
    /// used for planes.
    Disk {
        /// Radius in the plane.
        radius: f64,
    },
    /// An annulus between two radii around `(0, 0)` in the plane's parameters.
    Annulus {
        /// Inner radius, greater than zero.
        inner: f64,
        /// Outer radius, greater than `inner`.
        outer: f64,
    },
    /// A simple polygon in the plane's `(u, v)` parameters, given in order.
    Polygon {
        /// The corners, at least three, without a repeated closing point.
        points: Vec<(f64, f64)>,
    },
    /// The whole surface. Used by a sphere and a torus, whose edges are seams
    /// or degenerate vertices rather than a trim boundary.
    Whole,
    /// The region of the surface that the face's wires enclose, given directly
    /// as closed loops in the surface's own `(u, v)` parameters, outer loop
    /// first. The booleans use it for a patch whose boundary is not a
    /// rectangle, such as a cylinder wall cut by a tilted plane.
    Trimmed {
        /// Closed loops, outer first, counter-clockwise about the surface's
        /// natural normal; holes run clockwise. No loop repeats its first point.
        loops: Vec<Vec<(f64, f64)>>,
    },
    /// The whole surface except the interiors of `loops`, each a closed loop in
    /// the surface's own `(u, v)` parameters. A boolean that keeps the side of
    /// a traced loop away from the surface's pole uses this: on a closed
    /// surface the kept region is not bounded by its wires, because the chart's
    /// seam and poles are not real edges.
    Complement {
        /// The removed pieces, one closed loop each, without a repeated point.
        loops: Vec<Vec<(f64, f64)>>,
    },
}

/// An edge as used in one wire: forward or reversed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrientedEdge {
    /// The shared edge.
    pub edge: EdgeId,
    /// Whether the wire walks the edge from `start` to `end`.
    pub forward: bool,
}

/// A wire: a closed sequence of edges, or (for a surface with a singular point,
/// like a sphere) a single vertex.
#[derive(Debug, Clone, PartialEq)]
pub enum WireKind {
    /// A closed sequence of oriented edges.
    Edges(Vec<OrientedEdge>),
    /// A degenerate loop at one point.
    Vertex(VertexId),
}

/// One wire of a face.
#[derive(Debug, Clone, PartialEq)]
pub struct Wire {
    /// Whether this is the outer boundary (one per face in phase 3).
    pub outer: bool,
    /// The wire itself.
    pub kind: WireKind,
}

/// A face: a surface, the region of it that exists, and its boundary wires.
///
/// The wires run so that the face interior is on the left when seen from
/// outside the solid: counter-clockwise about the outward normal. Primitives
/// always choose the surface's own normal as the outward one, so `same_sense`
/// is true for every phase-3 face.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    /// The exact surface.
    pub surface: FaceSurface,
    /// The region of the surface.
    pub domain: FaceDomain,
    /// Whether the surface normal is the outward normal of the solid.
    pub same_sense: bool,
    /// Outer wire first, then holes.
    pub wires: Vec<Wire>,
}

/// A closed shell: the faces around one solid.
#[derive(Debug, Clone, PartialEq)]
pub struct Shell {
    /// The faces of the shell.
    pub faces: Vec<FaceId>,
}

/// One segment of a planar profile in its extrusion frame's own 2D chart.
#[derive(Debug, Clone, PartialEq)]
pub enum ProfileSegment {
    /// A straight segment from `a` to `b`.
    Line {
        /// Start point.
        a: (f64, f64),
        /// End point.
        b: (f64, f64),
    },
    /// A circular arc from `a` to `b` about `center` with `radius`, starting
    /// at angle `start` and sweeping by the signed angle `sweep` (positive
    /// counter-clockwise).
    Arc {
        /// Start point.
        a: (f64, f64),
        /// End point.
        b: (f64, f64),
        /// Centre of the circle.
        center: (f64, f64),
        /// Circle radius.
        radius: f64,
        /// Angle of `a` about the centre.
        start: f64,
        /// Signed sweep from `a` to `b`.
        sweep: f64,
    },
}

/// A y-bucket index over a profile's segments for exact winding queries.
///
/// Each segment is listed only in the buckets its y-range overlaps, so a
/// membership test walks the handful of segments that can cross its ray
/// instead of all of them. A gear outline has thousands of chords and every
/// boolean probe asks for membership, so the linear scan dominated.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileIndex {
    low_y: f64,
    high_y: f64,
    buckets: Vec<Vec<usize>>,
}

impl ProfileIndex {
    pub(crate) fn new(segments: &[ProfileSegment]) -> Self {
        let mut low_y = f64::INFINITY;
        let mut high_y = f64::NEG_INFINITY;
        let mut ranges: Vec<(usize, f64, f64)> = Vec::with_capacity(segments.len());
        for (index, segment) in segments.iter().enumerate() {
            let (low, high) = match *segment {
                ProfileSegment::Line { a, b } => {
                    if a.1 == b.1 {
                        continue;
                    }
                    (a.1.min(b.1), a.1.max(b.1))
                }
                ProfileSegment::Arc {
                    center,
                    radius,
                    sweep,
                    ..
                } => {
                    if radius <= 0.0 || sweep == 0.0 {
                        continue;
                    }
                    (center.1 - radius, center.1 + radius)
                }
            };
            if !(low.is_finite() && high.is_finite()) {
                continue;
            }
            low_y = low_y.min(low);
            high_y = high_y.max(high);
            ranges.push((index, low, high));
        }
        if ranges.is_empty() || !(low_y.is_finite() && high_y.is_finite()) {
            return Self {
                low_y: 0.0,
                high_y: 0.0,
                buckets: Vec::new(),
            };
        }
        // One bucket per few segments rather than one per sqrt(n): a gear
        // profile has ~10,000 short chords and every membership probe asks
        // this index, so finer rows keep the horizontal-ray candidate list to
        // a handful of chords instead of hundreds.
        let bucket_count = (ranges.len() / 4).clamp(1, 2048);
        let span = high_y - low_y;
        let bucket_of = |value: f64| -> usize {
            if span <= 0.0 {
                return 0;
            }
            let scaled = ((value - low_y) / span) * (bucket_count as f64);
            (scaled.floor() as isize).clamp(0, bucket_count as isize - 1) as usize
        };
        let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); bucket_count];
        for (index, low, high) in ranges {
            let first = bucket_of(low);
            let last = bucket_of(high);
            for bucket in &mut buckets[first..=last] {
                bucket.push(index);
            }
        }
        Self {
            low_y,
            high_y,
            buckets,
        }
    }

    /// Indices of the segments whose y-range can cross the horizontal ray at
    /// `py`.
    pub(crate) fn candidates(&self, py: f64) -> &[usize] {
        if self.buckets.is_empty() || !(py >= self.low_y && py <= self.high_y) {
            return &[];
        }
        let span = self.high_y - self.low_y;
        let bucket = if span <= 0.0 {
            0
        } else {
            let scaled = ((py - self.low_y) / span) * (self.buckets.len() as f64);
            (scaled.floor() as isize).clamp(0, self.buckets.len() as isize - 1) as usize
        };
        &self.buckets[bucket]
    }
}

/// How to answer "is this point inside" for a known primitive. A general solid
/// (after a fillet, chamfer, shell or boolean) uses `General`: `classify`
/// answers those by ray-casting the exact faces.
#[derive(Debug, Clone, PartialEq)]
pub enum SolidClass {
    /// An axis-aligned box.
    Box {
        /// The lowest corner.
        origin: Vec3,
        /// The three sizes, all positive.
        size: Vec3,
    },
    /// A box in a general right-handed frame: the corner `frame.origin()` and
    /// positive extents along the frame's X, Y and Z axes. A rotated box keeps
    /// its exact membership rule instead of falling back to ray casting.
    OrientedBox {
        /// Corner at the lowest local X, Y and Z, with unit axes.
        frame: Frame,
        /// Positive extents along the frame's X, Y and Z.
        size: Vec3,
    },
    /// A cylinder.
    Cylinder {
        /// Base frame.
        frame: Frame,
        /// Radius.
        radius: f64,
        /// Height along the frame's Z.
        height: f64,
    },
    /// A sphere.
    Sphere {
        /// Centre.
        center: Vec3,
        /// Radius.
        radius: f64,
    },
    /// A cone or truncated cone.
    Cone {
        /// Base frame.
        frame: Frame,
        /// Radius at the base (frame origin).
        radius1: f64,
        /// Radius at height `height`.
        radius2: f64,
        /// Height along the frame's Z.
        height: f64,
    },
    /// A torus.
    Torus {
        /// Frame.
        frame: Frame,
        /// Distance from the axis to the tube centre.
        major: f64,
        /// Tube radius.
        minor: f64,
    },
    /// A straight-sided prism: one planar profile swept along a vector.
    Prism {
        /// The profile corners, wound counter-clockwise about the extrusion.
        profile: Vec<Vec3>,
        /// The extrusion. It leaves the profile's plane but need not be
        /// perpendicular to it.
        vector: Vec3,
    },
    /// A prism whose planar profile may contain circular arcs, extruded
    /// square to its plane. The loops are wound so material lies on the left:
    /// outer loops counter-clockwise and holes clockwise, in the chart of
    /// `frame` (X, Y in the profile plane, Z along the extrusion).
    ProfilePrism {
        /// The profile frame.
        frame: Frame,
        /// Extrusion height along the frame's Z.
        height: f64,
        /// Every profile segment, outer loops and holes together.
        segments: Vec<ProfileSegment>,
        /// The y-bucket index over `segments` for winding queries.
        index: std::sync::Arc<ProfileIndex>,
    },
    /// The union of the operands.
    Fuse(Vec<SolidClass>),
    /// The points in every operand.
    Common(Vec<SolidClass>),
    /// The base without any of the tools.
    Cut(Box<SolidClass>, Vec<SolidClass>),
    /// A solid whose classification is not built yet.
    General,
}

impl SolidClass {
    /// The unit normal of a prism's profile.
    ///
    /// It is the direction of the profile's area vector, the same Newell sum
    /// the extrusion uses to decide which way is counter-clockwise, so the
    /// planes this class reports are the planes its faces were built on.
    pub fn prism_normal(profile: &[Vec3]) -> Option<Vec3> {
        let mut area = Vec3::ZERO;
        for index in 0..profile.len() {
            let a = profile[index];
            let b = profile[(index + 1) % profile.len()];
            area = area + a.cross(b);
        }
        area.normalized()
    }
}

/// One solid: an outer shell and any inner (void) shells.
#[derive(Debug, Clone, PartialEq)]
pub struct Solid {
    /// The outer shell.
    pub outer: Shell,
    /// Inner shells, each bounding a void. Their faces point away from the
    /// material, into the hollow.
    pub voids: Vec<Shell>,
    /// How to classify points for this solid.
    pub class: SolidClass,
}

/// The whole shape: arenas plus the solids the shape is made of.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shape {
    pub(crate) vertices: Vec<Vertex>,
    pub(crate) edges: Vec<Edge>,
    pub(crate) faces: Vec<Face>,
    pub(crate) solids: Vec<Solid>,
    /// Bumped on every mutation so cached ray indexes cannot go stale.
    pub(crate) generation: u64,
    pub(crate) shell_indexes: ShellIndexCache,
    pub(crate) bounds_cache: BoundsCache,
    pub(crate) face_areas: FaceAreaCache,
    /// What a threaded solid was made from; see `thread_carry`.
    pub(crate) thread_note: Option<std::sync::Arc<crate::thread_carry::ThreadNote>>,
}

/// The exact world box of an unchanged [`Shape`], computed once on demand.
///
/// Several callers ask the same shape for its bounds while placing a hole or
/// running a boolean (the diagonal, the probe box, the classifier's reject
/// box). Computing it walks every edge and face, which is costly for traced
/// spline edges, so the answer is kept beside the shape until a mutation bumps
/// the generation. Equality ignores the cache and a clone starts empty.
pub(crate) struct BoundsCache {
    entry: std::sync::Mutex<Option<(u64, (Vec3, Vec3))>>,
}

impl Default for BoundsCache {
    fn default() -> Self {
        Self {
            entry: std::sync::Mutex::new(None),
        }
    }
}

impl std::fmt::Debug for BoundsCache {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("BoundsCache")
    }
}

impl Clone for BoundsCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for BoundsCache {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

/// The area of every face of an unchanged [`Shape`], left here by validation,
/// which integrates each face anyway. Asking for one face's area is the same
/// integral over the same shape, so it is the same number. Equality ignores
/// the cache and a clone starts empty.
#[derive(Default)]
pub(crate) struct FaceAreaCache {
    entry: std::sync::Mutex<Option<(u64, Vec<Option<f64>>)>>,
}

impl std::fmt::Debug for FaceAreaCache {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("FaceAreaCache")
    }
}

impl Clone for FaceAreaCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for FaceAreaCache {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

/// Shell ray indexes built for one unchanged [`Shape`]. A point-classification
/// loop asks the same shape many times, and rebuilding the per-face boxes on
/// every point repeats the same work. The cache is ignored by equality and is
/// empty in a clone.
type ShellIndexEntry = (
    u64,
    usize,
    usize,
    std::sync::Arc<crate::classify::ShellIndex>,
);

type ShellIndexEntries = Vec<ShellIndexEntry>;

pub(crate) struct ShellIndexCache {
    entries: std::sync::Mutex<ShellIndexEntries>,
}

impl Default for ShellIndexCache {
    fn default() -> Self {
        Self {
            entries: std::sync::Mutex::new(Vec::new()),
        }
    }
}

impl std::fmt::Debug for ShellIndexCache {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ShellIndexCache")
    }
}

impl Clone for ShellIndexCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for ShellIndexCache {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Shape {
    /// An empty shape.
    pub fn new() -> Self {
        Self::default()
    }

    /// The area of a face when validation has already integrated it.
    pub(crate) fn known_face_area(&self, face: FaceId) -> Option<f64> {
        let entry = self.face_areas.entry.lock().ok()?;
        let (generation, areas) = entry.as_ref()?;
        if *generation != self.generation {
            return None;
        }
        areas.get(face).copied().flatten()
    }

    /// Remember the face areas validation integrated.
    pub(crate) fn remember_face_areas(&self, areas: Vec<Option<f64>>) {
        if let Ok(mut entry) = self.face_areas.entry.lock() {
            *entry = Some((self.generation, areas));
        }
    }

    /// The ray index of one shell of one solid, built once per unchanged shape.
    pub(crate) fn cached_shell_index(
        &self,
        solid_index: usize,
        shell_index: usize,
        shell: &Shell,
    ) -> std::sync::Arc<crate::classify::ShellIndex> {
        let find = |entries: &ShellIndexEntries| {
            entries
                .iter()
                .find(|(generation, solid, shell, _)| {
                    *generation == self.generation && *solid == solid_index && *shell == shell_index
                })
                .map(|(_, _, _, index)| std::sync::Arc::clone(index))
        };
        if let Ok(entries) = self.shell_indexes.entries.lock() {
            if let Some(index) = find(&entries) {
                return index;
            }
        }
        let built = std::sync::Arc::new(crate::classify::ShellIndex::new(self, shell));
        if let Ok(mut entries) = self.shell_indexes.entries.lock() {
            entries.retain(|(generation, _, _, _)| *generation == self.generation);
            if let Some(index) = find(&entries) {
                return index;
            }
            entries.push((self.generation, solid_index, shell_index, built.clone()));
        }
        built
    }

    /// The cached exact box of this shape, when it has been computed for this
    /// generation.
    pub(crate) fn cached_bounds(&self) -> Option<(Vec3, Vec3)> {
        let entry = self.bounds_cache.entry.lock().ok()?;
        match *entry {
            Some((generation, bounds)) if generation == self.generation => Some(bounds),
            _ => None,
        }
    }

    /// Remember the exact box computed for this generation.
    pub(crate) fn store_bounds(&self, bounds: (Vec3, Vec3)) {
        if let Ok(mut entry) = self.bounds_cache.entry.lock() {
            *entry = Some((self.generation, bounds));
        }
    }

    /// Add a vertex.
    pub fn add_vertex(&mut self, point: Vec3) -> VertexId {
        self.generation = self.generation.wrapping_add(1);
        self.vertices.push(Vertex { point });
        self.vertices.len() - 1
    }

    /// Add an edge between two existing vertices.
    pub fn add_edge(
        &mut self,
        curve: EdgeCurve,
        first: f64,
        last: f64,
        start: VertexId,
        end: VertexId,
    ) -> EdgeId {
        self.generation = self.generation.wrapping_add(1);
        self.edges.push(Edge {
            curve,
            first,
            last,
            start,
            end,
        });
        self.edges.len() - 1
    }

    /// Add a face.
    pub fn add_face(
        &mut self,
        surface: FaceSurface,
        domain: FaceDomain,
        same_sense: bool,
        wires: Vec<Wire>,
    ) -> FaceId {
        self.generation = self.generation.wrapping_add(1);
        self.faces.push(Face {
            surface,
            domain,
            same_sense,
            wires,
        });
        self.faces.len() - 1
    }

    /// Add a solid around one outer shell.
    pub fn add_solid(&mut self, outer: Shell, class: SolidClass) -> usize {
        self.generation = self.generation.wrapping_add(1);
        self.solids.push(Solid {
            outer,
            voids: Vec::new(),
            class,
        });
        self.solids.len() - 1
    }

    /// Add a solid whose material has hollows, each bounded by an inner shell.
    pub fn add_solid_with_voids(
        &mut self,
        outer: Shell,
        voids: Vec<Shell>,
        class: SolidClass,
    ) -> usize {
        self.generation = self.generation.wrapping_add(1);
        self.solids.push(Solid {
            outer,
            voids,
            class,
        });
        self.solids.len() - 1
    }

    /// Replace the region of a face, for a reader that builds the wires first
    /// and computes their chart afterwards.
    pub fn set_face_domain(&mut self, face: FaceId, domain: FaceDomain) {
        self.generation = self.generation.wrapping_add(1);
        self.faces[face].domain = domain;
    }

    /// A vertex.
    pub fn vertex(&self, id: VertexId) -> &Vertex {
        &self.vertices[id]
    }

    /// An edge.
    pub fn edge(&self, id: EdgeId) -> &Edge {
        &self.edges[id]
    }

    /// A face.
    pub fn face(&self, id: FaceId) -> &Face {
        &self.faces[id]
    }

    /// A solid.
    pub fn solid(&self, id: usize) -> &Solid {
        &self.solids[id]
    }

    /// All vertices.
    pub fn vertices(&self) -> &[Vertex] {
        &self.vertices
    }

    /// All edges.
    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }

    /// All faces.
    pub fn faces(&self) -> &[Face] {
        &self.faces
    }

    /// All solids.
    pub fn solids(&self) -> &[Solid] {
        &self.solids
    }

    /// Number of solids.
    pub fn solid_count(&self) -> usize {
        self.solids.len()
    }

    /// Remove the edges and vertices that no wire uses.
    ///
    /// A boolean can drop both copies of a seam from a face, leaving the seam
    /// edge and its vertices in the arena with no wire. They are not part of
    /// the solid: exporting them writes free geometry that no face owns. Face
    /// ids do not change; edges and vertices are renumbered.
    pub fn prune_unused(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        let mut edge_used = vec![false; self.edges.len()];
        let mut vertex_used = vec![false; self.vertices.len()];
        for face in &self.faces {
            for wire in &face.wires {
                match &wire.kind {
                    WireKind::Edges(edges) => {
                        for oriented in edges {
                            edge_used[oriented.edge] = true;
                            let edge = &self.edges[oriented.edge];
                            vertex_used[edge.start] = true;
                            vertex_used[edge.end] = true;
                        }
                    }
                    WireKind::Vertex(vertex) => vertex_used[*vertex] = true,
                }
            }
        }

        let mut edge_map = vec![0_usize; self.edges.len()];
        let mut edges = Vec::new();
        for (old, used) in edge_used.iter().enumerate() {
            if *used {
                edge_map[old] = edges.len();
                edges.push(self.edges[old].clone());
            }
        }
        let mut vertex_map = vec![0_usize; self.vertices.len()];
        let mut vertices = Vec::new();
        for (old, used) in vertex_used.iter().enumerate() {
            if *used {
                vertex_map[old] = vertices.len();
                vertices.push(self.vertices[old]);
            }
        }
        for edge in &mut edges {
            edge.start = vertex_map[edge.start];
            edge.end = vertex_map[edge.end];
        }
        for face in &mut self.faces {
            for wire in &mut face.wires {
                match &mut wire.kind {
                    WireKind::Edges(walk) => {
                        for oriented in walk {
                            oriented.edge = edge_map[oriented.edge];
                        }
                    }
                    WireKind::Vertex(vertex) => *vertex = vertex_map[*vertex],
                }
            }
        }
        self.edges = edges;
        self.vertices = vertices;
    }

    /// Remove every face not in `keep`, renumbering the kept faces in the
    /// order given and updating the shells that name them.
    ///
    /// A boolean that drops a zero-volume tangent sheet leaves its faces in
    /// the arena with no shell; validation requires every face to belong to
    /// exactly one shell, so they must be removed rather than merely left out
    /// of the solids.
    pub fn retain_faces(&mut self, keep: &[FaceId]) {
        self.generation = self.generation.wrapping_add(1);
        let mut face_map = vec![usize::MAX; self.faces.len()];
        let mut faces = Vec::with_capacity(keep.len());
        for &old in keep {
            if face_map[old] == usize::MAX {
                face_map[old] = faces.len();
                faces.push(self.faces[old].clone());
            }
        }
        for solid in &mut self.solids {
            for face in &mut solid.outer.faces {
                *face = face_map[*face];
            }
            for void in &mut solid.voids {
                for face in &mut void.faces {
                    *face = face_map[*face];
                }
            }
        }
        self.faces = faces;
    }
}

/// Builds a `Shape` with the small amount of bookkeeping the primitives need:
/// vertices and edges are shared by finding the one already between the same
/// two points or vertices.
#[derive(Debug, Default)]
pub struct ShapeBuilder {
    shape: Shape,
    line_edges: HashMap<(VertexId, VertexId), EdgeId>,
    /// Spatial hash of the vertices already in the shape, built on demand once
    /// the vertex list grows past `VERTEX_GRID_MIN`. A grid merge of long
    /// pattern boxes asks `vertex_at` for tens of thousands of points; the
    /// linear search over every earlier vertex was quadratic there.
    vertex_grid: Option<HashMap<[i64; 3], Vec<VertexId>>>,
    /// Set when a vertex coordinate cannot be bucketed; `vertex_at` then keeps
    /// the exact linear search.
    vertex_grid_disabled: bool,
}

/// Edge length of a vertex grid cell in millimetres. It must be at least the
/// largest reuse tolerance `vertex_at` can use for the grid to find every
/// candidate in the 27 cells around a query; queries whose tolerance is
/// larger fall back to the linear search, so the answer is always the same.
const VERTEX_GRID_CELL: f64 = 1e-6;
/// Below this many vertices the linear search is cheaper than hashing.
const VERTEX_GRID_MIN: usize = 32;

/// The grid cell containing `point`, or `None` when it cannot be bucketed.
fn vertex_cell(point: Vec3) -> Option<[i64; 3]> {
    let axes = [point.x, point.y, point.z];
    let mut key = [0_i64; 3];
    for axis in 0..3 {
        let value = axes[axis];
        if !value.is_finite() {
            return None;
        }
        let scaled = (value / VERTEX_GRID_CELL).floor();
        if !scaled.is_finite() || scaled.abs() > 4.0e18 {
            return None;
        }
        key[axis] = scaled as i64;
    }
    Some(key)
}

impl ShapeBuilder {
    /// Start an empty shape.
    pub fn new() -> Self {
        Self::default()
    }

    /// The shape built so far.
    pub fn shape(&self) -> &Shape {
        &self.shape
    }

    /// Take the finished shape.
    pub fn finish(self) -> Shape {
        self.shape
    }

    /// Remove the edges and vertices no wire uses; see [`Shape::prune_unused`].
    pub fn prune_unused(&mut self) {
        self.shape.prune_unused();
        self.vertex_grid = None;
        self.vertex_grid_disabled = false;
        self.line_edges.clear();
        for (id, edge) in self.shape.edges.iter().enumerate() {
            if matches!(edge.curve, EdgeCurve::Line(_)) {
                let key = if edge.start <= edge.end {
                    (edge.start, edge.end)
                } else {
                    (edge.end, edge.start)
                };
                self.line_edges.entry(key).or_insert(id);
            }
        }
    }

    /// Replace the region of a face that was added earlier, for a reader that
    /// builds the wires first and computes their chart afterwards.
    pub fn set_face_domain(&mut self, face: FaceId, domain: FaceDomain) {
        self.shape.set_face_domain(face, domain);
    }

    /// A vertex at a point, reusing one already at the same point (within round
    /// off, exactly for the primitives).
    pub fn vertex_at(&mut self, point: Vec3) -> VertexId {
        let tolerance = 1e-12 * (1.0 + point.norm());
        let use_grid = self.shape.vertices.len() > VERTEX_GRID_MIN
            && !self.vertex_grid_disabled
            && tolerance <= VERTEX_GRID_CELL
            && vertex_cell(point).is_some();
        if use_grid {
            self.ensure_vertex_grid();
            if let Some(id) = self.find_vertex_in_grid(point, tolerance) {
                return id;
            }
        } else {
            for (id, vertex) in self.shape.vertices.iter().enumerate() {
                if vertex.point.distance(point) <= tolerance {
                    return id;
                }
            }
        }
        self.add_vertex(point)
    }

    /// A vertex at a point, with no search: the caller has already decided
    /// that no earlier vertex is the same one.
    pub fn add_vertex(&mut self, point: Vec3) -> VertexId {
        let id = self.shape.add_vertex(point);
        self.index_new_vertex(id);
        id
    }

    /// Build the spatial hash from the vertices added before it was needed.
    fn ensure_vertex_grid(&mut self) {
        if self.vertex_grid.is_some() || self.vertex_grid_disabled {
            return;
        }
        let mut grid: HashMap<[i64; 3], Vec<VertexId>> = HashMap::new();
        for (id, vertex) in self.shape.vertices.iter().enumerate() {
            let Some(key) = vertex_cell(vertex.point) else {
                self.vertex_grid_disabled = true;
                return;
            };
            grid.entry(key).or_default().push(id);
        }
        self.vertex_grid = Some(grid);
    }

    /// Add one vertex to the grid when it is live. A coordinate that cannot be
    /// bucketed turns the grid off for this builder so the linear search stays
    /// authoritative.
    fn index_new_vertex(&mut self, id: VertexId) {
        if self.vertex_grid_disabled {
            return;
        }
        let Some(key) = vertex_cell(self.shape.vertices[id].point) else {
            self.vertex_grid = None;
            self.vertex_grid_disabled = true;
            return;
        };
        if let Some(grid) = &mut self.vertex_grid {
            grid.entry(key).or_default().push(id);
        }
    }

    /// The lowest-id vertex within `tolerance` of `point`. Checks the 27 grid
    /// cells around it: since `tolerance <= VERTEX_GRID_CELL`, every match is
    /// in one of them. Taking the lowest id and the same distance test as the
    /// linear search gives the same vertex it would have returned.
    fn find_vertex_in_grid(&self, point: Vec3, tolerance: f64) -> Option<VertexId> {
        let key = vertex_cell(point)?;
        let grid = self.vertex_grid.as_ref()?;
        let mut best: Option<VertexId> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(bucket) = grid.get(&[key[0] + dx, key[1] + dy, key[2] + dz]) else {
                        continue;
                    };
                    for &id in bucket {
                        if best.is_some_and(|current| id >= current) {
                            continue;
                        }
                        if self.shape.vertices[id].point.distance(point) <= tolerance {
                            best = Some(id);
                        }
                    }
                }
            }
        }
        best
    }

    /// An edge on any curve between two vertices, without looking for one
    /// already there.
    pub fn add_edge(
        &mut self,
        curve: EdgeCurve,
        first: f64,
        last: f64,
        start: VertexId,
        end: VertexId,
    ) -> EdgeId {
        let is_line = matches!(curve, EdgeCurve::Line(_));
        let id = self.shape.add_edge(curve, first, last, start, end);
        if is_line {
            let key = if start <= end {
                (start, end)
            } else {
                (end, start)
            };
            self.line_edges.entry(key).or_insert(id);
        }
        id
    }

    /// The point of a vertex.
    pub fn point_of(&self, vertex: VertexId) -> Vec3 {
        self.shape.vertices[vertex].point
    }

    /// A straight edge between two vertices, reusing the edge in either
    /// direction. The edge is created from the lower vertex id to the higher
    /// one, so the same two points always produce the same edge. Its curves
    /// parameter runs from `0` at the start vertex to the distance at the end.
    pub fn line_between(&mut self, a: VertexId, b: VertexId) -> Result<EdgeId, ShapeError> {
        if let Some(id) = self.find_line_edge(a, b) {
            return Ok(id);
        }
        let (low, high) = if a <= b { (a, b) } else { (b, a) };
        let start = self.shape.vertices[low].point;
        let end = self.shape.vertices[high].point;
        let direction = end - start;
        let length = direction.norm();
        if !length.is_finite() || length == 0.0 {
            return Err(ShapeError::DegenerateEdge);
        }
        let line = Line::new(start, direction).map_err(|_| ShapeError::DegenerateEdge)?;
        let id = self
            .shape
            .add_edge(EdgeCurve::Line(line), 0.0, length, low, high);
        self.line_edges.insert((low, high), id);
        Ok(id)
    }

    /// The line edge between `a` and `b`, oriented as the wire needs: forward
    /// when that means walking `a` to `b`.
    pub fn line_walk(&mut self, a: VertexId, b: VertexId) -> Result<OrientedEdge, ShapeError> {
        let edge = self.line_between(a, b)?;
        let forward = self.shape.edges[edge].start == a;
        Ok(OrientedEdge { edge, forward })
    }

    /// A full circle on `frame`, with one vertex at parameter zero. Both ends
    /// of the edge are that same vertex, as a closed edge must have.
    pub fn circle_edge(&mut self, frame: Frame, radius: f64) -> Result<EdgeId, ShapeError> {
        let curve = Circle::new(frame, radius)?;
        let point = curve.point(0.0)?;
        let vertex = self.vertex_at(point);
        Ok(self
            .shape
            .add_edge(EdgeCurve::Circle(curve), 0.0, TAU, vertex, vertex))
    }

    /// Add a face, returning its id.
    pub fn add_face(
        &mut self,
        surface: FaceSurface,
        domain: FaceDomain,
        same_sense: bool,
        wires: Vec<Wire>,
    ) -> FaceId {
        self.shape.add_face(surface, domain, same_sense, wires)
    }

    /// Add a solid around one outer shell.
    pub fn add_solid(&mut self, outer: Shell, class: SolidClass) -> usize {
        self.shape.add_solid(outer, class)
    }

    /// Add a solid with hollows, each bounded by an inner shell.
    pub fn add_solid_with_voids(
        &mut self,
        outer: Shell,
        voids: Vec<Shell>,
        class: SolidClass,
    ) -> usize {
        self.shape.add_solid_with_voids(outer, voids, class)
    }

    fn find_line_edge(&self, a: VertexId, b: VertexId) -> Option<EdgeId> {
        let key = if a <= b { (a, b) } else { (b, a) };
        self.line_edges.get(&key).copied()
    }
}

/// A box that contains a hyperbola or parabola edge piece exactly.
///
/// Unlike a circle, a conic is not centred on its frame and a hyperbola is
/// unbounded, so its chart cannot be boxed by a half-extent. Each world
/// coordinate is a smooth function of the parameter; its extreme on the piece
/// is at one of the ends or where its derivative is zero. That critical
/// parameter is solved in closed form.
pub(crate) fn conic_bounds(
    curve: &EdgeCurve,
    first: f64,
    last: f64,
) -> Result<(Vec3, Vec3), ShapeError> {
    let (low_t, high_t) = if first <= last {
        (first, last)
    } else {
        (last, first)
    };
    let mut parameters = vec![low_t, high_t];
    match curve {
        EdgeCurve::Hyperbola(hyperbola) => {
            let frame = hyperbola.frame();
            let (major, minor) = hyperbola.radii();
            for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                let a = major * frame.x().dot(axis);
                let b = minor * frame.y().dot(axis);
                // d/du (a cosh u + b sinh u) = a sinh u + b cosh u = 0.
                if a.abs() > b.abs() {
                    parameters.push((-b / a).atanh());
                }
            }
        }
        EdgeCurve::Parabola(parabola) => {
            let frame = parabola.frame();
            let focal = parabola.focal();
            if focal > 0.0 {
                for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                    let a = frame.x().dot(axis) / (4.0 * focal);
                    let b = frame.y().dot(axis);
                    // d/du (a u^2 + b u) = 2 a u + b = 0.
                    if a.abs() > f64::EPSILON {
                        parameters.push(-b / (2.0 * a));
                    }
                }
            }
        }
        _ => {
            return Err(ShapeError::UnsupportedFeature {
                detail: "conic_bounds was called on a non-conic edge".to_string(),
            });
        }
    }
    let mut low = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut high = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for parameter in parameters {
        if !(low_t..=high_t).contains(&parameter) || !parameter.is_finite() {
            continue;
        }
        let point = curve.point(parameter)?;
        low = Vec3::new(low.x.min(point.x), low.y.min(point.y), low.z.min(point.z));
        high = Vec3::new(
            high.x.max(point.x),
            high.y.max(point.y),
            high.z.max(point.z),
        );
    }
    Ok((low, high))
}

/// One closed wire around a list of vertices, each consecutive pair joined by a
/// line edge. The path does not repeat its first vertex at the end.
pub fn line_loop(
    builder: &mut ShapeBuilder,
    path: &[VertexId],
) -> Result<Vec<OrientedEdge>, ShapeError> {
    if path.len() < 2 {
        return Err(ShapeError::DegenerateEdge);
    }
    let mut wire = Vec::with_capacity(path.len());
    for pair in path.windows(2) {
        wire.push(builder.line_walk(pair[0], pair[1])?);
    }
    wire.push(builder.line_walk(path[path.len() - 1], path[0])?);
    Ok(wire)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use kern_math::{Frame, Hyperbola, Parabola};

    fn contains(low: Vec3, high: Vec3, point: Vec3) -> bool {
        point.x >= low.x - 1e-12
            && point.x <= high.x + 1e-12
            && point.y >= low.y - 1e-12
            && point.y <= high.y + 1e-12
            && point.z >= low.z - 1e-12
            && point.z <= high.z + 1e-12
    }

    #[test]
    fn vertex_at_finds_the_lowest_matching_vertex_across_cell_edges() {
        let mut builder = ShapeBuilder::new();
        // Past VERTEX_GRID_MIN so the lookups exercise the spatial hash.
        for i in 0..40 {
            builder.add_vertex(Vec3::new(100.0 + 10.0 * i as f64, 200.0, 300.0));
        }
        let first = builder.add_vertex(Vec3::new(1.0, 2.0, 3.0));
        let second = builder.add_vertex(Vec3::new(1.0, 2.0, 3.0));
        assert!(first < second);
        assert_eq!(builder.vertex_at(Vec3::new(1.0, 2.0, 3.0)), first);
        assert_eq!(builder.vertex_at(Vec3::new(1.0 + 1e-13, 2.0, 3.0)), first);
        let fresh = builder.vertex_at(Vec3::new(4.0, 5.0, 6.0));
        assert_eq!(builder.vertex_at(Vec3::new(4.0, 5.0, 6.0)), fresh);
        // A vertex just below a cell boundary, looked up from just above it,
        // and the same across a negative boundary where floor steps down.
        let low = builder.add_vertex(Vec3::new(VERTEX_GRID_CELL - 4e-13, 0.0, 0.0));
        assert_eq!(
            builder.vertex_at(Vec3::new(VERTEX_GRID_CELL + 4e-13, 0.0, 0.0)),
            low
        );
        let negative = builder.add_vertex(Vec3::new(-VERTEX_GRID_CELL + 4e-13, 0.0, 0.0));
        assert_eq!(
            builder.vertex_at(Vec3::new(-VERTEX_GRID_CELL - 4e-13, 0.0, 0.0)),
            negative
        );
    }

    #[test]
    fn a_conic_piece_is_inside_its_closed_form_box() {
        let frame = Frame::new(Vec3::ZERO, Vec3::Z).unwrap();
        let hyperbola = EdgeCurve::Hyperbola(Hyperbola::new(frame, 4.0, 3.0).unwrap());
        let (low, high) = conic_bounds(&hyperbola, -1.0, 1.0).unwrap();
        for step in 0..=200 {
            let t = -1.0 + 2.0 * step as f64 / 200.0;
            assert!(contains(low, high, hyperbola.point(t).unwrap()));
        }
        // The x extent of the right branch on [-1, 1] is [4, 4 cosh 1].
        assert!((low.x - 4.0).abs() < 1e-12, "{}", low.x);
        assert!((high.x - 4.0 * 1.0_f64.cosh()).abs() < 1e-12, "{}", high.x);

        let parabola = EdgeCurve::Parabola(Parabola::new(frame, 1.0).unwrap());
        let (low, high) = conic_bounds(&parabola, -2.0, 2.0).unwrap();
        for step in 0..=200 {
            let t = -2.0 + 4.0 * step as f64 / 200.0;
            assert!(contains(low, high, parabola.point(t).unwrap()));
        }
        // x = u^2 / 4 on [-2, 2] spans [0, 1], y spans [-2, 2].
        assert!((low.x - 0.0).abs() < 1e-12, "{}", low.x);
        assert!((high.x - 1.0).abs() < 1e-12, "{}", high.x);
        assert!((low.y + 2.0).abs() < 1e-12, "{}", low.y);
        assert!((high.y - 2.0).abs() < 1e-12, "{}", high.y);
    }
}
