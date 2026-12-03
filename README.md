# soda-tool

A Rust workspace: `soda-core` (domain logic, no I/O), the `soda` CLI, and `xtask` for project
tooling. Engineering standards are in [CLAUDE.md](CLAUDE.md).

## Requirements

- Rust nightly (pinned by `rust-toolchain.toml`, with `rust-src` for `build-std`)
- [cargo-nextest](https://nexte.st/) for the tests

## Usage

```bash
cargo run --release -p soda -- info
```

## Development

```bash
cargo xtask check
```

runs the pre-merge checks: `cargo fmt --check`, `cargo clippy` (zero warnings), `cargo check`
and `cargo nextest run`, stopping at the first failure.
