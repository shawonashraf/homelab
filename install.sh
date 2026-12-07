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
  echo "Created an empty .env from .env.example."
  echo "Easiest: rm .env && ./setup-env.sh (generates every value), then run ./install.sh again."
  echo "Or fill in every REQUIRED value in .env yourself, then re-run."
  exit 1
fi

# A required value counts as missing when its line is absent, empty after
# stripping CR (CRLF files) or surrounding quotes — all three let a half-configured
# stack through a naive check.
missing=""
for v in WEB_USER WEB_PASSWORD AUTH_SECRET ADMIN_TOKEN LITELLM_MASTER_KEY LITELLM_SALT_KEY POSTGRES_PASSWORD HERMES_DASHBOARD_BASIC_AUTH_USERNAME HERMES_DASHBOARD_BASIC_AUTH_PASSWORD HOMEPAGE_ALLOWED_HOSTS; do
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
# ByteRover memory binds. Docker would auto-create missing bind sources as
# root:root, and the byterover container runs as uid 10000 and writes there
# (brv settings, daemon state). On Linux the dirs must be owned/writable by
# that uid — best-effort chown when running as root; see docs/hermes.md.
mkdir -p data/byterover/tree data/byterover/data data/byterover/config
chown -R 10000:10000 data/byterover 2>/dev/null || true
docker compose up -d --build

echo
echo "homelab   http://localhost:2023        (or your PUBLISH_PORT; sign in with WEB_USER/WEB_PASSWORD)"
echo "litellm   http://localhost:2023/litellm/ui   (first login: see docs/litellm.md)"
echo "hermes    http://localhost:2023/hermes/      (login: HERMES_DASHBOARD_BASIC_AUTH_* from .env)"
echo
echo "Models and endpoints are added in the LiteLLM UI — nothing is hardcoded here."
echo "Strata is optional: run ./install-strata.sh if you want the control page."