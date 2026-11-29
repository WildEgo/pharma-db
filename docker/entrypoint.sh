#!/bin/sh
# Entrypoint for pharma-db container.
#
# The application automatically runs schema migrations and seeds data from the
# embedded seed catalog on first launch if the database is empty.
set -eu

DB_PATH="${DB_PATH:-/data/pharma.db}"

# Ensure data directory exists
mkdir -p "$(dirname "$DB_PATH")"

exec "$@"
