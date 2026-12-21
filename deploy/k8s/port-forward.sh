#!/usr/bin/env bash
# Use the same host ports as Docker Compose.
# Restart interrupted forwards after a rollout or failover. Ctrl+C stops all forwards.
# Stop Docker Compose first (make docker-down) to free the shared ports.
set -euo pipefail

CONTEXT="${K8S_PROFILE:-orders}"
NAMESPACE="${K8S_NS:-orders}"

# "<service> <local:remote> [<local:remote> ...]"
FORWARDS=(
  "orders 18080:8080"
  "orders-pg-rw 15432:5432"
  "orders-pg-pooler-rw 16432:5432"
  "catalog-mock 18090:8080"
  "billing-mock 18091:8080"
  "elasticsearch 19200:9200"
  "kibana 15601:5601"
  "grafana 13000:3000"
  "prometheus 19090:9090"
  "jaeger 16687:16686"
  "tempo 13200:3200"
  "loki 13100:3100"
  "alloy 12345:12345"
  "otel-collector 14317:4317 14318:4318"
)

# Wait for the child process so the signal handler can stop kubectl.
forward_service() {
  local service="$1"
  shift
  local kubectl_pid=""

  trap 'kill "$kubectl_pid" 2>/dev/null; exit 0' TERM

  while true; do
    kubectl --context "$CONTEXT" -n "$NAMESPACE" port-forward "svc/$service" "$@" >/dev/null 2>&1 &
    kubectl_pid=$!
    wait "$kubectl_pid" || true
    sleep 1
  done
}

trap 'kill $(jobs -p) 2>/dev/null; exit 0' INT TERM EXIT

for forward in "${FORWARDS[@]}"; do
  read -r -a args <<<"$forward"
  forward_service "${args[@]}" &
  printf 'svc/%-26s → localhost:%s\n' "${args[0]}" "$(printf '%s ' "${args[@]:1}" | sed -E 's/:[0-9]+ / /g')"
done

echo
echo "Swagger      http://localhost:18080/swagger-ui"
echo "Grafana      http://localhost:13000"
echo "Prometheus   http://localhost:19090/targets"
echo "Jaeger       http://localhost:16687"
echo "Kibana       http://localhost:15601"
echo "Press Ctrl+C to stop all port forwarding"

wait
