#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PG_TMP="$(mktemp -d /tmp/thoth-test-pg-XXXXXX)"
PG_PORT="${THOTH_TEST_PG_PORT:-55433}"

run_pg() {
  if command -v pg_ctl >/dev/null 2>&1; then
    "$@"
  else
    nix shell nixpkgs#postgresql_17 --command "$@"
  fi
}

run_cargo() {
  if command -v cargo >/dev/null 2>&1; then
    "$@"
  else
    nix shell nixpkgs#cargo nixpkgs#rustc --command "$@"
  fi
}

cleanup() {
  run_pg pg_ctl -D "$PG_TMP" -m immediate stop >/dev/null 2>&1 || true
  rm -rf "$PG_TMP"
}
trap cleanup EXIT

run_pg bash -c "
  initdb -D '$PG_TMP' -U thoth_user --auth=trust >/dev/null
  pg_ctl -D '$PG_TMP' -l '$PG_TMP/postgres.log' -o '-p $PG_PORT -k $PG_TMP' start
  createdb -h 127.0.0.1 -p $PG_PORT -U thoth_user thoth
"

export DATABASE_URL="postgresql://thoth_user@127.0.0.1:${PG_PORT}/thoth"

run_cargo cargo test --manifest-path "$REPO_ROOT/cli/Cargo.toml" -- "$@"
