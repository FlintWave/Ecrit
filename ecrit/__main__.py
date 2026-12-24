# SPDX-License-Identifier: GPL-3.0-or-later
import argparse
import sys

from ecrit import __version__
from ecrit.selfcheck import check, core_version


def _pages(text: str) -> int:
    if not text.isdecimal() or not 1 <= int(text) <= 2_000:
        raise argparse.ArgumentTypeError("the number of pages has to be from 1 to 2000")
    return int(text)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="ecrit")
    parser.add_argument("--self-check", action="store_true", help="check that the app is complete")
    parser.add_argument(
        "--typing-test",
        nargs="?",
        const=120,
        type=_pages,
        metavar="PAGES",
        help="open a plain window with a long sample script to type in. Nothing is saved",
    )
    args = parser.parse_args(argv)

    problems = check()
    if problems:
        for problem in problems:
            print(problem, file=sys.stderr)
        return 1
    if args.self_check:
        print(f"Écrit {__version__}, core {core_version()}")
    elif args.typing_test:
        from ecrit.app import typing_test

        return typing_test.run(args.typing_test)
    else:
        print("Écrit has no window yet. See openspec/ROADMAP.md.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
