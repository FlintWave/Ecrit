# Design

- **The tools run in our own CI.** CodeQL and secret scanning cost extra for private repositories. `cargo-deny`, `gitleaks` and
  `zizmor` are open source, work without an account, and are fetched as fixed versions with their SHA-256.
- **Python packages** are few. `pip-audit` asks the public advisory database about them by name.
- **Stand-ins** are the owner's rule of 2026-12-24: nothing may pretend to work. The test finds `todo!`, `unimplemented!`,
  `NotImplementedError`, functions with an empty body, and tests that are switched off. It needs no list of exceptions today, and it says
  how to leave something out honestly.
- **Two findings of gitleaks** are made-up values in a test of the September prototype. They are named in `.gitleaks.toml` by commit and
  file, so that anything else in the history still counts.
