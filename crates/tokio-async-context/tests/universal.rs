use std::{future::pending, sync::Arc, time::Duration};

use tokio_async_context::{self as context, AsyncContext, CancellationToken, ContextError, ContextKey, StopReason};

const CLIENT: ContextKey<String> = ContextKey::new("client");
const NUMBER: ContextKey<u32> = ContextKey::new("client");

#[test]
fn shared_keys_preserve_type_and_name_while_snapshots_isolate_local_values() {
    let root = AsyncContext::builder().with(1_u32).build();
    let snapshot = root.snapshot();

    snapshot.insert(2_u32);

    snapshot.set_key(CLIENT, "web".to_owned());
    root.set_key(NUMBER, 42);
    root.set("client", false);

    assert_eq!(root.get::<u32>().as_deref(), Some(&1));
    assert_eq!(snapshot.get::<u32>().as_deref(), Some(&2));
    assert_eq!(root.require_key(CLIENT).unwrap().as_str(), "web");
    assert_eq!(snapshot.get_key(NUMBER).as_deref(), Some(&42));
    assert_eq!(snapshot.get_value::<bool>("client").as_deref(), Some(&false));
    assert!(matches!(context::require_key(CLIENT), Err(ContextError::NotInScope)));
}

#[tokio::test(start_paused = true)]
async fn done_observes_an_updated_deadline_without_extending_it() {
    let root = AsyncContext::builder().timeout(Duration::from_secs(8)).build();

    let (reason, ()) = tokio::join!(root.done(), async {
        tokio::task::yield_now().await;

        root.shorten_timeout(Duration::from_secs(2));
        root.shorten_timeout(Duration::from_secs(9));

        assert_eq!(root.remaining(), Some(Duration::from_secs(2)));
        assert_eq!(root.check(), Ok(()));
    });

    assert_eq!(reason, StopReason::DeadlineExceeded);
    assert_eq!(root.remaining(), Some(Duration::ZERO));
    assert!(root.is_expired());
    assert!(root.is_cancelled());
}

#[tokio::test(start_paused = true)]
async fn child_tasks_isolate_cancellation_and_inherit_shared_keys() {
    let parent = CancellationToken::new();
    let root = AsyncContext::builder().parent_cancellation(parent.clone()).build();

    context::scope(root.clone(), async {
        let task = context::spawn_child(async {
            context::set_key(NUMBER, 7);

            context::current().cancel();
        });

        task.await.unwrap();

        assert!(!context::is_cancelled());
        assert_eq!(context::get_key(NUMBER).as_deref(), Some(&7));

        let timed = context::spawn_with_timeout(Duration::from_secs(1), pending::<()>()).await.unwrap();

        assert_eq!(timed, Err(StopReason::DeadlineExceeded));
        assert_eq!(context::check(), Ok(()));
        assert_eq!(context::remaining(), None);
    })
    .await;

    parent.cancel();

    assert_eq!(root.done().await, StopReason::Cancelled);
}

#[test]
fn replaced_values_can_read_the_same_level_in_drop() {
    struct Reader(AsyncContext);

    impl Drop for Reader {
        fn drop(&mut self) {
            assert_eq!(self.0.get::<u32>(), Some(Arc::new(4)));
            assert_eq!(self.0.get_value::<u32>("count").as_deref(), Some(&1));
        }
    }

    let root = AsyncContext::new().with(4_u32);
    root.set("count", 1_u32);

    root.set("reader", Reader(root.clone()));

    assert!(root.remove_value("reader"));
}

#[cfg(feature = "macros")]
#[tokio::test]
async fn context_scope_sets_multiple_values_in_order_and_restores_the_parent() {
    #[context::context_scope(1_u32, 2_u32, "nested")]
    async fn nested() {
        assert_eq!(context::get::<u32>().as_deref(), Some(&2));
        assert_eq!(context::get::<&str>().as_deref(), Some(&"nested"));
    }

    let root = AsyncContext::new().with(3_u32);

    context::scope(root.clone(), nested()).await;

    assert_eq!(root.get::<u32>().as_deref(), Some(&3));
    assert!(root.get::<&str>().is_none());
}

#[cfg(feature = "request-metadata")]
#[test]
fn request_metadata_is_explicit_and_never_generated_by_new() {
    let request_id = context::Uuid::new_v4();

    let configured = AsyncContext::builder().request_id(request_id).trace_id("trace").build();

    assert_eq!(AsyncContext::new().request_id(), context::Uuid::nil());
    assert_eq!(configured.request_id(), request_id);
    assert_eq!(configured.trace_id().as_ref(), "trace");
}
