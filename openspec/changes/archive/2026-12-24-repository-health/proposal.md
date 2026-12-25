# Watch over the repository

## Why

On 2026-12-24 the owner asked what GitHub has to say about the project. The answer was: hardly anything, because its scanners are
switched off in this private repository. A look by hand found no known hole in any library, no real secret in the history
and no code that only pretends to work. It also found this:

- CI failed that evening because Rust brought out a new version with one more lint.
- The actions in the workflow are named by a tag, which their owners can move, and one of them is outdated.
- Two build tools have known holes (setuptools below 84.1, pip below 26.2). Neither is part of the app.
- Nobody would notice the next one.

## What changes

- One Rust version for everybody, raised on purpose.
- Actions pinned to exact commits, without access to the repository after the checkout.
- A CI job looks for known holes, licenses that do not fit, secrets, mistakes in the workflow, and stand-ins: code that only pretends. It
  runs for every pull request and every night, because new holes are found in old code.
- Dependabot proposes newer versions once a month, in one pull request for each kind.

## Impact

`.github/`, `rust-toolchain.toml`, `deny.toml`, `.gitleaks.toml`, `pyproject.toml`, `tests/test_no_stand_ins.py`, CONTRIBUTING.
