#!/bin/sh
# Installs the homelab core stack: docker compose up. Strata is optional and is
# NOT touched here — see install-strata.sh. Re-runnable.
set -eu
cd "$(dirname "$0")"

command -v docker >/dev/null 2>&1 || { echo "error: docker not found" >&2; exit 1; }
docker compose version >/dev/null 2>&1 || { echo "error: docker compose plugin not found" >&2; exit 1; }

if [ ! -f .env ]; then
  cp .env.example .env
  chmod 600 .env
  echo "Created .env from .env.example. Fill in every REQUIRED value, then re-run."
  exit 1
fi

missing=$(awk -F= '
  /^(WEB_USER|WEB_PASSWORD|AUTH_SECRET|ADMIN_TOKEN|LITELLM_MASTER_KEY|LITELLM_SALT_KEY|POSTGRES_PASSWORD|HERMES_DASHBOARD_BASIC_AUTH_USERNAME|HERMES_DASHBOARD_BASIC_AUTH_PASSWORD|HOMEPAGE_ALLOWED_HOSTS)=/ {
    v = $0; sub(/^[^=]*=/, "", v); gsub(/^[ \t]+|[ \t]+$/, "", v);
    if (v == "") print $1
  }' .env)
[ -z "$missing" ] || { echo "error: these .env values are empty:" >&2; echo "$missing" >&2; exit 1; }

mkdir -p hermes_wd
docker compose up -d --build

echo
echo "homelab   http://localhost:2023        (or your PUBLISH_PORT; sign in with WEB_USER/WEB_PASSWORD)"
echo "litellm   http://localhost:2023/litellm/ui   (first login: see README 'LiteLLM UI accounts')"
echo "hermes    http://localhost:2023/hermes/      (login: HERMES_DASHBOARD_BASIC_AUTH_* from .env)"
echo
echo "Models and endpoints are added in the LiteLLM UI — nothing is hardcoded here."
echo "Strata is optional: run ./install-strata.sh if you want the control page."