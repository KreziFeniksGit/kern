//! The recipe layer of the kern kernel: reads the JSON a caller sends, checks
//! it, and (one day) drives the geometry crates.
//!
//! Everything here is about one run of the kernel:
//! - `Recipe` is the parsed input;
//! - `KernelError` is the one JSON line a failure prints;
//! - `execute` is the entry point the command line calls.

mod answers;
mod checks;
mod drawing;
mod error;
mod expr;
mod gear;
mod history;
mod inspect;
mod recipe;
mod suggest;

pub use answers::{
    DEFAULT_DEFLECTION, DEFAULT_VOLUME_TOLERANCE, MeshKind, MeshWritten, StepSolid,
    attach_solid_warnings, build_reply, default_deflection, has_extension, import_reply,
    measure_file, measure_step_file, measure_stl_refusal, mesh_reply, model_reply, positive_option,
    read_step_solid, read_text, render_recipe, solid_warnings, step_stl_message, step_stl_refusal,
    stl_options, write_imported_step, write_mesh_file, write_mesh_file_with_encoding,
    write_mesh_file_with_mass, write_mesh_file_with_mass_and_encoding, write_png_file,
    write_step_file, write_whole,
};
pub use checks::{
    Axis, CheckAnswer, CheckOutcome, CheckReport, Rule, RuleSet, check_answer, run_checks,
};
pub use drawing::{
    DrawAxis, DrawFormat, DrawKind, DrawRequest, DrawView, FaceChoice, draw, drawing_report,
    drawing_report_step, drawing_report_step_file, parse_point, parse_section,
};
pub use error::{ErrorCode, KernelError};
pub use history::{History, InputHistory, OpHistory, build_history};
pub use inspect::{Detail, entity_lists, inspect_report};
pub use kern_topo::Shape;
pub use recipe::{
    BBox, BuiltShape, Measured, OPERATIONS, Op, OpKind, Recipe, Selector, ThreadHand,
    ThreadProfile, Vec3, build_checked, build_result, execute, measure_result,
};
pub use suggest::{field_suggestion, json_advice, nearest, unknown_operation};
