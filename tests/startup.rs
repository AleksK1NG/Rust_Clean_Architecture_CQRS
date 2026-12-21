#[path = "startup/constants.rs"]
mod constants;

use self::constants::{
    CONFIG_ARGUMENT, CONFIG_FAILURE_MESSAGE, ENV_FALSE, ENV_TRUE, LOOPBACK_HOST, MIGRATIONS_HOST_ENV, MIGRATIONS_PORT_ENV, MISSING_CONFIG_PATH_ERROR,
    NON_BLOCKING_ENV, OTEL_ENABLED_ENV, SERVICE_FAILURE_MESSAGE, START_BINARY_ERROR, START_WITH_INVALID_DB_ERROR, UNAVAILABLE_PORT,
};
use std::path::Path;
use std::process::Command;

use uuid::Uuid;

#[test]
fn service_exits_with_error_when_config_is_missing() {
    let missing_config = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("missing-config-{}.yaml", Uuid::now_v7()));
    let service_output = Command::new(env!("CARGO_BIN_EXE_orders_service"))
        .arg(CONFIG_ARGUMENT)
        .arg(&missing_config)
        .output()
        .expect(START_BINARY_ERROR);

    assert_eq!(service_output.status.code(), Some(1));
    let service_stderr = String::from_utf8_lossy(&service_output.stderr);
    assert!(service_stderr.contains(CONFIG_FAILURE_MESSAGE), "{service_stderr}");
    assert!(
        service_stderr.contains(missing_config.to_str().expect(MISSING_CONFIG_PATH_ERROR)),
        "{service_stderr}"
    );
}

#[test]
fn non_blocking_logger_flushes_startup_failure() {
    let service_output = Command::new(env!("CARGO_BIN_EXE_orders_service"))
        .env(NON_BLOCKING_ENV, ENV_TRUE)
        .env(OTEL_ENABLED_ENV, ENV_FALSE)
        .env(MIGRATIONS_HOST_ENV, LOOPBACK_HOST)
        .env(MIGRATIONS_PORT_ENV, UNAVAILABLE_PORT)
        .output()
        .expect(START_WITH_INVALID_DB_ERROR);

    let logs = String::from_utf8_lossy(&service_output.stdout);

    assert_eq!(service_output.status.code(), Some(1));
    assert!(logs.contains(SERVICE_FAILURE_MESSAGE), "{logs}");
}
