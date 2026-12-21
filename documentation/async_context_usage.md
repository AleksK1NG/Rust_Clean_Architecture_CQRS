# Use tokio-async-context in Orders

The request context carries data from the HTTP handler to use cases, repositories and child tasks without passing an extra argument at every call. [Crate reference](../crates/tokio-async-context/README.md)

## Establish the context at the entry point

HTTP middleware creates a context for each request. Handlers and everything they call can use the context directly. A child started with `context::spawn` also receives a context.

For Kafka consumers, workers and tests that call a use case directly, create a context at the entry point. Use `#[async_context]` on an asynchronous function that takes an `AsyncContext` parameter:

```rust
#[async_context]
async fn handle_message(ctx: AsyncContext, message: OrderEvent) -> anyhow::Result<()> {
    orders_usecase.handle_event(message).await
}

handle_message(AsyncContext::new(), message).await?;
```

Name the context parameter `ctx` or name it explicitly with `#[async_context(message_ctx)]`. The expanded function runs its body under `context::scope`. To establish the scope directly:

```rust
let ctx = AsyncContext::new().with_timeout(Duration::from_secs(5));
context::scope(ctx, orders_usecase.handle_event(message)).await?;
```

`AsyncContext::new()` creates an empty level in 0.2. Orders enables `request-metadata`. Use `AsyncContext::from_request_id(id)` for the incoming ID or pass `Uuid::new_v4()` explicitly. The attribute example requires the optional `macros` feature. If an accessor panics with "request context is not installed", check that the entry point has established the scope.

## Set and read values by string key

```rust
use tokio_async_context as context;

pub const CLIENT_NAME_KEY: &str = "client_name";

context::set(CLIENT_NAME_KEY, "alexander-cli".to_owned());
context::set("page_limit", 20_u32);
context::set("pagination", Pagination { limit: 20, offset: 40 });
context::set(format!("header:{name}"), value.to_owned());

let client_name = context::get_value::<String>(CLIENT_NAME_KEY);
let page_limit = context::require_value::<u32>("page_limit")?;
let optional_name = context::try_get_value::<String>(CLIENT_NAME_KEY)?;
let removed = context::remove_value(CLIENT_NAME_KEY);
```

Keys can be `&'static str` or `String`. Values must implement `Send + Sync + 'static`. Reusing a key replaces its value. Define shared keys as constants near the values they describe. Read with the same concrete type used when setting the value.

| Situation | `get_value` | `require_value` | `try_get_value` |
| --- | --- | --- | --- |
| Key exists and type matches | `Some(value)` | `Ok(value)` | `Ok(Some(value))` |
| Key is absent | `None` | `Err(MissingKey)` | `Ok(None)` |
| Key exists with a different type | `None` | `Err(TypeMismatch)` | `Ok(None)` |
| Call occurs outside a context | Panics | `Err(NotInScope)` | `Err(NotInScope)` |

String keys are shared across derived levels of the same request. A value set by a use case is visible in the handler after it returns. A parent can read a value set by its child task after awaiting the child. Concurrent requests each have their own map.

## Propagate context to child tasks

An ordinary `.await`, `join!` or `try_join!` runs inside the existing Tokio task. When spawning a separate task, use the context-aware function. Propagate the tracing span explicitly:

```rust
use tracing::Instrument;

let client_name = context::spawn(
    async { context::get_value::<String>(CLIENT_NAME_KEY) }.in_current_span(),
)
.await?;

let name_from_blocking_task =
    context::spawn_blocking(|| context::get_value::<String>(CLIENT_NAME_KEY)).await?;
```

A plain `tokio::spawn` establishes a new task without the request context. Wrap the future in a context scope or use `context::spawn` if it reads context values.

## Read and override built-in fields

```rust
context::request_id();    // Request UUID from the header or a generated value.
context::trace_id();      // OpenTelemetry trace ID.
context::user_id();       // Option<Uuid>.
context::tenant_id();     // Option<Uuid>.
context::deadline();      // Option<Instant>.
context::cancellation();  // Request cancellation token.
```

Use a derived scope to override identity fields for downstream calls:

```rust
let ctx = context::current().with_user_id(user_id).with_tenant_id(tenant_id);
let page = context::scope(ctx, usecase.get_orders()).await?;
```

Inside the scope, `context::user_id()` returns the new ID. The original level is restored after the scope exits.

## Use a typed key in a derived scope

Use a newtype as the key when the compiler should distinguish values, or create a child scope when the value should only be visible to downstream calls. `#[context_scope]` creates a level for the annotated function:

```rust
#[derive(Debug, Clone)]
pub struct ClientName(pub String);

#[context_scope(ClientName::from_headers(&headers))]
async fn handler(headers: HeaderMap) {
    let client_name = context::get::<ClientName>();
}
```

To create the same kind of level explicitly:

```rust
let ctx = context::current().with(ClientName("cli".to_owned()));
context::scope(ctx, async {
    let _client = context::require::<ClientName>()?;
    Ok::<_, ContextError>(())
})
.await?;
```

Use `get::<T>()` or `require::<T>()` to read the value from the active level. A context object previously obtained from an HTTP extension may still point to the parent level. For trait methods using `#[async_trait]`, put `#[context_scope]` on an inherent method or call `context::scope` directly.

## Common mistakes

| Symptom | Fix |
| --- | --- |
| `set("limit", 20)` followed by `get_value::<u32>("limit")` returns `None`. | Store `20_u32`. The untyped integer literal defaults to `i32`. |
| `get_value::<String>("name")` returns `None` after storing `"cli"`. | Store an owned `String` with `"cli".to_owned()`. |
| Calls use different string spellings for the same key. | Share one constant. |
| A new Tokio task or a non-HTTP entry point panics while reading context. | Use `context::spawn`, `#[async_context]` or an explicit `context::scope`, as appropriate. |
| A repository can be invoked with or without a request context. | Use `try_get_value` and handle `NotInScope`. |
| A typed value is not visible on the context from `Extension`. | Read with `context::get::<T>()` inside the derived scope. |
