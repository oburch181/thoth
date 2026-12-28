#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PID_FILE="/tmp/thoth-hermes-bridge.pid"
LOG_FILE="/tmp/thoth-hermes-bridge.log"

cd "${REPO_ROOT}"

if [ ! -f "${REPO_ROOT}/.env" ]; then
  cp -n "${REPO_ROOT}/.env.example" "${REPO_ROOT}/.env"
fi

docker compose up -d

if [ -f "${PID_FILE}" ] && kill -0 "$(cat "${PID_FILE}")" 2>/dev/null; then
  echo "Hermes bridge already running (PID $(cat "${PID_FILE}"))"
else
  nohup python3 "${REPO_ROOT}/scripts/hermes-bridge.py" > "${LOG_FILE}" 2>&1 &
  echo $! > "${PID_FILE}"
  echo "Started Hermes bridge (PID $(cat "${PID_FILE}"), log: ${LOG_FILE})"
fi

echo ""
echo "Thoth UI: http://127.0.0.1:3000"
