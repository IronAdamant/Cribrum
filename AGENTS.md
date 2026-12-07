# Cribrum

Broker a Claude Code session's context so usage stays around 40% of the
window, and write a keep/drop record when context is compacted. SPEC.md
is the authority for the three features, the receipt format, the hook
points, and the acceptance test. HANDOFF.md is the current build state.

## Rules

- `[dependencies]`, `[dev-dependencies]` and `[build-dependencies]` stay
  empty; `tests/zero_deps.rs` checks it. Do not add a crate.
- This repository is public and open source under the MIT licence. Do
  not publish packages to crates.io, npm, the MCP Registry, or anywhere
  else unless the owner asks. Do not add marketing copy.
- Docs use Australian spelling and plain ASCII: no em-dashes.
- No TODO or FIXME markers in `src/`.
- If anything is hashed, embed Sigillum's core rather than inventing a
  second digest. Hashing is not required for the first build.
- Do not invent facts about Motor Software Corporation or its platform.
  Motor-specific steps stay as the open questions in SPEC.md until the
  owner writes down what the Tuesday call decided.
- Official Claude Code compaction already runs near 40% on current 1M
  models. Do not wrap `/autocompact` and call the job done.
- Unknown arguments are errors.

## Commands

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
cargo run --locked -- receipt check fixtures/receipt.v1.example.json
```

## Layout

- `SPEC.md` the product and format authority.
- `HANDOFF.md` what is already here and what to build next.
- `src/receipt.rs` the `cribrum.receipt.v1` types, writer, and checker.
- `src/json.rs` a small JSON reader and writer for those receipts.
- `src/main.rs` the `cribrum` CLI (`receipt check` only, for now).
- `fixtures/receipt.v1.example.json` a valid receipt used in tests.
- `ci/ubuntu.yml` the GitHub Actions workflow; copy to `.github/workflows/ci.yml` when a token with the `workflow` scope can push it.
