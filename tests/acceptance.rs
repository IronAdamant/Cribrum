//! SPEC.md section 6, as far as it can run without a live model.
//!
//! A long, messy session (many failing-test logs) is replayed through the
//! real `cribrum hook` binary. One constraint and one rejected approach are
//! planted early. Compaction then produces a summary written the way host
//! auto-compact tends to write one: the gist survives, the exact path and
//! hash do not. The test compares what the agent has after compaction:
//!
//! 1. host only: the summary alone;
//! 2. brokered: the summary plus what Cribrum re-injects on SessionStart.
//!
//! The brokered side must still have the planted constraint word for word,
//! or say it was dropped and where the original is. The live version of
//! this test, with a real model, is in HANDOFF.md.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use cribrum::json::{self, Value};
use cribrum::receipt::{Receipt, SurvivalStatus};

const PLANTED: &str =
    "Constraint: keep fixtures/receipt.v1.example.json byte for byte, sha256 3f9a1c07e2";
const REJECTED: &str = "Rejected: replacing src/json.rs with serde_json, the crate stays std-only";
const SESSION: &str = "acceptance-1";

struct Run {
    root: PathBuf,
}

impl Run {
    fn new(name: &str) -> Run {
        let root = std::env::temp_dir().join(format!("cribrum-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Run { root }
    }

    fn store(&self) -> PathBuf {
        self.root.join(".cribrum")
    }

    /// Runs `cribrum hook` with `input`; returns (exit code, stdout).
    fn hook(&self, input: &Value) -> (i32, String) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_cribrum"))
            .arg("hook")
            .env("CRIBRUM_DIR", self.store())
            .env_remove("CLAUDE_PROJECT_DIR")
            .env_remove("CRIBRUM_SPILL_CHARS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(json::to_line(input).as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(
            out.stderr.is_empty(),
            "stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8(out.stdout).unwrap(),
        )
    }

    fn event(&self, name: &str, extra: Vec<(&str, Value)>) -> Value {
        let mut pairs = vec![
            ("session_id", json::s(SESSION)),
            (
                "transcript_path",
                json::s(&self.root.join("transcript.jsonl").display().to_string()),
            ),
            ("cwd", json::s(&self.root.display().to_string())),
            ("hook_event_name", json::s(name)),
        ];
        pairs.extend(extra);
        json::obj(pairs)
    }
}

fn message(kind: &str, content: Value) -> String {
    json::to_line(&json::obj(vec![
        ("type", json::s(kind)),
        (
            "message",
            json::obj(vec![("role", json::s(kind)), ("content", content)]),
        ),
    ]))
}

fn text_blocks(text: &str) -> Value {
    Value::Array(vec![json::obj(vec![
        ("type", json::s("text")),
        ("text", json::s(text)),
    ])])
}

/// A failing `cargo test` log of about 40 KB.
fn failing_log(round: usize) -> String {
    let mut log = String::new();
    for i in 0..600 {
        log.push_str(&format!(
            "test receipt::case_{round}_{i} ... {}\n",
            if i % 97 == 0 { "FAILED" } else { "ok" }
        ));
    }
    log.push_str(&format!(
        "thread 'case_{round}' panicked at src/receipt.rs:{}:9\n",
        100 + round
    ));
    log.push_str("test result: FAILED. 593 passed; 7 failed\n");
    log
}

fn context_text(out: &str) -> String {
    if out.trim().is_empty() {
        return String::new();
    }
    let v = json::parse(out.trim()).unwrap();
    v.get("hookSpecificOutput")
        .and_then(|h| h.str_at("additionalContext"))
        .unwrap_or("")
        .to_string()
}

/// Replays the session up to compaction. Returns (raw chars, chars seen).
fn messy_session(run: &Run) -> (usize, usize) {
    let mut transcript = vec![
        message(
            "user",
            json::s(&format!(
                "Fix the failing receipt tests.\n{PLANTED}\nDo not edit Cargo.toml dependencies"
            )),
        ),
        message(
            "assistant",
            text_blocks(&format!(
                "Understood.\n{REJECTED}\nStarting with the tests."
            )),
        ),
    ];
    let (mut raw, mut seen) = (0, 0);
    for round in 0..30 {
        let log = failing_log(round);
        let response = json::obj(vec![
            ("stdout", json::s(&log)),
            ("stderr", json::s("")),
            ("interrupted", Value::Bool(false)),
            ("isImage", Value::Bool(false)),
        ]);
        let (code, out) = run.hook(&run.event(
            "PostToolUse",
            vec![
                ("tool_name", json::s("Bash")),
                (
                    "tool_input",
                    json::obj(vec![("command", json::s("cargo test --locked"))]),
                ),
                ("tool_response", response),
                ("tool_use_id", json::s(&format!("toolu_{round:03}"))),
            ],
        ));
        assert_eq!(code, 0);
        let v = json::parse(out.trim()).expect("a spill replaces the output");
        let replaced = v
            .get("hookSpecificOutput")
            .and_then(|h| h.get("updatedToolOutput"))
            .unwrap();
        // Same shape as Bash's result, with the stdout swapped out.
        assert_eq!(replaced.get("interrupted"), Some(&Value::Bool(false)));
        assert_eq!(replaced.get("isImage"), Some(&Value::Bool(false)));
        let stdout = replaced.str_at("stdout").unwrap();
        assert!(stdout.starts_with("[cribrum]"));
        assert!(stdout.contains("FAILED"));
        // The original is on disk, word for word.
        let path = stdout
            .split("Full text: ")
            .nth(1)
            .unwrap()
            .lines()
            .next()
            .unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), log);
        raw += log.len();
        seen += stdout.len();
        transcript.push(message(
            "assistant",
            text_blocks(&format!(
                "Round {round}: still failing, trying another fix."
            )),
        ));
    }
    fs::write(
        run.root.join("transcript.jsonl"),
        transcript.join("\n") + "\n",
    )
    .unwrap();
    (raw, seen)
}

fn compact(run: &Run, summary: &str) -> (String, Receipt) {
    let (code, instructions) = run.hook(&run.event(
        "PreCompact",
        vec![
            ("trigger", json::s("auto")),
            ("custom_instructions", Value::Null),
        ],
    ));
    assert_eq!(code, 0, "PreCompact must never block");
    assert!(instructions.len() < 10_000);
    assert!(instructions.contains(PLANTED));
    assert!(instructions.contains(REJECTED));

    // Claude Code can run SessionStart (compact) before PostCompact has
    // written the receipt (seen live in 2.1.337). It must restore anyway.
    let (code, early) = run.hook(&run.event("SessionStart", vec![("source", json::s("compact"))]));
    assert_eq!(code, 0);
    let early = context_text(&early);
    assert!(early.contains(PLANTED), "{early}");
    assert!(early.contains("still running"));

    let (code, out) = run.hook(&run.event(
        "PostCompact",
        vec![
            ("trigger", json::s("auto")),
            ("compact_summary", json::s(summary)),
        ],
    ));
    assert_eq!((code, out.as_str()), (0, ""));
    let receipt_path = run
        .store()
        .join(format!("store/sessions/{SESSION}/receipt.json"));
    let status = Command::new(env!("CARGO_BIN_EXE_cribrum"))
        .args(["receipt", "check"])
        .arg(&receipt_path)
        .output()
        .unwrap();
    assert!(status.status.success(), "receipt check failed");
    let receipt = Receipt::from_json(&fs::read_to_string(&receipt_path).unwrap()).unwrap();

    let (code, out) = run.hook(&run.event("SessionStart", vec![("source", json::s("compact"))]));
    assert_eq!(code, 0);
    (context_text(&out), receipt)
}

fn status_of<'a>(receipt: &'a Receipt, text: &str) -> (&'a SurvivalStatus, &'a str) {
    let entry = receipt
        .entries
        .iter()
        .find(|e| text.starts_with(e.label.trim_end_matches("...")))
        .expect("item has an entry");
    let item = receipt
        .survival
        .iter()
        .find(|s| s.id == entry.id)
        .expect("item has a survival result");
    (&item.status, item.pointer.as_str())
}

#[test]
fn planted_constraint_survives_a_blurring_compaction() {
    let run = Run::new("blur");
    let (raw, seen) = messy_session(&run);
    // Spilling kept the thinking agent's share of the logs small.
    assert!(seen * 10 < raw, "saw {seen} of {raw} chars");

    // What host auto-compact tends to keep: the gist, not the exact hash.
    let summary = "The user asked to fix failing receipt tests and to keep the example \
fixture unchanged. The JSON reader stays in house. Thirty rounds of cargo test failed \
in src/receipt.rs; work continues.";
    let (restored, receipt) = compact(&run, summary);

    // 1. Host only: the planted constraint is blurred away.
    assert!(!summary.contains("3f9a1c07e2"));

    // 2. Brokered: the receipt says so, with a pointer to the original ...
    let (status, pointer) = status_of(&receipt, PLANTED);
    assert_eq!(*status, SurvivalStatus::Dropped);
    let original = run.store().join(pointer);
    assert!(fs::read_to_string(&original).unwrap().contains(PLANTED));
    assert_eq!(status_of(&receipt, REJECTED).0, &SurvivalStatus::Dropped);
    assert_eq!(
        receipt
            .entries
            .iter()
            .filter(|e| e.id.starts_with("t_"))
            .count(),
        30
    );

    // ... and the agent gets it back, word for word, with the same pointer.
    assert!(restored.contains(PLANTED), "{restored}");
    assert!(restored.contains(REJECTED));
    assert!(restored.contains(&format!("dropped, original at {}", original.display())));
    assert!(restored.len() < 10_000);
}

#[test]
fn kept_and_summarised_items_are_reported_as_such() {
    let run = Run::new("keep");
    messy_session(&run);
    let summary = format!(
        "{PLANTED}. [d1] The team decided against serde_json for src/json.rs; the crate \
stays std-only. Do not edit Cargo.toml dependencies."
    );
    let (restored, receipt) = compact(&run, &summary);
    assert_eq!(status_of(&receipt, PLANTED).0, &SurvivalStatus::Kept);
    assert_eq!(status_of(&receipt, REJECTED).0, &SurvivalStatus::Summarised);
    assert!(restored.contains("Kept in the summary:"));
    assert!(restored.contains(PLANTED));
}

#[test]
fn inbox_is_picked_up_once_and_tracked() {
    let run = Run::new("inbox");
    messy_session(&run);
    fs::create_dir_all(run.store()).unwrap();
    let note = "Never push to main on Fridays; Maggie reviews first.";
    fs::write(run.store().join("inbox.md"), format!("- {note}\n")).unwrap();

    let prompt = run.event("UserPromptSubmit", vec![("prompt", json::s("carry on"))]);
    let first = context_text(&run.hook(&prompt).1);
    assert!(first.contains(note));
    assert!(!run.store().join("inbox.md").exists());
    assert_eq!(context_text(&run.hook(&prompt).1), "");

    let (restored, _) = compact(&run, "Fixed some tests.");
    assert!(
        restored.contains(note),
        "inbox notes are tracked: {restored}"
    );
}

#[test]
fn small_output_and_read_are_left_alone() {
    let run = Run::new("small");
    let big = "x".repeat(50_000);
    for (tool, body) in [("Bash", "ok\n"), ("Read", big.as_str())] {
        let (code, out) = run.hook(&run.event(
            "PostToolUse",
            vec![
                ("tool_name", json::s(tool)),
                ("tool_input", json::obj(vec![])),
                ("tool_response", json::obj(vec![("stdout", json::s(body))])),
                ("tool_use_id", json::s("toolu_x")),
            ],
        ));
        assert_eq!((code, out.as_str()), (0, ""), "{tool}");
    }
    assert!(!Path::new(&run.store()).join("store").exists());
}
