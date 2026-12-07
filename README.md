# Cribrum

A broker that keeps a Claude Code session's context around 40% of the
window by controlling what goes into it, and by writing a keep/drop
record when the session is compacted.

This is not a wrapper around Claude Code's built-in auto-compact. Since
Claude Code 2.1.334 (1 Dec 2026), auto-compact already runs at about
367K tokens on current native 1M models: about 37% of the window.
Official compaction is lossy summarisation. It does not write a
keep/drop log, and it does not give you the dropped original back word
for word.

Cribrum adds three things:

1. **Spill.** Long tool output (over 10,000 characters) is written to
   disk and replaced, before the agent sees it, by a short summary: the
   size, lines that mention errors, the first and last lines, and the
   path of the full text. Reads, edits and subagents are left alone.
2. **Keep/drop record.** At each compaction, a `cribrum.receipt.v1`
   receipt lists every constraint, decision and spilled output, whether
   it was kept, summarised or dropped, and where the original lives.
3. **Survival check.** Before compaction, Cribrum names the session's
   constraints and decisions in the compact instructions. Afterwards it
   checks each one against the summary, and re-injects all of them word
   for word, with "dropped, original at PATH" for any the summary lost.

Claude Code only. Open source under the MIT licence; no packages are
published to registries.

## Use

```sh
cargo build --release --locked
./target/release/cribrum settings
```

`cribrum settings` prints a `hooks` block for `.claude/settings.json` in
the project you want brokered (merge it with any hooks you already have;
`--binary PATH` names another copy of the binary). The hooks are
`PostToolUse`, `PreCompact`, `PostCompact`, `SessionStart` and
`UserPromptSubmit`, all running `cribrum hook`.

Cribrum tracks a line as a constraint or decision when it starts with
`Constraint:`, `Decision:` or `Rejected:` (from you or the agent), or
with `Do not`, `Don't`, `Never`, `Must` or `Always` (from you).

To give the agent an instruction mid-session, write it to
`.cribrum/inbox.md`. It is injected on your next prompt, recorded as a
constraint, and moved to `.cribrum/inbox/`.

Everything is stored under `.cribrum/` in the project (add it to
`.gitignore`). Receipts are at
`.cribrum/store/sessions/<session>/receipt.json`; check one with
`cribrum receipt check PATH`.

Settings, by environment variable:

- `CRIBRUM_SPILL_CHARS`: spill threshold in characters (default 10000;
  0 turns spilling off).
- `CRIBRUM_DIR`: the store directory, instead of `.cribrum` in the
  project.

## Build

```sh
cargo test --locked
cargo build --release --locked
cargo run --locked -- receipt check fixtures/receipt.v1.example.json
```

Requires Rust 1.83. There are no crate dependencies. See
[SPEC.md](SPEC.md) for the receipt format, the hook points, the
acceptance test, and the non-goals, and [HANDOFF.md](HANDOFF.md) for
the build state.

If this tool ever hashes a file, it should use Sigillum rather than
rolling its own digest.

## Licence

MIT.
