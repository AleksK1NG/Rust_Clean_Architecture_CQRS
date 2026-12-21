#!/usr/bin/env bash
# Manual failover for the local Compose demo. Applications keep the same PgBouncer address.
set -euo pipefail

project=${COMPOSE_PROJECT_NAME:-rust_clean_orders}
state_dir=${ORDERS_PG_STATE_DIR:-./.postgres-state/$project}
writer_file=$state_dir/writer
compose=(docker compose --project-name "$project")

other_node() {
    case "$1" in
        pg-node-1) echo pg-node-2 ;;
        pg-node-2) echo pg-node-1 ;;
        *) echo "Invalid PostgreSQL node: $1" >&2; return 1 ;;
    esac
}

sql() {
    local node=$1
    shift
    "${compose[@]}" exec -T "$node" psql -U orders -d orders -v ON_ERROR_STOP=1 -Atqc "$1"
}

write_state() {
    printf '%s\n' "$1" > "$writer_file.tmp"
    mv "$writer_file.tmp" "$writer_file"
}

failover() {
    local source target
    case "$writer" in
        switching:*)
            target=${writer#switching:}
            source=$(other_node "$target")
            ;;
        *)
            source=$writer
            target=$(other_node "$source")
            if [[ "$(sql "$target" 'SELECT pg_is_in_recovery()')" != t ]]; then
                echo "$target must be running as a standby before failover." >&2
                return 1
            fi
            write_state "switching:$target"
            ;;
    esac

    "${compose[@]}" stop pgbouncer "$source"
    case "$(sql "$target" 'SELECT pg_is_in_recovery()')" in
        t) [[ "$(sql "$target" 'SELECT pg_promote(true, 60)')" == t ]] ;;
        f) ;;
        *) return 1 ;;
    esac
    [[ "$(sql "$target" "SELECT NOT pg_is_in_recovery() AND current_setting('transaction_read_only') = 'off'")" == t ]]
    write_state "$target"

    "${compose[@]}" up -d --wait --no-deps pgbouncer
    echo "$target is primary. Run make pg-rejoin to rebuild $source as a standby."
}

rejoin() {
    local standby volume
    standby=$(other_node "$writer")
    [[ "$(sql "$writer" "SELECT NOT pg_is_in_recovery() AND current_setting('transaction_read_only') = 'off'")" == t ]]

    if [[ "$(sql "$standby" 'SELECT pg_is_in_recovery()' 2>/dev/null)" == t ]]; then
        echo "$standby is already a standby."
        return
    fi

    "${compose[@]}" rm -sf "$standby"
    volume="${project}_${standby}-data"
    if [[ "$(docker volume ls --quiet --filter "name=^$volume$")" == "$volume" ]]; then
        docker volume rm "$volume"
    fi
    "${compose[@]}" up -d --wait --no-deps "$standby"
    [[ "$(sql "$standby" 'SELECT pg_is_in_recovery()')" == t ]]
}

mkdir -p "$state_dir"
if ! mkdir "$state_dir/lock" 2>/dev/null; then
    echo "Another PostgreSQL operation holds $state_dir/lock." >&2
    exit 1
fi
trap 'rmdir "$state_dir/lock"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

writer=pg-node-1
if [[ -f "$writer_file" ]]; then
    writer=$(cat "$writer_file")
fi
case "${1:-}" in
    failover) failover ;;
    rejoin) rejoin ;;
    *) echo "Usage: $0 failover|rejoin" >&2; exit 2 ;;
esac
