# SPDX-License-Identifier: GPL-3.0-or-later
"""The gate in `tools/backbone_gate.py` holds back what it should, and nothing else."""

import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))

from backbone_gate import STEPS, problems  # noqa: E402

PROOF = "`proof.py::test_it`"


@pytest.fixture
def project(tmp_path: Path):
    """Writes a small project and gives its folder."""

    def write(gate: str, *parts: tuple[str, str], steps: str = "- [ ] 1.7 Step 6: Map") -> Path:
        rows = "".join(
            f"| Part {n} | {state} | {proof} |\n" for n, (state, proof) in enumerate(parts)
        )
        table = f"| Part | State | Proof |\n|---|---|---|\n{rows}"
        (tmp_path / "BACKBONE.md").write_text(f"GATE: {gate}\n\n{table}\nALLOW fix/*\n", "utf-8")
        (tmp_path / "proof.py").write_text("def test_it():\n    assert True\n", "utf-8")
        (tmp_path / STEPS).parent.mkdir(parents=True, exist_ok=True)
        (tmp_path / STEPS).write_text(steps, "utf-8")
        return tmp_path

    return write


def test_this_project_is_in_order() -> None:
    assert problems(ROOT) == []


def test_a_feature_waits_while_a_part_is_missing(project) -> None:
    root = project("closed", ("connected", PROOF), ("missing", ""))

    assert "has to wait" in problems(root, "feat/story-map")[0]
    assert problems(root, "fix/a-fault") == []


def test_the_gate_cannot_be_opened_too_early(project) -> None:
    assert "is missing" in problems(project("open", ("connected", PROOF), ("missing", "")))[0]


@pytest.mark.parametrize("row", ["| A part | missing |", "| A part | **missing** | |", "| A | | |"])
def test_a_row_that_cannot_be_read_is_never_passed_over(project, row: str) -> None:
    root = project("open", ("connected", PROOF))
    page = root / "BACKBONE.md"
    page.write_text(page.read_text("utf-8").replace("\nALLOW", f"{row}\nALLOW"), "utf-8")

    assert problems(root)


def test_an_open_gate_lets_features_through(project) -> None:
    assert problems(project("open", ("connected", PROOF)), "feat/story-map") == []


@pytest.mark.parametrize("proof", ["", "It works.", "`proof.py::test_other`", "`gone.py::test_it`"])
def test_connected_needs_a_test_that_is_there(project, proof: str) -> None:
    assert problems(project("closed", ("connected", proof)))
    assert problems(project("closed", ("connected", f"{PROOF}, {proof}")))
    assert problems(project("closed", ("connected", f"{proof}, {PROOF}")))


def test_a_part_may_need_more_than_one_test(project) -> None:
    root = project("closed", ("connected", f"{PROOF}, `proof.py::test_more`"))
    assert len(problems(root)) == 1

    with (root / "proof.py").open("a", encoding="utf-8") as proof:
        proof.write("def test_more():\n    assert True\n")
    assert problems(root) == []


def test_no_later_step_is_done_while_the_gate_is_closed(project) -> None:
    root = project("closed", ("missing", ""), steps="- [x] 1.7 Step 6: Screens")

    assert "Step 6 claims to be done" in problems(root)[0]


@pytest.mark.parametrize("text", ["", "GATE: closed\n", "GATE: ajar\n| A | missing | |\n"])
def test_a_file_without_gate_or_table_is_no_gate(project, text: str) -> None:
    root = project("closed", ("missing", ""))
    (root / "BACKBONE.md").write_text(text, "utf-8")

    assert problems(root)
