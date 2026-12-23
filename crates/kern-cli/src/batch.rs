//! `kern batch`: measure many recipes, each in its own worker process.
//!
//! One JSON line is printed per recipe in the order the paths were given (or
//! listed), whether it succeeded or failed. Every recipe is measured by a
//! short-lived child process (`kern measure RECIPE --json`), so a hard crash
//! in one recipe becomes one `ok:false, crashed:true` line and never stops the
//! rest. `--timeout SECONDS` kills a worker that runs past the limit and
//! prints an `ok:false, timed_out:true` line instead. Exit 0 when every recipe
//! was measured, 1 when any failed, 2 for command-line misuse.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{CliError, emit_json, read_text, usage_error};

struct BatchArgs {
    recipes: Vec<PathBuf>,
    list: Option<PathBuf>,
    timeout: Option<Timeout>,
}

/// A per-recipe time limit, keeping both the duration and the number the
/// caller wrote for the failure message.
#[derive(Debug, Clone, Copy)]
struct Timeout {
    limit: Duration,
    seconds: f64,
}

/// What one worker process reported.
enum WorkerOutcome {
    /// The worker printed a successful `measure` JSON object.
    Measured(Value),
    /// The worker printed the usual `ok:false` error object.
    Refused(Value),
    /// The worker ran past `--timeout` and was killed.
    TimedOut(f64),
    /// The worker ended without a JSON reply or could not be started.
    Crashed(String),
}

pub fn run(args: &[OsString], _json_output: bool) -> Result<ExitCode, CliError> {
    let BatchArgs {
        recipes: direct,
        list,
        timeout,
    } = parse_batch_args(args)?;
    let mut recipes = direct;
    if let Some(list_path) = list {
        let text = read_text(&list_path, "recipe list")?;
        let base = list_path.parent().unwrap_or_else(|| Path::new(""));
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let path = Path::new(line);
            if path.is_absolute() {
                recipes.push(path.to_path_buf());
            } else {
                recipes.push(base.join(path));
            }
        }
    }
    if recipes.is_empty() {
        return Err(usage_error(
            "no recipe files given; give RECIPE1 RECIPE2 ... or --list FILE",
        ));
    }

    let mut failures = 0usize;
    for path in &recipes {
        let recipe = path.display().to_string();
        match run_worker(path, timeout) {
            WorkerOutcome::Measured(value) => {
                let mut line = value;
                if let Value::Object(map) = &mut line {
                    map.insert("ok".to_string(), json!(true));
                    map.insert("recipe".to_string(), json!(recipe));
                }
                emit_json(&line);
            }
            WorkerOutcome::Refused(error) => {
                failures += 1;
                emit_json(&json!({
                    "ok": false,
                    "recipe": recipe,
                    "error": error,
                }));
            }
            WorkerOutcome::TimedOut(seconds) => {
                failures += 1;
                emit_json(&json!({
                    "ok": false,
                    "recipe": recipe,
                    "timed_out": true,
                    "error": {
                        "op": "",
                        "code": "BAD_INPUT",
                        "message": format!(
                            "the recipe timed out after {seconds} s (kern batch --timeout); \
                             raise --timeout or simplify the recipe."
                        ),
                    },
                }));
            }
            WorkerOutcome::Crashed(detail) => {
                failures += 1;
                emit_json(&json!({
                    "ok": false,
                    "recipe": recipe,
                    "crashed": true,
                    "error": {
                        "op": "",
                        "code": "BAD_INPUT",
                        "message": format!(
                            "the measure worker for '{recipe}' {detail}; the recipe may have \
                             crashed the kernel. The other recipes were still measured."
                        ),
                    },
                }));
            }
        }
    }
    if failures == 0 {
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::from(1))
    }
}

/// Measure one recipe in a child `kern measure` process, with an optional
/// deadline. A hard crash or a missed deadline is reported as an outcome, not
/// as an error for the whole batch.
fn run_worker(path: &Path, timeout: Option<Timeout>) -> WorkerOutcome {
    let executable = match std::env::current_exe() {
        Ok(executable) => executable,
        Err(error) => {
            return WorkerOutcome::Crashed(format!(
                "could not be started because the kern executable was not found: {error}"
            ));
        }
    };
    let started = Instant::now();
    let mut child = match Command::new(executable)
        .arg("measure")
        .arg(path)
        .arg("--json")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            return WorkerOutcome::Crashed(format!("could not be started: {error}"));
        }
    };
    // Drain stdout on a helper thread so a large reply can never block the
    // worker while the parent is waiting for the deadline.
    let reader = child.stdout.take().map(|mut stdout| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = stdout.read_to_end(&mut bytes);
            bytes
        })
    });

    let poll = Duration::from_millis(2);
    let mut status: Option<ExitStatus> = None;
    let mut timed_out = false;
    let mut wait_error: Option<String> = None;
    loop {
        if let Some(timeout) = timeout {
            if started.elapsed() >= timeout.limit {
                timed_out = true;
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
        match child.try_wait() {
            Ok(Some(finished)) => {
                status = Some(finished);
                break;
            }
            Ok(None) => std::thread::sleep(poll),
            Err(error) => {
                wait_error = Some(format!("could not be waited for: {error}"));
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }
    let stdout = match reader {
        Some(handle) => handle.join().unwrap_or_default(),
        None => Vec::new(),
    };
    if timed_out {
        let seconds = timeout.map_or(0.0, |timeout| timeout.seconds);
        return WorkerOutcome::TimedOut(seconds);
    }
    if let Some(error) = wait_error {
        return WorkerOutcome::Crashed(error);
    }
    let text = String::from_utf8_lossy(&stdout);
    let Some(line) = text.lines().rev().find(|line| !line.trim().is_empty()) else {
        let ended = status.map_or_else(
            || "ended without a reply".to_string(),
            |status| format!("ended without a JSON reply ({status})"),
        );
        return WorkerOutcome::Crashed(ended);
    };
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return WorkerOutcome::Crashed("printed a reply that is not JSON".to_string());
    };
    if value.get("ok").and_then(Value::as_bool) == Some(true) {
        if value.is_object() {
            return WorkerOutcome::Measured(value);
        }
        return WorkerOutcome::Crashed("printed a reply that is not a JSON object".to_string());
    }
    if let Some(error) = value.get("error") {
        return WorkerOutcome::Refused(error.clone());
    }
    let detail = match status {
        Some(status) => format!("printed no usable reply ({status})"),
        None => "printed no usable reply".to_string(),
    };
    WorkerOutcome::Crashed(detail)
}

fn parse_batch_args(args: &[OsString]) -> Result<BatchArgs, CliError> {
    let mut recipes = Vec::new();
    let mut list: Option<PathBuf> = None;
    let mut timeout: Option<Timeout> = None;
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        let text = arg.to_string_lossy();
        if text == "--list" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| usage_error("--list needs a file path after it"))?;
            set_list(&mut list, PathBuf::from(value))?;
            index += 2;
        } else if let Some(value) = text.strip_prefix("--list=") {
            if value.is_empty() {
                return Err(usage_error("--list needs a file path after it"));
            }
            set_list(&mut list, PathBuf::from(value))?;
            index += 1;
        } else if text == "--timeout" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| usage_error("--timeout needs a number of seconds after it"))?;
            set_timeout(&mut timeout, value)?;
            index += 2;
        } else if let Some(value) = text.strip_prefix("--timeout=") {
            if value.is_empty() {
                return Err(usage_error("--timeout needs a number of seconds after it"));
            }
            set_timeout(&mut timeout, &OsString::from(value))?;
            index += 1;
        } else if text.starts_with('-') && text != "-" {
            return Err(usage_error(&format!(
                "unknown option '{text}' for 'kern batch'"
            )));
        } else {
            recipes.push(PathBuf::from(arg));
            index += 1;
        }
    }
    Ok(BatchArgs {
        recipes,
        list,
        timeout,
    })
}

fn set_list(list: &mut Option<PathBuf>, path: PathBuf) -> Result<(), CliError> {
    if list.replace(path).is_some() {
        return Err(usage_error("--list was given twice; give it once"));
    }
    Ok(())
}

/// Parse one `--timeout` value: a positive finite number of seconds.
fn set_timeout(slot: &mut Option<Timeout>, value: &OsString) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(usage_error("--timeout was given twice; give it once"));
    }
    let text = value
        .to_str()
        .ok_or_else(|| usage_error("the timeout is not valid UTF-8"))?;
    let seconds = text.parse::<f64>().map_err(|_| {
        usage_error(&format!(
            "the timeout '{text}' is not a number of seconds; give a positive number such as \
             10 or 0.5"
        ))
    })?;
    if !seconds.is_finite() || seconds <= 0.0 {
        return Err(usage_error(&format!(
            "the timeout '{text}' must be a finite number greater than zero"
        )));
    }
    let limit = Duration::try_from_secs_f64(seconds)
        .map_err(|_| usage_error(&format!("the timeout '{text}' is too large")))?;
    *slot = Some(Timeout { limit, seconds });
    Ok(())
}
