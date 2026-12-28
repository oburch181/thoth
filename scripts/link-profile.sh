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

link_skills() {
  local profile_dir="$1"
  if [ -L "${profile_dir}/skills" ]; then
    rm "${profile_dir}/skills"
  fi
  mkdir -p "${profile_dir}/skills"
  for skill_dir in "${REPO_ROOT}/skills"/*/; do
    [ -d "${skill_dir}" ] || continue
    local skill_name
    skill_name="$(basename "${skill_dir}")"
    ln -sfn "${skill_dir%/}" "${profile_dir}/skills/${skill_name}"
  done
}

link_skills "${LOCAL_PROFILE}"
link_skills "${CLOUD_PROFILE}"

echo "Linked Hermes profiles:"
echo "  thoth-local -> ${LOCAL_PROFILE}"
echo "  thoth-cloud -> ${CLOUD_PROFILE}"
