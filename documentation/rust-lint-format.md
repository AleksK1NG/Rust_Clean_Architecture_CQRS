# Formatting and linting Orders

Use Rust 1.99 or later with the rustfmt and Clippy components installed. Run these commands from the repository root.

| Command | Effect |
| --- | --- |
| `make fmt` | Format all workspace packages in place. |
| `cargo fmt --all --check` | Report formatting differences without writing files. |
| `make lint` | Check formatting, then run Clippy on the workspace with all targets and features, the locked dependency versions and warnings treated as errors. |

## Formatting

The [service configuration](../rustfmt.toml) uses Rust 2024, four spaces, a 160-character line limit and a 120-character chain width. The [shared crates](../crates/rustfmt.toml) set only the edition and line width.

## Clippy

The [workspace lint settings](../Cargo.toml) apply to packages that opt in. They flag debug output, placeholders, direct printing and lint suppression without a reason. The Orders [library](../src/lib.rs) and [binary](../src/main.rs) also warn about `unwrap()`, `expect()` and discarding results marked `must_use` with `let _`.

The [test exceptions](../clippy.toml) allow `unwrap()`, `expect()`, printing and `dbg!()` in tests. Regular examples follow the normal rules.
