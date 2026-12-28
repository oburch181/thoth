#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PID_FILE="/tmp/thoth-hermes-bridge.pid"

cd "${REPO_ROOT}"

if [ -f "${PID_FILE}" ]; then
  PID="$(cat "${PID_FILE}")"
  if kill -0 "${PID}" 2>/dev/null; then
    kill "${PID}"
    echo "Stopped Hermes bridge (PID ${PID})"
  fi
  rm -f "${PID_FILE}"
fi

docker compose down
