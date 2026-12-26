# SPDX-License-Identifier: GPL-3.0-or-later
"""Nothing in the app may only pretend to work. What cannot be built yet is left out, and an open
task in `openspec/` says so. A caller then gets a real error, or is not offered the feature."""

import ast
import re
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
RUST = re.compile(
    r"\b(todo|unimplemented)!\s*[(\[{]"
    # On a system that cannot do something its test is left out, and says why.
    r"|#\[ignore|#\[cfg_attr\([^\"]*,\s*ignore\s*[,)]"
    r"|(?i:\bnot (yet )?implemented\b)"
)


def in_rust(text: str) -> list[int]:
    """The lines of a Rust file with something that stands in for real code or a real test."""
    return [n for n, line in enumerate(text.splitlines(), 1) if RUST.search(line)]


def in_python(text: str) -> list[int]:
    """The same for Python: `NotImplementedError`, and functions that do nothing at all."""
    found = []
    for node in ast.walk(ast.parse(text)):
        if isinstance(node, ast.Name) and node.id in ("NotImplementedError", "NotImplemented"):
            found.append(node.lineno)
        if isinstance(node, ast.FunctionDef | ast.AsyncFunctionDef) and _does_nothing(node):
            found.append(node.lineno)
    return sorted(found)


def _does_nothing(function: ast.FunctionDef | ast.AsyncFunctionDef) -> bool:
    is_word = lambda node: isinstance(node, ast.Expr) and isinstance(node.value, ast.Constant)  # noqa: E731
    return all(isinstance(node, ast.Pass) or is_word(node) for node in function.body)


def test_there_are_none() -> None:
    crates = [path for path in ROOT.glob("crates/**/*.rs") if "target" not in path.parts]
    app = [*ROOT.glob("ecrit/**/*.py")]
    assert len(crates) > 20 and len(app) > 10, "The files were not found."
    found = [(path, line) for path in crates for line in in_rust(path.read_text("utf-8"))]
    found += [(path, line) for path in app for line in in_python(path.read_text("utf-8"))]
    assert not found, [f"{path.relative_to(ROOT)}:{line}" for path, line in found]


@pytest.mark.parametrize(
    "text",
    [
        "fn save() { todo!() }",
        'fn save() { unimplemented!("later") }',
        "#[ignore]\n#[test]\nfn saves() {}",
        "#[test]\n#[cfg_attr(windows, ignore)]\nfn saves() {}",
        'fn save() -> Result<(), &str> { Err("Not implemented") }',
    ],
)
def test_rust_that_pretends_is_found(text: str) -> None:
    assert in_rust(text)


@pytest.mark.parametrize(
    "text",
    [
        "def save():\n    raise NotImplementedError",
        "def save():\n    pass",
        'def save():\n    """Saves the script."""',
        "async def save():\n    ...",
    ],
)
def test_python_that_pretends_is_found(text: str) -> None:
    assert in_python(text)


def test_real_code_is_left_alone() -> None:
    assert not in_rust("fn count() -> usize { 1 } // what is still to do stands in openspec/")
    assert not in_rust('#[cfg_attr(windows, ignore = "there is no such thing")]')
    assert not in_python('def count():\n    """One."""\n    return 1')
