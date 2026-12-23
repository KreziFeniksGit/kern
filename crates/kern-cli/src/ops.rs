//! `kern ops`: the recipe language, described from the parser's own op table.
//!
//! Every operation `kern-script` accepts has one entry here: its parameters
//! (name, type, required or optional, units, one-line meaning) and one or more
//! complete minimal recipes that pass `kern validate`. The integration tests compare
//! this table with `kern_script::OPERATIONS`, so adding an operation or field
//! to the parser without describing it fails the test suite.

use std::ffi::OsString;
use std::process::ExitCode;

use serde_json::{Map, Value, json};

use super::{CliError, emit_json, usage_error};

/// One parameter of a recipe operation (or of a selector).
struct ParamSpec {
    name: &'static str,
    ty: &'static str,
    required: bool,
    units: &'static str,
    meaning: &'static str,
    /// The default as JSON text, when the field has one.
    default: Option<&'static str>,
}

/// One recipe operation and its minimal valid example.
struct OpSpec {
    name: &'static str,
    /// `"build"` when this build makes the shape, `"refusal"` when the op is
    /// accepted by the parser only to answer NOT_IMPLEMENTED by name.
    status: &'static str,
    summary: &'static str,
    params: &'static [ParamSpec],
    /// A complete recipe, as JSON text, that validates for this operation.
    example: &'static str,
    /// Further complete recipes that show a common shape this op is used for.
    extra_examples: &'static [&'static str],
}

const fn req(
    name: &'static str,
    ty: &'static str,
    units: &'static str,
    meaning: &'static str,
) -> ParamSpec {
    ParamSpec {
        name,
        ty,
        required: true,
        units,
        meaning,
        default: None,
    }
}

const fn opt(
    name: &'static str,
    ty: &'static str,
    units: &'static str,
    meaning: &'static str,
) -> ParamSpec {
    ParamSpec {
        name,
        ty,
        required: false,
        units,
        meaning,
        default: None,
    }
}

const fn def(
    name: &'static str,
    ty: &'static str,
    units: &'static str,
    default: &'static str,
    meaning: &'static str,
) -> ParamSpec {
    ParamSpec {
        name,
        ty,
        required: false,
        units,
        meaning,
        default: Some(default),
    }
}

const VEC3: &str = "[number, number, number]";
const ID: &str = "id";
const MM: &str = "mm";
const DEG: &str = "deg";
const DIRECTION: &str = "direction";

/// Fields shared by every operation: `id`, `line` and the `op` tag itself.
const COMMON_PARAMETERS: &[ParamSpec] = &[
    req(
        "id",
        "string",
        "name",
        "unique name for this shape; later operations and `result` refer to it",
    ),
    opt(
        "line",
        "integer",
        "line number",
        "script line echoed in errors when given; when omitted, errors have no \"line\" key (not 0)",
    ),
];

/// Fields of a selector object in `edges`, `open_faces` and `mirror`-blend lists.
const SELECTOR_FIELDS: &[ParamSpec] = &[
    opt(
        "near",
        VEC3,
        MM,
        "a point on exactly one edge (or, for shell and draft, one face); that entity is selected",
    ),
    opt(
        "face",
        VEC3,
        MM,
        "a point on a face: fillet/chamfer select all its edges, shell opens it, draft rotates it, and an asymmetric chamfer measures from it",
    ),
    opt(
        "all_edges",
        "boolean",
        "true/false",
        "select every edge of the shape (fillet and chamfer only; not allowed for shell, draft, or an asymmetric chamfer)",
    ),
    opt(
        "reference",
        VEC3,
        MM,
        "for a two-distance or angle chamfer with a `near` edge: a point on the face the first distance is measured from",
    ),
];

const BOX_PARAMS: &[ParamSpec] = &[
    req(
        "size",
        VEC3,
        MM,
        "width along x, depth along y and height along z; each > 0",
    ),
    def(
        "at",
        VEC3,
        MM,
        "[0, 0, 0]",
        "corner of the box with the smallest x, y and z",
    ),
];

const CYLINDER_PARAMS: &[ParamSpec] = &[
    req("radius", "number", MM, "base-circle radius (> 0)"),
    req("height", "number", MM, "length along `dir` (> 0)"),
    def("at", VEC3, MM, "[0, 0, 0]", "centre of the base circle"),
    def(
        "dir",
        VEC3,
        DIRECTION,
        "[0, 0, 1]",
        "axis direction (non-zero)",
    ),
];

const SPHERE_PARAMS: &[ParamSpec] = &[
    req("radius", "number", MM, "sphere radius (> 0)"),
    def("at", VEC3, MM, "[0, 0, 0]", "centre of the sphere"),
];

const CONE_PARAMS: &[ParamSpec] = &[
    req(
        "radius1",
        "number",
        MM,
        "radius of the base circle at `at` (> 0)",
    ),
    req(
        "radius2",
        "number",
        MM,
        "radius at the far end after `height`; 0 makes a sharp cone",
    ),
    req(
        "height",
        "number",
        MM,
        "distance from the base circle to the far end along `dir` (> 0)",
    ),
    def("at", VEC3, MM, "[0, 0, 0]", "centre of the base circle"),
    def(
        "dir",
        VEC3,
        DIRECTION,
        "[0, 0, 1]",
        "axis from `radius1` to `radius2` (non-zero)",
    ),
];

const TORUS_PARAMS: &[ParamSpec] = &[
    req(
        "radius1",
        "number",
        MM,
        "distance from the axis to the centre of the tube (> 0)",
    ),
    req("radius2", "number", MM, "tube radius (> 0)"),
    def("at", VEC3, MM, "[0, 0, 0]", "centre of the torus"),
    def(
        "dir",
        VEC3,
        DIRECTION,
        "[0, 0, 1]",
        "axis direction (non-zero)",
    ),
];

const PRISM_PARAMS: &[ParamSpec] = &[
    req(
        "vector",
        VEC3,
        MM,
        "extrusion vector; the polygon is swept by this displacement",
    ),
    req(
        "polygon",
        "[corner, ...]",
        "mm points",
        "closed simple planar outline in order: [x, y, z] corners, with optional {\"arc_through\": [x, y, z]} between corners for circular arcs; at least 3 corners (2 with arcs); corners must not repeat and sides must not cross",
    ),
];

const REVOLVE_PARAMS: &[ParamSpec] = &[
    req(
        "angle_deg",
        "number",
        DEG,
        "sweep angle; use 360 for a closed solid",
    ),
    req(
        "polygon",
        "[corner, ...]",
        "mm points",
        "closed simple planar outline in order: [x, y, z] corners, with optional {\"arc_through\": [x, y, z]} between corners for circular arcs; at least 3 corners (2 with arcs); corners must not repeat and sides must not cross, and every corner must lie on one side of the axis (for the default z axis, x >= 0; x = 0 touches the axis)",
    ),
    def(
        "at",
        VEC3,
        MM,
        "[0, 0, 0]",
        "a point on the axis of revolution",
    ),
    def(
        "dir",
        VEC3,
        DIRECTION,
        "[0, 0, 1]",
        "axis direction (non-zero)",
    ),
];

const HOLE_PARAMS: &[ParamSpec] = &[
    req("base", ID, "id", "id of an earlier shape to drill"),
    req("diameter", "number", MM, "hole diameter (> 0)"),
    opt(
        "at",
        VEC3,
        MM,
        "one entry point on the face to drill from; give `at` or `positions`, not both",
    ),
    opt(
        "positions",
        "[[x, y, z], ...]",
        MM,
        "several entry points on the entry face; give `positions` or `at`, not both",
    ),
    opt(
        "face",
        VEC3,
        MM,
        "a point on the entry face, to choose the face when an entry point lies on a shared edge",
    ),
    opt(
        "dir",
        VEC3,
        DIRECTION,
        "inward hole axis; defaults to the entry face's inward normal",
    ),
    opt(
        "depth",
        "number",
        MM,
        "drilled depth from the entry point. Omit to cut through EVERY solid wall along `dir`, including the far wall of a hollow shell; give `depth` (for example the wall thickness) to cut only the entry wall",
    ),
    opt(
        "counterbore",
        "{\"diameter\": number, \"depth\": number}",
        MM,
        "wider cylindrical step at the entry face: diameter > hole diameter, depth > 0 and less than the hole depth when that is given",
    ),
    opt(
        "countersink",
        "{\"diameter\": number, \"angle_deg\": number}",
        "mm, deg",
        "conical step at the entry face: diameter > hole diameter, included angle greater than 0 and less than 180 (90 is usual)",
    ),
];

const SLOT_PARAMS: &[ParamSpec] = &[
    req(
        "base",
        ID,
        "id",
        "id of an earlier shape with a planar entry face to cut",
    ),
    req(
        "from",
        VEC3,
        MM,
        "centre of the first semicircular end, NOT the overall end: the cut extends width/2 beyond it, so overall length = distance(from,to) + width. For a 20 mm slot spanning x=30..50 with width 6, use from x=33",
    ),
    req(
        "to",
        VEC3,
        MM,
        "centre of the second semicircular end on the same face, NOT the overall end; overall length = |to - from| + width, and `to` must differ from `from` (for a slot spanning x=30..50 with width 6, use to x=47)",
    ),
    req(
        "width",
        "number",
        MM,
        "slot width across, the diameter of the rounded ends (> 0); the cut extends width/2 beyond each end-centre",
    ),
    opt(
        "depth",
        "number",
        MM,
        "cut depth from the face. Omit to cut through EVERY solid wall along `dir`, including the far wall of a hollow shell; give `depth` (for example the wall thickness) to cut only the entry wall",
    ),
    opt(
        "dir",
        VEC3,
        DIRECTION,
        "inward cut axis; defaults to the entry face's inward normal",
    ),
];

const GEAR_PARAMS: &[ParamSpec] = &[
    req(
        "module",
        "number",
        MM,
        "gear module: pitch diameter = module * teeth (> 0)",
    ),
    req(
        "teeth",
        "integer",
        "teeth",
        "number of teeth (at least 4; 17 or more is manufacturable)",
    ),
    req(
        "thickness",
        "number",
        MM,
        "extrusion length along `dir` (> 0)",
    ),
    def(
        "pressure_angle_deg",
        "number",
        DEG,
        "20",
        "pressure angle between 0 and 45",
    ),
    opt(
        "bore",
        "number",
        MM,
        "diameter of a central hole; omit for a solid gear; must stay inside the root circle",
    ),
    def("at", VEC3, MM, "[0, 0, 0]", "centre of the bottom face"),
    def(
        "dir",
        VEC3,
        DIRECTION,
        "[0, 0, 1]",
        "axis direction (non-zero)",
    ),
];

const LINEAR_PARAMS: &[ParamSpec] = &[
    req(
        "base",
        ID,
        "id",
        "id of an earlier shape to cut or fuse into",
    ),
    req(
        "tool",
        ID,
        "id",
        "id of an earlier primitive to repeat: any primitive (box, cylinder, sphere, cone, torus, prism, revolve or gear); `polar` and `mirror` accept a box tool as an exact prism but refuse a gear tool (tooth phase needs a frame)",
    ),
    req(
        "count",
        "integer",
        "count",
        "number of copies, from 2 to 1000",
    ),
    req(
        "step",
        VEC3,
        MM,
        "offset from one copy to the next; copy i sits at tool + i * step (non-zero)",
    ),
    req(
        "mode",
        "\"cut\" | \"fuse\"",
        "mode",
        "subtract the copies from `base` (cut) or add the WHOLE copy solid (fuse): fuse adds the entire tool, including into any hollow cavity, so fuse ribs/bosses onto the solid blank before cutting the cavity or trim the tool",
    ),
];

const POLAR_PARAMS: &[ParamSpec] = &[
    req(
        "base",
        ID,
        "id",
        "id of an earlier shape to cut or fuse into",
    ),
    req(
        "tool",
        ID,
        "id",
        "id of an earlier primitive to repeat: any primitive. A box tool is rotated or reflected as an exact prism; a gear tool is refused by polar and mirror (a gear needs a fixed tooth frame): use a prism or cylinder instead, or write the copies as separate operations",
    ),
    req(
        "count",
        "integer",
        "count",
        "number of copies, from 2 to 1000",
    ),
    def(
        "angle_deg",
        "number",
        DEG,
        "360",
        "total arc spread over the copies: 360 divides by count, a partial arc by count - 1; non-zero, magnitude at most 360",
    ),
    def("at", VEC3, MM, "[0, 0, 0]", "a point on the rotation axis"),
    def(
        "dir",
        VEC3,
        DIRECTION,
        "[0, 0, 1]",
        "rotation axis direction (non-zero)",
    ),
    req(
        "mode",
        "\"cut\" | \"fuse\"",
        "mode",
        "subtract the rotated copies from `base` (cut) or add the WHOLE rotated copy solid (fuse): fuse adds the entire tool, including into any hollow cavity, so fuse ribs/bosses onto the solid blank before cutting the cavity or trim the tool",
    ),
];

const MIRROR_PARAMS: &[ParamSpec] = &[
    req("base", ID, "id", "id of an earlier shape"),
    opt(
        "tool",
        ID,
        "id",
        "id of an earlier primitive to mirror and cut or fuse into `base`; omit to mirror `base` itself. Same tool shapes as `polar`: a box tool is mirrored as an exact prism and a gear tool is refused; fuse adds the whole tool solid",
    ),
    def("at", VEC3, MM, "[0, 0, 0]", "a point on the mirror plane"),
    req(
        "normal",
        VEC3,
        DIRECTION,
        "normal of the mirror plane (non-zero)",
    ),
    def(
        "mode",
        "\"cut\" | \"fuse\"",
        "mode",
        "\"cut\"",
        "with a `tool`: subtract the tool and its image from `base` (cut) or add them (fuse); unused without a tool",
    ),
];

const TRANSLATE_PARAMS: &[ParamSpec] = &[
    req("base", ID, "id", "id of an earlier shape to move"),
    req("offset", VEC3, MM, "translation vector [dx, dy, dz]"),
];

const ROTATE_PARAMS: &[ParamSpec] = &[
    req("base", ID, "id", "id of an earlier shape to turn"),
    req(
        "angle_deg",
        "number",
        DEG,
        "counter-clockwise rotation angle by the right-hand rule",
    ),
    def("at", VEC3, MM, "[0, 0, 0]", "a point on the rotation axis"),
    def(
        "dir",
        VEC3,
        DIRECTION,
        "[0, 0, 1]",
        "rotation axis direction (non-zero)",
    ),
];

const SCALE_PARAMS: &[ParamSpec] = &[
    req("base", ID, "id", "id of an earlier shape to scale"),
    req(
        "factor",
        "number",
        "factor",
        "uniform scale factor (> 0); every length is multiplied by it",
    ),
    def("at", VEC3, MM, "[0, 0, 0]", "fixed centre of the scaling"),
];

const THREAD_PARAMS: &[ParamSpec] = &[
    req(
        "base",
        ID,
        "id",
        "id of an earlier shape to thread: a plain cylinder for an external thread, or a coaxial tube for an internal one",
    ),
    def("pitch", "number", MM, "1.0", "thread pitch (> 0)"),
    def(
        "depth",
        "number",
        MM,
        "0.5",
        "radial depth of the groove (> 0 and smaller than the cylinder or bore radius)",
    ),
    opt(
        "length",
        "number",
        MM,
        "threaded length from the base's low end along its axis; omit to thread the whole height",
    ),
    def(
        "internal",
        "boolean",
        "true/false",
        "false",
        "true threads the bore of a tube; false threads the outside of a plain cylinder",
    ),
    def(
        "hand",
        "\"right\" | \"left\"",
        "mode",
        "\"right\"",
        "right-hand helix (the usual screw) or left-hand helix",
    ),
    def(
        "profile",
        "\"iso\" | \"square\"",
        "mode",
        "\"iso\"",
        "ISO 60 degree V groove, or a square groove `pitch / 2` wide",
    ),
];

const KNURL_PARAMS: &[ParamSpec] = &[
    req("base", ID, "id", "id of an earlier shape to knurl"),
    def("pitch", "number", MM, "1.0", "knurl pitch (> 0)"),
    def("depth", "number", MM, "0.5", "knurl depth (> 0)"),
];

const CUT_PARAMS: &[ParamSpec] = &[
    req("base", ID, "id", "id of an earlier shape to subtract from"),
    req(
        "tools",
        "[id, ...]",
        "ids",
        "ids of earlier shapes to subtract from `base`; an empty list returns `base` unchanged",
    ),
];

const FUSE_PARAMS: &[ParamSpec] = &[
    req("base", ID, "id", "id of an earlier shape to add to"),
    req(
        "tools",
        "[id, ...]",
        "ids",
        "ids of earlier shapes to add to `base`; an empty list returns `base` unchanged. Every tool is added as its WHOLE solid, including the part inside a hollow cavity: fuse ribs or bosses onto the solid blank before cutting the cavity, or trim the tool; for hollow rings that touch at a face, fuse the solid blanks first and cut the shared bore with `cut`",
    ),
];

const COMMON_PARAMS: &[ParamSpec] = &[
    req("base", ID, "id", "id of an earlier shape"),
    req(
        "tools",
        "[id, ...]",
        "ids",
        "ids of earlier shapes; keep only the volume shared by `base` and every tool",
    ),
];

const FILLET_PARAMS: &[ParamSpec] = &[
    req("base", ID, "id", "id of an earlier shape to round"),
    req(
        "radius",
        "number",
        MM,
        "blend radius applied to every selected edge (> 0 and small enough to fit)",
    ),
    opt(
        "radius2",
        "number",
        MM,
        "second radius at the far end of the selected edge for a variable-radius fillet; built for one straight edge between two planar faces with square ends (omit for a constant radius)",
    ),
    req(
        "edges",
        "[selector, ...]",
        "selectors",
        "at least one selector naming the edges to round (see selector fields)",
    ),
];

const CHAMFER_PARAMS: &[ParamSpec] = &[
    req("base", ID, "id", "id of an earlier shape to bevel"),
    req(
        "distance",
        "number",
        MM,
        "cut distance on the reference face (> 0)",
    ),
    opt(
        "distance2",
        "number",
        MM,
        "second cut distance on the other face beside each edge (> 0); do not give with angle_deg",
    ),
    opt(
        "angle_deg",
        "number",
        DEG,
        "angle from the reference face toward the other face, between 0 and 90; do not give with distance2",
    ),
    req(
        "edges",
        "[selector, ...]",
        "selectors",
        "at least one selector naming the edges; an asymmetric chamfer needs a reference face (`face` or `reference` in the selector)",
    ),
];

const SHELL_PARAMS: &[ParamSpec] = &[
    req("base", ID, "id", "id of an earlier shape to hollow"),
    req(
        "thickness",
        "number",
        MM,
        "wall thickness left after hollowing (> 0)",
    ),
    req(
        "open_faces",
        "[selector, ...]",
        "selectors",
        "at least one selector naming faces to remove; `all_edges` is not allowed",
    ),
];

const DRAFT_PARAMS: &[ParamSpec] = &[
    req("base", ID, "id", "id of an earlier shape to draft"),
    req(
        "angle_deg",
        "number",
        DEG,
        "draft angle in degrees: the final angle each drafted face makes with the pull direction, magnitude less than 90; 0 returns the base unchanged; `reversed` flips the sign",
    ),
    req(
        "faces",
        "[selector, ...]",
        "selectors",
        "at least one selector naming faces to rotate; `all_edges` is not allowed. Planar faces stay planar, coaxial cylinder/cone revolves and prisms with circular holes are rebuilt from their drafted profiles, and a plain cylinder becomes an exact cone or frustum",
    ),
    req(
        "neutral_at",
        VEC3,
        MM,
        "a point on the neutral plane; the drafted faces rotate about their intersection line with this plane",
    ),
    req(
        "neutral_normal",
        VEC3,
        DIRECTION,
        "normal of the neutral plane (non-zero); the neutral plane is one the drafted face keeps at its original position",
    ),
    def(
        "pull",
        VEC3,
        DIRECTION,
        "[0, 0, 1]",
        "pull direction (non-zero); its sign chooses which side the drafted face tilts toward. For a cylinder it must lie along the axis",
    ),
    def(
        "reversed",
        "boolean",
        "true/false",
        "false",
        "true reverses the sign of `angle_deg`",
    ),
];

const LOFT_PARAMS: &[ParamSpec] = &[
    req(
        "sections",
        "[section, ...]",
        "mm points",
        "two or more planar sections, each a closed list of corners in the same direction and in matching order: a polygon of at least 3 [x, y, z] corners, a full circle written from corners with `arc_through` entries, or a mixture. Co-axial circles in ruled mode make an exact cone or cylinder frustum; shifted circles, mixed circle/polygon and twisted polygon sections make B-spline bands, and non-full-circle arcs are refused",
    ),
    opt(
        "ruled",
        "bool",
        "flag",
        "true (default) joins consecutive sections by ruled bands; false builds a smooth loft through 3 or more sections (for two sections both are ruled)",
    ),
];

const SWEEP_PARAMS: &[ParamSpec] = &[
    req(
        "profile",
        "[corner, ...]",
        "mm points",
        "closed planar outline in order: either a polygon of at least 3 [x, y, z] corners with straight sides, or one full circle written from two corners and two `arc_through` entries; a circle is required when the path bends by an arc or `holes` is given. The profile is drawn at the origin and `path[0]` moves it to the path start; for a curved or mitred path, draw a round profile centred at (0,0,0). A closed polygonal sweep needs the profile plane perpendicular to the first run",
    ),
    req(
        "path",
        "[point, ...]",
        "mm points",
        "two or more [x, y, z] corners; straight runs are cut by a mitre plane at each turn. A path may carry any number of circular arcs as `{\"arc_through\": [x, y, z]}` between corners, each tangent to its neighbours (round profile only); the arcs sweep the circle into exact torus pieces. Repeat the first corner at the end to close the path into a ring or loop with no end caps; a closed path of arcs on one circle revolves the profile. The path starts at `path[0]`, where the profile drawn at the origin is moved",
    ),
    opt(
        "holes",
        "[outline, ...]",
        "mm points",
        "for a hollow round tube: one concentric circular hole written like the profile; the tube stays open at both caps; not allowed on a closed path",
    ),
    opt(
        "twist_deg",
        "number",
        "deg",
        "linear twist about the path direction along one straight open run; a polygon profile gets ruled sides and a rotated top cap, while a concentric round profile is unchanged by twist; curved, closed, oblique or off-centre twisted profiles are NOT_IMPLEMENTED",
    ),
];

const IMPORT_PARAMS: &[ParamSpec] = &[req(
    "path",
    "string",
    "path",
    "path of a STEP file to read, relative to the working directory unless absolute",
)];

const OPERATION_SPECS: &[OpSpec] = &[
    OpSpec {
        name: "box",
        status: "build",
        summary: "Axis-aligned box with a corner at `at` and the given sizes.",
        params: BOX_PARAMS,
        example: r#"{"ops":[{"id":"block","op":"box","size":[20,20,10]}],"result":"block"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "cylinder",
        status: "build",
        summary: "Right circular cylinder with its base-circle centre at `at`, growing along `dir`.",
        params: CYLINDER_PARAMS,
        example: r#"{"ops":[{"id":"post","op":"cylinder","radius":5,"height":20}],"result":"post"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "sphere",
        status: "build",
        summary: "Sphere centred at `at`.",
        params: SPHERE_PARAMS,
        example: r#"{"ops":[{"id":"ball","op":"sphere","radius":6}],"result":"ball"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "cone",
        status: "build",
        summary: "Cone or truncated cone from the circle `radius1` at `at` to `radius2` after `height` along `dir`; `radius2` may be 0.",
        params: CONE_PARAMS,
        example: r#"{"ops":[{"id":"funnel","op":"cone","radius1":6,"radius2":2,"height":12}],"result":"funnel"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "torus",
        status: "build",
        summary: "Torus whose tube centre circle has radius `radius1` and tube radius `radius2`, around the axis through `at` along `dir`.",
        params: TORUS_PARAMS,
        example: r#"{"ops":[{"id":"ring","op":"torus","radius1":10,"radius2":3}],"result":"ring"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "prism",
        status: "build",
        summary: "Closed planar polygon extruded along `vector`; sides are straight unless an `arc_through` entry makes one a circular arc.",
        params: PRISM_PARAMS,
        example: r#"{"ops":[{"id":"rail","op":"prism","vector":[0,8,0],"polygon":[[0,0,0],[20,0,0],[20,0,10],[0,0,10]]}],"result":"rail"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "revolve",
        status: "build",
        summary: "Closed planar polygon revolved about the axis through `at` along `dir` by `angle_deg`.",
        params: REVOLVE_PARAMS,
        example: r#"{"ops":[{"id":"collar","op":"revolve","angle_deg":360,"polygon":[[10,0,-5],[20,0,-5],[20,0,5],[10,0,5]]}],"result":"collar"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "loft",
        status: "build",
        summary: "Solid loft through two or more planar sections, capped at both ends: polygons, full circles or a mixture, ruled by default (`ruled`: false for a smooth loft through 3+ sections).",
        params: LOFT_PARAMS,
        example: r#"{"ops":[{"id":"frustum","op":"loft","sections":[[[0,0,0],[10,0,0],[10,10,0],[0,10,0]],[[2,2,10],[8,2,10],[8,8,10],[2,8,10]]]}],"result":"frustum"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "sweep",
        status: "build",
        summary: "Closed planar outline swept along a straight or polyline path with mitre joins, or a round profile along tangent straight and circular-arc runs; closed paths make rings without end caps, `twist_deg` twists a straight polygon sweep, and a concentric `holes` circle makes a hollow tube. The profile is drawn at the origin and `path[0]` moves it to the path start.",
        params: SWEEP_PARAMS,
        example: r#"{"ops":[{"id":"post","op":"sweep","profile":[[0,0,0],[4,0,0],[4,4,0],[0,4,0]],"path":[[0,0,0],[0,0,20]]}],"result":"post"}"#,
        extra_examples: &[
            r#"{"ops":[{"id":"pipe","op":"sweep","profile":[[-2,0,0],{"arc_through":[0,-2,0]},[2,0,0],{"arc_through":[0,2,0]}],"holes":[[[-1,0,0],{"arc_through":[0,-1,0]},[1,0,0],{"arc_through":[0,1,0]}]],"path":[[0,0,0],{"arc_through":[2.9289321881345245,0,7.0710678118654755]},[10,0,10]]}],"result":"pipe"}"#,
        ],
    },
    OpSpec {
        name: "hole",
        status: "build",
        summary: "Cut one or more drilled holes into a face of `base`, optionally with a counterbore or countersink. With no `depth` the hole cuts through EVERY solid wall along `dir`, including the far wall of a hollow shell; give `depth` (for example the wall thickness) to cut only the entry wall.",
        params: HOLE_PARAMS,
        example: r#"{"ops":[{"id":"plate","op":"box","size":[40,40,10]},{"id":"drilled","op":"hole","base":"plate","diameter":6,"at":[20,20,10],"depth":10}],"result":"drilled"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "slot",
        status: "build",
        summary: "Cut a rounded (stadium) slot into a planar face of `base`. `from` and `to` are the centres of the two semicircular ends, NOT the overall ends: the cut extends width/2 beyond each end-centre, so overall length = distance + width (the example spans x=20..40, 20 mm long). With no `depth` the slot cuts through EVERY solid wall along `dir`, including the far wall of a hollow shell.",
        params: SLOT_PARAMS,
        example: r#"{"ops":[{"id":"plate","op":"box","size":[60,30,8]},{"id":"slotted","op":"slot","base":"plate","from":[24,15,8],"to":[36,15,8],"width":8,"depth":5}],"result":"slotted"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "gear",
        status: "build",
        summary: "Full-depth involute spur gear on the axis through `at` along `dir`, with an optional central bore.",
        params: GEAR_PARAMS,
        example: r#"{"ops":[{"id":"gear","op":"gear","module":2,"teeth":12,"thickness":8}],"result":"gear"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "linear",
        status: "build",
        summary: "Copy a primitive tool `count` times along `step`, cutting or fusing every copy into `base`. Accepts any primitive including a box or gear. Fuse adds the WHOLE tool solid: on a shelled or bored part fuse ribs/bosses onto the solid blank before cutting the cavity, or trim the tool.",
        params: LINEAR_PARAMS,
        example: r#"{"ops":[{"id":"plate","op":"box","size":[60,20,10]},{"id":"tool","op":"cylinder","radius":3,"height":12,"at":[10,10,-1]},{"id":"part","op":"linear","base":"plate","tool":"tool","count":4,"step":[13,0,0],"mode":"cut"}],"result":"part"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "polar",
        status: "build",
        summary: "Copy a primitive tool `count` times around an axis over `angle_deg`, cutting or fusing every copy into `base`. A box tool is rotated as an exact prism; a gear tool is refused (use a prism or cylinder). Fuse adds the WHOLE tool solid: on a shelled or bored part fuse ribs/bosses onto the solid blank before cutting the cavity, or trim the tool.",
        params: POLAR_PARAMS,
        example: r#"{"ops":[{"id":"disc","op":"cylinder","radius":30,"height":6},{"id":"tool","op":"cylinder","radius":2,"height":8,"at":[20,0,-1]},{"id":"part","op":"polar","base":"disc","tool":"tool","count":6,"mode":"cut"}],"result":"part"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "mirror",
        status: "build",
        summary: "Mirror `base` across a plane; with a `tool`, cut or fuse the tool and its reflection into `base`. Same tool shapes as `polar` (box accepted as an exact prism; gear refused); fuse adds the whole tool solid.",
        params: MIRROR_PARAMS,
        example: r#"{"ops":[{"id":"plate","op":"box","size":[40,20,10]},{"id":"tool","op":"cylinder","radius":2,"height":12,"at":[30,10,-1]},{"id":"part","op":"mirror","base":"plate","tool":"tool","at":[20,0,0],"normal":[1,0,0],"mode":"cut"}],"result":"part"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "translate",
        status: "build",
        summary: "Move an earlier shape by `offset` without rebuilding it.",
        params: TRANSLATE_PARAMS,
        example: r#"{"ops":[{"id":"block","op":"box","size":[20,10,6]},{"id":"moved","op":"translate","base":"block","offset":[40,0,0]}],"result":"moved"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "rotate",
        status: "build",
        summary: "Turn an earlier shape around the axis through `at` along `dir`.",
        params: ROTATE_PARAMS,
        example: r#"{"ops":[{"id":"block","op":"box","size":[20,10,6]},{"id":"turned","op":"rotate","base":"block","angle_deg":45}],"result":"turned"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "scale",
        status: "build",
        summary: "Scale an earlier shape uniformly about `at`.",
        params: SCALE_PARAMS,
        example: r#"{"ops":[{"id":"block","op":"box","size":[20,10,6]},{"id":"scaled","op":"scale","base":"block","factor":2}],"result":"scaled"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "thread",
        status: "build",
        summary: "Cut a true helical ISO V or square thread into a plain cylinder (external) or a tube's bore (internal), over the whole height or a length from the low end.",
        params: THREAD_PARAMS,
        example: r#"{"ops":[{"id":"shaft","op":"cylinder","radius":5,"height":20},{"id":"threaded","op":"thread","base":"shaft","pitch":1,"depth":0.5,"length":10}],"result":"threaded"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "knurl",
        status: "refusal",
        summary: "Named refusal: a true diamond knurl is not built; the error names a polar pattern of V-grooves as the alternative.",
        params: KNURL_PARAMS,
        example: r#"{"ops":[{"id":"knob","op":"cylinder","radius":10,"height":10},{"id":"knurled","op":"knurl","base":"knob"}],"result":"knurled"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "cut",
        status: "build",
        summary: "Subtract every tool shape from `base`.",
        params: CUT_PARAMS,
        example: r#"{"ops":[{"id":"plate","op":"box","size":[40,40,10]},{"id":"hole","op":"cylinder","radius":5,"height":12,"at":[20,20,-1]},{"id":"part","op":"cut","base":"plate","tools":["hole"]}],"result":"part"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "fuse",
        status: "build",
        summary: "Add every tool shape to `base` as its WHOLE solid, including any part that reaches into a hollow cavity: fuse ribs/bosses onto the solid blank before cutting the cavity, or trim the tool. For hollow rings touching at a face, fuse the solid blanks first, then cut the shared bore with `cut`.",
        params: FUSE_PARAMS,
        example: r#"{"ops":[{"id":"base","op":"box","size":[20,20,10]},{"id":"boss","op":"box","size":[20,20,10],"at":[10,10,5]},{"id":"part","op":"fuse","base":"base","tools":["boss"]}],"result":"part"}"#,
        extra_examples: &[
            r#"{"ops":[{"id":"body","op":"cylinder","radius":10,"height":20},{"id":"boss","op":"cylinder","radius":6,"height":30,"at":[0,0,10]},{"id":"solid","op":"fuse","base":"body","tools":["boss"]},{"id":"bore","op":"cylinder","radius":3,"height":40,"at":[0,0,-5]},{"id":"part","op":"cut","base":"solid","tools":["bore"]}],"result":"part"}"#,
        ],
    },
    OpSpec {
        name: "common",
        status: "build",
        summary: "Keep only what `base` and all tools share.",
        params: COMMON_PARAMS,
        example: r#"{"ops":[{"id":"a","op":"box","size":[20,20,10]},{"id":"b","op":"box","size":[20,20,10],"at":[10,10,5]},{"id":"part","op":"common","base":"a","tools":["b"]}],"result":"part"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "fillet",
        status: "build",
        summary: "Round the selected edges of `base` with one radius.",
        params: FILLET_PARAMS,
        example: r#"{"ops":[{"id":"block","op":"box","size":[20,20,10]},{"id":"rounded","op":"fillet","base":"block","radius":2,"edges":[{"near":[20,20,5]}]}],"result":"rounded"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "chamfer",
        status: "build",
        summary: "Cut the selected edges of `base` at `distance`, or an asymmetric two-distance or angle size.",
        params: CHAMFER_PARAMS,
        example: r#"{"ops":[{"id":"block","op":"box","size":[20,20,10]},{"id":"beveled","op":"chamfer","base":"block","distance":2,"edges":[{"near":[20,20,5]}]}],"result":"beveled"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "shell",
        status: "build",
        summary: "Hollow `base`, leaving the selected faces open with the given wall `thickness`.",
        params: SHELL_PARAMS,
        example: r#"{"ops":[{"id":"box","op":"box","size":[30,30,15]},{"id":"tray","op":"shell","base":"box","thickness":2,"open_faces":[{"near":[30,15,7.5]}]}],"result":"tray"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "draft",
        status: "build",
        summary: "Draft selected faces of `base` by rotating each about its intersection line with the neutral plane (through `neutral_at` with `neutral_normal`) by `angle_deg`; `pull` fixes the tilt side and `reversed` flips the angle sign. Each drafted face makes the final `angle_deg` with `pull` (not an added tilt), as FreeCAD's `PartDesign::Draft` does. Planar faces stay planar and the lateral face of a plain cylinder becomes a cone or frustum; all-planar solids with polygonal holes, coaxial full-turn cylinder/cone revolves (tubes, stepped shafts, cones, stepped tubes), planar loft bands, and prisms with circular holes (planar walls plus coaxial cylindrical hole walls) are drafted exactly. Other curved faces, trimmed or partial curved faces, split coplanar face bands, and non-coaxial mixes are refused by name.",
        params: DRAFT_PARAMS,
        example: r#"{"ops":[{"id":"block","op":"box","size":[20,10,12]},{"id":"tapered","op":"draft","base":"block","angle_deg":5,"faces":[{"face":[0,5,6]},{"face":[20,5,6]},{"face":[10,0,6]},{"face":[10,10,6]}],"neutral_at":[0,0,0],"neutral_normal":[0,0,1],"pull":[0,0,1]}],"result":"tapered"}"#,
        extra_examples: &[],
    },
    OpSpec {
        name: "import",
        status: "build",
        summary: "Read a STEP solid from `path` and use it as a shape.",
        params: IMPORT_PARAMS,
        example: r#"{"ops":[{"id":"part","op":"import","path":"part.step"}],"result":"part"}"#,
        extra_examples: &[],
    },
];

/// `kern ops [--json]`: print the recipe operation table and exit 0.
pub fn run(args: &[OsString], json_output: bool) -> Result<ExitCode, CliError> {
    if let Some(arg) = args.first() {
        let text = arg.to_string_lossy();
        if text.starts_with('-') && text != "-" {
            return Err(usage_error(&format!(
                "unknown option '{text}' for 'kern ops'; it takes no arguments"
            )));
        }
        return Err(usage_error(
            "'kern ops' takes no arguments; it lists every recipe operation",
        ));
    }
    if json_output {
        emit_json(&ops_json());
    } else {
        super::write_stdout(&ops_text());
    }
    Ok(ExitCode::SUCCESS)
}

/// Parsed JSON for a constant snippet; a malformed table entry falls back to
/// its text so the command never panics (the tests prove the snippets parse).
fn snippet(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_string()))
}

fn param_json(param: &ParamSpec) -> Value {
    let mut object = Map::new();
    object.insert("name".to_string(), json!(param.name));
    object.insert("type".to_string(), json!(param.ty));
    object.insert("required".to_string(), json!(param.required));
    object.insert("units".to_string(), json!(param.units));
    object.insert("meaning".to_string(), json!(param.meaning));
    if let Some(default) = param.default {
        object.insert("default".to_string(), snippet(default));
    }
    Value::Object(object)
}

fn params_json(params: &[ParamSpec]) -> Vec<Value> {
    params.iter().map(param_json).collect()
}

fn ops_json() -> Value {
    let build = OPERATION_SPECS
        .iter()
        .filter(|op| op.status == "build")
        .count();
    let refused = OPERATION_SPECS.len() - build;
    let ops: Vec<Value> = OPERATION_SPECS
        .iter()
        .map(|spec| {
            let mut examples = vec![snippet(spec.example)];
            examples.extend(spec.extra_examples.iter().map(|text| snippet(text)));
            json!({
                "op": spec.name,
                "status": spec.status,
                "summary": spec.summary,
                "parameters": params_json(spec.params),
                "example": snippet(spec.example),
                "examples": examples,
            })
        })
        .collect();
    json!({
        "ok": true,
        "total": OPERATION_SPECS.len(),
        "build": build,
        "refused": refused,
        "common_parameters": params_json(COMMON_PARAMETERS),
        "selector_fields": params_json(SELECTOR_FIELDS),
        "ops": ops,
    })
}

fn format_param(param: &ParamSpec) -> String {
    let requirement = if param.required {
        "required"
    } else {
        "optional"
    };
    let default = match param.default {
        Some(default) => format!(" (default {default})"),
        None => String::new(),
    };
    format!(
        "  {:<12} {:<30} {:<8} {:<12} {}{}\n",
        param.name, param.ty, requirement, param.units, param.meaning, default
    )
}

fn ops_text() -> String {
    let build = OPERATION_SPECS
        .iter()
        .filter(|op| op.status == "build")
        .count();
    let refused = OPERATION_SPECS.len() - build;
    let mut out = String::new();
    out.push_str(&format!(
        "Recipe operations: {} total ({} build, {} named refusals)\n",
        OPERATION_SPECS.len(),
        build,
        refused
    ));
    out.push_str(
        "Every op is an object with \"id\" (unique name) and \"op\" (the operation name), \
         and may carry \"line\" (script line echoed in errors).\n\n",
    );
    out.push_str("Common fields:\n");
    for param in COMMON_PARAMETERS {
        out.push_str(&format_param(param));
    }
    out.push('\n');
    for spec in OPERATION_SPECS {
        let tag = if spec.status == "refusal" {
            " [named refusal: NOT_IMPLEMENTED]"
        } else {
            ""
        };
        out.push_str(&format!("{} — {}{}\n", spec.name, spec.summary, tag));
        for param in spec.params {
            out.push_str(&format_param(param));
        }
        out.push_str(&format!("  example: {}\n", spec.example));
        for extra in spec.extra_examples {
            out.push_str(&format!("  example: {}\n", extra));
        }
        out.push('\n');
    }
    out.push_str(
        "Selector fields (edges and open_faces lists): each selector names exactly one of \
         \"near\", \"face\" or \"all_edges\"; \"reference\" is an extra point for an asymmetric chamfer.\n",
    );
    for param in SELECTOR_FIELDS {
        out.push_str(&format_param(param));
    }
    out
}
