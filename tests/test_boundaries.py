# SPDX-License-Identifier: GPL-3.0-or-later
import ast
import json
import re
import subprocess
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CRATES = ROOT / "crates"
THIRD_PARTY = CRATES / "THIRD-PARTY.txt"
NETWORK_CRATES = {"tokio", "hyper", "reqwest", "ureq", "socket2", "mio", "rustls", "openssl"}
DISK_CRATES = {"rusqlite", "libsqlite3-sys", "zstd", "tempfile"}
# What a crate of ours may not reach through the standard library.
NETWORK_CODE = r"\bstd::(os::\w+::)?net\b|\b(TcpStream|TcpListener|UdpSocket|UnixStream)\b"
DISK_CODE = r"\bstd::(fs|process|env)\b|\b(File|OpenOptions)::"
# The licenses that fit a program under GPL-3.0-or-later. Of a choice, one is enough.
GOOD_LICENSES = {"MIT", "BSD-3-Clause", "BSD-2-Clause", "Zlib"}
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


def cargo_metadata(*more: str) -> dict:
    result = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--offline", "--locked", *more],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
        encoding="utf-8",
    )
    return json.loads(result.stdout)


def reached_from(metadata: dict, start: str, built_in: bool = False) -> list[dict]:
    """Every package that a crate needs. With built_in only those that end up in the program."""
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}

    def is_macro(key: str) -> bool:
        return any("proc-macro" in target["kind"] for target in packages[key]["targets"])

    pending = [key for key, package in packages.items() if package["name"] == start]
    assert len(pending) == 1
    reached: set[str] = set()
    while pending:
        key = pending.pop()
        if key in reached or (built_in and is_macro(key)):
            continue
        reached.add(key)
        for dependency in nodes[key]["deps"]:
            is_normal = any(kind["kind"] is None for kind in dependency["dep_kinds"])
            if is_normal or not built_in:
                pending.append(dependency["pkg"])
    return [packages[key] for key in reached]


def code_that_matches(crate: str, pattern: str) -> list[str]:
    files = sorted((CRATES / crate / "src").rglob("*.rs"))
    assert files
    found = []
    for path in files:
        # `use std::{fs, io}` says the same as `use std::fs`.
        text = re.sub(r"\bstd::\{([^;]*)\}", spell_out, path.read_text(encoding="utf-8"))
        lines = (line.split("//")[0] for line in text.splitlines())
        found += [f"{path.name}: {line.strip()}" for line in lines if re.search(pattern, line)]
    return found


def spell_out(group: re.Match) -> str:
    return " ".join(f"std::{name.strip()}" for name in re.split(r"[,{}]", group[1]))


def test_core_depends_on_no_python_network_or_disk_crate() -> None:
    reached = {package["name"] for package in reached_from(cargo_metadata(), "ecrit-core")}

    assert reached.isdisjoint({"pyo3"} | NETWORK_CRATES | DISK_CRATES)
    assert not code_that_matches("ecrit-core", f"{NETWORK_CODE}|{DISK_CODE}")


def test_store_may_use_the_disk_but_no_python_and_no_network() -> None:
    reached = {package["name"] for package in reached_from(cargo_metadata(), "ecrit-store")}

    assert "rusqlite" in reached
    assert reached.isdisjoint({"pyo3"} | NETWORK_CRATES)
    assert not code_that_matches("ecrit-store", NETWORK_CODE)
    assert code_that_matches("ecrit-store", DISK_CODE)


def test_code_is_found_in_every_form() -> None:
    for line in ("use std::net::TcpStream;", "use std::{\n    io,\n    net::{self, IpAddr},\n};"):
        assert re.search(NETWORK_CODE, re.sub(r"\bstd::\{([^;]*)\}", spell_out, line)), line
    assert re.search(DISK_CODE, re.sub(r"\bstd::\{([^;]*)\}", spell_out, "use std::{fmt, fs};"))
    assert not re.search(NETWORK_CODE, "use std::io; let network = internet::of(planet);")


def test_everything_built_in_has_its_license_in_the_package() -> None:
    notices = THIRD_PARTY.read_text(encoding="utf-8")
    named = set(re.findall(r"^(\S+) (\d\S*) \((.+)\)$", notices, re.MULTILINE))
    wanted = set()
    for system in (
        "x86_64-unknown-linux-gnu",
        "aarch64-apple-darwin",
        "x86_64-pc-windows-msvc",
    ):
        metadata = cargo_metadata("--filter-platform", system)
        for crate in ("ecrit-py", "ecrit-store"):
            packages = reached_from(metadata, crate, built_in=True)
            wanted |= {(p["name"], p["version"]) for p in packages if p["source"]}

    assert {(name, version) for name, version, _ in named} == wanted
    for name, _, license in named:
        assert set(license.split(" AND ")) <= GOOD_LICENSES, name

    project = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))["project"]
    assert THIRD_PARTY.relative_to(ROOT).as_posix() in project["license-files"]
    for _, _, license in named:
        assert set(license.split(" AND ")) <= set(project["license"].split(" AND "))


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
