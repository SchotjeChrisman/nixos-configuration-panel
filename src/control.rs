//! Which control an option gets, from the type description in the option list,
//! and which values that control may hand on.

use serde_json::Value;

/// A spin button holds an `f64`, which is exact up to this size.
const LARGEST_EXACT_NUMBER: i64 = (1 << 53) - 1;

#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Switch,
    /// No choice made shows as nothing selected, when the type allows null.
    Choice {
        choices: Vec<String>,
        may_be_null: bool,
    },
    Number {
        lowest: i64,
        highest: i64,
    },
    /// Null shows as an empty field, when the type allows it.
    Text {
        may_be_empty: bool,
        may_be_null: bool,
    },
}

impl Control {
    /// `None` for types the panel does not edit yet (lists, paths, packages and the like).
    /// A switch or a number cannot show null, so with `null or` they stay
    /// read-only while the value is null.
    pub fn for_type(type_name: &str) -> Option<Control> {
        if let Some(type_name) = type_name.strip_prefix("null or ") {
            return Control::for_type(type_name).map(Control::allowing_null);
        }
        match type_name {
            "boolean" => Some(Control::Switch),
            "string" | "(optionally newline-terminated) single-line string" => Some(text(true)),
            "non-empty string" => Some(text(false)),
            "signed integer" => Some(number(-LARGEST_EXACT_NUMBER, LARGEST_EXACT_NUMBER)),
            "unsigned integer, meaning >=0" => Some(number(0, LARGEST_EXACT_NUMBER)),
            "positive integer, meaning >0" => Some(number(1, LARGEST_EXACT_NUMBER)),
            // Nix checks the pattern when it builds; the panel has no pattern engine.
            _ if type_name.starts_with("string matching the pattern ") => Some(text(true)),
            _ => choice(type_name).or_else(|| integer_range(type_name)),
        }
    }

    /// The control for one entry of a list option (`list of string`,
    /// `list of (one of "a", "b")`).
    pub fn for_list(type_name: &str) -> Option<Control> {
        let element = type_name.strip_prefix("list of ")?;
        let element = element
            .strip_prefix('(')
            .and_then(|inner| inner.strip_suffix(')'))
            .unwrap_or(element);
        Control::for_type(element)
    }

    fn allowing_null(self) -> Control {
        match self {
            Control::Choice { choices, .. } => Control::Choice {
                choices,
                may_be_null: true,
            },
            Control::Text { may_be_empty, .. } => Control::Text {
                may_be_empty,
                may_be_null: true,
            },
            other => other,
        }
    }

    pub fn accepts(&self, value: &Value) -> bool {
        match (self, value) {
            (Control::Switch, Value::Bool(_)) => true,
            (
                Control::Choice { may_be_null, .. } | Control::Text { may_be_null, .. },
                Value::Null,
            ) => *may_be_null,
            (Control::Choice { choices, .. }, Value::String(text)) => choices.contains(text),
            (Control::Number { lowest, highest }, Value::Number(number)) => number
                .as_i64()
                .is_some_and(|number| (*lowest..=*highest).contains(&number)),
            (Control::Text { may_be_empty, .. }, Value::String(text)) => {
                (*may_be_empty || !text.is_empty()) && !text.contains('\n')
            }
            _ => false,
        }
    }
}

fn text(may_be_empty: bool) -> Control {
    Control::Text {
        may_be_empty,
        may_be_null: false,
    }
}

fn number(lowest: i64, highest: i64) -> Control {
    Control::Number {
        lowest: lowest.max(-LARGEST_EXACT_NUMBER),
        highest: highest.min(LARGEST_EXACT_NUMBER),
    }
}

/// `one of "a", "b"`; enums of numbers or booleans are left out.
fn choice(type_name: &str) -> Option<Control> {
    let quoted = type_name.strip_prefix("one of \"")?.strip_suffix('"')?;
    Some(Control::Choice {
        choices: quoted.split("\", \"").map(String::from).collect(),
        may_be_null: false,
    })
}

/// `integer between 1 and 10 (both inclusive)` and
/// `16 bit unsigned integer; between 0 and 65535 (both inclusive)`.
fn integer_range(type_name: &str) -> Option<Control> {
    let bounds = type_name
        .strip_prefix("integer between ")
        .or_else(|| {
            let (start, bounds) = type_name.split_once("; between ")?;
            let (size, kind) = start.split_once(' ')?;
            let is_sized_integer = size.parse::<u8>().is_ok()
                && matches!(kind, "bit unsigned integer" | "bit signed integer");
            Some(bounds).filter(|_| is_sized_integer)
        })?
        .strip_suffix(" (both inclusive)")?;
    let (lowest, highest) = bounds.split_once(" and ")?;
    Some(number(lowest.parse().ok()?, highest.parse().ok()?))
}

/// The value of a default written as a plain Nix literal (`false`, `22`, `"text"`),
/// as the option list shows it. Anything computed is `None`.
pub fn literal_value(text: &str) -> Option<Value> {
    match text {
        "true" => return Some(Value::Bool(true)),
        "false" => return Some(Value::Bool(false)),
        _ => {}
    }
    if let Ok(number) = text.parse::<i64>() {
        return Some(Value::from(number));
    }
    let quoted = text.strip_prefix('"')?.strip_suffix('"')?;
    unescape(quoted).map(Value::String)
}

/// The entries of a list default written as plain literals (`[ 22 "text" ]`).
/// Anything computed is `None`.
pub fn literal_list(text: &str) -> Option<Vec<Value>> {
    let inside = text.trim().strip_prefix('[')?.strip_suffix(']')?;
    let mut entries = Vec::new();
    let mut rest = inside.trim_start();
    while !rest.is_empty() {
        let length = if rest.starts_with('"') {
            quoted_length(rest)?
        } else {
            rest.find(char::is_whitespace).unwrap_or(rest.len())
        };
        entries.push(literal_value(&rest[..length])?);
        rest = rest[length..].trim_start();
    }
    Some(entries)
}

/// The length of the string literal `text` starts with, quotes included.
fn quoted_length(text: &str) -> Option<usize> {
    let mut is_escaped = false;
    for (position, character) in text.char_indices().skip(1) {
        match character {
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            '"' => return Some(position + 1),
            _ => {}
        }
    }
    None
}

/// Undoes the escapes `lib.generators.toPretty` writes into a one-line string.
fn unescape(quoted: &str) -> Option<String> {
    let mut text = String::with_capacity(quoted.len());
    let mut characters = quoted.chars();
    while let Some(character) = characters.next() {
        match character {
            '"' => return None,
            '\\' => text.push(match characters.next()? {
                'n' => '\n',
                escaped @ ('\\' | '"' | '$') => escaped,
                _ => return None,
            }),
            other => text.push(other),
        }
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn picks_a_control_for_each_plain_type() {
        assert_eq!(Control::for_type("boolean"), Some(Control::Switch));
        assert_eq!(
            Control::for_type(r#"one of "yes", "no", "prohibit-password""#),
            Some(Control::Choice {
                choices: vec!["yes".into(), "no".into(), "prohibit-password".into()],
                may_be_null: false,
            })
        );
        assert_eq!(
            Control::for_type("16 bit unsigned integer; between 0 and 65535 (both inclusive)"),
            Some(Control::Number {
                lowest: 0,
                highest: 65535
            })
        );
        assert_eq!(
            Control::for_type("integer between -20 and 19 (both inclusive)"),
            Some(Control::Number {
                lowest: -20,
                highest: 19
            })
        );
        assert_eq!(Control::for_type("non-empty string"), Some(text(false)));
    }

    #[test]
    fn null_shows_only_where_a_control_can_show_it() {
        let choice = Control::for_type(r#"null or one of "yes", "no""#).unwrap();
        assert!(choice.accepts(&json!(null)));
        assert!(choice.accepts(&json!("no")));

        let name = Control::for_type("null or string").unwrap();
        assert!(name.accepts(&json!(null)));

        let switch = Control::for_type("null or boolean").unwrap();
        assert_eq!(switch, Control::Switch);
        assert!(!switch.accepts(&json!(null)));
        assert!(!text(true).accepts(&json!(null)));
    }

    #[test]
    fn leaves_other_types_alone() {
        for type_name in [
            "list of string",
            "null or list of string",
            "one of 1, 2, 3",
            r#"value "only" (singular enum)"#,
            "absolute path",
            "package",
            "integer or floating point number between 0 and 1 (both inclusive)",
        ] {
            assert_eq!(Control::for_type(type_name), None, "{type_name}");
        }
    }

    #[test]
    fn accepts_only_values_of_its_type() {
        let port =
            Control::for_type("16 bit unsigned integer; between 0 and 65535 (both inclusive)")
                .unwrap();
        assert!(port.accepts(&json!(22)));
        assert!(!port.accepts(&json!(65536)));
        assert!(!port.accepts(&json!("22")));

        let name = text(false);
        assert!(name.accepts(&json!("laptop")));
        assert!(!name.accepts(&json!("")));
        assert!(!name.accepts(&json!("two\nlines")));

        let choice = Control::for_type(r#"one of "yes", "no""#).unwrap();
        assert!(choice.accepts(&json!("no")));
        assert!(!choice.accepts(&json!("maybe")));
    }

    #[test]
    fn picks_the_control_of_a_list_entry() {
        assert_eq!(Control::for_list("list of string"), Some(text(true)));
        assert_eq!(
            Control::for_list(
                "list of 16 bit unsigned integer; between 0 and 65535 (both inclusive)"
            ),
            Some(number(0, 65535))
        );
        assert_eq!(
            Control::for_list("list of string matching the pattern [a-z]+[.](service|socket)"),
            Some(text(true))
        );
        assert_eq!(Control::for_list("list of (submodule)"), None);
        assert_eq!(
            Control::for_list(
                "list of attribute set of 16 bit unsigned integer; between 0 and 65535 (both inclusive)"
            ),
            None
        );
        assert_eq!(Control::for_list("list of package"), None);
        assert_eq!(Control::for_list("string"), None);
    }

    #[test]
    fn reads_lists_of_plain_literals_only() {
        assert_eq!(literal_list("[ ]"), Some(vec![]));
        assert_eq!(literal_list("[\n  22\n]"), Some(vec![json!(22)]));
        assert_eq!(
            literal_list(r#"[ "a b" "say \"x\"" 3 ]"#),
            Some(vec![json!("a b"), json!("say \"x\""), json!(3)])
        );
        assert_eq!(literal_list("[ pkgs.vim ]"), None);
        assert_eq!(literal_list(r#"[ "unclosed ]"#), None);
        assert_eq!(literal_list("22"), None);
    }

    #[test]
    fn reads_plain_literals_only() {
        assert_eq!(literal_value("false"), Some(json!(false)));
        assert_eq!(literal_value("-3"), Some(json!(-3)));
        assert_eq!(
            literal_value(r#""say \"hi\" \${x} \\ end""#),
            Some(json!(r#"say "hi" ${x} \ end"#))
        );
        assert_eq!(literal_value("config.networking.hostName"), None);
        assert_eq!(literal_value(r#""a" + "b""#), None);
        assert_eq!(literal_value("[ 22 ]"), None);
    }
}
