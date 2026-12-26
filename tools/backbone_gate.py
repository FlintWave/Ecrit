# SPDX-License-Identifier: GPL-3.0-or-later
"""Refuses feature work until the parts of the app talk to each other. `BACKBONE.md` says which do.

python3 tools/backbone_gate.py [BRANCH]    exits with 1 and says why, or with 0
"""

import re
import sys
from fnmatch import fnmatchcase
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
STEPS = "openspec/changes/first-working-version/tasks.md"
# Steps 4 to 13 of the plan. What comes before them is the backbone itself, or was done already.
LATER = re.compile(r"^- \[x\] 1\.(?:[5-9]|1[0-4]) (.+?):", re.MULTILINE)


def problems(root: Path, branch: str = "") -> list[str]:
    """Everything that is wrong, in plain words. `branch` is the one that wants to be merged."""
    text = (root / "BACKBONE.md").read_text("utf-8")
    gate = re.findall(r"^GATE: (open|closed)$", text, re.MULTILINE)
    rows = re.findall(r"^\|.*", text, re.MULTILINE)[2:]  # The first two are the table's head.
    if len(gate) != 1 or not rows:
        return ["BACKBONE.md needs one line `GATE: open` or `GATE: closed`, and its table."]
    found = []
    for row in rows:
        cells = [cell.strip() for cell in row.strip().strip("|").split("|")]
        if len(cells) != 3:
            found.append(f"This row needs a part, a state and a proof: {row}")
            continue
        part, state, proof = cells
        if state == "connected":
            found += _missing_proof(root, part, proof)
        elif state != "missing":
            found.append(f"“{part}” has to be connected or missing, not {state}.")
        elif gate == ["open"]:
            found.append(f"The gate is open, but this is missing: {part}.")
    if gate == ["open"]:
        return found
    found += [
        f"{step} claims to be done while the gate is closed."
        for step in LATER.findall((root / STEPS).read_text("utf-8"))
    ]
    allowed = re.findall(r"^ALLOW (\S+)$", text, re.MULTILINE)
    if branch and not any(fnmatchcase(branch, pattern) for pattern in allowed):
        found.append(
            f"{branch} has to wait. The backbone comes first, and these may be merged now: "
            f"{', '.join(allowed)}."
        )
    return found


def _missing_proof(root: Path, part: str, proof: str) -> list[str]:
    """A part may need more than one test, with a comma between them. Each has to be there."""
    if re.fullmatch(r"`[^`]+::\w+`(, `[^`]+::\w+`)*", proof) is None:
        return [f"“{part}” is called connected without a test that proves it."]
    return [
        f"The proof of “{part}” is not there: `{file}::{test}`"
        for file, test in re.findall(r"`([^`]+)::(\w+)`", proof)
        if not (root / file).is_file() or f" {test}(" not in (root / file).read_text("utf-8")
    ]


if __name__ == "__main__":
    wrong = problems(ROOT, *sys.argv[1:2])
    print("\n".join(wrong) or "The backbone gate has nothing against this.")
    sys.exit(bool(wrong))
