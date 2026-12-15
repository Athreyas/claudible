## What and why

<!-- What does this change, and why? Link the issue if there is one. -->

## Tests run

- [ ] `cargo fmt --check`
- [ ] `cargo clippy --all-targets -- -D warnings`
- [ ] `cargo test`
- [ ] `scripts/acceptance.sh`

## Checklist

- [ ] Docs updated if behaviour changed (README, CHANGELOG, `docs/`)
- [ ] Tests use temporary directories (`Paths::under`), never the real home
- [ ] Hook-safety: the `speak` and `stop` hooks still always exit 0 and never print anything to Claude Code
- [ ] No new network access beyond the opt-in model download, and no telemetry
