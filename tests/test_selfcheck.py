# SPDX-License-Identifier: GPL-3.0-or-later
import sys
import tomllib
from pathlib import Path

import pytest

import ecrit
import ecrit.selfcheck
from ecrit.__main__ import main
from ecrit.selfcheck import CORE_MISSING, check

ROOT = Path(__file__).resolve().parent.parent


@pytest.fixture
def no_core(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setitem(sys.modules, "ecrit._core", None)
    monkeypatch.delattr("ecrit._core", raising=False)


def test_check_finds_no_problems() -> None:
    assert check() == []


def test_core_has_the_same_version_as_the_app() -> None:
    from ecrit import _core

    assert _core.core_version() == ecrit.__version__


def test_self_check_prints_both_versions(capsys: pytest.CaptureFixture[str]) -> None:
    assert main(["--self-check"]) == 0
    assert capsys.readouterr().out == "Écrit 0.1.0, core 0.1.0\n"


def test_self_check_fails_without_core(no_core: None, capsys: pytest.CaptureFixture[str]) -> None:
    assert main(["--self-check"]) == 1
    assert capsys.readouterr().err == CORE_MISSING + "\n"


def test_start_fails_without_core(no_core: None) -> None:
    assert main([]) == 1


def test_check_reports_a_core_from_other_source(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(ecrit.selfcheck, "core_version", lambda: "9.9.9")

    problems = check()

    assert len(problems) == 1
    assert "0.1.0" in problems[0]
    assert "9.9.9" in problems[0]


def test_versions_are_equal_everywhere() -> None:
    cargo = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    project = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))

    assert cargo["workspace"]["package"]["version"] == project["project"]["version"]
    assert project["project"]["version"] == ecrit.__version__
