use std::time::Duration;

use tokio::time::{Instant, sleep};
use tokio_async_context::{self as context, AsyncContext, StopReason};

#[tokio::test(start_paused = true)]
async fn children_use_the_remaining_parent_budget() {
    let parent = AsyncContext::new().with_timeout(Duration::from_secs(10));
    let order = parent.with_timeout(Duration::from_secs(20));
    let catalog = order.with_timeout(Duration::from_secs(3));

    assert_eq!(order.deadline(), parent.deadline());
    assert_eq!(catalog.deadline(), Some(Instant::now() + Duration::from_secs(3)));

    sleep(Duration::from_secs(9)).await;

    let payment = order.with_timeout(Duration::from_secs(3));

    payment.set_timeout(Duration::from_secs(30));
    order.set_deadline(Instant::now() + Duration::from_secs(40));

    assert_eq!(payment.deadline(), parent.deadline());
    assert_eq!(order.deadline(), parent.deadline());
    assert_eq!(payment.deadline(), Some(Instant::now() + Duration::from_secs(1)));
}

#[tokio::test(start_paused = true)]
async fn timed_child_expiry_cancels_descendants_only() {
    let parent = AsyncContext::new().with_timeout(Duration::from_secs(10));
    let child = parent.with_timeout(Duration::from_secs(3));
    let descendant = child.child();
    let sibling = parent.child();

    let child_result = child.run_with_timeout(sleep(Duration::from_secs(30))).await;

    assert_eq!(child_result, Err(StopReason::DeadlineExceeded));
    assert!(descendant.cancellation().is_cancelled());
    assert!(!parent.cancellation().is_cancelled());
    assert!(!sibling.cancellation().is_cancelled());

    let parent_result = parent.run_with_timeout(sleep(Duration::from_secs(30))).await;

    assert_eq!(parent_result, Err(StopReason::DeadlineExceeded));
    assert!(sibling.cancellation().is_cancelled());
}

#[tokio::test(start_paused = true)]
async fn timed_children_receive_parent_cancellation_without_cancelling_siblings() {
    let parent = AsyncContext::new();
    let child = parent.with_timeout(Duration::from_secs(10));
    let sibling = parent.with_deadline(Instant::now() + Duration::from_secs(5));

    child.cancel();

    assert!(!parent.cancellation().is_cancelled());
    assert!(!sibling.cancellation().is_cancelled());

    parent.cancel();

    assert_eq!(sibling.run_with_timeout(async {}).await, Err(StopReason::Cancelled));
}

#[tokio::test(start_paused = true)]
async fn without_timeout_keeps_parent_cancellation_and_restores_scope() {
    let parent = AsyncContext::new().with(17_u32).with_timeout(Duration::from_secs(1));

    context::scope(parent.clone(), async {
        let operation_result = context::run_without_timeout(async {
            assert_eq!(context::get::<u32>(), parent.get::<u32>());
            assert_eq!(context::deadline(), None);

            sleep(Duration::from_secs(2)).await;

            parent.cancel();

            sleep(Duration::from_secs(30)).await;
        })
        .await;

        assert_eq!(operation_result, Err(StopReason::Cancelled));
        assert_eq!(context::deadline(), parent.deadline());
    })
    .await;

    assert!(context::try_current().is_err());
}

#[tokio::test(start_paused = true)]
async fn without_cancellation_keeps_deadline_and_restores_cancelled_parent() {
    let parent = AsyncContext::new().with(17_u32).with_timeout(Duration::from_secs(1));

    parent.cancel();

    context::scope(parent.clone(), async {
        let operation_result = context::run_without_cancellation(async {
            assert!(!context::cancellation().is_cancelled());
            assert_eq!(context::deadline(), parent.deadline());

            sleep(Duration::from_secs(30)).await;
        })
        .await;

        assert_eq!(operation_result, Err(StopReason::DeadlineExceeded));
        assert!(context::cancellation().is_cancelled());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn nested_operations_restore_identity_and_observe_new_deadlines() {
    let outer = AsyncContext::new().with(1_u32);
    let inner = AsyncContext::new().with(2_u32);

    let operation_result = outer
        .run_with_timeout(async {
            let inner_id = inner.run_with_timeout(async { context::get::<u32>() }).await;

            assert_eq!(inner_id, Ok(inner.get::<u32>()));
            assert_eq!(context::get::<u32>(), outer.get::<u32>());

            context::set_timeout(Duration::from_secs(1));

            sleep(Duration::from_secs(30)).await;
        })
        .await;

    assert_eq!(operation_result, Err(StopReason::DeadlineExceeded));
    assert!(context::try_current().is_err());
}

#[tokio::test(start_paused = true)]
async fn free_runner_preserves_the_current_level_and_independent_cancellation_is_local() {
    let request = AsyncContext::new().with(9_u32);

    context::scope(request.clone(), async {
        let request_value = context::run_with_timeout(async { context::get::<u32>() }).await;

        assert_eq!(request_value, Ok(request.get::<u32>()));

        let cleanup_result = context::run_without_cancellation(async {
            context::current().cancel();

            sleep(Duration::from_secs(1)).await;
        })
        .await;

        assert_eq!(cleanup_result, Err(StopReason::Cancelled));
        assert!(!request.cancellation().is_cancelled());
    })
    .await;
}
