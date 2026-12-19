# Hermes agent gateway

The Hermes Agent gateway runs in compose (`nousresearch/hermes-agent`) and serves its unified
gateway Webapp on port `9120`, proxied at `/hermes/` by Caddy. It is deliberately not behind the
main login page so browser, desktop, and **Hermes Mobile** clients keep working; the Webapp has its
own sign-in gate.

## Login

`HERMES_DASHBOARD_BASIC_AUTH_USERNAME` / `HERMES_DASHBOARD_BASIC_AUTH_PASSWORD` from `.env`. The
Webapp fails closed on its non-loopback bind: compose refuses to interpolate without them, and
anonymous requests redirect to `/hermes/login`. A persistent token-signing secret
(`dashboard.basic_auth.secret`) is generated once in the `homelab-hermes-data` volume (or supplied
via `HERMES_DASHBOARD_BASIC_AUTH_SECRET` in `.env`) so browser and mobile sessions survive
container restarts.

Set `HERMES_WEBAPP_PUBLIC_URL` in `.env` (for example `https://<host>/hermes`) when publishing so
the Webapp's Host/Origin allowlist and redirects match the external HTTPS URL. Startup also adds
the container's `backend` Docker bridge subnet to `dashboard.trusted_proxies` so Caddy's
`X-Forwarded-Proto` and `X-Forwarded-Prefix` headers are accepted.

## Hermes Mobile app

The gateway enables the Webapp listener on `:9120` and installs the official
`hermes-mobile-app-connector` plugin (persisted in `homelab-hermes-data`) for device pairing and
end-to-end encrypted push notifications:

1. Install **Hermes Agent** by Nous Research from Google Play / the App Store.
2. On the welcome screen, tap **Connect to a Self-Hosted Server** → **Direct**.
3. Enter your full HTTPS URL (e.g. `https://<host>/hermes`, no port number).
4. Sign in with your `HERMES_DASHBOARD_BASIC_AUTH_USERNAME` / `_PASSWORD` credentials from `.env`.
5. Optionally enable notifications in **Settings → Notifications → Instances → Set up notifications**.

## Models

Hermes takes its models from the same LiteLLM (live discovery; base URL
`http://litellm:4000/litellm/v1`, key = `LITELLM_MASTER_KEY`). Pick the default with `/model`
inside the dashboard (persisted across restarts), or pin one with `LLM_MODEL_NAME` in `.env`.
With no models added in LiteLLM yet, hermes still starts — choose a model after adding some.

## Memory

Memory runs through the self-hosted Honcho stack: the `honcho` API, the
`honcho-deriver` background worker, and the `honcho-db` pgvector database. Hermes's
startup command installs the honcho plugin once (it persists in the
`homelab-hermes-data` volume), writes `/opt/data/honcho.json`, and sets
`memory.provider honcho`. If the plugin install fails, hermes starts on its built-in
memory with a warning instead of crash-looping. Generation and embedding models are
served by LiteLLM through `HONCHO_MODEL` / `HONCHO_EMBEDDING_MODEL` /
`HONCHO_EMBEDDING_DIMENSIONS` in `.env`, so no external keys are involved.

Server details, the ByteRover memory migration runbook, and troubleshooting live in
[docs/honcho.md](honcho.md). Check the wiring from inside the container with
`docker exec hermes hermes honcho status` and `docker exec hermes hermes memory status`.

## Optional settings

- `HERMES_WEBAPP_PUBLIC_URL` in `.env` sets `webapp.public_url` (e.g. `https://<host>/hermes`) so
  the Webapp's Host/Origin guard and redirects match your public HTTPS URL.
- `HERMES_DASHBOARD_BASIC_AUTH_SECRET` in `.env` overrides the auto-generated signing secret used
  for basic-auth session tokens.
- `EXA_API_KEY` in `.env` enables hermes's exa web-search backend; without it the gateway runs
  with the default backend.

## Operations

- State lives in the `homelab-hermes-data` volume; artifacts in `./hermes_wd` (gitignored,
  mounted at `/workdirectory`).
- Logs: `docker compose logs -f hermes`. The gateway Webapp listens on `127.0.0.1:9120`.
- Status: `docker exec hermes hermes webapp --status` and `curl -s http://127.0.0.1:9120/api/status`.
- The homepage tile monitors `http://hermes:9120/api/status`.
