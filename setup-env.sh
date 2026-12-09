#!/usr/bin/env bash
# Creates a filled-in .env from .env.example so ./install.sh can run as-is.
# Every required value is generated: secrets and passwords are random hex,
# usernames default to "admin" (change them in .env before installing if you
# want). Optional values (model pins, classifier, publish port) stay
# commented out.
#
# Refuses to overwrite an existing .env: LITELLM_SALT_KEY must never change
# once the stack has started. Re-run only after deleting .env.
set -eu
cd "$(dirname "$0")"

[ -f .env.example ] || { echo "error: .env.example not found" >&2; exit 1; }
if [ -e .env ]; then
  echo "error: .env already exists; not overwriting it." >&2
  echo "Delete it first if you really want a fresh one — but note" >&2
  echo "LITELLM_SALT_KEY must never change after the first start." >&2
  exit 1
fi

# N bytes of randomness as hex; openssl when present, /dev/urandom otherwise.
hex() {
  if command -v openssl >/dev/null 2>&1; then
    openssl rand -hex "$1"
  else
    od -An -tx1 -N"$1" /dev/urandom | tr -d ' \n'
  fi
}

web_user=admin
hermes_user=admin
web_password=$(hex 16)
auth_secret=$(hex 32)
litellm_master_key="sk-$(hex 16)"
litellm_salt_key=$(hex 32)
postgres_password=$(hex 16)
hermes_password=$(hex 16)
honcho_db_password=$(hex 16)
langfuse_db_password=$(hex 16)
langfuse_clickhouse_password=$(hex 16)
langfuse_redis_auth=$(hex 16)
langfuse_minio_password=$(hex 16)
langfuse_nextauth_secret=$(hex 32)
langfuse_salt=$(hex 32)
langfuse_encryption_key=$(hex 32)
langfuse_public_key="pk-lf-$(hex 16)"
langfuse_secret_key="sk-lf-$(hex 16)"
langfuse_init_user_email="admin@homelab.local"
langfuse_init_user_password=$(hex 16)

tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
while IFS= read -r line || [ -n "$line" ]; do
  case "$line" in
    WEB_USER=*)                             line="WEB_USER=$web_user" ;;
    WEB_PASSWORD=*)                         line="WEB_PASSWORD=$web_password" ;;
    AUTH_SECRET=*)                          line="AUTH_SECRET=$auth_secret" ;;
    LITELLM_MASTER_KEY=*)                   line="LITELLM_MASTER_KEY=$litellm_master_key" ;;
    LITELLM_SALT_KEY=*)                     line="LITELLM_SALT_KEY=$litellm_salt_key" ;;
    POSTGRES_PASSWORD=*)                    line="POSTGRES_PASSWORD=$postgres_password" ;;
    HERMES_DASHBOARD_BASIC_AUTH_USERNAME=*) line="HERMES_DASHBOARD_BASIC_AUTH_USERNAME=$hermes_user" ;;
    HERMES_DASHBOARD_BASIC_AUTH_PASSWORD=*) line="HERMES_DASHBOARD_BASIC_AUTH_PASSWORD=$hermes_password" ;;
    HONCHO_DB_PASSWORD=*)                   line="HONCHO_DB_PASSWORD=$honcho_db_password" ;;
    HONCHO_PEER_NAME=*)                     line="HONCHO_PEER_NAME=$web_user" ;;
    HONCHO_EMBEDDING_MODEL=*)               line="HONCHO_EMBEDDING_MODEL=Qwen3-Embedding-0.6B" ;;
    HONCHO_EMBEDDING_DIMENSIONS=*)          line="HONCHO_EMBEDDING_DIMENSIONS=1024" ;;
    LANGFUSE_DB_PASSWORD=*)                 line="LANGFUSE_DB_PASSWORD=$langfuse_db_password" ;;
    LANGFUSE_CLICKHOUSE_PASSWORD=*)         line="LANGFUSE_CLICKHOUSE_PASSWORD=$langfuse_clickhouse_password" ;;
    LANGFUSE_REDIS_AUTH=*)                  line="LANGFUSE_REDIS_AUTH=$langfuse_redis_auth" ;;
    LANGFUSE_MINIO_PASSWORD=*)              line="LANGFUSE_MINIO_PASSWORD=$langfuse_minio_password" ;;
    LANGFUSE_NEXTAUTH_SECRET=*)             line="LANGFUSE_NEXTAUTH_SECRET=$langfuse_nextauth_secret" ;;
    LANGFUSE_SALT=*)                        line="LANGFUSE_SALT=$langfuse_salt" ;;
    LANGFUSE_ENCRYPTION_KEY=*)              line="LANGFUSE_ENCRYPTION_KEY=$langfuse_encryption_key" ;;
    LANGFUSE_PUBLIC_KEY=*)                  line="LANGFUSE_PUBLIC_KEY=$langfuse_public_key" ;;
    LANGFUSE_SECRET_KEY=*)                  line="LANGFUSE_SECRET_KEY=$langfuse_secret_key" ;;
    LANGFUSE_INIT_USER_EMAIL=*)             line="LANGFUSE_INIT_USER_EMAIL=$langfuse_init_user_email" ;;
    LANGFUSE_INIT_USER_PASSWORD=*)          line="LANGFUSE_INIT_USER_PASSWORD=$langfuse_init_user_password" ;;
  esac
  printf '%s\n' "$line"
done < .env.example > "$tmp"

mv "$tmp" .env
chmod 600 .env

echo "Created .env (permissions 600) with generated values. Logins:"
echo "  login page:       $web_user  (WEB_PASSWORD in .env)"
echo "  hermes dashboard: $hermes_user  (HERMES_DASHBOARD_BASIC_AUTH_PASSWORD in .env)"
echo "  langfuse:         $langfuse_init_user_email  (LANGFUSE_INIT_USER_PASSWORD in .env)"
echo
echo "  honcho: set HONCHO_MODEL in .env (a tool-calling chat model in LiteLLM), then ./install.sh"
echo
echo "Next: ./install.sh"