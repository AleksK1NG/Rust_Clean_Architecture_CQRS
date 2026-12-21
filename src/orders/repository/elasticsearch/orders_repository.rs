//! Versioned order snapshots in Elasticsearch.

use super::constants::{ERROR_FIELD, ERROR_TYPE_FIELD, INDEX_ALREADY_EXISTS_ERROR, INDEX_SETTINGS, REPLICA_COUNT_SETTING, SEARCH_SERVICE, SHARD_COUNT_SETTING};
use std::time::Duration;

use anyhow::Context;
use async_trait::async_trait;
use elasticsearch::auth::Credentials;
use elasticsearch::cert::{Certificate, CertificateValidation};
use elasticsearch::http::StatusCode;
use elasticsearch::http::transport::{MultiNodeConnectionPool, TransportBuilder};
use elasticsearch::indices::IndicesCreateParts;
use elasticsearch::params::VersionType;
use elasticsearch::{Elasticsearch, IndexParts, SearchParts};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::config::ElasticsearchConfig;
use crate::orders::domain::OrderSearchProjection;
use crate::orders::ports::{OrderProjectionRepository, OrderSearchRepository};
use crate::orders::usecase::{OrdersError, SearchOrdersQuery, SearchResults};

/// Elasticsearch adapter for order snapshots.
pub struct OrdersElasticsearchRepository {
    client: Elasticsearch,
    index: String,
    definition: Value,
}

impl OrdersElasticsearchRepository {
    /// Collects a lazy client and an index description.
    pub fn new(elasticsearch_config: &ElasticsearchConfig) -> anyhow::Result<Self> {
        let cluster_endpoints = elasticsearch_config
            .urls
            .iter()
            .map(|cluster_endpoint| crate::orders::client::service_endpoint(cluster_endpoint))
            .collect::<anyhow::Result<Vec<_>>>()?;
        let mut cluster_transport = TransportBuilder::new(MultiNodeConnectionPool::round_robin(cluster_endpoints, None))
            .timeout(Duration::from_millis(elasticsearch_config.request_timeout_ms));

        if let (Some(username), Some(password)) = (&elasticsearch_config.username, &elasticsearch_config.password) {
            cluster_transport = cluster_transport.auth(Credentials::Basic(username.clone(), password.clone()));
        }

        if let Some(api_key) = &elasticsearch_config.api_key {
            cluster_transport = cluster_transport.auth(Credentials::EncodedApiKey(api_key.clone()));
        }

        if let Some(ca_certificate_path) = &elasticsearch_config.ca_cert_path {
            let ca_certificate_pem = std::fs::read(ca_certificate_path).with_context(|| format!("read Elasticsearch CA from {ca_certificate_path}"))?;
            cluster_transport = cluster_transport.cert_validation(CertificateValidation::Full(Certificate::from_pem(&ca_certificate_pem)?));
        }

        let mut index_definition: Value = serde_json::from_str(include_str!("../../../../config/elasticsearch/orders.json"))?;

        if let Some(shard_count) = elasticsearch_config.number_of_shards {
            index_definition[INDEX_SETTINGS][SHARD_COUNT_SETTING] = json!(shard_count);
        }
        if let Some(replica_count) = elasticsearch_config.number_of_replicas {
            index_definition[INDEX_SETTINGS][REPLICA_COUNT_SETTING] = json!(replica_count);
        }

        Ok(Self {
            client: Elasticsearch::new(cluster_transport.build()?),
            index: elasticsearch_config.orders_index.clone(),
            definition: index_definition,
        })
    }

    /// Creates an index or confirms that another instance has already created it.
    pub async fn ensure_index(&self) -> Result<(), OrdersError> {
        let create_index_response = self
            .client
            .indices()
            .create(IndicesCreateParts::Index(&self.index))
            .body(&self.definition)
            .send()
            .await
            .map_err(search_error)?;
        let http_status = create_index_response.status_code();
        if http_status.is_success() {
            return Ok(());
        }

        let create_index_response_body: Value = create_index_response.json().await.map_err(search_error)?;
        // Tolerate concurrent index creation only when Elasticsearch confirms the index already exists.
        if http_status == StatusCode::BAD_REQUEST && create_index_response_body[ERROR_FIELD][ERROR_TYPE_FIELD] == INDEX_ALREADY_EXISTS_ERROR {
            return Ok(());
        }

        Err(search_error(anyhow::anyhow!(
            "create index returned {http_status}: {create_index_response_body}"
        )))
    }
}

/// Preserve the Elasticsearch failure for logging at the HTTP boundary.
fn search_error(error: impl Into<anyhow::Error>) -> OrdersError {
    OrdersError::dependency(SEARCH_SERVICE, error)
}

#[async_trait]
impl OrderProjectionRepository for OrdersElasticsearchRepository {
    /// Apply a snapshot only when its order revision advances the indexed document.
    #[tracing::instrument(
        name = "OrderSearchRepository.index_order",
        skip_all,
        fields(order_id = %order_search_projection.order().id(), version = order_search_projection.order().version().revision())
    )]
    async fn index_order(&self, order_search_projection: &OrderSearchProjection) -> Result<(), OrdersError> {
        let order = order_search_projection.order();
        let document_id = order.id().to_string();

        let index_order_response = self
            .client
            .index(IndexParts::IndexId(&self.index, &document_id))
            .version(order.version().revision())
            .version_type(VersionType::External)
            .body(order_search_projection)
            .send()
            .await
            .map_err(search_error)?;

        let http_status = index_order_response.status_code();
        // An external version conflict means the index already holds this revision or a newer one.
        if http_status.is_success() || http_status == StatusCode::CONFLICT {
            return Ok(());
        }

        Err(search_error(anyhow::anyhow!("index order returned {http_status}")))
    }
}

#[async_trait]
impl OrderSearchRepository for OrdersElasticsearchRepository {
    #[tracing::instrument(name = "OrderSearchRepository.search_orders", skip_all)]
    async fn search_orders(&self, search_filter: &SearchOrdersQuery, search_limit: u32) -> Result<SearchResults, OrdersError> {
        let search_request_body = search_body(search_filter, search_limit)?;

        let search_http_response = self.client.search(SearchParts::Index(&[&self.index])).body(search_request_body).send().await.map_err(search_error)?;
        if !search_http_response.status_code().is_success() {
            return Err(search_error(anyhow::anyhow!("search orders returned {}", search_http_response.status_code())));
        }

        let search_response: SearchResponse = search_http_response.json().await.map_err(search_error)?;

        Ok(SearchResults {
            orders: search_response.hits.hits.into_iter().map(|search_hit| search_hit.source).collect(),
            total: search_response.hits.total.map(|count| count.value),
        })
    }
}

#[derive(Deserialize)]
struct SearchResponse {
    hits: SearchHits,
}

#[derive(Deserialize)]
struct TotalHits {
    value: u64,
}

#[derive(Deserialize)]
struct SearchHits {
    total: Option<TotalHits>,
    hits: Vec<SearchHit>,
}

#[derive(Deserialize)]
struct SearchHit {
    #[serde(rename = "_source")]
    source: OrderSearchProjection,
}

fn term(filters: &mut Vec<Value>, field: &str, expected: impl serde::Serialize) {
    let expected = json!(expected);
    if !expected.is_null() {
        filters.push(json!({"term": {(field): expected}}));
    }
}

fn range<T: serde::Serialize>(filters: &mut Vec<Value>, field: &str, lower: Option<T>, upper: Option<T>) {
    let mut bounds = Map::new();
    if let Some(minimum) = lower {
        bounds.insert("gte".into(), json!(minimum));
    }

    if let Some(maximum) = upper {
        bounds.insert("lte".into(), json!(maximum));
    }

    if !bounds.is_empty() {
        filters.push(json!({"range": {(field): bounds}}));
    }
}

fn search_body(filters: &SearchOrdersQuery, limit: u32) -> Result<Value, OrdersError> {
    let mut orders = Vec::new();
    term(&mut orders, "id", filters.order_id);
    term(&mut orders, "order_number", &filters.order_number);
    term(&mut orders, "customer_id", filters.customer_id);
    term(&mut orders, "status", filters.status);
    term(&mut orders, "currency", &filters.currency);
    term(&mut orders, "sales_channel", filters.sales_channel);
    term(&mut orders, "fulfillment_method", filters.fulfillment_method);

    range(&mut orders, "total", filters.min_total, filters.max_total);
    range(&mut orders, "created_at", filters.from, filters.to);
    range(&mut orders, "updated_at", filters.updated_from, filters.updated_to);

    let mut items = Vec::new();
    term(&mut items, "items.product_id", filters.product_id);
    term(&mut items, "items.sku", &filters.sku);
    term(&mut items, "items.title.keyword", &filters.title);
    term(&mut items, "items.brand", &filters.brand);
    term(&mut items, "items.category", &filters.category);

    range(&mut items, "items.quantity", filters.min_quantity, filters.max_quantity);
    range(&mut items, "items.unit_price", filters.min_unit_price, filters.max_unit_price);

    if let Some(query) = &filters.query {
        items.push(json!({
            "multi_match": {
                "query": query,
                "fields": ["items.title", "items.description", "items.model"],
                "type": "phrase_prefix"
            }
        }));
    }

    if !items.is_empty() {
        orders.push(json!({"nested": {"path": "items", "query": {"bool": {"filter": items}}}}));
    }

    let sort_field = filters.sort_by.as_deref().unwrap_or("created_at");
    let direction = filters.sort_order.as_deref().unwrap_or("desc");
    let mut body = json!({
        "query": {"bool": {"filter": orders}},
        "sort": [{(sort_field): direction}, {"id": "asc"}],
        "track_total_hits": filters.page.is_some(),
        "size": limit
    });

    if let Some(page) = filters.page {
        body["from"] = json!((page - 1) * limit);
    } else if let Some((timestamp, id)) = filters.after()? {
        body["search_after"] = json!([timestamp, id]);
    }

    Ok(body)
}
