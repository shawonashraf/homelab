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
