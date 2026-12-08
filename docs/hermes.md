# Hermes agent gateway

The Hermes Agent gateway runs in compose (`nousresearch/hermes-agent`) and is proxied at
`/hermes/`. It is deliberately not behind the main login page so its API clients keep working;
the dashboard has its own login.

## Login

`HERMES_DASHBOARD_BASIC_AUTH_USERNAME` / `HERMES_DASHBOARD_BASIC_AUTH_PASSWORD` from `.env`. The
dashboard fails closed: compose refuses to interpolate without them, and anonymous requests are
redirected to the login page.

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

- `EXA_API_KEY` in `.env` enables hermes's exa web-search backend; without it the gateway runs
  with the default backend.

## Operations

- State lives in the `homelab-hermes-data` volume; artifacts in `./hermes_wd` (gitignored,
  mounted at `/workdirectory`).
- Logs: `docker compose logs -f hermes`. The dashboard listens on `127.0.0.1:9119`.
- The homepage tile monitors `http://127.0.0.1:9119/`. If it renders red, the tile's
  `username`/`password` fields are likely inert for the redirect-based login — delete the
  `siteMonitor`/`username`/`password` lines from `homepage/services.yaml` to keep a static link.
