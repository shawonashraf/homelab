# homelab

Front door + LiteLLM proxy + dashboard + Hermes/Honcho agent stack for a self-hosted LLM box. Read [README.md](README.md) for URLs, logins, and setup steps.

## Network & front door

- Every compose service runs on the `backend` bridge and talks by compose service DNS names.
- All published host ports bind loopback only (`127.0.0.1`): `caddy` (`${PUBLISH_PORT:-2023}`), `auth` (`2024`), `homepage` (`3000`), `litellm` (`4000`), `hermes` (`9120`), `honcho` (`8000`). Nothing host-facing binds `0.0.0.0`.
- Tailscale Funnel fronts `127.0.0.1:${PUBLISH_PORT:-2023}` and terminates TLS. Caddy trusts `X-Forwarded-*` headers via `trusted_proxies static private_ranges` — only safe while `:2023` stays loopback-only. Caddy's admin API (`:2019`) is container-internal and unpublished.
- Do not return `caddy` or `homepage` to `network_mode: host`: Docker Desktop's host networking failed silently on 2026-12-07 (front door dead while internal healthchecks stayed green).

## Routing & auth (`caddy/`, `services/auth`)

- `caddy/Dockerfile` builds `homelab-caddy:latest` with `github.com/caddyserver/replace-response`.
- Login is handled by `homelab-auth` (Rust, `services/auth`, container `auth`, loopback `:2024`) via Caddy `forward_auth`. The `(login)` snippet is imported **only** by the catch-all `/` handler (`homepage:3000`). Its login template uses `{{rd}}` placeholders, not `%` formatting, because the CSS contains `%`.
- Routes with their own auth stay outside `(login)`:
  - `/litellm/*` → `litellm:4000` with no prefix stripping (`SERVER_ROOT_PATH=/litellm`).
  - `/omlx` and `/omlx/*` → `host.docker.internal:2026/admin...` (host oMLX on `127.0.0.1:2026`, API-key login). oMLX hardcodes `/admin/...` in HTML/JS and ignores `X-Forwarded-Prefix`, so Caddy maps `/omlx` → `/admin` inbound and rewrites `/admin` → `/omlx` in HTML/JS/CSS responses (`replace-response`) and `Location` headers. oMLX's `/v1/*` API is intentionally not proxied through Caddy.
  - `/hermes/*` → `hermes:9120` using `route { uri strip_prefix /hermes; reverse_proxy }` with `X-Forwarded-Prefix: /hermes` so Hermes rewrites its asset URLs; keep that shape rather than `handle_path`.

## Service & data invariants

- **LiteLLM**: Builds `homelab-litellm:latest` from `litellm/Dockerfile` (base `ghcr.io/berriai/litellm:v1.116.0-dev.1` + upstream patches in `litellm/patches/` for `decisions`-mode `safeguards_classifier_model` support, PR #59593, and Gemini `prompt_feedback` handling, PR #59020; switch back to an upstream image once a release ships them). Models and endpoints live in Postgres (`STORE_MODEL_IN_DB`), managed through `/litellm/ui`. `litellm/config.yaml` is bootstrap-only — do not add a `model_list` back. Core files (`compose.yaml`, `litellm/config.yaml`, `install.sh`, `.env.example`, `services/`) must not hardcode a specific inference endpoint, model name, or port (optional `CLASSIFIER_*` env vars inject the Claude Code auto-mode safeguards classifier at container start). `SERVER_ROOT_PATH=/litellm` means the API base is `/litellm/v1` everywhere, including on `:4000` directly. Env-credential login is disabled on purpose — do not add `UI_USERNAME` / `UI_PASSWORD` back. `LITELLM_SALT_KEY` encrypts DB credentials and must never change once set.
- **Hermes**: Runs `nousresearch/hermes-agent` serving the unified gateway Webapp on `:9120` (replacing deprecated `HERMES_DASHBOARD=1` on `:9119`) for browser and Hermes Mobile clients. Non-loopback bind fails closed without `HERMES_DASHBOARD_BASIC_AUTH_*`; startup also generates a persistent `dashboard.basic_auth.secret` if unset, trusts the `backend` bridge subnet in `dashboard.trusted_proxies`, sets optional `webapp.public_url` from `HERMES_WEBAPP_PUBLIC_URL`, and installs `hermes-mobile-app-connector` (persisted in `homelab-hermes-data`). Points at LiteLLM via `http://litellm:4000/litellm/v1`.
- **Honcho memory** (`docs/honcho.md`): Runs as `honcho` (API, loopback `127.0.0.1:8000`, unrouted by Caddy), `honcho-deriver`, and `honcho-db` (pgvector Postgres, pinned volume `homelab-honcho-pgdata`). `AUTH_USE_AUTH=false` is safe only while the API stays loopback-only and unrouted; do not publish it further or add an `apiKey` to Hermes's `honcho.json`. All model features route through LiteLLM via `x-honcho-env`, reading `HONCHO_MODEL`, `HONCHO_EMBEDDING_MODEL`, and `HONCHO_EMBEDDING_DIMENSIONS` from `.env` (never Honcho cloud, never hardcoded in repo files). `HONCHO_MODEL` is pinned to Hermes's chat model so oMLX loads one chat model (no watcher follows `/model` switches). Hermes's startup installs the honcho plugin once (persisted in `homelab-hermes-data`) and writes `/opt/data/honcho.json`; install failure is non-fatal (falls back to built-in memory). `honcho/migrate-byterover.mjs` is the one-shot importer; `./data/byterover/` remains on disk (gitignored) as an archive.
- **Secrets, bind mounts & volumes**:
  - `.env` holds all secrets and is read by Docker Compose; apply `.env` edits with `docker compose up -d`.
  - Bind-mounted configs (`litellm/config.yaml`, `caddy/Caddyfile`) require `docker compose restart <svc>` (or `caddy reload`); `up -d` will not notice edits.
  - Compose volumes are pinned with explicit `name:` (`homelab-pgdata`, `homelab-caddy-data`, `homelab-hermes-data`, `homelab-honcho-pgdata`) so a project or directory rename never orphans data. Keep the pins.

## Working here

- Run `cargo test` after touching `services/` (workspace members `homelab-auth`, `homelab-snapshot`). Keep both services dependency-light.
- Validate compose changes with `docker compose config -q` before `up`, and validate Caddyfile edits with `docker exec caddy caddy validate --config /etc/caddy/Caddyfile`.
- Follow git rules: commit after each tested task, never push without asking first, never touch branches unasked, no co-author trailers.
