# SPDX-License-Identifier: GPL-3.0-or-later
import argparse
import re
import sys
from pathlib import Path

from ecrit import __version__
from ecrit.selfcheck import check, core_version


def _pages_or_file(text: str) -> int | Path:
    """A number is how many pages of the sample to show, and anything else is a script to open."""
    if not re.fullmatch("-?[0-9]+", text):
        return Path(text)
    if not 1 <= int(text) <= 2_000:
        raise argparse.ArgumentTypeError("the number of pages has to be from 1 to 2000")
    return int(text)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="ecrit")
    parser.add_argument("file", nargs="?", type=Path, metavar="FILE", help="the script to open")
    parser.add_argument(
        "--data-folder",
        type=Path,
        metavar="FOLDER",
        help="keep the changes, the settings and the log in this folder, and not where this "
        "account has them",
    )
    parser.add_argument("--self-check", action="store_true", help="check that the app is complete")
    parser.add_argument(
        "--typing-test",
        nargs="?",
        const=120,
        type=_pages_or_file,
        metavar="PAGES or FILE",
        help="try the window with a long sample script or a Fountain file of yours. Nothing is "
        "kept, and the file is not changed",
    )
    parser.add_argument(
        "--check-script",
        nargs="+",
        metavar="FILE",
        help="say whether Fountain files, or all in a folder, come back unchanged. Writes nothing",
    )
    args = parser.parse_args(argv)
    if args.file and (args.self_check or args.typing_test):
        parser.error("a script comes alone, or behind --typing-test")

    problems = check()
    if problems:
        for problem in problems:
            print(problem, file=sys.stderr)
        return 1
    if args.self_check:
        print(f"Écrit {__version__}, core {core_version()}")
    elif args.check_script:
        from ecrit import check_script

        return check_script.run(args.check_script)
    elif args.typing_test:
        from ecrit.app import typing_test

        return typing_test.run(args.typing_test, args.data_folder)
    elif args.file is None:
        parser.error("say which script to open, for example: ecrit script.fountain")
    else:
        from ecrit.app import start

        return start.run(args.file, args.data_folder)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
