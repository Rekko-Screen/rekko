# Contributing to Rekko

Thank you for your interest in Rekko! Bug reports, ideas, documentation fixes and code are all
welcome. This guide explains how to get set up and how to send a change.

By taking part in this project you agree to follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## Ways to contribute

- **Report a bug:** open an [issue](https://github.com/toscani-tenekeu/rekko/issues) with your
  Windows version, Rekko version, what you recorded (screen or window, audio settings, encoder),
  what you expected and what happened. Please attach `rekko.log`
  (Settings → Show log file, or `%LOCALAPPDATA%\Rekko\rekko.log`).
- **Suggest a feature:** open an issue describing the problem it solves. Check the
  [roadmap](README.md#roadmap-and-known-limitations) first.
- **Improve the docs:** typo fixes and clearer explanations are always welcome.
- **Write code:** pick an open issue or an item from the roadmap. For anything larger than a small
  fix, please open an issue first so we can agree on the approach before you spend time on it.

Security problems should **not** be reported in public issues. See [SECURITY.md](SECURITY.md).

## Development setup

Rekko is a Tauri v2 app (Rust backend, SolidJS + TypeScript UI) and is developed on Windows.
The full list of prerequisites (Rust 1.85+, Microsoft C++ Build Tools, WebView2, Node.js 20.19+ or
22.12+) is in the [README](README.md#prerequisites).

```powershell
git clone https://github.com/<your-username>/rekko.git
cd rekko
npm install
npm run tauri dev
```

## Making a change

1. Fork the repository and create a branch from `master`:

   ```powershell
   git checkout -b fix/short-description
   ```

2. Make your change. Keep each pull request focused on one thing.
3. Run the checks below and make sure they pass.
4. Commit with a clear message that says what changed and why, for example
   `Fix audio drift when the microphone starts late`.
5. Push your branch and open a pull request against `master`. Describe what changed, how you
   tested it (Windows version, GPU or CPU encoder), and link the related issue.

## Versions and releases

Rekko follows [Semantic Versioning](https://semver.org/). Pick the next number by the size of the
change:

- **Patch** (`0.5.0` → `0.5.1`): bug fixes and small tweaks, nothing new to learn.
- **Minor** (`0.5.1` → `0.6.0`): new features or options, or a visible change in how something works.
- **Major** (`0.6.0` → `1.0.0`): changes that break existing use, such as dropped options or file
  formats that older versions can't open.

A pull request that should ship sets the new version in `package.json`, `package-lock.json`,
`src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` and `src-tauri/tauri.conf.json`, and adds a
`## [X.Y.Z] - YYYY-MM-DD` section at the top of `CHANGELOG.md`. A change that doesn't need its own
release (docs, CI, tests) keeps the version as it is.

Releases are automatic. When a push to `master` carries a version that has no `vX.Y.Z` tag yet,
GitHub Actions builds the app, creates the tag and the release "Rekko X.Y.Z" with that version's
changelog section as notes, attaches `Rekko_X.Y.Z_x64_Setup.exe` (the installer) and `Rekko_X.Y.Z_x64_portable.zip`, and
marks it as the latest release. CI fails when the version numbers differ between files or the
changelog has no section for the current version.

## Checks before you open a pull request

```powershell
# from src-tauri/
cargo fmt
cargo clippy
cargo test

# from the repository root
npm test
npm run check
npm run tauri build
```

GitHub Actions runs the tests, the type check and a Windows build on every pull request.

Please also test your change by hand in `npm run tauri dev`, ideally with both a screen and a
window as the source, and with audio on.

## Code guidelines

- **Rust:** format with `cargo fmt` and keep `cargo clippy` clean. Windows-only code goes behind
  `#[cfg(windows)]`, like the existing modules. Explain *why* in comments for anything non-obvious,
  especially around Media Foundation, COM and threading.
- **TypeScript / SolidJS:** keep the code type-safe (`strict` is on) and match the existing style.
- **Tests:** add unit tests for pure logic where you can (see `src-tauri/src/overlay.rs`,
  `src-tauri/src/hotkey.rs`, `src/model.test.ts` and `src/shortcuts.test.ts`). Rules about which
  options can be used together belong in `src/model.ts`.
- **Vendored code:** changes to `src-tauri/vendor/windows-capture` must be marked with a
  `REKKO PATCH` comment and described in that folder's README.
- **Dependencies:** avoid adding new ones unless they are clearly needed, and say why in the pull
  request.

## License

By contributing, you agree that your contributions will be licensed under the
[GNU Affero General Public License v3.0 or later](LICENSE) (AGPL-3.0-or-later) that covers the project.
