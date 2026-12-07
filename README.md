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

1. A machine-readable keep/drop record of what was kept, summarised or
   dropped at each compaction, and where the original lives.
2. A check that an early constraint or decision survives compaction, or
   is reported as dropped with a pointer to the original.
3. Keeping raw scans, long logs and tool dumps out of the thinking
   agent's context in the first place: store them on disk, hand back a
   short summary and a pointer.

Claude Code only, for now. Open source under the MIT licence; no
packages are published to registries yet.

The hook integration is not built yet. This repository is a starting
point and a spec that a coding agent can build from. See
[SPEC.md](SPEC.md) for the receipt format, the hook points, the
acceptance test, and the non-goals. [HANDOFF.md](HANDOFF.md) is for the
agent doing the build.

## Build

```sh
cargo test --locked
cargo build --release --locked
cargo run --locked -- receipt check fixtures/receipt.v1.example.json
```

Requires Rust 1.83. There are no crate dependencies.

If this tool ever hashes a file, it should use Sigillum rather than
rolling its own digest.

## Licence

MIT.
