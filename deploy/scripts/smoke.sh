#!/usr/bin/env bash
# Exercise checkout. SMOKE_SEARCH=true also covers lost replies, refunds and search.
set -euo pipefail

base="http://127.0.0.1:${1:-8080}"
customer="$(uuidgen | tr '[:upper:]' '[:lower:]')"

request() {
  curl -fsS --max-time 5 "$@"
}

create_order() {
  request -X POST "$base/api/v1/orders" \
    -H 'Content-Type: application/json' \
    -d "{\"customer_id\":\"$customer\",\"sales_channel\":\"web\",\"fulfillment_method\":\"pickup\",\"recipient\":{\"first_name\":\"Avery\",\"last_name\":\"Example\",\"email\":\"avery@example.test\",\"phone\":\"+14155550142\"},\"items\":[{\"product_id\":\"10000000-0000-4000-8000-000000000001\",\"quantity\":2}]}"
}

command_order() {
  request -X POST "$base/api/v1/orders/$1/$2"
}

await_order() {
  local order_id="$1" status="$2"
  for _ in $(seq 1 60); do
    if request "$base/api/v1/orders/$order_id" | jq -e --arg status "$status" '.status == $status' >/dev/null; then
      return 0
    fi
    sleep 0.5
  done
  printf 'Order %s did not reach status %s\n' "$order_id" "$status" >&2
  return 1
}

set_disconnect() {
  local url="${BILLING_MOCK_URL:-http://127.0.0.1:18091}"
  request -X PUT -H 'Content-Type: application/json' -d '{"disconnect":true}' "$url/scenarios/$1/$2" >/dev/null
}

ready=false
for _ in $(seq 1 60); do
  if curl -fs --max-time 1 -o /dev/null "$base/ready"; then
    ready=true
    break
  fi
  sleep 0.5
done
if [ "$ready" != true ]; then
  printf 'Service not ready at %s\n' "$base" >&2
  exit 1
fi

order="$(create_order | jq -er 'select(.status == "created" and .total == "3453.84").id')"
command_order "$order" confirm | jq -e '.status == "confirmed"' >/dev/null
payment="$(command_order "$order" pay | jq -er 'select(.kind == "payment").id')"
test "$(curl -sS --max-time 5 -o /dev/null -w '%{http_code}' -X POST "$base/api/v1/orders/$order/pay")" = 409
await_order "$order" paid
request "$base/api/v1/orders/$order/operations/$payment" | jq -e '.status == "succeeded"' >/dev/null
command_order "$order" complete | jq -e '.status == "completed"' >/dev/null
request "$base/api/v1/orders?customer_id=$customer&active_only=true" | jq -e 'length == 0' >/dev/null
printf 'Order %s paid and completed\n' "$order"

if [ "${SMOKE_SEARCH:-false}" = true ]; then
  refundable="$(create_order | jq -er '.id')"
  command_order "$refundable" confirm >/dev/null
  if [ "${SMOKE_DISCONNECT:-true}" = true ]; then set_disconnect "$refundable" payment; fi
  command_order "$refundable" pay >/dev/null
  await_order "$refundable" paid
  if [ "${SMOKE_DISCONNECT:-true}" = true ]; then set_disconnect "$refundable" refund; fi
  refund="$(command_order "$refundable" cancel | jq -er 'select(.kind == "refund").id')"
  await_order "$refundable" cancelled
  request "$base/api/v1/orders/$refundable/operations/$refund" | jq -e '.status == "succeeded"' >/dev/null

  for _ in $(seq 1 60); do
    if request --get --data-urlencode 'query=MacBook Pro' --data 'status=cancelled' "$base/api/v1/orders/search" |
        jq -e --arg id "$refundable" 'any(.orders[]; .id == $id and .status == "cancelled")' >/dev/null; then
      printf 'Order %s refunded and found in Elasticsearch\n' "$refundable"
      exit 0
    fi
    sleep 0.5
  done
  printf 'Order %s not found in Elasticsearch\n' "$refundable" >&2
  exit 1
fi
