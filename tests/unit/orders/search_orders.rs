use super::SearchOrdersQuery;
use crate::test_constants::{BLANK_QUERY, INCLUSIVE_LIMIT_ERROR, PADDED_SEARCH_QUERY, QUERY_CHARACTER, SEARCH_QUERY, VALID_FILTER_ERROR};

#[test]
fn search_normalizes_text_and_checks_bounds() {
    let mut search_orders_query = SearchOrdersQuery {
        query: Some(PADDED_SEARCH_QUERY.into()),
        status: None,
        from: None,
        to: None,
        limit: None,
        ..Default::default()
    };

    let limit = search_orders_query.validate_and_normalize(50).expect(VALID_FILTER_ERROR);

    assert_eq!(limit, 50);
    assert_eq!(search_orders_query.query.as_deref(), Some(SEARCH_QUERY));

    for invalid_text in [BLANK_QUERY.to_owned(), QUERY_CHARACTER.repeat(257)] {
        search_orders_query.query = Some(invalid_text);

        assert!(search_orders_query.validate_and_normalize(50).is_err());
    }

    search_orders_query.query = Some(QUERY_CHARACTER.repeat(256));
    search_orders_query.limit = Some(50);

    assert_eq!(search_orders_query.validate_and_normalize(50).expect(INCLUSIVE_LIMIT_ERROR), 50);

    for invalid_limit in [0, 51] {
        search_orders_query.limit = Some(invalid_limit);

        assert!(search_orders_query.validate_and_normalize(50).is_err());
    }

    search_orders_query.limit = None;
    search_orders_query.from = Some(chrono::Utc::now());
    search_orders_query.to = Some(chrono::DateTime::UNIX_EPOCH);

    assert!(search_orders_query.validate_and_normalize(50).is_err());
}

#[test]
fn invalid_ranges_sorting_and_page_windows_are_rejected() {
    for mut filters in [
        SearchOrdersQuery {
            page: Some(0),
            ..Default::default()
        },
        SearchOrdersQuery {
            page: Some(101),
            ..Default::default()
        },
        SearchOrdersQuery {
            sort_by: Some("price".into()),
            ..Default::default()
        },
        SearchOrdersQuery {
            min_quantity: Some(2.try_into().unwrap()),
            max_quantity: Some(1.try_into().unwrap()),
            ..Default::default()
        },
        SearchOrdersQuery {
            min_total: Some(2.try_into().unwrap()),
            max_total: Some(1.try_into().unwrap()),
            ..Default::default()
        },
    ] {
        assert!(filters.validate_and_normalize(100).is_err());
    }

    let filters = SearchOrdersQuery {
        cursor: Some("invalid".into()),
        ..Default::default()
    };

    assert!(filters.after().is_err());
}
