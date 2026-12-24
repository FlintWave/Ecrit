# SPDX-License-Identifier: GPL-3.0-or-later
import argparse
import sys

from ecrit import __version__
from ecrit.selfcheck import check, core_version


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="ecrit")
    parser.add_argument("--self-check", action="store_true", help="check that the app is complete")
    args = parser.parse_args(argv)

    problems = check()
    if problems:
        for problem in problems:
            print(problem, file=sys.stderr)
        return 1
    if args.self_check:
        print(f"Écrit {__version__}, core {core_version()}")
    else:
        print("Écrit has no window yet. See openspec/ROADMAP.md.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
