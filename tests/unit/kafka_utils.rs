use crate::test_constants::{
    ENQUEUE_ERROR, INVALID_PID_MESSAGE, OTHER_FACILITY, PID_FACILITY, PID_RETRY_MESSAGE, RETRY_ERROR, RETRY_SUCCESS_ERROR, SHUTDOWN_ERROR,
};
use std::time::Duration;

use rdkafka::config::RDKafkaLogLevel::{Error, Info, Warning};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::{KafkaProducerContext, retry_until_success};

#[test]
fn first_startup_pid_retry_is_info_and_repeated_retry_is_warning() {
    let producer_context = KafkaProducerContext::new(Duration::from_secs(4));

    assert!(matches!(
        producer_context.log_level(Warning, PID_FACILITY, PID_RETRY_MESSAGE, Duration::ZERO),
        Info
    ));
    assert!(matches!(
        producer_context.log_level(Warning, PID_FACILITY, PID_RETRY_MESSAGE, Duration::from_secs(1)),
        Warning
    ));
}

#[test]
fn first_pid_retry_after_startup_is_warning() {
    let startup_window = Duration::from_secs(4);
    let producer_context = KafkaProducerContext::new(startup_window);

    assert!(matches!(
        producer_context.log_level(Warning, PID_FACILITY, PID_RETRY_MESSAGE, startup_window),
        Warning
    ));
}

#[test]
fn unrelated_messages_retain_their_log_level() {
    let producer_context = KafkaProducerContext::new(Duration::from_secs(4));

    assert!(matches!(
        producer_context.log_level(Warning, PID_FACILITY, INVALID_PID_MESSAGE, Duration::ZERO),
        Warning
    ));
    assert!(matches!(
        producer_context.log_level(Warning, OTHER_FACILITY, PID_RETRY_MESSAGE, Duration::ZERO),
        Warning
    ));
    assert!(matches!(
        producer_context.log_level(Error, PID_FACILITY, PID_RETRY_MESSAGE, Duration::ZERO),
        Error
    ));
    assert!(matches!(
        producer_context.log_level(Warning, PID_FACILITY, PID_RETRY_MESSAGE, Duration::ZERO),
        Info
    ));
}

#[tokio::test(start_paused = true)]
async fn retry_delay_grows_up_to_cap_and_stops_after_success() {
    let shutdown_token = CancellationToken::new();
    let mut attempt_times = Vec::new();

    assert!(
        retry_until_success(&shutdown_token, Duration::from_secs(2), Duration::from_secs(5), || {
            attempt_times.push(Instant::now());
            std::future::ready(if attempt_times.len() == 5 {
                Ok(())
            } else {
                Err(anyhow::anyhow!(RETRY_ERROR))
            })
        })
        .await
        .expect(RETRY_SUCCESS_ERROR)
    );

    for (attempt_pair, backoff_limit_seconds) in attempt_times.windows(2).zip([2, 4, 5, 5]) {
        let retry_delay = attempt_pair[1] - attempt_pair[0];
        let backoff_limit = Duration::from_secs(backoff_limit_seconds);

        assert!(
            (backoff_limit.div_f64(2.0)..=backoff_limit + Duration::from_millis(1)).contains(&retry_delay),
            "{retry_delay:?} exceeds jitter bounds for {backoff_limit:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn shutdown_during_backoff_does_not_call_operation_again() {
    let shutdown_token = CancellationToken::new();
    let mut attempt_count = 0;

    let (retry_result, ()) = tokio::join!(
        retry_until_success(&shutdown_token, Duration::from_secs(20), Duration::from_secs(20), || {
            attempt_count += 1;
            std::future::ready(Err(anyhow::anyhow!(RETRY_ERROR)))
        }),
        async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            shutdown_token.cancel();
        },
    );

    assert!(!retry_result.expect(SHUTDOWN_ERROR));
    assert_eq!(attempt_count, 1);
}

#[tokio::test(start_paused = true)]
async fn permanent_delivery_error_stops_before_another_attempt() {
    use rdkafka::error::{KafkaError, RDKafkaErrorCode};

    let shutdown_token = CancellationToken::new();
    let mut attempts = 0;

    let delivery_result = retry_until_success(&shutdown_token, Duration::from_secs(1), Duration::from_secs(2), || {
        attempts += 1;

        let delivery_error = KafkaError::MessageProduction(RDKafkaErrorCode::MessageSizeTooLarge);

        std::future::ready(if attempts == 1 {
            Err(anyhow::Error::new(delivery_error).context(ENQUEUE_ERROR))
        } else {
            Ok(())
        })
    })
    .await;

    assert!(delivery_result.is_err());
    assert_eq!(attempts, 1);
}
