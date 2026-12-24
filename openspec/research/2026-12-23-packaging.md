# Research: packaging and platforms

Gathered 2026-12-23 from documents and source code. Nothing was built or run, and no second reviewer has checked it yet. Paths under `/tmp` were temporary.

## Summary
- **First Linux release:** ship our own `.flatpak` bundle plus an AppImage. Drop deb and rpm.
- **Flathub is a later step.** Its rules ban AI-generated or AI-assisted manifests, require disclosure of AI-written code, and let reviewers reject on that basis.
- **File access:** give the Flatpak the Documents folder, and use the folder chooser for everything else. A chosen folder supports creating, renaming and safe replacing of files. It does not support `flock` or SQLite WAL, and it does not report outside changes. The app must check files itself.
- **Git:** build in `git2`. `gix` still cannot push.
- **Version pin:** Qt/PySide 6.11.3 everywhere. Flathub's PySide base has no 6.12.
- **Current release workflow:** it needs replacing. It never builds the Rust core, its Apple Silicon runner was retired on 2 November, and its "x86_64" Mac build runs on an ARM machine.
- **macOS and Windows:** keep PyInstaller. Apple signing costs $99 a year. Windows signing is free through the Microsoft Store or about $10 a month outside it.
- **Core must always be present:** make the Rust core part of the normal Python build, remove the silent fallback, and run a self-check on every finished package.

Nothing was built or run for this report. Portal results come from source code and files the earlier agent left behind.

## Findings

**Current state**

1. **No build or CI job includes the Rust core.**
   - Neither workflow mentions maturin, cargo or rust.
   - `ecrit/stores/app_state.py:14-16` hides the missing import, and `tests/test_comic_fountain.py:6` skips its tests.
   - There are no Rust tests. The only crate is a `cdylib` with PyO3's `extension-module` feature (`src-tauri/Cargo.toml:9,12`), which PyO3 says stops `cargo test` linking (https://github.com/PyO3/pyo3/blob/main/guide/src/faq.md).
   - *Design:* split the crate and make a missing core a hard failure.

2. **The Mac and Linux runners in `release.yml:30-39` are out of date.**
   - `macos-14` retired on 2 Nov 2026 (https://github.blog/changelog/2026-10-01-github-actions-macos-14-runner-image-retirement).
   - `macos-15` is ARM; Intel is `macos-15-intel` (https://docs.github.com/en/actions/reference/runners/github-hosted-runners). GitHub ends Intel support after macOS 15 retires in fall 2027.
   - `ubuntu-22.04` ends on 17 April 2027, with planned failures from 23 March (https://github.com/actions/runner-images/issues/14254).

3. **PyO3 0.24.2 supports Python up to 3.13.** That limit is in its `pyo3-ffi/build.rs`; 0.30.1 goes to 3.15. The freedesktop 26.08 runtime has Python 3.14 and this machine has 3.15.
   - *Design:* move to 0.30 with a stable-ABI (`abi3`) build.

**Flathub and the Flatpak base**

4. **AI rules** (https://docs.flathub.org/docs/for-app-authors/requirements).
   - "Flathub manifests must not contain AI-generated or AI-assisted content."
   - AI-written app code must be disclosed by part and extent.
   - AI tools may not open the submission or write its replies.
   - The May ban was softened to this in September (https://www.gamingonlinux.com/2026/10/flathub-walked-back-their-generative-ai-ban-replaced-with-a-disclosure-policy/).
   - *Design:* any manifest we write is for our own bundle only.

5. **Other Flathub rules** (same page):
   - build from source, with no network during the build
   - the latest runtime at submission
   - a real development history
   - an app ID on a domain the project controls
   - an ID that does not end in `.app`, so `com.ecrit.app` (`release.yml:151`) would not qualify

6. **`io.qt.PySide.BaseApp` has branches 6.7 to 6.11** (GitHub branch list and `flatpak remote-info`, today).

   | Branch | PySide | Runtime | Python |
   |---|---|---|---|
   | 6.10 | 6.10.3 | KDE 6.10 | 3.13 |
   | 6.11 | 6.11.3 | KDE 6.11 | 3.13 |
   | 6.12 | none | KDE 6.12 exists | probably 3.14 |

   I did not check exact versions for 6.7 to 6.9. PyPI is already at 6.12.1. "Latest runtime" and "no 6.12 base" conflict, so ask reviewers at the time.

7. **Runtime updates have broken PySide apps repeatedly.** The KDE runtime's Qt moved ahead of the base app several times in 2026 (https://github.com/flathub/io.qt.PySide.BaseApp/issues/44, open).
   - *Design:* in our own bundle, consider shipping the PySide6_Essentials wheel on the freedesktop runtime, so Qt and PySide always match.

8. **Offline builds are routine.** `flatpak-cargo-generator` turns `Cargo.lock` into sources, and `flatpak-pip-generator` does the same for pip (https://github.com/flatpak/flatpak-builder-tools). `setuptools-rust` 1.14.0 is a pure-Python wheel, so it avoids building maturin inside the sandbox.

9. **Expected size: about 100-125 MB to download and 300-360 MB installed.** That is the range of three Flathub PySide apps (ProtonUp-Qt, Tor Browser Launcher, QCanvas). The shared KDE 6.11 runtime adds 413 MB download and 1.1 GB installed if missing. This is an estimate for us.

**Sandbox and the project folder**

10. **Ordinary file work succeeds through a chosen folder.**
    - The earlier agent's `portal-proj` files show create, `fsync` then rename, subfolders, hard links, symlinks, 2,000 small files and a 160,000-byte append log. Its printed results were not saved, so I inferred this from the files left behind.
    - The source agrees: `xdp_fuse_rename`, `xdp_fuse_fsync` and `xdp_fuse_fsyncdir` in `document-portal-fuse.c`.

11. **Locks are broken in every released portal version I checked, including 1.22.2 (16 Dec 2026).**
    - `flock` returns "not implemented" (1.22.2 source, line 3427; https://github.com/flatpak/xdg-desktop-portal/issues/1951).
    - Other locks do not conflict between programs. The fix was merged on 30 October but is not in a release (https://github.com/flatpak/xdg-desktop-portal/pull/2152).
    - SQLite WAL failed in the saved output: empty `-wal` and `-shm` files, unlike the native run. The broken lock query is my likely explanation.
    - Qt's `QLockFile` and Rust's `File::lock` both use `flock`.
    - *Design:* put no locks or SQLite in the project folder.

12. **Changes made by other programs are not announced.** The earlier agent's `watch.out` shows two outside changes with no inotify event, while a file check saw both. Upstream issue open since 2021: https://github.com/flatpak/xdg-desktop-portal/issues/567.
    - *Design:* check file details on a timer, on window focus and before every save.

13. **Access to a chosen folder is meant to persist, but can be lost.**
    - The chooser registers it as persistent (`xdp-documents.c`, `get_document_add_flags`), and Qt's dialog asks for a folder correctly.
    - The grant is tied to the folder's path and identity (`xdp_domain_get_doc_dir`), so renaming or moving it breaks access.
    - Loss after reboot was fixed only in 1.21.2 (NEWS, #1950). Debian 13 has 1.20.3 and Ubuntu 24.04 has 1.18.4.
    - *Design:* a calm "Choose this project's folder again" screen. Store the real path for display.

14. **Double-clicking a script grants only that file, not its neighbours** (https://github.com/flatpak/xdg-desktop-portal/issues/463, open). Side files would be invisible.

15. **Home access passes the linter but is a reviewer's decision.**
    - The rules say permissions must be "an absolute minimum" and that portals are mandatory where they fit.
    - Precedents: STARC (screenwriting), Manuskript and Obsidian have `home`; Zettlr has only `xdg-documents`.
    - The portal returns the real path when the app already has access (`document-portal.c:1196`).
    - *Design:* use `xdg-documents`, and keep the code safe for portal-only use in case a reviewer removes it.

**Git and companion apps**

16. **Git without an install.**
    - The KDE 6.10 and 6.11 runtimes contain no `git`, so today's subprocess calls (`remote_sync.py:94`, `app_state.py:192`) would fail there.
    - `gix` 0.91 can commit and fetch but lists push as not done (https://github.com/GitoxideLabs/gitoxide/blob/main/crate-status.md).
    - `git2` is MIT/Apache. libgit2 is GPLv2 with permission to link into any program (https://github.com/libgit2/libgit2/blob/main/COPYING). Both fit GPL-3.0.
    - `git2` 0.22 with libgit2 2.0 is three days old. Start on 0.21 with libgit2 1.9.x.

17. **The local speech service needs `--share=network`, or a shared Unix socket.**
    - Flatpak has no "this computer only" network option, and network access also exposes the host's abstract sockets (https://docs.flatpak.org/en/latest/sandbox-permissions.html).
    - The companion app already uses `127.0.0.1:8880`.
    - *Design:* leave network out of version one and add it when voice or sync ships.

18. **Running a host dictation command from the sandbox means a full escape from it** (`--talk-name=org.freedesktop.Flatpak`; the linter warns and points to the inclusion policy).
    - *Design:* don't request it. Tools such as Voxtype type at the cursor from their own hotkey, so ordinary text input is enough.

**AppImage, deb and rpm**

19. **Baseline is glibc 2.34** (PySide6 x86_64 wheel tag; ARM needs 2.39). PyInstaller says to build on the oldest system you support.
    - *Design:* build in an Ubuntu 22.04 container (glibc 2.35), which outlives the runner's retirement.

20. **Display and input support** (from the 6.12.1 wheel).
    - It has Wayland, X11, IBus, compose and Wayland text-input code, but no fcitx plugin. The KDE runtime does include fcitx5.
    - X11 needs `libxcb-cursor.so.0`, which the wheel lacks and `release.yml` never installs.

21. **AppImage tooling.**
    - The current runtime is static and no longer needs libfuse2.
    - `appimagetool -u` embeds update information, but the app does not update itself.
    - Briefcase "strongly discourages" AppImage.
    - The workflow downloads an unpinned "continuous" tool; pin it by checksum.
    - Clear `LD_LIBRARY_PATH` before starting other programs.

22. **Drop deb and rpm.** They repackage the same bundle into `/opt` with no update source, and double the install testing.

**macOS and Windows**

23. **Tools.**

    | Tool | Assessment |
    |---|---|
    | PyInstaller 6.22.3 | Already used; licence exception covers us. Recommended |
    | Briefcase 0.4.8 | Alternative worth testing for Mac signing |
    | pyside6-deploy | Wraps Nuitka |
    | Nuitka 4.4.4 | AGPL with a runtime exception; compiles everything |
    | cx_Freeze 8.8.0 | Viable, no clear gain |

    Replace `--collect-all PySide6` and the full `PySide6` package with `PySide6_Essentials`. The code imports only Core, Gui, Widgets, PrintSupport and Svg.

24. **Signing.**
    - **Apple:** $99 a year. Without notarisation, users must go through System Settings (https://developer.apple.com/news/?id=saqachfa). Fee waivers exclude individuals.
    - **Windows:** a Store MSIX is signed free, and registration is free. Azure signing is about $9.99 a month, for individuals in the US and Canada only, and new files can still trigger warnings (https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options).
    - **SignPath Foundation:** free for open source, but it becomes the named publisher.

25. **Wheel 6.11.3 needs macOS 13; 6.12.1 needs macOS 14.** Rust's file sync uses `F_FULLFSYNC` on Mac, a reason to do all saves in Rust.

## Proposal

**Layout**
```
Cargo.toml            workspace
crates/ecrit-core/    plain Rust: no Python, Qt or network
crates/ecrit-py/      thin PyO3 binding, abi3, module ecrit._core
ecrit/                Python app (stays where it is)
pyproject.toml        setuptools + setuptools-rust builds ecrit._core
packaging/            flatpak (own bundle), appimage, macos, windows
```
`pip install .` then always builds the core. Git with networking goes in its own crate later.

**Commands**
```
cargo fetch --locked
cargo test --offline --locked -p ecrit-core
pip install -e ".[dev]"
QT_QPA_PLATFORM=offscreen python -m pytest
python -m ecrit --self-check    # new: prints core version, fails if missing
```

**CI**
1. Fetch dependencies with the network on.
2. Build the core and wheel. Fail if `ecrit._core` is absent.
3. Linux: run all tests in a container with `--network none`. macOS and Windows: use `pytest-socket`. That blocks Python sockets only, so also ban network crates from the core with `cargo-deny`.
4. Allow no skipped core tests.
5. Package on Linux x86_64, `macos-15`, `macos-15-intel` and Windows.
6. Run `--self-check` on the finished package, not the source tree.
7. Sign only on release tags.

**CI can cover:** builds, tests, save behaviour on each system's own disk format, silent install and removal, signature and notarisation checks.
**CI cannot cover:** first-open warnings as a user sees them, trackpad feel, accents and Asian input, VoiceOver or Narrator, mixed-resolution screens, iCloud or OneDrive folders.

**Own Flatpak bundle:** KDE 6.11 with the PySide 6.11 base; Wayland, fallback X11, graphics and `xdg-documents`; no network. A bundle alone gets no updates, so host a signed repository later.

**Order:** core build and CI, then Flatpak bundle and AppImage, then signed macOS, then Windows, then Flathub if wanted.

## Questions only the owner can answer
1. Do you control `flintwave.org`? The app ID is effectively permanent.
2. Do you want Flathub, knowing you must write the manifest and submission yourself, disclose the AI-written code, and might be refused?
3. Will you pay Apple's $99 a year, and open a Microsoft account? In whose name? This would be an exception to your "no outside accounts" rule.
4. Should Intel Macs be supported?
5. Can you borrow or buy a Mac and a Windows PC, or recruit testers?
6. Which dictation program do you mean? I found no name in either repo.

## Unconfirmed
- Reopening a chosen folder after a reboot or rename (source reading only).
- libgit2 or `gix` working inside a portal folder.
- The `setuptools-rust` layout, the trimmed package size, and AppImage input methods.
- Sandbox-to-host speech calls. The companion's notes record only host-to-Flatpak tests.
- Whether Flathub would accept `xdg-documents` or the 6.11 runtime for this app.
- Whether Homebrew carried out its planned 1 September 2026 removal of unsigned Mac apps.

Downloaded sources: `/tmp/claude-1000/s/298517898425/scratchpad/packaging-docs/web` (temporary).
