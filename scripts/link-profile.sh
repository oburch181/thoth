#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PROFILES_DIR="${HOME}/.hermes/profiles"

LOCAL_PROFILE="${PROFILES_DIR}/thoth-local"
CLOUD_PROFILE="${PROFILES_DIR}/thoth-cloud"

mkdir -p "${LOCAL_PROFILE}" "${CLOUD_PROFILE}"

ln -sfn "${REPO_ROOT}/hermes/config.local.yaml" "${LOCAL_PROFILE}/config.yaml"
ln -sfn "${REPO_ROOT}/hermes/config.cloud.yaml" "${CLOUD_PROFILE}/config.yaml"

ln -sfn "${REPO_ROOT}/hermes/soul.md" "${LOCAL_PROFILE}/SOUL.md"
ln -sfn "${REPO_ROOT}/hermes/soul.md" "${CLOUD_PROFILE}/SOUL.md"

ln -sfn "${REPO_ROOT}/skills" "${LOCAL_PROFILE}/skills"
ln -sfn "${REPO_ROOT}/skills" "${CLOUD_PROFILE}/skills"

echo "Linked Hermes profiles:"
echo "  thoth-local -> ${LOCAL_PROFILE}"
echo "  thoth-cloud -> ${CLOUD_PROFILE}"
