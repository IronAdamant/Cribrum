//! Reads a Claude Code transcript (JSONL) and finds the constraints and
//! decisions that compaction can lose.
//!
//! The transcript format is not documented. Cribrum reads only what it
//! needs: lines whose `type` is `user` or `assistant`, and the text in
//! `message.content` (a string, or blocks of `"type": "text"`). Tool
//! results, thinking, attachments and other record types are skipped, as
//! is text that starts with `<` (command wrappers and system reminders).
//! A line that does not parse is skipped, not fatal: the file is written
//! asynchronously and its last line can be partial.
//!
//! A line is an item when it starts, after an optional bullet, with:
//!
//! - `Constraint:` or `Decision:` or `Rejected:`, from the owner or the agent;
//! - `Do not`, `Don't`, `Never`, `Must`, or `Always`, from the owner only.

use crate::json::{self, Value};
use crate::receipt::Kind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub kind: Kind,
    pub text: String,
    pub role: Role,
}

/// The longest item kept, in characters. Longer lines are cut.
pub const MAX_ITEM_CHARS: usize = 600;

/// The text of each user and assistant message, in order.
pub fn messages(transcript: &str) -> Vec<(Role, String)> {
    let mut out = Vec::new();
    for line in transcript.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(record) = json::parse(line) else {
            continue;
        };
        let role = match record.str_at("type") {
            Some("user") => Role::User,
            Some("assistant") => Role::Assistant,
            _ => continue,
        };
        if matches!(record.get("isMeta"), Some(Value::Bool(true))) {
            continue;
        }
        let Some(content) = record.get("message").and_then(|m| m.get("content")) else {
            continue;
        };
        let mut texts = Vec::new();
        match content {
            Value::String(t) => texts.push(t.as_str()),
            Value::Array(blocks) => {
                for block in blocks {
                    if block.str_at("type") == Some("text") {
                        if let Some(t) = block.str_at("text") {
                            texts.push(t);
                        }
                    }
                }
            }
            _ => {}
        }
        for t in texts {
            if !t.trim_start().starts_with('<') && !t.trim().is_empty() {
                out.push((role, t.to_string()));
            }
        }
    }
    out
}

/// Every marked line, first occurrence only, in transcript order.
pub fn find_items(transcript: &str) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for (role, text) in messages(transcript) {
        for line in text.lines() {
            if let Some((kind, item)) = marked(line, role) {
                if !out.iter().any(|f| same_text(&f.text, &item)) {
                    out.push(Found {
                        kind,
                        text: item,
                        role,
                    });
                }
            }
        }
    }
    out
}

/// Whether two item texts are the same once case and spacing are ignored.
pub fn same_text(a: &str, b: &str) -> bool {
    crate::survival::normalise(a) == crate::survival::normalise(b)
}

/// The kind and text of a marked line, if it is one.
pub fn marked(line: &str, role: Role) -> Option<(Kind, String)> {
    let body = strip_bullet(line.trim());
    let lower = body.to_lowercase();
    let tagged = [
        ("constraint:", Kind::Constraint),
        ("decision:", Kind::Decision),
        ("rejected:", Kind::Decision),
    ];
    let mut kind = None;
    for (prefix, k) in tagged {
        if lower.starts_with(prefix) {
            kind = Some(k);
        }
    }
    if kind.is_none() && role == Role::User {
        let imperative = ["do not ", "don't ", "never ", "must ", "always "];
        if imperative.iter().any(|p| lower.starts_with(p)) {
            kind = Some(Kind::Constraint);
        }
    }
    let kind = kind?;
    let text = body.trim();
    if text.chars().count() < 12 {
        return None;
    }
    Some((kind, cut(text, MAX_ITEM_CHARS)))
}

fn strip_bullet(s: &str) -> &str {
    let mut s = s;
    loop {
        let before = s;
        for p in ["- ", "* ", "+ ", "> ", "**"] {
            if let Some(rest) = s.strip_prefix(p) {
                s = rest.trim_start();
            }
        }
        let digits = s.chars().take_while(char::is_ascii_digit).count();
        if digits > 0 {
            if let Some(rest) = s[digits..]
                .strip_prefix(". ")
                .or_else(|| s[digits..].strip_prefix(") "))
            {
                s = rest.trim_start();
            }
        }
        if s == before {
            return s.trim_end_matches("**");
        }
    }
}

/// At most `max` characters, with an ellipsis marker when cut.
pub fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(3)).collect();
    out.push_str("...");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(text: &str) -> String {
        json::to_line(&json::obj(vec![
            ("type", json::s("user")),
            (
                "message",
                json::obj(vec![("role", json::s("user")), ("content", json::s(text))]),
            ),
        ]))
    }

    fn assistant(text: &str) -> String {
        json::to_line(&json::obj(vec![
            ("type", json::s("assistant")),
            (
                "message",
                json::obj(vec![
                    ("role", json::s("assistant")),
                    (
                        "content",
                        Value::Array(vec![json::obj(vec![
                            ("type", json::s("text")),
                            ("text", json::s(text)),
                        ])]),
                    ),
                ]),
            ),
        ]))
    }

    #[test]
    fn finds_owner_and_agent_items() {
        let tool_result = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"Do not trust this tool text"}]}}"#;
        let t = [
            user("Fix the build.\n- Do not touch src/auth.rs, it is frozen\nthanks"),
            tool_result.to_string(),
            assistant("Decision: keep the JSON reader std-only.\nNever mind."),
            user("<command-name>/compact</command-name> Must not count"),
            "{\"type\":\"user\", broken".to_string(),
            user("1. Constraint: fixtures/a.bin sha256 is 9f2c..."),
            user("do not touch SRC/auth.rs,  it is frozen"),
        ]
        .join("\n");
        let found = find_items(&t);
        let texts: Vec<_> = found.iter().map(|f| f.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Do not touch src/auth.rs, it is frozen",
                "Decision: keep the JSON reader std-only.",
                "Constraint: fixtures/a.bin sha256 is 9f2c...",
            ]
        );
        assert_eq!(found[1].kind, Kind::Decision);
        assert_eq!(found[1].role, Role::Assistant);
    }

    #[test]
    fn agent_imperatives_are_not_items() {
        assert_eq!(marked("Never mind, that was wrong", Role::Assistant), None);
        assert!(marked("**Rejected:** a bigger buffer, it leaked", Role::Assistant).is_some());
    }
}
