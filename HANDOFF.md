# Handoff

For the agent building Cribrum. Read SPEC.md first. This file is the
current state, not a second spec.

## What this repository already is

An open-source starting point: the spec, a std-only Rust crate, a receipt
writer and checker, one example fixture, and CI on Ubuntu. The broker
itself is not implemented. There is no hook binary behaviour beyond
`cribrum receipt check`, no session store, and no Claude Code settings
committed.

The product name is Cribrum (Latin for sieve). The crate and CLI are
`cribrum`. The GitHub repository is public and MIT licensed. Do not
publish packages to registries or write marketing copy unless the owner
asks.

## What to build

In this order, against SPEC.md:

1. Spill large tool results in a `PostToolUse` hook: write the raw
   output under the session store, return `updatedToolOutput` with a
   short summary and a pointer, matching the tool's output shape.
2. On `PreCompact`, snapshot `transcript_path` and print compact
   instructions (under 10,000 characters) that name the constraints and
   decisions that must survive. Do not block recovery compacts.
3. On `PostCompact`, write a `cribrum.receipt.v1` file, including the
   `survival` list. On `SessionStart` with matcher `compact`, re-inject
   kept constraints and any drop pointers from that receipt.
4. Run the acceptance test in SPEC.md section 6.

An owner inbox at `.cribrum/inbox.md`, picked up on `UserPromptSubmit`,
is allowed if it stays small. Do it after the three features, or skip it
if it starts to sprawl.

## Constraints

- No crate dependencies. Rust 1.83, edition 2021.
- If you hash anything, use Sigillum's core, not a new digest.
- Do not invent Motor APIs. The three Motor questions in SPEC.md
  section 8 stay open until the owner writes the answers down.
- Official Claude Code auto-compact already sits near 40% on current 1M
  models. A wrapper around `/autocompact` is not the project.
- Keep CI small. It is specified in `ci/ubuntu.yml` and is meant to run on Ubuntu only. Copy that file to `.github/workflows/ci.yml` and push it with a GitHub token that has the `workflow` scope; the token used to create this repository did not, so the workflow is not active yet.

## Done when

The acceptance test in SPEC.md section 6 can be run, and the brokered
side either still knows the planted early constraint or reports it
dropped with a pointer to the original. `cargo test --locked`,
`cargo clippy --locked --all-targets -- -D warnings`, and
`cargo fmt --check` stay green.
