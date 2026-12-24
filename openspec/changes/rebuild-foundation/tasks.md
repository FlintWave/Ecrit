# Rebuild foundation: tasks

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development. The spec is
> `../first-working-version/design.md`.

**Goal:** `main` holds a small package whose Rust core is always built, tested offline and checked in CI.

**Architecture:** A cargo workspace with a pure core crate and a thin PyO3 crate. setuptools-rust builds the
binding into the Python package as `ecrit._core`. A self-check proves a finished package contains the core.

**Tech stack:** Rust 1.90 or newer (edition 2024), PyO3 0.30.1 with `abi3-py312`, setuptools 84 and setuptools-rust
1.14, Python 3.12 or newer, PySide6-Essentials 6.12.1, pytest 9, ruff.

## Global constraints

- `ecrit-core` never depends on Python, Qt, network or disk crates.
- A missing core stops the program with a message. No Python fallback.
- Tests run with `QT_QPA_PLATFORM=offscreen` and never start a desktop session.
- Licence GPL-3.0-or-later. Version `0.1.0` in `Cargo.toml` and `pyproject.toml`, and a test keeps them equal.

## Review focus

1. Running from a source checkout without building: a clear message, exit code 1, no traceback.
2. A core built from other source than the Python code: versions differ, so the self-check fails.
3. `ecrit-core` gains a network or Python dependency through another crate: the boundary test fails.
4. A Python file imports `socket` or `urllib`: the boundary test fails.
5. CI passes while tests are skipped: a skipped test counts as a failure.

## 1. Clear the ground

- [x] 1.1 Remove `ecrit/`, `src-tauri/`, `tests/`, `pytest.ini` and `.github/workflows/release.yml` with `git rm`.
  Keep `public/`, `LICENSE`, `CODE_OF_CONDUCT.md`, `.github/ISSUE_TEMPLATE`. Check:
  `git ls-tree -r prototype-2026-09 --name-only | grep -c '^ecrit/'` still prints 95 or more.

## 2. Core, binding and self-check

**Files:** create `Cargo.toml`, `crates/ecrit-core/Cargo.toml`, `crates/ecrit-core/src/lib.rs`,
`crates/ecrit-py/Cargo.toml`, `crates/ecrit-py/src/lib.rs`, `pyproject.toml`, `ecrit/__init__.py`,
`ecrit/__main__.py`, `ecrit/selfcheck.py`, `tests/test_selfcheck.py`, `tests/test_boundaries.py`.

**Produces:**
- Rust: `ecrit_core::version() -> &'static str`
- Python: `ecrit._core.core_version() -> str`, `ecrit.__version__: str`,
  `ecrit.selfcheck.check() -> list[str]` (problems found, empty when healthy),
  `ecrit.__main__.main(argv: list[str] | None = None) -> int`

- [x] 2.1 Failing tests in `tests/test_selfcheck.py`: `check()` returns `[]`; `core_version() == __version__`; `main(["--self-check"])`
  returns 0 and prints `Écrit 0.1.0, core 0.1.0`; with `ecrit._core` blocked in `sys.modules`, `main(["--self-check"])`
  returns 1 and prints `The Écrit core is missing. Reinstall the app.` to stderr; with a core reporting `9.9.9`, it returns 1 and names both versions.
- [x] 2.2 Failing tests in `tests/test_boundaries.py`: the full dependency tree of `ecrit-core` from
  `cargo metadata --offline` contains none of `pyo3 rusqlite tokio hyper reqwest ureq socket2 mio`; no file under `ecrit/`
  imports `socket`, `ssl`, `http`, `urllib`, `requests`, `PySide6.QtNetwork` or `PySide6.QtWebEngineCore` (checked with `ast`).
- [x] 2.3 Implement both crates and the package. `ecrit-core` starts with `#![forbid(unsafe_code)]`.
- [x] 2.4 `cargo test --offline --locked` and `pytest -q` pass, and `ruff check .` is clean.

## 3. CI

- [x] 3.1 Replace `.github/workflows/ci.yml`. On pull requests and pushes to `main`, Ubuntu: fetch crates and wheels, `cargo fmt --check`,
  `cargo clippy --offline --locked -- -D warnings`, `pip install .[dev]`, then with networking off (`sudo unshare --net`):
  `cargo test --offline --locked`, `pytest -q -W error::pytest.PytestUnhandledThreadExceptionWarning`, `python -m ecrit --self-check`.
  Fail when any test is skipped. A second job runs `openspec validate --all --strict`.
- [x] 3.2 A nightly job on `macos-15` and `windows-latest` builds and tests, and does nothing when `main` has no commit in the last 24 hours.
- [ ] 3.3 The pull request's own CI run is green.

## 4. Documents

- [x] 4.1 `README.md` and `CONTRIBUTING.md` describe what exists now: not ready to write in, how to build, where the design and roadmap are.
- [ ] 4.2 Tick step 0 in the roadmap and the umbrella change, then archive this change.
