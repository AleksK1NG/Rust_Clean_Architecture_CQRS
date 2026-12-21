use super::App;
use crate::config::load_config_from;
use crate::test_constants::{CONFIG_FILE, EXPECTED_WORKER_FAILURE, EXPECTED_WORKER_PANIC, PERMANENT_FAILURE, SERVICE_SETTINGS_ERROR, WORKER_PANIC};

#[tokio::test]
async fn worker_panic_requests_failed_shutdown() {
    let mut app = App::new(load_config_from(CONFIG_FILE).expect(SERVICE_SETTINGS_ERROR));

    app.background_tasks.spawn(async { panic!("{}", WORKER_PANIC) });

    let failure = app.wait_for_shutdown().await.expect_err(EXPECTED_WORKER_PANIC);

    assert!(failure.downcast_ref::<tokio::task::JoinError>().is_some_and(|error| error.is_panic()));
}

#[tokio::test]
async fn worker_error_reaches_service_boundary() {
    let mut app = App::new(load_config_from(CONFIG_FILE).expect(SERVICE_SETTINGS_ERROR));

    app.background_tasks.spawn(async { anyhow::bail!(PERMANENT_FAILURE) });

    let failure = app.wait_for_shutdown().await.expect_err(EXPECTED_WORKER_FAILURE);

    assert_eq!(failure.to_string(), PERMANENT_FAILURE);
}
