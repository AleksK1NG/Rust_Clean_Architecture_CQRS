#!/bin/sh
set -eu

writer=pg-node-1
if [ -f /var/lib/orders-postgres/writer ]; then
    writer=$(cat /var/lib/orders-postgres/writer)
fi
case "$writer" in
    pg-node-1|pg-node-2) ;;
    *) echo "PostgreSQL writer is unavailable or switching: $writer" >&2; exit 1 ;;
esac

sed "s/@WRITER@/$writer/g" /etc/pgbouncer/pgbouncer.ini >/tmp/orders-pgbouncer.ini
exec /usr/bin/pgbouncer /tmp/orders-pgbouncer.ini
