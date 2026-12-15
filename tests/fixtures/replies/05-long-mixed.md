# Summary of changes

I refactored the config loader. It now validates every field. Errors carry the offending key!

## Files touched

- `src/config.rs` and `src/error.rs`
- tests/config_test.rs
- docs/README.md

```
$ cargo clippy
warning: unused variable
```

| file | lines |
|------|-------|
| src/config.rs | 120 |

Does that look right? Check [the guide](docs/guide.md) and https://example.org/a/b?c=d for background, then run `cargo fmt`.
