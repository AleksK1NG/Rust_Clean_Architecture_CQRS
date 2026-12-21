# Order search for support

Enable the search profile with `make docker-up-search`. Use a clean project for this version of the demo. Old documents and events lack the required checkout fields.

Both methods return the commercial snapshot with every purchased line. Recipient and destination data live only in PostgreSQL. Read [the illustrated walkthrough](../README.md#search-the-index) for actual responses.

| Method | Parameters | Response |
| --- | --- | --- |
| `GET /api/v1/orders/search` | `limit`, optional `cursor` | `orders` and `next_cursor` (null at the end) |
| `GET /api/v1/orders/search/page` | `limit`, `page` starting at 1 | `orders`, `page` and exact `total` |

Use decimal USD strings for HTTP prices and totals. For example, `min_unit_price=1599.00` becomes the inclusive integer bound `159900` in Elasticsearch. Negative values, overflow and more than two decimal places return HTTP 400. The numbered page's top-level `total` counts orders.

Keep the limit, filters and sort unchanged when continuing with a cursor. The configured default and maximum limit is 100. Numbered requests require `page × limit <= 10000`. The index is live, so updates may move hits between pages.

| Shared filters | Meaning |
| --- | --- |
| `query` | Phrase prefix in title, description or model |
| `order_id`, `order_number`, `customer_id`, `status`, `currency` | Exact order filters |
| `sales_channel`, `fulfillment_method` | web, mobile or store and pickup or courier |
| `product_id`, `sku`, `title`, `brand`, `category` | Exact values on one purchased line |
| `min_total`, `max_total` | Inclusive total in USD including shipping and tax |
| `min_unit_price`, `max_unit_price` | Discounted unit price before tax in USD |
| `min_quantity`, `max_quantity` | Inclusive unit count on the matching line |
| `from`, `to`, `updated_from`, `updated_to` | Inclusive creation and update timestamps in RFC 3339 |
| `sort_by`, `sort_order` | created_at or updated_at, asc or desc. Default is created_at desc followed by id asc. |

```bash
url=http://127.0.0.1:18080/api/v1/orders/search
curl -fsSG "$url" --data-urlencode 'query=noise cancellation' --data limit=5
curl -fsSG "$url/page" --data brand=Apple --data category=Laptops --data page=1
```

The [strict mapping](../config/elasticsearch/orders.json) keeps all item conditions in one nested query. A cheap accessory cannot satisfy a laptop price filter. Each serialized line is capped at 16 KiB, so 50 lines take at most 800 KiB before the order envelope and headers. Keep the limits of the producer, broker and retry topics aligned.

The outbox relay publishes snapshots to Kafka and the primary consumer indexes them. The retry consumer applies a delay with jitter. Invalid messages and exhausted retries go to the dead-letter queue. Consumers commit offsets only after successful indexing or successful publication to the retry topic or dead-letter queue. [Index mapping](../config/elasticsearch/orders.json)

The external Elasticsearch document version matches the PostgreSQL order version. A version conflict (`409`) indicates that Elasticsearch already has an equal or newer version. Direct order lookups read PostgreSQL. Search results can lag.

Enable search with `APP__ELASTICSEARCH__ENABLED=true`. To rebuild an index from Kafka, use a fresh consumer group and retain sufficient history in the main topic. If older events have expired, seed the new index with authoritative snapshots from PostgreSQL before relying on its results.

## When forwarding fails

Temporary errors on retry or dead-letter publication use exponential backoff with jitter. Oversized records or batches, invalid topics and denied topic authorization stop the consumer. Orders logs the source topic, partition, offset and destination and shuts down with a failure code without committing the failed record.

Check broker and topic limits, permissions and topic names before restarting. Allow room for forwarding headers. Keep the consumer group unchanged so the record can be replayed. Automatic restarts can repeat the failure until its cause is corrected.
