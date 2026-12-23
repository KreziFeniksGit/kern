//! `kern drawing`: SVG or DXF of a planar face outline, a section at an
//! axis-aligned plane, or a top/front/side projection.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use kern_script::{
    DrawFormat, DrawKind, DrawRequest, DrawView, FaceChoice, Recipe, drawing_report,
    drawing_report_step_file, parse_point, parse_section,
};

use super::{CliError, has_extension, read_text, usage_error};

fn next_value(
    args: &[OsString],
    index: &mut usize,
    inline: Option<String>,
    flag: &str,
) -> Result<String, CliError> {
    if let Some(value) = inline {
        return Ok(value);
    }
    *index += 1;
    let Some(value) = args.get(*index) else {
        return Err(usage_error(&format!("{flag} needs a value")));
    };
    value
        .to_str()
        .map(|text| text.to_string())
        .ok_or_else(|| usage_error(&format!("{flag}'s value is not valid UTF-8")))
}

fn set_once(slot: &mut Option<String>, value: String, flag: &str) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(usage_error(&format!("{flag} was given more than once")));
    }
    *slot = Some(value);
    Ok(())
}

/// Run `kern drawing` with the arguments after the command name.
pub fn run(args: &[OsString], _json: bool) -> Result<ExitCode, CliError> {
    let mut input: Option<PathBuf> = None;
    let mut face: Option<String> = None;
    let mut near: Option<String> = None;
    let mut section: Option<String> = None;
    let mut view: Option<String> = None;
    let mut out: Option<PathBuf> = None;
    let mut format: Option<DrawFormat> = None;
    let mut hidden = false;
    let mut index = 0usize;
    while index < args.len() {
        let arg = args[index]
            .to_str()
            .ok_or_else(|| usage_error("a drawing argument is not valid UTF-8"))?;
        let (flag, inline) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value.to_string())),
            _ => (arg, None),
        };
        match flag {
            "--face" => {
                let value = next_value(args, &mut index, inline, "--face")?;
                set_once(&mut face, value, "--face")?;
            }
            "--near" => {
                let value = next_value(args, &mut index, inline, "--near")?;
                set_once(&mut near, value, "--near")?;
            }
            "--section" => {
                let value = next_value(args, &mut index, inline, "--section")?;
                set_once(&mut section, value, "--section")?;
            }
            "--view" => {
                let value = next_value(args, &mut index, inline, "--view")?;
                set_once(&mut view, value, "--view")?;
            }
            "--out" | "-o" => {
                let value = next_value(args, &mut index, inline, "--out")?;
                if out.is_some() {
                    return Err(usage_error("--out was given more than once"));
                }
                out = Some(PathBuf::from(value));
            }
            "--format" => {
                let value = next_value(args, &mut index, inline, "--format")?;
                if format.is_some() {
                    return Err(usage_error("--format was given more than once"));
                }
                let Some(parsed) = DrawFormat::parse(&value) else {
                    return Err(usage_error(&format!(
                        "--format is '{value}', but it takes dxf or svg"
                    )));
                };
                format = Some(parsed);
            }
            "--hidden" => {
                if inline.is_some() {
                    return Err(usage_error("--hidden takes no value"));
                }
                hidden = true;
            }
            other if other.starts_with('-') => {
                return Err(usage_error(&format!(
                    "unknown drawing option '{other}'; run 'kern help drawing' for the options"
                )));
            }
            positional => {
                if input.is_some() {
                    return Err(usage_error(&format!(
                        "drawing takes one recipe or STEP file; '{positional}' is a second one"
                    )));
                }
                input = Some(PathBuf::from(positional));
            }
        }
        index += 1;
    }
    let Some(input) = input else {
        return Err(usage_error(
            "drawing needs a recipe or STEP file, for example 'kern drawing part.json --face \
             plate.zmax --out plate.dxf'",
        ));
    };
    let Some(out) = out else {
        return Err(usage_error(
            "drawing needs --out FILE.dxf or --out FILE.svg",
        ));
    };
    let modes = usize::from(face.is_some())
        + usize::from(near.is_some())
        + usize::from(section.is_some())
        + usize::from(view.is_some());
    if modes != 1 {
        return Err(usage_error(
            "drawing needs exactly one of --face NAME, --near X,Y,Z, --section AXIS=VALUE or \
             --view top|front|side",
        ));
    }
    let kind = if let Some(name) = face {
        DrawKind::Face(FaceChoice::Name(name))
    } else if let Some(text) = near {
        let point = parse_point(&text).map_err(|message| usage_error(&message))?;
        DrawKind::Face(FaceChoice::Near(point))
    } else if let Some(text) = section {
        let (axis, value) = parse_section(&text).map_err(|message| usage_error(&message))?;
        DrawKind::Section { axis, value }
    } else {
        let text = view.unwrap_or_default();
        let Some(parsed) = DrawView::parse(&text) else {
            return Err(usage_error(&format!(
                "--view is '{text}', but it takes top, front or side"
            )));
        };
        DrawKind::View(parsed)
    };
    let request = DrawRequest {
        kind,
        out,
        hidden,
        format,
    };
    let line = if has_extension(&input, "step") || has_extension(&input, "stp") {
        drawing_report_step_file(&input, &request)?
    } else {
        let text = read_text(&input, "recipe")?;
        let recipe = Recipe::parse(&text)?;
        drawing_report(&recipe, &request)?
    };
    super::stdout_line(&line);
    Ok(ExitCode::SUCCESS)
}
