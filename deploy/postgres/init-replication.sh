#!/usr/bin/env bash
# Performed once at initdb primary (docker-entrypoint-initdb.d): a role for streaming replication.
# Slots are created by the replica itself before basebackup (deploy/postgres/entrypoint.sh), replicator access is created in pg_hba.conf.
set -euo pipefail

psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" <<SQL
CREATE ROLE replicator WITH REPLICATION LOGIN PASSWORD '${REPLICATION_PASSWORD}';
SQL
