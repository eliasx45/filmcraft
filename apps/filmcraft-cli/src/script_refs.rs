//! References between the lines of a `run` script.
//!
//! Ids are handed out by the commands that make things (`file.import` → `{"items": [8, 9]}`,
//! `timeline.place` → `{"clips": [12]}`), so a script cannot know them when it is written. A line
//! can name its result with `"as": "music"`; a later line's params then use `"$music.items.0"`,
//! which is replaced by that JSON value before the command runs. `$_` is the result of the last
//! line that succeeded. A path is dot-separated: object keys, or array indexes.
//!
//! Only a whole string that starts with `$` and an identifier is a reference, so paths such as
//! `"/Volumes/$14k Edit/a.mov"` and prices such as `"$14k"` stay text; `$$` writes a literal `$`.
//! A reference to a name no earlier line defined, or a path that is not in the result, is an error
//! on that line, never a silently dropped parameter.

use std::collections::HashMap;

use serde_json::Value;

/// The result of the last line that succeeded.
pub const LAST: &str = "_";

pub fn is_name(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|f| f.is_ascii_alphabetic() || f == '_') && c.all(|x| x.is_ascii_alphanumeric() || x == '_')
}

/// `v` with every reference replaced by the value it points at in `vars`.
pub fn resolve(v: &Value, vars: &HashMap<String, Value>) -> Result<Value, String> {
    match v {
        Value::String(s) => resolve_str(s, vars),
        Value::Array(a) => a.iter().map(|x| resolve(x, vars)).collect::<Result<Vec<_>, _>>().map(Value::Array),
        Value::Object(o) => o.iter().map(|(k, x)| resolve(x, vars).map(|r| (k.clone(), r))).collect::<Result<serde_json::Map<_, _>, _>>().map(Value::Object),
        other => Ok(other.clone()),
    }
}

fn resolve_str(s: &str, vars: &HashMap<String, Value>) -> Result<Value, String> {
    if let Some(rest) = s.strip_prefix("$$") {
        return Ok(Value::String(format!("${rest}")));
    }
    let Some(reference) = s.strip_prefix('$') else { return Ok(Value::String(s.to_string())) };
    let mut parts = reference.split('.');
    let name = parts.next().unwrap_or_default();
    if !is_name(name) {
        return Ok(Value::String(s.to_string()));
    }
    let mut at = vars.get(name).ok_or_else(|| {
        if name == LAST {
            format!("`{s}`: no earlier line has succeeded yet")
        } else {
            format!("`{s}`: no earlier line is named `{name}` (add \"as\": \"{name}\" to it; write $$ for a literal $)")
        }
    })?;
    let mut walked = format!("${name}");
    for key in parts {
        let next = match at {
            Value::Object(o) => o.get(key),
            Value::Array(a) => key.parse::<usize>().ok().and_then(|i| a.get(i)),
            _ => None,
        };
        at = next.ok_or_else(|| {
            let shown: String = at.to_string().chars().take(200).collect();
            format!("`{s}`: no `{key}` in {walked} = {shown}")
        })?;
        walked.push('.');
        walked.push_str(key);
    }
    Ok(at.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn vars() -> HashMap<String, Value> {
        HashMap::from([("media".to_string(), json!({"items": [8, 9]})), (LAST.to_string(), json!({"clips": [12]}))])
    }

    #[test]
    fn references_become_the_values_they_name() {
        let p = json!({"item": "$media.items.1", "clips": ["$_.clips.0"], "whole": "$media", "n": 3});
        assert_eq!(resolve(&p, &vars()).unwrap(), json!({"item": 9, "clips": [12], "whole": {"items": [8, 9]}, "n": 3}));
    }

    #[test]
    fn text_that_only_looks_like_a_reference_stays_text() {
        for s in ["/Volumes/$14k Edit/a.mov", "$14k", "$", "$.x", "costs $5", "$$media"] {
            let got = resolve(&json!(s), &vars()).unwrap();
            let want = if s == "$$media" { "$media" } else { s };
            assert_eq!(got, json!(want), "{s}");
        }
    }

    #[test]
    fn a_missing_name_or_path_is_an_error_that_says_which() {
        let e = resolve(&json!({"item": "$music.items.0"}), &vars()).unwrap_err();
        assert!(e.contains("music") && e.contains("\"as\""), "{e}");
        let e = resolve(&json!("$media.items.5"), &vars()).unwrap_err();
        assert!(e.contains("`5`") && e.contains("$media.items"), "{e}");
        assert!(resolve(&json!("$_.clips.0"), &HashMap::new()).unwrap_err().contains("no earlier line"));
    }
}
