# homelab

Front door + LiteLLM proxy + dashboard for a self-hosted LLM box. Read README.md for URLs and logins.

## Facts that are not obvious from the files

- Network layout: every service is on the `backend` bridge, talking by compose service DNS names; caddy
  publishes `${PUBLISH_BIND:-127.0.0.1}:${PUBLISH_PORT:-2023}` mapped to `:2023` in-container (the door;
  tailscale funnel fronts it) and homepage publishes `127.0.0.1:3000`. The compose default is
  loopback-only, and the repo must stay that way, but this deployment's `.env` deliberately sets
  `PUBLISH_BIND=0.0.0.0` so the door is reachable from the LAN; every route keeps its own auth
  (homelab login page, LiteLLM keys, hermes basic auth), which is why the
  non-loopback bind is acceptable here. Do not return
  caddy or homepage to `network_mode: host`: Docker Desktop's host networking failed silently on
  2026-12-07 (front door dead, internal healthchecks green).
- Models live in LiteLLM's postgres database (`STORE_MODEL_IN_DB`), added through `/litellm/ui`.
  `litellm/config.yaml` is bootstrap-only — do not add a `model_list` back. Core files (compose,
  litellm config, install.sh, .env.example, services/) must not reference a specific endpoint,
  model name, or port.
- `.env` holds all secrets and is read by docker compose. After changing it:
  `docker compose up -d`.
- `LITELLM_SALT_KEY` must never change once set; it encrypts credentials stored in postgres.
- LiteLLM env-credential login is disabled on purpose. The only UI login is the admin account in
  the database. Do not add `UI_USERNAME` / `UI_PASSWORD` back.
- Caddy (`caddy/Caddyfile`) listens on `:2023` inside the container; `PUBLISH_PORT` in `.env` maps the
  host port and `PUBLISH_BIND` picks the host address (loopback by default, `0.0.0.0` in this
  deployment). It is the only port exposed by Tailscale Funnel. Caddy's admin API (`:2019`)
  is container-internal and not published. Note: with a non-loopback bind, the `/` dashboard's
  `HOMEPAGE_ALLOWED_HOSTS` allowlist may 400 on LAN-IP Host headers; the `/litellm` and `/hermes`
  routes are unaffected.
- Login = `homelab-auth` (Rust, `services/auth`, container `auth`, loopback :2024) via caddy
  `forward_auth`. The `(login)` snippet is imported only by the catch-all `/` handler that proxies
  to homepage. `/hermes/` uses `route { uri strip_prefix /hermes; reverse_proxy }` with
  `X-Forwarded-Prefix` so hermes rewrites its asset URLs; keep that shape rather than `handle_path`.
  The page template uses `{{rd}}` placeholders, not `%` formatting, because the CSS contains `%`.
- Hermes runs in compose (`nousresearch/hermes-agent`): the dashboard is an s6 service enabled by
  `HERMES_DASHBOARD=1` on :9119, and a non-loopback bind requires the
  `HERMES_DASHBOARD_BASIC_AUTH_*` credentials (it fails closed without them). It is proxied at
  `/hermes/` with the prefix stripped and `X-Forwarded-Prefix: /hermes` set; hermes rewrites its
  asset URLs from that header. Not behind our login page because its apps authenticate with their
  own tokens. Its LiteLLM base URL includes the `/litellm` root path.
- LiteLLM uses `SERVER_ROOT_PATH=/litellm`; its API is `/litellm/v1` everywhere, including on :4000
  directly.
- Bind-mounted configs (`litellm/config.yaml`, `caddy/Caddyfile`) need
  `docker compose restart <svc>`; `up -d` won't notice.
- Compose volumes are pinned with explicit `name:` (`homelab-pgdata`, `homelab-caddy-data`,
  `homelab-hermes-data`, `homelab-honcho-pgdata`) so a project or directory
  rename can never orphan data. Keep the pins.
- Honcho memory runs as three compose services: `honcho` (the API, published
  loopback-only on `127.0.0.1:8000` for the migration script and troubleshooting),
  `honcho-deriver` (the background worker), and `honcho-db` (pgvector Postgres,
  pinned volume `homelab-honcho-pgdata`). `AUTH_USE_AUTH=false` is safe because the
  API is loopback-only and has no caddy route; do not publish it further or add an
  `apiKey` to hermes's `honcho.json`. Every model feature (deriver, summaries, dreams,
  dialectic, embeddings) points at LiteLLM through the shared `x-honcho-env` block,
  and the model names come from `HONCHO_MODEL`, `HONCHO_EMBEDDING_MODEL`, and
  `HONCHO_EMBEDDING_DIMENSIONS` in `.env` — never from repo files, and never Honcho
  cloud. `HONCHO_MODEL` is pinned to the model hermes chats with so oMLX loads one
  chat model, not two; there is no watcher following hermes `/model` switches. The
  hermes startup command installs the honcho plugin once (it persists in the
  `homelab-hermes-data` volume) and writes `/opt/data/honcho.json`; a failed install
  is non-fatal — hermes falls back to built-in memory with a warning instead of
  crash-looping. `honcho/migrate-byterover.mjs` is the one-shot importer that moved
  the old ByteRover memories in; the old `./data/byterover/` tree stays on disk
  (gitignored) as an archive. Details: `docs/honcho.md`.

## Working here

- Run `cargo test` after touching `services/` (workspace members `homelab-auth`, `homelab-snapshot`).
  Keep both services dependency-light.
- Validate compose changes with `docker compose config -q` before `up`.
- Commits follow the user's git rules: commit after each tested task, never push without asking
  first, never touch branches unasked, no co-author trailers.
