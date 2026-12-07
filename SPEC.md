# Cribrum specification

Authority for what Cribrum is, what it is not, the keep/drop record, the
Claude Code hook points, and the acceptance test. Hook facts below were
checked against the official Claude Code docs on 7 Dec 2026:

- [Hooks reference](https://code.claude.com/docs/en/hooks)
- [Model configuration (auto-compact window)](https://code.claude.com/docs/en/model-config)
- [Explore the context window](https://code.claude.com/docs/en/context-window)

## 1. Goal

Keep a Claude Code coding agent's context around 40% of the window by
brokering what goes into it. Claude Code only.

Claude Code 2.1.334 (1 Dec 2026) already auto-compacts at about 367K
tokens on current native 1M-context models (Fable models, Sonnet 5 and
later, Haiku 5.5, Opus 4.7 and later). The docs set `auto` at 400K and
say compaction actually runs at about 367K, which is about 37% of 1M.
That is lossy summarisation of the conversation. It is not a keep/drop
log, and it is not a way to pull a dropped original back word for word.

Cribrum must not only wrap that behaviour. It has to add the three
features in section 2.

`/autocompact 1M` (or `CLAUDE_CODE_AUTO_COMPACT_WINDOW=1000000`) opts
back out of the 400K `auto` window; compaction then runs at about 967K
tokens. Idle compaction (a conversation of 200K tokens or more left idle
for about 54 minutes) is about cache cost after you step away, not a 40%
budget.

## 2. Features

### 2.1 Keep/drop record

At each compaction, write a machine-readable record of what was kept,
summarised or dropped, and where the original lives. The format is
section 5. The record and the originals live on disk, outside the
model's context. A later turn, or a person, can open the original.

### 2.2 Survival check

After compaction, check that an early constraint or decision is still
available to the agent, or report it as dropped (or only summarised)
with a pointer to the original. The result of that check is the
`survival` list on the receipt. "The agent wrote a summary" is not
enough.

Official compaction already re-injects some things from disk (project
CLAUDE.md, unscoped rules, auto memory, skill descriptions, a fresh git
status, the plan-mode plan, up to five recently modified files). Hook
context added earlier is summarised away with the rest of the
conversation. Cribrum's survival check is about the constraints and
decisions that official compaction can lose, not about those re-injected
files.

### 2.3 Spill raw tool output before it reaches the thinking agent

Raw scans, long logs and tool dumps should not enter the thinking
agent's context in the first place. Store the full output on disk and
hand the agent a short summary plus a pointer to the original.

This is the main way to stay near 40% without waiting for compaction.

## 3. Non-goals

- Wrapping Claude Code auto-compact and stopping there.
- A span-hashing summary tree. That idea was grouped with this project
  earlier and then explicitly decoupled: repo 12 is the 40% broker. If
  hashing is added later, use Sigillum's core; do not roll a second
  digest.
- A pluggable compressor (for example ScaleDown). Optional later, off by
  default, and not part of the first build.
- Hosts other than Claude Code (Codex, Cursor, Grok Build, and so on).
- Publishing to crates.io, npm, or the MCP Registry.
- Inventing Motor platform APIs or wiring. Motor-specific steps stay as
  the open questions in section 8 until the owner records what the call
  decided.

## 4. Claude Code hook points

These are the integration points that exist in current Claude Code docs.
Build against them. Do not assume Motor exposes the same events.

Common hook input includes `session_id`, `transcript_path`, and `cwd`.
The transcript file is written asynchronously and may lag the in-memory
conversation.

### 4.1 Spill: `PostToolUse` and `PreToolUse`

`PostToolUse` fires after a successful tool call. Its
`hookSpecificOutput.updatedToolOutput` replaces the tool's result before
Claude sees it. The replacement must match the tool's output shape
(built-in tools return structured objects, not plain strings; for
example Bash uses `stdout`, `stderr`, `interrupted`, and `isImage`).
Claude Code docs warn that this only changes what Claude sees: the tool
has already run, and telemetry may still capture the original output.

Use this to write the raw result to disk and replace it with a short
summary and a pointer.

Observed in Claude Code 2.1.337 (not in the docs): a Bash result over
30,000 characters reaches the hook with `stdout` already cut, plus
`persistedOutputPath` (a file with the full text) and
`persistedOutputSize`. The spilled original must come from that file.
If the replacement keeps those two fields, Claude Code shows only a
2 KB preview of it.

`PostToolUse` `decision: "block"` adds a reason next to the tool result
but Claude still sees the original output. Use `updatedToolOutput` to
replace it.

`PreToolUse` can deny a call or replace its arguments with
`updatedInput` before it runs. Use that when the call itself should not
happen, or should be pointed at a smaller target. It does not by itself
keep a raw result out of context.

`PostToolBatch` sees the serialized `tool_result` content the model
sees, after individual `PostToolUse` hooks. Prefer `PostToolUse` for the
spill.

Claude Code already keeps a subagent's large reads in the subagent's
own window and returns a summary. Prefer that pattern for wide searches
and long reads. The broker still has to spill when the thinking agent
runs those tools itself.

### 4.2 Before and after compaction: `PreCompact` and `PostCompact`

`PreCompact` runs before a compact, with matcher `manual` (`/compact`)
or `auto` (auto-compact at the auto-compact window, and idle
compaction). Input includes `trigger` and `custom_instructions` (the
`/compact` focus text for `manual`; `null` for `auto`).

- Exit 2, or JSON `decision: "block"`, blocks compaction. Blocking a
  proactive auto-compact skips it and the conversation continues
  uncompacted. Blocking a compact that is recovering from an API
  context-limit error surfaces that error and fails the request. Do not
  block recovery compacts.
- If the hook exits 0 and does not block, its stdout is used as
  instructions for the compaction summary, capped at 10,000 characters
  per hook. Use this to name the constraints and decisions that must
  survive.
- Claude Code discards a PreCompact hook's `systemMessage` and
  `continue` fields.

`PostCompact` runs after compact, with the same matchers, and receives
`trigger` and `compact_summary`. It has no decision control. Claude Code
discards its `systemMessage` and `continue` fields. Use it to write or
update the keep/drop record, compare the summary against the pre-compact
snapshot, and fill in the `survival` list.

### 4.3 Re-inject after compact: `SessionStart` with matcher `compact`

Context that hooks added earlier is summarised away with the rest of
the conversation. After compaction, Claude Code runs `SessionStart`
hooks whose matcher is `compact` and adds their output to the compacted
context.

Use that hook to re-inject, from the on-disk receipt, the kept
constraints and decisions, and any "dropped, original at PATH" lines.
Do not rely on earlier `additionalContext` still being present.

Observed in Claude Code 2.1.337: `SessionStart` (`compact`) can fire
before `PostCompact` has finished, so the receipt for that compaction
may not exist yet. Re-inject from what `PreCompact` recorded, and add
receipt statuses only when the receipt is current.

`additionalContext` over 10,000 characters is written to a session file
and Claude is given the path plus a preview of up to the first 2,000
characters. That is not a substitute for Cribrum's store, and Claude
Code does not ask the model to read that file.

### 4.4 Owner inbox (fits naturally)

A file the owner can drop instructions into, picked up on the agent's
next check. Suggested path: `.cribrum/inbox.md` in the project.

`FileChanged` can watch a literal filename and fires for edits from
inside or outside Claude Code, but it has no decision control and its
`systemMessage` is a terminal notification, not context for Claude. Pick
the inbox up on `UserPromptSubmit` (and on `SessionStart`), inject the
new text as `additionalContext`, and move or clear the file so it is
not injected twice. `FileChanged` can still watch the file if a
notification to the owner is useful.

This is optional for the first build if it starts to sprawl. The three
features in section 2 come first.

## 5. Keep/drop record format

Schema id: `cribrum.receipt.v1`. JSON, UTF-8, LF line endings. The
scaffold's `Receipt` type and `cribrum receipt check PATH` accept this
shape and reject a receipt that breaks the rules below.
`fixtures/receipt.v1.example.json` is the worked example.

Top-level fields, in this order when writing:

| Field | Meaning |
| --- | --- |
| `schema` | Must be `cribrum.receipt.v1`. |
| `session_id` | Claude Code `session_id`. |
| `written_at` | When the receipt was written, as an ISO 8601 timestamp with offset. Treated as a string. |
| `trigger` | `manual` or `auto`, matching the compact hook matcher. |
| `custom_instructions` | The `/compact` focus text, or `null`. |
| `transcript` | `path` is the live `transcript_path`. `snapshot` is the copy Cribrum stored before compact. |
| `entries` | Every item considered at this compact. |
| `survival` | The constraints and decisions that were checked after compact. |

Each entry:

| Field | Meaning |
| --- | --- |
| `id` | Stable id in this receipt, unique among entries. |
| `action` | `keep`, `summarise`, or `drop`. |
| `kind` | `constraint`, `decision`, `tool_dump`, `scan`, `log`, or `other`. |
| `label` | Short human label. |
| `original` | Path to the stored original, relative to the Cribrum store or absolute. Required for every action, including `drop`. |
| `summary` | Required and non-empty when `action` is `summarise`; otherwise `null`. |

Each survival item:

| Field | Meaning |
| --- | --- |
| `id` | Must match an entry id. |
| `status` | `kept`, `summarised`, or `dropped`. |
| `pointer` | Path to the original (usually the entry's `original`). |

A reserved field, not in v1 and not required: `stamp`, a Sigillum
`sha256-c1:` or `sha256:` stamp of the original. Add it only if hashing
is introduced, and then only with Sigillum.

Store layout is not frozen. A reasonable default is
`.cribrum/store/sessions/<session_id>/` for receipts, transcript
snapshots, and originals. Do not put raw dumps back into CLAUDE.md.

## 6. Acceptance test

Take one long, messy coding session (lots of file reads and failed
tests). Run it twice, same prompt and logs.

1. Host auto-compact only: Claude Code at `auto` / 400K, no Cribrum.
2. Cribrum in place, writing a keep/drop receipt, and spilling raw tool
   output.

Plant one constraint in the early log (a rejected approach, a failing
test, or a file hash). After both runs, ask the agent for that
constraint.

The host-only run should often miss or blur it. The brokered run should
either still have it, or tell you it was dropped and where the original
is. If a later integration cannot win that test, it has not added
anything on top of Anthropic's auto-compact.

## 7. First implementation notes

- Rust, standard library only, same baseline as Sigillum and Relatum
  (edition 2021, Rust 1.83, MIT, `publish = false`).
- The hook program can be the same `cribrum` binary, dispatched by the
  hook event name in the JSON on stdin, or a thin wrapper that calls it.
  Hook configuration belongs in the project's Claude Code settings once
  the commands exist. Do not ship a public plugin or MCP server as part
  of the first build.
- Australian spelling in docs and in the receipt vocabulary
  (`summarise`, `summarised`).

## 8. Open questions about Motor integration

Leave these unanswered here until the owner records the answers. Do not
guess.

1. Can a Motor project hook Claude Code's `PreCompact`, `PostCompact`,
   `PostToolUse` (`updatedToolOutput`), and `SessionStart` (`compact`)
   events, or only events inside Motor's own runner?
2. Will Motor accept a machine-checkable keep/drop receipt, plus the
   planted-constraint acceptance test in section 6, as the definition of
   done?
3. Does Motor compact or trim context itself, or would Cribrum only
   wrap Claude Code sessions that Motor launches?
