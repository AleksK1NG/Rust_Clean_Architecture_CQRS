#![cfg(all(feature = "request-metadata", feature = "macros"))]
//! Behavior of Attributes in the Context of Calling Code.

use std::future::pending;
use std::time::Duration;

use tokio_async_context::{AsyncContext, StopReason, Uuid, async_context, context_scope, current, get, request_id, scope, set_user_id};

#[derive(Debug, PartialEq)]
struct Tenant(&'static str);

#[async_context(request_context)]
async fn authenticate((request_context, user_id): (AsyncContext, Uuid)) -> Uuid {
    set_user_id(user_id);
    request_id()
}

#[context_scope(Tenant("child"))]
async fn nested_request(user_id: Uuid) {
    assert_eq!(get::<Tenant>().as_deref(), Some(&Tenant("child")));

    set_user_id(user_id);

    assert_eq!(current().user_id(), Some(user_id));
}

#[tokio::test]
async fn explicit_context_mutates_caller_and_context_scope_creates_an_isolated_level() {
    let async_context = AsyncContext::from_request_id(Uuid::new_v4()).with(Tenant("parent"));
    let user_id = Uuid::new_v4();

    assert_eq!(authenticate((async_context.clone(), user_id)).await, async_context.request_id());

    assert_eq!(async_context.user_id(), Some(user_id));

    scope(async_context.clone(), async {
        nested_request(Uuid::new_v4()).await;

        assert_eq!(get::<Tenant>().as_deref(), Some(&Tenant("parent")));
        assert_eq!(current().user_id(), Some(user_id));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn child_cancellation_is_local_but_parent_cancellation_reaches_other_children() {
    let parent_context = AsyncContext::from_request_id(Uuid::new_v4()).with_timeout(Duration::from_secs(20));
    let child_context = parent_context.child();
    let sibling_context = parent_context.child();

    assert_eq!(child_context.deadline(), parent_context.deadline());
    assert_eq!(child_context.request_id(), parent_context.request_id());

    child_context.cancel();

    assert!(matches!(child_context.run_with_timeout(pending::<()>()).await, Err(StopReason::Cancelled)));

    assert!(!parent_context.cancellation().is_cancelled());
    assert!(!sibling_context.cancellation().is_cancelled());

    parent_context.cancel();

    assert!(matches!(sibling_context.run_with_timeout(pending::<()>()).await, Err(StopReason::Cancelled)));
}
