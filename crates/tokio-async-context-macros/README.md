# tokio-async-context-macros

Attribute macros for [`tokio-async-context`](https://crates.io/crates/tokio-async-context): `#[async_context]` and
`#[context_scope]`. Use them through the runtime crate, which re-exports them:

```rust,ignore
use tokio_async_context::{async_context, context_scope};
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

## Connection to the project (rust_crates)

This crate doesn't connect directly. Copy its folder in `crates/` next to `tokio-async-context`, the instruction in `crates/tokio-async-context/README.md`.
