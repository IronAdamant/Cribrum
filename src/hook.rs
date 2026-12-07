//! `cribrum hook`: one entry point for every Claude Code hook event.
//!
//! Reads the hook's JSON from stdin, dispatches on `hook_event_name`, and
//! returns what to print on stdout. See SPEC.md section 4.
//!
//! - `PostToolUse`: spill long output (`updatedToolOutput`).
//! - `PreCompact`: snapshot the transcript, record constraints and
//!   decisions, and print compact instructions that name them.
//! - `PostCompact`: check each one against `compact_summary` and write the
//!   `cribrum.receipt.v1` receipt.
//! - `SessionStart` (`compact`): re-inject them from the receipt.
//! - `UserPromptSubmit` and `SessionStart`: pick up the owner inbox.
//!
//! A hook never blocks: the caller exits 0 or 1, never 2.

use crate::json::{self, Value};
use crate::receipt::{
    Action, Entry, Kind, Receipt, SurvivalItem, SurvivalStatus, TranscriptRef, Trigger, SCHEMA_V1,
};
use crate::store::{safe_name, Store};
use crate::{spill, survival, time, transcript};
use std::env;
use std::fs;
use std::path::Path;

/// Room left under Claude Code's 10,000-character cap on hook text.
pub const TEXT_CAP: usize = 9_500;

pub struct Event {
    pub value: Value,
    pub now: i64,
}

impl Event {
    pub fn parse(input: &str, now: i64) -> Result<Event, String> {
        let value = json::parse(input).map_err(|e| format!("hook input is not JSON: {e}"))?;
        if value.as_object().is_none() {
            return Err("hook input must be a JSON object".to_string());
        }
        Ok(Event { value, now })
    }

    fn str(&self, key: &str) -> Option<&str> {
        self.value.str_at(key)
    }

    fn session(&self) -> &str {
        self.str("session_id").unwrap_or("unknown")
    }
}

/// Runs one hook event and returns its stdout (possibly empty).
pub fn run(event: &Event, store: &Store) -> Result<String, String> {
    match event.str("hook_event_name").unwrap_or("") {
        "PostToolUse" => post_tool_use(event, store),
        "PreCompact" => pre_compact(event, store),
        "PostCompact" => post_compact(event, store),
        "SessionStart" => session_start(event, store),
        "UserPromptSubmit" => user_prompt_submit(event, store),
        _ => Ok(String::new()),
    }
}

fn context_output(event_name: &str, text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    json::to_line(&json::obj(vec![(
        "hookSpecificOutput",
        json::obj(vec![
            ("hookEventName", json::s(event_name)),
            (
                "additionalContext",
                json::s(&transcript::cut(text, TEXT_CAP)),
            ),
        ]),
    )]))
}

fn io(e: std::io::Error) -> String {
    e.to_string()
}

// ---------------------------------------------------------------- spill

fn threshold() -> usize {
    env::var("CRIBRUM_SPILL_CHARS")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(spill::DEFAULT_THRESHOLD)
}

fn post_tool_use(event: &Event, store: &Store) -> Result<String, String> {
    let limit = threshold();
    let tool = event.str("tool_name").unwrap_or("");
    let null = Value::Null;
    let input = event.value.get("tool_input").unwrap_or(&null);
    let Some(response) = event.value.get("tool_response") else {
        return Ok(String::new());
    };
    let response = &spill::restore_persisted(response);
    if limit == 0 || !spill::may_spill(tool, input) || spill::size(response) <= limit {
        return Ok(String::new());
    }
    let srel = store.session_rel(event.session());
    let id = match event.str("tool_use_id").filter(|s| !s.is_empty()) {
        Some(u) => format!("t_{}", safe_name(u)),
        None => format!("t_{}_{}", event.now, std::process::id()),
    };
    let rel_of = |name: &str| format!("{srel}/originals/{id}-{name}.txt");
    let label = spill::label(tool, input);
    let plan = spill::plan(response, &label, &|name| store.display(&rel_of(name)));
    if plan.fields.is_empty() {
        return Ok(String::new());
    }
    // Only hide output once every original is safely on disk.
    let mut chars = 0;
    for field in &plan.fields {
        store
            .write(&rel_of(&field.name), field.text.as_bytes())
            .map_err(io)?;
        chars += field.text.chars().count();
    }
    let original = rel_of(&plan.fields[0].name);
    let record = json::obj(vec![
        ("id", json::s(&id)),
        ("tool", json::s(tool)),
        ("kind", json::s(spill::kind(tool, input).as_str())),
        ("label", json::s(&label)),
        ("original", json::s(&original)),
        (
            "summary",
            json::s(&format!(
                "{chars} chars spilled to {} file(s); first: {}",
                plan.fields.len(),
                store.display(&original)
            )),
        ),
    ]);
    store
        .append_line(&format!("{srel}/spills.jsonl"), &json::to_line(&record))
        .map_err(io)?;
    Ok(json::to_line(&json::obj(vec![(
        "hookSpecificOutput",
        json::obj(vec![
            ("hookEventName", json::s("PostToolUse")),
            ("updatedToolOutput", plan.replacement),
        ]),
    )])))
}

// ---------------------------------------------------------------- items

/// A constraint or decision tracked for a session.
#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    pub text: String,
    pub source: String,
    pub original: String,
}

impl Item {
    fn tag(&self) -> String {
        format!("[{}]", self.id)
    }

    fn to_value(&self) -> Value {
        json::obj(vec![
            ("id", json::s(&self.id)),
            ("kind", json::s(self.kind.as_str())),
            ("text", json::s(&self.text)),
            ("source", json::s(&self.source)),
            ("original", json::s(&self.original)),
        ])
    }

    fn from_value(v: &Value) -> Option<Item> {
        Some(Item {
            id: v.str_at("id")?.to_string(),
            kind: Kind::parse(v.str_at("kind")?).ok()?,
            text: v.str_at("text")?.to_string(),
            source: v.str_at("source").unwrap_or("").to_string(),
            original: v.str_at("original")?.to_string(),
        })
    }
}

pub fn load_items(store: &Store, srel: &str) -> Result<Vec<Item>, String> {
    Ok(store
        .read_lines(&format!("{srel}/items.jsonl"))
        .map_err(io)?
        .iter()
        .filter_map(|l| json::parse(l).ok())
        .filter_map(|v| Item::from_value(&v))
        .collect())
}

/// Adds the new ones (by text, ignoring case and spacing) and returns all.
fn register(
    store: &Store,
    srel: &str,
    found: Vec<(Kind, String, String)>,
) -> Result<Vec<Item>, String> {
    let mut items = load_items(store, srel)?;
    for (kind, text, source) in found {
        if items.iter().any(|i| transcript::same_text(&i.text, &text)) {
            continue;
        }
        let prefix = if kind == Kind::Decision { "d" } else { "c" };
        let n = items.iter().filter(|i| i.id.starts_with(prefix)).count() + 1;
        let id = format!("{prefix}{n}");
        let original = format!("{srel}/originals/{id}.txt");
        store
            .write(
                &original,
                format!("{text}\n\nSource: {source}\n").as_bytes(),
            )
            .map_err(io)?;
        let item = Item {
            id,
            kind,
            text,
            source,
            original,
        };
        store
            .append_line(
                &format!("{srel}/items.jsonl"),
                &json::to_line(&item.to_value()),
            )
            .map_err(io)?;
        items.push(item);
    }
    Ok(items)
}

// ---------------------------------------------------------------- compact

/// Copies the live transcript into the store and returns the copy's path
/// and its text. A missing transcript is recorded as an empty snapshot.
fn snapshot(
    event: &Event,
    store: &Store,
    srel: &str,
    stamp: &str,
) -> Result<(String, String), String> {
    let rel = format!("{srel}/compacts/{stamp}/transcript.jsonl");
    match event
        .str("transcript_path")
        .filter(|p| Path::new(p).is_file())
    {
        Some(path) => store.copy_in(Path::new(path), &rel).map_err(io)?,
        None => store.write(&rel, b"").map_err(io)?,
    }
    let text = store.read(&rel).map_err(io)?.unwrap_or_default();
    Ok((rel, text))
}

fn found_in(text: &str, snapshot_rel: &str) -> Vec<(Kind, String, String)> {
    transcript::find_items(text)
        .into_iter()
        .map(|f| {
            let who = match f.role {
                transcript::Role::User => "owner",
                transcript::Role::Assistant => "agent",
            };
            (
                f.kind,
                f.text,
                format!("{who} message in transcript {snapshot_rel}"),
            )
        })
        .collect()
}

fn pre_compact(event: &Event, store: &Store) -> Result<String, String> {
    let srel = store.session_rel(event.session());
    let stamp = time::stamp(event.now);
    let (snapshot_rel, text) = snapshot(event, store, &srel, &stamp)?;
    let items = register(store, &srel, found_in(&text, &snapshot_rel))?;
    let pending = json::obj(vec![
        ("stamp", json::s(&stamp)),
        ("trigger", json::opt(event.str("trigger"))),
        (
            "custom_instructions",
            json::opt(event.str("custom_instructions")),
        ),
        ("transcript_path", json::opt(event.str("transcript_path"))),
        ("snapshot", json::s(&snapshot_rel)),
    ]);
    store
        .write(
            &format!("{srel}/pending.json"),
            json::stringify(&pending).as_bytes(),
        )
        .map_err(io)?;
    Ok(compact_instructions(
        &items,
        &store.display(&format!("{srel}/items.jsonl")),
    ))
}

/// The PreCompact stdout: the items, word for word, under the cap.
pub fn compact_instructions(items: &[Item], items_path: &str) -> String {
    if items.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "Cribrum: copy each line below into the summary word for word, with its tag. \
They are constraints and decisions from earlier in this session. Keep paths, hashes \
and numbers exact.\n",
    );
    let footer_room = 200 + items_path.len();
    for (shown, item) in items.iter().enumerate() {
        let line = format!("{} {}\n", item.tag(), item.text);
        if out.len() + line.len() + footer_room > TEXT_CAP {
            out.push_str(&format!(
                "{} more are on disk in {items_path}; they will be re-injected after compaction.\n",
                items.len() - shown
            ));
            return out;
        }
        out.push_str(&line);
    }
    out
}

fn post_compact(event: &Event, store: &Store) -> Result<String, String> {
    let srel = store.session_rel(event.session());
    let pending_rel = format!("{srel}/pending.json");
    let pending = match store.read(&pending_rel).map_err(io)? {
        Some(t) => json::parse(&t).map_err(|e| format!("{pending_rel}: {e}"))?,
        None => Value::Null,
    };
    // Without a PreCompact record, take the snapshot now.
    let (stamp, snapshot_rel) = match pending.str_at("snapshot") {
        Some(rel) => (
            pending.str_at("stamp").unwrap_or("unknown").to_string(),
            rel.to_string(),
        ),
        None => {
            let stamp = time::stamp(event.now);
            let (rel, text) = snapshot(event, store, &srel, &stamp)?;
            register(store, &srel, found_in(&text, &rel))?;
            (stamp, rel)
        }
    };
    let items = load_items(store, &srel)?;
    let summary = event.str("compact_summary").unwrap_or("");

    let mut entries = Vec::new();
    let mut survival_list = Vec::new();
    for item in &items {
        let verdict = survival::check(&item.text, &item.tag(), summary);
        let (action, summary_text) = match verdict.status {
            SurvivalStatus::Kept => (Action::Keep, None),
            SurvivalStatus::Summarised => (Action::Summarise, verdict.matched),
            SurvivalStatus::Dropped => (Action::Drop, None),
        };
        entries.push(Entry {
            id: item.id.clone(),
            action,
            kind: item.kind.clone(),
            label: transcript::cut(&item.text, 120),
            original: item.original.clone(),
            summary: summary_text,
        });
        survival_list.push(SurvivalItem {
            id: item.id.clone(),
            status: verdict.status,
            pointer: item.original.clone(),
        });
    }

    let spills = store
        .read_lines(&format!("{srel}/spills.jsonl"))
        .map_err(io)?;
    let reported_rel = format!("{srel}/spills.reported");
    let reported: usize = store
        .read(&reported_rel)
        .map_err(io)?
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0);
    for line in spills.iter().skip(reported) {
        let Ok(v) = json::parse(line) else { continue };
        let (Some(id), Some(original)) = (v.str_at("id"), v.str_at("original")) else {
            continue;
        };
        if entries.iter().any(|e| e.id == id) {
            continue;
        }
        entries.push(Entry {
            id: id.to_string(),
            action: Action::Summarise,
            kind: Kind::parse(v.str_at("kind").unwrap_or("tool_dump")).unwrap_or(Kind::ToolDump),
            label: v.str_at("label").unwrap_or("tool output").to_string(),
            original: original.to_string(),
            summary: Some(v.str_at("summary").unwrap_or("spilled to disk").to_string()),
        });
    }

    let trigger = event
        .str("trigger")
        .or_else(|| pending.str_at("trigger"))
        .and_then(|t| Trigger::parse(t).ok())
        .unwrap_or(Trigger::Auto);
    let receipt = Receipt {
        schema: SCHEMA_V1.to_string(),
        session_id: event.session().to_string(),
        written_at: time::iso8601(event.now),
        trigger,
        custom_instructions: pending.str_at("custom_instructions").map(str::to_string),
        transcript: TranscriptRef {
            path: event
                .str("transcript_path")
                .or_else(|| pending.str_at("transcript_path"))
                .unwrap_or("")
                .to_string(),
            snapshot: snapshot_rel,
        },
        entries,
        survival: survival_list,
    };
    receipt.validate().map_err(|e| e.message)?;
    let body = receipt.to_json();
    store
        .write(
            &format!("{srel}/compacts/{stamp}/receipt.json"),
            body.as_bytes(),
        )
        .map_err(io)?;
    store
        .write(&format!("{srel}/receipt.json"), body.as_bytes())
        .map_err(io)?;
    store
        .write(&reported_rel, spills.len().to_string().as_bytes())
        .map_err(io)?;
    let _ = fs::remove_file(store.abs(&pending_rel));
    Ok(String::new())
}

// ---------------------------------------------------------------- re-inject

fn session_start(event: &Event, store: &Store) -> Result<String, String> {
    let mut text = String::new();
    if event.str("source") == Some("compact") {
        text.push_str(&restore_text(store, event.session())?);
    }
    let inbox = pick_up_inbox(event, store)?;
    if !inbox.is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&inbox);
    }
    Ok(context_output("SessionStart", &text))
}

/// What SessionStart (`compact`) adds back: every tracked constraint and
/// decision, word for word, with its original.
///
/// Claude Code runs `SessionStart` (`compact`) at about the same time as
/// `PostCompact` (in 2.1.337 it fired first), so the receipt for this
/// compaction may not exist yet. The items come from `items.jsonl`, which
/// PreCompact wrote; the receipt only adds statuses once it is current,
/// that is once PostCompact has removed `pending.json`.
pub fn restore_text(store: &Store, session_id: &str) -> Result<String, String> {
    let srel = store.session_rel(session_id);
    let items = load_items(store, &srel)?;
    if items.is_empty() {
        return Ok(String::new());
    }
    let receipt_rel = format!("{srel}/receipt.json");
    let in_progress = store
        .read(&format!("{srel}/pending.json"))
        .map_err(io)?
        .is_some();
    let receipt = if in_progress {
        None
    } else {
        store
            .read(&receipt_rel)
            .map_err(io)?
            .and_then(|raw| Receipt::from_json(&raw).ok())
    };
    let mut kept = Vec::new();
    let mut summarised = Vec::new();
    let mut dropped = Vec::new();
    let mut unchecked = Vec::new();
    for item in &items {
        let line = format!("- {} {}", item.tag(), item.text);
        let pointer = store.display(&item.original);
        let status = receipt
            .as_ref()
            .and_then(|r| r.survival.iter().find(|s| s.id == item.id))
            .map(|s| s.status.clone());
        match status {
            Some(SurvivalStatus::Kept) => kept.push(line),
            Some(SurvivalStatus::Summarised) => {
                summarised.push(format!("{line}\n  (original: {pointer})"))
            }
            Some(SurvivalStatus::Dropped) => {
                dropped.push(format!("{line}\n  (dropped, original at {pointer})"))
            }
            None => unchecked.push(format!("{line}\n  (original: {pointer})")),
        }
    }
    let spilled = receipt
        .as_ref()
        .map(|r| r.entries.iter().filter(|e| e.id.starts_with("t_")).count())
        .unwrap_or(0);
    let mut out = String::from(
        "Cribrum: constraints and decisions from before this compaction, word for word. They still apply.\n",
    );
    if receipt.is_some() {
        out.push_str(&format!(
            "Keep/drop receipt: {}\n",
            store.display(&receipt_rel)
        ));
    } else {
        out.push_str(&format!(
            "The survival check for this compaction is still running; its receipt will be {}\n",
            store.display(&receipt_rel)
        ));
    }
    let mut section = |title: &str, lines: &[String]| {
        if !lines.is_empty() {
            out.push_str(title);
            out.push('\n');
            for l in lines {
                out.push_str(l);
                out.push('\n');
            }
        }
    };
    section(
        "Dropped from the summary (restored here word for word):",
        &dropped,
    );
    section("Only summarised (the original wording):", &summarised);
    section("Kept in the summary:", &kept);
    section("Tracked before compaction:", &unchecked);
    if spilled > 0 {
        out.push_str(&format!(
            "{spilled} spilled tool outputs from before compaction are on disk; the receipt lists each file.\n"
        ));
    }
    Ok(out)
}

// ---------------------------------------------------------------- inbox

fn user_prompt_submit(event: &Event, store: &Store) -> Result<String, String> {
    let text = pick_up_inbox(event, store)?;
    Ok(context_output("UserPromptSubmit", &text))
}

/// Reads `inbox.md`, moves it to `inbox/<stamp>.md`, records its lines as
/// constraints, and returns the text to inject (empty when there is none).
fn pick_up_inbox(event: &Event, store: &Store) -> Result<String, String> {
    let note = match store.read("inbox.md").map_err(io)? {
        Some(t) if !t.trim().is_empty() => t,
        _ => return Ok(String::new()),
    };
    let archived = format!("inbox/{}-{}.md", time::stamp(event.now), std::process::id());
    if let Some(parent) = store.abs(&archived).parent() {
        fs::create_dir_all(parent).map_err(io)?;
    }
    // Rename first: if another hook got there, it injects the note, not us.
    if fs::rename(store.abs("inbox.md"), store.abs(&archived)).is_err() {
        return Ok(String::new());
    }
    let srel = store.session_rel(event.session());
    let found = note
        .lines()
        .map(|l| l.trim().trim_start_matches(['-', '*', ' ']).trim())
        .filter(|l| l.chars().count() >= 12)
        .map(|l| {
            (
                Kind::Constraint,
                transcript::cut(l, transcript::MAX_ITEM_CHARS),
                format!("owner inbox {archived}"),
            )
        })
        .collect();
    register(store, &srel, found)?;
    Ok(format!(
        "Owner inbox (.cribrum/inbox.md), picked up now and archived at {}. Treat it as instructions from the owner:\n{}",
        store.display(&archived),
        transcript::cut(note.trim(), 8_000)
    ))
}

// ---------------------------------------------------------------- settings

/// The hooks block for `.claude/settings.json`, running `binary hook`.
pub fn settings_json(binary: &str) -> String {
    let command = format!("'{}' hook", binary.replace('\'', "'\\''"));
    let handler = || {
        Value::Array(vec![json::obj(vec![(
            "hooks",
            Value::Array(vec![json::obj(vec![
                ("type", json::s("command")),
                ("command", json::s(&command)),
            ])]),
        )])])
    };
    json::stringify(&json::obj(vec![(
        "hooks",
        json::obj(vec![
            ("PostToolUse", handler()),
            ("PreCompact", handler()),
            ("PostCompact", handler()),
            ("SessionStart", handler()),
            ("UserPromptSubmit", handler()),
        ]),
    )]))
}
