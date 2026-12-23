//! Errors in the shape the command-line contract asks for.
//!
//! The contract (see oracle/oracle.py): a kernel that cannot do an operation
//! exits with code 1 and prints exactly one JSON line on stdout:
//!
//! ```text
//! {"ok": false, "error": {"op": "f", "line": 2, "code": "...", "message": "..."}}
//! ```
//!
//! `op` is the id of the operation that failed, `line` is the script line it
//! came from, `code` is a machine-readable reason and `message` is written for
//! a person (and for the AI that wrote the script).

use serde::Serialize;

/// The reason an operation failed. Codes come from docs/design.md and are
/// fixed by the judge; do not invent new ones without asking the owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    /// The recipe itself is wrong: unreadable file, bad JSON, missing field.
    BadInput,
    /// An operation names a shape that no earlier operation created.
    UnknownReference,
    /// An edge or face selector point matches nothing.
    SelectorNoMatch,
    /// An edge or face selector point matches more than one item.
    SelectorAmbiguous,
    /// The operation would leave nothing (for example a cut that removes all).
    EmptyResult,
    /// The fillet radius does not fit between the neighbouring features.
    FilletTooLarge,
    /// The blend surface could not be built.
    BlendFailed,
    /// The boolean operation could not be completed.
    BooleanFailed,
    /// The result is not a valid closed solid.
    InvalidResult,
    /// The operation is understood but not built yet.
    NotImplemented,
}

impl ErrorCode {
    /// The code as it appears in the JSON line.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BadInput => "BAD_INPUT",
            Self::UnknownReference => "UNKNOWN_REFERENCE",
            Self::SelectorNoMatch => "SELECTOR_NO_MATCH",
            Self::SelectorAmbiguous => "SELECTOR_AMBIGUOUS",
            Self::EmptyResult => "EMPTY_RESULT",
            Self::FilletTooLarge => "FILLET_TOO_LARGE",
            Self::BlendFailed => "BLEND_FAILED",
            Self::BooleanFailed => "BOOLEAN_FAILED",
            Self::InvalidResult => "INVALID_RESULT",
            Self::NotImplemented => "NOT_IMPLEMENTED",
        }
    }
}

/// One failure: which operation, which script line, why, and what to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KernelError {
    /// Id of the operation that failed (empty when no operation is to blame).
    pub op: String,
    /// Script line the operation came from; omitted from the JSON when 0
    /// (the recipe gave no line).
    #[serde(skip_serializing_if = "is_zero")]
    pub line: u32,
    /// Machine-readable reason.
    pub code: ErrorCode,
    /// A sentence for a person: what was asked, what stopped it, what works.
    pub message: String,
}

/// Serde predicate: omit `line` from the JSON when there is no line to report.
fn is_zero(value: &u32) -> bool {
    *value == 0
}

#[derive(Serialize)]
struct ErrorReply<'a> {
    ok: bool,
    error: &'a KernelError,
}

/// Longest operation id echoed in an error reply.
const MAX_OP_CHARS: usize = 80;
/// Longest error message kept in a reply, so one huge id, path or field name
/// cannot turn a refusal into a multi-megabyte line.
const MAX_MESSAGE_CHARS: usize = 2048;

/// Shorten `text` to at most `limit` characters, saying how long it was.
fn bounded_text(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_string();
    }
    let suffix = format!("... ({count} characters, shortened)");
    let keep = limit.saturating_sub(suffix.chars().count());
    let head: String = text.chars().take(keep).collect();
    format!("{head}{suffix}")
}

impl KernelError {
    /// The same error with its echoed op and message bounded for a reply.
    fn bounded(&self) -> Self {
        Self {
            op: bounded_text(&self.op, MAX_OP_CHARS),
            line: self.line,
            code: self.code,
            message: bounded_text(&self.message, MAX_MESSAGE_CHARS),
        }
    }

    /// A recipe or command-line problem, blamed on `op` and `line` if known.
    pub fn bad_input(op: impl Into<String>, line: u32, message: impl Into<String>) -> Self {
        let op = op.into();
        let message = message.into();
        Self {
            op: bounded_text(&op, MAX_OP_CHARS),
            line,
            code: ErrorCode::BadInput,
            message: bounded_text(&message, MAX_MESSAGE_CHARS),
        }
    }

    /// An operation that is understood but not built yet.
    pub fn not_implemented(op: impl Into<String>, line: u32, message: impl Into<String>) -> Self {
        let op = op.into();
        let message = message.into();
        Self {
            op: bounded_text(&op, MAX_OP_CHARS),
            line,
            code: ErrorCode::NotImplemented,
            message: bounded_text(&message, MAX_MESSAGE_CHARS),
        }
    }

    /// An edge or face selector point matches nothing.
    pub fn selector_no_match(op: impl Into<String>, line: u32, message: impl Into<String>) -> Self {
        let op = op.into();
        let message = message.into();
        Self {
            op: bounded_text(&op, MAX_OP_CHARS),
            line,
            code: ErrorCode::SelectorNoMatch,
            message: bounded_text(&message, MAX_MESSAGE_CHARS),
        }
    }

    /// An edge or face selector point matches more than one entity.
    pub fn selector_ambiguous(
        op: impl Into<String>,
        line: u32,
        message: impl Into<String>,
    ) -> Self {
        let op = op.into();
        let message = message.into();
        Self {
            op: bounded_text(&op, MAX_OP_CHARS),
            line,
            code: ErrorCode::SelectorAmbiguous,
            message: bounded_text(&message, MAX_MESSAGE_CHARS),
        }
    }

    /// An operation that names a shape that does not exist at that point.
    pub fn unknown_reference(op: impl Into<String>, line: u32, message: impl Into<String>) -> Self {
        let op = op.into();
        let message = message.into();
        Self {
            op: bounded_text(&op, MAX_OP_CHARS),
            line,
            code: ErrorCode::UnknownReference,
            message: bounded_text(&message, MAX_MESSAGE_CHARS),
        }
    }

    /// An operation that would leave no material at all.
    pub fn empty_result(op: impl Into<String>, line: u32, message: impl Into<String>) -> Self {
        let op = op.into();
        let message = message.into();
        Self {
            op: bounded_text(&op, MAX_OP_CHARS),
            line,
            code: ErrorCode::EmptyResult,
            message: bounded_text(&message, MAX_MESSAGE_CHARS),
        }
    }

    /// A fillet radius or chamfer distance that does not fit the local faces.
    pub fn fillet_too_large(op: impl Into<String>, line: u32, message: impl Into<String>) -> Self {
        let op = op.into();
        let message = message.into();
        Self {
            op: bounded_text(&op, MAX_OP_CHARS),
            line,
            code: ErrorCode::FilletTooLarge,
            message: bounded_text(&message, MAX_MESSAGE_CHARS),
        }
    }

    /// A shape that was built but is not a valid closed solid.
    pub fn invalid_result(op: impl Into<String>, line: u32, message: impl Into<String>) -> Self {
        let op = op.into();
        let message = message.into();
        Self {
            op: bounded_text(&op, MAX_OP_CHARS),
            line,
            code: ErrorCode::InvalidResult,
            message: bounded_text(&message, MAX_MESSAGE_CHARS),
        }
    }

    /// The single JSON line the contract asks for, without a trailing newline.
    pub fn reply_line(&self) -> String {
        let bounded = self.bounded();
        let reply = ErrorReply {
            ok: false,
            error: &bounded,
        };
        match serde_json::to_string(&reply) {
            Ok(line) => line,
            // Serializing four plain fields cannot fail, but the contract says
            // "one JSON line", so never fall back to silence.
            Err(_) => concat!(
                r#"{"ok":false,"error":{"op":"","code":"BAD_INPUT","#,
                r#""message":"could not format the error"}}"#
            )
            .to_string(),
        }
    }
}

impl std::fmt::Display for KernelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let op = if self.op.is_empty() { "-" } else { &self.op };
        if self.line == 0 {
            write!(f, "{} (op {}): {}", self.code.as_str(), op, self.message)
        } else {
            write!(
                f,
                "{} at line {} (op {}): {}",
                self.code.as_str(),
                self.line,
                op,
                self.message
            )
        }
    }
}

impl std::error::Error for KernelError {}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn reply_has_the_contract_shape() {
        let error = KernelError::not_implemented("f", 2, "fillet is not built yet");
        let value: Value = serde_json::from_str(&error.reply_line()).unwrap();
        assert_eq!(
            value,
            json!({
                "ok": false,
                "error": {
                    "op": "f",
                    "line": 2,
                    "code": "NOT_IMPLEMENTED",
                    "message": "fillet is not built yet"
                }
            })
        );
    }

    #[test]
    fn reply_is_a_single_line() {
        let error = KernelError::bad_input("", 0, "line one\nline two");
        let line = error.reply_line();
        assert!(!line.contains('\n'), "reply must be one line: {line}");
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["error"]["message"], "line one\nline two");
    }

    #[test]
    fn a_missing_line_is_omitted_from_the_reply_not_reported_as_zero() {
        let error = KernelError::bad_input("part", 0, "no line in the recipe");
        let value: Value = serde_json::from_str(&error.reply_line()).unwrap();
        assert_eq!(value["error"]["op"], "part");
        assert!(
            value["error"].get("line").is_none(),
            "line 0 must be left out: {value}"
        );
        // With a real line the number is kept.
        let error = KernelError::bad_input("part", 7, "bad field");
        let value: Value = serde_json::from_str(&error.reply_line()).unwrap();
        assert_eq!(value["error"]["line"], 7);
        // Text form does not mention a line either when there is none.
        let error = KernelError::bad_input("part", 0, "no line in the recipe");
        assert!(!error.to_string().contains("line 0"), "{error}");
    }

    #[test]
    fn a_huge_error_is_shortened_in_the_reply() {
        let long = "x".repeat(1_000_000);
        let error = KernelError::bad_input(long.clone(), 1, format!("bad id '{long}'"));
        let line = error.reply_line();
        assert!(line.len() < 4096, "reply is {} bytes", line.len());
        let value: Value = serde_json::from_str(&line).unwrap();
        let op = value["error"]["op"].as_str().unwrap();
        assert!(op.contains("shortened"), "{op}");
        let message = value["error"]["message"].as_str().unwrap();
        assert!(message.contains("shortened"), "{message}");
        // An error built as a struct literal (as drawing and recipe helpers
        // do) is bounded at reply time too.
        let raw = KernelError {
            op: long.clone(),
            line: 0,
            code: ErrorCode::BadInput,
            message: long,
        };
        assert!(raw.reply_line().len() < 4096);
    }

    #[test]
    fn every_code_has_its_contract_spelling() {
        let codes = [
            (ErrorCode::BadInput, "BAD_INPUT"),
            (ErrorCode::UnknownReference, "UNKNOWN_REFERENCE"),
            (ErrorCode::SelectorNoMatch, "SELECTOR_NO_MATCH"),
            (ErrorCode::SelectorAmbiguous, "SELECTOR_AMBIGUOUS"),
            (ErrorCode::EmptyResult, "EMPTY_RESULT"),
            (ErrorCode::FilletTooLarge, "FILLET_TOO_LARGE"),
            (ErrorCode::BlendFailed, "BLEND_FAILED"),
            (ErrorCode::BooleanFailed, "BOOLEAN_FAILED"),
            (ErrorCode::InvalidResult, "INVALID_RESULT"),
            (ErrorCode::NotImplemented, "NOT_IMPLEMENTED"),
        ];
        for (code, spelling) in codes {
            let json = serde_json::to_value(code).unwrap();
            assert_eq!(json, spelling);
            assert_eq!(code.as_str(), spelling);
        }
    }
}
