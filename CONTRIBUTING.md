# Contributing

## Build and test

You need an Apple Silicon Mac and Rust 1.95 or newer (the minimum comes from dependency declarations and has not been tested on 1.95 itself; the crate declares `rust-version = "1.95"`). Install a current toolchain from https://rustup.rs: a distro or Homebrew `rustc` is often older.

```sh
cargo build
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

The first build downloads a prebuilt ONNX Runtime (via the `ort` crate), so it needs network access.

`cargo test` needs the git checkout: the packaged crate on crates.io does not include `tests/` (the tests are excluded from the package).

## The Mac app

`packaging/app.sh --install` builds the program as a Mac app, copies it to Applications and opens it. It uses no certificate, and its settings are the same files the command line uses. To put espeak-ng in the app as well (needs `cmake`):

```sh
packaging/espeak-ng.sh target/espeak-ng
ESPEAK_NG=target/espeak-ng/ship packaging/app.sh --install
```

`--dmg` makes the disk image people download. The top of `packaging/app.sh` says what it needs to sign the app.

## Ignored tests

A few tests need real external pieces and are marked `#[ignore]`, so `cargo test` and CI skip them:

- the real Kokoro model (set `CLAUDIBLE_TEST_MODEL_DIR` to a folder holding the model files; it defaults to `~/.claude/kokoro`. If you installed the model with `claudible kokoro install`, use `CLAUDIBLE_TEST_MODEL_DIR=~/.local/share/claudible/models`)
- the real `espeak-ng` binary (`brew install espeak-ng`)

Run them with:

```sh
cargo test -- --ignored
```

`grep -rn "#\[ignore" tests src` shows which they are and what each needs.

## Acceptance script

```sh
scripts/acceptance.sh
```

It uses scratch directories and a fake `say`, and never touches your real `~/.claude` or home directory. The script itself makes no network requests, but if `target/release/claudible` does not exist it runs `cargo build --release --locked`, which downloads ONNX Runtime at build time. If that binary already exists it is reused even when it is older than your source changes. The script prints which binary (path and modification time) it is testing; set `ACCEPTANCE_REBUILD=1` to force a fresh `cargo build --release --locked` first:

```sh
ACCEPTANCE_REBUILD=1 scripts/acceptance.sh
```

## Style

- `cargo fmt` and `cargo clippy -- -D warnings` must be clean.
- Errors carry what failed, why, and how to fix it (see `ClaudibleError`).
- Hooks must never print to Claude Code's UI; failures go to the log.
- Tests use temporary directories (`Paths::under`), never the real home. Nothing may resolve `~` itself: take the home from `Paths::home`. `tests/home_isolation.rs` guards this by pointing `HOME` at an empty directory and asserting it stays empty.
- No telemetry and no network access beyond the opt-in model download.

By contributing you agree your work is licensed under MIT OR Apache-2.0, like the project.

## Issues and pull requests

Use the [issue templates](.github/ISSUE_TEMPLATE) (bug report, feature request) and the [pull request template](.github/PULL_REQUEST_TEMPLATE.md). Report security problems privately, following [SECURITY.md](SECURITY.md). Everyone taking part is expected to follow the [code of conduct](CODE_OF_CONDUCT.md).
