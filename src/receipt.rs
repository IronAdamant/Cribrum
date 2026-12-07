//! Keep/drop receipt format (`cribrum.receipt.v1`). See SPEC.md.

use crate::json::{self, Value};
use std::fmt;

pub const SCHEMA_V1: &str = "cribrum.receipt.v1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Keep,
    Summarise,
    Drop,
}

impl Action {
    pub fn as_str(&self) -> &'static str {
        match self {
            Action::Keep => "keep",
            Action::Summarise => "summarise",
            Action::Drop => "drop",
        }
    }

    pub fn parse(s: &str) -> Result<Self, Error> {
        match s {
            "keep" => Ok(Action::Keep),
            "summarise" => Ok(Action::Summarise),
            "drop" => Ok(Action::Drop),
            other => Err(Error {
                message: format!("unknown action {other:?}"),
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Constraint,
    Decision,
    ToolDump,
    Scan,
    Log,
    Other,
}

impl Kind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Kind::Constraint => "constraint",
            Kind::Decision => "decision",
            Kind::ToolDump => "tool_dump",
            Kind::Scan => "scan",
            Kind::Log => "log",
            Kind::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Result<Self, Error> {
        match s {
            "constraint" => Ok(Kind::Constraint),
            "decision" => Ok(Kind::Decision),
            "tool_dump" => Ok(Kind::ToolDump),
            "scan" => Ok(Kind::Scan),
            "log" => Ok(Kind::Log),
            "other" => Ok(Kind::Other),
            other => Err(Error {
                message: format!("unknown kind {other:?}"),
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trigger {
    Manual,
    Auto,
}

impl Trigger {
    pub fn as_str(&self) -> &'static str {
        match self {
            Trigger::Manual => "manual",
            Trigger::Auto => "auto",
        }
    }

    pub fn parse(s: &str) -> Result<Self, Error> {
        match s {
            "manual" => Ok(Trigger::Manual),
            "auto" => Ok(Trigger::Auto),
            other => Err(Error {
                message: format!("unknown trigger {other:?}"),
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SurvivalStatus {
    Kept,
    Summarised,
    Dropped,
}

impl SurvivalStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            SurvivalStatus::Kept => "kept",
            SurvivalStatus::Summarised => "summarised",
            SurvivalStatus::Dropped => "dropped",
        }
    }

    pub fn parse(s: &str) -> Result<Self, Error> {
        match s {
            "kept" => Ok(SurvivalStatus::Kept),
            "summarised" => Ok(SurvivalStatus::Summarised),
            "dropped" => Ok(SurvivalStatus::Dropped),
            other => Err(Error {
                message: format!("unknown survival status {other:?}"),
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub action: Action,
    pub kind: Kind,
    pub label: String,
    pub original: String,
    pub summary: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurvivalItem {
    pub id: String,
    pub status: SurvivalStatus,
    pub pointer: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranscriptRef {
    pub path: String,
    pub snapshot: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub schema: String,
    pub session_id: String,
    pub written_at: String,
    pub trigger: Trigger,
    pub custom_instructions: Option<String>,
    pub transcript: TranscriptRef,
    pub entries: Vec<Entry>,
    pub survival: Vec<SurvivalItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for Error {}

impl Receipt {
    pub fn to_json(&self) -> String {
        json::stringify(&self.to_value())
    }

    pub fn from_json(input: &str) -> Result<Self, Error> {
        let value = json::parse(input).map_err(|e| Error { message: e.message })?;
        let receipt = Self::from_value(&value)?;
        receipt.validate()?;
        Ok(receipt)
    }

    pub fn validate(&self) -> Result<(), Error> {
        if self.schema != SCHEMA_V1 {
            return Err(Error {
                message: format!("unsupported schema {:?}", self.schema),
            });
        }
        if self.session_id.is_empty() {
            return Err(Error {
                message: "session_id is empty".to_string(),
            });
        }
        if self.written_at.is_empty() {
            return Err(Error {
                message: "written_at is empty".to_string(),
            });
        }
        if self.transcript.snapshot.is_empty() {
            return Err(Error {
                message: "transcript.snapshot is empty".to_string(),
            });
        }
        let mut ids = Vec::new();
        for entry in &self.entries {
            if entry.id.is_empty() {
                return Err(Error {
                    message: "entry id is empty".to_string(),
                });
            }
            if ids.contains(&entry.id) {
                return Err(Error {
                    message: format!("duplicate entry id {:?}", entry.id),
                });
            }
            ids.push(entry.id.clone());
            if entry.original.is_empty() {
                return Err(Error {
                    message: format!("entry {:?} is missing original path", entry.id),
                });
            }
            match entry.action {
                Action::Summarise => {
                    if entry.summary.as_ref().map(|s| s.is_empty()).unwrap_or(true) {
                        return Err(Error {
                            message: format!("summarised entry {:?} needs a summary", entry.id),
                        });
                    }
                }
                Action::Keep | Action::Drop => {}
            }
        }
        for item in &self.survival {
            if !ids.contains(&item.id) {
                return Err(Error {
                    message: format!("survival id {:?} is not in entries", item.id),
                });
            }
            if item.pointer.is_empty() {
                return Err(Error {
                    message: format!("survival {:?} is missing a pointer", item.id),
                });
            }
        }
        Ok(())
    }

    fn to_value(&self) -> Value {
        Value::Object(vec![
            ("schema".to_string(), Value::String(self.schema.clone())),
            (
                "session_id".to_string(),
                Value::String(self.session_id.clone()),
            ),
            (
                "written_at".to_string(),
                Value::String(self.written_at.clone()),
            ),
            (
                "trigger".to_string(),
                Value::String(self.trigger.as_str().to_string()),
            ),
            (
                "custom_instructions".to_string(),
                match &self.custom_instructions {
                    Some(s) => Value::String(s.clone()),
                    None => Value::Null,
                },
            ),
            (
                "transcript".to_string(),
                Value::Object(vec![
                    (
                        "path".to_string(),
                        Value::String(self.transcript.path.clone()),
                    ),
                    (
                        "snapshot".to_string(),
                        Value::String(self.transcript.snapshot.clone()),
                    ),
                ]),
            ),
            (
                "entries".to_string(),
                Value::Array(self.entries.iter().map(entry_to_value).collect()),
            ),
            (
                "survival".to_string(),
                Value::Array(self.survival.iter().map(survival_to_value).collect()),
            ),
        ])
    }

    fn from_value(value: &Value) -> Result<Self, Error> {
        let obj = value.as_object().ok_or_else(|| Error {
            message: "receipt must be a JSON object".to_string(),
        })?;
        let get = |key: &str| -> Result<&Value, Error> {
            obj.iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v)
                .ok_or_else(|| Error {
                    message: format!("missing field {key}"),
                })
        };
        let string_field = |key: &str| -> Result<String, Error> {
            get(key)?.as_str().map(str::to_string).ok_or_else(|| Error {
                message: format!("{key} must be a string"),
            })
        };
        let custom = match get("custom_instructions")? {
            Value::Null => None,
            Value::String(s) => Some(s.clone()),
            _ => {
                return Err(Error {
                    message: "custom_instructions must be a string or null".to_string(),
                })
            }
        };
        let transcript_value = get("transcript")?;
        let transcript = TranscriptRef {
            path: required_string(transcript_value, "path")?,
            snapshot: required_string(transcript_value, "snapshot")?,
        };
        let entries = get("entries")?
            .as_array()
            .ok_or_else(|| Error {
                message: "entries must be an array".to_string(),
            })?
            .iter()
            .map(entry_from_value)
            .collect::<Result<Vec<_>, _>>()?;
        let survival = get("survival")?
            .as_array()
            .ok_or_else(|| Error {
                message: "survival must be an array".to_string(),
            })?
            .iter()
            .map(survival_from_value)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Receipt {
            schema: string_field("schema")?,
            session_id: string_field("session_id")?,
            written_at: string_field("written_at")?,
            trigger: Trigger::parse(&string_field("trigger")?)?,
            custom_instructions: custom,
            transcript,
            entries,
            survival,
        })
    }
}

fn entry_to_value(entry: &Entry) -> Value {
    Value::Object(vec![
        ("id".to_string(), Value::String(entry.id.clone())),
        (
            "action".to_string(),
            Value::String(entry.action.as_str().to_string()),
        ),
        (
            "kind".to_string(),
            Value::String(entry.kind.as_str().to_string()),
        ),
        ("label".to_string(), Value::String(entry.label.clone())),
        (
            "original".to_string(),
            Value::String(entry.original.clone()),
        ),
        (
            "summary".to_string(),
            match &entry.summary {
                Some(s) => Value::String(s.clone()),
                None => Value::Null,
            },
        ),
    ])
}

fn survival_to_value(item: &SurvivalItem) -> Value {
    Value::Object(vec![
        ("id".to_string(), Value::String(item.id.clone())),
        (
            "status".to_string(),
            Value::String(item.status.as_str().to_string()),
        ),
        ("pointer".to_string(), Value::String(item.pointer.clone())),
    ])
}

fn required_string(value: &Value, key: &str) -> Result<String, Error> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| Error {
            message: format!("{key} must be a string"),
        })
}

fn entry_from_value(value: &Value) -> Result<Entry, Error> {
    let summary = match value.get("summary") {
        Some(Value::Null) | None => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => {
            return Err(Error {
                message: "summary must be a string or null".to_string(),
            })
        }
    };
    Ok(Entry {
        id: required_string(value, "id")?,
        action: Action::parse(&required_string(value, "action")?)?,
        kind: Kind::parse(&required_string(value, "kind")?)?,
        label: required_string(value, "label")?,
        original: required_string(value, "original")?,
        summary,
    })
}

fn survival_from_value(value: &Value) -> Result<SurvivalItem, Error> {
    Ok(SurvivalItem {
        id: required_string(value, "id")?,
        status: SurvivalStatus::parse(&required_string(value, "status")?)?,
        pointer: required_string(value, "pointer")?,
    })
}

pub fn example() -> Receipt {
    Receipt {
        schema: SCHEMA_V1.to_string(),
        session_id: "abc123".to_string(),
        written_at: "2026-12-07T10:00:00+11:00".to_string(),
        trigger: Trigger::Auto,
        custom_instructions: None,
        transcript: TranscriptRef {
            path: "/tmp/transcript.jsonl".to_string(),
            snapshot: "store/sessions/abc123/2026-12-07T100000/transcript.jsonl".to_string(),
        },
        entries: vec![
            Entry {
                id: "e1".to_string(),
                action: Action::Keep,
                kind: Kind::Constraint,
                label: "Do not rewrite the auth module".to_string(),
                original: "store/sessions/abc123/originals/e1.txt".to_string(),
                summary: None,
            },
            Entry {
                id: "e2".to_string(),
                action: Action::Summarise,
                kind: Kind::ToolDump,
                label: "cargo test output".to_string(),
                original: "store/sessions/abc123/originals/e2.txt".to_string(),
                summary: Some("3 tests failed in crate foo; see original.".to_string()),
            },
            Entry {
                id: "e3".to_string(),
                action: Action::Drop,
                kind: Kind::Scan,
                label: "raw grep of src/".to_string(),
                original: "store/sessions/abc123/originals/e3.txt".to_string(),
                summary: None,
            },
        ],
        survival: vec![SurvivalItem {
            id: "e1".to_string(),
            status: SurvivalStatus::Kept,
            pointer: "store/sessions/abc123/originals/e1.txt".to_string(),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_round_trips_and_validates() {
        let receipt = example();
        let json = receipt.to_json();
        let parsed = Receipt::from_json(&json).unwrap();
        assert_eq!(parsed, receipt);
    }

    #[test]
    fn fixture_parses() {
        let raw = include_str!("../fixtures/receipt.v1.example.json");
        let parsed = Receipt::from_json(raw).unwrap();
        assert_eq!(parsed, example());
        assert_eq!(parsed.to_json(), raw);
    }

    #[test]
    fn summarised_entry_without_summary_is_invalid() {
        let mut receipt = example();
        receipt.entries[1].summary = None;
        let err = receipt.validate().unwrap_err();
        assert!(err.message.contains("needs a summary"));
    }

    #[test]
    fn survival_must_point_at_an_entry() {
        let mut receipt = example();
        receipt.survival[0].id = "missing".to_string();
        let err = receipt.validate().unwrap_err();
        assert!(err.message.contains("not in entries"));
    }
}
