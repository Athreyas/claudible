# Releasing sezit

Nothing here is automatic except what `.github/workflows/release.yml` does when a `v*` tag is pushed.

## Checklist

1. **Green main.** CI passes. Run `scripts/acceptance.sh` locally.
2. **Version bump.** Edit `version` in `Cargo.toml`, run `cargo build` so `Cargo.lock` updates, move the `Unreleased` heading in `CHANGELOG.md` to the version and date, commit.
3. **Dry-run the crate.** `cargo publish --dry-run` (builds the packaged crate; uploads nothing). `cargo package --list` shows what ships (`tests/` and `docs/` are excluded).
4. **Tag.** `git tag -a v<version> -m "sezit <version>" && git push origin v<version>` (e.g. `v0.2.0`, or `v0.3.0-rc.1` for a release candidate). The tag must equal the `Cargo.toml` version prefixed with `v`, or the workflow fails early. Tags containing a `-` are marked as GitHub pre-releases by the workflow.
5. **Wait for the Release workflow.** It builds `aarch64-apple-darwin`, signs and notarizes if secrets are set, and creates a GitHub Release with `sezit-<version>-aarch64-apple-darwin.tar.gz` and its `.sha256`. With all six secrets it also adds the Mac app, `Sezit-<version>.dmg`, and espeak-ng's source.
6. **Update the formula** (see below) and push it to the tap. Skip this for release candidates, and until the tap exists.
7. **Publish to crates.io** (see below).
8. **Smoke test** (see below).

## Release workflow and signing

The workflow runs on `macos-15` (Apple Silicon). It works with no secrets: the release is then **unsigned** and says so in the job log. Brew-installed binaries are not quarantined by Gatekeeper, and `cargo install` builds locally, so unsigned releases work for those routes. Signing matters for tarballs downloaded in a browser.

To enable signing and notarization:

1. Enrol in the Apple Developer Program and create a **Developer ID Application** certificate. Export it from Keychain Access as a `.p12` with a password.
2. Create an app-specific password at appleid.apple.com for notarization.
3. Add these repository secrets (Settings, Secrets and variables, Actions). Never commit values.

| Secret | Value |
|---|---|
| `APPLE_CERTIFICATE_P12_BASE64` | `base64 -i certificate.p12` output |
| `APPLE_CERTIFICATE_PASSWORD` | the password set when exporting the `.p12` |
| `APPLE_SIGNING_IDENTITY` | e.g. `Developer ID Application: Your Name (TEAMID)` |
| `APPLE_ID` | the Apple ID email used for notarization |
| `APPLE_TEAM_ID` | the 10-character team ID |
| `APPLE_APP_SPECIFIC_PASSWORD` | the app-specific password from step 2 |

Signing runs when the first three are set (`codesign --force --options runtime --timestamp`). Notarization (`xcrun notarytool submit --wait`) additionally needs the last three.

The Mac app needs all six secrets, because Gatekeeper stops an app that isn't notarized. The workflow builds it with `packaging/app.sh`, notarizes the disk image and staples the ticket to it. Its identifier is `APP_ID` at the top of the workflow. Settle that before the first signed release, since macOS treats another identifier as another app.

Notes:

- **A raw command-line binary cannot be stapled.** The notarization ticket lives on Apple's servers and Gatekeeper fetches it online on first launch, so a notarized download works only with a network connection at first run.
- The workflow notarizes the signed binary, but the tarball is created from that same binary, so the shipped file is the notarized one.
- This signing and notarization path has **not been exercised yet**. Do a first release with the secrets and check the log, and check `spctl --assess --type execute -v sezit` and `codesign -dv sezit` on a downloaded copy.

### Action pinning

Third-party actions are pinned to full commit SHAs with the release tag in a trailing comment (`actions/checkout` v7.0.1, `actions/cache` v6.1.0, pinned 2026-12-14). Dependabot's `github-actions` updates keep the SHA and comment in step.

## Homebrew tap

The tap repository does not exist yet, and **release candidates are not advertised on Homebrew**: skip this section for them and do not mention `brew install` in their release notes (the workflow's release-candidate notes point to `cargo install` instead). The workflow's notes for a final tag say `cargo install sezit`; mention Homebrew there only once the tap exists.

The formula template is `packaging/homebrew-sezit/Formula/sezit.rb`, with placeholder version and sha256.

1. Once, create the GitHub repository `Athreyas/homebrew-sezit` (so users type `brew install Athreyas/sezit/sezit`), and copy the `Formula/` directory into it.
2. For each release, take the hash from the release asset `sezit-<version>-aarch64-apple-darwin.tar.gz.sha256`, then:

   ```sh
   scripts/update-formula.sh 0.2.0 <sha256>
   ```

   The script rewrites the `version`, `url` and `sha256` lines in place, offline, and is safe to run twice.
3. Copy the updated formula into the tap repository, commit and push.
4. Test: `brew install --build-from-source ./Formula/sezit.rb` is not meaningful (the formula installs a prebuilt binary); use `brew install Athreyas/sezit/sezit` then `brew test sezit` and `brew audit --strict sezit`.

## crates.io

1. Create an API token at crates.io (Account Settings, API Tokens) scoped to publishing `sezit`. Log in with `cargo login` (the token is stored outside the repo).
2. `cargo publish --dry-run`, then `cargo publish`. A pre-release version such as `0.3.0-rc.1` is not picked by a plain `cargo install sezit`; users need `--version 0.3.0-rc.1`. Publishing cannot be undone (a version can only be yanked).
3. The crate builds on the user's machine; `ort` downloads a prebuilt ONNX Runtime at build time, so installs need network access.
4. `rust-version` in `Cargo.toml` was taken from the highest `rust-version` declared by the dependencies; it has not been tested on 1.95 itself. Re-check it when dependencies change.

## Post-release smoke test

On a clean Apple Silicon Mac (or a fresh user account):

1. For a final release: `cargo install sezit` (and separately `brew install Athreyas/sezit/sezit`, once the tap exists). For a release candidate: `cargo install sezit --version <version>` only.
2. `sezit --version` shows the new version.
3. `sezit setup`, choose the system voice. Run a Claude Code session: the reply is spoken, code is skipped.
4. `sezit doctor` exits 0. `sezit mute` and the menu bar agree.
5. Optional: `sezit kokoro install`, switch the engine, check the voice and the fallback.
6. `sezit uninstall`, then diff `~/.claude/settings.json` against your backup (the backup holds the settings as of the first install, so expect differences if you changed settings since).
7. Download the tarball in a browser, extract, run `./sezit --version` to see Gatekeeper behaviour.
