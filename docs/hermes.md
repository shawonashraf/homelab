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

Memory runs through ByteRover: the `byterover` service runs the brv daemon and shares
hermes's network and PID namespaces, because hermes's brv CLI can only reach a daemon
on loopback whose PID it can see. Every start sets `memory.provider byterover`.

The model byterover uses follows hermes: a watcher re-resolves hermes's persisted
`model.default` (what `/model` in the dashboard selects) against LiteLLM's model list
every 30 s and reconnects when it changes; when hermes's model is not exposed by
LiteLLM it falls back to LiteLLM's first model. `BYTEROVER_MODEL` in `.env` pins a
separate model instead.

Data lives in `./data/byterover/` (gitignored host bind): `tree/` the memory context
tree, `data/` the blob store and registry, `config/` the provider connection (created
on first start). The brv CLI hermes runs is published through the pinned
`homelab-brv-cli` volume. Logs: `docker compose logs -f byterover`.

`install.sh` creates `./data/byterover/`. On Linux the dirs must be writable by the
brv user (uid 10000): if byterover crash-loops on a write, run
`sudo chown -R 10000:10000 data/byterover`. Docker Desktop masks ownership, so there
is nothing to do there.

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
