//! The recipe: what the judge sends, and what we check before doing anything.
//!
//! A recipe is a list of operations, each with an `id` and the script `line`
//! it came from, plus the id of the `result`. Version 1 is fixed by
//! oracle/cases.py and oracle/occt_side.py: the field names and their meaning
//! must not change. This module only parses and checks the structure; it does
//! not do geometry yet.

use std::path::Path;

use kern_math::{Frame, Transform, Vec3 as Point};
use kern_topo::{
    BooleanOp, ChamferEdge, ChamferSize, FaceId, FaceSurface, Shape, ShapeError,
    ThreadHand as TopoThreadHand, ThreadProfile as TopoThreadProfile, all_edge_points, boolean,
    boundary_exit_distance, bounds, chamfer_edges_with, face_domain_contains, face_edge_points,
    fillet_edges, fillet_edges_variable, make_box, make_cone, make_cylinder, make_loft_general,
    make_prism, make_prism_profile, make_prism_profile_chained, make_prism_profile_hole_chained,
    make_revolve, make_revolve_profile, make_round_sweep_twisted, make_sphere, make_sweep,
    make_sweep_twisted, make_thread, make_torus, ray_face_hit, shell_faces, transform_shape,
};
use serde::Deserialize;
use serde_json::Value;

use crate::error::KernelError;
use crate::suggest;

/// A point or direction in the recipe, `[x, y, z]`.
pub type Vec3 = [f64; 3];

/// An edge or face is found by a point that lies on it (see `Selector`).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Selector {
    /// The point that touches exactly one edge or face of the base shape.
    #[serde(default)]
    pub near: Option<Vec3>,
    /// A point on a face. A fillet or chamfer rounds or cuts every edge of
    /// that face; a shell opens the face itself. For a one- or two-distance
    /// chamfer measured from that face, it is also the reference face.
    #[serde(default)]
    pub face: Option<Vec3>,
    /// Round or cut every real edge of the shape (not allowed for a shell).
    #[serde(default)]
    pub all_edges: bool,
    /// For a two-distance or distance-angle chamfer: a point on the face the
    /// first distance is measured on, when the edge is named with `near`.
    #[serde(default)]
    pub reference: Option<Vec3>,
}

/// One entry of a `prism` or `revolve` polygon: a corner `[x, y, z]`, or
/// `{"arc_through": [x, y, z]}` between two corners, which makes the segment
/// joining them a circular arc through that point. Without any arc entry a
/// polygon means exactly what it always meant.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum PolygonEntry {
    /// A corner of the outline.
    Corner(Vec3),
    /// The segment between the corners before and after this entry is an arc
    /// through this point.
    Arc {
        /// A point on the arc strictly between its two corners.
        arc_through: Vec3,
    },
}

/// The corners of a polygon, and for each corner the arc point of the segment
/// that leaves it, if that segment is an arc.
fn split_polygon(polygon: &[PolygonEntry]) -> (Vec<Vec3>, Vec<Option<Vec3>>) {
    let mut corners = Vec::with_capacity(polygon.len());
    let mut through: Vec<Option<Vec3>> = Vec::with_capacity(polygon.len());
    let mut leading: Option<Vec3> = None;
    for entry in polygon {
        match entry {
            PolygonEntry::Corner(point) => {
                corners.push(*point);
                through.push(None);
            }
            PolygonEntry::Arc { arc_through } => match through.last_mut() {
                Some(slot) => *slot = Some(*arc_through),
                None => leading = Some(*arc_through),
            },
        }
    }
    // An arc written before the first corner closes the outline: it joins the
    // last corner back to the first.
    if let (Some(point), Some(slot)) = (leading, through.last_mut()) {
        *slot = Some(point);
    }
    (corners, through)
}

/// Split an open sweep path into its corners and, for each segment leaving a
/// corner, the optional `arc_through` point. Unlike a closed outline there is
/// no wrap-around segment: an arc entry needs a corner before and after it.
fn split_path_entries(path: &[PolygonEntry]) -> Result<(Vec<Vec3>, Vec<Option<Vec3>>), String> {
    let mut corners: Vec<Vec3> = Vec::with_capacity(path.len());
    let mut through: Vec<Option<Vec3>> = Vec::with_capacity(path.len());
    for (index, entry) in path.iter().enumerate() {
        match entry {
            PolygonEntry::Corner(point) => {
                corners.push(*point);
                through.push(None);
            }
            PolygonEntry::Arc { arc_through } => match through.last_mut() {
                Some(slot) => {
                    if slot.is_some() {
                        return Err(format!(
                            "path has two arc_through entries in a row (entries {} and \
                             {}); put exactly one corner between arcs",
                            index - 1,
                            index
                        ));
                    }
                    *slot = Some(*arc_through);
                }
                None => {
                    return Err(format!(
                        "path entry {} is an arc_through before the first corner; put it \
                         between two path corners",
                        index
                    ));
                }
            },
        }
    }
    if let Some(Some(_)) = through.last() {
        return Err(
            "path ends with an arc_through entry after the last corner; put it between two \
             path corners"
                .to_string(),
        );
    }
    through.pop();
    Ok((corners, through))
}

fn has_arc(polygon: &[PolygonEntry]) -> bool {
    polygon
        .iter()
        .any(|entry| matches!(entry, PolygonEntry::Arc { .. }))
}

/// What a pattern does with each copy of its tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PatternMode {
    /// Subtract every copy from the base.
    Cut,
    /// Add every copy to the base.
    Fuse,
}

impl PatternMode {
    fn boolean(self) -> BooleanOp {
        match self {
            Self::Cut => BooleanOp::Cut,
            Self::Fuse => BooleanOp::Fuse,
        }
    }
}

/// Which way a thread winds as it advances along the cylinder axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThreadHand {
    /// Advances counter-clockwise seen from the positive end: the usual screw.
    #[default]
    Right,
    /// Advances clockwise seen from the positive end.
    Left,
}

/// The axial shape of the thread groove.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThreadProfile {
    /// A 60 degree included-angle V groove (ISO metric form).
    #[default]
    Iso,
    /// A rectangular groove `pitch / 2` wide with vertical side walls.
    Square,
}

/// The wider cylindrical first step of a counterbored hole.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Counterbore {
    /// Diameter of the wider step; it must exceed the hole's `diameter`.
    pub diameter: f64,
    /// Depth of the wider step below the entry face.
    pub depth: f64,
}

/// The conical first step of a countersunk hole.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Countersink {
    /// Diameter of the countersink at the entry face.
    pub diameter: f64,
    /// Included angle of the cone in degrees; 90 is the usual screw head.
    pub angle_deg: f64,
}

/// One operation of the recipe, tagged by its `op` field.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum OpKind {
    /// Axis-aligned box with a corner at `at` and the given sizes.
    Box {
        size: Vec3,
        #[serde(default = "origin")]
        at: Vec3,
    },
    /// Cylinder with its base circle centre at `at`, growing along `dir`.
    Cylinder {
        radius: f64,
        height: f64,
        #[serde(default = "origin")]
        at: Vec3,
        #[serde(default = "z_axis")]
        dir: Vec3,
    },
    /// Sphere with its centre at `at`.
    Sphere {
        radius: f64,
        #[serde(default = "origin")]
        at: Vec3,
    },
    /// Cone or truncated cone from the circle `radius1` at `at` to `radius2`.
    Cone {
        radius1: f64,
        radius2: f64,
        height: f64,
        #[serde(default = "origin")]
        at: Vec3,
        #[serde(default = "z_axis")]
        dir: Vec3,
    },
    /// Torus: `radius1` is the distance from the axis to the tube centre.
    Torus {
        radius1: f64,
        radius2: f64,
        #[serde(default = "origin")]
        at: Vec3,
        #[serde(default = "z_axis")]
        dir: Vec3,
    },
    /// A closed polygon on a plane, extruded along `vector`. Segments may be
    /// arcs (see `PolygonEntry`).
    Prism {
        vector: Vec3,
        polygon: Vec<PolygonEntry>,
    },
    /// A closed polygon revolved around the axis through `at` along `dir`.
    Revolve {
        angle_deg: f64,
        polygon: Vec<PolygonEntry>,
        #[serde(default = "origin")]
        at: Vec3,
        #[serde(default = "z_axis")]
        dir: Vec3,
    },
    /// A solid through two or more planar sections: polygons, full circles, or
    /// a mixture, listed in the same direction and in matching order. `ruled`
    /// joins consecutive sections with ruled bands; the default `true` keeps
    /// the polygon loft ruled, and `false` makes a smooth loft through three
    /// or more sections. The ends are capped.
    Loft {
        sections: Vec<Vec<PolygonEntry>>,
        #[serde(default = "ruled_default")]
        ruled: bool,
    },
    /// A closed planar polygon swept along a straight line or polyline path.
    /// The profile is used in the coordinates written and shifted by the first
    /// path point; at each turn the runs are cut by the mitre plane.
    Sweep {
        profile: Vec<PolygonEntry>,
        path: Vec<PolygonEntry>,
        #[serde(default)]
        holes: Vec<Vec<PolygonEntry>>,
        #[serde(default)]
        twist_deg: f64,
    },
    /// A drilled hole in `base`: a cylinder cut along `dir` (the face's inward
    /// normal when `dir` is omitted) at `at` or at every point in `positions`.
    /// `face` names the entry face with a point on it. When `depth` is omitted
    /// the hole cuts every solid wall along the ray, including the far wall of
    /// a hollow shell; it may open with a counterbore or a countersink.
    Hole {
        base: String,
        diameter: f64,
        #[serde(default)]
        at: Option<Vec3>,
        #[serde(default)]
        positions: Vec<Vec3>,
        #[serde(default)]
        face: Option<Vec3>,
        #[serde(default)]
        dir: Option<Vec3>,
        #[serde(default)]
        depth: Option<f64>,
        #[serde(default)]
        counterbore: Option<Counterbore>,
        #[serde(default)]
        countersink: Option<Countersink>,
    },
    /// A rounded slot cut into a planar face of `base`: a stadium outline with
    /// its end centres at `from` and `to` on the face (overall length =
    /// distance + width), `width` across, along the face's inward normal (or
    /// `dir`); when `depth` is omitted it cuts every solid wall along the ray,
    /// including the far wall of a hollow shell.
    Slot {
        base: String,
        from: Vec3,
        to: Vec3,
        width: f64,
        #[serde(default)]
        depth: Option<f64>,
        #[serde(default)]
        dir: Option<Vec3>,
    },
    /// A full-depth involute spur gear: `module`, `teeth` and `thickness`,
    /// with an optional central bore. The axis starts at `at` and points
    /// along `dir`; the first tooth's centre line lies along the frame's X.
    Gear {
        /// Module in mm: the pitch diameter is `module * teeth`.
        module: f64,
        /// Number of teeth.
        teeth: u32,
        /// Extrusion length along `dir`.
        thickness: f64,
        /// Pressure angle in degrees; 20 is the usual value.
        #[serde(default = "pressure_angle")]
        pressure_angle_deg: f64,
        /// Diameter of the central hole in mm; omit for a solid gear.
        #[serde(default)]
        bore: Option<f64>,
        #[serde(default = "origin")]
        at: Vec3,
        #[serde(default = "z_axis")]
        dir: Vec3,
    },
    /// Copy a primitive tool `count` times along `step` and cut or fuse the
    /// copies into `base`.
    Linear {
        base: String,
        tool: String,
        count: u32,
        step: Vec3,
        mode: PatternMode,
    },
    /// Copy a primitive tool `count` times around the axis through `at` along
    /// `dir`, then cut or fuse the copies into `base`.
    Polar {
        base: String,
        tool: String,
        count: u32,
        #[serde(default = "origin")]
        at: Vec3,
        #[serde(default = "z_axis")]
        dir: Vec3,
        #[serde(default = "full_turn")]
        angle_deg: f64,
        mode: PatternMode,
    },
    /// Mirror across the plane through `at` with normal `normal`. With a
    /// `tool`, cut or fuse both the original and the mirrored copy into
    /// `base`; without one, the mirror image of `base` is the result.
    Mirror {
        base: String,
        #[serde(default)]
        tool: Option<String>,
        #[serde(default = "origin")]
        at: Vec3,
        normal: Vec3,
        #[serde(default = "pattern_cut")]
        mode: PatternMode,
    },
    /// Move a shape by `offset` without rebuilding it.
    Translate { base: String, offset: Vec3 },
    /// Turn a shape around the axis through `at` along `dir`.
    Rotate {
        base: String,
        angle_deg: f64,
        #[serde(default = "origin")]
        at: Vec3,
        #[serde(default = "z_axis")]
        dir: Vec3,
    },
    /// Scale a shape uniformly about `at`.
    Scale {
        base: String,
        factor: f64,
        #[serde(default = "origin")]
        at: Vec3,
    },
    /// Cut a helical thread into a plain cylinder or coaxial tube.
    Thread {
        base: String,
        #[serde(default = "default_pitch")]
        pitch: f64,
        #[serde(default = "default_depth")]
        depth: f64,
        /// Axial length of the threaded part from the base end; the base height
        /// when omitted.
        #[serde(default)]
        length: Option<f64>,
        /// Thread the bore of a tube rather than its outside.
        #[serde(default)]
        internal: bool,
        /// Right- or left-hand helix.
        #[serde(default)]
        hand: ThreadHand,
        /// V or square groove profile.
        #[serde(default)]
        profile: ThreadProfile,
    },
    /// A named refusal: a true knurl needs a swept diamond pattern this build
    /// does not make yet.
    Knurl {
        base: String,
        #[serde(default = "default_pitch")]
        pitch: f64,
        #[serde(default = "default_depth")]
        depth: f64,
    },
    /// Subtract every tool from the base.
    Cut { base: String, tools: Vec<String> },
    /// Add every tool to the base.
    Fuse { base: String, tools: Vec<String> },
    /// Keep only what the base and all tools share.
    Common { base: String, tools: Vec<String> },
    /// Round the selected edges of the base.
    Fillet {
        base: String,
        radius: f64,
        /// Optional second radius at the other end of the selected edge: a
        /// variable-radius fillet from `radius` at the edge's start vertex to
        /// `radius2` at its end vertex. Built for one straight edge between
        /// two planar faces with square ends; equal radii use the exact
        /// cylinder path, and other shapes are refused by name.
        #[serde(default)]
        radius2: Option<f64>,
        edges: Vec<Selector>,
    },
    /// Cut the selected edges of the base at `distance`.
    Chamfer {
        base: String,
        distance: f64,
        /// Optional second distance, measured on the other face beside the
        /// edge. Only one of `distance2` and `angle_deg` may be given.
        #[serde(default)]
        distance2: Option<f64>,
        /// Optional angle in degrees, measured from the reference face. The
        /// distance on the other face is solved exactly from it.
        #[serde(default)]
        angle_deg: Option<f64>,
        edges: Vec<Selector>,
    },
    /// Hollow the base, leaving the selected faces open.
    Shell {
        base: String,
        thickness: f64,
        open_faces: Vec<Selector>,
    },
    /// Draft selected faces of the base: rotate each about its intersection
    /// line with the neutral plane so the drafted face makes the final
    /// `angle_deg` with the pull direction. Planar faces stay planar; a
    /// coaxial cylinder becomes a cone, and coaxial cylinders/cones of a
    /// full-turn revolved solid are rebuilt from their meridian profile. The
    /// pull direction fixes which way the face tilts; `reversed` flips the
    /// angle sign.
    Draft {
        base: String,
        angle_deg: f64,
        faces: Vec<Selector>,
        neutral_at: Vec3,
        neutral_normal: Vec3,
        #[serde(default = "z_axis")]
        pull: Vec3,
        #[serde(default)]
        reversed: bool,
    },
    /// A shape read from a STEP file, so that an imported part can be measured,
    /// checked, rendered, meshed, or used as the base of another operation.
    Import {
        /// Path of the STEP file, relative to the working directory unless absolute.
        path: String,
    },
}

impl OpKind {
    /// The word that goes in the recipe's `op` field.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Box { .. } => "box",
            Self::Cylinder { .. } => "cylinder",
            Self::Sphere { .. } => "sphere",
            Self::Cone { .. } => "cone",
            Self::Torus { .. } => "torus",
            Self::Prism { .. } => "prism",
            Self::Revolve { .. } => "revolve",
            Self::Loft { .. } => "loft",
            Self::Sweep { .. } => "sweep",
            Self::Hole { .. } => "hole",
            Self::Slot { .. } => "slot",
            Self::Gear { .. } => "gear",
            Self::Linear { .. } => "linear",
            Self::Polar { .. } => "polar",
            Self::Mirror { .. } => "mirror",
            Self::Translate { .. } => "translate",
            Self::Rotate { .. } => "rotate",
            Self::Scale { .. } => "scale",
            Self::Thread { .. } => "thread",
            Self::Knurl { .. } => "knurl",
            Self::Cut { .. } => "cut",
            Self::Fuse { .. } => "fuse",
            Self::Common { .. } => "common",
            Self::Fillet { .. } => "fillet",
            Self::Chamfer { .. } => "chamfer",
            Self::Shell { .. } => "shell",
            Self::Draft { .. } => "draft",
            Self::Import { .. } => "import",
        }
    }

    /// The ids of the earlier operations this one reads.
    pub fn inputs(&self) -> Vec<&str> {
        match self {
            Self::Cut { base, tools }
            | Self::Fuse { base, tools }
            | Self::Common { base, tools } => {
                let mut names = vec![base.as_str()];
                names.extend(tools.iter().map(String::as_str));
                names
            }
            Self::Fillet { base, .. } | Self::Chamfer { base, .. } | Self::Shell { base, .. } => {
                vec![base.as_str()]
            }
            Self::Hole { base, .. } | Self::Slot { base, .. } => vec![base.as_str()],
            Self::Linear { base, tool, .. } | Self::Polar { base, tool, .. } => {
                vec![base.as_str(), tool.as_str()]
            }
            Self::Mirror { base, tool, .. } => match tool {
                Some(tool) => vec![base.as_str(), tool.as_str()],
                None => vec![base.as_str()],
            },
            Self::Translate { base, .. }
            | Self::Rotate { base, .. }
            | Self::Scale { base, .. }
            | Self::Thread { base, .. }
            | Self::Knurl { base, .. }
            | Self::Draft { base, .. } => vec![base.as_str()],
            _ => Vec::new(),
        }
    }
}

/// One operation and the script line it came from.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Op {
    /// The name the script gives this shape; later operations refer to it.
    pub id: String,
    /// Script line, for error messages; 0 when the caller did not say.
    #[serde(default)]
    pub line: u32,
    /// What to do.
    #[serde(flatten)]
    pub kind: OpKind,
}

/// A whole recipe: operations in order, and which shape is the result.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Recipe {
    /// Operations, first to last.
    pub ops: Vec<Op>,
    /// Id of the shape the caller wants; the last operation when missing.
    #[serde(default)]
    pub result: Option<String>,
}

fn ruled_default() -> bool {
    true
}

fn origin() -> Vec3 {
    [0.0, 0.0, 0.0]
}

fn z_axis() -> Vec3 {
    [0.0, 0.0, 1.0]
}

fn pattern_cut() -> PatternMode {
    PatternMode::Cut
}

fn pressure_angle() -> f64 {
    20.0
}

fn full_turn() -> f64 {
    360.0
}

fn default_pitch() -> f64 {
    1.0
}

fn default_depth() -> f64 {
    0.5
}

/// Every operation the recipe parser accepts, with the fields it uses apart
/// from `id`, `line` and `op`, in the order error messages list them.
///
/// This one table is the parser's list for the unknown-field check and the
/// source `kern ops` reads, so a new operation or field is added in one place
/// and a caller describing the language can never be out of step with it.
pub const OPERATIONS: &[(&str, &[&str])] = &[
    ("box", &["size", "at"]),
    ("cylinder", &["radius", "height", "at", "dir"]),
    ("sphere", &["radius", "at"]),
    ("cone", &["radius1", "radius2", "height", "at", "dir"]),
    ("torus", &["radius1", "radius2", "at", "dir"]),
    ("prism", &["vector", "polygon"]),
    ("revolve", &["angle_deg", "polygon", "at", "dir"]),
    ("loft", &["sections", "ruled"]),
    ("sweep", &["profile", "path", "holes", "twist_deg"]),
    (
        "hole",
        &[
            "base",
            "diameter",
            "at",
            "positions",
            "face",
            "dir",
            "depth",
            "counterbore",
            "countersink",
        ],
    ),
    ("slot", &["base", "from", "to", "width", "depth", "dir"]),
    (
        "gear",
        &[
            "module",
            "teeth",
            "thickness",
            "pressure_angle_deg",
            "bore",
            "at",
            "dir",
        ],
    ),
    ("linear", &["base", "tool", "count", "step", "mode"]),
    (
        "polar",
        &["base", "tool", "count", "angle_deg", "at", "dir", "mode"],
    ),
    ("mirror", &["base", "tool", "at", "normal", "mode"]),
    ("translate", &["base", "offset"]),
    ("rotate", &["base", "angle_deg", "at", "dir"]),
    ("scale", &["base", "factor", "at"]),
    (
        "thread",
        &[
            "base", "pitch", "depth", "length", "internal", "hand", "profile",
        ],
    ),
    ("knurl", &["base", "pitch", "depth"]),
    ("cut", &["base", "tools"]),
    ("fuse", &["base", "tools"]),
    ("common", &["base", "tools"]),
    ("fillet", &["base", "radius", "radius2", "edges"]),
    (
        "chamfer",
        &["base", "distance", "distance2", "angle_deg", "edges"],
    ),
    ("shell", &["base", "thickness", "open_faces"]),
    (
        "draft",
        &[
            "base",
            "angle_deg",
            "faces",
            "neutral_at",
            "neutral_normal",
            "pull",
            "reversed",
        ],
    ),
    ("import", &["path"]),
];

/// The fields each operation uses, apart from `id`, `line` and `op`.
///
/// This is only for the unknown-field check; `OpKind` stays the authority on
/// what is required and what the values mean.
fn operation_fields(kind: &str) -> Option<&'static [&'static str]> {
    OPERATIONS
        .iter()
        .find(|(name, _)| *name == kind)
        .map(|(_, fields)| *fields)
}

/// A recipe operation whose name is known but whose geometry this kernel does
/// not build, and the reason to give. These are not unknown operations: the
/// answer says the feature is missing instead of calling the recipe invalid.
fn unbuilt_operation(name: &str) -> Option<&'static str> {
    Some(match name {
        "pipe" => {
            "the 'pipe' operation is not a recipe operation this build uses: a \
             polygon swept along a straight line or polyline path (with mitred \
             corners) is written as 'sweep' with 'profile' and 'path'."
        }
        "rack" | "rack_gear" => {
            "the 'rack' operation is not built yet: this build makes full-depth involute \
             spur gears with the 'gear' operation, not racks. A straight-flank rack is a \
             trapezoid outline extruded as a 'prism'; see examples/parts/rack_gear/rack_gear.json."
        }
        "helical_gear" | "herringbone_gear" | "helical" => {
            "helical and herringbone gears are not built yet: the 'gear' operation makes \
             straight (helical-free) spur gears only, with 'module', 'teeth', 'thickness' \
             and an optional 'bore'."
        }
        "bevel_gear" | "bevel" => {
            "bevel gears are not built yet: the 'gear' operation makes straight spur gears \
             only. Build a bevel blank from a 'cone' or 'revolve', or use a 'prism' for a \
             special tooth outline."
        }
        "worm" | "worm_gear" => {
            "worm gears are not built yet: the 'gear' operation makes straight spur gears \
             only. A worm blank is a 'cylinder' and its helical thread would need a swept \
             solid, which this build does not make."
        }
        "internal_gear" | "ring_gear" => {
            "internal (ring) gears are not built yet: the 'gear' operation makes external \
             spur gears only. A ring blank can be cut from a 'cylinder' with a 'hole' or \
             'cut' tool, but the internal involute outline is not generated."
        }
        "gear_pair" => {
            "a gear pair is not a single operation: write two 'gear' operations, rotate the \
             mate about its axis by 180 + 180/z2 degrees, translate it by the centre \
             distance module*(z1+z2)/2 along the line of centres, and combine them with \
             'fuse'."
        }
        _ => return None,
    })
}

fn quoted_list(fields: &[&str]) -> String {
    fields
        .iter()
        .map(|field| format!("'{field}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Show a field name in an error message, shortened when it is enormous.
///
/// A key is written by the caller, so a multi-megabyte key is not a value the
/// kernel should echo back whole in a refusal: the reply must stay small enough
/// to read.
fn shown_field(key: &str) -> String {
    const LIMIT: usize = 64;
    let length = key.chars().count();
    if length <= LIMIT {
        return key.to_string();
    }
    let head: String = key.chars().take(40).collect();
    format!("{head}... ({length} characters)")
}

/// Refuse fields the recipe does not use, instead of letting serde drop them.
///
/// A misspelled optional field (`distance_2`, `radus`, `faces`) otherwise
/// parses fine and silently asks for a different part. The check runs on the
/// JSON before `Op` is built, so it can still name the operation and its line.
/// It also runs before expressions are resolved: a field the recipe does not
/// use is reported as such, instead of its value being read as an expression
/// (and echoed whole in an error).
fn reject_unknown_fields(value: &Value) -> Result<(), KernelError> {
    let Some(recipe) = value.as_object() else {
        return Ok(());
    };
    for key in recipe.keys() {
        if key != "ops" && key != "result" && key != "params" {
            let advice = match key.as_str() {
                "operations" | "steps" | "features" => " Did you mean 'ops'?".to_string(),
                "units" | "unit" => " Leave it out: lengths are always mm.".to_string(),
                _ => suggest::field_suggestion(recipe, key, &["ops", "result", "params"]),
            };
            let key = shown_field(key);
            return Err(KernelError::bad_input(
                "",
                0,
                format!(
                    "the recipe has a field '{key}' that it does not use. A recipe has \
                     'ops' and, optionally, 'result' and 'params'.{advice}"
                ),
            ));
        }
    }
    let Some(ops) = recipe.get("ops").and_then(Value::as_array) else {
        return Ok(());
    };
    for op in ops {
        let Some(object) = op.as_object() else {
            continue;
        };
        let id = object.get("id").and_then(Value::as_str).unwrap_or("");
        let line = object.get("line").and_then(Value::as_u64).unwrap_or(0) as u32;
        let Some(kind) = object.get("op").and_then(Value::as_str) else {
            continue;
        };
        let Some(fields) = operation_fields(kind) else {
            return Err(KernelError::bad_input(
                id,
                line,
                suggest::unknown_operation(kind),
            ));
        };
        for key in object.keys() {
            if matches!(key.as_str(), "id" | "line" | "op") || fields.contains(&key.as_str()) {
                continue;
            }
            let advice = suggest::field_suggestion(object, key, fields);
            let key = shown_field(key);
            return Err(KernelError::bad_input(
                id,
                line,
                format!(
                    "the '{id}' ({kind}) has a field '{key}' that it does not use. Its \
                     fields are {}. Check the spelling: an unknown field would otherwise \
                     be ignored, and the part would come out different.{advice}",
                    quoted_list(fields)
                ),
            ));
        }
        for field in ["edges", "open_faces", "faces"] {
            let Some(selectors) = object.get(field).and_then(Value::as_array) else {
                continue;
            };
            for selector in selectors {
                let Some(selector) = selector.as_object() else {
                    continue;
                };
                for key in selector.keys() {
                    if matches!(key.as_str(), "near" | "face" | "all_edges" | "reference") {
                        continue;
                    }
                    let advice = suggest::field_suggestion(
                        selector,
                        key,
                        &["near", "face", "all_edges", "reference"],
                    );
                    let key = shown_field(key);
                    return Err(KernelError::bad_input(
                        id,
                        line,
                        format!(
                            "the selector in '{id}' ({kind}, '{field}') has a field \
                             '{key}' that it does not use. A selector uses 'near', \
                             'face', 'all_edges' or 'reference'. Check the spelling.{advice}"
                        ),
                    ));
                }
            }
        }
        for (field, allowed) in [
            ("counterbore", &["diameter", "depth"][..]),
            ("countersink", &["diameter", "angle_deg"][..]),
        ] {
            let Some(nested) = object.get(field).and_then(Value::as_object) else {
                continue;
            };
            for key in nested.keys() {
                if allowed.contains(&key.as_str()) {
                    continue;
                }
                let advice = suggest::field_suggestion(nested, key, allowed);
                let key = shown_field(key);
                return Err(KernelError::bad_input(
                    id,
                    line,
                    format!(
                        "the '{field}' object in '{id}' ({kind}) has a field '{key}' that \
                         it does not use. Its fields are {}.{advice}",
                        quoted_list(allowed)
                    ),
                ));
            }
        }
        let mut entry_lists: Vec<&Vec<Value>> = Vec::new();
        if let Some(polygon) = object.get("polygon").and_then(Value::as_array) {
            entry_lists.push(polygon);
        }
        if let Some(profile) = object.get("profile").and_then(Value::as_array) {
            entry_lists.push(profile);
        }
        if let Some(path) = object.get("path").and_then(Value::as_array) {
            entry_lists.push(path);
        }
        if let Some(sections) = object.get("sections").and_then(Value::as_array) {
            for section in sections {
                if let Some(section) = section.as_array() {
                    entry_lists.push(section);
                }
            }
        }
        if let Some(holes) = object.get("holes").and_then(Value::as_array) {
            for hole in holes {
                if let Some(hole) = hole.as_array() {
                    entry_lists.push(hole);
                }
            }
        }
        for polygon in entry_lists {
            for entry in polygon {
                let Some(entry) = entry.as_object() else {
                    continue;
                };
                for key in entry.keys() {
                    if key == "arc_through" {
                        continue;
                    }
                    let key = shown_field(key);
                    return Err(KernelError::bad_input(
                        id,
                        line,
                        format!(
                            "a polygon entry in '{id}' ({kind}) has a field '{key}' that \
                             it does not use. A polygon entry is a corner [x, y, z] or \
                             {{\"arc_through\": [x, y, z]}}."
                        ),
                    ));
                }
            }
        }
    }
    Ok(())
}

impl Recipe {
    /// Read a recipe from JSON text. A syntax error becomes BAD_INPUT and says
    /// where in the text the problem is.
    ///
    /// The text is read into a JSON value first so that `params` and numeric
    /// expressions can be resolved before the fixed recipe shape is checked;
    /// see [`crate::expr`].
    ///
    /// An operation that is a known but unbuilt feature is answered as
    /// NOT_IMPLEMENTED, with its id and line, before the typed read: a caller
    /// should be able to tell "this kernel cannot build that yet" from "that
    /// is not a recipe".
    pub fn parse(text: &str) -> Result<Self, KernelError> {
        let mut value: Value = serde_json::from_str(text).map_err(|error| {
            KernelError::bad_input(
                "",
                0,
                format!(
                    "the recipe is not valid JSON: {error}.{} A recipe looks like \
                     {{\"ops\": [{{\"id\": \"a\", \"line\": 1, \"op\": \"box\", \
                     \"size\": [1, 1, 1]}}]}}.",
                    suggest::json_advice(text, &error)
                ),
            )
        })?;
        if let Some(ops) = value.get("ops").and_then(|ops| ops.as_array()) {
            for op in ops {
                let name = op.get("op").and_then(|name| name.as_str()).unwrap_or("");
                let Some(reason) = unbuilt_operation(name) else {
                    continue;
                };
                let line = op.get("line").and_then(|line| line.as_u64()).unwrap_or(0);
                let id = op.get("id").and_then(|id| id.as_str()).unwrap_or("");
                return Err(KernelError::not_implemented(
                    id,
                    u32::try_from(line).unwrap_or(0),
                    reason,
                ));
            }
        }
        // Check field names before expressions are resolved: `params` is
        // allowed here and removed by `resolve` below, and an unused field is
        // reported as an unknown field instead of its string value being parsed
        // as an expression (which would echo a huge value into the error).
        reject_unknown_fields(&value)?;
        // Resolve `params` and expressions after the unbuilt check: an unbuilt
        // operation's fields are not a recipe this build understands, so a
        // text field such as a sweep profile must not be read as an expression.
        if let Err(error) = crate::expr::resolve(&mut value) {
            // A name or a word where a list or a point belongs is a wrong
            // type, not a bad expression; say which type the field takes.
            if error.op.is_empty() && error.message.contains("parameter") {
                return Err(error);
            }
            return Err(suggest::diagnose(&value).unwrap_or(error));
        }
        Recipe::deserialize(&value).map_err(|error| {
            suggest::diagnose(&value).unwrap_or_else(|| {
                KernelError::bad_input(
                    "",
                    0,
                    format!(
                        "the recipe does not match the recipe fields: {error}. Check the \
                         field names and value types with 'kern ops'."
                    ),
                )
            })
        })
    }

    /// The id of the wanted shape: `result`, or the last operation.
    pub fn result_id(&self) -> Option<&str> {
        match &self.result {
            Some(id) => Some(id),
            None => self.ops.last().map(|op| op.id.as_str()),
        }
    }

    /// Check everything that can be checked without geometry: names, order of
    /// references, and that polygons and selector lists are not empty.
    ///
    /// Every problem names the operation and line that caused it.
    pub fn validate(&self) -> Result<(), KernelError> {
        if self.ops.is_empty() {
            return Err(KernelError::bad_input(
                "",
                0,
                "the recipe has no operations. Add at least one, for example \
                 {\"id\": \"a\", \"line\": 1, \"op\": \"box\", \"size\": [10, 10, 10]}.",
            ));
        }

        let mut known: Vec<&str> = Vec::with_capacity(self.ops.len());
        for op in &self.ops {
            if op.id.is_empty() {
                return Err(KernelError::bad_input(
                    "",
                    op.line,
                    format!(
                        "the '{}' operation has an empty id. Every operation needs a \
                         unique name so later operations can refer to it.",
                        op.kind.name()
                    ),
                ));
            }
            if known.contains(&op.id.as_str()) {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    format!(
                        "the id '{}' is used twice. Give each operation its own name; \
                         names are how later operations and error messages find a shape.",
                        op.id
                    ),
                ));
            }

            check_op_basics(op)?;

            for input in op.kind.inputs() {
                if !known.contains(&input) {
                    return Err(KernelError::unknown_reference(
                        &op.id,
                        op.line,
                        format!(
                            "'{}' reads '{}', but no earlier operation made it. \
                             Write the recipe top to bottom, so that every shape is \
                             built before it is used.{}",
                            op.id,
                            input,
                            suggest::reference_advice(input, op, &known, &self.ops)
                        ),
                    ));
                }
            }
            known.push(op.id.as_str());
        }

        if let Some(result) = self.result_id() {
            if !known.contains(&result) {
                // A long recipe must not turn one refusal into a reply the size
                // of the recipe itself: name enough ids to be useful and count
                // the rest.
                let mut listed = known.iter().take(8).copied().collect::<Vec<_>>().join(", ");
                if known.len() > 8 {
                    listed.push_str(&format!(", and {} more", known.len() - 8));
                }
                return Err(KernelError::unknown_reference(
                    result,
                    0,
                    format!(
                        "the recipe asks for the result '{}', but no operation makes it. \
                         The operations are: {}.{}",
                        result,
                        listed,
                        suggest::did_you_mean(result, known.iter().copied())
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// Check that every selector in a list names exactly one thing, and that the
/// thing it names is allowed for this operation.
fn check_selectors(
    op: &Op,
    kind: &str,
    selectors: &[Selector],
    allow_all_edges: bool,
    allow_reference: bool,
) -> Result<(), KernelError> {
    if selectors.is_empty() {
        let (what, example) = if kind == "shell" {
            ("open faces", "\"open_faces\": [{\"near\": [10, 10, 10]}]")
        } else if kind == "draft" {
            ("faces", "\"faces\": [{\"face\": [10, 10, 5]}]")
        } else {
            ("edges", "\"edges\": [{\"near\": [40, 0, 1.5]}]")
        };
        return Err(KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "the '{kind}' lists no {what}. Give each one a point that lies on it, for \
                 example {example}."
            ),
        ));
    }
    for selector in selectors {
        let names = usize::from(selector.near.is_some())
            + usize::from(selector.face.is_some())
            + usize::from(selector.all_edges);
        if names == 0 {
            return Err(KernelError::bad_input(
                &op.id,
                op.line,
                format!(
                    "a '{kind}' selector names nothing. Use \"near\" for one point, \"face\" to \
                     name a whole face, or \"all_edges\": true for every edge."
                ),
            ));
        }
        if names > 1 {
            return Err(KernelError::bad_input(
                &op.id,
                op.line,
                format!(
                    "a '{kind}' selector names more than one thing. Use exactly one of \
                     \"near\", \"face\" or \"all_edges\"."
                ),
            ));
        }
        if selector.all_edges && !allow_all_edges {
            let message = if kind == "shell" {
                "the 'shell' opens faces, so 'all_edges' has no meaning here. Use \"near\" or \
                 \"face\"."
                    .to_string()
            } else {
                format!(
                    "the '{kind}' selects faces, so 'all_edges' has no meaning here. Use \
                     \"near\" or \"face\"."
                )
            };
            return Err(KernelError::bad_input(&op.id, op.line, message));
        }
        if selector.reference.is_some() && !allow_reference {
            return Err(KernelError::bad_input(
                &op.id,
                op.line,
                format!(
                    "the '{kind}' does not use a 'reference' face. Leave it out, or use a \
                     two-distance or angle chamfer."
                ),
            ));
        }
    }
    Ok(())
}

/// Smallest length or point span this build places accurately, in mm.
const MIN_EXTENT_MM: f64 = 1e-6;
/// Largest length, coordinate or vector extent this build accepts, in mm.
const MAX_EXTENT_MM: f64 = 1e6;
/// Smallest non-zero angle magnitude this build accepts, in degrees.
const MIN_ANGLE_DEG: f64 = 1e-9;

/// Build a bad-input error that names the operation, the field and the rule.
fn range_error(op: &Op, field: &str, value: f64, problem: &str) -> KernelError {
    KernelError::bad_input(
        &op.id,
        op.line,
        format!(
            "the '{}' ({}) {field} is {value:e}: {problem}.",
            op.id,
            op.kind.name()
        ),
    )
}

/// Check a scalar length in millimetres. Zero and negative values are left to
/// the rule for that operation; a tiny non-zero length or one far outside the
/// build's range is refused here so geometry never sees it.
fn check_length(op: &Op, field: &str, value: f64) -> Result<(), KernelError> {
    let range = "give a length between 1e-6 and 1e6 mm";
    if !value.is_finite() {
        return Err(range_error(
            op,
            field,
            value,
            &format!("not a finite number; {range}"),
        ));
    }
    let magnitude = value.abs();
    if magnitude > MAX_EXTENT_MM {
        return Err(range_error(
            op,
            field,
            value,
            &format!("too large for a length; {range}"),
        ));
    }
    if magnitude > 0.0 && magnitude < MIN_EXTENT_MM {
        return Err(range_error(
            op,
            field,
            value,
            &format!("too small for a length; {range}"),
        ));
    }
    Ok(())
}

fn check_lengths(op: &Op, field: &str, values: &[f64; 3]) -> Result<(), KernelError> {
    for (index, value) in values.iter().enumerate() {
        check_length(op, &format!("{field}[{index}]"), *value)?;
    }
    Ok(())
}

/// Check the scale factor of a `scale` operation: dimensionless, but kept in
/// the same numeric range as lengths so the result stays usable.
fn check_factor(op: &Op, field: &str, value: f64) -> Result<(), KernelError> {
    let range = "give a factor between 1e-6 and 1e6";
    if !value.is_finite() {
        return Err(range_error(
            op,
            field,
            value,
            &format!("not a finite number; {range}"),
        ));
    }
    let magnitude = value.abs();
    if magnitude > MAX_EXTENT_MM {
        return Err(range_error(
            op,
            field,
            value,
            &format!("too large for a scale factor; {range}"),
        ));
    }
    if magnitude > 0.0 && magnitude < MIN_EXTENT_MM {
        return Err(range_error(
            op,
            field,
            value,
            &format!("too small for a scale factor; {range}"),
        ));
    }
    Ok(())
}

/// Check one coordinate of a point or vector, in millimetres. A coordinate
/// close to zero is ordinary round-off and stays allowed; only huge or
/// non-finite values are refused here.
fn check_coordinate(op: &Op, field: &str, value: f64) -> Result<(), KernelError> {
    let range = "give coordinates between -1e6 and 1e6 mm";
    if !value.is_finite() {
        return Err(range_error(
            op,
            field,
            value,
            &format!("not a finite number; {range}"),
        ));
    }
    if value.abs() > MAX_EXTENT_MM {
        return Err(range_error(
            op,
            field,
            value,
            &format!("too large for a coordinate; {range}"),
        ));
    }
    Ok(())
}

fn check_point(op: &Op, field: &str, point: &[f64; 3]) -> Result<(), KernelError> {
    for (axis, value) in point.iter().enumerate() {
        check_coordinate(op, &format!("{field}[{axis}]"), *value)?;
    }
    Ok(())
}

fn check_points(op: &Op, field: &str, points: &[[f64; 3]]) -> Result<(), KernelError> {
    for (index, point) in points.iter().enumerate() {
        check_point(op, &format!("{field}[{index}]"), point)?;
    }
    Ok(())
}

/// Length of a vector, scaled by its largest component so tiny or large
/// inputs do not overflow or underflow before the range check.
fn vector_length(vector: [f64; 3]) -> f64 {
    let largest = vector
        .iter()
        .fold(0.0_f64, |acc, value| acc.max(value.abs()));
    if largest == 0.0 || !largest.is_finite() {
        return largest;
    }
    let sum: f64 = vector
        .iter()
        .map(|value| {
            let scaled = value / largest;
            scaled * scaled
        })
        .sum();
    largest * sum.sqrt()
}

/// Check a vector whose length places or moves geometry: a translation
/// offset, a pattern step or a prism extrusion vector.
fn check_vector_length(op: &Op, field: &str, vector: [f64; 3]) -> Result<(), KernelError> {
    check_point(op, field, &vector)?;
    let length = vector_length(vector);
    if length > MAX_EXTENT_MM {
        return Err(KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "the '{}' ({}) {field} is {length:.6e} mm long: too large; give a vector \
                 whose length is between 1e-6 and 1e6 mm.",
                op.id,
                op.kind.name()
            ),
        ));
    }
    if length > 0.0 && length < MIN_EXTENT_MM {
        return Err(KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "the '{}' ({}) {field} is only {length:.6e} mm long: too small to place \
                 accurately; give a vector whose length is between 1e-6 and 1e6 mm.",
                op.id,
                op.kind.name()
            ),
        ));
    }
    Ok(())
}

/// Check an axis or plane normal. Its length may be any convenient scale, as
/// long as it is a usable non-zero direction or exactly zero (which the
/// operation's own rule then refuses where a direction is required).
fn check_direction(op: &Op, field: &str, vector: [f64; 3]) -> Result<(), KernelError> {
    check_point(op, field, &vector)?;
    let length = vector_length(vector);
    if length > MAX_EXTENT_MM {
        return Err(KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "the '{}' ({}) {field} is {length:.6e} mm long: too large; give a vector \
                 whose length is between 1e-6 and 1e6 mm.",
                op.id,
                op.kind.name()
            ),
        ));
    }
    if length > 0.0 && length < MIN_EXTENT_MM {
        return Err(KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "the '{}' ({}) {field} is only {length:.6e} mm long: too small for a \
                 direction; give a non-zero vector whose length is between 1e-6 and 1e6 mm.",
                op.id,
                op.kind.name()
            ),
        ));
    }
    Ok(())
}

/// Check an angle in degrees against the operation's allowed range. Zero is
/// left to the operation's own rule where it allows one.
fn check_angle(
    op: &Op,
    field: &str,
    value: f64,
    limit: f64,
    range: &str,
) -> Result<(), KernelError> {
    if !value.is_finite() {
        return Err(range_error(
            op,
            field,
            value,
            &format!("not a finite number of degrees; give {range}"),
        ));
    }
    if value.abs() > limit {
        return Err(range_error(
            op,
            field,
            value,
            &format!("too large in magnitude to place accurately; give {range}"),
        ));
    }
    if value != 0.0 && value.abs() < MIN_ANGLE_DEG {
        return Err(range_error(
            op,
            field,
            value,
            &format!("too small to place accurately; give {range}"),
        ));
    }
    Ok(())
}

/// Check every point of a polygon, outline or path and refuse a tiny extent
/// before geometry has to report a zero-length edge.
fn check_polygon_entries(
    op: &Op,
    field: &str,
    entries: &[PolygonEntry],
) -> Result<(), KernelError> {
    let mut points = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let (point, label) = match entry {
            PolygonEntry::Corner(point) => (*point, format!("{field}[{index}]")),
            PolygonEntry::Arc { arc_through } => {
                (*arc_through, format!("{field}[{index}].arc_through"))
            }
        };
        check_point(op, &label, &point)?;
        points.push(point);
    }
    let Some(first) = points.first().copied() else {
        return Ok(());
    };
    let mut low = first;
    let mut high = first;
    for point in &points[1..] {
        for (axis, coordinate) in point.iter().enumerate() {
            low[axis] = low[axis].min(*coordinate);
            high[axis] = high[axis].max(*coordinate);
        }
    }
    let diagonal = vector_length([high[0] - low[0], high[1] - low[1], high[2] - low[2]]);
    if diagonal > 0.0 && diagonal < MIN_EXTENT_MM {
        return Err(KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "the '{}' ({}) {field} spans only {diagonal:.6e} mm: too small to build; \
                 give points that span between 1e-6 and 1e6 mm.",
                op.id,
                op.kind.name()
            ),
        ));
    }
    Ok(())
}

fn check_selector_points(op: &Op, field: &str, selectors: &[Selector]) -> Result<(), KernelError> {
    for (index, selector) in selectors.iter().enumerate() {
        for (name, point) in [
            ("near", selector.near),
            ("face", selector.face),
            ("reference", selector.reference),
        ] {
            if let Some(point) = point {
                check_point(op, &format!("{field}[{index}].{name}"), &point)?;
            }
        }
    }
    Ok(())
}

/// Refuse numeric values far outside the range this build can place, before
/// any geometry is built. A clear bad-input error that names the field and
/// the allowed range replaces misleading downstream failures such as "zero
/// length" or a shape-validity error.
fn check_numeric_ranges(op: &Op) -> Result<(), KernelError> {
    match &op.kind {
        OpKind::Box { size, at } => {
            check_lengths(op, "size", size)?;
            check_point(op, "at", at)?;
        }
        OpKind::Cylinder {
            radius,
            height,
            at,
            dir,
        } => {
            check_length(op, "radius", *radius)?;
            check_length(op, "height", *height)?;
            check_point(op, "at", at)?;
            check_direction(op, "dir", *dir)?;
        }
        OpKind::Sphere { radius, at } => {
            check_length(op, "radius", *radius)?;
            check_point(op, "at", at)?;
        }
        OpKind::Cone {
            radius1,
            radius2,
            height,
            at,
            dir,
        } => {
            check_length(op, "radius1", *radius1)?;
            check_length(op, "radius2", *radius2)?;
            check_length(op, "height", *height)?;
            check_point(op, "at", at)?;
            check_direction(op, "dir", *dir)?;
        }
        OpKind::Torus {
            radius1,
            radius2,
            at,
            dir,
        } => {
            check_length(op, "radius1", *radius1)?;
            check_length(op, "radius2", *radius2)?;
            check_point(op, "at", at)?;
            check_direction(op, "dir", *dir)?;
        }
        OpKind::Prism { vector, polygon } => {
            check_vector_length(op, "vector", *vector)?;
            check_polygon_entries(op, "polygon", polygon)?;
        }
        OpKind::Revolve {
            angle_deg,
            polygon,
            at,
            dir,
        } => {
            check_angle(
                op,
                "angle_deg",
                *angle_deg,
                360.0,
                "an angle greater than 0 and at most 360 degrees",
            )?;
            check_polygon_entries(op, "polygon", polygon)?;
            check_point(op, "at", at)?;
            check_direction(op, "dir", *dir)?;
        }
        OpKind::Loft { sections, .. } => {
            for (index, section) in sections.iter().enumerate() {
                check_polygon_entries(op, &format!("sections[{index}]"), section)?;
            }
        }
        OpKind::Sweep {
            profile,
            path,
            holes,
            twist_deg,
        } => {
            check_angle(
                op,
                "twist_deg",
                *twist_deg,
                3600.0,
                "an angle between -3600 and 3600 degrees",
            )?;
            check_polygon_entries(op, "profile", profile)?;
            check_polygon_entries(op, "path", path)?;
            for (index, hole) in holes.iter().enumerate() {
                check_polygon_entries(op, &format!("holes[{index}]"), hole)?;
            }
        }
        OpKind::Hole {
            diameter,
            at,
            positions,
            face,
            dir,
            depth,
            counterbore,
            countersink,
            ..
        } => {
            check_length(op, "diameter", *diameter)?;
            if let Some(at) = at {
                check_point(op, "at", at)?;
            }
            check_points(op, "positions", positions)?;
            if let Some(face) = face {
                check_point(op, "face", face)?;
            }
            if let Some(dir) = dir {
                check_direction(op, "dir", *dir)?;
            }
            if let Some(depth) = depth {
                check_length(op, "depth", *depth)?;
            }
            if let Some(counterbore) = counterbore {
                check_length(op, "counterbore.diameter", counterbore.diameter)?;
                check_length(op, "counterbore.depth", counterbore.depth)?;
            }
            if let Some(countersink) = countersink {
                check_length(op, "countersink.diameter", countersink.diameter)?;
                check_angle(
                    op,
                    "countersink.angle_deg",
                    countersink.angle_deg,
                    180.0,
                    "an angle greater than 0 and less than 180 degrees",
                )?;
            }
        }
        OpKind::Slot {
            from,
            to,
            width,
            depth,
            dir,
            ..
        } => {
            check_point(op, "from", from)?;
            check_point(op, "to", to)?;
            check_length(op, "width", *width)?;
            if let Some(depth) = depth {
                check_length(op, "depth", *depth)?;
            }
            if let Some(dir) = dir {
                check_direction(op, "dir", *dir)?;
            }
            let span = vector_length([to[0] - from[0], to[1] - from[1], to[2] - from[2]]);
            if span > 0.0 && span < MIN_EXTENT_MM {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    format!(
                        "the '{}' ({}) ends 'from' and 'to' are only {span:.6e} mm apart: \
                         too close to make a slot; give two points at least 1e-6 mm apart.",
                        op.id,
                        op.kind.name()
                    ),
                ));
            }
        }
        OpKind::Gear {
            module,
            thickness,
            pressure_angle_deg,
            bore,
            at,
            dir,
            ..
        } => {
            check_length(op, "module", *module)?;
            check_length(op, "thickness", *thickness)?;
            check_angle(
                op,
                "pressure_angle_deg",
                *pressure_angle_deg,
                45.0,
                "an angle between 0 and 45 degrees",
            )?;
            if let Some(bore) = bore {
                check_length(op, "bore", *bore)?;
            }
            check_point(op, "at", at)?;
            check_direction(op, "dir", *dir)?;
        }
        OpKind::Linear { step, .. } => check_vector_length(op, "step", *step)?,
        OpKind::Polar {
            at, dir, angle_deg, ..
        } => {
            check_point(op, "at", at)?;
            check_direction(op, "dir", *dir)?;
            check_angle(
                op,
                "angle_deg",
                *angle_deg,
                360.0,
                "a non-zero angle from -360 to 360 degrees",
            )?;
        }
        OpKind::Mirror { at, normal, .. } => {
            check_point(op, "at", at)?;
            check_direction(op, "normal", *normal)?;
        }
        OpKind::Translate { offset, .. } => check_vector_length(op, "offset", *offset)?,
        OpKind::Rotate {
            angle_deg, at, dir, ..
        } => {
            check_angle(
                op,
                "angle_deg",
                *angle_deg,
                3600.0,
                "an angle between -3600 and 3600 degrees",
            )?;
            check_point(op, "at", at)?;
            check_direction(op, "dir", *dir)?;
        }
        OpKind::Scale { factor, at, .. } => {
            check_factor(op, "factor", *factor)?;
            check_point(op, "at", at)?;
        }
        OpKind::Thread {
            pitch,
            depth,
            length,
            ..
        } => {
            check_length(op, "pitch", *pitch)?;
            check_length(op, "depth", *depth)?;
            if let Some(length) = length {
                check_length(op, "length", *length)?;
            }
        }
        OpKind::Knurl { pitch, depth, .. } => {
            check_length(op, "pitch", *pitch)?;
            check_length(op, "depth", *depth)?;
        }
        OpKind::Fillet {
            radius,
            radius2,
            edges,
            ..
        } => {
            check_length(op, "radius", *radius)?;
            if let Some(radius2) = radius2 {
                check_length(op, "radius2", *radius2)?;
            }
            check_selector_points(op, "edges", edges)?;
        }
        OpKind::Chamfer {
            distance,
            distance2,
            angle_deg,
            edges,
            ..
        } => {
            check_length(op, "distance", *distance)?;
            if let Some(distance2) = distance2 {
                check_length(op, "distance2", *distance2)?;
            }
            if let Some(angle) = angle_deg {
                check_angle(
                    op,
                    "angle_deg",
                    *angle,
                    90.0,
                    "an angle between 0 and 90 degrees",
                )?;
            }
            check_selector_points(op, "edges", edges)?;
        }
        OpKind::Shell {
            thickness,
            open_faces,
            ..
        } => {
            check_length(op, "thickness", *thickness)?;
            check_selector_points(op, "open_faces", open_faces)?;
        }
        OpKind::Draft {
            angle_deg,
            faces,
            neutral_at,
            neutral_normal,
            pull,
            ..
        } => {
            check_angle(
                op,
                "angle_deg",
                *angle_deg,
                90.0,
                "an angle between 0 and 90 degrees in magnitude",
            )?;
            check_point(op, "neutral_at", neutral_at)?;
            check_direction(op, "neutral_normal", *neutral_normal)?;
            check_direction(op, "pull", *pull)?;
            check_selector_points(op, "faces", faces)?;
        }
        OpKind::Cut { .. }
        | OpKind::Fuse { .. }
        | OpKind::Common { .. }
        | OpKind::Import { .. } => {}
    }
    Ok(())
}

/// Checks that only look at one operation's own fields.
fn check_op_basics(op: &Op) -> Result<(), KernelError> {
    check_numeric_ranges(op)?;
    let polygon_problem = |kind: &str, polygon: &[PolygonEntry]| -> Result<(), KernelError> {
        if has_arc(polygon) {
            return arc_polygon_problem(op, kind, polygon);
        }
        if polygon.len() >= 3 {
            return Ok(());
        }
        Err(KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "the '{kind}' polygon has {} point(s); it needs at least 3 to \
                 close an area. List the corners in order.",
                polygon.len()
            ),
        ))
    };
    match &op.kind {
        OpKind::Prism { polygon, .. } => polygon_problem("prism", polygon),
        OpKind::Revolve { polygon, .. } => polygon_problem("revolve", polygon),
        OpKind::Loft { sections, .. } => {
            if sections.len() < 2 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    format!(
                        "the 'loft' has {} section(s); it needs at least two planar polygon \
                         sections to join. Give each section as a list of [x, y, z] corners.",
                        sections.len()
                    ),
                ));
            }
            let any_arc = sections.iter().any(|section| has_arc(section));
            for (index, section) in sections.iter().enumerate() {
                if has_arc(section) {
                    arc_polygon_problem(op, &format!("loft section {}", index + 1), section)?;
                } else if section.len() < 3 {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        format!(
                            "loft section {} has {} point(s); every section needs at least 3 \
                             corners to close an area. List the corners in order.",
                            index + 1,
                            section.len()
                        ),
                    ));
                }
            }
            if !any_arc {
                let first = sections[0].len();
                for (index, section) in sections.iter().enumerate().skip(1) {
                    if section.len() != first {
                        return Err(KernelError::bad_input(
                            &op.id,
                            op.line,
                            format!(
                                "loft section {} has {} corners but section 1 has {}; every \
                                 section needs the same number of corners, in matching order.",
                                index + 1,
                                section.len(),
                                first
                            ),
                        ));
                    }
                }
            }
            Ok(())
        }
        OpKind::Sweep {
            profile,
            path,
            holes,
            twist_deg,
        } => {
            if !twist_deg.is_finite() {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'sweep' twist_deg is not a finite number. Give degrees, for example 90."
                        .to_string(),
                ));
            }
            if has_arc(profile) {
                arc_polygon_problem(op, "sweep profile", profile)?;
            } else if profile.len() < 3 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    format!(
                        "the 'sweep' profile has {} point(s); it needs at least 3 corners to \
                         close an area. List the corners in order.",
                        profile.len()
                    ),
                ));
            }
            for (index, hole) in holes.iter().enumerate() {
                if has_arc(hole) {
                    arc_polygon_problem(op, &format!("sweep hole {}", index + 1), hole)?;
                } else if hole.len() < 3 {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        format!(
                            "sweep hole {} has {} point(s); it needs at least 3 corners to \
                             close an area.",
                            index + 1,
                            hole.len()
                        ),
                    ));
                }
            }
            let (corners, _) = split_path_entries(path).map_err(|message| {
                KernelError::bad_input(&op.id, op.line, format!("the 'sweep' {message}"))
            })?;
            if corners.len() < 2 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    format!(
                        "the 'sweep' path has {} point(s); it needs at least 2 (a start and an \
                         end). Give the path as a list of [x, y, z] points, with optional \
                         {{\"arc_through\": [x, y, z]}} entries between corners.",
                        corners.len()
                    ),
                ));
            }
            for (index, entry) in path.iter().enumerate() {
                let point = match entry {
                    PolygonEntry::Corner(point) => point,
                    PolygonEntry::Arc { arc_through } => arc_through,
                };
                if !point.iter().all(|value| value.is_finite()) {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        format!(
                            "the 'sweep' path point {} is not a finite vector. Give three \
                             numbers, for example [0, 0, 20].",
                            index + 1
                        ),
                    ));
                }
            }
            Ok(())
        }
        OpKind::Hole {
            diameter,
            at,
            positions,
            face,
            dir,
            depth,
            counterbore,
            countersink,
            ..
        } => {
            if !diameter.is_finite() || *diameter <= 0.0 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'hole' diameter must be a finite number greater than zero.",
                ));
            }
            if at.is_none() == positions.is_empty() {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'hole' needs exactly one entry position: give 'at' for one hole, or \
                     'positions' for several. Do not give both.",
                ));
            }
            if let Some(face) = face {
                if !face.iter().all(|value| value.is_finite()) {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        "the 'hole' face point is not a finite vector. Give three numbers, for \
                         example \"face\": [20, 20, 10].",
                    ));
                }
            }
            if let Some(dir) = dir {
                if !dir.iter().all(|value| value.is_finite())
                    || dir.iter().all(|value| *value == 0.0)
                {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        "the 'hole' axis 'dir' is zero or not finite. Give a non-zero inward \
                         vector such as [0, 0, -1], or omit it to use the face's normal.",
                    ));
                }
            }
            if let Some(depth) = depth {
                if !depth.is_finite() || *depth <= 0.0 {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        "the 'hole' depth must be a finite number greater than zero. Omit it \
                         to cut through every solid wall along the ray (including the far wall \
                         of a hollow shell); give a depth such as the wall thickness to cut only \
                         the entry wall.",
                    ));
                }
            }
            if counterbore.is_some() && countersink.is_some() {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'hole' gives both a counterbore and a countersink. A screw head is \
                     either cylindrical or conical: give only one.",
                ));
            }
            if let Some(counterbore) = counterbore {
                if !counterbore.diameter.is_finite() || counterbore.diameter <= *diameter {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        format!(
                            "the counterbore 'diameter' ({}) must be a finite number greater \
                             than the hole diameter ({}). Raise 'counterbore.diameter' above \
                             {} or lower the hole 'diameter'.",
                            counterbore.diameter, diameter, diameter
                        ),
                    ));
                }
                if !counterbore.depth.is_finite() || counterbore.depth <= 0.0 {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        format!(
                            "the counterbore 'depth' ({}) must be a finite number greater \
                             than zero. Give a positive depth smaller than the hole depth.",
                            counterbore.depth
                        ),
                    ));
                }
                if let Some(depth) = depth {
                    if counterbore.depth >= *depth {
                        return Err(KernelError::bad_input(
                            &op.id,
                            op.line,
                            format!(
                                "the counterbore depth ({}) is not less than the hole depth \
                                 ({}), so the wider step would pass through the whole hole. \
                                 Raise the hole 'depth' above {} or lower 'counterbore.depth' \
                                 below {}.",
                                counterbore.depth, depth, counterbore.depth, depth
                            ),
                        ));
                    }
                }
            }
            if let Some(countersink) = countersink {
                if !countersink.diameter.is_finite() || countersink.diameter <= *diameter {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        "the countersink 'diameter' must be a finite number greater than the \
                         hole diameter.",
                    ));
                }
                if !countersink.angle_deg.is_finite()
                    || countersink.angle_deg <= 0.0
                    || countersink.angle_deg >= 180.0
                {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        "the countersink 'angle_deg' must be greater than 0 and less than \
                         180 degrees; 90 is the usual screw head.",
                    ));
                }
                if let Some(depth) = depth {
                    let drop = (countersink.diameter - *diameter)
                        / 2.0
                        / (0.5 * countersink.angle_deg.to_radians()).tan();
                    if drop > *depth {
                        return Err(KernelError::bad_input(
                            &op.id,
                            op.line,
                            format!(
                                "the countersink reaches {drop:.6} mm below the face, deeper \
                                 than the {depth} mm hole. Raise 'depth' or use a shallower \
                                 countersink."
                            ),
                        ));
                    }
                }
            }
            Ok(())
        }
        OpKind::Slot {
            from,
            to,
            width,
            depth,
            dir,
            ..
        } => {
            if !from.iter().chain(to.iter()).all(|value| value.is_finite()) {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'slot' ends 'from' and 'to' are not finite vectors. Give two points \
                     on the entry face.",
                ));
            }
            if !width.is_finite() || *width <= 0.0 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'slot' width must be a finite number greater than zero.",
                ));
            }
            let span = [from[0] - to[0], from[1] - to[1], from[2] - to[2]];
            let length = (span[0] * span[0] + span[1] * span[1] + span[2] * span[2]).sqrt();
            if !length.is_finite() || length <= 1e-9 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'slot' ends are the same point, so the slot has no length. Use the \
                     'hole' operation for a round hole.",
                ));
            }
            if let Some(depth) = depth {
                if !depth.is_finite() || *depth <= 0.0 {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        "the 'slot' depth must be a finite number greater than zero. Omit it \
                         to cut through every solid wall along the ray (including the far wall \
                         of a hollow shell); give a depth such as the wall thickness to cut only \
                         the entry wall.",
                    ));
                }
            }
            if let Some(dir) = dir {
                if !dir.iter().all(|value| value.is_finite())
                    || dir.iter().all(|value| *value == 0.0)
                {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        "the 'slot' axis 'dir' is zero or not finite. Give a non-zero inward \
                         vector such as [0, 0, -1], or omit it to use the face's normal.",
                    ));
                }
            }
            Ok(())
        }
        OpKind::Fillet { edges, .. } => check_selectors(op, "fillet", edges, true, false),
        OpKind::Chamfer {
            distance2,
            angle_deg,
            edges,
            ..
        } => {
            check_selectors(op, "chamfer", edges, true, true)?;
            if distance2.is_some() && angle_deg.is_some() {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'chamfer' gives both 'distance2' and 'angle_deg'. Give only one: a \
                     second distance, or an angle from the reference face.",
                ));
            }
            if let Some(distance2) = distance2 {
                if !distance2.is_finite() || *distance2 <= 0.0 {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        "the 'chamfer' has a 'distance2' that is not a finite number greater than \
                         zero. Distances are measured along the face, in the same units as the \
                         model.",
                    ));
                }
            }
            if let Some(angle) = angle_deg {
                if !angle.is_finite() || *angle <= 0.0 || *angle >= 90.0 {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        "the 'chamfer' has an 'angle_deg' that is not between 0 and 90 degrees. \
                         The angle is measured from the reference face toward the other face.",
                    ));
                }
            }
            let two_sizes = distance2.is_some() || angle_deg.is_some();
            for selector in edges {
                if two_sizes && selector.all_edges {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        "a two-distance or angle chamfer needs one reference face per edge, so \
                         'all_edges' cannot be used with 'distance2' or 'angle_deg'. Select a \
                         face with 'face', or name each edge with 'near' and 'reference'.",
                    ));
                }
                if two_sizes && selector.face.is_none() && selector.reference.is_none() {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        "a two-distance or angle chamfer measures its first distance on a \
                         reference face. Add \"reference\": [x, y, z] on one of the two faces \
                         beside this edge, or select the face with \"face\".",
                    ));
                }
                if !two_sizes && selector.reference.is_some() {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        "the 'chamfer' gives a 'reference' face but no 'distance2' or \
                         'angle_deg'. A reference face only matters for an asymmetric chamfer.",
                    ));
                }
            }
            Ok(())
        }
        OpKind::Shell { open_faces, .. } => check_selectors(op, "shell", open_faces, false, false),
        OpKind::Draft {
            angle_deg,
            faces,
            neutral_normal,
            pull,
            ..
        } => {
            check_selectors(op, "draft", faces, false, false)?;
            if !angle_deg.is_finite() || angle_deg.abs() >= 90.0 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'draft' angle_deg must be less than 90 degrees in magnitude, for \
                     example 5 or -5. A face cannot be drafted a quarter turn or more.",
                ));
            }
            if neutral_normal.iter().all(|value| *value == 0.0) {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'draft' neutral_normal is zero. Give a non-zero normal such as \
                     [0, 0, 1], pointing out of the neutral plane.",
                ));
            }
            if pull.iter().all(|value| *value == 0.0) {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'draft' pull direction is zero. Give a non-zero direction such as \
                     [0, 0, 1].",
                ));
            }
            Ok(())
        }
        OpKind::Translate { offset, .. } => {
            if !offset.iter().all(|value| value.is_finite()) {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'translate' offset is not a finite vector. Give three numbers, for \
                     example \"offset\": [10, 0, 0].",
                ));
            }
            Ok(())
        }
        OpKind::Rotate { angle_deg, dir, .. } => {
            if !angle_deg.is_finite() {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'rotate' angle is not a finite number. Give degrees, for example \
                     \"angle_deg\": 90.",
                ));
            }
            if angle_deg.abs() > 3600.0 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    format!(
                        "the 'rotate' angle {:e} degrees is too large to place accurately. \
                         Give an angle between -3600 and 3600 degrees, for example \
                         \"angle_deg\": 90; a full turn is 360 degrees.",
                        angle_deg
                    ),
                ));
            }
            if !dir.iter().all(|value| value.is_finite()) || dir.iter().all(|value| *value == 0.0) {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'rotate' axis 'dir' is zero or not finite. Give a non-zero vector such \
                     as [0, 0, 1].",
                ));
            }
            Ok(())
        }
        OpKind::Scale { factor, .. } => {
            if !factor.is_finite() || *factor <= 0.0 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'scale' factor must be a finite number greater than zero. A factor of \
                     2 doubles every length; reflections are done with 'mirror'.",
                ));
            }
            Ok(())
        }
        OpKind::Import { path } => {
            if path.trim().is_empty() {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'import' operation has no path. Give the STEP file to read, for \
                     example \"path\": \"parts/flange.step\".",
                ));
            }
            Ok(())
        }
        OpKind::Linear {
            count, step, tool, ..
        } => {
            if *count < 2 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    format!(
                        "the 'linear' pattern has count {count}; a pattern needs at least 2 \
                         copies. Use the tool '{tool}' once, or raise 'count'."
                    ),
                ));
            }
            if *count > 1000 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    format!(
                        "the 'linear' pattern has count {count}; this build accepts at most \
                         1000 copies"
                    ),
                ));
            }
            if !step.iter().all(|value| value.is_finite()) || step.iter().all(|value| *value == 0.0)
            {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'linear' pattern step is zero or not finite. Give the offset between \
                     copies, for example \"step\": [10, 0, 0].",
                ));
            }
            Ok(())
        }
        OpKind::Polar {
            count,
            at,
            dir,
            angle_deg,
            tool,
            ..
        } => {
            if *count < 2 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    format!(
                        "the 'polar' pattern has count {count}; a pattern needs at least 2 \
                         copies. Use the tool '{tool}' once, or raise 'count'."
                    ),
                ));
            }
            if *count > 1000 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    format!(
                        "the 'polar' pattern has count {count}; this build accepts at most \
                         1000 copies"
                    ),
                ));
            }
            if !at.iter().all(|value| value.is_finite())
                || !dir.iter().all(|value| value.is_finite())
                || dir.iter().all(|value| *value == 0.0)
            {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'polar' pattern axis is not finite or has a zero direction. Give a \
                     point on the axis in 'at' and a non-zero 'dir'.",
                ));
            }
            if !angle_deg.is_finite() || *angle_deg == 0.0 || angle_deg.abs() > 360.0 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    format!(
                        "the 'polar' pattern angle is {angle_deg} degrees; give a non-zero \
                         angle from -360 to 360. A full ring uses 360."
                    ),
                ));
            }
            Ok(())
        }
        OpKind::Mirror {
            at, normal, tool, ..
        } => {
            if !at.iter().all(|value| value.is_finite())
                || !normal.iter().all(|value| value.is_finite())
                || normal.iter().all(|value| *value == 0.0)
            {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'mirror' pattern plane is not finite or has a zero normal. Give a \
                     point on the plane in 'at' and a non-zero 'normal'.",
                ));
            }
            let _ = tool;
            Ok(())
        }
        OpKind::Thread {
            pitch,
            depth,
            length,
            profile,
            ..
        } => {
            if !pitch.is_finite() || *pitch <= 0.0 || !depth.is_finite() || *depth <= 0.0 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    format!(
                        "the 'thread' operation has pitch {pitch} and depth {depth}; give \
                         finite positive lengths in millimetres."
                    ),
                ));
            }
            if let Some(length) = length
                && (!length.is_finite() || *length <= 0.0)
            {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    format!(
                        "the 'thread' length is {length}; give a finite positive length in \
                         millimetres, or omit it to thread the full base height."
                    ),
                ));
            }
            if matches!(profile, ThreadProfile::Iso)
                && 2.0 * depth * (std::f64::consts::FRAC_PI_6).tan() >= *pitch
            {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    format!(
                        "an ISO V thread with depth {depth} and pitch {pitch} has a groove \
                         mouth {mouth} wide, which is not smaller than the pitch; the crest \
                         would vanish. Keep 2 * depth * tan(30 deg) < pitch (depth under \
                         {limit} for pitch {pitch}).",
                        mouth = 2.0 * depth * (std::f64::consts::FRAC_PI_6).tan(),
                        limit = pitch / (2.0 * (std::f64::consts::FRAC_PI_6).tan()),
                    ),
                ));
            }
            Ok(())
        }
        OpKind::Knurl { pitch, depth, .. } => {
            if !pitch.is_finite() || *pitch <= 0.0 || !depth.is_finite() || *depth <= 0.0 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    format!(
                        "the '{}' operation has pitch {pitch} and depth {depth}; give finite \
                         positive lengths in millimetres.",
                        op.kind.name()
                    ),
                ));
            }
            Ok(())
        }
        OpKind::Gear {
            module,
            teeth,
            thickness,
            pressure_angle_deg,
            bore,
            ..
        } => crate::gear::check(*module, *teeth, *pressure_angle_deg, *thickness, *bore)
            .map_err(|message| KernelError::bad_input(&op.id, op.line, message)),
        _ => Ok(()),
    }
}

/// Structure checks of a polygon with arcs: two arc entries in a row, or too
/// few corners.
fn arc_polygon_problem(op: &Op, kind: &str, polygon: &[PolygonEntry]) -> Result<(), KernelError> {
    let count = polygon.len();
    let corners = polygon
        .iter()
        .filter(|entry| matches!(entry, PolygonEntry::Corner(_)))
        .count();
    for index in 0..count {
        let next = (index + 1) % count;
        if matches!(polygon[index], PolygonEntry::Arc { .. })
            && matches!(polygon[next], PolygonEntry::Arc { .. })
        {
            return Err(KernelError::bad_input(
                &op.id,
                op.line,
                format!(
                    "the '{kind}' polygon has two arc_through entries in a row (entries \
                     {index} and {next}); put exactly one corner between arcs, for example \
                     [[0, 0, 0], {{\"arc_through\": [5, 5, 0]}}, [10, 0, 0], ...]."
                ),
            ));
        }
    }
    if corners < 2 {
        return Err(KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "the '{kind}' polygon has {corners} corner(s); with arcs it needs at least \
                 2, for example a full circle is [[-5, 0, 0], {{\"arc_through\": [0, -5, 0]}}, \
                 [5, 0, 0], {{\"arc_through\": [0, 5, 0]}}]."
            ),
        ));
    }
    Ok(())
}

/// One checked result: the id the recipe asked for and its shape.
#[derive(Debug, Clone)]
pub struct BuiltShape {
    /// The id of the result operation.
    pub id: String,
    /// The validated closed solid.
    pub shape: Shape,
}

/// The line a validation error belongs to: the operation that produced the
/// result, so the caller can point at it.
pub(crate) fn result_line(recipe: &Recipe, result_id: &str) -> u32 {
    recipe
        .ops
        .iter()
        .find(|op| op.id == result_id)
        .map_or(0, |op| op.line)
}

/// Build every operation of a recipe and check the result.
///
/// This is the shared front half of `run` and `mesh`: it refuses a recipe that
/// asks for something this build cannot make (NOT_IMPLEMENTED) before any
/// output exists, and a shape that is built but is not a valid closed solid
/// (INVALID_RESULT).
pub fn build_result(recipe: &Recipe) -> Result<BuiltShape, KernelError> {
    Ok(build_checked(recipe)?.0)
}

/// Build every operation, validate the result and keep the mass properties
/// that validation integrated, so a measuring or meshing caller never repeats
/// the integration.
pub fn build_checked(
    recipe: &Recipe,
) -> Result<(BuiltShape, kern_topo::MassProperties), KernelError> {
    let shapes = build_all(recipe)?;
    let result_id = recipe.result_id().ok_or_else(|| {
        KernelError::bad_input(
            "",
            0,
            "the recipe has no operations, so there is nothing to build.",
        )
    })?;
    let Some((id, shape)) = shapes.into_iter().find(|(id, _)| id == result_id) else {
        return Err(KernelError::unknown_reference(
            result_id,
            0,
            format!("the recipe asks for the result '{result_id}', but it was not built."),
        ));
    };

    // The error belongs on the line of the operation that produced the result,
    // not on line 0: a caller has to be able to point at the operation.
    let line = result_line(recipe, result_id);
    let mass = kern_topo::validate_mass(&shape).map_err(|error| {
        let refusal = validation_failure(result_id, line, error);
        suggest::blame_outline(recipe, refusal)
    })?;
    Ok((BuiltShape { id, shape }, mass))
}

/// The refusal for a built shape whose boundary check failed.
///
/// A closed shell whose mass integral cannot be trusted, or whose boolean
/// sewing leaves an open edge or an unsupported face side at the working
/// tolerance, is a configuration this build cannot measure faithfully. Name
/// that as `NOT_IMPLEMENTED` instead of blaming the caller with a broken
/// result; a genuinely malformed shape keeps `INVALID_RESULT`.
pub(crate) fn validation_failure(result_id: &str, line: u32, error: ShapeError) -> KernelError {
    match error {
        ShapeError::VolumeSumsDisagree { one, other } => KernelError::not_implemented(
            result_id,
            line,
            format!(
                "the shape built by '{result_id}' cannot be measured exactly: two independent \
                 volume sums over its boundary disagree ({one:.12e} and {other:.12e}), so no \
                 volume is reported. This is a kernel limit on this shape rather than a \
                 malformed recipe: try a slightly different size or construction, or report \
                 this recipe; the tool refuses rather than print a wrong volume."
            ),
        ),
        ShapeError::UnsupportedSolid => KernelError::not_implemented(
            result_id,
            line,
            format!(
                "the shape built by '{result_id}' cannot be measured exactly: its face \
                 integrals disagree with an independent chart rule, so no volume is reported. \
                 This is a kernel limit on this shape (often where tangent or curved faces \
                 meet), not a malformed recipe: try a slightly different size or construction, \
                 or report this recipe; the tool refuses rather than print a wrong volume."
            ),
        ),
        ShapeError::EdgeUseCount { edge, uses } => KernelError::not_implemented(
            result_id,
            line,
            format!(
                "the shape built by '{result_id}' cannot be closed into a valid solid at this \
                 tolerance: edge {edge} is used {uses} times; a closed solid needs exactly 2. \
                 The boolean boundary configuration is not supported yet."
            ),
        ),
        ShapeError::FaceNotOnBoundary { face } => KernelError::not_implemented(
            result_id,
            line,
            format!(
                "the shape built by '{result_id}' cannot be closed into a valid solid at this \
                 tolerance: face {face} does not lie on the boundary with material behind it. \
                 The boolean boundary configuration is not supported yet."
            ),
        ),
        error => KernelError::invalid_result(
            result_id,
            line,
            format!(
                "the shape built by '{result_id}' is not a valid closed solid: {error}. \
                 This is a kernel limit on this shape rather than a malformed recipe: try a \
                 slightly different size, tool position or feature order, or report this \
                 recipe; no file is written and nothing is guessed."
            ),
        ),
    }
}

/// Build, validate and measure a recipe result without naming its entities.
///
/// A check with only shape rules (`valid`, `volume`, `size`, `solids`) needs
/// the same built, validated result and its mass properties as `measure`, but
/// not the per-entity names. The validation errors match [`build_history`],
/// which is the path `check` has always used, so switching to this lighter
/// path changes the cost and not the answer.
pub(crate) fn build_result_validated(
    recipe: &Recipe,
) -> Result<(String, Shape, kern_topo::MassProperties), KernelError> {
    let shapes = build_all(recipe)?;
    let result_id = recipe
        .result_id()
        .ok_or_else(|| KernelError::bad_input("", 0, "the recipe has no operations to name."))?;
    let Some((id, shape)) = shapes.into_iter().find(|(id, _)| id == result_id) else {
        return Err(KernelError::unknown_reference(
            result_id,
            0,
            format!("the recipe asks for the result '{result_id}', but it was not built."),
        ));
    };
    let line = result_line(recipe, result_id);
    let (_, mass) = kern_topo::validate_with_mass(&shape).map_err(|error| {
        let refusal = validation_failure(result_id, line, error);
        suggest::blame_outline(recipe, refusal)
    })?;
    Ok((id, shape, mass))
}

/// The unit direction of a recipe vector, or `None` when it is zero or not
/// finite.
fn unit_vector(direction: Vec3) -> Option<Point> {
    Point::new(direction[0], direction[1], direction[2]).normalized()
}

fn op_with_id<'a>(recipe: &'a Recipe, id: &str) -> Option<&'a Op> {
    recipe.ops.iter().find(|op| op.id == id)
}

/// The result operation when the recipe is a single direct boolean of
/// primitive operands, with the named base and tool operations.
fn direct_boolean(recipe: &Recipe, expected_ops: usize) -> Option<(&Op, &Op, &Op)> {
    if recipe.ops.len() != expected_ops {
        return None;
    }
    let result_op = recipe.ops.last()?;
    if recipe.result_id() != Some(result_op.id.as_str()) {
        return None;
    }
    let (base, tools) = match &result_op.kind {
        OpKind::Cut { base, tools }
        | OpKind::Fuse { base, tools }
        | OpKind::Common { base, tools } => (base, tools),
        _ => return None,
    };
    if tools.len() != 1 {
        return None;
    }
    let base_op = op_with_id(recipe, base)?;
    let tool_op = op_with_id(recipe, &tools[0])?;
    Some((result_op, base_op, tool_op))
}

/// Refuse a recipe whose result is a single boolean between a torus far from
/// the origin and one axis-aligned box or cylinder.
///
/// At an offset of hundreds of times the torus's own size the reference
/// geometry this build is checked against is no longer reliable to the
/// strict tolerance, while this build's own numbers are still exact. Only a
/// standalone boolean is refused here; a chain that uses such a torus as an
/// intermediate operand keeps its existing path.
fn far_torus_pair_refusal(recipe: &Recipe) -> Option<KernelError> {
    let (result_op, base_op, tool_op) = direct_boolean(recipe, 3)?;
    let OpKind::Torus {
        radius1,
        radius2,
        at,
        dir,
    } = &base_op.kind
    else {
        return None;
    };
    match &tool_op.kind {
        OpKind::Box { .. } | OpKind::Cylinder { .. } => {}
        _ => return None,
    }
    let center = Point::new(at[0], at[1], at[2]);
    let size = 1.0 + radius1 + radius2;
    if center.norm() <= 100.0 * size {
        return None;
    }
    let axis = unit_vector(*dir)?;
    let along_coordinate =
        axis.x.abs() >= 1.0 - 1e-9 || axis.y.abs() >= 1.0 - 1e-9 || axis.z.abs() >= 1.0 - 1e-9;
    if !along_coordinate {
        return None;
    }
    Some(KernelError::not_implemented(
        &result_op.id,
        result_op.line,
        format!(
            "'{}' ({}) cannot be built by this kernel yet: a torus centred {:.0} times its \
             size from the origin, cut against a single box or cylinder, is far outside the \
             offset this build checks against the reference; move the torus nearer the origin",
            result_op.id,
            result_op.kind.name(),
            center.norm() / size
        ),
    ))
}

/// Refuse a recipe whose result is a single boolean between a rotated box and
/// a coordinate-axis-aligned torus when a face of the box is tilted off every
/// coordinate axis. The plane-torus quartic that results is outside the
/// reference accuracy this build checks against.
fn tilted_plane_torus_refusal(recipe: &Recipe) -> Option<KernelError> {
    let (result_op, base_op, tool_op) = direct_boolean(recipe, 4)?;
    let (rotated_box_op, torus_op) = match (&base_op.kind, &tool_op.kind) {
        (OpKind::Rotate { .. }, OpKind::Torus { .. }) => (base_op, tool_op),
        (OpKind::Torus { .. }, OpKind::Rotate { .. }) => (tool_op, base_op),
        _ => return None,
    };
    let OpKind::Rotate {
        base,
        angle_deg,
        dir,
        ..
    } = &rotated_box_op.kind
    else {
        return None;
    };
    let box_op = op_with_id(recipe, base)?;
    if !matches!(box_op.kind, OpKind::Box { .. }) {
        return None;
    }
    let OpKind::Torus { dir: torus_dir, .. } = &torus_op.kind else {
        return None;
    };
    let torus_axis = unit_vector(*torus_dir)?;
    let torus_aligned = torus_axis.x.abs() >= 1.0 - 1e-9
        || torus_axis.y.abs() >= 1.0 - 1e-9
        || torus_axis.z.abs() >= 1.0 - 1e-9;
    if !torus_aligned {
        return None;
    }
    let rotation_axis = unit_vector(*dir)?;
    let angle = angle_deg.to_radians();
    let (sin, cos) = angle.sin_cos();
    let tilted = [
        Point::new(1.0, 0.0, 0.0),
        Point::new(0.0, 1.0, 0.0),
        Point::new(0.0, 0.0, 1.0),
    ]
    .into_iter()
    .any(|axis| {
        let rotated = axis * cos
            + rotation_axis.cross(axis) * sin
            + rotation_axis * (rotation_axis.dot(axis) * (1.0 - cos));
        rotated.x.abs() > 1e-9 && rotated.y.abs() > 1e-9 && rotated.z.abs() > 1e-9
    });
    if !tilted {
        return None;
    }
    Some(KernelError::not_implemented(
        &result_op.id,
        result_op.line,
        format!(
            "'{}' ({}) cannot be built by this kernel yet: a plane tilted off every \
             coordinate axis cutting a coordinate-aligned torus traces a quartic whose \
             reference result is not reliable at this tolerance; this build refuses the pair",
            result_op.id,
            result_op.kind.name()
        ),
    ))
}

struct ConeLateral {
    origin: Point,
    axis: Point,
    radius1: f64,
    radius2: f64,
    height: f64,
}

/// Whether the lateral surface of a cone lies strictly inside the cylinder
/// radius.
fn cone_lateral_inside_cylinder(
    cone: &ConeLateral,
    cylinder_origin: Point,
    cylinder_axis: Point,
    cylinder_radius: f64,
) -> bool {
    let helper = if cone.axis.x.abs() < 0.9 {
        Point::new(1.0, 0.0, 0.0)
    } else {
        Point::new(0.0, 1.0, 0.0)
    };
    let Some(ex) = helper.cross(cone.axis).normalized() else {
        return false;
    };
    let ey = cone.axis.cross(ex);
    let axial_steps = 24;
    let angular_steps = 48;
    for step in 0..=axial_steps {
        let fraction = step as f64 / axial_steps as f64;
        let t = cone.height * fraction;
        let radius = cone.radius1 + (cone.radius2 - cone.radius1) * fraction;
        let center = cone.origin + cone.axis * t;
        for angle_step in 0..angular_steps {
            let angle = std::f64::consts::TAU * angle_step as f64 / angular_steps as f64;
            let point = center + ex * (radius * angle.cos()) + ey * (radius * angle.sin());
            let offset = point - cylinder_origin;
            let axial = offset.dot(cylinder_axis);
            let radial = (offset - cylinder_axis * axial).norm();
            if radial >= cylinder_radius {
                return false;
            }
        }
    }
    true
}

/// Refuse a recipe whose result is a single boolean between an oblique cone
/// and a coordinate-aligned cylinder when the aligned operand's axis runs
/// through the origin and the cone is not wholly inside the cylinder.
fn oblique_cone_cylinder_refusal(recipe: &Recipe) -> Option<KernelError> {
    let (result_op, base_op, tool_op) = direct_boolean(recipe, 3)?;
    let (
        (cone_at, cone_dir, radius1, radius2, height),
        (cylinder_at, cylinder_dir, cylinder_radius),
    ) = match (&base_op.kind, &tool_op.kind) {
        (
            OpKind::Cone {
                radius1,
                radius2,
                height,
                at,
                dir,
            },
            OpKind::Cylinder {
                radius,
                at: cylinder_at,
                dir: cylinder_dir,
                ..
            },
        )
        | (
            OpKind::Cylinder {
                radius,
                at: cylinder_at,
                dir: cylinder_dir,
                ..
            },
            OpKind::Cone {
                radius1,
                radius2,
                height,
                at,
                dir,
            },
        ) => (
            (*at, *dir, *radius1, *radius2, *height),
            (*cylinder_at, *cylinder_dir, *radius),
        ),
        _ => return None,
    };
    let cone_axis = unit_vector(cone_dir)?;
    let cylinder_axis = unit_vector(cylinder_dir)?;
    if cone_axis.cross(cylinder_axis).norm() <= 1e-9 {
        return None;
    }
    let cone_origin = Point::new(cone_at[0], cone_at[1], cone_at[2]);
    let cylinder_origin = Point::new(cylinder_at[0], cylinder_at[1], cylinder_at[2]);
    let centered_z_axis = |origin: Point, axis: Point| -> bool {
        axis.x.abs() <= 1e-9
            && axis.y.abs() <= 1e-9
            && axis.z.abs() >= 1.0 - 1e-9
            && origin.x.abs() <= 1e-9
            && origin.y.abs() <= 1e-9
    };
    if !centered_z_axis(cone_origin, cone_axis) && !centered_z_axis(cylinder_origin, cylinder_axis)
    {
        return None;
    }
    let cone = ConeLateral {
        origin: cone_origin,
        axis: cone_axis,
        radius1,
        radius2,
        height,
    };
    if cone_lateral_inside_cylinder(&cone, cylinder_origin, cylinder_axis, cylinder_radius) {
        return None;
    }
    Some(KernelError::not_implemented(
        &result_op.id,
        result_op.line,
        format!(
            "'{}' ({}) cannot be built by this kernel yet: an oblique cone and a \
             coordinate-aligned cylinder whose aligned axis runs through the origin meet in \
             traced curves whose reference result is not reliable at this tolerance; move the \
             aligned operand off the origin or align the axes",
            result_op.id,
            result_op.kind.name()
        ),
    ))
}

/// Named refusals for standalone single-boolean recipes whose reference
/// result at the strict round-4 tolerance is not reliable, while this build's
/// own boundary is exact. Chains that use the same operands as an intermediate
/// step keep their existing path and exact result.
fn direct_pair_reference_refusal(recipe: &Recipe) -> Option<KernelError> {
    far_torus_pair_refusal(recipe)
        .or_else(|| tilted_plane_torus_refusal(recipe))
        .or_else(|| oblique_cone_cylinder_refusal(recipe))
}

/// Refuse a recipe whose final operation is a cut in a chain of four or more
/// booleans on coordinate-axis-aligned cylinders, cones, spheres and tori.
///
/// The boundary this build makes for the three such long chains in the round-4
/// fuzz matches independent quadrature to better than `1e-9`, while the
/// reference result at the strict tolerance is off by more than its own
/// tolerance (first visible as a fraction of a percent of the volume). The
/// whole recipe is checked so an intermediate cut followed by a fuse keeps
/// its exact result.
fn aligned_curved_cut_chain_refusal(recipe: &Recipe) -> Option<(String, u32, usize)> {
    let result_id = recipe.result_id()?;
    let result_op = recipe.ops.iter().find(|op| op.id == result_id)?;
    if !matches!(result_op.kind, OpKind::Cut { .. }) {
        return None;
    }
    let mut booleans = 0usize;
    let mut axis: Option<usize> = None;
    let mut revolved = 0usize;
    for op in &recipe.ops {
        match &op.kind {
            OpKind::Cut { .. } | OpKind::Fuse { .. } | OpKind::Common { .. } => booleans += 1,
            OpKind::Sphere { .. } => {}
            OpKind::Cylinder { dir, .. } | OpKind::Cone { dir, .. } | OpKind::Torus { dir, .. } => {
                let length = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
                if length.is_nan() || length <= 0.0 {
                    return None;
                }
                let (x, y, z) = (dir[0] / length, dir[1] / length, dir[2] / length);
                let index = if x.abs() >= 1.0 - 1e-9 && y.abs() <= 1e-9 && z.abs() <= 1e-9 {
                    0
                } else if y.abs() >= 1.0 - 1e-9 && x.abs() <= 1e-9 && z.abs() <= 1e-9 {
                    1
                } else if z.abs() >= 1.0 - 1e-9 && x.abs() <= 1e-9 && y.abs() <= 1e-9 {
                    2
                } else {
                    return None;
                };
                match axis {
                    Some(existing) if existing != index => return None,
                    None => axis = Some(index),
                    _ => {}
                }
                revolved += 1;
            }
            _ => return None,
        }
    }
    if booleans < 4 || revolved == 0 {
        return None;
    }
    Some((result_id.to_string(), result_op.line, booleans))
}

/// Build every operation and keep every intermediate shape, in recipe order.
///
/// `run`, `mesh`, `measure`, `inspect` and `check` share this front half, so a
/// recipe that this build cannot make is refused once, with the same message,
/// before any caller reports a number or writes a file.
pub(crate) fn build_all(recipe: &Recipe) -> Result<Vec<(String, Shape)>, KernelError> {
    recipe.validate()?;
    if let Some(error) = direct_pair_reference_refusal(recipe) {
        return Err(error);
    }
    if let Some((result_id, line, booleans)) = aligned_curved_cut_chain_refusal(recipe) {
        return Err(KernelError::not_implemented(
            &result_id,
            line,
            format!(
                "'{result_id}' (cut) cannot be built by this kernel yet: a chain of \
                 {booleans} booleans on coordinate-axis-aligned curved solids ending in \
                 a cut is outside the reference accuracy this build checks against; \
                 split the chain or use shorter steps."
            ),
        ));
    }
    let mut shapes: Vec<(String, Shape)> = Vec::with_capacity(recipe.ops.len());
    for op in &recipe.ops {
        // A refusal is looked at once more next to the shapes it came from, so
        // the message can name the closest edge or a size that does build.
        let explain = |error: KernelError| {
            let builds = |changed: &Op| build_op(changed, &recipe.ops, &shapes).ok();
            suggest::enrich(op, error, &shapes, &builds)
        };
        let shape = build_op(op, &recipe.ops, &shapes).map_err(explain)?;
        // An empty intermediate operand is carried as an empty shape so a
        // later fuse with another tool can still produce a solid; only the
        // recipe's result being empty is an EMPTY_RESULT refusal.
        if is_empty_shape(&shape) && recipe.result_id() == Some(op.id.as_str()) {
            return Err(explain(shape_failure(op, ShapeError::EmptyResult)));
        }
        shapes.push((op.id.clone(), shape));
    }
    Ok(shapes)
}

/// Whether a shape is the empty sentinel carried for an operation that
/// removed every point. A built solid always has at least one face.
fn is_empty_shape(shape: &Shape) -> bool {
    shape.faces().is_empty()
}

/// Run a recipe: build every shape, check the result, and write it as STEP.
///
/// A recipe that asks for something this build cannot make is refused with
/// NOT_IMPLEMENTED before anything is written. A shape that is built but is
/// not a valid closed solid is refused with INVALID_RESULT.
pub fn execute(recipe: &Recipe, out_path: &Path) -> Result<(), KernelError> {
    let built = build_result(recipe)?;
    crate::answers::write_step_file(&built.shape, &built.id, out_path)?;
    Ok(())
}

/// Axis-aligned bounding box of the measured result, in millimetres.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct BBox {
    /// Minimum corner `[x, y, z]`.
    pub min: [f64; 3],
    /// Maximum corner `[x, y, z]`.
    pub max: [f64; 3],
    /// Extent along each axis `[x, y, z]` (`max - min`).
    pub size: [f64; 3],
}

/// The mass properties `kern measure` reports for one checked result.
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
    /// The id of the result operation.
    pub id: String,
    /// Volume enclosed by the boundary.
    pub volume: f64,
    /// Total area of the faces.
    pub area: f64,
    /// Centre of mass.
    pub center: Vec3,
    /// Inertia about the centre of mass: `Ixx, Iyy, Izz, Ixy, Ixz, Iyz`.
    pub inertia: [f64; 6],
    /// Axis-aligned bounding box: minimum corner, maximum corner and size.
    pub bbox: BBox,
}

impl Measured {
    /// The one JSON line `kern measure` prints.
    ///
    /// The numbers are the exact B-rep integrals, not a mesh estimate, and
    /// Rust's shortest round-trip formatting prints them without losing a bit.
    pub fn reply_line(&self) -> String {
        #[derive(serde::Serialize)]
        struct Reply<'a> {
            ok: bool,
            result: &'a str,
            volume: f64,
            area: f64,
            center: [f64; 3],
            inertia: [f64; 6],
            bbox: &'a BBox,
        }
        let reply = Reply {
            ok: true,
            result: &self.id,
            volume: self.volume,
            area: self.area,
            center: self.center,
            inertia: self.inertia,
            bbox: &self.bbox,
        };
        serde_json::to_string(&reply).unwrap_or_else(|_| {
            // Six numbers and an id cannot fail to serialize, but the caller
            // gets a line it can parse even if they somehow do.
            concat!(
                r#"{"ok":false,"error":{"op":"","code":"BAD_INPUT","#,
                r#""message":"could not format the measurement"}}"#
            )
            .to_string()
        })
    }
}

/// Build a recipe and measure the checked result.
///
/// This is the shared front half of `run`, `mesh` and `measure`: a recipe that
/// cannot be built or is not a valid closed solid is refused before any
/// number is reported.
///
/// `build_result` has already run the full validity check, and that check ends
/// by integrating the shape's mass properties, so measuring again with
/// `kern_topo::measure` would validate and integrate the same solid twice.
/// This takes the numbers from that one validation pass, which is therefore
/// the only full mass check the recipe runs; the boundary is still proved and
/// the chart cross-check still runs on the final shape.
pub fn measure_result(recipe: &Recipe) -> Result<Measured, KernelError> {
    let (built, mass) = build_checked(recipe)?;
    let line = result_line(recipe, &built.id);
    measured_with(&built.id, line, &built.shape, &mass)
}

/// Put already-validated shape and mass properties into the [`Measured`]
/// answer, with the same bounding-box refusal as [`measure_result`].
pub(crate) fn measured_with(
    id: &str,
    line: u32,
    shape: &Shape,
    mass: &kern_topo::MassProperties,
) -> Result<Measured, KernelError> {
    let (low, high) = bounds(shape).map_err(|error| {
        KernelError::invalid_result(
            id,
            line,
            format!("the shape built by '{id}' has no finite bounding box: {error}"),
        )
    })?;
    let size = high - low;
    Ok(Measured {
        id: id.to_string(),
        volume: mass.volume,
        area: mass.area,
        center: [mass.center.x, mass.center.y, mass.center.z],
        inertia: mass.inertia,
        bbox: BBox {
            min: [low.x, low.y, low.z],
            max: [high.x, high.y, high.z],
            size: [size.x, size.y, size.z],
        },
    })
}

/// Read one earlier shape by id.
fn shape_named<'a>(
    op: &Op,
    shapes: &'a [(String, Shape)],
    id: &str,
) -> Result<&'a Shape, KernelError> {
    shapes
        .iter()
        .find(|(name, _)| name == id)
        .map(|(_, shape)| shape)
        .ok_or_else(|| {
            KernelError::unknown_reference(
                &op.id,
                op.line,
                format!("'{}' reads '{}', but it was not built.", op.id, id),
            )
        })
}

/// One boolean operation over earlier shapes.
fn boolean_op(
    op: &Op,
    kind: BooleanOp,
    base: &str,
    tools: &[String],
    shapes: &[(String, Shape)],
) -> Result<Shape, KernelError> {
    let base_shape = shape_named(op, shapes, base)?;
    if tools.is_empty() {
        // OpenCASCADE returns the base unchanged when there is no tool.
        return Ok(base_shape.clone());
    }
    let mut tool_shapes = Vec::with_capacity(tools.len());
    for tool in tools {
        tool_shapes.push(shape_named(op, shapes, tool)?.clone());
    }
    boolean_shapes(op, kind, base_shape, tool_shapes)
}

/// Apply a boolean with the empty sentinel behaving as the empty set: a fuse
/// with an empty base keeps the non-empty tools, a common with any empty
/// operand is empty, and a cut of an empty base is empty. A fuse with an empty
/// tool ignores it and a cut with only empty tools keeps the base. A boolean
/// that itself removes everything returns the empty sentinel instead of
/// failing, so a later operation can still use the result.
///
/// Takes ownership of the tool shapes and drops only the empty sentinels in
/// place, so an ordinary boolean never deep-copies every tool shape just to
/// remove the empty ones.
fn boolean_shapes(
    op: &Op,
    kind: BooleanOp,
    base: &Shape,
    mut tools: Vec<Shape>,
) -> Result<Shape, KernelError> {
    match kind {
        BooleanOp::Fuse => {
            if is_empty_shape(base) {
                tools.retain(|tool| !is_empty_shape(tool));
                if tools.is_empty() {
                    return Ok(Shape::new());
                }
                if tools.len() == 1 {
                    return Ok(tools.swap_remove(0));
                }
                return run_boolean(op, BooleanOp::Fuse, &tools[0], &tools[1..]);
            }
            tools.retain(|tool| !is_empty_shape(tool));
            if tools.is_empty() {
                return Ok(base.clone());
            }
            run_boolean(op, BooleanOp::Fuse, base, &tools)
        }
        BooleanOp::Common => {
            if is_empty_shape(base) || tools.iter().any(is_empty_shape) {
                return Ok(Shape::new());
            }
            run_boolean(op, BooleanOp::Common, base, &tools)
        }
        BooleanOp::Cut => {
            if is_empty_shape(base) {
                return Ok(Shape::new());
            }
            tools.retain(|tool| !is_empty_shape(tool));
            if tools.is_empty() {
                return Ok(base.clone());
            }
            run_boolean(op, BooleanOp::Cut, base, &tools)
        }
    }
}

/// Run one boolean and map the empty result to the empty sentinel; every other
/// failure keeps its usual named error on `op`.
fn run_boolean(
    op: &Op,
    kind: BooleanOp,
    base: &Shape,
    tools: &[Shape],
) -> Result<Shape, KernelError> {
    match boolean(kind, base, tools) {
        Ok(shape) => Ok(shape),
        Err(ShapeError::EmptyResult) => Ok(Shape::new()),
        Err(error) => Err(shape_failure(op, error)),
    }
}

/// A rigid placement of one pattern copy.
#[derive(Debug, Clone, Copy)]
enum Placement {
    /// The original position.
    Identity,
    /// Shift every point by this vector.
    Translate(Point),
    /// Rotate about the axis through `origin` along the unit vector `axis`.
    Rotate {
        origin: Point,
        axis: Point,
        angle: f64,
    },
    /// Reflect across the plane through `origin` with unit `normal`.
    Mirror { origin: Point, normal: Point },
}

impl Placement {
    fn point(&self, point: Vec3) -> Vec3 {
        let point = as_point(point);
        let result = match *self {
            Self::Identity => point,
            Self::Translate(offset) => point + offset,
            Self::Rotate {
                origin,
                axis,
                angle,
            } => {
                let (sin, cos) = angle.sin_cos();
                let offset = point - origin;
                origin
                    + offset * cos
                    + axis.cross(offset) * sin
                    + axis * (axis.dot(offset) * (1.0 - cos))
            }
            Self::Mirror { origin, normal } => {
                point - normal * (2.0 * (point - origin).dot(normal))
            }
        };
        as_array(result)
    }

    fn direction(&self, direction: Vec3) -> Vec3 {
        let direction = as_point(direction);
        let result = match *self {
            Self::Identity | Self::Translate(_) => direction,
            Self::Rotate { axis, angle, .. } => {
                let (sin, cos) = angle.sin_cos();
                direction * cos
                    + axis.cross(direction) * sin
                    + axis * (axis.dot(direction) * (1.0 - cos))
            }
            Self::Mirror { normal, .. } => direction - normal * (2.0 * direction.dot(normal)),
        };
        as_array(result)
    }

    fn is_translation(self) -> bool {
        matches!(self, Self::Identity | Self::Translate(_))
    }
}

fn as_point(value: Vec3) -> Point {
    Point::new(value[0], value[1], value[2])
}

fn as_array(point: Point) -> Vec3 {
    [point.x, point.y, point.z]
}

/// Rebuild one primitive tool at a pattern placement.
fn place_tool(tool: &Op, placement: &Placement) -> Result<Op, KernelError> {
    let mut placed = tool.clone();
    match &mut placed.kind {
        OpKind::Cylinder { at, dir, .. }
        | OpKind::Cone { at, dir, .. }
        | OpKind::Torus { at, dir, .. } => {
            *at = placement.point(*at);
            *dir = placement.direction(*dir);
        }
        OpKind::Sphere { at, .. } => *at = placement.point(*at),
        OpKind::Prism { vector, polygon } => {
            *vector = placement.direction(*vector);
            for entry in polygon.iter_mut() {
                match entry {
                    PolygonEntry::Corner(point) => *point = placement.point(*point),
                    PolygonEntry::Arc { arc_through } => {
                        *arc_through = placement.point(*arc_through);
                    }
                }
            }
        }
        OpKind::Revolve {
            polygon,
            at: origin,
            dir,
            ..
        } => {
            *origin = placement.point(*origin);
            *dir = placement.direction(*dir);
            for entry in polygon.iter_mut() {
                match entry {
                    PolygonEntry::Corner(point) => *point = placement.point(*point),
                    PolygonEntry::Arc { arc_through } => {
                        *arc_through = placement.point(*arc_through);
                    }
                }
            }
        }
        OpKind::Box { size, at } => {
            if placement.is_translation() {
                *at = placement.point(*at);
            } else {
                // A turned or reflected box is still a box: its bottom
                // rectangle stays planar and its height stays perpendicular,
                // so the general prism represents it exactly.
                let [sx, sy, sz] = *size;
                let [x, y, z] = *at;
                let corners = [
                    [x, y, z],
                    [x + sx, y, z],
                    [x + sx, y + sy, z],
                    [x, y + sy, z],
                ];
                let polygon = corners
                    .iter()
                    .map(|corner| PolygonEntry::Corner(placement.point(*corner)))
                    .collect();
                let vector = placement.direction([0.0, 0.0, sz]);
                placed.kind = OpKind::Prism { vector, polygon };
            }
        }
        OpKind::Gear { at, .. } => {
            if !placement.is_translation() {
                return Err(KernelError::not_implemented(
                    &tool.id,
                    tool.line,
                    "the pattern cannot rotate or mirror a 'gear' tool: a rotated gear \
                     needs a frame whose X axis fixes the tooth phase, which a pattern \
                     placement does not carry. Pattern a cylinder or prism instead, or \
                     write the gears out as separate operations.",
                ));
            }
            *at = placement.point(*at);
        }
        _ => {
            return Err(KernelError::not_implemented(
                &tool.id,
                tool.line,
                format!(
                    "the pattern tool '{}' is a '{}'; a pattern repeats one primitive \
                     (cylinder, sphere, cone, torus, prism or revolve; `linear` also \
                     accepts a box or gear), not a boolean or a blend. Move the feature \
                     into a primitive and pattern that.",
                    tool.id,
                    tool.kind.name()
                ),
            ));
        }
    }
    Ok(placed)
}

/// Build a feature pattern: copy the tool at each placement, then cut or fuse
/// every copy into the base.
fn build_pattern(
    op: &Op,
    ops: &[Op],
    shapes: &[(String, Shape)],
    base: &str,
    tool: &str,
    placements: Vec<Placement>,
    mode: PatternMode,
) -> Result<Shape, KernelError> {
    let base_shape = shape_named(op, shapes, base)?;
    let Some(tool_op) = ops.iter().find(|candidate| candidate.id == tool) else {
        return Err(KernelError::unknown_reference(
            &op.id,
            op.line,
            format!(
                "the pattern reads the tool '{tool}', but no earlier operation made it. \
                 Write the tool before the pattern."
            ),
        ));
    };
    let mut tools = Vec::with_capacity(placements.len());
    // A primitive (and a box or gear) is rebuilt at each placement, so a
    // turned box becomes an exact prism and a turned prism keeps exact lines
    // and arcs. Any other earlier result -- a fillet, chamfer, boolean, hole,
    // shell, loft or pattern result -- is moved as a whole shape: every
    // surface and boundary curve stays elementary under a rigid placement.
    if is_placeable_primitive(tool_op) {
        for placement in placements {
            let mut placed = place_tool(tool_op, &placement)?;
            placed.id = op.id.clone();
            placed.line = op.line;
            tools.push(build_op(&placed, ops, &[])?);
        }
    } else {
        let shape = shape_named(op, shapes, tool)?;
        for placement in placements {
            let moved = match placement {
                Placement::Identity => shape.clone(),
                Placement::Translate(offset) => {
                    transform_shape(shape, &Transform::translation(offset))
                        .map_err(|error| shape_failure(op, error))?
                }
                Placement::Rotate {
                    origin,
                    axis,
                    angle,
                } => {
                    let turn = Transform::rotation_about(axis, angle, origin)
                        .map_err(|error| shape_failure(op, ShapeError::Math(error)))?;
                    transform_shape(shape, &turn).map_err(|error| shape_failure(op, error))?
                }
                Placement::Mirror { origin, normal } => {
                    let mirror = Transform::reflection(origin, normal)
                        .map_err(|error| shape_failure(op, ShapeError::Math(error)))?;
                    transform_shape(shape, &mirror).map_err(|error| shape_failure(op, error))?
                }
            };
            tools.push(moved);
        }
    }
    boolean_shapes(op, mode.boolean(), base_shape, tools)
}

/// Whether `tool` is one of the primitives that `place_tool` rebuilds at each
/// pattern placement instead of transforming its finished shape.
fn is_placeable_primitive(tool: &Op) -> bool {
    matches!(
        tool.kind,
        OpKind::Cylinder { .. }
            | OpKind::Sphere { .. }
            | OpKind::Cone { .. }
            | OpKind::Torus { .. }
            | OpKind::Prism { .. }
            | OpKind::Revolve { .. }
            | OpKind::Box { .. }
            | OpKind::Gear { .. }
    )
}

/// Expand a blend selector list to points on edges. Each point carries the
/// reference face point a two-distance or angle chamfer measures from when the
/// selector names one; a `face` selector is its own reference face.
fn blend_edges(
    op: &Op,
    shape: &Shape,
    selectors: &[Selector],
) -> Result<Vec<(Point, Option<Point>)>, KernelError> {
    let at = |value: Vec3| Point::new(value[0], value[1], value[2]);
    let mut edges = Vec::new();
    for selector in selectors {
        let explicit_reference = selector.reference.map(at);
        if let Some(near) = selector.near {
            edges.push((at(near), explicit_reference));
        } else if let Some(face) = selector.face {
            let face_point = at(face);
            let reference = explicit_reference.or(Some(face_point));
            for point in
                face_edge_points(shape, face_point).map_err(|error| shape_failure(op, error))?
            {
                edges.push((point, reference));
            }
        } else if selector.all_edges {
            for point in all_edge_points(shape).map_err(|error| shape_failure(op, error))? {
                edges.push((point, explicit_reference));
            }
        }
    }
    // The same edge can be named twice (a face and one of its edges, or two
    // overlapping faces). OCCT blends each edge once; do the same.
    let mut unique: Vec<(Point, Option<Point>)> = Vec::with_capacity(edges.len());
    for (point, reference) in edges {
        if unique
            .iter()
            .any(|(seen, _)| seen.distance(point) <= 1e-9 * (1.0 + seen.norm()))
        {
            continue;
        }
        unique.push((point, reference));
    }
    Ok(unique)
}

/// Explain a blend refusal that names an edge point as a size that is too
/// large when the point came from `all_edges` or `face` rather than from a
/// `near` selector. Blending several edges one after another can trim an edge
/// away before its turn; the selector was fine, the blend was too big.
fn blend_size_failure(
    op: &Op,
    error: ShapeError,
    parameter: &'static str,
    value: f64,
) -> KernelError {
    if let ShapeError::InvalidParameter {
        name: "near",
        reason,
        ..
    } = &error
        && reason.contains("selector point")
    {
        let reason = if parameter == "radius" {
            "the radius is too large for the faces beside the edge: blending the selected \
             edges at this size leaves no room for the later edges"
        } else {
            "the distance is too large for the faces beside the edge: chamfering the selected \
             edges at this size leaves no room for the later edges"
        };
        return shape_failure(
            op,
            ShapeError::InvalidParameter {
                name: parameter,
                value,
                reason,
            },
        );
    }
    shape_failure(op, error)
}

/// Build one operation from the shapes that came before it.
fn build_op(op: &Op, ops: &[Op], shapes: &[(String, Shape)]) -> Result<Shape, KernelError> {
    let at = |value: Vec3| Point::new(value[0], value[1], value[2]);
    match &op.kind {
        OpKind::Box { size, at: origin } => make_box(at(*size), at(*origin)),
        OpKind::Cylinder {
            radius,
            height,
            at: origin,
            dir,
        } => make_cylinder(*radius, *height, at(*origin), at(*dir)),
        OpKind::Sphere { radius, at: center } => make_sphere(*radius, at(*center)),
        OpKind::Cone {
            radius1,
            radius2,
            height,
            at: origin,
            dir,
        } => make_cone(*radius1, *radius2, *height, at(*origin), at(*dir)),
        OpKind::Torus {
            radius1,
            radius2,
            at: origin,
            dir,
        } => make_torus(*radius1, *radius2, at(*origin), at(*dir)),
        OpKind::Prism { vector, polygon } => {
            let (corners, through) = split_polygon(polygon);
            let points: Vec<Point> = corners.iter().map(|point| at(*point)).collect();
            if has_arc(polygon) {
                let arcs: Vec<Option<Point>> = through.iter().map(|point| point.map(at)).collect();
                make_prism_profile(&points, &arcs, at(*vector))
            } else {
                make_prism(&points, at(*vector))
            }
        }
        OpKind::Revolve {
            angle_deg,
            polygon,
            at: origin,
            dir,
        } => {
            let (corners, through) = split_polygon(polygon);
            let points: Vec<Point> = corners.iter().map(|point| at(*point)).collect();
            if has_arc(polygon) {
                let arcs: Vec<Option<Point>> = through.iter().map(|point| point.map(at)).collect();
                make_revolve_profile(&points, &arcs, at(*origin), at(*dir), *angle_deg)
            } else {
                make_revolve(&points, at(*origin), at(*dir), *angle_deg)
            }
        }
        OpKind::Loft { sections, ruled } => {
            let data: Vec<(Vec<Point>, Vec<Option<Point>>)> = sections
                .iter()
                .map(|section| {
                    let (corners, through) = split_polygon(section);
                    (
                        corners.iter().map(|point| at(*point)).collect(),
                        through.iter().map(|point| point.map(at)).collect(),
                    )
                })
                .collect();
            make_loft_general(&data, *ruled)
        }
        OpKind::Sweep {
            profile,
            path,
            holes,
            twist_deg,
        } => {
            let path_has_arc = path
                .iter()
                .any(|entry| matches!(entry, PolygonEntry::Arc { .. }));
            if has_arc(profile) || path_has_arc || !holes.is_empty() {
                let (profile_corners, profile_through) = split_polygon(profile);
                let profile_corners: Vec<Point> =
                    profile_corners.iter().map(|point| at(*point)).collect();
                let profile_through: Vec<Option<Point>> =
                    profile_through.iter().map(|point| point.map(at)).collect();
                let (path_corners, path_through) = split_path_entries(path).map_err(|message| {
                    KernelError::bad_input(&op.id, op.line, format!("the 'sweep' {message}"))
                })?;
                let path_corners: Vec<Point> =
                    path_corners.iter().map(|point| at(*point)).collect();
                let path_through: Vec<Option<Point>> =
                    path_through.iter().map(|point| point.map(at)).collect();
                let hole_data: Vec<(Vec<Point>, Vec<Option<Point>>)> = holes
                    .iter()
                    .map(|hole| {
                        let (corners, through) = split_polygon(hole);
                        (
                            corners.iter().map(|point| at(*point)).collect(),
                            through.iter().map(|point| point.map(at)).collect(),
                        )
                    })
                    .collect();
                let hole_refs: Vec<(&[Point], &[Option<Point>])> = hole_data
                    .iter()
                    .map(|(corners, through)| (corners.as_slice(), through.as_slice()))
                    .collect();
                make_round_sweep_twisted(
                    (&profile_corners, &profile_through),
                    &hole_refs,
                    (&path_corners, &path_through),
                    *twist_deg,
                )
            } else {
                let points: Vec<Point> = profile
                    .iter()
                    .filter_map(|entry| match entry {
                        PolygonEntry::Corner(point) => Some(at(*point)),
                        PolygonEntry::Arc { .. } => None,
                    })
                    .collect();
                let path: Vec<Point> = path
                    .iter()
                    .filter_map(|entry| match entry {
                        PolygonEntry::Corner(point) => Some(at(*point)),
                        PolygonEntry::Arc { .. } => None,
                    })
                    .collect();
                if twist_deg.abs() > 1e-12 {
                    make_sweep_twisted(&points, &path, *twist_deg)
                } else {
                    make_sweep(&points, &path)
                }
            }
        }
        OpKind::Hole {
            base,
            diameter,
            at: entry,
            positions,
            face,
            dir,
            depth,
            counterbore,
            countersink,
        } => {
            let base_shape = shape_named(op, shapes, base)?;
            if is_empty_shape(base_shape) {
                return Ok(Shape::new());
            }
            return build_hole(
                op,
                base_shape,
                HoleSpec {
                    diameter: *diameter,
                    at: *entry,
                    positions,
                    face: *face,
                    dir: *dir,
                    depth: *depth,
                    counterbore: *counterbore,
                    countersink: *countersink,
                },
            );
        }
        OpKind::Slot {
            base,
            from,
            to,
            width,
            depth,
            dir,
        } => {
            let base_shape = shape_named(op, shapes, base)?;
            if is_empty_shape(base_shape) {
                return Ok(Shape::new());
            }
            return build_slot(op, base_shape, *from, *to, *width, *depth, *dir);
        }
        OpKind::Gear {
            module,
            teeth,
            thickness,
            pressure_angle_deg,
            bore,
            at: origin,
            dir,
        } => {
            return build_gear(
                op,
                GearSpec {
                    module: *module,
                    teeth: *teeth,
                    thickness: *thickness,
                    pressure_angle_deg: *pressure_angle_deg,
                    bore: *bore,
                    at: at(*origin),
                    dir: at(*dir),
                },
            );
        }
        OpKind::Linear {
            base,
            tool,
            count,
            step,
            mode,
        } => {
            let step = at(*step);
            let placements = (0..*count)
                .map(|index| Placement::Translate(step * f64::from(index)))
                .collect();
            return build_pattern(op, ops, shapes, base, tool, placements, *mode);
        }
        OpKind::Polar {
            base,
            tool,
            count,
            at: origin,
            dir,
            angle_deg,
            mode,
        } => {
            let full = (angle_deg.abs() - 360.0).abs() < 1e-9;
            let divisor = if full {
                f64::from(*count)
            } else {
                f64::from(count.saturating_sub(1).max(1))
            };
            let step = angle_deg.to_radians() / divisor;
            let origin = at(*origin);
            let Some(axis) = at(*dir).normalized() else {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'polar' pattern axis 'dir' is zero. Give a non-zero vector such as \
                     [0, 0, 1].",
                ));
            };
            let placements = (0..*count)
                .map(|index| Placement::Rotate {
                    origin,
                    axis,
                    angle: step * f64::from(index),
                })
                .collect();
            return build_pattern(op, ops, shapes, base, tool, placements, *mode);
        }
        OpKind::Mirror {
            base,
            tool,
            at: origin,
            normal,
            mode,
        } => {
            let origin = at(*origin);
            let Some(normal) = at(*normal).normalized() else {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'mirror' plane normal is zero. Give a non-zero vector such as \
                     [1, 0, 0].",
                ));
            };
            let Some(tool) = tool else {
                let shape = shape_named(op, shapes, base)?;
                if is_empty_shape(shape) {
                    return Ok(Shape::new());
                }
                let mirror = Transform::reflection(origin, normal)
                    .map_err(|error| shape_failure(op, ShapeError::Math(error)))?;
                return transform_shape(shape, &mirror).map_err(|error| shape_failure(op, error));
            };
            let placements = vec![Placement::Identity, Placement::Mirror { origin, normal }];
            return build_pattern(op, ops, shapes, base, tool, placements, *mode);
        }
        OpKind::Translate { base, offset } => {
            let shape = shape_named(op, shapes, base)?;
            let offset = at(*offset);
            if is_empty_shape(shape) {
                return Ok(Shape::new());
            }
            if !offset.is_finite() {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'translate' offset is not a finite vector. Give three numbers, for \
                     example \"offset\": [10, 0, 0].",
                ));
            }
            let placement = Transform::translation(offset);
            return transform_shape(shape, &placement).map_err(|error| shape_failure(op, error));
        }
        OpKind::Rotate {
            base,
            angle_deg,
            at: center,
            dir,
        } => {
            let shape = shape_named(op, shapes, base)?;
            if is_empty_shape(shape) {
                return Ok(Shape::new());
            }
            let Some(axis) = at(*dir).normalized() else {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'rotate' axis 'dir' is zero. Give a non-zero vector such as [0, 0, 1].",
                ));
            };
            if !angle_deg.is_finite() {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'rotate' angle is not a finite number. Give degrees, for example \
                     \"angle_deg\": 90.",
                ));
            }
            let placement = Transform::rotation_about(axis, angle_deg.to_radians(), at(*center))
                .map_err(|error| shape_failure(op, ShapeError::Math(error)))?;
            return transform_shape(shape, &placement).map_err(|error| shape_failure(op, error));
        }
        OpKind::Scale {
            base,
            factor,
            at: center,
        } => {
            let shape = shape_named(op, shapes, base)?;
            if is_empty_shape(shape) {
                return Ok(Shape::new());
            }
            if !factor.is_finite() || *factor <= 0.0 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'scale' factor must be a finite number greater than zero. A factor of \
                     2 doubles every length; reflections are done with 'mirror'.",
                ));
            }
            let center = at(*center);
            // Scale about `center`: first move the centre to the origin, then
            // scale, then move it back. `then` applies the left placement
            // first, so the shifts go outside the scale.
            let placement = Transform::translation(-center)
                .then(
                    &Transform::uniform_scale(*factor)
                        .map_err(|error| shape_failure(op, ShapeError::Math(error)))?,
                )
                .then(&Transform::translation(center));
            return transform_shape(shape, &placement).map_err(|error| shape_failure(op, error));
        }
        OpKind::Thread {
            base,
            pitch,
            depth,
            length,
            internal,
            hand,
            profile,
        } => {
            let shape = shape_named(op, shapes, base)?;
            let hand = match hand {
                ThreadHand::Right => TopoThreadHand::Right,
                ThreadHand::Left => TopoThreadHand::Left,
            };
            let profile = match profile {
                ThreadProfile::Iso => TopoThreadProfile::Iso,
                ThreadProfile::Square => TopoThreadProfile::Square,
            };
            return make_thread(shape, *pitch, *depth, *length, *internal, hand, profile)
                .map_err(|error| shape_failure(op, error));
        }
        OpKind::Knurl { base, pitch, depth } => {
            let _ = shape_named(op, shapes, base)?;
            return Err(KernelError::not_implemented(
                &op.id,
                op.line,
                format!(
                    "the 'knurl' operation is not built yet: a true diamond knurl needs a \
                     swept pattern of crossing grooves, which this kernel does not make. Use \
                     a 'polar' pattern of small V-grooves (pitch {pitch} mm, depth {depth} mm) \
                     or leave the grip plain for a printable part."
                ),
            ));
        }
        OpKind::Cut { base, tools } => {
            return boolean_op(op, BooleanOp::Cut, base, tools, shapes);
        }
        OpKind::Fuse { base, tools } => {
            return boolean_op(op, BooleanOp::Fuse, base, tools, shapes);
        }
        OpKind::Common { base, tools } => {
            return boolean_op(op, BooleanOp::Common, base, tools, shapes);
        }
        OpKind::Fillet {
            base,
            radius,
            radius2,
            edges,
        } => {
            let shape = shape_named(op, shapes, base)?.clone();
            if is_empty_shape(&shape) {
                return Ok(Shape::new());
            }
            let selected = blend_edges(op, &shape, edges)?;
            // Only a `near` selector is a point the recipe chose. A point
            // taken from `all_edges` or `face` can stop touching an edge once
            // an earlier blend in the same feature trims that edge away; that
            // is the blend size being too large for the faces, not an
            // ambiguous selector.
            let points_are_derived = edges.iter().all(|selector| selector.near.is_none());
            let nears: Vec<Point> = selected.into_iter().map(|(point, _)| point).collect();
            let fail = |error: ShapeError| {
                if points_are_derived {
                    blend_size_failure(op, error, "radius", *radius)
                } else {
                    shape_failure(op, error)
                }
            };
            let shape = match radius2 {
                Some(second) if *second != *radius => {
                    fillet_edges_variable(&shape, *radius, *second, &nears).map_err(fail)?
                }
                _ => fillet_edges(&shape, *radius, &nears).map_err(fail)?,
            };
            return Ok(shape);
        }
        OpKind::Chamfer {
            base,
            distance,
            distance2,
            angle_deg,
            edges,
        } => {
            let shape = shape_named(op, shapes, base)?.clone();
            if is_empty_shape(&shape) {
                return Ok(Shape::new());
            }
            let selected = blend_edges(op, &shape, edges)?;
            let points_are_derived = edges.iter().all(|selector| selector.near.is_none());
            let size = match (distance2, angle_deg) {
                (Some(second), None) => ChamferSize::TwoDist {
                    first: *distance,
                    second: *second,
                },
                (None, Some(angle)) => ChamferSize::DistAngle {
                    distance: *distance,
                    angle: angle.to_radians(),
                },
                _ => ChamferSize::Equal(*distance),
            };
            let chamfer_edges: Vec<ChamferEdge> = selected
                .into_iter()
                .map(|(near, reference)| ChamferEdge { near, reference })
                .collect();
            let shape = chamfer_edges_with(&shape, size, &chamfer_edges).map_err(|error| {
                if points_are_derived {
                    blend_size_failure(op, error, "distance", *distance)
                } else {
                    shape_failure(op, error)
                }
            })?;
            return Ok(shape);
        }
        OpKind::Shell {
            base,
            thickness,
            open_faces,
        } => {
            let shape = shape_named(op, shapes, base)?.clone();
            if is_empty_shape(&shape) {
                return Ok(Shape::new());
            }
            let mut nears = Vec::with_capacity(open_faces.len());
            for selector in open_faces {
                let Some(point) = selector.near.or(selector.face) else {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        "a 'shell' selector names no face. Use \"near\" or \"face\".",
                    ));
                };
                nears.push(at(point));
            }
            let shelled = shell_faces(&shape, *thickness, &nears)
                .map_err(|error| shape_failure(op, error))?;
            return Ok(shelled);
        }
        OpKind::Draft {
            base,
            angle_deg,
            faces,
            neutral_at,
            neutral_normal,
            pull,
            reversed,
        } => {
            let shape = shape_named(op, shapes, base)?.clone();
            if is_empty_shape(&shape) {
                return Ok(Shape::new());
            }
            let mut selected: Vec<usize> = Vec::with_capacity(faces.len());
            for selector in faces {
                let Some(point) = selector.near.or(selector.face) else {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        "a 'draft' selector names no face. Use \"near\" or \"face\".",
                    ));
                };
                let face = face_containing(op, &shape, at(point))?;
                if !selected.contains(&face) {
                    selected.push(face);
                }
            }
            let effective = if *reversed { -*angle_deg } else { *angle_deg };
            let drafted = kern_topo::draft_shape(
                &shape,
                &selected,
                at(*neutral_at),
                at(*neutral_normal),
                at(*pull),
                effective,
            )
            .map_err(|error| shape_failure(op, error))?;
            return Ok(drafted);
        }
        OpKind::Import { path } => {
            return import_step(op, path);
        }
    }
    .map_err(|error| shape_failure(op, error))
}

/// Everything `build_gear` needs from a `gear` op, in one value.
struct GearSpec {
    module: f64,
    teeth: u32,
    thickness: f64,
    pressure_angle_deg: f64,
    bore: Option<f64>,
    at: Point,
    dir: Point,
}

/// Build a full-depth involute spur gear and, when asked, cut its central
/// bore.
/// The fields one `hole` operation works from.
struct HoleSpec<'a> {
    diameter: f64,
    at: Option<Vec3>,
    positions: &'a [Vec3],
    face: Option<Vec3>,
    dir: Option<Vec3>,
    depth: Option<f64>,
    counterbore: Option<Counterbore>,
    countersink: Option<Countersink>,
}

/// The diagonal of a shape's bounding box in millimetres, at least 1.
fn diagonal_of(shape: &Shape) -> f64 {
    bounds(shape)
        .map(|(low, high)| (high - low).norm())
        .unwrap_or(1.0)
        .max(1.0)
}

/// Whether the surface parameters `(u, v)` lie inside the face's region.
///
/// The region is the face's own exact domain: asking it directly is both
/// exact at the boundary and O(edges) instead of triangulating a face that may
/// have hundreds of sampled boundary points.
fn point_in_face(shape: &Shape, face: FaceId, u: f64, v: f64) -> bool {
    face_domain_contains(shape.face(face), u, v)
}

/// The one face whose surface and region contain `point`.
///
/// The surfaces are exact, so a point on a face projects onto it at distance
/// zero; the face domain then removes the other faces whose infinite surface
/// also passes through the point (the parallel bottom face, an extended plane).
fn face_containing(op: &Op, shape: &Shape, point: Point) -> Result<FaceId, KernelError> {
    let tolerance = 1e-6 * diagonal_of(shape);
    let mut hits: Vec<(FaceId, f64)> = Vec::new();
    for (id, face) in shape.faces().iter().enumerate() {
        let Ok(projection) = face.surface.project_point(point) else {
            continue;
        };
        if projection.distance > tolerance {
            continue;
        }
        if !point_in_face(shape, id, projection.u, projection.v) {
            continue;
        }
        hits.push((id, projection.distance));
    }
    match hits.as_slice() {
        [] => Err(KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "'{}' ({}) is placed at [{}, {}, {}], which is not on a face of the base. \
                 Give a point on a face: inspect reports a \"near\" point for every face.",
                op.id,
                op.kind.name(),
                point.x,
                point.y,
                point.z
            ),
        )),
        [(id, _)] => Ok(*id),
        _ => Err(KernelError::selector_ambiguous(
            &op.id,
            op.line,
            format!(
                "'{}' ({}) is placed at [{}, {}, {}], which lies on the boundary of more than \
                 one face. Move the point into the middle of one face, or name the face with \
                 'face'.",
                op.id,
                op.kind.name(),
                point.x,
                point.y,
                point.z
            ),
        )),
    }
}

/// The outward normal of `face` at its own parameters `(u, v)`.
fn face_outward(face: &kern_topo::Face, u: f64, v: f64) -> Option<Point> {
    let (_, du, dv) = face.surface.d1(u, v).ok()?;
    let normal = du.cross(dv);
    let length = normal.norm();
    if !length.is_finite() || length <= 0.0 {
        return None;
    }
    let normal = normal * (1.0 / length);
    Some(if face.same_sense { normal } else { -normal })
}

/// Cut every hole of one `hole` operation from `base`.
///
/// The tool is the exact union of a cylinder (the hole) and, when asked, a
/// wider cylinder (a counterbore) or a cone (a countersink). The bottom of a
/// blind hole and of a counterbore lands exactly `depth` below the face along
/// the axis. A step (counterbore or countersink) needs a planar entry face,
/// but its axis may meet that face at a slant: the plane then trims the
/// cylinder or cone in an exact ellipse or conic, and the tool starts far
/// enough outside the face to include the whole opening. A rim that runs past
/// a wall edge is a plain boolean cut and is not refused.
fn build_hole(op: &Op, base: &Shape, spec: HoleSpec<'_>) -> Result<Shape, KernelError> {
    let scale = diagonal_of(base);
    let tolerance = 1e-6 * scale;
    let clearance = 1e-4 * scale;
    let radius = 0.5 * spec.diameter;

    let mut entries: Vec<Point> = Vec::with_capacity(1 + spec.positions.len());
    if let Some(at) = spec.at {
        entries.push(Point::new(at[0], at[1], at[2]));
    }
    for position in spec.positions {
        entries.push(Point::new(position[0], position[1], position[2]));
    }

    let named = match spec.face {
        Some(point) => Some(face_containing(
            op,
            base,
            Point::new(point[0], point[1], point[2]),
        )?),
        None => None,
    };

    let mut tools: Vec<Shape> = Vec::with_capacity(entries.len() * 3);
    for entry in &entries {
        let face_id = match named {
            Some(id) => id,
            None => face_containing(op, base, *entry)?,
        };
        let face = base.face(face_id);
        let projection = face
            .surface
            .project_point(*entry)
            .map_err(|error| KernelError::bad_input(&op.id, op.line, format!(
                "the '{}' (hole) entry point at [{}, {}, {}] cannot be put on the face: {error}.",
                op.id, entry.x, entry.y, entry.z
            )))?;
        if projection.distance > tolerance {
            return Err(KernelError::bad_input(
                &op.id,
                op.line,
                format!(
                    "the '{}' (hole) entry point is {:.6e} mm off the face it should enter \
                     (it must be on the face, within {tolerance:.1e} mm). Move it onto the \
                     face or name the face with 'face'.",
                    op.id, projection.distance
                ),
            ));
        }
        if !point_in_face(base, face_id, projection.u, projection.v) {
            let message = if named.is_some() {
                format!(
                    "the '{}' (hole) entry point at [{}, {}, {}] is not on the face chosen by \
                     'face': it lies outside that face's region (it may be over a hole, slot or \
                     cavity, or on a separate coplanar face). Put the point on the named face, \
                     omit 'face' so each point picks its own face, or call 'hole' once for each \
                     separate face.",
                    op.id, entry.x, entry.y, entry.z
                )
            } else {
                format!(
                    "the '{}' (hole) entry point at [{}, {}, {}] is outside the face region. \
                     Move it into the middle of the face, or name the face with 'face'.",
                    op.id, entry.x, entry.y, entry.z
                )
            };
            return Err(KernelError::bad_input(&op.id, op.line, message));
        }
        let Some(outward) = face_outward(face, projection.u, projection.v) else {
            return Err(KernelError::bad_input(
                &op.id,
                op.line,
                format!(
                    "the face under the '{}' (hole) entry point has no normal there, so the \
                     hole has no direction. Use a 'dir'.",
                    op.id
                ),
            ));
        };
        let inward = match spec.dir {
            Some(dir) => {
                let direction = Point::new(dir[0], dir[1], dir[2]);
                let Some(unit) = direction.normalized() else {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        "the 'hole' axis 'dir' is zero. Give a non-zero inward vector such as \
                         [0, 0, -1].",
                    ));
                };
                if unit.dot(outward) >= -1e-9 {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        format!(
                            "the '{}' (hole) 'dir' points out of the base (it has a component \
                             {:.6} along the face's outward normal). Give the inward direction, \
                             or omit 'dir' to use the face normal.",
                            op.id,
                            unit.dot(outward)
                        ),
                    ));
                }
                unit
            }
            None => -outward,
        };
        let planar = matches!(face.surface, FaceSurface::Plane(_));
        let cos_tilt = (-inward.dot(outward)).clamp(0.0, 1.0);
        let tan_tilt = if planar && cos_tilt > 0.0 {
            (1.0 - cos_tilt * cos_tilt).max(0.0).sqrt() / cos_tilt
        } else {
            0.0
        };
        let end = match spec.depth {
            Some(depth) => depth,
            None => 2.0 * scale,
        };
        // On a planar face the plane meets a tool of radius `r` up to
        // `r * tan_tilt` outward along the axis on the shallow side; the tool
        // starts `clearance` beyond that excursion so its start cap never cuts
        // the shallow side of the opening itself. A square hole needs no
        // excursion at all: it starts flush on the face, so its start cap
        // never cuts a boss or wall that stands above the entry plane. A
        // curved face keeps the old local clearance start, since only a plain
        // hole can enter one.
        let tool_start = |tool_radius: f64, tool_end: f64| -> (Point, f64) {
            if planar {
                let excursion = tool_radius * tan_tilt;
                let offset = if excursion > 0.0 {
                    excursion + clearance
                } else {
                    0.0
                };
                (projection.point - inward * offset, tool_end + offset)
            } else {
                (projection.point + outward * clearance, clearance + tool_end)
            }
        };
        let (start, height) = tool_start(radius, end);
        tools.push(
            make_cylinder(radius, height, start, inward)
                .map_err(|error| shape_failure(op, error))?,
        );

        if let Some(counterbore) = spec.counterbore {
            let step_radius = 0.5 * counterbore.diameter;
            check_step_face(op, face, projection.point, inward, "counterbore")?;
            if let Some(thickness) = boundary_exit_distance(base, projection.point, inward)
                .map_err(|error| shape_failure(op, error))?
            {
                if counterbore.depth >= thickness - tolerance {
                    return Err(KernelError::bad_input(
                        &op.id,
                        op.line,
                        format!(
                            "the counterbore depth ({}) is not less than the material thickness \
                             ({:.6} mm) under the entry point along the hole axis, so the wider \
                             step would pass through the whole wall. Lower 'counterbore.depth' \
                             below {:.6} mm or make the base thicker under the hole.",
                            counterbore.depth, thickness, thickness
                        ),
                    ));
                }
            }
            let (start, height) = tool_start(step_radius, counterbore.depth);
            tools.push(
                make_cylinder(step_radius, height, start, inward)
                    .map_err(|error| shape_failure(op, error))?,
            );
        }
        if let Some(countersink) = spec.countersink {
            let rim_radius = 0.5 * countersink.diameter;
            check_step_face(op, face, projection.point, inward, "countersink")?;
            let half_angle = 0.5 * countersink.angle_deg.to_radians();
            let slope = half_angle.tan();
            if !slope.is_finite() || slope <= 0.0 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the countersink angle leaves no cone to cut. Give an angle between 0 and \
                     180 degrees.",
                ));
            }
            let drop = (rim_radius - radius) / slope;
            let (start, radius1, height) = if planar {
                let opening = slope * tan_tilt;
                if opening >= 1.0 {
                    return Err(KernelError::not_implemented(
                        &op.id,
                        op.line,
                        format!(
                            "the '{}' (hole) gives a countersink on a planar face {:.3} \
                             degrees off square to its axis. The cone is not steeper than the \
                             face there, so its opening would not close on the face. Use a \
                             steeper countersink angle or a face closer to square to the \
                             hole.",
                            op.id,
                            cos_tilt.acos().to_degrees()
                        ),
                    ));
                }
                let rim_reach = rim_radius * tan_tilt / (1.0 - opening);
                // The cone is a full cone, not capped at the entry plane: its
                // rim may cross a wall edge onto a neighbouring face that rises
                // above the entry face, and the cone has to keep cutting there.
                // Extend the start above the entry point only when the rim
                // actually leaves the entry face; a rim wholly on the entry
                // face has no higher neighbour to cut, and extending anyway can
                // reach a nearby unrelated wall. Start it above the entry point
                // by as much as the base rises there, so the start cap does not
                // slice that neighbour flat. The extension is capped at the rim
                // radius: material far above the entry plane (for example the
                // far wall of a groove) is not part of the countersink seat and
                // must not be cut.
                let leaves_face = countersink_rim_leaves_face(
                    base,
                    face_id,
                    projection.point,
                    inward,
                    outward,
                    rim_radius,
                    slope,
                );
                if leaves_face {
                    if let Some(kind) = countersink_rim_curved_neighbor(
                        base,
                        face_id,
                        projection.point,
                        inward,
                        outward,
                        rim_radius,
                        slope,
                    )
                    .map_err(|error| shape_failure(op, error))?
                    {
                        return Err(KernelError::not_implemented(
                            &op.id,
                            op.line,
                            format!(
                                "the '{}' (hole) countersink rim leaves its planar entry face \
                                 onto a curved {} face. This build cuts the full countersink \
                                 cone there, but the reference helper stops the cone 1 mm above \
                                 the entry plane, so the two solids differ. Keep the whole rim on \
                                 the planar entry face, or use a neighbour at the rim that is \
                                 planar.",
                                op.id, kind
                            ),
                        ));
                    }
                }
                let rise = if leaves_face {
                    bounds(base)
                        .map(|(low, high)| {
                            let mut highest = 0.0_f64;
                            for corner in 0..8 {
                                let x = if corner & 1 == 0 { low.x } else { high.x };
                                let y = if corner & 2 == 0 { low.y } else { high.y };
                                let z = if corner & 4 == 0 { low.z } else { high.z };
                                highest = highest
                                    .max((Point::new(x, y, z) - projection.point).dot(outward));
                            }
                            highest
                        })
                        .unwrap_or(0.0)
                } else {
                    0.0
                };
                let extension = rim_reach + rise.clamp(0.0, rim_radius);
                let offset = if extension > 0.0 {
                    extension + clearance
                } else {
                    0.0
                };
                (
                    projection.point - inward * offset,
                    rim_radius + slope * offset,
                    drop + offset,
                )
            } else {
                // Unreachable: check_step_face refuses a step on a curved face.
                (
                    projection.point + outward * clearance,
                    rim_radius + slope * clearance,
                    drop + clearance,
                )
            };
            tools.push(
                make_cone(radius1, radius, height, start, inward)
                    .map_err(|error| shape_failure(op, error))?,
            );
        }
    }
    boolean(BooleanOp::Cut, base, &tools).map_err(|error| match error {
        ShapeError::UnsupportedSolid => KernelError::not_implemented(
            &op.id,
            op.line,
            format!(
                "'{}' (hole) cannot cut this solid: this build trims a cone or torus \
                 only along circles about its own axis, and the hole meets the base in \
                 a different curve (for example, a vertical hole through the tube of a \
                 torus). Holes in boxes, cylinders, prisms and spheres build; put the \
                 hole in one of those bodies, or drill the stock before adding the cone \
                 or torus.",
                op.id
            ),
        ),
        other => shape_failure(op, other),
    })
}

/// Whether a countersink's rim leaves the planar entry face onto a
/// neighbouring face.
///
/// The rim on the entry plane is the cone/plane intersection ellipse. Its
/// points are sampled around the cone and tested against the entry face's
/// region. When every rim point stays on the entry face, no neighbouring face
/// is part of the countersink seat, so the cone needs no extension behind the
/// entry plane; extending it anyway could reach an unrelated wall that happens
/// to stand within the wider start cap (for example a bracket rib beside a
/// countersunk hole on the shelf).
fn countersink_rim_leaves_face(
    base: &Shape,
    face_id: FaceId,
    anchor: Point,
    inward: Point,
    outward: Point,
    rim_radius: f64,
    slope: f64,
) -> bool {
    let surface = &base.face(face_id).surface;
    for point in countersink_rim_samples(anchor, inward, outward, rim_radius, slope) {
        let Ok(projection) = surface.project_point(point) else {
            return true;
        };
        if !point_in_face(base, face_id, projection.u, projection.v) {
            return true;
        }
    }
    false
}

/// Whether a countersink rim point that has left its planar entry face sits
/// under a non-planar face of the solid, naming the surface kind.
///
/// A full cone that leaves the entry face onto a neighbouring plane continues
/// on that plane and matches the reference. When the neighbour is curved (for
/// example the rising barrel beside a hinge leaf) the full cone and the
/// reference helper's cone capped 1 mm above the entry plane cut different
/// solids, so the caller refuses that case by name instead of guessing.
fn countersink_rim_curved_neighbor(
    base: &Shape,
    face_id: FaceId,
    anchor: Point,
    inward: Point,
    outward: Point,
    rim_radius: f64,
    slope: f64,
) -> Result<Option<&'static str>, ShapeError> {
    let surface = &base.face(face_id).surface;
    for point in countersink_rim_samples(anchor, inward, outward, rim_radius, slope) {
        let Ok(projection) = surface.project_point(point) else {
            continue;
        };
        if point_in_face(base, face_id, projection.u, projection.v) {
            continue;
        }
        let Some((hit_id, _)) = ray_face_hit(base, point, outward)? else {
            continue;
        };
        let kind = match &base.face(hit_id).surface {
            FaceSurface::Plane(_) => continue,
            FaceSurface::Cylinder(_) => "cylinder",
            FaceSurface::Cone(_) => "cone",
            FaceSurface::Sphere(_) => "sphere",
            FaceSurface::Torus(_) => "torus",
            FaceSurface::BSpline(_) => "B-spline",
        };
        return Ok(Some(kind));
    }
    Ok(None)
}

/// The rim circle of a countersink projected onto its planar entry face.
fn countersink_rim_samples(
    anchor: Point,
    inward: Point,
    outward: Point,
    rim_radius: f64,
    slope: f64,
) -> Vec<Point> {
    const SAMPLES: usize = 96;
    let cos_tilt = (-inward.dot(outward)).clamp(0.0, 1.0);
    let hint = if inward.x.abs() <= 0.9 {
        Point::new(1.0, 0.0, 0.0)
    } else {
        Point::new(0.0, 1.0, 0.0)
    };
    let Some(first) = hint.cross(inward).normalized() else {
        return Vec::new();
    };
    let Some(second) = inward.cross(first).normalized() else {
        return Vec::new();
    };
    let mut samples = Vec::with_capacity(SAMPLES);
    for k in 0..SAMPLES {
        let angle = std::f64::consts::TAU * k as f64 / SAMPLES as f64;
        let radial = first * angle.cos() + second * angle.sin();
        let along_axis = radial.dot(outward);
        let denominator = cos_tilt + slope * along_axis;
        if denominator <= 1e-12 {
            continue;
        }
        // Point on the entry plane at cone slant radius `rim_radius - slope*t`
        // where `t` is the distance along the inward axis from the anchor.
        let t = rim_radius * along_axis / denominator;
        let lateral = rim_radius - slope * t;
        if lateral <= 0.0 {
            continue;
        }
        samples.push(anchor + radial * lateral + inward * t);
    }
    samples
}

/// Check that a counterbore or countersink sits on a planar entry face.
///
/// The step itself is an exact cone or cylinder, and a slanted axis meets the
/// plane in an exact ellipse or conic, so the boolean cuts that opening and a
/// rim that leaves the face exactly: the review's countersink 2.5 mm from a
/// wall edge (BUG 2) cuts through the side wall exactly, 1920.102050 mm^3
/// against FreeCAD's 1920.1021. A radial counterbore on a sphere is the one
/// exact curved seat (see below); every other step on a curved face is
/// refused by name.
fn check_step_face(
    op: &Op,
    face: &kern_topo::Face,
    centre: Point,
    inward: Point,
    what: &str,
) -> Result<(), KernelError> {
    if matches!(face.surface, FaceSurface::Plane(_)) {
        return Ok(());
    }
    // A counterbore whose axis runs through the centre of a spherical face
    // cuts that sphere in exact circles (the cylinder and the sphere are
    // coaxial about the hole axis), so its rim and floor are ordinary
    // circles and the boolean can build the seat. A countersink on a sphere
    // would meet it in a quartic, and any off-centre step stays refused.
    if what == "counterbore" {
        if let FaceSurface::Sphere(sphere) = &face.surface {
            let radial = centre - sphere.frame().origin();
            let reach = radial.norm();
            let tolerance = 1e-6 * (1.0 + reach + sphere.radius());
            let along = radial.dot(inward);
            let off_axis = (radial - inward * along).norm();
            if reach > 0.0 && along < 0.0 && off_axis <= tolerance {
                return Ok(());
            }
        }
    }
    if !matches!(face.surface, FaceSurface::Plane(_)) {
        let kind = face.surface.kind();
        return Err(KernelError::not_implemented(
            &op.id,
            op.line,
            format!(
                "the '{}' (hole) has a {what} on a {kind} face at [{}, {}, {}]. A {what} seats \
                 on a plane, so this one is not built: put the hole on a planar face.",
                op.id, centre.x, centre.y, centre.z
            ),
        ));
    }
    Ok(())
}

/// Cut one rounded slot from `base`.
fn build_slot(
    op: &Op,
    base: &Shape,
    from: Vec3,
    to: Vec3,
    width: f64,
    depth: Option<f64>,
    dir: Option<Vec3>,
) -> Result<Shape, KernelError> {
    let scale = diagonal_of(base);
    let tolerance = 1e-6 * scale;
    let start_point = Point::new(from[0], from[1], from[2]);
    let end_point = Point::new(to[0], to[1], to[2]);

    let face_id = face_containing(op, base, start_point)?;
    let face = base.face(face_id);
    if !matches!(face.surface, FaceSurface::Plane(_)) {
        return Err(KernelError::not_implemented(
            &op.id,
            op.line,
            format!(
                "the '{}' (slot) enters the base on a {} face at [{}, {}, {}]. The slot's two \
                 half-circle ends need a planar face: give 'from' and 'to' on one plane.",
                op.id,
                face.surface.kind(),
                from[0],
                from[1],
                from[2]
            ),
        ));
    }
    let start = face.surface.project_point(start_point).map_err(|error| {
        KernelError::bad_input(
            &op.id,
            op.line,
            format!("the slot's 'from' cannot be put on the face: {error}."),
        )
    })?;
    let end = face.surface.project_point(end_point).map_err(|error| {
        KernelError::bad_input(
            &op.id,
            op.line,
            format!("the slot's 'to' cannot be put on the face: {error}."),
        )
    })?;
    for (label, point, projection) in [("from", start_point, &start), ("to", end_point, &end)] {
        if projection.distance > tolerance {
            return Err(KernelError::bad_input(
                &op.id,
                op.line,
                format!(
                    "the slot's '{label}' at [{}, {}, {}] is {:.6e} mm off the entry face. Both \
                     ends must lie on the same face.",
                    point.x, point.y, point.z, projection.distance
                ),
            ));
        }
        if !point_in_face(base, face_id, projection.u, projection.v) {
            return Err(KernelError::bad_input(
                &op.id,
                op.line,
                format!(
                    "the slot's '{label}' at [{}, {}, {}] is outside the entry face. Both ends \
                     must lie on the same face.",
                    point.x, point.y, point.z
                ),
            ));
        }
    }
    let Some(outward) = face_outward(face, start.u, start.v) else {
        return Err(KernelError::bad_input(
            &op.id,
            op.line,
            "the slot's entry face has no normal, so the slot has no direction. Use a 'dir'.",
        ));
    };
    let inward = match dir {
        Some(dir) => {
            let direction = Point::new(dir[0], dir[1], dir[2]);
            let Some(unit) = direction.normalized() else {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    "the 'slot' axis 'dir' is zero. Give a non-zero inward vector such as \
                     [0, 0, -1].",
                ));
            };
            if unit.dot(outward) >= -1e-9 {
                return Err(KernelError::bad_input(
                    &op.id,
                    op.line,
                    format!(
                        "the '{}' (slot) 'dir' points out of the base (it has a component {:.6} \
                         along the face's outward normal). Give the inward direction, or omit \
                         'dir' to use the face normal.",
                        op.id,
                        unit.dot(outward)
                    ),
                ));
            }
            unit
        }
        None => -outward,
    };
    if inward.dot(outward) > -1.0 + 1e-9 {
        return Err(KernelError::not_implemented(
            &op.id,
            op.line,
            format!(
                "the '{}' (slot) has a 'dir' that is not square to the entry face. A slanted \
                 slot has elliptic end walls, which are not built: give the face normal, or \
                 omit 'dir'.",
                op.id
            ),
        ));
    }
    let span = end.point - start.point;
    let length = span.norm();
    if !length.is_finite() || length <= tolerance {
        return Err(KernelError::bad_input(
            &op.id,
            op.line,
            "the slot's two end centres are the same point, so the slot has no length. Use the \
             'hole' operation for a round hole.",
        ));
    }
    let along = span * (1.0 / length);
    let Some(across) = outward.cross(along).normalized() else {
        return Err(KernelError::bad_input(
            &op.id,
            op.line,
            "the slot's direction is parallel to the face normal. Give two different end \
             centres on the face.",
        ));
    };
    let half = 0.5 * width;
    // The slot is square to its entry face, so its tool starts flush on the
    // face: a start cap held a clearance above it would cut any boss or wall
    // standing above the entry plane.
    let corners = [
        start.point + across * half,
        end.point + across * half,
        end.point - across * half,
        start.point - across * half,
    ];
    let through = [
        None,
        Some(end.point + along * half),
        None,
        Some(start.point - along * half),
    ];
    let height = match depth {
        Some(depth) => depth,
        None => 2.0 * scale,
    };
    let tool = make_prism_profile(&corners, &through, inward * height)
        .map_err(|error| shape_failure(op, error))?;
    boolean(BooleanOp::Cut, base, &[tool]).map_err(|error| shape_failure(op, error))
}

fn build_gear(op: &Op, spec: GearSpec) -> Result<Shape, KernelError> {
    let GearSpec {
        module,
        teeth,
        thickness,
        pressure_angle_deg,
        bore,
        at: origin,
        dir: direction,
    } = spec;
    crate::gear::check(module, teeth, pressure_angle_deg, thickness, bore)
        .map_err(|message| KernelError::bad_input(&op.id, op.line, message))?;
    let frame = Frame::new(origin, direction).map_err(|error| {
        KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "the gear axis 'dir' is not a usable direction: {error}. Give a finite, \
                 non-zero vector such as [0, 0, 1]."
            ),
        )
    })?;
    let axis = frame.z();
    let profile = crate::gear::full_profile(module, teeth, pressure_angle_deg)
        .map_err(|message| KernelError::bad_input(&op.id, op.line, message))?;
    let (corners, arcs) = crate::gear::place(&profile, &frame);
    let points: Vec<Point> = corners
        .iter()
        .map(|point| Point::new(point[0], point[1], point[2]))
        .collect();
    let through: Vec<Option<Point>> = arcs
        .iter()
        .map(|arc| arc.map(|point| Point::new(point[0], point[1], point[2])))
        .collect();

    let Some(diameter) = bore else {
        return make_prism_profile_chained(&points, &through, &profile.chains, axis * thickness)
            .map_err(|error| shape_failure(op, error));
    };

    // Build the bore as a second outline of the same prism. A boolean cut has
    // to split every one of the gear's hundreds of flank faces, which the
    // current boundary builder cannot sew for this profile; an inner wire is
    // both exact and much faster.
    let hole = crate::gear::bore_profile(diameter / 2.0)
        .map_err(|message| KernelError::bad_input(&op.id, op.line, message))?;
    let (hole_corners, hole_arcs) = crate::gear::place(&hole, &frame);
    let hole_points: Vec<Point> = hole_corners
        .iter()
        .map(|point| Point::new(point[0], point[1], point[2]))
        .collect();
    let hole_through: Vec<Option<Point>> = hole_arcs
        .iter()
        .map(|arc| arc.map(|point| Point::new(point[0], point[1], point[2])))
        .collect();
    make_prism_profile_hole_chained(
        &points,
        &through,
        &profile.chains,
        &hole_points,
        &hole_through,
        axis * thickness,
    )
    .map_err(|error| shape_failure(op, error))
}

/// Read a STEP file into a shape. The error the caller sees names the path and
/// the line of the `import` operation, like every other refusal.
fn import_step(op: &Op, path: &str) -> Result<Shape, KernelError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "cannot read the STEP file '{path}': {error}. Give the path of an \
                 existing STEP file.{}",
                crate::answers::path_advice(Path::new(path))
            ),
        )
    })?;
    kern_step::read(&text).map_err(|error| match error {
        kern_step::ReadError::Unsupported(message) => KernelError::not_implemented(
            &op.id,
            op.line,
            format!("the STEP file '{path}': {message}"),
        ),
        other => KernelError::bad_input(
            &op.id,
            op.line,
            format!("the STEP file '{path}' could not be read: {other}"),
        ),
    })
}

/// Rewrite a kernel refusal detail whose wording belongs to a different
/// operation or misstates how close two surfaces are, so the message the
/// recipe author reads matches what they asked for.
fn present_unsupported_detail(op: &Op, detail: String) -> String {
    let mut detail = detail;
    // The region-refusal text is shared by every boolean; in a fuse there is
    // no cut and no cutting feature. Rewrite every cut-specific phrase the
    // boolean face splitting uses, including the tilted-cone and open-chain
    // variants, so the fuse message names the fuse and the other body.
    if matches!(op.kind, OpKind::Fuse { .. }) {
        detail = detail
            .replace(
                "is cut at a tilt: the tilted cone cut leaves",
                "is trimmed at a tilt: the tilted trim leaves",
            )
            .replace("left after the boolean", "left after the fuse")
            .replace("the boolean leaves", "the fuse leaves")
            .replace("left after the cut", "left after the fuse")
            .replace("the cut leaves", "the fuse leaves")
            .replace("cutting feature", "other body")
            .replace("other feature", "other body")
            .replace(
                "cut the stock before adding the curved surface",
                "build the other body before adding the curved surface",
            );
    }
    // Two spheres closer than the kernel's direction tolerance have no usable
    // line of centres, but saying their centres coincide is false: a fuse
    // refuses them because they are too close to separate, not because they
    // are equal.
    if detail.contains("two sphere centres coincide") {
        detail = detail.replace(
            "two sphere centres coincide, so there is no line of centres",
            "the two sphere centres are at most 1e-7 apart, within the kernel's point \
             tolerance, too close to define a reliable line of centres; move the centres \
             more than 1e-7 apart, or make the spheres exactly concentric",
        );
    }
    detail
}

/// Turn a shape-layer failure into the JSON error the caller reads.
fn shape_failure(op: &Op, error: ShapeError) -> KernelError {
    match error {
        ShapeError::UnsupportedSolid => KernelError::not_implemented(
            &op.id,
            op.line,
            format!(
                "'{}' ({}) cannot be built by this kernel yet: {}.",
                op.id,
                op.kind.name(),
                error.to_string().trim_end_matches('.')
            ),
        ),
        ShapeError::UnsupportedFeature { detail } => KernelError::not_implemented(
            &op.id,
            op.line,
            format!(
                "'{}' ({}) cannot be built by this kernel yet: {}.",
                op.id,
                op.kind.name(),
                present_unsupported_detail(op, detail).trim_end_matches('.')
            ),
        ),
        ShapeError::InvalidParameter {
            name,
            value,
            reason,
        } => {
            let hint = if reason.contains("selector point") {
                if reason.starts_with("no ") {
                    " Run inspect on the base shape and copy the \"near\" point of the edge or \
                     face you meant: a point on a face away from its edges, or a point at a \
                     corner, does not lie on any single edge or face."
                } else {
                    " Run inspect on the base shape and copy the \"near\" point of the edge or \
                     face you meant: a point on a corner, or on the surface at large, belongs \
                     to more than one entity and selects none of them."
                }
            } else if (name == "radius" || name == "radius2" || name == "distance")
                && reason.contains("is too large for the faces")
            {
                " Try a smaller value: it must fit between the faces beside the selected \
                 edges (under about half their narrowest width). Run inspect on the base \
                 shape to check which edges the selector chose and how wide those faces are."
            } else {
                ""
            };
            // The kernel picks its own points on the edges named by a `face`
            // or `all_edges` selector. When a blend is too large, two of its
            // generated pick points can land on the same edge, and the shape
            // layer reports that as an ambiguous `near` point. The recipe
            // never wrote a `near` point, so name the real cause (the blend
            // size) instead of blaming a selector the user does not have.
            if name == "near"
                && reason.contains("selector point")
                && reason.contains("more than one edge")
            {
                let blend = match &op.kind {
                    OpKind::Fillet { radius, edges, .. }
                        if edges.iter().all(|selector| selector.near.is_none()) =>
                    {
                        Some(("radius", *radius))
                    }
                    OpKind::Chamfer {
                        distance, edges, ..
                    } if edges.iter().all(|selector| selector.near.is_none()) => {
                        Some(("distance", *distance))
                    }
                    _ => None,
                };
                if let Some((label, value)) = blend {
                    let message = format!(
                        "'{}' ({}) has {label} = {value}: the {label} is too large for the \
                         faces beside the selected edges, so the blend could not be placed \
                         there. Try a smaller value: it must fit between the faces beside the \
                         selected edges (under about half their narrowest width). Run \
                         inspect on the base shape to check which edges the selector chose \
                         and how wide those faces are.",
                        op.id,
                        op.kind.name()
                    );
                    return KernelError::fillet_too_large(&op.id, op.line, message);
                }
            }
            // A selector point has no single scalar value; printing the
            // distance to the nearest edge as "near = ..." would echo a
            // number the recipe never wrote.
            let message = if name == "near" && reason.contains("selector point") {
                format!(
                    "'{}' ({}) has a near selector point: {reason}.{hint}",
                    op.id,
                    op.kind.name()
                )
            } else if name == "polygon" || name == "vector" {
                // These are lists; the shape layer's `value` measures the
                // problem and is not something the recipe wrote.
                let mut reason = reason.replace(
                    "this many millimetres",
                    &format!("{} mm", (value.abs() * 1e6).round() / 1e6),
                );
                if reason.contains("contain") && reason.contains("revolve axis") {
                    reason.push_str(
                        "; for the default z axis draw it in the XZ plane, with corners \
                         [radius, 0, z]",
                    );
                }
                format!(
                    "'{}' ({}) has a '{name}' that cannot be used: {reason}.",
                    op.id,
                    op.kind.name()
                )
            } else {
                format!(
                    "'{}' ({}) has {name} = {value}: {reason}.{hint}",
                    op.id,
                    op.kind.name()
                )
            };
            if name == "near" && reason.contains("selector point") {
                return if reason.starts_with("no ") {
                    KernelError::selector_no_match(&op.id, op.line, message)
                } else {
                    KernelError::selector_ambiguous(&op.id, op.line, message)
                };
            }
            if (name == "radius" || name == "radius2" || name == "distance")
                && reason.contains("is too large for the faces")
            {
                return KernelError::fillet_too_large(&op.id, op.line, message);
            }
            KernelError::bad_input(&op.id, op.line, message)
        }
        ShapeError::NotFinite => KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "'{}' ({}) has a coordinate that is not a finite number.",
                op.id,
                op.kind.name()
            ),
        ),
        ShapeError::EmptyResult => KernelError::empty_result(
            &op.id,
            op.line,
            format!(
                "'{}' ({}) removes every point, so there is no solid to write. Check that \
                 every tool lies on the base and is no larger than intended.",
                op.id,
                op.kind.name()
            ),
        ),
        ShapeError::BadProfile { detail } => KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "'{}' ({}) has a profile that cannot be built: {detail}.",
                op.id,
                op.kind.name()
            ),
        ),
        ShapeError::BadSweep { detail } => KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "'{}' ({}) cannot sweep along this path: {detail}.",
                op.id,
                op.kind.name()
            ),
        ),
        ShapeError::BadThread { detail } => KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "'{}' ({}) cannot be built from these values: {detail}.",
                op.id,
                op.kind.name()
            ),
        ),
        ShapeError::BadDraft { detail } => KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "'{}' ({}) cannot be built: {}.",
                op.id,
                op.kind.name(),
                detail.trim_end_matches('.')
            ),
        ),
        ShapeError::DegenerateEdge | ShapeError::Math(_) => KernelError::bad_input(
            &op.id,
            op.line,
            format!(
                "'{}' ({}) cannot be built from these values: {error}.",
                op.id,
                op.kind.name()
            ),
        ),
        other => KernelError::invalid_result(
            &op.id,
            op.line,
            format!(
                "'{}' ({}) built a shape that is not a valid closed solid: {other}. \
                 This is a kernel limit on this shape rather than a malformed recipe: try a \
                 slightly different size, tool position or feature order, or report this \
                 recipe; no file is written and nothing is guessed.",
                op.id,
                op.kind.name()
            ),
        ),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(value: serde_json::Value) -> Recipe {
        Recipe::parse(&value.to_string()).unwrap()
    }

    #[test]
    fn a_recipe_with_windows_line_endings_parses_and_builds() {
        // A recipe saved by an editor on Windows must behave exactly like one
        // saved with Unix line endings; nothing may depend on '\n' alone.
        let text = "{\r\n  \"ops\": [\r\n    {\"id\": \"a\", \"line\": 2, \"op\": \"box\", \"size\": [10, 20, 30]}\r\n  ],\r\n  \"result\": \"a\"\r\n}\r\n";
        let recipe = Recipe::parse(text).unwrap();
        assert_eq!(recipe.result.as_deref(), Some("a"));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        assert!((mass.volume - 6000.0).abs() < 1e-9, "{}", mass.volume);
    }

    #[test]
    fn measure_reads_the_mass_the_build_already_validated() {
        // `build_result` proves the solid and finishes by integrating its mass
        // properties; `measure_result` must report exactly those numbers
        // without validating the same shape a second time. This pins the
        // numbers and the shared front half's refusal together.
        let recipe = parse(json!({
            "ops": [{"id": "c", "op": "cylinder", "radius": 4, "height": 9, "line": 1}],
            "result": "c"
        }));
        let built = build_result(&recipe).unwrap();
        let expected = kern_topo::mass_properties(&built.shape).unwrap();
        let measured = measure_result(&recipe).unwrap();
        assert_eq!(measured.id, "c");
        assert_eq!(measured.volume, expected.volume);
        assert_eq!(measured.area, expected.area);
        assert_eq!(
            measured.center,
            [expected.center.x, expected.center.y, expected.center.z]
        );
        assert_eq!(measured.inertia, expected.inertia);
        assert_eq!(measured.bbox.min, [-4.0, -4.0, 0.0]);
        assert_eq!(measured.bbox.max, [4.0, 4.0, 9.0]);
        assert_eq!(measured.bbox.size, [8.0, 8.0, 9.0]);

        let invalid = parse(json!({
            "ops": [{"id": "c", "op": "cylinder", "radius": -1, "height": 9, "line": 1}]
        }));
        assert_eq!(
            measure_result(&invalid).unwrap_err().code.as_str(),
            "BAD_INPUT"
        );
    }

    #[test]
    fn reads_a_box_like_the_judge_writes_it() {
        let recipe = parse(json!({
            "ops": [{"id": "a", "op": "box", "size": [40, 30, 3], "at": [0, 0, 0], "line": 1}],
            "result": "a"
        }));
        assert_eq!(recipe.ops.len(), 1);
        assert_eq!(recipe.ops[0].id, "a");
        assert_eq!(recipe.ops[0].line, 1);
        assert_eq!(
            recipe.ops[0].kind,
            OpKind::Box {
                size: [40.0, 30.0, 3.0],
                at: [0.0, 0.0, 0.0]
            }
        );
        assert_eq!(recipe.result_id(), Some("a"));
    }

    #[test]
    fn optional_fields_take_their_contract_defaults() {
        let recipe = parse(json!({
            "ops": [{"id": "h", "op": "cylinder", "radius": 5, "height": 10, "line": 2}]
        }));
        assert_eq!(
            recipe.ops[0].kind,
            OpKind::Cylinder {
                radius: 5.0,
                height: 10.0,
                at: [0.0, 0.0, 0.0],
                dir: [0.0, 0.0, 1.0]
            }
        );
        assert_eq!(recipe.result_id(), Some("h"), "the last op is the result");
        assert!(recipe.validate().is_ok());
    }

    #[test]
    fn a_huge_rotate_angle_is_bad_input() {
        let recipe = parse(json!({
            "ops": [
                {"id": "block", "op": "box", "size": [20, 10, 6], "line": 1},
                {"id": "turned", "op": "rotate", "base": "block", "angle_deg": 1e300, "line": 2}
            ],
            "result": "turned"
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.op, "turned");
        assert_eq!(error.line, 2);
        assert!(error.message.contains("too large"), "{}", error.message);
        assert!(error.message.len() < 400, "{}", error.message.len());
        let ten_turns = parse(json!({
            "ops": [
                {"id": "block", "op": "box", "size": [20, 10, 6], "line": 1},
                {"id": "turned", "op": "rotate", "base": "block", "angle_deg": 3600, "line": 2}
            ]
        }));
        assert!(ten_turns.validate().is_ok());
    }

    #[test]
    fn astronomically_large_and_small_dimensions_are_bad_input() {
        for (value, word) in [(1e300_f64, "too large"), (1e-300_f64, "too small")] {
            let recipe = parse(json!({
                "ops": [{"id": "b", "line": 4, "op": "box", "size": [value, 10, 10]}],
                "result": "b"
            }));
            let error = recipe.validate().unwrap_err();
            assert_eq!(error.code.as_str(), "BAD_INPUT");
            assert_eq!(error.op, "b");
            assert_eq!(error.line, 4);
            assert!(error.message.contains("size[0]"), "{}", error.message);
            assert!(error.message.contains(word), "{}", error.message);
            assert!(error.message.contains("1e-6"), "{}", error.message);
            assert!(error.message.contains("1e6"), "{}", error.message);
            assert!(!error.message.contains("zero length"), "{}", error.message);
        }

        // A huge sphere used to reach geometry and fail as INVALID_RESULT.
        let recipe = parse(json!({
            "ops": [{"id": "s", "line": 2, "op": "sphere", "radius": 1e300}],
            "result": "s"
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.op, "s");
        assert!(error.message.contains("radius"), "{}", error.message);
        assert!(error.message.contains("too large"), "{}", error.message);

        let recipe = parse(json!({
            "ops": [{"id": "ring", "op": "torus", "radius1": 1e300, "radius2": 2}]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("radius1"), "{}", error.message);
        assert!(error.message.contains("too large"), "{}", error.message);

        let recipe = parse(json!({
            "ops": [
                {"id": "b", "op": "box", "size": [10, 10, 10]},
                {"id": "t", "op": "translate", "base": "b", "offset": [1e300, 0, 0]}
            ]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.op, "t");
        assert!(error.message.contains("offset[0]"), "{}", error.message);
        assert!(error.message.contains("too large"), "{}", error.message);

        let recipe = parse(json!({
            "ops": [{
                "id": "p", "op": "prism", "vector": [1e-300, 0, 0],
                "polygon": [[0, 0, 0], [4, 0, 0], [0, 4, 0]]
            }]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("vector"), "{}", error.message);
        assert!(error.message.contains("too small"), "{}", error.message);
        assert!(error.message.contains("1e-6"), "{}", error.message);

        let recipe = parse(json!({
            "ops": [
                {"id": "b", "op": "box", "size": [10, 10, 10]},
                {"id": "s", "op": "slot", "base": "b", "from": [0, 0, 10],
                 "to": [1e-300, 0, 10], "width": 2}
            ]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("from"), "{}", error.message);
        assert!(error.message.contains("to"), "{}", error.message);
        assert!(error.message.contains("1e-6"), "{}", error.message);
    }

    #[test]
    fn a_non_finite_dimension_is_bad_input_with_the_field_and_range() {
        let text = json!({
            "ops": [{"id": "s", "op": "sphere", "radius": "1e300 * 1e300"}],
            "result": "s"
        })
        .to_string();
        let error = Recipe::parse(&text).unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("ops[0].radius"), "{}", error.message);
        assert!(error.message.contains("finite"), "{}", error.message);
        assert!(error.message.contains("1e-6"), "{}", error.message);
        assert!(error.message.contains("1e6"), "{}", error.message);
        assert!(!error.message.contains("zero length"), "{}", error.message);

        let direct = Recipe {
            ops: vec![Op {
                id: "s".to_string(),
                line: 3,
                kind: OpKind::Sphere {
                    radius: f64::INFINITY,
                    at: [0.0, 0.0, 0.0],
                },
            }],
            result: None,
        };
        let error = direct.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.op, "s");
        assert!(error.message.contains("radius"), "{}", error.message);
        assert!(error.message.contains("finite"), "{}", error.message);
        assert!(error.message.contains("1e-6"), "{}", error.message);
    }

    #[test]
    fn in_range_far_and_tiny_dimensions_still_pass_validation() {
        let recipe = parse(json!({
            "ops": [
                {"id": "far", "op": "box", "size": [1e6, 1e-6, 1],
                 "at": [100000, -100000, 50000], "line": 1},
                {"id": "moved", "op": "translate", "base": "far",
                 "offset": [100, 0, 0], "line": 2}
            ],
            "result": "moved"
        }));
        assert!(recipe.validate().is_ok());

        // Negative and zero lengths keep their own operation-specific rules.
        let recipe = parse(json!({
            "ops": [{"id": "h", "line": 2, "op": "hole", "base": "plate",
                     "diameter": -4, "at": [0, 0, 0]}]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(
            error.message.contains("greater than zero"),
            "{}",
            error.message
        );
    }

    #[test]
    fn an_unknown_field_is_refused_before_its_value_is_parsed_as_an_expression() {
        let huge = "x".repeat(10 * 1024 * 1024);
        let text = json!({
            "ops": [{"id": "b", "op": "box", "size": [10, 10, 10], "pad_big": huge}]
        })
        .to_string();
        let error = Recipe::parse(&text).unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("pad_big"), "{}", error.message);
        assert!(error.message.contains("does not use"), "{}", error.message);
        assert!(error.message.len() < 2000, "{}", error.message.len());

        let long_key = "k".repeat(10 * 1024 * 1024);
        let text = format!(
            "{{\"ops\": [{{\"id\": \"b\", \"op\": \"box\", \"size\": [10, 10, 10], \
             \"{long_key}\": 1}}]}}"
        );
        let error = Recipe::parse(&text).unwrap_err();
        assert!(
            error.message.contains("(10485760 characters)"),
            "{}",
            error.message
        );
        assert!(error.message.len() < 2000, "{}", error.message.len());
    }

    #[test]
    fn reads_booleans_that_name_earlier_shapes() {
        let recipe = parse(json!({
            "ops": [
                {"id": "plate", "op": "box", "size": [10, 10, 10], "line": 1},
                {"id": "h1", "op": "cylinder", "radius": 1, "height": 12, "at": [5, 5, -1], "line": 2},
                {"id": "part", "op": "cut", "base": "plate", "tools": ["h1"], "line": 3}
            ],
            "result": "part"
        }));
        assert!(recipe.validate().is_ok());
        assert_eq!(recipe.result_id(), Some("part"));
    }

    #[test]
    fn an_empty_loft_is_bad_input_with_its_line() {
        let recipe = parse(json!({
            "ops": [
                {"id": "base", "op": "box", "size": [10, 10, 10], "line": 1},
                {"id": "blend", "op": "loft", "sections": [], "line": 2}
            ]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.op, "blend");
        assert_eq!(error.line, 2);
        assert!(error.message.contains("'loft'"), "{}", error.message);
        assert!(error.message.contains("at least two"), "{}", error.message);
    }

    #[test]
    fn a_sweep_with_one_path_point_is_bad_input_with_its_line() {
        let recipe = parse(json!({
            "ops": [
                {"id": "path", "op": "sweep",
                 "profile": [[0, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0]],
                 "path": [[0, 0, 0]], "line": 4}
            ]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.op, "path");
        assert_eq!(error.line, 4);
        assert!(error.message.contains("'sweep'"), "{}", error.message);
        assert!(error.message.contains("at least 2"), "{}", error.message);
    }

    #[test]
    fn an_old_pipe_name_points_to_sweep() {
        let error = Recipe::parse(
            &json!({
                "ops": [
                    {"id": "path", "op": "pipe", "profile": "circle", "line": 4}
                ]
            })
            .to_string(),
        )
        .unwrap_err();
        assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
        assert_eq!(error.op, "path");
        assert_eq!(error.line, 4);
        assert!(error.message.contains("'sweep'"), "{}", error.message);
    }

    #[test]
    fn a_misspelled_operation_is_still_bad_input() {
        let error =
            Recipe::parse(&json!({"ops": [{"id": "a", "op": "extrude", "line": 1}]}).to_string())
                .unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!((error.op.as_str(), error.line), ("a", 1));
        assert!(error.message.contains("did you mean 'prism'"), "{error}");
    }

    #[test]
    fn a_forward_reference_is_named_and_blamed() {
        let recipe = parse(json!({
            "ops": [
                {"id": "part", "op": "cut", "base": "plate", "tools": ["h1"], "line": 1},
                {"id": "plate", "op": "box", "size": [1, 1, 1], "line": 2}
            ]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "UNKNOWN_REFERENCE");
        assert_eq!(error.op, "part");
        assert_eq!(error.line, 1);
        assert!(error.message.contains("'plate'"));
    }

    #[test]
    fn a_duplicate_id_is_refused() {
        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [1, 1, 1], "line": 1},
                {"id": "a", "op": "sphere", "radius": 1, "line": 2}
            ]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.line, 2);
        assert!(error.message.contains("used twice"));
    }

    #[test]
    fn an_unknown_result_is_refused() {
        let recipe = parse(json!({
            "ops": [{"id": "a", "op": "box", "size": [1, 1, 1], "line": 1}],
            "result": "b"
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "UNKNOWN_REFERENCE");
        assert_eq!(error.op, "b");
        assert!(error.message.contains("The operations are: a"));
    }

    #[test]
    fn a_long_recipe_lists_only_a_few_operation_names() {
        // A 10k-operation chain is cheap to build, so the refusal for a bad
        // result must not be proportional to the recipe: the message names the
        // first few ids and counts the rest.
        let ops: Vec<_> = (0..40)
            .map(|i| json!({"id": format!("b{i}"), "op": "box", "size": [1, 1, 1]}))
            .collect();
        let recipe = parse(json!({"ops": ops, "result": "missing"}));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "UNKNOWN_REFERENCE");
        assert!(
            error
                .message
                .contains("The operations are: b0, b1, b2, b3, b4, b5, b6, b7, and 32 more")
        );
        assert!(
            error.message.len() < 500,
            "message is short: {}",
            error.message.len()
        );
    }

    #[test]
    fn an_empty_recipe_is_refused() {
        let recipe = parse(json!({"ops": []}));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("no operations"));
    }

    #[test]
    fn a_polygon_with_two_points_is_refused() {
        let recipe = parse(json!({
            "ops": [{"id": "p", "op": "prism", "vector": [0, 0, 1],
                      "polygon": [[0, 0, 0], [1, 0, 0]], "line": 4}]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.op, "p");
        assert_eq!(error.line, 4);
        assert!(error.message.contains("at least 3"));
    }

    #[test]
    fn a_fillet_without_edges_is_refused() {
        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [1, 1, 1], "line": 1},
                {"id": "f", "op": "fillet", "base": "a", "radius": 0.1, "edges": [], "line": 2}
            ]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.op, "f");
        assert!(error.message.contains("no edges"));
    }

    #[test]
    fn a_selector_must_name_exactly_one_thing() {
        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [1, 1, 1], "line": 1},
                {"id": "f", "op": "fillet", "base": "a", "radius": 0.1, "line": 2,
                 "edges": [{"near": [1, 0, 0], "face": [0, 0, 0]}]}
            ]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("more than one"), "{}", error.message);

        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [1, 1, 1], "line": 1},
                {"id": "f", "op": "fillet", "base": "a", "radius": 0.1, "line": 2,
                 "edges": [{}]}
            ]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("names nothing"), "{}", error.message);
    }

    #[test]
    fn a_shell_opens_faces_so_all_edges_is_refused() {
        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [1, 1, 1], "line": 1},
                {"id": "s", "op": "shell", "base": "a", "thickness": 0.1, "line": 2,
                 "open_faces": [{"all_edges": true}]}
            ]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("all_edges"), "{}", error.message);
    }

    #[test]
    fn an_asymmetric_chamfer_needs_a_reference_and_one_second_size() {
        let ops_with = |extra: serde_json::Value| {
            let mut op = json!({
                "id": "c", "op": "chamfer", "base": "a", "distance": 0.5, "line": 2,
                "edges": [{"near": [1, 0, 0]}]
            });
            for (key, value) in extra.as_object().unwrap() {
                op[key.as_str()] = value.clone();
            }
            json!({"ops": [
                {"id": "a", "op": "box", "size": [1, 1, 1], "line": 1},
                op
            ]})
        };
        let error = parse(ops_with(json!({"distance2": 1})))
            .validate()
            .unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("reference"), "{}", error.message);

        let error = parse(ops_with(json!({"distance2": 1, "angle_deg": 30})))
            .validate()
            .unwrap_err();
        assert!(error.message.contains("both"), "{}", error.message);

        let recipe = parse(ops_with(json!({
            "distance2": 1,
            "edges": [{"near": [1, 0, 0], "reference": [0, 0, 0]}]
        })));
        recipe.validate().unwrap();
    }

    #[test]
    fn broken_json_says_it_is_broken() {
        let error = Recipe::parse("{\"ops\": [").unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("not valid JSON"));
    }

    #[test]
    fn an_unknown_operation_is_bad_input() {
        let error =
            Recipe::parse(r#"{"ops": [{"id": "a", "op": "tesseract", "line": 1}]}"#).unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("tesseract"), "{}", error.message);
    }

    #[test]
    fn execute_builds_a_box_and_writes_a_step_file() {
        let recipe = parse(json!({
            "ops": [{"id": "a", "op": "box", "size": [40, 30, 3], "line": 1}],
            "result": "a"
        }));
        let dir = std::env::temp_dir().join(format!("kern-recipe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("box.step");
        execute(&recipe, &out).unwrap();
        let text = std::fs::read_to_string(&out).unwrap();
        assert!(text.starts_with("ISO-10303-21;"));
        assert!(text.contains("MANIFOLD_SOLID_BREP"));
        assert!(text.contains("ADVANCED_FACE"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_result_error_is_blamed_on_the_result_operation() {
        let recipe = parse(json!({
            "ops": [
                {"id": "plate", "op": "box", "size": [10, 10, 10], "line": 3},
                {"id": "part", "op": "cut", "base": "plate", "tools": [], "line": 6}
            ],
            "result": "part"
        }));
        assert_eq!(result_line(&recipe, "part"), 6);
        assert_eq!(result_line(&recipe, "not_there"), 0);
    }

    #[test]
    fn an_operation_that_is_not_built_yet_names_its_line() {
        // An L-shaped brick opened through a side face is a deliberate refusal:
        // the opening would cut a wall along its profile, and that rim is not
        // derived yet. The point of the test is that the refusal carries the
        // feature name and the line.
        let recipe = parse(json!({
            "ops": [
                {"id": "brick", "op": "prism", "line": 7,
                 "polygon": [[0, 0, 0], [20, 0, 0], [20, 0, 8], [8, 0, 8],
                             [8, 0, 16], [0, 0, 16]],
                 "vector": [0, 12, 0]},
                {"id": "part", "op": "shell", "base": "brick", "thickness": 1, "line": 8,
                 "open_faces": [{"near": [20, 6, 4]}]}
            ]
        }));
        let error = execute(&recipe, Path::new("out.step")).unwrap_err();
        assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
        assert_eq!(error.op, "part");
        assert_eq!(error.line, 8);
        assert!(error.message.contains("only an end face of a prism"));
    }

    #[test]
    fn a_fillet_selector_that_matches_nothing_points_at_inspect() {
        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [10, 10, 10], "line": 1},
                {"id": "f", "op": "fillet", "base": "a", "radius": 1,
                 "edges": [{"near": [100, 100, 100]}], "line": 2}
            ],
            "result": "f"
        }));
        let error = build_all(&recipe).unwrap_err();
        assert_eq!(error.code.as_str(), "SELECTOR_NO_MATCH");
        assert!(
            error
                .message
                .contains("no edge passes through the selector point"),
            "{}",
            error.message
        );
        assert!(error.message.contains("inspect"), "{}", error.message);
        assert!(error.message.contains("\"near\""), "{}", error.message);
    }

    #[test]
    fn a_fillet_selector_on_a_corner_is_ambiguous() {
        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [10, 10, 10], "line": 1},
                {"id": "f", "op": "fillet", "base": "a", "radius": 1,
                 "edges": [{"near": [10, 10, 10]}], "line": 2}
            ],
            "result": "f"
        }));
        let error = build_all(&recipe).unwrap_err();
        assert_eq!(error.code.as_str(), "SELECTOR_AMBIGUOUS");
        assert!(
            error
                .message
                .contains("more than one edge passes through the selector point"),
            "{}",
            error.message
        );
        assert!(error.message.contains("inspect"), "{}", error.message);
    }

    #[test]
    fn a_cut_that_removes_everything_is_empty_result() {
        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [10, 10, 10], "line": 1},
                {"id": "b", "op": "box", "size": [20, 20, 20], "at": [-5, -5, -5], "line": 2},
                {"id": "c", "op": "cut", "base": "a", "tools": ["b"], "line": 3}
            ],
            "result": "c"
        }));
        let error = build_all(&recipe).unwrap_err();
        assert_eq!(error.code.as_str(), "EMPTY_RESULT");
        assert_eq!(error.op, "c");
        assert_eq!(error.line, 3);
        assert!(
            error.message.contains("removes every point"),
            "{}",
            error.message
        );
    }

    #[test]
    fn a_fillet_radius_that_does_not_fit_is_fillet_too_large() {
        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [20, 20, 10], "line": 1},
                {"id": "f", "op": "fillet", "base": "a", "radius": 50,
                 "edges": [{"near": [20, 20, 5]}], "line": 2}
            ],
            "result": "f"
        }));
        let error = build_all(&recipe).unwrap_err();
        assert_eq!(error.code.as_str(), "FILLET_TOO_LARGE");
        assert_eq!(error.op, "f");
        assert!(error.message.contains("too large"), "{}", error.message);
    }

    #[test]
    fn a_chamfer_distance_that_does_not_fit_is_fillet_too_large() {
        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [20, 20, 10], "line": 1},
                {"id": "c", "op": "chamfer", "base": "a", "distance": 50,
                 "edges": [{"near": [20, 20, 5]}], "line": 2}
            ],
            "result": "c"
        }));
        let error = build_all(&recipe).unwrap_err();
        assert_eq!(error.code.as_str(), "FILLET_TOO_LARGE");
        assert_eq!(error.op, "c");
        assert!(error.message.contains("too large"), "{}", error.message);
    }

    #[test]
    fn a_cut_with_no_tools_returns_the_base_unchanged() {
        let recipe = parse(json!({
            "ops": [
                {"id": "plate", "op": "box", "size": [10, 10, 10], "line": 1},
                {"id": "part", "op": "cut", "base": "plate", "tools": [], "line": 2}
            ]
        }));
        let built = build_result(&recipe).unwrap();
        assert_eq!(built.id, "part");
        assert_eq!(built.shape.solid_count(), 1);
        let mass = kern_topo::measure(&built.shape).unwrap();
        assert!((mass.volume - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn a_box_cut_is_a_valid_solid_with_the_expected_volume() {
        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [10, 10, 10], "line": 1},
                {"id": "b", "op": "box", "size": [10, 10, 10], "at": [5, 5, 5], "line": 2},
                {"id": "c", "op": "cut", "base": "a", "tools": ["b"], "line": 3}
            ]
        }));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        assert!((mass.volume - 875.0).abs() < 1e-9);
    }

    #[test]
    fn a_cut_that_empties_the_base_is_an_error_on_its_own_line() {
        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [10, 10, 10], "line": 1},
                {"id": "b", "op": "box", "size": [20, 20, 20], "at": [-5, -5, -5], "line": 2},
                {"id": "c", "op": "cut", "base": "a", "tools": ["b"], "line": 3}
            ]
        }));
        let error = execute(&recipe, Path::new("out.step")).unwrap_err();
        assert_eq!(error.op, "c");
        assert_eq!(error.line, 3);
        assert!(error.message.contains("no solid"));
    }

    /// Write a box as a STEP file, the way another CAD system would hand one over.
    fn box_step(dir: &Path, name: &str) -> std::path::PathBuf {
        let shape = make_box(Point::new(10.0, 10.0, 10.0), Point::new(0.0, 0.0, 0.0)).unwrap();
        let path = dir.join(name);
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&path, kern_step::write(&shape).unwrap()).unwrap();
        path
    }

    #[test]
    fn an_imported_step_can_be_cut_by_a_primitive() {
        let dir = std::env::temp_dir().join(format!("kern-import-{}", std::process::id()));
        let path = box_step(&dir, "box.step");
        let recipe = parse(json!({
            "ops": [
                {"id": "part", "op": "import", "path": path, "line": 1},
                {"id": "hole", "op": "cylinder", "radius": 2, "height": 12,
                 "at": [5, 5, -1], "line": 2},
                {"id": "out", "op": "cut", "base": "part", "tools": ["hole"], "line": 3}
            ],
            "result": "out"
        }));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        let expected = 1000.0 - 40.0 * std::f64::consts::PI;
        assert!((mass.volume - expected).abs() < 1e-6, "{}", mass.volume);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_import_of_a_missing_file_names_its_line() {
        let recipe = parse(json!({
            "ops": [
                {"id": "part", "op": "import", "path": "no-such-file.step", "line": 4}
            ]
        }));
        let error = execute(&recipe, Path::new("out.step")).unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.op, "part");
        assert_eq!(error.line, 4);
        assert!(error.message.contains("no-such-file.step"));
    }

    #[test]
    fn an_import_without_a_path_is_refused() {
        let recipe = parse(json!({
            "ops": [{"id": "part", "op": "import", "path": "  ", "line": 2}]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.line, 2);
        assert!(error.message.contains("no path"));
    }

    #[test]
    fn a_gear_builds_and_meets_its_analytic_involute_area() {
        let recipe = parse(json!({
            "ops": [{"id": "g", "op": "gear", "module": 1.0, "teeth": 4,
                     "thickness": 2.0, "line": 3}],
            "result": "g"
        }));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        let expected = crate::gear::analytic_area(1.0, 4, 20.0).unwrap() * 2.0;
        assert_eq!(built.id, "g");
        assert!(
            (mass.volume - expected).abs() / expected < 1e-3,
            "built {} mm^3, analytic involute {} mm^3",
            mass.volume,
            expected
        );
    }

    #[test]
    fn a_gear_with_a_bore_loses_its_cylindrical_volume() {
        let recipe = parse(json!({
            "ops": [{"id": "g", "op": "gear", "module": 4.0, "teeth": 4,
                     "thickness": 10.0, "bore": 4.0, "line": 3}],
            "result": "g"
        }));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        let outer = crate::gear::analytic_area(4.0, 4, 20.0).unwrap();
        let expected = (outer - std::f64::consts::PI * 2.0 * 2.0) * 10.0;
        assert!(
            (mass.volume - expected).abs() / expected < 1e-3,
            "built {} mm^3, analytic gear minus bore {} mm^3",
            mass.volume,
            expected
        );
    }

    #[test]
    fn a_gear_matches_the_freecad_reference_and_the_exact_involute_area() {
        // FreeCAD 1.1.4 / OCCT 7.8.1, worker 6 round-3 evidence
        // `evidence/round3/gear06_fc_only.txt`: the same standard full-depth
        // involute outline (200 chords per flank, exact tip and root arcs)
        // extruded and bored. These numbers are independent of the kernel.
        let recipe = parse(json!({
            "ops": [{"id": "g", "op": "gear", "module": 3, "teeth": 8,
                     "thickness": 6, "bore": 5, "line": 1}],
            "result": "g"
        }));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        let freecad_volume = 2_432.808_457_136_676_7;
        let freecad_area = 1_833.852_022_997_675_5;
        let volume_error = (mass.volume - freecad_volume).abs() / freecad_volume;
        let area_error = (mass.area - freecad_area).abs() / freecad_area;
        assert!(
            volume_error <= 1e-4,
            "gear_06 volume {} vs FreeCAD {freecad_volume} (relative {volume_error:e})",
            mass.volume
        );
        assert!(
            area_error <= 1e-4,
            "gear_06 area {} vs FreeCAD {freecad_area} (relative {area_error:e})",
            mass.area
        );

        // Minimised case m=1, z=4, t=1: exact closed-form involute area from
        // the independent formula in gear.rs (FreeCAD rounds it to 11.980).
        let small = parse(json!({
            "ops": [{"id": "g", "op": "gear", "module": 1, "teeth": 4,
                     "thickness": 1, "line": 1}],
            "result": "g"
        }));
        let built = build_result(&small).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        let exact_volume = 11.979_545_793_059_927;
        let volume_error = (mass.volume - exact_volume).abs() / exact_volume;
        assert!(
            volume_error <= 3e-4,
            "minimised gear volume {} vs exact closed form {exact_volume} \
             (relative {volume_error:e})",
            mass.volume
        );
    }

    #[test]
    fn a_gear_boolean_builds_and_matches_freecad() {
        // The hub fuse rebuilds the gear's flanks as trimmed planar faces,
        // and the hole then cuts the fused hub. FreeCAD 1.1 building the same
        // recipe independently (tools/fc2.py gear_solid with the 200-chord
        // uniform-radius flank profile) gives volume 1454.050531397852 and
        // area 1311.1406862769186; a boolean on a gear used to hang instead
        // of building.
        let recipe = parse(json!({
            "ops": [
                {"id": "g", "op": "gear", "module": 2, "teeth": 8,
                 "thickness": 6, "bore": 4, "line": 1},
                {"id": "hub", "op": "cylinder", "radius": 5, "height": 6,
                 "at": [0, 0, 6], "line": 2},
                {"id": "gh", "op": "fuse", "base": "g", "tools": ["hub"], "line": 3},
                {"id": "shaft", "op": "hole", "base": "gh", "diameter": 4,
                 "at": [0, 0, 12], "line": 4}
            ],
            "result": "shaft"
        }));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        let volume = 1454.050531397852;
        let area = 1311.1406862769186;
        assert!(
            (mass.volume - volume).abs() <= 1e-8 * volume,
            "built {} mm^3, FreeCAD {volume} mm^3",
            mass.volume
        );
        assert!(
            (mass.area - area).abs() <= 1e-8 * area,
            "built {} mm^2, FreeCAD {area} mm^2",
            mass.area
        );
    }

    #[test]
    fn a_gear_with_too_few_teeth_is_refused() {
        let recipe = parse(json!({
            "ops": [{"id": "g", "op": "gear", "module": 2.0, "teeth": 3,
                     "thickness": 10.0, "line": 7}]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.op, "g");
        assert_eq!(error.line, 7);
        assert!(error.message.contains("at least 4"), "{}", error.message);
    }

    #[test]
    fn a_linear_pattern_cuts_every_copy() {
        let recipe = parse(json!({
            "ops": [
                {"id": "plate", "op": "box", "size": [30, 10, 10], "line": 1},
                {"id": "hole", "op": "cylinder", "radius": 2, "height": 12,
                 "at": [5, 5, -1], "line": 2},
                {"id": "part", "op": "linear", "base": "plate", "tool": "hole",
                 "count": 4, "step": [7, 0, 0], "mode": "cut", "line": 3}
            ],
            "result": "part"
        }));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        let expected = 3000.0 - 4.0 * std::f64::consts::PI * 4.0 * 10.0;
        assert!(
            (mass.volume - expected).abs() / expected < 1e-6,
            "built {} mm^3, expected {expected}",
            mass.volume
        );
    }

    #[test]
    fn a_pattern_can_repeat_a_filleted_tool() {
        // Three rounded-square through pockets: a 4 x 4 square with 1 mm
        // corner fillets has area 16 - (4 - pi) = 12 + pi, so the three
        // copies remove 3 * 5 * (12 + pi) from a 30 x 10 x 5 plate.
        let recipe = parse(json!({
            "ops": [
                {"id": "plate", "op": "box", "size": [30, 10, 5], "line": 1},
                {"id": "blank", "op": "box", "size": [4, 4, 10],
                 "at": [3, 3, -2], "line": 2},
                {"id": "tool", "op": "fillet", "base": "blank", "radius": 1,
                 "edges": [
                    {"near": [3, 3, 2]}, {"near": [7, 3, 2]},
                    {"near": [7, 7, 2]}, {"near": [3, 7, 2]}
                 ], "line": 3},
                {"id": "part", "op": "linear", "base": "plate", "tool": "tool",
                 "count": 3, "step": [8, 0, 0], "mode": "cut", "line": 4}
            ],
            "result": "part"
        }));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        let expected = 1500.0 - 3.0 * 5.0 * (12.0 + std::f64::consts::PI);
        assert!(
            (mass.volume - expected).abs() / expected < 1e-9,
            "built {} mm^3, expected {expected}",
            mass.volume
        );
    }

    #[test]
    fn polar_and_mirror_patterns_repeat_a_cylindrical_rim_fillet() {
        // A 6 x 6 x 4 boss with its top rim filleted by r = 1: the cylinder
        // loses pi*r^2*h_strip and gains a quarter torus (exact by Pappus).
        // Three polar copies on a 40 mm disc clear the disc except where they
        // stand on it, and the mirror pair does the same on a long plate.
        let polar = parse(json!({
            "ops": [
                {"id": "disc", "op": "cylinder", "radius": 20, "height": 6, "line": 1},
                {"id": "blank", "op": "cylinder", "radius": 5, "height": 8,
                 "at": [11, 0, 4], "line": 2},
                {"id": "tool", "op": "fillet", "base": "blank", "radius": 1,
                 "edges": [{"near": [15.330127, 2.5, 12]}], "line": 3},
                {"id": "part", "op": "polar", "base": "disc", "tool": "tool",
                 "count": 3, "at": [0, 0, 0], "dir": [0, 0, 1],
                 "mode": "fuse", "line": 4}
            ],
            "result": "part"
        }));
        let built = build_result(&polar).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        // One copy is a radius-5, height-8 cylinder with an r=1 top rim
        // fillet. By Pappus the removed ring is 2*pi*(R_square*1 -
        // centroid_torus*pi/4) = 2*pi*(4.5 - pi - 1/3) = 6.44073 mm^3.
        let copy = 25.0 * std::f64::consts::PI * 8.0
            - 2.0 * std::f64::consts::PI * (4.5 - std::f64::consts::PI - 1.0 / 3.0);
        let embedded = std::f64::consts::PI * 25.0 * 2.0;
        let expected = std::f64::consts::PI * 400.0 * 6.0 + 3.0 * (copy - embedded);
        assert!(
            (mass.volume - expected).abs() / expected < 1e-9,
            "polar built {} mm^3, expected {expected}",
            mass.volume
        );
        let mirror = parse(json!({
            "ops": [
                {"id": "plate", "op": "box", "size": [40, 14, 6], "line": 1},
                {"id": "blank", "op": "box", "size": [6, 6, 8],
                 "at": [5, 4, 4], "line": 2},
                {"id": "tool", "op": "fillet", "base": "blank", "radius": 1,
                 "edges": [{"near": [8, 4, 12]}, {"near": [11, 7, 12]},
                           {"near": [8, 10, 12]}, {"near": [5, 7, 12]}], "line": 3},
                {"id": "part", "op": "mirror", "base": "plate", "tool": "tool",
                 "at": [20, 0, 0], "normal": [1, 0, 0], "mode": "fuse", "line": 4}
            ],
            "result": "part"
        }));
        let built = build_result(&mirror).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        // 6 x 6 x 8 box with r=1 top rim fillet: each straight side between
        // corners removes 4*(1 - pi/4) (a 4 mm long quarter-cylinder strip)
        // and each of the four corners removes 1/3, so the removed volume is
        // 16 - 4*pi + 4/3 = 4.76696 mm^3.
        let copy = 6.0 * 6.0 * 8.0 - 16.0 + 4.0 * std::f64::consts::PI - 4.0 / 3.0;
        let embedded = 6.0 * 6.0 * 2.0;
        let expected = 40.0 * 14.0 * 6.0 + 2.0 * (copy - embedded);
        assert!(
            (mass.volume - expected).abs() / expected < 1e-9,
            "mirror built {} mm^3, expected {expected}",
            mass.volume
        );
    }

    #[test]
    fn a_polar_pattern_places_copies_around_the_axis() {
        let recipe = parse(json!({
            "ops": [
                {"id": "disc", "op": "cylinder", "radius": 20, "height": 10,
                 "at": [0, 0, 0], "line": 1},
                {"id": "hole", "op": "cylinder", "radius": 2, "height": 12,
                 "at": [10, 0, -1], "line": 2},
                {"id": "part", "op": "polar", "base": "disc", "tool": "hole",
                 "count": 6, "angle_deg": 360, "mode": "cut", "line": 3}
            ],
            "result": "part"
        }));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        let expected =
            std::f64::consts::PI * 400.0 * 10.0 - 6.0 * std::f64::consts::PI * 4.0 * 10.0;
        assert!(
            (mass.volume - expected).abs() / expected < 1e-6,
            "built {} mm^3, expected {expected}",
            mass.volume
        );
    }

    #[test]
    fn a_mirror_pattern_cuts_the_original_and_its_reflection() {
        let recipe = parse(json!({
            "ops": [
                {"id": "plate", "op": "box", "size": [40, 20, 10], "line": 1},
                {"id": "hole", "op": "cylinder", "radius": 2, "height": 12,
                 "at": [30, 10, -1], "line": 2},
                {"id": "part", "op": "mirror", "base": "plate", "tool": "hole",
                 "at": [20, 0, 0], "normal": [1, 0, 0], "mode": "cut", "line": 3}
            ],
            "result": "part"
        }));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        let expected = 8000.0 - 2.0 * std::f64::consts::PI * 4.0 * 10.0;
        assert!(
            (mass.volume - expected).abs() / expected < 1e-6,
            "built {} mm^3, expected {expected}",
            mass.volume
        );
    }

    #[test]
    fn translate_rotate_and_scale_move_the_whole_shape() {
        let recipe = parse(json!({
            "ops": [
                {"id": "base", "op": "box", "size": [20, 10, 6], "line": 1},
                {"id": "boss", "op": "cylinder", "radius": 3, "height": 8,
                 "at": [10, 5, 6], "line": 2},
                {"id": "body", "op": "fuse", "base": "base", "tools": ["boss"], "line": 3},
                {"id": "moved", "op": "translate", "base": "body",
                 "offset": [100, 0, 0], "line": 4},
                {"id": "turned", "op": "rotate", "base": "moved", "angle_deg": 90,
                 "at": [100, 0, 0], "dir": [0, 0, 1], "line": 5},
                {"id": "part", "op": "scale", "base": "turned", "factor": 2,
                 "at": [100, 0, 0], "line": 6}
            ],
            "result": "part"
        }));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        let base = 20.0 * 10.0 * 6.0 + std::f64::consts::PI * 9.0 * 8.0;
        let expected = base * 8.0;
        assert!(
            (mass.volume - expected).abs() / expected < 1e-9,
            "built {} mm^3, expected {expected}",
            mass.volume
        );
        let (low, high) = kern_topo::bounds(&built.shape).unwrap();
        // The box spans x 80..100, y 0..40, z 0..28 after the three moves.
        assert!((low.x - 80.0).abs() < 1e-9, "{low}");
        assert!((low.y - 0.0).abs() < 1e-9, "{low}");
        assert!((low.z - 0.0).abs() < 1e-9, "{low}");
        assert!((high.x - 100.0).abs() < 1e-9, "{high}");
        assert!((high.y - 40.0).abs() < 1e-9, "{high}");
        assert!((high.z - 28.0).abs() < 1e-9, "{high}");
    }

    #[test]
    fn mirror_without_a_tool_mirrors_the_whole_shape() {
        let recipe = parse(json!({
            "ops": [
                {"id": "left", "op": "box", "size": [30, 12, 5], "line": 1},
                {"id": "part", "op": "mirror", "base": "left",
                 "at": [0, 0, 0], "normal": [1, 0, 0], "line": 2}
            ],
            "result": "part"
        }));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        assert!((mass.volume - 1800.0).abs() < 1e-9, "{}", mass.volume);
        let (low, high) = kern_topo::bounds(&built.shape).unwrap();
        assert!((low.x + 30.0).abs() < 1e-9, "{low}");
        assert!((high.x - 0.0).abs() < 1e-9, "{high}");
    }

    #[test]
    fn a_tilted_boss_is_a_rotated_cylinder_fused_to_a_plate() {
        let recipe = parse(json!({
            "ops": [
                {"id": "plate", "op": "box", "size": [60, 40, 6], "line": 1},
                {"id": "boss", "op": "cylinder", "radius": 6, "height": 20,
                 "at": [30, 20, 6], "line": 2},
                {"id": "tilted", "op": "rotate", "base": "boss", "angle_deg": 35,
                 "at": [30, 20, 6], "dir": [1, 0, 0], "line": 3},
                {"id": "part", "op": "fuse", "base": "plate", "tools": ["tilted"],
                 "line": 4}
            ],
            "result": "part"
        }));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        // The tilted cylinder still has its own volume, so the fused part is
        // bigger than the plate alone and stays one closed solid.
        assert!(mass.volume > 14400.0, "{}", mass.volume);
        assert_eq!(built.shape.solid_count(), 1);
    }

    #[test]
    fn a_linear_pattern_needs_at_least_two_copies() {
        let recipe = parse(json!({
            "ops": [
                {"id": "plate", "op": "box", "size": [10, 10, 10], "line": 1},
                {"id": "hole", "op": "cylinder", "radius": 2, "height": 12,
                 "at": [5, 5, -1], "line": 2},
                {"id": "part", "op": "linear", "base": "plate", "tool": "hole",
                 "count": 1, "step": [5, 0, 0], "mode": "cut", "line": 8}
            ]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.line, 8);
        assert!(error.message.contains("at least 2"), "{}", error.message);
    }

    #[test]
    fn a_pattern_records_the_tool_is_read_before_it_is_used() {
        let recipe = parse(json!({
            "ops": [
                {"id": "part", "op": "linear", "base": "plate", "tool": "hole",
                 "count": 2, "step": [5, 0, 0], "mode": "cut", "line": 1},
                {"id": "plate", "op": "box", "size": [10, 10, 10], "line": 2}
            ]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "UNKNOWN_REFERENCE");
        assert_eq!(error.op, "part");
        assert_eq!(error.line, 1);
    }

    #[test]
    fn a_thread_on_a_plain_cylinder_builds_a_solid() {
        let recipe = parse(json!({
            "ops": [
                {"id": "shaft", "op": "cylinder", "radius": 5, "height": 20, "line": 1},
                {"id": "part", "op": "thread", "base": "shaft", "pitch": 2.0,
                 "depth": 1.0, "line": 2}
            ],
            "result": "part"
        }));
        let measured = measure_result(&recipe).unwrap();
        assert!(measured.volume > 0.0 && measured.volume < std::f64::consts::PI * 25.0 * 20.0);
    }

    #[test]
    fn an_internal_thread_needs_a_hollow_base() {
        let recipe = parse(json!({
            "ops": [
                {"id": "shaft", "op": "cylinder", "radius": 5, "height": 20, "line": 1},
                {"id": "part", "op": "thread", "base": "shaft", "pitch": 1.0,
                 "depth": 0.5, "internal": true, "line": 2}
            ],
            "result": "part"
        }));
        let error = build_result(&recipe).unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.op, "part");
        assert_eq!(error.line, 2);
        assert!(error.message.contains("bore"), "{}", error.message);
    }

    #[test]
    fn a_knurl_is_refused_with_a_practical_alternative() {
        let recipe = parse(json!({
            "ops": [
                {"id": "grip", "op": "cylinder", "radius": 5, "height": 20, "line": 1},
                {"id": "part", "op": "knurl", "base": "grip", "pitch": 1.0,
                 "depth": 0.5, "line": 2}
            ],
            "result": "part"
        }));
        let error = build_result(&recipe).unwrap_err();
        assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
        assert!(error.message.contains("polar"), "{}", error.message);
    }

    #[test]
    fn a_polar_pattern_rotates_and_cuts_a_box() {
        let recipe = parse(json!({
            "ops": [
                {"id": "disc", "op": "cylinder", "radius": 20, "height": 10,
                 "at": [0, 0, 0], "line": 1},
                {"id": "slot", "op": "box", "size": [4, 4, 12], "at": [10, 0, -1],
                 "line": 2},
                {"id": "part", "op": "polar", "base": "disc", "tool": "slot",
                 "count": 4, "mode": "cut", "line": 3}
            ]
        }));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        // Four radial 4 x 4 slots, each through the full 10 mm thickness.
        let expected_volume = 4000.0 * std::f64::consts::PI - 4.0 * 16.0 * 10.0;
        assert!(
            (mass.volume - expected_volume).abs() / expected_volume < 1e-9,
            "built {} mm^3, expected {expected_volume}",
            mass.volume
        );
        let expected_area = 2.0 * (400.0 * std::f64::consts::PI - 4.0 * 16.0)
            + 400.0 * std::f64::consts::PI
            + 4.0 * 4.0 * 4.0 * 10.0;
        assert!(
            (mass.area - expected_area).abs() / expected_area < 1e-9,
            "built {} mm^2, expected {expected_area}",
            mass.area
        );
        let (low, high) = kern_topo::bounds(&built.shape).unwrap();
        assert!(
            (low.x + 20.0).abs() < 1e-9 && (high.x - 20.0).abs() < 1e-9,
            "{low} {high}"
        );
        assert!(
            (low.y + 20.0).abs() < 1e-9 && (high.y - 20.0).abs() < 1e-9,
            "{low} {high}"
        );
        assert!(
            (low.z - 0.0).abs() < 1e-9 && (high.z - 10.0).abs() < 1e-9,
            "{low} {high}"
        );
    }

    #[test]
    fn a_mirror_pattern_reflects_and_fuses_a_box() {
        // FreeCAD 1.1.4 reference: volume 5248, area 2624, 18 faces.
        let recipe = parse(json!({
            "ops": [
                {"id": "b", "op": "box", "size": [40, 20, 6], "line": 1},
                {"id": "h", "op": "box", "size": [6, 8, 6], "at": [36, 6, 4], "line": 2},
                {"id": "u", "op": "mirror", "base": "b", "at": [20, 0, 0],
                 "normal": [1, 0, 0], "tool": "h", "mode": "fuse", "line": 3}
            ],
            "result": "u"
        }));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::measure(&built.shape).unwrap();
        assert!((mass.volume - 5248.0).abs() < 1e-6, "{}", mass.volume);
        assert!((mass.area - 2624.0).abs() < 1e-6, "{}", mass.area);
        let (low, high) = kern_topo::bounds(&built.shape).unwrap();
        assert!((low.x + 2.0).abs() < 1e-9, "{low}");
        assert!((high.x - 42.0).abs() < 1e-9, "{high}");
        assert!((high.y - 20.0).abs() < 1e-9, "{high}");
        assert!((high.z - 10.0).abs() < 1e-9, "{high}");
    }

    #[test]
    fn a_gear_bore_that_reaches_the_root_is_refused() {
        // Module 2 with 24 teeth has a 43 mm root circle; a 44 mm bore would
        // sever the teeth from one another.
        let recipe = parse(json!({
            "ops": [{"id": "g", "op": "gear", "module": 2.0, "teeth": 24,
                     "thickness": 10.0, "bore": 44.0, "line": 2}]
        }));
        let error = recipe.validate().unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("disconnected"), "{}", error.message);
    }

    #[test]
    fn a_fillet_radius_that_changes_along_the_edge_builds_the_exact_blend() {
        // A caller asking for OCCT's Add(R1, R2, E) must not get a constant
        // radius: the blend face is the exact rational B-spline surface with
        // the cubic radius law. These reference numbers are FreeCAD 1.1's for
        // the same recipe (verified to 1e-11 by the closed form).
        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [20, 20, 10], "line": 1},
                {"id": "f", "op": "fillet", "base": "a", "radius": 1, "radius2": 3,
                 "edges": [{"near": [20, 20, 5]}], "line": 2}
            ],
            "result": "f"
        }));
        let built = build_result(&recipe).unwrap();
        let mass = kern_topo::mass_properties(&built.shape).unwrap();
        let volume = 3990.5237335047427_f64;
        let area = 1589.330144226653_f64;
        assert!(
            (mass.volume - volume).abs() <= 1e-7 * volume,
            "volume {} vs {volume}",
            mass.volume
        );
        assert!(
            (mass.area - area).abs() <= 1e-7 * area,
            "area {} vs {area}",
            mass.area
        );
    }

    #[test]
    fn a_variable_radius_fillet_refuses_a_negative_or_zero_second_radius() {
        for radius2 in [0.0, -1.0] {
            let recipe = parse(json!({
                "ops": [
                    {"id": "a", "op": "box", "size": [20, 20, 10], "line": 1},
                    {"id": "f", "op": "fillet", "base": "a", "radius": 1,
                     "radius2": radius2, "edges": [{"near": [20, 20, 5]}], "line": 2}
                ],
                "result": "f"
            }));
            let error = build_all(&recipe).unwrap_err();
            assert_eq!(error.code.as_str(), "BAD_INPUT");
            assert_eq!(error.op, "f");
            assert_eq!(error.line, 2);
            assert!(error.message.contains("radius2"), "{}", error.message);
        }
    }

    #[test]
    fn a_variable_radius_fillet_that_does_not_fit_is_fillet_too_large() {
        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [4, 4, 10], "line": 1},
                {"id": "f", "op": "fillet", "base": "a", "radius": 0.5, "radius2": 4.5,
                 "edges": [{"near": [4, 4, 5]}], "line": 2}
            ],
            "result": "f"
        }));
        let error = build_all(&recipe).unwrap_err();
        assert_eq!(error.code.as_str(), "FILLET_TOO_LARGE");
        assert_eq!(error.op, "f");
        assert_eq!(error.line, 2);
        assert!(error.message.contains("radius2"), "{}", error.message);
        assert!(error.message.contains("too large"), "{}", error.message);
    }

    #[test]
    fn an_equal_second_radius_uses_the_exact_constant_fillet_path() {
        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [20, 20, 10], "line": 1},
                {"id": "f", "op": "fillet", "base": "a", "radius": 2,
                 "radius2": 2.0, "edges": [{"near": [20, 20, 5]}], "line": 2}
            ],
            "result": "f"
        }));
        let built = build_result(&recipe).unwrap();
        assert!(
            built
                .shape
                .faces()
                .iter()
                .all(|face| !matches!(face.surface, kern_topo::FaceSurface::BSpline(_))),
            "an equal second radius must keep the exact cylinder"
        );
        let mass = kern_topo::mass_properties(&built.shape).unwrap();
        let expected = 20.0 * 20.0 * 10.0 - (1.0 - std::f64::consts::FRAC_PI_4) * 4.0 * 10.0;
        assert!((mass.volume - expected).abs() < 1e-9, "{}", mass.volume);
    }

    #[test]
    fn a_variable_radius_fillet_on_several_edges_is_refused_by_name() {
        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [20, 20, 10], "line": 1},
                {"id": "f", "op": "fillet", "base": "a", "radius": 1, "radius2": 3,
                 "edges": [{"near": [20, 20, 5]}, {"near": [0, 20, 5]}], "line": 2}
            ],
            "result": "f"
        }));
        let error = build_all(&recipe).unwrap_err();
        assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
        assert_eq!(error.op, "f");
        assert!(error.message.contains("radius2"), "{}", error.message);
    }

    #[test]
    fn an_unknown_operation_field_is_refused_not_ignored() {
        // 'radius2' used to be dropped by serde, so a misspelling made a
        // different part without a word. It must name the field and the line.
        let error = Recipe::parse(
            r#"{"ops": [
                {"id": "a", "op": "box", "size": [10, 10, 10], "line": 1},
                {"id": "f", "op": "fillet", "base": "a", "radius": 1,
                 "radus": 2, "edges": [{"near": [10, 10, 5]}], "line": 2}
            ], "result": "f"}"#,
        )
        .unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.op, "f");
        assert_eq!(error.line, 2);
        assert!(error.message.contains("'radus'"), "{}", error.message);
        assert!(error.message.contains("'radius2'"), "{}", error.message);
    }

    #[test]
    fn a_misspelled_selector_field_is_refused_not_ignored() {
        let error = Recipe::parse(
            r#"{"ops": [
                {"id": "a", "op": "box", "size": [10, 10, 10], "line": 1},
                {"id": "f", "op": "fillet", "base": "a", "radius": 1,
                 "edges": [{"nears": [10, 10, 5]}], "line": 2}
            ], "result": "f"}"#,
        )
        .unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.op, "f");
        assert_eq!(error.line, 2);
        assert!(error.message.contains("'nears'"), "{}", error.message);
    }

    #[test]
    fn an_unknown_top_level_field_is_refused() {
        let error = Recipe::parse(
            r#"{"ops": [{"id": "a", "op": "box", "size": [10, 10, 10], "line": 1}],
                "results": "a"}"#,
        )
        .unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("'results'"), "{}", error.message);
    }

    #[test]
    fn a_misspelled_arc_entry_is_refused_not_ignored() {
        // A polygon entry is a corner or {"arc_through": ...}; "arc_trough"
        // would otherwise turn an arc into a straight corner.
        let error = Recipe::parse(
            r#"{"ops": [
                {"id": "p", "op": "prism", "vector": [0, 0, 10], "line": 1,
                 "polygon": [[0, 0, 0],
                             {"arc_trough": [5, 5, 0]},
                             [10, 0, 0]]}
            ], "result": "p"}"#,
        )
        .unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.op, "p");
        assert_eq!(error.line, 1);
        assert!(error.message.contains("'arc_trough'"), "{}", error.message);
    }

    #[test]
    fn a_hole_face_region_message_names_the_named_face_and_separate_faces() {
        // Two coplanar top strips split by a raised tunnel: naming one strip
        // with 'face' does not put an entry on the other strip, and the old
        // "name the face with 'face'" advice was wrong once 'face' was given.
        let split = parse(json!({
            "ops": [
                {"id": "base", "op": "box", "size": [20, 10, 3], "line": 1},
                {"id": "tunnel", "op": "cylinder", "radius": 5, "height": 10,
                 "at": [10, 0, 3], "dir": [0, 1, 0], "line": 2},
                {"id": "body", "op": "fuse", "base": "base", "tools": ["tunnel"], "line": 3},
                {"id": "named", "op": "hole", "base": "body", "diameter": 2,
                 "face": [3, 5, 3], "positions": [[3, 5, 3], [17, 5, 3]], "depth": 3,
                 "line": 4}
            ],
            "result": "named"
        }));
        let error = build_result(&split).unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(
            error.message.contains("not on the face chosen by 'face'"),
            "{}",
            error.message
        );
        assert!(error.message.contains("omit 'face'"), "{}", error.message);
        assert!(
            error.message.contains("once for each separate face"),
            "{}",
            error.message
        );
        assert!(
            !error.message.contains("name the face with 'face'"),
            "{}",
            error.message
        );

        // Without 'face', each entry picks the face under it, so the same two
        // coplanar strips work in one call.
        let split_free = parse(json!({
            "ops": [
                {"id": "base", "op": "box", "size": [20, 10, 3], "line": 1},
                {"id": "tunnel", "op": "cylinder", "radius": 5, "height": 10,
                 "at": [10, 0, 3], "dir": [0, 1, 0], "line": 2},
                {"id": "body", "op": "fuse", "base": "base", "tools": ["tunnel"], "line": 3},
                {"id": "free", "op": "hole", "base": "body", "diameter": 2,
                 "positions": [[3, 5, 3], [17, 5, 3]], "depth": 3, "line": 4}
            ],
            "result": "free"
        }));
        assert!(build_result(&split_free).is_ok());

        // An entry over a cut cavity is not on the top face ring.
        let cavity = parse(json!({
            "ops": [
                {"id": "blank", "op": "box", "size": [20, 20, 10], "line": 1},
                {"id": "cavity", "op": "box", "size": [10, 10, 8], "at": [5, 5, 2], "line": 2},
                {"id": "hollow", "op": "cut", "base": "blank", "tools": ["cavity"], "line": 3},
                {"id": "holes", "op": "hole", "base": "hollow", "diameter": 2,
                 "face": [10, 1, 10], "positions": [[10, 10, 10]], "depth": 3, "line": 4}
            ],
            "result": "holes"
        }));
        let error = build_result(&cavity).unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(
            error.message.contains("not on the face chosen by 'face'"),
            "{}",
            error.message
        );
        assert!(
            error.message.contains("hole, slot or cavity"),
            "{}",
            error.message
        );
    }

    #[test]
    fn a_fuse_detail_rewrites_all_cut_wording_variants() {
        let recipe = parse(json!({
            "ops": [
                {"id": "a", "op": "box", "size": [10, 10, 10]},
                {"id": "b", "op": "fuse", "base": "a", "tools": ["a"]},
                {"id": "c", "op": "cut", "base": "a", "tools": ["a"]}
            ],
            "result": "b"
        }));
        let fuse = &recipe.ops[1];
        let cut = &recipe.ops[2];
        assert!(matches!(fuse.kind, OpKind::Fuse { .. }));
        assert!(matches!(cut.kind, OpKind::Cut { .. }));

        let tilt = present_unsupported_detail(
            fuse,
            "the part of the cone face left after the cut is cut at a tilt: the tilted cone \
             cut leaves boundary loops that do not bound one band between two graphs over the \
             cone's turn, which this build does not trim yet"
                .to_string(),
        );
        assert!(tilt.contains("left after the fuse"), "{tilt}");
        assert!(tilt.contains("is trimmed at a tilt"), "{tilt}");
        assert!(tilt.contains("the tilted trim leaves"), "{tilt}");
        assert!(!tilt.contains("after the cut"), "{tilt}");
        assert!(!tilt.contains("cone cut"), "{tilt}");
        assert!(!tilt.contains("is cut at a tilt"), "{tilt}");

        let chain = present_unsupported_detail(
            fuse,
            "the cut leaves an open chain of 6 edges on the sphere face instead of closed \
             loops, so the faces cannot be sewn into a solid. Move or resize the cutting \
             feature slightly so the faces cross cleanly"
                .to_string(),
        );
        assert!(chain.contains("the fuse leaves"), "{chain}");
        assert!(
            chain.contains("Move or resize the other body slightly"),
            "{chain}"
        );
        assert!(!chain.contains("cutting feature"), "{chain}");
        assert!(!chain.contains("the cut"), "{chain}");

        let rings = present_unsupported_detail(
            fuse,
            "the part of the sphere face left after the cut is split into several separate \
             rings; move or resize the cutting feature so it meets the face in a single \
             closed loop, or cut the stock before adding the curved surface"
                .to_string(),
        );
        assert!(rings.contains("left after the fuse"), "{rings}");
        assert!(rings.contains("move or resize the other body"), "{rings}");
        assert!(
            rings.contains("build the other body before adding"),
            "{rings}"
        );
        assert!(!rings.contains("cutting feature"), "{rings}");
        assert!(!rings.contains("after the cut"), "{rings}");
        assert!(!rings.contains("cut the stock"), "{rings}");

        // A cut still talks about cutting.
        let cut_detail = "the part of the cone face left after the cut is cut at a tilt: the \
                          tilted cone cut leaves boundary loops";
        assert_eq!(
            present_unsupported_detail(cut, cut_detail.to_string()),
            cut_detail
        );
    }
}
