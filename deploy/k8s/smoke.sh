#!/usr/bin/env bash
# Forward Orders temporarily. The extended scenario also needs the Billing stub.
set -euo pipefail

context="${K8S_PROFILE:-orders}"
namespace="${K8S_NS:-orders}"
port="${SMOKE_PORT:-28080}"
billing_port="${SMOKE_BILLING_PORT:-28091}"

forward_pids=()
cleanup() {
  for pid in "${forward_pids[@]}"; do kill "$pid" 2>/dev/null || true; done
}
trap cleanup EXIT

forward() {
  kubectl --context "$context" -n "$namespace" port-forward "svc/$1" "$2:8080" >/dev/null 2>&1 &
  forward_pids+=("$!")
  for _ in $(seq 1 30); do
    if curl -fs --max-time 1 -o /dev/null "http://127.0.0.1:$2/$3"; then return 0; fi
    sleep 0.5
  done
  printf 'Could not connect to svc/%s\n' "$1" >&2
  return 1
}

forward orders "$port" ready
if [ "${SMOKE_SEARCH:-false}" = true ]; then forward billing-mock "$billing_port" health; fi
BILLING_MOCK_URL="http://127.0.0.1:$billing_port" "$(dirname "$0")/../scripts/smoke.sh" "$port"
