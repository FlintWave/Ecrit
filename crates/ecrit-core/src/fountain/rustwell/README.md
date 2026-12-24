# rustwell, corrected

The scanner and the parser of [rustwell](https://github.com/frblo/rustwell) 0.4.0 by Fredrik Blomqvist and Emil
Hultcrantz, under the MIT license in `LICENSE`. Taken from the package on crates.io (SHA-256
`584e40225d4749e568c0bb8a4db0cf67afcf8541db42b91ce666c398168cc4e7`, commit `05df5b3410ed004a4be5aa27f16155f59571ef9e`).
The package has no license file, so `LICENSE` comes from that commit.

To compare with a later version: `parser.rs`, `parser/scanner.rs` and `screenplay.rs` stand here as in its `src` folder.
Each correction below has a test in `crates/ecrit-core/tests/fountain_read.rs`, and its own tests for these files run with
ours.

## Left out

- Reading bold, italic and underline, and everything that makes PDF or HTML. `rich_string.rs` stands in for the first and
  keeps the text as it is written, so a tab stays a tab.
- `range.rs` stands in for `core::range::Range`, which needs Rust 1.96.
