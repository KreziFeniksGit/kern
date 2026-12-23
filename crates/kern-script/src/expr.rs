//! Numbers written as expressions, and the recipe's `params` table.
//!
//! A recipe's numeric fields may hold a string instead of a number:
//!
//! ```json
//! {"params": {"width": 40, "half": "width / 2"},
//!  "ops": [{"id": "plate", "op": "box", "size": ["width", "half", 3]}]}
//! ```
//!
//! Expressions are ordinary arithmetic with `+ - * / % ^`, parentheses,
//! the usual functions (`sqrt`, `sin`, `cos`, `atan2`, `min`, `max`, ...) and
//! the constants `pi`, `e` and `tau`. A parameter is written bare (`width`),
//! with a dollar sign (`$width`) or in braces (`{width}`); the last two keep
//! it separate from the rest of the expression, as in `$w/2` or `{w}-2*{t}`.
//! They are evaluated before the recipe is deserialized, so the rest of the
//! kernel only ever sees numbers.
//!
//! Only fields that take a number are evaluated. Names and identifiers (`id`,
//! `result`, `base`, `tool`, `path`, `op`, `mode`, `hand`, `profile`) are left
//! exactly as written, even when one of them happens to match a parameter's
//! name.

use std::collections::HashMap;

use serde_json::Value;

use crate::error::KernelError;

/// Object keys whose string values are names, not numbers.
const TEXT_KEYS: &[&str] = &[
    "op", "id", "result", "base", "tool", "tools", "path", "mode", "hand", "profile",
];

/// Replace `params` and every numeric expression in `root` with plain numbers.
///
/// `root` must already be valid JSON. The `params` object is removed from it
/// so that the remaining text is exactly the recipe shape.
pub fn resolve(root: &mut Value) -> Result<(), KernelError> {
    let params = take_params(root)?;
    let slots = params.resolve()?;
    let Some(ops) = root.get_mut("ops").and_then(Value::as_array_mut) else {
        return Ok(());
    };
    for (index, op) in ops.iter_mut().enumerate() {
        let Some(object) = op.as_object_mut() else {
            continue;
        };
        let id = object
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let line = object
            .get("line")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(u32::MAX as u64) as u32;
        for (key, value) in object.iter_mut() {
            // `path` is a file name on `import` but a list of numeric points on
            // `sweep`; `profile` is the thread shape name on `thread` but a
            // numeric outline on `prism`, `revolve` and `sweep`. Only the text
            // form of these keys is left as written.
            let numeric_list = (key == "path" || key == "profile") && value.is_array();
            if TEXT_KEYS.contains(&key.as_str()) && !numeric_list {
                continue;
            }
            let written = value.is_string();
            resolve_value(value, &slots, &id, line, &format!("ops[{index}].{key}"))?;
            // The parser reads these two as integers and refuses `4.0`, which
            // is what every expression gives.
            if written
                && matches!(key.as_str(), "count" | "teeth")
                && let Some(number) = value.as_f64()
                && number.fract() == 0.0
                && (0.0..=f64::from(u32::MAX)).contains(&number)
            {
                *value = Value::from(number as u32);
            }
        }
    }
    Ok(())
}

/// The recipes `params` object, if any, parsed into expressions.
fn take_params(root: &mut Value) -> Result<Params, KernelError> {
    let Some(object) = root.as_object_mut() else {
        return Ok(Params::default());
    };
    let Some(value) = object.remove("params") else {
        return Ok(Params::default());
    };
    let Some(table) = value.as_object() else {
        return Err(KernelError::bad_input(
            "",
            0,
            "the recipe's 'params' must be an object of names and numbers, for example \
             {\"width\": 40, \"half\": \"width / 2\"}.",
        ));
    };
    let mut expressions = HashMap::with_capacity(table.len());
    for (name, value) in table {
        let expression = match value {
            Value::Number(number) => number.as_f64().map(Expr::Number).ok_or_else(|| {
                KernelError::bad_input(
                    "",
                    0,
                    format!(
                        "the parameter '{}' is not a number this build can hold.",
                        shown_text(name)
                    ),
                )
            }),
            Value::String(text) => parse(text).map_err(|problem| {
                KernelError::bad_input(
                    "",
                    0,
                    format!(
                        "the parameter '{}' is not a usable expression: {problem}.",
                        shown_text(name)
                    ),
                )
            }),
            _ => Err(KernelError::bad_input(
                "",
                0,
                format!(
                    "the parameter '{}' must be a number or an expression written as a \
                     string, not {}.",
                    shown_text(name),
                    json_kind(value)
                ),
            )),
        }?;
        expressions.insert(name.clone(), expression);
    }
    Ok(Params { expressions })
}

fn json_kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a true/false value",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

/// Show expression text or a parameter name in a refusal, shortened to 60
/// characters with `...` when it is longer.
///
/// A numeric field can hold any string, and a refusal must not echo a huge
/// value back whole: the reply has to stay small enough to read.
fn shown_text(text: &str) -> String {
    const LIMIT: usize = 60;
    if text.chars().count() <= LIMIT {
        return text.to_string();
    }
    let head: String = text.chars().take(LIMIT).collect();
    format!("{head}...")
}

/// Walk one numeric slot, replacing expression strings with numbers.
fn resolve_value(
    value: &mut Value,
    params: &HashMap<String, f64>,
    op: &str,
    line: u32,
    path: &str,
) -> Result<(), KernelError> {
    match value {
        Value::String(text) => {
            let number = eval_named(text, params).map_err(|problem| {
                KernelError::bad_input(
                    op,
                    line,
                    format!(
                        "the expression '{}' at {path} cannot be used here: {problem}. \
                         Write a number, or an expression of numbers and the recipe's params.{}",
                        shown_text(text),
                        crate::suggest::expression_advice(text, params.keys())
                    ),
                )
            })?;
            *value = Value::from(number);
            Ok(())
        }
        Value::Array(items) => {
            for (index, item) in items.iter_mut().enumerate() {
                resolve_value(item, params, op, line, &format!("{path}[{index}]"))?;
            }
            Ok(())
        }
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                if TEXT_KEYS.contains(&key.as_str()) {
                    continue;
                }
                resolve_value(child, params, op, line, &format!("{path}.{key}"))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Evaluate one expression string against already-resolved parameter values.
fn eval_named(text: &str, params: &HashMap<String, f64>) -> Result<f64, String> {
    let expression = parse(text)?;
    let mut lookup = |name: &str| -> Result<f64, String> {
        params
            .get(name)
            .copied()
            .ok_or_else(|| format!("there is no parameter named '{}'", shown_text(name)))
    };
    let number = eval(&expression, &mut lookup)?;
    finite(number)
}

fn finite(number: f64) -> Result<f64, String> {
    if number.is_finite() {
        Ok(number)
    } else {
        Err(
            "it does not give a finite number (a division by zero, or a value \
             outside the supported range: lengths 1e-6 to 1e6 mm, angles \
             -3600 to 3600 degrees)"
                .to_string(),
        )
    }
}

/// The parsed parameter table, resolved in dependency order.
#[derive(Default)]
struct Params {
    expressions: HashMap<String, Expr>,
}

impl Params {
    /// Resolve every parameter once, following references between them.
    fn resolve(&self) -> Result<HashMap<String, f64>, KernelError> {
        let mut values = HashMap::with_capacity(self.expressions.len());
        for name in self.expressions.keys() {
            self.resolve_one(name, &mut values, &mut Vec::new())
                .map_err(|problem| {
                    KernelError::bad_input(
                        "",
                        0,
                        format!(
                            "the parameter '{}' is not usable: {problem}.",
                            shown_text(name)
                        ),
                    )
                })?;
        }
        Ok(values)
    }

    fn resolve_one(
        &self,
        name: &str,
        values: &mut HashMap<String, f64>,
        stack: &mut Vec<String>,
    ) -> Result<f64, String> {
        if let Some(value) = values.get(name) {
            return Ok(*value);
        }
        let Some(expression) = self.expressions.get(name) else {
            return Err(format!(
                "there is no parameter named '{}'",
                shown_text(name)
            ));
        };
        if stack.iter().any(|seen| seen == name) {
            stack.push(name.to_string());
            let cycle = stack
                .iter()
                .map(|name| shown_text(name))
                .collect::<Vec<_>>()
                .join(" -> ");
            return Err(format!("the parameters depend on themselves ({cycle})"));
        }
        // Resolving a chain recurses once per parameter, so without a limit a
        // long chain would overflow the stack and take the process down.
        if stack.len() >= MAX_PARAM_DEPTH {
            return Err(format!(
                "the parameters are nested more than {MAX_PARAM_DEPTH} levels deep; \
                 split the chain over fewer parameters"
            ));
        }
        stack.push(name.to_string());
        let mut lookup = |other: &str| self.resolve_one(other, values, stack);
        let number = eval(expression, &mut lookup).and_then(finite);
        stack.pop();
        let number = number?;
        values.insert(name.to_string(), number);
        Ok(number)
    }
}

/// One expression.
#[derive(Debug, Clone, PartialEq)]
enum Expr {
    Number(f64),
    Parameter(String),
    Negate(Box<Expr>),
    Binary(Binary, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Binary {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Power,
}

/// Parse one expression. The error is written for a person and points at the
/// character that stopped the parser.
fn parse(text: &str) -> Result<Expr, String> {
    let tokens = tokenize(text)?;
    let mut parser = Parser {
        tokens,
        position: 0,
        text,
    };
    let expression = parser.sum()?;
    if let Some(token) = parser.peek() {
        return Err(parser.unexpected(token));
    }
    Ok(expression)
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Name(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    Open,
    Close,
    Comma,
}

/// Longest expression that is read, in numbers, names and signs.
const MAX_TOKENS: usize = 400;

/// Deepest chain of parameters depending on each other that is resolved.
const MAX_PARAM_DEPTH: usize = 256;

fn tokenize(text: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        if c.is_whitespace() {
            at += 1;
            continue;
        }
        let single = match c {
            '+' => Some(Token::Plus),
            '-' => Some(Token::Minus),
            '*' => Some(Token::Star),
            '/' => Some(Token::Slash),
            '%' => Some(Token::Percent),
            '^' => Some(Token::Caret),
            '(' => Some(Token::Open),
            ')' => Some(Token::Close),
            ',' => Some(Token::Comma),
            _ => None,
        };
        if let Some(token) = single {
            tokens.push(token);
            at += 1;
            continue;
        }
        if c.is_ascii_digit() || c == '.' {
            let start = at;
            while at < chars.len() && chars[at].is_ascii_digit() {
                at += 1;
            }
            if at < chars.len() && chars[at] == '.' {
                at += 1;
                while at < chars.len() && chars[at].is_ascii_digit() {
                    at += 1;
                }
            }
            if at < chars.len() && (chars[at] == 'e' || chars[at] == 'E') {
                let exponent = at;
                at += 1;
                if at < chars.len() && (chars[at] == '+' || chars[at] == '-') {
                    at += 1;
                }
                let digits = at;
                while at < chars.len() && chars[at].is_ascii_digit() {
                    at += 1;
                }
                if digits == at {
                    at = exponent;
                }
            }
            let number: String = chars[start..at].iter().collect();
            let number = number.parse::<f64>().map_err(|_| {
                format!(
                    "the number '{}' at character {} is not readable",
                    shown_text(&number),
                    start + 1
                )
            })?;
            tokens.push(Token::Number(number));
            continue;
        }
        if c == '$' {
            let at_sign = at;
            at += 1;
            let start = at;
            while at < chars.len() && (chars[at].is_ascii_alphanumeric() || chars[at] == '_') {
                at += 1;
            }
            if start == at {
                return Err(format!(
                    "the '$' at character {} must be followed by a parameter name, as in $w/2",
                    at_sign + 1
                ));
            }
            tokens.push(Token::Name(chars[start..at].iter().collect()));
            continue;
        }
        if c == '{' {
            let at_brace = at;
            at += 1;
            while at < chars.len() && chars[at].is_whitespace() {
                at += 1;
            }
            let start = at;
            while at < chars.len() && (chars[at].is_ascii_alphanumeric() || chars[at] == '_') {
                at += 1;
            }
            if start == at {
                return Err(format!(
                    "the '{{' at character {} must contain a parameter name, as in {{w}}",
                    at_brace + 1
                ));
            }
            let name_end = at;
            while at < chars.len() && chars[at].is_whitespace() {
                at += 1;
            }
            if at >= chars.len() || chars[at] != '}' {
                return Err(format!(
                    "the parameter at character {} is missing its closing '}}'",
                    at_brace + 1
                ));
            }
            at += 1;
            tokens.push(Token::Name(chars[start..name_end].iter().collect()));
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let start = at;
            while at < chars.len() && (chars[at].is_ascii_alphanumeric() || chars[at] == '_') {
                at += 1;
            }
            tokens.push(Token::Name(chars[start..at].iter().collect()));
            continue;
        }
        return Err(format!(
            "character '{}' at position {} is not arithmetic",
            c,
            at + 1
        ));
    }
    if tokens.is_empty() {
        return Err("it is empty".to_string());
    }
    // Reading and evaluating recurse once per nested part, so a long enough
    // text would overflow the stack and take the whole process down.
    if tokens.len() > MAX_TOKENS {
        return Err(format!(
            "it has {} parts and at most {MAX_TOKENS} are read; split it over several params",
            tokens.len()
        ));
    }
    Ok(tokens)
}

struct Parser<'a> {
    tokens: Vec<Token>,
    position: usize,
    text: &'a str,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.position)
    }

    fn take(&mut self, expected: &Token) -> bool {
        if self.peek() == Some(expected) {
            self.position += 1;
            true
        } else {
            false
        }
    }

    fn unexpected(&self, token: &Token) -> String {
        format!(
            "unexpected {} in '{}' at character {}",
            describe(token),
            shown_text(self.text),
            self.position + 1
        )
    }

    fn sum(&mut self) -> Result<Expr, String> {
        let mut left = self.product()?;
        loop {
            let operation = match self.peek() {
                Some(Token::Plus) => Binary::Add,
                Some(Token::Minus) => Binary::Subtract,
                _ => return Ok(left),
            };
            self.position += 1;
            let right = self.product()?;
            left = Expr::Binary(operation, Box::new(left), Box::new(right));
        }
    }

    fn product(&mut self) -> Result<Expr, String> {
        let mut left = self.unary()?;
        loop {
            let operation = match self.peek() {
                Some(Token::Star) => Binary::Multiply,
                Some(Token::Slash) => Binary::Divide,
                Some(Token::Percent) => Binary::Remainder,
                _ => return Ok(left),
            };
            self.position += 1;
            let right = self.unary()?;
            left = Expr::Binary(operation, Box::new(left), Box::new(right));
        }
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.take(&Token::Minus) {
            return Ok(Expr::Negate(Box::new(self.unary()?)));
        }
        if self.take(&Token::Plus) {
            return self.unary();
        }
        self.power()
    }

    fn power(&mut self) -> Result<Expr, String> {
        let base = self.primary()?;
        if self.take(&Token::Caret) {
            // Right associative, and the exponent may itself be negated.
            // The base is a primary, so `-2 ^ 2` is `-(2 ^ 2)`.
            let exponent = self.unary()?;
            return Ok(Expr::Binary(
                Binary::Power,
                Box::new(base),
                Box::new(exponent),
            ));
        }
        Ok(base)
    }

    fn primary(&mut self) -> Result<Expr, String> {
        let Some(token) = self.peek().cloned() else {
            return Err(format!(
                "the expression '{}' ends too early",
                shown_text(self.text)
            ));
        };
        match token {
            Token::Number(number) => {
                self.position += 1;
                Ok(Expr::Number(number))
            }
            Token::Name(name) => {
                self.position += 1;
                if self.take(&Token::Open) {
                    let mut arguments = Vec::new();
                    if !self.take(&Token::Close) {
                        loop {
                            arguments.push(self.sum()?);
                            if self.take(&Token::Close) {
                                break;
                            }
                            if !self.take(&Token::Comma) {
                                let found = self.peek().cloned().unwrap_or(Token::Close);
                                return Err(self.unexpected(&found));
                            }
                        }
                    }
                    Ok(Expr::Call(name, arguments))
                } else if let Some(constant) = constant(&name) {
                    Ok(Expr::Number(constant))
                } else {
                    Ok(Expr::Parameter(name))
                }
            }
            Token::Open => {
                self.position += 1;
                let inner = self.sum()?;
                if !self.take(&Token::Close) {
                    let found = self.peek().cloned().unwrap_or(Token::Close);
                    return Err(self.unexpected(&found));
                }
                Ok(inner)
            }
            other => Err(self.unexpected(&other)),
        }
    }
}

fn describe(token: &Token) -> String {
    match token {
        Token::Number(number) => format!("the number {number}"),
        Token::Name(name) => format!("'{}'", shown_text(name)),
        Token::Plus => "'+'".to_string(),
        Token::Minus => "'-'".to_string(),
        Token::Star => "'*'".to_string(),
        Token::Slash => "'/'".to_string(),
        Token::Percent => "'%'".to_string(),
        Token::Caret => "'^'".to_string(),
        Token::Open => "'('".to_string(),
        Token::Close => "')'".to_string(),
        Token::Comma => "','".to_string(),
    }
}

fn constant(name: &str) -> Option<f64> {
    Some(match name {
        "pi" => std::f64::consts::PI,
        "e" => std::f64::consts::E,
        "tau" => std::f64::consts::TAU,
        _ => return None,
    })
}

/// Evaluate an expression, asking `lookup` for the value of a parameter.
fn eval(
    expression: &Expr,
    lookup: &mut dyn FnMut(&str) -> Result<f64, String>,
) -> Result<f64, String> {
    Ok(match expression {
        Expr::Number(number) => *number,
        Expr::Parameter(name) => lookup(name)?,
        Expr::Negate(inner) => -eval(inner, lookup)?,
        Expr::Binary(operation, left, right) => {
            let a = eval(left, lookup)?;
            let b = eval(right, lookup)?;
            match operation {
                Binary::Add => a + b,
                Binary::Subtract => a - b,
                Binary::Multiply => a * b,
                Binary::Divide => {
                    if b == 0.0 {
                        return Err("it divides by zero".to_string());
                    }
                    a / b
                }
                Binary::Remainder => {
                    if b == 0.0 {
                        return Err("it takes a remainder by zero".to_string());
                    }
                    a % b
                }
                Binary::Power => a.powf(b),
            }
        }
        Expr::Call(name, arguments) => {
            let mut values = Vec::with_capacity(arguments.len());
            for argument in arguments {
                values.push(eval(argument, lookup)?);
            }
            call(name, &values)?
        }
    })
}

fn call(name: &str, values: &[f64]) -> Result<f64, String> {
    let one = |what: &str| -> Result<f64, String> {
        match values {
            [value] => Ok(*value),
            _ => Err(format!("{what} takes one argument, not {}", values.len())),
        }
    };
    match name {
        "sqrt" => Ok(one("sqrt")?.sqrt()),
        "abs" => Ok(one("abs")?.abs()),
        "sin" => Ok(one("sin")?.sin()),
        "cos" => Ok(one("cos")?.cos()),
        "tan" => Ok(one("tan")?.tan()),
        "asin" => Ok(one("asin")?.asin()),
        "acos" => Ok(one("acos")?.acos()),
        "atan" => Ok(one("atan")?.atan()),
        "exp" => Ok(one("exp")?.exp()),
        "ln" => Ok(one("ln")?.ln()),
        "log10" => Ok(one("log10")?.log10()),
        "floor" => Ok(one("floor")?.floor()),
        "ceil" => Ok(one("ceil")?.ceil()),
        "round" => Ok(one("round")?.round()),
        "hypot" | "atan2" | "min" | "max" => match (name, values) {
            ("atan2", [y, x]) => Ok(y.atan2(*x)),
            ("hypot", [x, y]) => Ok(x.hypot(*y)),
            ("min", _) if !values.is_empty() => {
                Ok(values.iter().copied().fold(f64::INFINITY, f64::min))
            }
            ("max", _) if !values.is_empty() => {
                Ok(values.iter().copied().fold(f64::NEG_INFINITY, f64::max))
            }
            (_, _) => Err(format!(
                "{name} takes {}, not {}",
                if name == "min" || name == "max" {
                    "at least one argument"
                } else {
                    "two arguments"
                },
                values.len()
            )),
        },
        _ => Err(format!("there is no function named '{}'", shown_text(name))),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn resolve_text(text: &str) -> Result<Value, KernelError> {
        let mut value: Value = serde_json::from_str(text).unwrap();
        resolve(&mut value)?;
        Ok(value)
    }

    fn number(text: &str) -> f64 {
        let mut params = HashMap::new();
        params.insert("w".to_string(), 10.0);
        params.insert("t".to_string(), 2.0);
        eval_named(text, &params).unwrap()
    }

    #[test]
    fn arithmetic_follows_the_usual_precedence() {
        assert_eq!(number("1 + 2 * 3"), 7.0);
        assert_eq!(number("(1 + 2) * 3"), 9.0);
        assert_eq!(number("2 ^ 3 ^ 2"), 512.0);
        assert_eq!(number("-2 ^ 2"), -4.0);
        assert_eq!(number("7 % 4"), 3.0);
        assert_eq!(number("w / 4"), 2.5);
        assert_eq!(number("2 * pi"), std::f64::consts::TAU);
        assert!((number("hypot(3, 4)") - 5.0).abs() < 1e-12);
        assert_eq!(number("max(1, 7, 3)"), 7.0);
    }

    #[test]
    fn dollar_and_braces_mark_a_parameter() {
        assert_eq!(number("$w/2"), 5.0);
        assert_eq!(number("{w}-2*{t}"), 6.0);
        assert_eq!(number("$w + {t}"), 12.0);
        assert_eq!(number("{ w } / 2"), 5.0);
        assert_eq!(number("sin(pi / 2) * $w"), 10.0);
    }

    #[test]
    fn malformed_parameter_marks_say_where() {
        let error = number_error("$");
        assert!(error.contains("'$' at character 1"), "{error}");
        let error = number_error("{w");
        assert!(error.contains("closing '}'"), "{error}");
        let error = number_error("{}");
        assert!(error.contains("parameter name"), "{error}");
    }

    fn number_error(text: &str) -> String {
        let mut params = HashMap::new();
        params.insert("w".to_string(), 10.0);
        eval_named(text, &params).unwrap_err()
    }

    #[test]
    fn params_resolve_in_any_order_and_feed_numeric_slots() {
        let root = resolve_text(
            r#"{"params": {"half": "width / 2", "width": 40},
                "ops": [{"id": "plate", "line": 3, "op": "box",
                         "size": ["$width", "{half}", "sqrt(16)"]}]}"#,
        )
        .unwrap();
        assert!(root.get("params").is_none());
        assert_eq!(root["ops"][0]["size"], json!([40.0, 20.0, 4.0]));
    }

    #[test]
    fn names_are_not_expressions_even_when_they_match_a_param() {
        let root = resolve_text(
            r#"{"params": {"base": 5, "plate": 7},
                "ops": [{"id": "plate", "op": "fuse", "base": "base",
                         "tools": ["plate"]}]}"#,
        )
        .unwrap();
        assert_eq!(root["ops"][0]["id"], "plate");
        assert_eq!(root["ops"][0]["base"], "base");
        assert_eq!(root["ops"][0]["tools"], json!(["plate"]));
    }

    #[test]
    fn unknown_names_and_bad_syntax_name_the_operation() {
        let error = resolve_text(
            r#"{"ops": [{"id": "a", "line": 4, "op": "sphere",
                         "radius": "wide + 1"}]}"#,
        )
        .unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert_eq!(error.op, "a");
        assert_eq!(error.line, 4);
        assert!(error.message.contains("no parameter named 'wide'"));
        assert!(
            error.message.contains("at ops[0].radius"),
            "{}",
            error.message
        );

        let error =
            resolve_text(r#"{"ops": [{"id": "a", "line": 2, "op": "sphere", "radius": "2 *"}]}"#)
                .unwrap_err();
        assert!(error.message.contains("ends too early"));
    }

    #[test]
    fn a_parameter_cycle_is_reported() {
        let error =
            resolve_text(r#"{"params": {"a": "b + 1", "b": "a + 1"}, "ops": []}"#).unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("depend on themselves"));
    }

    #[test]
    fn division_by_zero_and_non_finite_results_are_refused() {
        let error =
            resolve_text(r#"{"ops": [{"id": "a", "line": 1, "op": "sphere", "radius": "1 / 0"}]}"#)
                .unwrap_err();
        assert!(error.message.contains("divides by zero"));

        let error = resolve_text(
            r#"{"ops": [{"id": "a", "line": 1, "op": "sphere", "radius": "sqrt(-1)"}]}"#,
        )
        .unwrap_err();
        assert!(error.message.contains("finite"));
    }

    #[test]
    fn a_huge_numeric_field_string_is_shortened_in_the_error() {
        let huge = "x".repeat(1_000_000);
        let text =
            format!(r#"{{"ops": [{{"id": "a", "line": 1, "op": "sphere", "radius": "{huge}"}}]}}"#);
        let error = resolve_text(&text).unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.len() < 500, "{}", error.message.len());
        assert!(
            error.message.contains(&format!("'{}...'", "x".repeat(60))),
            "{}",
            error.message
        );
        assert!(!error.message.contains(&"x".repeat(61)));
        assert!(
            error.message.contains("at ops[0].radius"),
            "{}",
            error.message
        );

        // A huge number token and a huge function name are shortened too.
        let error = number_error(&"1".repeat(100_000));
        assert!(error.len() < 500, "{}", error.len());
        let error = number_error(&format!("{}(1)", "f".repeat(100_000)));
        assert!(error.len() < 500, "{}", error.len());
        assert!(error.contains("..."), "{error}");
    }

    #[test]
    fn params_that_are_not_numbers_are_refused() {
        let error = resolve_text(r#"{"params": {"a": [1, 2]}, "ops": []}"#).unwrap_err();
        assert!(error.message.contains("must be a number"));
        let error = resolve_text(r#"{"params": {"a": true}, "ops": []}"#).unwrap_err();
        assert!(error.message.contains("must be a number"));
    }

    #[test]
    fn a_deep_parameter_chain_is_refused_instead_of_overflowing_the_stack() {
        let mut params = serde_json::Map::new();
        params.insert("p0".to_string(), json!(1));
        for k in 1..2000 {
            params.insert(format!("p{k}"), json!(format!("p{} + 1", k - 1)));
        }
        let mut root = json!({
            "params": params,
            "ops": [{"id": "a", "op": "box", "size": ["p1999", 10, 10]}]
        });
        let error = resolve(&mut root).unwrap_err();
        assert_eq!(error.code.as_str(), "BAD_INPUT");
        assert!(error.message.contains("nested"), "{}", error.message);
        assert!(error.message.chars().count() <= 2048, "{}", error.message);
    }
}
