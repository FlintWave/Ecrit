# SPDX-License-Identifier: GPL-3.0-or-later
"""Settings that have to be in place before Qt or the page is loaded."""

import importlib.machinery
import importlib.util
import json
import os
import subprocess
import sys
from pathlib import Path
from types import ModuleType

import pytest

# A test must never open a window on somebody's desktop. The screen that Qt pretends to have without
# one is smaller than the window. A path from here has no colon, which would end it for Qt.
SCREEN = os.path.relpath(Path(__file__).with_name("screen.json"))
os.environ["QT_QPA_PLATFORM"] = f"offscreen:configfile={SCREEN}"
# A change to the page that did not come from the core is an error here.
os.environ["ECRIT_STRICT"] = "1"
# Without a window, Qt on Windows does not ask the system for fonts. It only reads this folder, and
# the one it looks for by itself is not part of PySide. Without any font, no letter has a size.
if sys.platform == "win32":
    fonts = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Fonts"
    os.environ.setdefault("QT_QPA_FONTDIR", str(fonts))


@pytest.fixture(scope="session")
def core_for_tests() -> ModuleType:
    """The same module, built with methods that make it panic and that have the disk hang. The
    normal build does not have them."""
    from ecrit._core import is_debug_build

    command = ["cargo", "rustc", "--offline", "--locked", "--package", "ecrit-py", "--lib"]
    command += ["--features", "test-panic,test-disk"]
    command += ["--message-format", "json-render-diagnostics"]
    if not is_debug_build():
        command.append("--release")
    if sys.platform == "darwin":
        command += ["--", "-C", "link-arg=-undefined", "-C", "link-arg=dynamic_lookup"]
    environment = os.environ | {"PYO3_BUILD_EXTENSION_MODULE": "1", "PYO3_PYTHON": sys.executable}
    root = Path(__file__).resolve().parent.parent
    built = subprocess.run(
        command, cwd=root, env=environment, check=True, stdout=subprocess.PIPE, text=True
    )
    files = [
        file
        for line in built.stdout.splitlines()
        if (message := json.loads(line)).get("target", {}).get("name") == "_core"
        for file in message.get("filenames", [])
        if file.endswith((".so", ".dylib", ".dll"))
    ]
    assert len(files) == 1
    loader = importlib.machinery.ExtensionFileLoader("_core", files[0])
    spec = importlib.util.spec_from_file_location("_core", files[0], loader=loader)
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    loader.exec_module(module)
    return module
