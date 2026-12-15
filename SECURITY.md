# Security policy

## Supported versions

claudible is a one-person project. Only the latest release (currently the release candidate `0.1.0-rc.3`) receives security fixes.

## Reporting a vulnerability

Please report vulnerabilities privately, not in a public issue. Use GitHub's private vulnerability reporting: on the repository page open **Security**, then **Report a vulnerability** (or go to <https://github.com/Athreyas/claudible/security/advisories/new>). Only the maintainer can see the report.

Please include what you found, the claudible version (`claudible --version`), your macOS version, and steps to reproduce.

Response times are best-effort: this is maintained by one person in their spare time. I aim to acknowledge a report within about a week and to tell you what I plan to do soon after, but I cannot promise a fixed schedule.

## What matters for this project

- **Hook payloads are untrusted input.** `claudible speak` and `claudible stop` read JSON from Claude Code on stdin, including a transcript path and reply text. Anything that lets that input run code, write outside claudible's own files, or crash a hook loudly is in scope. Hooks must always exit 0 and print nothing.
- **Edits to `~/.claude/settings.json`.** `setup` and `uninstall` modify this file. Bugs that corrupt it, drop other hooks, or lose the backup (`settings.json.claudible-bak`) are in scope.
- **Model download integrity.** The optional Kokoro download (from github.com) is checked against SHA-256 hashes pinned in the program. Ways to bypass or weaken that check are in scope.
- **Transcript archive.** When enabled (off by default), Markdown transcripts may contain code and secrets from your conversations. They are written with mode 0600 in 0700 folders and are never uploaded or deleted by claudible. Permission or path-handling bugs there are in scope; the content being sensitive is expected.
- **Build time.** Building from source makes the `ort` crate download a prebuilt ONNX Runtime from cdn.pyke.io. Issues in third-party dependencies are best reported upstream.
