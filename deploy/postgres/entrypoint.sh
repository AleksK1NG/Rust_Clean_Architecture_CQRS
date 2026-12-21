#!/usr/bin/env bash
# An existing data directory determines the role, subject to the persisted writer selection.
set -euo pipefail

writer=pg-node-1
writer_file=/var/lib/orders-postgres/writer
if [[ -f "$writer_file" ]]; then
    writer=$(cat "$writer_file")
fi
case "$writer" in
    pg-node-1|pg-node-2|switching:pg-node-1|switching:pg-node-2) ;;
    *) echo "Invalid PostgreSQL writer state: $writer" >&2; exit 1 ;;
esac
writer=${writer#switching:}

if [[ -s "$PGDATA/PG_VERSION" ]]; then
    if [[ "$PG_NODE" != "$writer" && ! -f "$PGDATA/standby.signal" ]]; then
        echo "$PG_NODE is fenced. Run make pg-rejoin to rebuild it as a standby." >&2
        exit 1
    fi
    exec docker-entrypoint.sh postgres "$@"
fi

if [[ "$PG_NODE" == "$writer" ]]; then
    if [[ -f "$writer_file" ]]; then
        echo "$PG_NODE has no database files for the recorded writer. Restore its data or use a fresh demo project." >&2
        exit 1
    fi
    exec docker-entrypoint.sh postgres "$@"
fi

install -d -o postgres -g postgres -m 700 "$PGDATA"

export PGCONNECT_TIMEOUT=2
until [[ "$(PGPASSWORD="$POSTGRES_PASSWORD" psql -h "$PEER_NODE" -U "$POSTGRES_USER" -d "$POSTGRES_DB" -Atqc 'SELECT NOT pg_is_in_recovery()' 2>/dev/null)" == t ]]; do
    echo "Waiting for writable PostgreSQL on $PEER_NODE"
    sleep 1
done

PGPASSWORD="$REPLICATION_PASSWORD" psql -h "$PEER_NODE" -U replicator -d postgres -v ON_ERROR_STOP=1 -qtAc \
    "SELECT pg_create_physical_replication_slot('${REPLICA_SLOT}')
     WHERE NOT EXISTS (SELECT 1 FROM pg_replication_slots WHERE slot_name = '${REPLICA_SLOT}')" >/dev/null

PGPASSWORD="$REPLICATION_PASSWORD" gosu postgres pg_basebackup \
    -h "$PEER_NODE" -U replicator -D "$PGDATA" -R -X stream -S "$REPLICA_SLOT" --checkpoint=fast

exec gosu postgres postgres "$@"
