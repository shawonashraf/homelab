# homelab

Front door + LiteLLM proxy + dashboard for a self-hosted LLM box. Read README.md for URLs and logins.

## Facts that are not obvious from the files

- Network layout: every service is on the `backend` bridge, talking by compose service DNS names; caddy
  publishes `${PUBLISH_BIND:-127.0.0.1}:${PUBLISH_PORT:-2023}` mapped to `:2023` in-container (the door;
  tailscale funnel fronts it) and homepage publishes `127.0.0.1:3000`. The compose default is
  loopback-only, and the repo must stay that way, but this deployment's `.env` deliberately sets
  `PUBLISH_BIND=0.0.0.0` so the door is reachable from the LAN; every route keeps its own auth
  (homelab login page, LiteLLM keys, hermes basic auth, WebUI password), which is why the
  non-loopback bind is acceptable here. Do not return
  caddy or homepage to `network_mode: host`: Docker Desktop's host networking failed silently on
  2026-12-07 (front door dead, internal healthchecks green). Host-process routes (`/admin/` :2027,
  `/strata/` :2026, the strata widget) use `host.docker.internal` — native on Docker Desktop; on Linux
  they need `extra_hosts: host-gateway` and services bound beyond loopback.
- Models live in LiteLLM's postgres database (`STORE_MODEL_IN_DB`), added through `/litellm/ui`.
  `litellm/config.yaml` is bootstrap-only — do not add a `model_list` back. Core files (compose,
  litellm config, install.sh, .env.example, services/) must not reference a specific endpoint,
  model name, or port; the Strata opt-in files (`systemd/`, `install-strata.sh`, the `/strata/` and
  `/admin/` Caddyfile blocks, the dashboard tiles) are exempt.
- Strata (`~/Projects/strata`) is a separate project. Do not edit it from here. `strata.service`
  and `homelab-admin.service` are **systemd user units**, not containers; `install-strata.sh`
  symlinks the unit files into `~/.config/systemd/user/`, and `homelab-admin` runs the Rust binary
  `target/release/homelab-admin` that script builds. Strata is optional: never started or enabled
  by default.
- `.env` holds all secrets and is read by both docker compose and `homelab-admin.service`
  (EnvironmentFile; assumes the repo is at `~/Projects/homelab`). After changing it:
  `docker compose up -d`, plus `systemctl --user restart homelab-admin.service` when the admin
  unit is installed.
- `LITELLM_SALT_KEY` must never change once set; it encrypts credentials stored in postgres.
- LiteLLM env-credential login is disabled on purpose. The only UI login is the admin account in
  the database. Do not add `UI_USERNAME` / `UI_PASSWORD` back.
- The control page checks only the password (`ADMIN_TOKEN`); the username is ignored. Behind caddy
  (`/admin/`) the login page is the auth and caddy injects the token itself.
- Caddy (`caddy/Caddyfile`) listens on `:2023` inside the container; `PUBLISH_PORT` in `.env` maps the
  host port and `PUBLISH_BIND` picks the host address (loopback by default, `0.0.0.0` in this
  deployment). It is the only port exposed by Tailscale Funnel. Caddy's admin API (`:2019`)
  is container-internal and not published. Note: with a non-loopback bind, the `/` dashboard's
  `HOMEPAGE_ALLOWED_HOSTS` allowlist may 400 on LAN-IP Host headers; the `/litellm`, `/hermes`,
  `/webui`, `/admin`, and `/strata` routes are unaffected.
- Login = `homelab-auth` (Rust, `services/auth`, container `auth`, loopback :2024) via caddy
  `forward_auth`. The protected `handle` blocks use `route { import login; uri strip_prefix ...;
  reverse_proxy }` on purpose: `handle_path` would strip the prefix before the auth check and break
  the return-to URL. The page template uses `{{rd}}` placeholders, not `%` formatting, because the
  CSS contains `%`.
- Hermes runs in compose (`nousresearch/hermes-agent`): the dashboard is an s6 service enabled by
  `HERMES_DASHBOARD=1` on :9119, and a non-loopback bind requires the
  `HERMES_DASHBOARD_BASIC_AUTH_*` credentials (it fails closed without them). It is proxied at
  `/hermes/` with the prefix stripped and `X-Forwarded-Prefix: /hermes` set; hermes rewrites its
  asset URLs from that header. Not behind our login page because its apps authenticate with their
  own tokens. Its LiteLLM base URL includes the `/litellm` root path.
- Hermes WebUI (`/webui/`, `docs/hermes-webui.md`) is the `hermes-webui` container in gateway-client
  mode: turns go to hermes's Gateway API (`:8642`, `API_SERVER_KEY` = `LITELLM_MASTER_KEY`,
  backend-network only), the WebUI runs no agent and mounts no hermes data; state lives on the
  pinned `homelab-hermeswebui-data` volume. Its password-only login reuses
  `HERMES_DASHBOARD_BASIC_AUTH_PASSWORD` (no new secret); its startup command resolves the default
  model (LLM_MODEL_NAME pin, else first LiteLLM model) because an empty default makes gateway runs
  request the literal model `default`. Do not give the WebUI its own agent, model config, or a
  mount of hermes's data.
- LiteLLM uses `SERVER_ROOT_PATH=/litellm`; its API is `/litellm/v1` everywhere, including on :4000
  directly.
- Bind-mounted configs (`litellm/config.yaml`, `caddy/Caddyfile`) need
  `docker compose restart <svc>`; `up -d` won't notice.
- Compose volumes are pinned with explicit `name:` (`homelab-pgdata`, `homelab-caddy-data`,
  `homelab-hermes-data`, `homelab-brv-cli`, `homelab-hermeswebui-data`) so a project or directory
  rename can never orphan data. Keep the pins.
- ByteRover memory runs as the `byterover` service sharing hermes's network and PID
  namespaces (the brv CLI finds its daemon on loopback via a PID liveness check). Its
  data is the gitignored host bind `./data/byterover/`, mounted at identical paths in
  both containers; the CLI is shared through the pinned `homelab-brv-cli` volume.
  `byterover/model-sync.mjs` keeps byterover's model equal to hermes's persisted
  `model.default` (read from the hermes-data volume, validated against LiteLLM, first
  exposed model as fallback) every 30 s; `BYTEROVER_MODEL` pins it. Hermes's startup
  command resolves `model.default` against LiteLLM the same way. Do not give byterover
  an independent model choice. After *recreating* hermes (not just restarting), its
  container ID changes and byterover cannot rejoin the old netns by itself — run
  `docker compose up -d byterover`.

## Working here

- Run `cargo test` after touching `services/` (workspace members `homelab-auth`, `homelab-admin`).
  Keep both services dependency-light.
- Validate compose changes with `docker compose config -q` before `up`.
- Restarting `strata.service` reloads ~50 GB of model weights and takes 1-3 minutes. Do not restart
  it to "check" things; use `curl -u admin:$ADMIN_TOKEN http://127.0.0.1:2027/status` instead.
- Commits follow the user's git rules: commit after each tested task, never push without asking
  first, never touch branches unasked, no co-author trailers.
