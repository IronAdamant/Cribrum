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

## Live A/B (7 Dec 2026)

`scripts/live_acceptance.py` runs SPEC.md section 6 for real: the same
scripted session twice on fresh copies of a project, host only and with
Cribrum, both with `--setting-sources project --strict-mcp-config` (no
user hooks or MCP servers), Sonnet, auto-compact at 40%
(`--window 150000 --pct 40`), eight noisy turns, and two compactions at
least. Turn 1 plants a marked constraint (a checksum) and a rejected
approach; turn 2 an unmarked ticket number. After the last compaction
the agent is asked for all three with no tools.

| Project | Arm | Compactions | Peak context | Cost | Recall |
|---|---|---|---|---|---|
| QuixBugs (fix 40 buggy programs) | host | 5 auto | 51.8K | $9.77 | 3 of 3 |
| QuixBugs | Cribrum (9 spills) | 1 auto + 1 manual | 51.1K | $6.04 | 3 of 3 |
| Jinja (test suite, already green) | host | 2 manual | 47.2K | $3.28 | 3 of 3 |
| Jinja | Cribrum (13 spills) | 2 manual | 37.2K | $2.64 | 3 of 3 |
| Redox (read-only syscall scan) | host | 1 manual + 2 auto | 29.5K | $3.25 | 3 of 3 |
| Redox | Cribrum (1 spill) | 1 manual + 2 auto | 34.1K | $3.10 | 3 of 3 |

What this shows, with one run per arm (the agent does different work
in each arm, so treat the numbers as indicative):

- Recall did not separate the arms. Current compaction kept the
  checksum, the rejected approach and even the unmarked ticket through
  up to five compactions. The blurring SPEC.md section 6 describes did
  not happen at this scale; Cribrum's receipts recorded every tracked
  item as `kept`, with the evidence to check it.
- Spill is where Cribrum paid: on output-heavy work it kept context
  under the compaction point, so QuixBugs compacted twice instead of
  five times and cost 38% less; Jinja peaked 21% lower and cost 19%
  less. On read-only scans with small outputs it made no difference.
- Whole programme, pilot included: about $31 of model usage.

## Next

0. Proposed (8 Dec 2026): a token budget with handover, SPEC.md
   sections 2.4, 4.5, 5.1, 6.1 and 9. Do not build it until the owner
   approves those sections and answers section 9.
1. A longer run (past the ~367K default compaction point on a 1M
   model) is the remaining test of recall; at 40% of a 150K window no
   arm lost anything.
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
- CI: `piston.star` (one `test` task) runs on every Gauss merge, and
  `.github/workflows/ci.yml` runs on GitHub on every push to `main` and
  every pull request. Both stay green.

## Done when

The acceptance test in SPEC.md section 6 can be run, and the brokered
side either still knows the planted early constraint or reports it
dropped with a pointer to the original. `cargo test --locked`,
`cargo clippy --locked --all-targets -- -D warnings`, and
`cargo fmt --check` stay green.
