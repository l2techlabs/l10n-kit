# Fuzzing

[cargo-fuzz](https://rust-fuzz.github.io/book/cargo-fuzz.html) targets for input L10nKit does not control:

| Target | What it feeds random bytes to |
| --- | --- |
| `import` | Every import format (`.xcstrings`, Android/Compose XML, ARB, JSON, i18next, CSV/XLSX), then exports the result to every platform |
| `change_file` | The change-file parser (files from other devices arrive through a shared folder) |

```bash
rustup toolchain install nightly
cargo install cargo-fuzz
cd fuzz
cargo +nightly fuzz run import -- -max_total_time=60
```

The [Fuzz workflow](../.github/workflows/fuzz.yml) runs both targets weekly and on demand. The property-based tests in `crates/*/tests` run on every CI build.
