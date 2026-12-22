#!/usr/bin/env bash
# Requires Docker for the disposable Postgres fixture.
set -euo pipefail
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
cd "$scratch"
export CARGO_TARGET_DIR="$scratch/target" FRICK_PORT=0
for storage in sqlite postgres; do
  frick init "$storage" --clients none --storage "$storage" --auth password >/dev/null
  (
    cd "$storage"
    frick dev --check | jq -e --arg db "$storage" '.ok and .accounts == 2 and .storage == $db'
    if [[ "$storage" == sqlite ]]; then
      frick dev --check | jq -e '.ok and .accounts == 2'
    fi
    if FRICK_ENV=production frick dev --check; then exit 1; fi
    git init -q
    git check-ignore .frick/local/credentials.json
  )
done
(cd sqlite && frick dev --profile redpanda --check | jq -e '.broker.roundTrip and (.broker.platformEventsConnected == false) and .stopped')
