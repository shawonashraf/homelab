# Langfuse observability (self-hosted)

[Langfuse](https://langfuse.com) provides LLM tracing, latency, token usage, and cost
observability for every request flowing through LiteLLM. The stack runs self-hosted in
this compose project, served behind Caddy at `/langfuse`, with sign-up disabled and
headless initialization seeding the initial admin account, project, and API keys from
`.env`.

## Services

| Service | Image | Role |
| --- | --- | --- |
| `langfuse-web` | built from upstream `v${LANGFUSE_VERSION:-4.95.0}` (`web/Dockerfile`) | UI, auth, and ingestion API (`/langfuse/api/public/otel`). Published loopback-only on `127.0.0.1:3001`; Caddy proxies `/langfuse` and `/langfuse/*` to it. |
| `langfuse-worker` | `docker.langfuse.com/langfuse/langfuse-worker:${LANGFUSE_VERSION:-4.95.0}` | Background worker draining the Redis queue into ClickHouse. No published port. |
| `langfuse-db` | `postgres:17-alpine` | Relational metadata (users, projects, API keys, prompts, datasets) on `homelab-langfuse-pgdata`. Not published. |
| `langfuse-clickhouse` | `clickhouse/clickhouse-server:26.3.62.3` | Analytical store for traces, observations, and scores on `homelab-langfuse-clickhouse-data` (+ logs on `homelab-langfuse-clickhouse-logs`). Not published. |
| `langfuse-redis` | `redis:7-alpine` | Queue broker and cache (`--maxmemory-policy noeviction`) on `homelab-langfuse-redis-data`. Not published. |
| `langfuse-minio` | `cgr.dev/chainguard/minio` | Internal S3-compatible storage for event payloads and media on `homelab-langfuse-minio-data`. Not published. |

### Why `langfuse-web` is built from source

Next.js inlines `NEXT_PUBLIC_BASE_PATH` into static assets at build time, so prebuilt
Langfuse images only serve `/`. `compose.yaml` builds `langfuse-web` directly from the
upstream git tag (`https://github.com/langfuse/langfuse.git#v${LANGFUSE_VERSION:-4.95.0}`)
with `NEXT_PUBLIC_BASE_PATH=/langfuse`, `NEXT_PUBLIC_SIGN_UP_DISABLED=true`, and
`NEXT_IGNORE_BUILD_ERRORS=true` (skipping redundant TypeScript checking on the pinned
release tag), tagging the result `homelab-langfuse-web:${LANGFUSE_VERSION:-4.95.0}`.
The first build takes a few minutes and needs ~16 GB+ allocated to Docker Desktop;
subsequent `docker compose up -d` runs reuse the built image until `LANGFUSE_VERSION`
changes or `--build` is passed. `langfuse-worker` has no frontend assets, uses the
stock prebuilt image pinned to the exact same `LANGFUSE_VERSION`, and waits for
`langfuse-web` to be healthy so database migrations complete before the worker starts.

## Configuration (`.env`)

`./setup-env.sh` generates every required Langfuse secret and credential automatically:

| Variable | What it is |
| --- | --- |
| `LANGFUSE_DB_PASSWORD` | `langfuse-db` PostgreSQL password |
| `LANGFUSE_CLICKHOUSE_PASSWORD` | `langfuse-clickhouse` password |
| `LANGFUSE_REDIS_AUTH` | `langfuse-redis` password |
| `LANGFUSE_MINIO_PASSWORD` | `langfuse-minio` root password (and S3 secret key) |
| `LANGFUSE_NEXTAUTH_SECRET` | signs NextAuth session cookies; rotating it logs everyone out |
| `LANGFUSE_SALT` | hashes API keys stored in Postgres — **never change once set** |
| `LANGFUSE_ENCRYPTION_KEY` | 32-byte hex key (`openssl rand -hex 32`) encrypting DB secrets — **never change once set** |
| `LANGFUSE_PUBLIC_KEY` / `LANGFUSE_SECRET_KEY` | `pk-lf-...` / `sk-lf-...` project keys seeded into Langfuse and read by LiteLLM |
| `LANGFUSE_INIT_USER_EMAIL` / `LANGFUSE_INIT_USER_PASSWORD` | initial admin login at `/langfuse` (valid email; password ≥ 8 chars) |
| `LANGFUSE_URL` *(optional)* | public base URL including `/langfuse`. Defaults to `http://localhost:${PUBLISH_PORT:-2023}/langfuse`. Set to `https://<your-host>/langfuse` when publishing over HTTPS so NextAuth uses `Secure` cookies and builds public redirect URLs. |
| `LANGFUSE_VERSION` *(optional)* | release pinned across `langfuse-web` and `langfuse-worker` (default `4.95.0`). |

After changing any of these: `docker compose up -d`.

## Headless initialization and sign-up

On startup, `langfuse-web` idempotently provisions:
- Organization `Homelab` (`id: homelab`)
- Project `LiteLLM` (`id: litellm`)
- Owner user from `LANGFUSE_INIT_USER_EMAIL` / `LANGFUSE_INIT_USER_PASSWORD`
- Project API keys from `LANGFUSE_PUBLIC_KEY` / `LANGFUSE_SECRET_KEY`

Public sign-up is disabled at both build time (`NEXT_PUBLIC_SIGN_UP_DISABLED=true`) and
runtime (`AUTH_DISABLE_SIGNUP=true`), so exposing Caddy via Tailscale Funnel does not
allow arbitrary users to register accounts.

## LiteLLM integration

`litellm/config.yaml` enables the OpenTelemetry callback:

```yaml
litellm_settings:
  drop_params: true
  callbacks: ["langfuse_otel"]
```

And `compose.yaml` passes `LANGFUSE_PUBLIC_KEY`, `LANGFUSE_SECRET_KEY`, and
`LANGFUSE_OTEL_HOST=http://langfuse-web:3000/langfuse` to `litellm`. LiteLLM exports
OTLP traces directly over the internal `backend` network to
`http://langfuse-web:3000/langfuse/api/public/otel` with `x-langfuse-ingestion-version: 4`.

Verify the wiring:

```sh
curl -s http://127.0.0.1:2023/langfuse/api/public/health    # {"status":"OK","version":"..."}
```

Then send a chat completion through LiteLLM and confirm the trace appears in the
`LiteLLM` project at `http://localhost:2023/langfuse`.

## Upgrading Langfuse

Because `langfuse-web` and `langfuse-worker` must stay on the exact same release:

1. Take a snapshot first (`homelab-snapshot snapshot`).
2. Bump `LANGFUSE_VERSION` (in `compose.yaml` or `.env`).
3. Rebuild and recreate both containers: `docker compose up -d --build langfuse-web langfuse-worker`.

## Troubleshooting

- **Login loops or cookie errors over Tailscale Funnel.** Set
  `LANGFUSE_URL=https://<your-host>/langfuse` in `.env` and run
  `docker compose up -d langfuse-web langfuse-worker`. Without `https://`, NextAuth
  skips `Secure` cookies and emits `localhost` redirect URLs.
- **Traces aren't showing up in Langfuse.** Check `docker compose logs litellm` for
  OTLP export errors and `docker compose logs langfuse-worker` for ClickHouse/Redis
  errors. Make sure `LANGFUSE_PUBLIC_KEY` and `LANGFUSE_SECRET_KEY` match what was
  seeded on first start (if you changed them later, create/rotate keys in the UI or
  re-seed on a fresh DB).
- **Database snapshots.** `homelab-snapshot` covers `homelab-langfuse-pgdata`,
  `homelab-langfuse-clickhouse-data`, and `homelab-langfuse-minio-data` by default
  (Redis and ClickHouse server logs are ephemeral and skipped). See
  [snapshot.md](snapshot.md).
