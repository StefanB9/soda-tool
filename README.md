# soda-tool

A Rust workspace: `soda-core` (domain logic, no I/O), `soda-import` (BI workbook profiles),
`soda-store` (the local SQLite store), the `soda` CLI, and `xtask` for project tooling.
Engineering standards are in [CLAUDE.md](CLAUDE.md).

## Requirements

- Rust nightly (pinned by `rust-toolchain.toml`, with `rust-src` for `build-std`)
- [cargo-nextest](https://nexte.st/) for the tests
- [sqlx-cli](https://crates.io/crates/sqlx-cli) for `cargo xtask check` and `db-prepare`:
  `cargo install sqlx-cli --no-default-features --features sqlite`

## Usage

```bash
soda contractor 1000 "Retail AG" ORG1             # company code → contractor
soda import purchases export.xlsm --sheet EKV      # a batch; replaces the months it covers
soda import corrections corrections.xlsx
soda batches                                       # what was imported, what replaced what
soda base Acme "Retail AG" purchases 2026-01-01 2026-12-31
soda --help                                        # all commands
```

The database is `%APPDATA%\soda\soda.db` unless `--db` or `SODA_DB` says otherwise.

## Development

```bash
cargo xtask check
```

runs the pre-merge checks: `cargo fmt --check`, `cargo clippy` (zero warnings), `cargo check`
and `cargo nextest run`, stopping at the first failure.
