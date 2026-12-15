Here is how to deploy:

1. Build the binary with `cargo build --release`
2. Copy it to /usr/local/bin/claudible
3. Verify with `claudible doctor`

    cargo build --release
    ./target/release/claudible --version

~~~bash
echo "done"
~~~

That is everything. Look at `config` if it misbehaves, and edit ./config/claudible.toml.
