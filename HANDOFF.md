# Handoff

For the agent building Cribrum. Read SPEC.md first. This file is the
current state, not a second spec.

## State (7 Dec 2026)

The three features in SPEC.md section 2 are built, plus the owner
inbox. `cribrum hook` handles every event; `cribrum settings` prints
the hooks block; `cribrum receipt check` validates receipts.

| Module | What it does |
| --- | --- |
| `src/hook.rs` | Dispatch by `hook_event_name`; spill, compact, re-inject, inbox. |
| `src/spill.rs` | Shape-preserving replacement of long strings and lists. |
| `src/transcript.rs` | Finds marked constraint and decision lines in a transcript. |
| `src/survival.rs` | Kept / summarised / dropped against `compact_summary`. |
| `src/store.rs` | The `.cribrum/` layout (documented in the module). |
| `src/receipt.rs`, `src/json.rs`, `src/time.rs` | Receipt type, JSON, UTC time. |

`tests/acceptance.rs` replays a messy session (30 failing-test logs,
a planted constraint and a rejected approach) through the binary and
checks: spills keep the Bash shape and the original word for word; the
agent sees under a tenth of the log text; after a compaction whose
summary blurs the constraint, the receipt marks it dropped with a
pointer, and SessionStart restores it word for word, also when
SessionStart runs before PostCompact.

## Checked live (Claude Code 2.1.337, headless `claude -p --settings`)

- `updatedToolOutput` replaced a 34.9 KB Bash result; the model saw
  572 characters, ending with the real last line.
- Claude Code cuts Bash `stdout` at 30,000 characters before the hook
  and keeps the full text at `persistedOutputPath`. Cribrum spills that
  file and drops the `persisted*` fields; with them kept, Claude Code
  showed only a 2 KB preview of the summary.
- `/compact` works in `-p --resume`. PreCompact, PostCompact and
  SessionStart (`compact`) all fired; the receipt passed the checker.
- SessionStart (`compact`) fired about 40 ms before PostCompact wrote
  the receipt, so re-injection reads `items.jsonl`, not the receipt.
- With a `/compact` focus that said to leave out every constraint, the
  summary still kept the `[c1]` line word for word, and the resumed
  session answered with the exact planted value.

## Next

1. Run SPEC.md section 6 at full scale: the same long session twice,
   host only and with Cribrum, past the ~367K auto-compact point. For a
   clean host-only run, disable other compaction hooks (user-level hooks
   such as Mem-Harness re-add decisions on their own). This costs real
   model usage; get the owner's okay first.
2. Owner decision: whether this repository should broker itself
   (commit `.claude/settings.json` from `cribrum settings`).
3. Motor: the three questions in SPEC.md section 8 stay open until the
   owner writes down the answers.

## Constraints

- No crate dependencies. Rust 1.83, edition 2021.
- If you hash anything, use Sigillum's core, not a new digest.
- Do not invent Motor APIs.
- Official Claude Code auto-compact already sits near 40% on current 1M
  models. A wrapper around `/autocompact` is not the project.
- CI: `piston.star` (one `test` task) runs on every Gauss merge.
  `ci/ubuntu.yml` is the GitHub Actions version, not yet active: copy it
  to `.github/workflows/ci.yml` with a token that has the `workflow`
  scope.

## Done when

The acceptance test in SPEC.md section 6 can be run, and the brokered
side either still knows the planted early constraint or reports it
dropped with a pointer to the original. `cargo test --locked`,
`cargo clippy --locked --all-targets -- -D warnings`, and
`cargo fmt --check` stay green.
