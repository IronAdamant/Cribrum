//! Spill: keep long tool output out of the thinking agent's context.
//!
//! When a tool result is larger than the threshold, every long string in it
//! (and every long list of strings) is written to its own file and replaced
//! in place by a short summary that names the file. Everything else in the
//! result stays as it was, so the replacement keeps the tool's shape: a Bash
//! result is still an object with `stdout`, `stderr`, `interrupted` and
//! `isImage`, and MCP content blocks are still blocks.

use crate::json::{self, Value};
use crate::receipt::Kind;
use crate::transcript::cut;

/// Default size of a tool result, as one line of JSON, above which it spills.
pub const DEFAULT_THRESHOLD: usize = 10_000;

/// A string (or joined list) shorter than this stays in place.
pub const FIELD_MIN: usize = 1_000;

/// List entries kept in place when a long list spills.
const LIST_KEEP: usize = 20;

/// Tools whose output the agent needs whole to work: reading a file before
/// editing it, its own edits, and subagents, which already summarise.
const NEVER_SPILL: &[&str] = &[
    "Read",
    "Edit",
    "MultiEdit",
    "Write",
    "NotebookEdit",
    "NotebookRead",
    "Task",
    "Agent",
    "TodoWrite",
    "ExitPlanMode",
    "AskUserQuestion",
];

/// One spilled field: a name for its file, and the full text.
pub struct Field {
    pub name: String,
    pub text: String,
}

pub struct Spill {
    pub replacement: Value,
    pub fields: Vec<Field>,
}

/// Whether this tool's result may be spilled at all.
pub fn may_spill(tool_name: &str, tool_input: &Value) -> bool {
    if NEVER_SPILL.contains(&tool_name) {
        return false;
    }
    // Reading back a spilled original must not spill it again.
    let reads_store = tool_input
        .str_at("command")
        .map(|c| c.contains(".cribrum/store"))
        .unwrap_or(false);
    !reads_store
}

/// Claude Code cuts a long Bash `stdout` (at 30,000 characters in 2.1.337)
/// and keeps the full text in a file named by `persistedOutputPath`. This
/// puts the full text back into `stdout` and drops the two `persisted*`
/// fields, so the spilled original is whole and Claude Code shows the
/// replacement as it is, not as a 2 KB preview of it.
pub fn restore_persisted(response: &Value) -> Value {
    let Value::Object(pairs) = response else {
        return response.clone();
    };
    let Some(path) = response.str_at("persistedOutputPath") else {
        return response.clone();
    };
    let Ok(full) = std::fs::read(path) else {
        return response.clone();
    };
    let full = String::from_utf8_lossy(&full).into_owned();
    let shorter = response
        .str_at("stdout")
        .map(|s| s.len() < full.len())
        .unwrap_or(false);
    if !shorter {
        return response.clone();
    }
    Value::Object(
        pairs
            .iter()
            .filter(|(k, _)| k != "persistedOutputPath" && k != "persistedOutputSize")
            .map(|(k, v)| {
                if k == "stdout" {
                    (k.clone(), Value::String(full.clone()))
                } else {
                    (k.clone(), v.clone())
                }
            })
            .collect(),
    )
}

/// The size used against the threshold: the result as one line of JSON.
pub fn size(response: &Value) -> usize {
    json::to_line(response).len()
}

/// Builds the replacement. `path_of(name)` gives the display path of the
/// file that will hold field `name`; `label` names the tool call.
pub fn plan(response: &Value, label: &str, path_of: &dyn Fn(&str) -> String) -> Spill {
    let mut fields = Vec::new();
    let replacement = shrink(response, "", label, path_of, &mut fields);
    Spill {
        replacement,
        fields,
    }
}

fn field_name(parent: &str, key: &str) -> String {
    let key: String = key
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    match (parent.is_empty(), key.is_empty()) {
        (true, true) => "output".to_string(),
        (true, false) => key,
        (false, true) => parent.to_string(),
        (false, false) => format!("{parent}_{key}"),
    }
}

fn shrink(
    value: &Value,
    name: &str,
    label: &str,
    path_of: &dyn Fn(&str) -> String,
    fields: &mut Vec<Field>,
) -> Value {
    match value {
        Value::String(text) if text.chars().count() >= FIELD_MIN => {
            let name = field_name(name, "");
            let name = unique(&name, fields);
            let summary = summarise(text, &format!("{label} ({name})"), &path_of(&name));
            fields.push(Field {
                name,
                text: text.clone(),
            });
            Value::String(summary)
        }
        Value::Array(items) => {
            let all_strings = items.iter().all(|v| matches!(v, Value::String(_)));
            let joined_len: usize = items
                .iter()
                .filter_map(Value::as_str)
                .map(|s| s.chars().count() + 1)
                .sum();
            if all_strings && items.len() > LIST_KEEP && joined_len >= FIELD_MIN {
                let name = unique(&field_name(name, ""), fields);
                let text = items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n");
                let mut kept: Vec<Value> = items[..LIST_KEEP].to_vec();
                kept.push(Value::String(format!(
                    "[cribrum] {} more entries; all {} are in {}",
                    items.len() - LIST_KEEP,
                    items.len(),
                    path_of(&name)
                )));
                fields.push(Field { name, text });
                return Value::Array(kept);
            }
            Value::Array(
                items
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        shrink(v, &field_name(name, &i.to_string()), label, path_of, fields)
                    })
                    .collect(),
            )
        }
        Value::Object(pairs) => Value::Object(
            pairs
                .iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        shrink(v, &field_name(name, k), label, path_of, fields),
                    )
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

fn unique(name: &str, fields: &[Field]) -> String {
    let mut candidate = name.to_string();
    let mut n = 2;
    while fields.iter().any(|f| f.name == candidate) {
        candidate = format!("{name}_{n}");
        n += 1;
    }
    candidate
}

const SIGNAL: &[&str] = &[
    "error",
    "fail",
    "panic",
    "warning",
    "exception",
    "traceback",
    "fatal",
    "assert",
];

/// A short stand-in for a long text: size, where the original is, lines
/// that look like errors, and the first and last lines.
pub fn summarise(text: &str, label: &str, path: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = format!(
        "[cribrum] {label}: {} chars, {} lines, kept out of context. Full text: {path}\n",
        text.chars().count(),
        lines.len()
    );
    let flagged: Vec<(usize, &str)> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| {
            let lower = l.to_lowercase();
            SIGNAL.iter().any(|w| lower.contains(w))
        })
        .map(|(i, l)| (i, *l))
        .collect();
    if !flagged.is_empty() {
        out.push_str(&format!(
            "Lines mentioning errors or failures ({} in all, first 12):\n",
            flagged.len()
        ));
        for (i, l) in flagged.iter().take(12) {
            out.push_str(&format!("  {}: {}\n", i + 1, cut(l.trim_end(), 160)));
        }
    }
    let (head, tail) = if lines.len() <= 25 {
        (lines.len(), 0)
    } else {
        (15, 10)
    };
    out.push_str("First lines:\n");
    for l in &lines[..head] {
        out.push_str(&format!("  {}\n", cut(l.trim_end(), 160)));
    }
    if tail > 0 {
        out.push_str(&format!(
            "... {} lines not shown ...\nLast lines:\n",
            lines.len() - head - tail
        ));
        for l in &lines[lines.len() - tail..] {
            out.push_str(&format!("  {}\n", cut(l.trim_end(), 160)));
        }
    }
    out
}

/// What kind of output this is, for the receipt.
pub fn kind(tool_name: &str, tool_input: &Value) -> Kind {
    match tool_name {
        "Grep" | "Glob" | "LS" => return Kind::Scan,
        "Bash" => {}
        _ => return Kind::ToolDump,
    }
    let command = tool_input.str_at("command").unwrap_or("").to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| command.contains(w));
    if has(&[
        "test",
        "pytest",
        "jest",
        "vitest",
        "mocha",
        "rspec",
        "check",
        "clippy",
        "lint",
        "build",
        "log",
        "tail ",
        "journalctl",
    ]) {
        Kind::Log
    } else if has(&["grep", "rg ", "find ", "ls ", "tree", "fd ", "ag "]) {
        Kind::Scan
    } else {
        Kind::ToolDump
    }
}

/// A short human label for the tool call.
pub fn label(tool_name: &str, tool_input: &Value) -> String {
    let detail = ["command", "pattern", "url", "query", "file_path", "path"]
        .iter()
        .find_map(|k| tool_input.str_at(k));
    match detail {
        Some(d) => format!("{tool_name}: {}", cut(d.lines().next().unwrap_or(""), 80)),
        None => tool_name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long(prefix: &str, n: usize) -> String {
        (1..=n)
            .map(|i| format!("{prefix} line {i}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn bash_shape_is_kept() {
        let mut stdout = long("ok", 400);
        stdout.push_str("\nerror[E0308]: mismatched types");
        let response = json::obj(vec![
            ("stdout", json::s(&stdout)),
            ("stderr", json::s("")),
            ("interrupted", Value::Bool(false)),
            ("isImage", Value::Bool(false)),
        ]);
        let spill = plan(&response, "Bash: cargo build", &|n| {
            format!("/s/t1-{n}.txt")
        });
        let r = &spill.replacement;
        assert_eq!(r.get("interrupted"), Some(&Value::Bool(false)));
        assert_eq!(r.get("isImage"), Some(&Value::Bool(false)));
        assert_eq!(r.str_at("stderr"), Some(""));
        let s = r.str_at("stdout").unwrap();
        assert!(s.contains("Full text: /s/t1-stdout.txt"));
        assert!(s.contains("401: error[E0308]"));
        assert!(s.contains("ok line 400"));
        assert!(s.len() < 3_000);
        assert_eq!(spill.fields.len(), 1);
        assert_eq!(spill.fields[0].name, "stdout");
        assert_eq!(spill.fields[0].text, stdout);
    }

    #[test]
    fn mcp_blocks_and_lists() {
        let response = Value::Array(vec![json::obj(vec![
            ("type", json::s("text")),
            ("text", json::s(&long("row", 300))),
        ])]);
        let spill = plan(&response, "mcp", &|n| format!("/s/{n}.txt"));
        let block = &spill.replacement.as_array().unwrap()[0];
        assert_eq!(block.str_at("type"), Some("text"));
        assert!(block.str_at("text").unwrap().starts_with("[cribrum]"));
        assert_eq!(spill.fields[0].name, "0_text");

        let files: Vec<Value> = (0..500).map(|i| json::s(&format!("src/f{i}.rs"))).collect();
        let grep = json::obj(vec![
            ("filenames", Value::Array(files)),
            ("numFiles", Value::Number(500.0)),
        ]);
        let spill = plan(&grep, "Grep", &|n| format!("/s/{n}.txt"));
        let kept = spill
            .replacement
            .get("filenames")
            .unwrap()
            .as_array()
            .unwrap();
        assert_eq!(kept.len(), LIST_KEEP + 1);
        assert!(kept[LIST_KEEP]
            .as_str()
            .unwrap()
            .contains("480 more entries"));
        assert_eq!(
            spill.replacement.get("numFiles").and_then(Value::as_f64),
            Some(500.0)
        );
    }

    #[test]
    fn persisted_output_is_read_back_whole() {
        let path =
            std::env::temp_dir().join(format!("cribrum-persisted-{}.txt", std::process::id()));
        let full = long("row", 5000);
        std::fs::write(&path, &full).unwrap();
        let response = json::obj(vec![
            ("stdout", json::s(&full[..30_000])),
            ("interrupted", Value::Bool(false)),
            ("persistedOutputPath", json::s(&path.display().to_string())),
            ("persistedOutputSize", Value::Number(full.len() as f64)),
        ]);
        let restored = restore_persisted(&response);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(restored.str_at("stdout"), Some(full.as_str()));
        assert!(restored.get("persistedOutputPath").is_none());
        assert!(restored.get("persistedOutputSize").is_none());
        assert_eq!(restored.get("interrupted"), Some(&Value::Bool(false)));
        // Without a readable file, nothing changes.
        let missing = json::obj(vec![("persistedOutputPath", json::s("/nonexistent/x"))]);
        assert_eq!(restore_persisted(&missing), missing);
    }

    #[test]
    fn which_tools_and_kinds() {
        let cmd = |c: &str| json::obj(vec![("command", json::s(c))]);
        assert!(!may_spill("Read", &Value::Null));
        assert!(!may_spill(
            "Bash",
            &cmd("cat .cribrum/store/sessions/a/originals/t1-stdout.txt")
        ));
        assert!(may_spill("Bash", &cmd("cargo test")));
        assert_eq!(kind("Bash", &cmd("cargo test --locked")), Kind::Log);
        assert_eq!(kind("Bash", &cmd("rg -n foo src")), Kind::Scan);
        assert_eq!(kind("Grep", &Value::Null), Kind::Scan);
        assert_eq!(kind("WebFetch", &Value::Null), Kind::ToolDump);
        assert_eq!(
            label("Bash", &cmd("cargo test\n--locked")),
            "Bash: cargo test"
        );
    }
}
