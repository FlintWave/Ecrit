# Contributing to Écrit

## How changes are made

Every change starts as an [OpenSpec](https://github.com/Fission-AI/OpenSpec) change in `openspec/changes/`: why it is
needed, what it must do, and a list of tasks. Code follows the approved
[design](openspec/changes/first-working-version/design.md). The [roadmap](openspec/ROADMAP.md) is the one list of what
is done and what is next.

## Setting up

You need Python 3.12 or newer and [rustup](https://rustup.rs). It fetches the Rust version in `rust-toolchain.toml` by itself.
That version is raised on purpose, in a commit of its own, because a newer one can bring new lints.

```bash
python -m venv .venv && source .venv/bin/activate
pip install -e ".[dev]"
```

Run the second line again after changing Rust code, because it rebuilds the core.

That core is built for finding bugs and is many times slower than the one in a package. To measure speed or to try out
typing, build the fast one:

```bash
SETUPTOOLS_RUST_CARGO_PROFILE=release pip install -e ".[dev]"
```

The speed tests of the page refuse to measure the slow core. On CI, where they only look for big changes, they accept it.

## Checks

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
ruff check . && ruff format --check .
QT_QPA_PLATFORM=offscreen python -m pytest
openspec validate --all --strict
```

CI runs the same checks with the network switched off. A skipped test counts as a failure.

## Rules the tests enforce

- `ecrit-core` never depends on Python, Qt, the network or the disk.
- No Python file imports a network module.
- The app and its core carry the same version.
- The backbone comes first. While a part in [BACKBONE.md](BACKBONE.md) is missing, no feature is merged.
- Nothing only pretends to work. What cannot be built yet is left out, with an open task in `openspec/`.

Every night and for every pull request, CI also looks for known holes in the libraries, licenses that do not fit, secrets in
the history and mistakes in the workflow.

## Writing in the interface

Plain American English for people who are not technical. Tests never open windows on your desktop or start a second
desktop session.

## License

By contributing, you agree that your work is licensed under the [GNU GPL v3.0](LICENSE) or later.
