# Fix for the retry loop

I found the bug in `src/retry.rs:42`. The loop never resets the counter, so after three failures it spins forever.

```rust
let mut attempts = 0;
while attempts < 3 {
    attempts += 1;
}
```

Run the tests with `cargo test retry` to confirm. You can also check ~/projects/demo/src/lib.rs for the same pattern.

- Reset the counter in `reset()`
- Add a regression test under tests/retry.rs
- Update the changelog

$ cargo test
