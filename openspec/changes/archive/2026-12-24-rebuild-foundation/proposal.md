# Proposal: rebuild-foundation (step 0)

Design: `../first-working-version/design.md` sections 3, 16, 17 and 18. Research: `packaging`, `existing-code-reuse`.

## Why

The automated builds never include the Rust core, so every package they made was broken, and 926 tests
passed anyway. The app in `main` also loses work and runs code from any project folder it opens. The
rebuild needs a clean place to start, where a missing core is an error.

## What Changes

- The prototype's app code, tests and release workflow leave `main`. All of it stays readable under the tag
  `prototype-2026-09`, and later steps bring back the parts the design keeps.
- A Rust workspace: `ecrit-core` (no Python, Qt, network or disk) and `ecrit-py` (the thin binding).
- `pip install .` always builds the core into `ecrit._core`. There is no stand-in for it.
- `python -m ecrit --self-check` reports the core's version and fails when it is missing.
- CI builds everything, runs the tests with networking off, and checks the documents.
- The README says plainly that this is not ready to write in.

## Impact

Nothing usable is lost: no version was ever published. There is no installable app until step 4.
