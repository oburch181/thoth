#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PID_FILE="/tmp/thoth-hermes-bridge.pid"
LOG_FILE="/tmp/thoth-hermes-bridge.log"
UI_ONLY=false

if [ "${1:-}" = "--ui-only" ]; then
  UI_ONLY=true
fi

cd "${REPO_ROOT}"

export PATH="${HOME}/.local/bin:${PATH}"

if [ "${UI_ONLY}" = false ]; then
  missing=0
  for bin in hermes thoth uvx; do
    if ! command -v "${bin}" >/dev/null 2>&1; then
      echo "error: '${bin}' was not found on PATH." >&2
      missing=1
    fi
  done
  if [ "${missing}" -ne 0 ]; then
    echo "Install the missing prerequisite(s) above (see README.md), or run './scripts/start.sh --ui-only' to start only the database and viewer." >&2
    exit 1
  fi
fi

if [ ! -f "${REPO_ROOT}/.env" ]; then
  cp -n "${REPO_ROOT}/.env.example" "${REPO_ROOT}/.env"
fi

docker compose up -d

if [ "${UI_ONLY}" = false ]; then
  if [ -f "${PID_FILE}" ] && kill -0 "$(cat "${PID_FILE}")" 2>/dev/null; then
    echo "Hermes bridge already running (PID $(cat "${PID_FILE}"))"
  else
    nohup python3 "${REPO_ROOT}/scripts/hermes-bridge.py" > "${LOG_FILE}" 2>&1 &
    echo $! > "${PID_FILE}"
    echo "Started Hermes bridge (PID $(cat "${PID_FILE}"), log: ${LOG_FILE})"
  fi
fi

echo ""
echo "Thoth UI: http://127.0.0.1:3000"
