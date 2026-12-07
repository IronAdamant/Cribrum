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
- `src/hook.rs` `cribrum hook`: every Claude Code hook event, by name.
- `src/spill.rs`, `src/transcript.rs`, `src/survival.rs`, `src/store.rs`
  spill, item finding, the survival check, and the `.cribrum/` layout.
- `src/receipt.rs` the `cribrum.receipt.v1` types, writer, and checker.
- `src/json.rs`, `src/time.rs` small std-only JSON and UTC helpers.
- `src/main.rs` the `cribrum` CLI: `hook`, `settings`, `receipt check`.
- `tests/acceptance.rs` SPEC.md section 6, replayed through the binary.
- `fixtures/receipt.v1.example.json` a valid receipt used in tests.
- `scripts/live_acceptance.py` the live A/B run of SPEC.md section 6 with real Claude Code sessions (costs model usage; results in HANDOFF.md).
- `.github/workflows/ci.yml` GitHub Actions on Ubuntu: fmt, clippy, test, release build, receipt check.
- `piston.star` and `.gauss/hooks.star` one Piston task on Motor, `test` (`cargo test` and the receipt checker), required on every Gauss merge into `main`.

## Remotes

`origin` is GitHub and stays the primary home. `gauss` is a trial of
Motor on this project only (`iron_adamant/cribrum`, private). Keep both
on the same `main`:

1. Commit on a branch made from `gauss/main`, then push it to `gauss`.
2. `motor gauss merge create iron_adamant/cribrum --source <branch> --target main --title "..." --json`,
   then `motor gauss merge wait iron_adamant/cribrum <merge id>`. Gauss
   `main` takes no direct pushes; the merge runs the `test` check.
3. `git switch main && git pull --ff-only gauss main && git push origin main`,
   then delete the branch locally and on `gauss`.

If `origin/main` has moved on its own, merge it into a branch and land
that through Gauss first, so GitHub only ever gets a fast-forward.
