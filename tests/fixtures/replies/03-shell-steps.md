Here is how to deploy:

1. Build the binary with `cargo build --release`
2. Copy it to /usr/local/bin/sezit
3. Verify with `sezit doctor`

    cargo build --release
    ./target/release/sezit --version

~~~bash
echo "done"
~~~

That is everything. Look at `config` if it misbehaves, and edit ./config/sezit.toml.
