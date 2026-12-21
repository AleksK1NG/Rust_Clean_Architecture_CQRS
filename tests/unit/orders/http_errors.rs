use super::{ApiError, IntoResponse, OrderError, OrdersError, StatusCode};

#[test]
fn checkout_errors_distinguish_unavailable_products_from_dependency_failures() {
    let diagnostic = "private upstream diagnostic";
    let cases = [
        (
            OrdersError::Domain(OrderError::ProductUnavailable),
            StatusCode::UNPROCESSABLE_ENTITY,
            "product_unavailable",
        ),
        (
            OrdersError::dependency("catalog", anyhow::anyhow!(diagnostic)),
            StatusCode::SERVICE_UNAVAILABLE,
            "dependency_unavailable",
        ),
        (
            OrdersError::internal(anyhow::anyhow!(diagnostic)),
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
        ),
    ];

    for (failure, expected_status, expected_code) in cases {
        let response = failure.into_response();

        let error = response.extensions().get::<ApiError>().unwrap();
        assert_eq!(response.status(), expected_status);
        assert_eq!(error.code, expected_code);
        assert!(!error.message.contains(diagnostic));
    }
}
