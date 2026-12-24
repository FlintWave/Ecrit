# SPDX-License-Identifier: GPL-3.0-or-later
import ast
import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FORBIDDEN_CRATES = {"pyo3", "rusqlite", "tokio", "hyper", "reqwest", "ureq", "socket2", "mio"}
FORBIDDEN_MODULES = (
    "socket",
    "ssl",
    "http",
    "urllib",
    "requests",
    "PySide6.QtNetwork",
    "PySide6.QtWebEngineCore",
)


def imported_modules(source: str) -> set[str]:
    names: set[str] = set()
    for node in ast.walk(ast.parse(source)):
        if isinstance(node, ast.Import):
            names.update(alias.name for alias in node.names)
        elif isinstance(node, ast.ImportFrom) and node.level == 0:
            names.add(str(node.module))
            names.update(f"{node.module}.{alias.name}" for alias in node.names)
    return names


def is_forbidden(module: str) -> bool:
    return any(module == bad or module.startswith(f"{bad}.") for bad in FORBIDDEN_MODULES)


def test_core_depends_on_no_python_network_or_disk_crate() -> None:
    result = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--offline", "--locked"],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    )
    metadata = json.loads(result.stdout)
    package_names = {package["id"]: package["name"] for package in metadata["packages"]}
    dependencies = {node["id"]: node["dependencies"] for node in metadata["resolve"]["nodes"]}

    pending = [key for key, name in package_names.items() if name == "ecrit-core"]
    assert len(pending) == 1
    reached: set[str] = set()
    while pending:
        package_id = pending.pop()
        if package_id not in reached:
            reached.add(package_id)
            pending.extend(dependencies[package_id])

    assert {package_names[key] for key in reached}.isdisjoint(FORBIDDEN_CRATES)


def test_python_code_imports_no_network_module() -> None:
    files = sorted((ROOT / "ecrit").rglob("*.py"))
    assert files

    found = [
        f"{path.relative_to(ROOT)} imports {module}"
        for path in files
        for module in sorted(imported_modules(path.read_text(encoding="utf-8")))
        if is_forbidden(module)
    ]

    assert not found, "\n".join(found)


def test_collector_sees_every_import_form() -> None:
    source = "import socket\nfrom urllib import request\nfrom PySide6 import QtNetwork\n"

    found = {module for module in imported_modules(source) if is_forbidden(module)}

    assert {"socket", "urllib.request", "PySide6.QtNetwork"} <= found
