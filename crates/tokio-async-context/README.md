# tokio-async-context

[![crates.io](https://img.shields.io/crates/v/tokio-async-context.svg)](https://crates.io/crates/tokio-async-context)
[![docs.rs](https://docs.rs/tokio-async-context/badge.svg)](https://docs.rs/tokio-async-context)
[![CI](https://github.com/AleksK1NG/tokio-async-context/actions/workflows/ci.yml/badge.svg)](https://github.com/AleksK1NG/tokio-async-context/actions/workflows/ci.yml)

## Universal context in 0.2

`AsyncContext::new()` is empty. No UUID is generated, even when metadata support is enabled.
The core has no default features. Use application-defined types for local data and `ContextKey<T>` for request-wide data.
Keys distinguish both the name and the Rust type. Dynamic string keys use a separate map.

```rust
use std::time::Duration;
use tokio_async_context::{AsyncContext, ContextKey};

struct UserAgent(String);

const SID: ContextKey<String> = ContextKey::new("anti_detect_sid");

let request = AsyncContext::builder()
    .with(UserAgent("example".to_owned()))
    .timeout(Duration::from_secs(3))
    .build();

request.set_key(SID, "demo".to_owned());

let child = request.child();

assert_eq!(child.get::<UserAgent>().unwrap().0, "example");
assert_eq!(child.require_key(SID).unwrap().as_str(), "demo");
```

Use `snapshot()` to isolate future changes to local bindings while sharing cancellation.
`spawn_child` passes a child token. `spawn_with_timeout` enforces the earlier deadline and returns
`JoinHandle<Result<T, StopReason>>`. `remaining()` returns None without a deadline and zero after expiry.
`shorten_timeout` only reduces the budget. `check()` inspects it once, while `done().await` tracks changes until cancellation or expiry.
To connect a root to shutdown use `builder().parent_cancellation(token)`.

Examples below enable `macros` for the attributes and `request-metadata` for UUID, trace, user and tenant helpers.
With no explicit request ID, the compatibility accessor `request_id()` returns the nil UUID.
Use `from_request_id(Uuid::new_v4())` when a generated ID is required.

### Follow one request

1. At the HTTP boundary, create an `AsyncContext` and set a time budget with `with_timeout`.
2. Pass the handler future to `run_with_timeout`. It installs the context and watches both the clock and the cancellation token.
3. In a nested function, call `context::request_id()`. Tokio makes the right context visible each time it polls the future, even after an await. Concurrent requests can use different IDs on the same thread.
4. When the operation returns or stops, the previous context becomes visible again. Use `try_current()` where there may be no context.

Like Go's `context.Context`, this keeps a request's values and limits together. In Rust, the task-local scope lets nested code read them without a context argument. Use `scope` alone when you only need access to values. The application still creates its own tracing spans.

**Migration.** Replace `run` and its surrounding `scope` with `run_with_timeout(operation)`. See step 8 for exceptions.

## Step 1. Installation

These examples use the local crate from the workspace root.

```toml
[dependencies]
tokio-async-context = { path = "crates/tokio-async-context", features = ["macros", "request-metadata"] }
tokio = { version = "1", features = ["rt-multi-thread", "macros", "time", "sync"] }
```

```rust
use tokio_async_context::{self as context, AsyncContext, StopReason};
```

Free functions are written as `context::…`; methods are called on an `AsyncContext` handle. The crate re-exports
`Uuid` and `CancellationToken`. Minimum supported Rust version: 1.99.

## Step 2. The model: context levels

```text
AsyncContext ──► Arc<State>
                   ├─ Mutex<Inner>  typed values, deadline, inherited deadline
                   ├─ CancellationToken
                   ├─ Arc<Shared>   typed keys and dynamic keys
                   └─ Notify        updates timers on set_deadline / set_timeout
```

- **A level** is an `AsyncContext` handle. `clone()` returns the **same** level: a change through one copy is visible
  through all of them.
- **A new level** is created by `with_*`, `with`, `child()`, `#[context_scope]` and `context::spawn*`. It takes a
  snapshot of the parent's values; after that the levels are independent.
- **The string map** (`context::set` / `get_value`) is one per request and shared by all levels.

| changed with (`set_*`, `insert`) | this level and code below | caller after return | parent level | existing children / spawned tasks |
|---|:--:|:--:|:--:|:--:|
| on a level | yes | yes | no | no (they hold a snapshot) |
| in a level from `with_*` / `child()` / `#[context_scope]` | only in it | — | no | no |
| in a `context::spawn*` task | only in the task | — | no | no |
| string map, `context::set` | yes | yes | **yes** | **yes** |

## Step 3. Create a context and install it

A context is created at the boundary (incoming request, queue message, cron run) and installed into the task-local
with `context::scope`. Everything inside the future sees it through `context::*`.

```rust
# use tokio_async_context::{self as context, AsyncContext, Uuid};
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
# let user_id = Uuid::from_u128(1);
let request_id = Uuid::new_v4();
let async_context = AsyncContext::from_request_id(request_id)
    .with_trace_id("4bf92f3577b34da6a3ce929d0e0e4736")
    .with_user_id(user_id);

let (scoped_request_id, trace_id) = context::scope(async_context, async {
    (context::request_id(), context::trace_id()) // any code inside, at any depth
})
.await;
# assert_eq!(scoped_request_id, request_id);
# assert_eq!(trace_id, "4bf92f3577b34da6a3ce929d0e0e4736");
# }
```

When the context arrives as an argument, the `#[async_context]` attribute wraps the function body in
`context::scope(ctx.clone(), …)`. The level stays the same as the argument's.

```rust
# use tokio_async_context::{self as context, async_context, AsyncContext, Uuid};
#[async_context] // looks for the `ctx` argument
async fn handle(ctx: AsyncContext, order_id: u64) -> String {
    load_order(order_id).await // load_order takes no ctx
}

async fn load_order(order_id: u64) -> String {
    format!("order {order_id} for request {}", context::request_id())
}

#[async_context(request_context)] // argument with another name
async fn handle_renamed(request_context: AsyncContext) -> Uuid {
    context::request_id()
}
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
# let ctx = AsyncContext::new();
# assert!(handle(ctx.clone(), 7).await.ends_with(&ctx.request_id().to_string()));
# assert_eq!(handle_renamed(ctx.clone()).await, ctx.request_id());
# }
```

The attribute works on `async fn` only.

## Step 4. Read values

```rust
# use tokio_async_context::{self as context, AsyncContext, ContextError};
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
# context::scope(AsyncContext::new(), async {
let async_context = context::current(); // handle to the current level; panics outside a scope
async_context.user_id(); // Option<Uuid>
async_context.trace_id(); // Arc<str>

// free functions do the same through current()
context::request_id(); // Uuid
context::trace_id(); // String
context::user_id(); // Option<Uuid>
context::tenant_id(); // Option<Uuid>
context::deadline(); // Option<tokio::time::Instant>
context::cancellation(); // CancellationToken
# })
# .await;

// where a scope may be absent (background tasks, tests, library code) — no panic
match context::try_current() {
    Ok(async_context) => { /* … */ }
    Err(ContextError::NotInScope) => { /* … */ }
    Err(_) => unreachable!(),
}
# }
```

`context::current()` and all free functions **panic outside a scope**: that is usually a programming error. When a
scope is optional, use `try_current()`, `try_get()` or `try_get_value()`.

## Step 5. Change the current level: `set_*`

Values change in place. The change is visible below **and to the caller after return** — typically an auth step that
sets the user.

```rust
# use tokio_async_context::{self as context, AsyncContext, Uuid};
async fn authenticate() {
    context::set_user_id(Uuid::from_u128(42));
    context::set_tenant_id(Uuid::from_u128(7));
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let async_context = AsyncContext::new();
context::scope(async_context.clone(), async {
    authenticate().await;
    assert_eq!(context::user_id(), Some(Uuid::from_u128(42))); // visible right away
})
.await;
assert_eq!(async_context.user_id(), Some(Uuid::from_u128(42))); // and outside: the same level

async_context.set_trace_id("new-trace"); // the same as a method on the handle
# }
```

| function / method | effect |
|---|---|
| `set_request_id(Uuid)` | replaces request_id |
| `set_trace_id(impl Into<Arc<str>>)` | replaces trace_id |
| `set_user_id(Uuid)`, `set_tenant_id(Uuid)` | replace user_id / tenant_id |
| `set_deadline(Instant)` | updates the active timer within the inherited limit (step 8) |
| `set_timeout(Duration)` | the same as `set_deadline(Instant::now() + timeout)` |
| `insert::<T>(T)` | puts a typed value (step 6) |

`set_*` in a derived level does not reach the parent:

```rust
# use tokio_async_context::{self as context, AsyncContext, Uuid};
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let parent_context = AsyncContext::new();
let derived_context = parent_context.with_tenant_id(Uuid::from_u128(1)); // new level

context::scope(derived_context.clone(), async { context::set_user_id(Uuid::from_u128(2)) }).await;

assert_eq!(derived_context.user_id(), Some(Uuid::from_u128(2)));
assert_eq!(parent_context.user_id(), None); // the parent does not see it
assert_eq!(parent_context.tenant_id(), None);
# }
```

## Step 6. Typed values

One value per type. The key is the type itself, so use a distinct newtype for each value. Values need not implement
`Clone`; they are stored as `Arc<T>`.

```rust
# use tokio_async_context::{self as context, AsyncContext};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TenantPlan(u8);

#[derive(Debug, Clone, PartialEq, Eq)]
struct ModelName(String);

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
let async_context = AsyncContext::new().with(TenantPlan(3)); // with — a new level

context::scope(async_context.clone(), async {
    context::get::<TenantPlan>(); // Option<Arc<TenantPlan>>
    assert!(context::require::<ModelName>().is_err()); // Err(ContextError::MissingValue("…ModelName"))
    context::insert(TenantPlan(5)); // insert — on the current level
})
.await;
assert_eq!(async_context.get::<TenantPlan>().as_deref(), Some(&TenantPlan(5)));
# }
```

`#[context_scope(...)]` runs a function in a **new level** with extra typed values. They are gone after the function
returns:

```rust
# use tokio_async_context::{self as context, context_scope, AsyncContext};
# struct ModelName(String);
#[context_scope(ModelName(model.to_owned()))]
async fn call_model(model: &str) -> Option<String> {
    context::get::<ModelName>().map(|name| name.0.clone()) // Some(model)
}
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
# context::scope(AsyncContext::new(), async {
assert_eq!(call_model("gpt").await.as_deref(), Some("gpt"));
assert!(context::get::<ModelName>().is_none()); // gone after the call
# })
# .await;
# }
```

## Step 7. String keys: one map per request

A value of any type under a string key. The map is **shared by the whole request**: every level, every spawned task
and the calling code see it. Use it to pass results up the stack and between tasks. Keep keys in constants.

```rust
# use tokio_async_context::{self as context, AsyncContext, ContextError};
const PAGE_LIMIT_KEY: &str = "page_limit";

# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# context::scope(AsyncContext::new(), async {
context::set(PAGE_LIMIT_KEY, 20_u32);

context::get_value::<u32>(PAGE_LIMIT_KEY); // Some(Arc(20))
context::get_value::<String>(PAGE_LIMIT_KEY); // None — another type
assert!(matches!(context::require_value::<String>(PAGE_LIMIT_KEY), Err(ContextError::TypeMismatch { .. })));
assert!(matches!(context::require_value::<u32>("missing"), Err(ContextError::MissingKey(_))));
context::remove_value(PAGE_LIMIT_KEY); // true if the key existed

// a value set in a spawned task is visible to the parent and to every derived level
context::spawn(async { context::set("from_task", true) }).await?;
assert_eq!(context::get_value::<bool>("from_task").as_deref(), Some(&true));
# Ok(())
# })
# .await
# }
```

`context::try_get_value::<T>(key)` returns `Err(NotInScope)` outside a scope instead of panicking.

**Typed or string key?** Typed (`with` / `insert`) — when the value belongs to the level and must not travel up:
model, agent, plan. String (`set`) — when you need a request-wide "notepad".

## Step 8. Choose how an operation stops

A timeout is a duration. A deadline is the instant when that duration ends. Calling `with_timeout` computes that instant immediately. Waiting before starting the operation uses up part of its budget.

| Method | Initial deadline | Parent cancellation | Example |
|---|---|---|---|
| `run_with_timeout` | Current deadline, if set | Observed | HTTP handler |
| `run_without_timeout` | None | Observed | Stream with a separate idle timer |
| `run_without_cancellation` | Inherited | Independent token | Bounded cleanup after cancellation |

Each method installs the context while the operation runs. The free functions, such as `context::run_with_timeout(operation)`, start from the current level and panic outside a scope. The two exceptions create a separate level. Inside it, `context::deadline()` and `context::cancellation()` report the limits that actually apply.

```rust
use std::time::Duration;
use tokio_async_context::{self as context, AsyncContext, StopReason};

async fn read_request_id() -> context::Uuid {
    context::request_id()
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let request = AsyncContext::new().with_timeout(Duration::from_secs(10));
    let order = request.with_timeout(Duration::from_secs(20));

    assert_eq!(order.deadline(), request.deadline());

    let observed_id = order.run_with_timeout(read_request_id()).await;

    assert_eq!(observed_id, Ok(request.request_id()));
    assert!(context::try_current().is_err());

    let stream_deadline = order.run_without_timeout(async { context::deadline() }).await;

    assert_eq!(stream_deadline, Ok(None));
    assert_eq!(order.deadline(), request.deadline());

    request.cancel();

    let cancelled = order.run_with_timeout(read_request_id()).await;

    assert_eq!(cancelled, Err(StopReason::Cancelled));

    let cleanup = order
        .run_without_cancellation(async {
            assert!(!context::cancellation().is_cancelled());

            context::deadline()
        })
        .await;

    assert_eq!(cleanup, Ok(request.deadline()));
}
```

### Read the example in order

1. The request gets ten seconds. The order asks for twenty. Like Go, the child sees the earlier deadline. If a catalog call asks for three seconds immediately, it gets three. After nine seconds it would get only one.
2. The order reads the request ID. When it returns, no context remains in this example.
3. The stream sees no deadline. The order keeps its original deadline. An active parent timer can still cancel the stream through the token.
4. Cancelling the request stops the order. The cleanup gets a fresh token with the original deadline. If that deadline has passed, cleanup returns `DeadlineExceeded` before polling its future.

### Changing a running operation

- `child()`, `with_timeout()` and `with_deadline()` create child tokens. Parents cancel descendants. A child can cancel itself without affecting its parent or siblings. Metadata snapshots and `clone()` share their source token.
- `set_timeout` and `set_deadline` update the timer on the current level. They may extend a local timeout up to the inherited deadline captured at creation. Existing children retain their snapshot. With no deadline, the runner watches for cancellation and newly set deadlines.
- Creating a context or entering `scope` alone starts no timer. When a running operation detects expiry, it returns `DeadlineExceeded` and cancels its token. Operations observing that signal return `Cancelled`. At a request boundary, hold `let _cancel_on_drop = request.cancellation().drop_guard();` to signal completion or disconnection too.

### Why `run_without_cancellation` can still stop

1. An HTTP handler calls `run_without_cancellation(cleanup()).await` to release resources.
2. `cleanup()` has its own token. If the caller cancels only the parent token and keeps waiting, cleanup can finish within the original deadline.
3. Suppose the shutdown branch of the middleware's `tokio::select!` wins while `cleanup()` is waiting for the database.
4. The middleware drops the request future. Rust also drops the cleanup future inside it. Code after the pending `.await` will never run, though the database may still finish a command it received.

The method gives the operation its own token but runs it in the same task. If work must outlive the request, use a separate task with its own context and wait for it during service shutdown.

## Step 9. Background tasks: `context::spawn*`

`tokio::spawn` does **not** carry the context. Inside a request use the crate's functions: they install a
**snapshot** of the current level into the task. `set_*` inside the task do not reach the parent; the string map is
shared.

```rust
# use tokio_async_context::{self as context, AsyncContext, Uuid};
# async fn produce_stream() {}
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# context::scope(AsyncContext::new(), async {
let request_id_task = context::spawn(async {
    context::set_user_id(Uuid::from_u128(2)); // changes only the task's level
    context::request_id() // the same request_id as the parent
});
assert_eq!(request_id_task.await?, context::request_id());
assert_eq!(context::user_id(), None);

context::spawn_blocking(context::request_id).await?; // for blocking code

// your own context: e.g. for a stream that outlives the request (no request deadline or token)
let stream_context = AsyncContext::from_request_id(context::request_id()).with_trace_id(context::trace_id());
context::spawn_with(stream_context, produce_stream());
# Ok(())
# })
# .await
# }
```

`context::spawn_local` does the same for `!Send` futures inside a `LocalSet`.

- **The span** is not carried into the task: add `.in_current_span()` (`tracing::Instrument`).
- **The lifetime** of the task is not bound to the request. To stop it, listen to `context::cancellation()` or pass
  your own `CancellationToken`.

## Step 10. tonic integration: a tower layer

The layer at the boundary creates a level, sets the deadline from `grpc-timeout`, calls `run_with_timeout`, and maps
`StopReason` to a gRPC status. See the [Tonic interceptor](../telemetry-tonic/src/grpc_interceptors/async_context_interceptor.rs).

```rust,ignore
fn call(&mut self, mut grpc_request: http::Request<ReqBody>) -> Self::Future {
    let service_clone = self.inner.clone();
    let mut inner_service = std::mem::replace(&mut self.inner, service_clone);

    let request_id = parse_request_id(grpc_request.headers()).unwrap_or_else(Uuid::new_v4);
    let request_timeout = parse_grpc_timeout(grpc_request.headers()).unwrap_or(self.default_timeout).min(self.max_timeout);

    let async_context = AsyncContext::from_request_id(request_id).with_timeout(request_timeout);
    grpc_request.extensions_mut().insert(async_context.clone());

    Box::pin(async move {
        // the client went away or the response is sent → cancel everyone listening to the request token
        let _cancel_on_drop = async_context.cancellation().drop_guard();

        let handle_request = inner_service.call(grpc_request);

        match async_context.run_with_timeout(handle_request).await {
            Ok(call_result) => call_result,
            Err(StopReason::DeadlineExceeded) => Ok(Status::deadline_exceeded("request deadline exceeded").into_http()),
            Err(_) => Ok(Status::cancelled("request cancelled").into_http()),
        }
    })
}
```

- **A unary handler** runs on the layer's level. `context::set_timeout(...)` in its first line changes the deadline
  the layer's `run_with_timeout` waits for (step 8).
- **A streaming handler** returns headers right away and the stream lives longer: the request token is cancelled as
  soon as the handler returns. Start the stream producer with its own context via `context::spawn_with` (step 9) and
  keep streaming methods out of the unary deadline.
- **A layer inside the context layer** (metrics, values) must touch the context **inside the returned future**:
  `call()` itself runs before the scope is entered, so `context::current()` panics there.

## Step 11. axum integration: middleware

A middleware does for HTTP what the tower layer does for gRPC. See the [Axum middleware](../telemetry-axum/src/http_layers/async_context_middleware.rs).

```rust,ignore
pub async fn async_context_middleware(State(state): State<AsyncContextMiddlewareState>, http_request: Request, next_service: Next) -> Response {
    let request_id = parse_request_id(http_request.headers()).unwrap_or_else(Uuid::new_v4);
    let async_context = AsyncContext::from_request_id(request_id).with_timeout(state.request_timeout);

    // the response is sent or the client went away (future dropped) → cancel the request token
    let _cancel_on_drop = async_context.cancellation().drop_guard();

    let handle_request = next_service.run(http_request);

    let mut http_response = match async_context.run_with_timeout(handle_request).await {
        Ok(http_response) => http_response,
        Err(StopReason::DeadlineExceeded) => StatusCode::GATEWAY_TIMEOUT.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };

    if let Ok(header_value) = HeaderValue::try_from(request_id.to_string()) {
        http_response.headers_mut().insert("x-request-id", header_value);
    }

    http_response
}
```

`next_service.run(http_request)` is an `async fn`: the future is created right away but polled inside `scope`, so the handler and
every middleware **after** this one see the context.

**Wiring.** `route_layer` applies the middleware to the routes of this `Router` only. The layer added **last** is the
outer one, so the context middleware goes below and a middleware that needs the context goes above:

```rust,ignore
let context_routes = Router::new()
    .route("/orders", get(list_orders))
    .route_layer(middleware::from_fn(values_middleware)) // inner: the context already exists
    .route_layer(middleware::from_fn_with_state(
        AsyncContextMiddlewareState { request_timeout },
        async_context_middleware, // outer: creates the context
    ));

Router::new().route("/health", get(health)).merge(context_routes)
```

Use `.layer(...)` on the whole `Router` instead of `route_layer` to give every route a context. **A handler timeout**
is the same one line as in gRPC: `context::set_timeout(timeout)`; the middleware's `run_with_timeout` re-arms
and the client gets `504`.

## Step 12. Tests

Code that reads the context is tested inside `context::scope`. For deadlines use
`#[tokio::test(start_paused = true)]`: time moves instantly and deterministically. It needs a tokio dev-dependency
with the `test-util` feature.

```rust
# use std::time::Duration;
# use tokio_async_context::{self as context, AsyncContext, StopReason, Uuid};
#[tokio::test]
async fn reads_user_from_context() {
    let async_context = AsyncContext::new().with_user_id(Uuid::from_u128(1));
    let user_id = context::scope(async_context, async { context::user_id() }).await;
    assert_eq!(user_id, Some(Uuid::from_u128(1)));
}

#[tokio::test(start_paused = true)]
async fn method_timeout_replaces_request_deadline() {
    let async_context = AsyncContext::new().with_timeout(Duration::from_secs(20));

    let run_result = async_context
        .run_with_timeout(async {
            context::set_timeout(Duration::from_secs(5));

            tokio::time::sleep(Duration::from_secs(10)).await;
        })
        .await;

    assert_eq!(run_result, Err(StopReason::DeadlineExceeded));
}
# fn main() {}
```

## Step 13. Common mistakes

| mistake | what happens | do instead |
|---|---|---|
| `tokio::spawn` inside a request | the task has no context, `context::current()` panics | `context::spawn` / `spawn_with` |
| `with_*` without `scope` | a new level is created, but code below does not see it (`#[must_use]` warns) | `context::scope(derived, fut)` or `set_*` on the current level |
| `with_deadline` / `with_timeout` to extend the deadline | they only shorten | use `set_deadline` or `set_timeout` within the inherited limit |
| `with_deadline` / `with_timeout` and expecting the boundary's `run_with_timeout` to fire | the boundary's `run_with_timeout` watches its own level | `set_deadline` / `set_timeout` on the current level or your own `async_context.run_with_timeout(...)` |
| `set_*` in a spawned task, read by the parent | the task has a snapshot of the level | return the value from the task or use `context::set` (shared map) |
| `context::current()` in a tower layer's `call()` | `call` runs before the scope is entered | use the context inside the returned future |
| one newtype for different values | `insert` overwrites | a separate type per value |
| expecting spans from the crate | there are none | `#[tracing::instrument]`, a span in the layer, `.in_current_span()` |

## Step 14. Performance

Historical measurements before 0.2 on synthetic endpoints (3 CPUs) showed **≈ 4 µs of CPU per request**: +4.3 µs over gRPC
(13.5 → 17.8 µs) and +4.0 µs over HTTP (6.4 → 10.4 µs). This includes the layer/middleware and 10 writes plus 10 reads
of the string map. Getters take a short `Mutex`; `run_with_timeout` holds a timer and a `Notify`. Noticeable only on near-empty
endpoints. The method compares the same synthetic method with and without the context layer (ghz for gRPC, wrk for
HTTP) and divides the service's cgroup CPU time by the number of requests.

## API reference

**`AsyncContext`**

| method | returns | level |
|---|---|---|
| `new()`, `from_request_id(Uuid)` | `AsyncContext` | new |
| `request_id()`, `user_id()`, `tenant_id()`, `deadline()` | `Uuid` / `Option<…>` | — |
| `trace_id()` | `Arc<str>` | — |
| `cancellation()` | `CancellationToken` | — |
| `with_trace_id`, `with_user_id`, `with_tenant_id`, `with::<T>` | `AsyncContext` | new (snapshot) |
| `child()`, `with_deadline`, `with_timeout` | `AsyncContext` | new + child token |
| `set_request_id`, `set_trace_id`, `set_user_id`, `set_tenant_id`, `set_deadline`, `set_timeout`, `insert::<T>` | `()` | current |
| `get::<T>()`, `require::<T>()` | `Option<Arc<T>>` / `Result<Arc<T>, ContextError>` | — |
| `set(key, v)`, `get_value::<T>(key)`, `require_value::<T>(key)`, `remove_value(key)` | — | request-wide string map |
| `cancel()` | `()` | cancels the level's token |
| `run_with_timeout(fut)`, `run_without_timeout(fut)`, `run_without_cancellation(fut)` | `Result<Output, StopReason>` | — |

**Free functions** (through the current scope): `current`, `try_current`, `request_id`, `trace_id` (`String`),
`user_id`, `tenant_id`, `deadline`, `cancellation`, `get`, `try_get`, `require`, `set_request_id`, `set_trace_id`,
`set_user_id`, `set_tenant_id`, `set_deadline`, `set_timeout`, `insert`, `set`, `get_value`, `require_value`, `try_get_value`,
`remove_value`, `run_with_timeout`, `run_without_timeout`, `run_without_cancellation`.

**Execution:** `scope(ctx, fut)`, `spawn(fut)`, `spawn_with(ctx, fut)`, `spawn_local(fut)`, `spawn_blocking(f)`.

**Macros:** `#[async_context]` / `#[async_context(name)]`, `#[context_scope(Value1(..), Value2(..))]`.

**Errors** (both `#[non_exhaustive]`): `ContextError::{NotInScope, MissingValue, MissingKey, TypeMismatch}`,
`StopReason::{Cancelled, DeadlineExceeded}`.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this crate by you,
as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

## Using the local crates in another workspace

From a sibling workspace, copy both crates together. Adjust the relative path if your checkout has a different name.

```bash
mkdir -p crates
cp -R ../Rust_Clean_Architecture_CQRS/crates/tokio-async-context crates/
cp -R ../Rust_Clean_Architecture_CQRS/crates/tokio-async-context-macros crates/
```

Add the dependency to `Cargo.toml` and include both crates in the workspace. Both manifests inherit the workspace lints. Copy the [workspace lint settings](../../Cargo.toml) or remove the `[lints]` inheritance from the copies if you maintain your own rules.

```toml
[workspace]
members = [".", "crates/*"]
resolver = "3"

[dependencies]
tokio-async-context = { path = "crates/tokio-async-context", features = ["macros", "request-metadata"] }
```

In Orders, [HTTP middleware](../../src/infra/middleware.rs) creates the request context. Inside the scope, read the ID with `tokio_async_context::request_id()`. See the [usage guide](../../documentation/async_context_usage.md) for request metadata, deadlines and child tasks.
