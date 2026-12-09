#!/bin/sh
# Installs the homelab core stack: docker compose up. Re-runnable.
set -eu
cd "$(dirname "$0")"

command -v docker >/dev/null 2>&1 || { echo "error: docker not found" >&2; exit 1; }
docker compose version >/dev/null 2>&1 || { echo "error: docker compose plugin not found" >&2; exit 1; }

if [ ! -f .env ]; then
  cp .env.example .env
  chmod 600 .env
  echo "Created an empty .env from .env.example."
  echo "Easiest: rm .env && ./setup-env.sh (generates every value), then run ./install.sh again."
  echo "Or fill in every REQUIRED value in .env yourself, then re-run."
  exit 1
fi

# A required value counts as missing when its line is absent, empty after
# stripping CR (CRLF files) or surrounding quotes — all three let a half-configured
# stack through a naive check.
missing=""
for v in WEB_USER WEB_PASSWORD AUTH_SECRET LITELLM_MASTER_KEY LITELLM_SALT_KEY POSTGRES_PASSWORD HERMES_DASHBOARD_BASIC_AUTH_USERNAME HERMES_DASHBOARD_BASIC_AUTH_PASSWORD HOMEPAGE_ALLOWED_HOSTS HONCHO_DB_PASSWORD HONCHO_MODEL HONCHO_EMBEDDING_MODEL HONCHO_PEER_NAME LANGFUSE_DB_PASSWORD LANGFUSE_CLICKHOUSE_PASSWORD LANGFUSE_REDIS_AUTH LANGFUSE_MINIO_PASSWORD LANGFUSE_NEXTAUTH_SECRET LANGFUSE_SALT LANGFUSE_ENCRYPTION_KEY LANGFUSE_PUBLIC_KEY LANGFUSE_SECRET_KEY LANGFUSE_INIT_USER_EMAIL LANGFUSE_INIT_USER_PASSWORD; do
  raw=$(grep -m1 "^${v}=" .env 2>/dev/null | tr -d '\r')
  val=${raw#*=}
  case "$val" in
    '"'*'"') val=${val#\"}; val=${val%\"} ;;
    "'"*"'") val=${val#\'}; val=${val%\'} ;;
  esac
  [ -n "$val" ] || missing="$missing $v"
done
[ -z "$missing" ] || {
  echo "error: these .env values are missing or empty:" >&2
  for m in $missing; do echo "  $m" >&2; done
  exit 1
}

mkdir -p hermes_wd
docker compose up -d --build

echo
echo "homelab   http://localhost:2023        (or your PUBLISH_PORT; sign in with WEB_USER/WEB_PASSWORD)"
echo "litellm   http://localhost:2023/litellm/ui   (first login: see docs/litellm.md)"
echo "hermes    http://localhost:2023/hermes/      (login: HERMES_DASHBOARD_BASIC_AUTH_* from .env)"
echo "langfuse  http://localhost:2023/langfuse     (login: LANGFUSE_INIT_USER_* from .env)"
echo
echo "Models and endpoints are added in the LiteLLM UI — nothing is hardcoded here."