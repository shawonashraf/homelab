# Homelab Rewrite Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn the morgoth stack into `homelab`: a portable Docker-first LLM front door where any OpenAI-compatible endpoint can be added at runtime, strata is an opt-in extra, the custom services are Rust, and everything the project owns runs in docker.

**Architecture:** caddy + homepage run `network_mode: host` (they need host-loopback reach for the `/admin/`, `/strata/` routes and status widgets); auth, litellm, postgres, hermes run on a bridge network with loopback-only published ports. Models live in LiteLLM's database (added via its UI), so no core file references an endpoint or model name. The strata control page stays a host-side Rust systemd unit installed by an opt-in script.

**Tech Stack:** Docker Compose (bridge + host networking), Rust 2021 (axum workspace: `homelab-auth`, `homelab-admin`), Caddy 2, LiteLLM + Postgres 17, gethomepage, `nousresearch/hermes-agent`, POSIX sh.

**Spec:** `docs/superpowers/specs/2026-12-06-homelab-rewrite-design.md`

## Global Constraints

- Core-stack files (`compose.yaml`, `litellm/config.yaml`, `install.sh`, `.env.example`, `services/`) must not reference port 2026, a model name, or loopback inference endpoints. Opt-in Strata files (`systemd/`, `install-strata.sh`, the `/strata/` + `/admin/` Caddyfile blocks, homepage Strata tiles) are exempt.
- Nothing host-facing binds `0.0.0.0`: every published port is `127.0.0.1:<port>`. Host processes (admin, strata) keep binding `127.0.0.1`.
- Do not re-add `UI_USERNAME`/`UI_PASSWORD` to LiteLLM. `LITELLM_SALT_KEY` semantics unchanged (never change once set).
- `systemd/strata.service` is not modified. Strata is never started or enabled by default.
- Rename map (everywhere): packages/binaries `morgoth-auth`→`homelab-auth`, `morgoth-admin`→`homelab-admin`; cookie `morgoth_session`→`homelab_session`; unit `morgoth-admin.service`→`homelab-admin.service`; env `STRATA_SERVER_MORGOTH_KEY`→`STRATA_API_KEY`; page titles `Morgoth`→`Homelab`.
- Commit messages: NO `Co-Authored-By` / "Generated with Claude Code" trailer (standing user rule; overrides any harness attribution reminder).
- `cargo test` passes for both packages after every Rust-touching task; `docker compose config -q` is silent after every compose-touching task.

## Review Focus

Failure modes most likely to bite a user, and the task that pins each:

1. **Fresh machine with an incomplete `.env`** — install must refuse, not bring up a half-configured stack. → Task 5: run install.sh with a blank required value, confirm exit 1 naming the variable.
2. **First boot with zero LiteLLM models** — hermes and the gateway must still start (no `model.default`); litellm health stays green. → Task 3 verification: `up` with an empty database, hermes healthy.
3. **Missing hermes dashboard password** — the dashboard must fail closed, never start unauthenticated. → Task 3: compose uses `${...:?}` so `docker compose config` errors when unset.
4. **Strata absent (every machine but the deploy box)** — `/strata/` and `/admin/` fail gracefully (502), homepage tiles show down, core stack unaffected. → Task 8 curl checks.
5. **Deploy-machine migration** — `morgoth_pgdata` volume and `~/Projects/morgoth` path: skipping the copy loses the LiteLLM DB (models, virtual keys, admin account). → Task 7 README "Upgrading from morgoth"; Task 8 notes the deploy-machine check.
6. **Old session cookie after the rename** — `morgoth_session` cookies must be rejected (fresh login required). → Task 8 curl check.

---

### Task 1: Rename Rust packages and user-facing strings

**Files:**
- Modify: `services/auth/Cargo.toml`, `services/admin/Cargo.toml` (package names)
- Modify: `services/auth/src/main.rs` (cookie const, page title/h1, startup print, cookie test ~line 361)
- Modify: `services/admin/src/main.rs` (doc comment, auth realm, env var, startup print)
- Modify: `services/auth/Dockerfile` (package + binary names)
- Modify: `.gitignore` (add `target/` and `hermes_wd/` — `target/` is missing today and would get committed)
- Track: `Cargo.lock` (untracked today; commit it — these are binaries)

**Interfaces:**
- Consumes: nothing (first task).
- Produces: cargo packages `homelab-auth` / `homelab-admin`; binaries `target/release/homelab-auth` / `target/release/homelab-admin`; cookie `homelab_session`; admin env var `STRATA_API_KEY` (was `STRATA_SERVER_MORGOTH_KEY`). Tasks 2, 3, 5 consume these names.

- [ ] **Step 1: Update `.gitignore`** — append:

```
target/
hermes_wd/
```

- [ ] **Step 2: Rename packages** — `services/auth/Cargo.toml`: `name = "homelab-auth"`; `services/admin/Cargo.toml`: `name = "homelab-admin"`. Descriptions keep their meaning (admin's mentions strata — opt-in file, allowed).

- [ ] **Step 3: `services/auth/src/main.rs`**
  - `const COOKIE: &str = "morgoth_session";` → `"homelab_session"`
  - PAGE `<title>Morgoth · sign in</title>` → `Homelab · sign in`; `<h1>Morgoth</h1>` → `<h1>Homelab</h1>`
  - startup print `morgoth auth on ...` → `homelab auth on ...`
  - test `cookie_extraction`: header `morgoth_session=abc` → `homelab_session=abc`

- [ ] **Step 4: `services/admin/src/main.rs`**
  - doc comment line 1 `Morgoth admin:` → `Homelab admin:`
  - `WWW_AUTHENTICATE` realm `"Basic realm=\"morgoth\""` → `"Basic realm=\"homelab\""`
  - `env::var("STRATA_SERVER_MORGOTH_KEY")` → `env::var("STRATA_API_KEY")`
  - startup print `morgoth admin on ...` → `homelab admin on ...`

- [ ] **Step 5: `services/auth/Dockerfile`** — both `cargo build --release -p morgoth-auth` → `-p homelab-auth`; `COPY --from=builder /build/target/release/morgoth-auth ...` → `.../homelab-auth`; `ENTRYPOINT ["/usr/local/bin/homelab-auth"]`; comments mentioning `morgoth-auth` → `homelab-auth`.

- [ ] **Step 6: Test and build**

Run: `cargo test && cargo build --release`
Expected: all tests pass (auth 9 tests incl. updated cookie test; admin 4 tests); `Cargo.lock` picks up the new names; both binaries exist under `target/release/`.

- [ ] **Step 7: Commit**

```bash
git add .gitignore Cargo.toml Cargo.lock services/ .dockerignore
git commit -m "Rename morgoth packages and strings to homelab"
```

(No attribution trailer. `.dockerignore` already exists untracked — commit it here.)

---

### Task 2: Rewire core compose (Rust auth, bridge network, slim litellm bootstrap)

**Files:**
- Modify: `compose.yaml` (full rewrite — exact content in Step 1)
- Modify: `litellm/config.yaml` (exact content in Step 2)
- Modify: `caddy/Caddyfile` (two edits, Step 3)
- Modify: `.env.example` (exact content in Step 4)

**Interfaces:**
- Consumes: Task 1's `homelab-auth` package (the Dockerfile builds `-p homelab-auth`).
- Produces: compose project `homelab` with services `caddy` (host), `auth` (bridge, `127.0.0.1:2024`), `homepage` (host), `postgres` (bridge, unpublished), `litellm` (bridge, `127.0.0.1:4000`, healthchecked); volumes `homelab-pgdata`, `homelab-caddy-data`; optional env `PUBLISH_PORT`, `AUTH_TTL_SECONDS`; required env incl. `HERMES_DASHBOARD_BASIC_AUTH_USERNAME`/`_PASSWORD` (consumed by Task 3's hermes service).

- [ ] **Step 1: Write the new `compose.yaml`**

```yaml
# Homelab front door. caddy and homepage are host-networked because they need
# host-loopback reach (the /admin/ and /strata/ routes, status widgets); everything
# else is on the bridge network and publishes loopback-only ports for caddy.
# Nothing host-facing binds 0.0.0.0.
name: homelab

networks:
  backend:
    driver: bridge

services:
  caddy:
    image: caddy:2-alpine
    container_name: caddy
    network_mode: host # binds 127.0.0.1:${PUBLISH_PORT:-2023}; tailscale funnel fronts it
    environment:
      ADMIN_TOKEN: ${ADMIN_TOKEN}
      PUBLISH_PORT: ${PUBLISH_PORT:-2023}
    volumes:
      - ./caddy/Caddyfile:/etc/caddy/Caddyfile:ro
      - homelab-caddy-data:/data
    restart: unless-stopped

  auth:
    build:
      context: .
      dockerfile: services/auth/Dockerfile
    image: homelab-auth:latest
    container_name: auth
    networks: [backend]
    ports:
      - "127.0.0.1:2024:2024" # only caddy talks to it
    environment:
      WEB_USER: ${WEB_USER}
      WEB_PASSWORD: ${WEB_PASSWORD}
      AUTH_SECRET: ${AUTH_SECRET}
      AUTH_TTL_SECONDS: ${AUTH_TTL_SECONDS:-}
    restart: unless-stopped

  homepage:
    image: ghcr.io/gethomepage/homepage:latest
    container_name: homepage
    network_mode: host # :3000; widgets poll host-loopback services directly
    environment:
      HOSTNAME: 127.0.0.1
      PUID: 1000
      PGID: 1000
      HOMEPAGE_ALLOWED_HOSTS: ${HOMEPAGE_ALLOWED_HOSTS}
      HOMEPAGE_VAR_ADMIN_TOKEN: ${ADMIN_TOKEN}
      HOMEPAGE_VAR_LITELLM_MASTER_KEY: ${LITELLM_MASTER_KEY}
      HOMEPAGE_VAR_HERMES_DASHBOARD_BASIC_AUTH_USERNAME: ${HERMES_DASHBOARD_BASIC_AUTH_USERNAME}
      HOMEPAGE_VAR_HERMES_DASHBOARD_BASIC_AUTH_PASSWORD: ${HERMES_DASHBOARD_BASIC_AUTH_PASSWORD}
    volumes:
      - ./homepage:/app/config
    restart: unless-stopped

  postgres:
    image: postgres:17-alpine
    container_name: litellm-db
    networks: [backend]
    environment:
      POSTGRES_USER: litellm
      POSTGRES_PASSWORD: ${POSTGRES_PASSWORD}
      POSTGRES_DB: litellm
    volumes:
      - homelab-pgdata:/var/lib/postgresql/data
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U litellm"]
      interval: 5s
      retries: 10
    restart: unless-stopped

  litellm:
    image: ghcr.io/berriai/litellm-database:main-stable
    container_name: litellm
    networks: [backend]
    ports:
      - "127.0.0.1:4000:4000"
    command: ["--config", "/app/config.yaml", "--host", "0.0.0.0", "--port", "4000"]
    environment:
      DATABASE_URL: postgresql://litellm:${POSTGRES_PASSWORD}@postgres:5432/litellm
      LITELLM_MASTER_KEY: ${LITELLM_MASTER_KEY}
      LITELLM_SALT_KEY: ${LITELLM_SALT_KEY}
      STORE_MODEL_IN_DB: "True"
      SERVER_ROOT_PATH: /litellm
    volumes:
      - ./litellm/config.yaml:/app/config.yaml:ro
    depends_on:
      postgres:
        condition: service_healthy
    healthcheck:
      test:
        - CMD-SHELL
        - python -c "import urllib.request; urllib.request.urlopen('http://127.0.0.1:4000/litellm/health/readiness', timeout=5)"
      interval: 30s
      start_period: 60s
    restart: unless-stopped

volumes:
  homelab-pgdata:
    name: homelab-pgdata
  homelab-caddy-data:
    name: homelab-caddy-data
```

Deliberate changes vs the current file: host networking only on caddy/homepage; auth built from `services/auth/Dockerfile` instead of the python image; postgres loses its `listen_addresses=127.0.0.1` command (on the bridge, litellm connects container-to-container — postgres must listen on all interfaces inside its container; it stays unpublished, so nothing widens); litellm `--host 0.0.0.0` (same reason) and gains a healthcheck (Task 3's hermes waits on it); `DATABASE_URL` host becomes `postgres` (DNS name); volumes pinned by explicit `name:` so a project rename can never orphan them; `STRATA_SERVER_MORGOTH_KEY` removed from litellm env.

- [ ] **Step 2: Write the new `litellm/config.yaml`**

```yaml
# Bootstrap config only. Models and endpoints are added at runtime in the
# LiteLLM UI (/litellm/ui) and stored in the database (STORE_MODEL_IN_DB).
# Nothing in this repo references a specific inference endpoint.
litellm_settings:
  drop_params: true

general_settings:
  master_key: os.environ/LITELLM_MASTER_KEY
  database_url: os.environ/DATABASE_URL
  disable_env_credential_login: true
  hide_default_credentials_hint: true
```

- [ ] **Step 3: Edit `caddy/Caddyfile`** — exactly two changes:
  - Site line `http://:2023 {` → `http://:{$PUBLISH_PORT:2023} {` (the `default_bind 127.0.0.1` global option keeps it loopback-only).
  - Line-6 comment `served by auth/server.py` → `served by the homelab-auth container`.
  - Everything else unchanged: every proxy target stays `127.0.0.1:<port>` (that is the point of the host-networked caddy).

- [ ] **Step 4: Write the new `.env.example`** — comments on their own lines (no inline comments; dotenv parsing varies):

```
# Copy to .env and fill in. Generators: openssl rand -hex 32 (secrets), openssl rand -hex 16 (passwords).

# --- Required ---
WEB_USER=
# login page password, compared in constant time by homelab-auth
WEB_PASSWORD=
# signs the session cookie; changing it logs everyone out
AUTH_SECRET=
# password for the optional strata control page (caddy injects it behind the login page)
ADMIN_TOKEN=
# admin key for the LiteLLM proxy, its /ui, and the hermes agent
LITELLM_MASTER_KEY=
# never change once set; it encrypts credentials stored in postgres
LITELLM_SALT_KEY=
POSTGRES_PASSWORD=
# hermes dashboard login; the dashboard fails closed without these
HERMES_DASHBOARD_BASIC_AUTH_USERNAME=
HERMES_DASHBOARD_BASIC_AUTH_PASSWORD=
# set to your public hostname, e.g. host.tailnet.ts.net
HOMEPAGE_ALLOWED_HOSTS=*

# --- Optional ---
# caddy's port on the host loopback (default 2023)
# PUBLISH_PORT=2023
# session lifetime; default 30 days
# AUTH_TTL_SECONDS=
# pins hermes's default model; otherwise pick one via /model in the hermes dashboard
# LLM_MODEL_NAME=
# enables hermes's exa web-search backend
# EXA_API_KEY=
# strata's api_key (the "api_key" field in your strata-<model>.json); only used by the optional strata control page
# STRATA_API_KEY=
```

- [ ] **Step 5: Validate and bring up**

Run: `docker compose config -q`
Expected: silent. If `.env` does not exist yet: `cp .env.example .env`, fill dummy values (this is the dev machine; do not copy real secrets into it unnecessarily — but the values must be non-empty), then re-run.
Run: `docker compose build auth`
Expected: the rust image builds (confirms the Dockerfile rename end-to-end).
Run: `docker compose up -d`, then:

```sh
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:2023/           # 302
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:2023/auth/login # 200
curl -s http://127.0.0.1:2023/litellm/health/readiness                    # {"status":"healthy","db":"connected"}
```

Expected: 302 / 200 / healthy JSON. If host networking is unavailable on this Docker Desktop, enable it in Docker Desktop settings (Resources → Network) and retry; record the outcome either way.

- [ ] **Step 6: Commit**

```bash
git add compose.yaml litellm/config.yaml caddy/Caddyfile .env.example
git commit -m "Rewire compose: Rust auth on bridge, host-networked edge, slim litellm bootstrap"
```

---

### Task 3: Hermes service

Image facts verified 2026-12-06 against the local `nousresearch/hermes-agent:latest`: the web dashboard is an s6 service enabled by `HERMES_DASHBOARD=1`, listening on `HERMES_DASHBOARD_PORT` (default **9119**); a non-loopback bind requires an auth provider, satisfied by `HERMES_DASHBOARD_BASIC_AUTH_USERNAME` + `_PASSWORD` (bundled basic provider — the dashboard fails closed otherwise). `EXA_API_KEY` only feeds the `web.backend exa` setting, so it is optional. Config-before-run and `exec hermes gateway run` follow the proven `~/Projects/hermes-docker` pattern, minus byterover/core-sync/db-sync and minus the model-discovery fallback: with no `LLM_MODEL_NAME` the plan simply does not set `model.default` (the user picks via `/model` in the dashboard; hermes persists it in the `hermes-data` volume). This also avoids clobbering a user's chosen model on every restart.

**Files:**
- Modify: `compose.yaml` (add `hermes` service + `homelab-hermes-data` volume — exact content in Steps 1–2)

**Interfaces:**
- Consumes: Task 2's `litellm` healthcheck (`depends_on: service_healthy`), `HERMES_DASHBOARD_BASIC_AUTH_*` env from Task 2's `.env.example`, `LITELLM_MASTER_KEY`.
- Produces: `hermes` container publishing `127.0.0.1:9119` (caddy's existing `/hermes/` block proxies there unchanged); volume `homelab-hermes-data`; bind `./hermes_wd` → `/workdirectory`.

- [ ] **Step 1: Add the hermes service to `compose.yaml`** (after `litellm`; `$$` is compose interpolation escaping — keep it):

```yaml
  hermes:
    image: nousresearch/hermes-agent
    container_name: hermes
    networks: [backend]
    ports:
      - "127.0.0.1:9119:9119" # dashboard; caddy proxies /hermes/ to it
    environment:
      HERMES_DASHBOARD: "1"
      HERMES_DASHBOARD_BASIC_AUTH_USERNAME: ${HERMES_DASHBOARD_BASIC_AUTH_USERNAME:?set in .env}
      HERMES_DASHBOARD_BASIC_AUTH_PASSWORD: ${HERMES_DASHBOARD_BASIC_AUTH_PASSWORD:?set in .env}
      LLM_BASE_URL: http://litellm:4000/litellm/v1
      LITELLM_MASTER_KEY: ${LITELLM_MASTER_KEY}
      LLM_MODEL_NAME: ${LLM_MODEL_NAME:-}
      EXA_API_KEY: ${EXA_API_KEY:-}
    depends_on:
      litellm:
        condition: service_healthy
    volumes:
      - homelab-hermes-data:/opt/data
      - ./hermes_wd:/workdirectory
    command:
      - sh
      - -c
      - |
        set -e
        hermes config set providers.litellm.name LiteLLM
        hermes config set providers.litellm.base_url "$$LLM_BASE_URL"
        hermes config set providers.litellm.api_key "$$LITELLM_MASTER_KEY"
        hermes config set providers.litellm.discover_models true
        hermes config set model.provider custom:litellm
        hermes config set model.base_url "$$LLM_BASE_URL"
        hermes config set model.api_key "$$LITELLM_MASTER_KEY"
        hermes config set model.persist_switch_by_default true
        if [ -n "$$LLM_MODEL_NAME" ]; then hermes config set model.default "$$LLM_MODEL_NAME"; fi
        hermes config set terminal.cwd /workdirectory
        if [ -n "$$EXA_API_KEY" ]; then hermes config set web.backend exa; fi
        exec hermes gateway run
    healthcheck:
      test:
        - CMD-SHELL
        - |
          /opt/hermes/.venv/bin/python -c '
          import urllib.request, urllib.error, sys
          try:
              urllib.request.urlopen("http://127.0.0.1:9119/", timeout=5)
          except urllib.error.HTTPError:
              sys.exit(0)
          '
      interval: 30s
      start_period: 120s
      retries: 5
    restart: unless-stopped
```

- [ ] **Step 2: Add the volume** to the top-level `volumes:` block (the key must match the service's reference in Step 1):

```yaml
  homelab-hermes-data:
    name: homelab-hermes-data
```

- [ ] **Step 3: Create the working directory**

Run: `mkdir -p hermes_wd` (gitignored; docker would otherwise auto-create it root-owned on the host)

- [ ] **Step 4: Validate**

Run: `docker compose config -q` → silent.
Run: temporarily blank `HERMES_DASHBOARD_BASIC_AUTH_PASSWORD` in `.env`, run `docker compose config -q` → must error naming the variable (fail-closed check); restore the value.

- [ ] **Step 5: Bring up and verify**

Run: `docker compose up -d hermes` (litellm must be healthy from Task 2's `up`; first start pulls/uses the local 4.6 GB image and takes a minute or two)
Run: `docker compose ps hermes` → `Up (healthy)` within ~3 minutes. **This is the zero-models check**: the LiteLLM database is empty on a fresh machine, and hermes must still start.
Run:

```sh
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:9119/                 # 401 (basic auth gate)
curl -s -o /dev/null -w '%{http_code}\n' -u "$HERMES_DASHBOARD_BASIC_AUTH_USERNAME:$HERMES_DASHBOARD_BASIC_AUTH_PASSWORD" http://127.0.0.1:9119/   # 200
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:2023/hermes/          # 200 or 302 through caddy
```

- [ ] **Step 6: Commit**

```bash
git add compose.yaml
git commit -m "Add hermes agent gateway service to compose"
```

---

### Task 4: Homepage rename and hermes tile

**Files:**
- Modify: `homepage/settings.yaml` (line 1 `title: Morgoth` → `title: Homelab`)
- Modify: `homepage/services.yaml` (Hermes tile only)
- `homepage/bookmarks.yaml`: unchanged. Strata tiles: unchanged (they keep working — homepage is host-networked and can poll `127.0.0.1:2027`/`:2026`; on machines without strata they render "down", which is documented behavior).

**Interfaces:**
- Consumes: Task 2's `HOMEPAGE_VAR_HERMES_DASHBOARD_BASIC_AUTH_USERNAME`/`_PASSWORD` env; Task 3's dashboard on `127.0.0.1:9119`.
- Produces: nothing downstream consumes this beyond the dashboard.

- [ ] **Step 1: Rename the title** in `homepage/settings.yaml`.

- [ ] **Step 2: Update the Hermes tile** in `homepage/services.yaml` — the old `siteMonitor: http://127.0.0.1:9119/login` pointed at a path the basic-auth dashboard does not serve. Replace the tile's monitor with:

```yaml
    - Hermes:
        icon: mdi-robot
        href: /hermes/
        description: Hermes Agent gateway · its own login
        siteMonitor: http://127.0.0.1:9119/
        username: "{{HOMEPAGE_VAR_HERMES_DASHBOARD_BASIC_AUTH_USERNAME}}"
        password: "{{HOMEPAGE_VAR_HERMES_DASHBOARD_BASIC_AUTH_PASSWORD}}"
```

Fallback (only if Task 8 shows the tile stays red because homepage's site-monitor does not send basic auth): delete the `siteMonitor`/`username`/`password` lines, keeping the tile as a static link.

- [ ] **Step 3: Verify** — `docker compose restart homepage`; `curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:3000/` → 200. (Tile status is checked visually in Task 8.)

- [ ] **Step 4: Commit**

```bash
git add homepage/settings.yaml homepage/services.yaml
git commit -m "Rename homepage to Homelab; monitor the hermes dashboard with its basic-auth credentials"
```

---

### Task 5: Systemd unit and install scripts

**Files:**
- Rename+Modify: `systemd/morgoth-admin.service` → `systemd/homelab-admin.service` (git mv; exact content in Step 1)
- Modify: `systemd/strata.service` — **not modified** (verify `git status` shows no change to it)
- Rewrite: `install.sh` (exact content in Step 3)
- Create: `install-strata.sh` (exact content in Step 4; chmod +x both scripts)

**Interfaces:**
- Consumes: Task 1's `homelab-admin` binary (`target/release/homelab-admin`, built by install-strata.sh), `.env` names from Task 2 (required list = the Required block of `.env.example`).
- Produces: `./install.sh` (core stack only), `./install-strata.sh` (opt-in strata path), unit `homelab-admin.service` runnable from the repo checkout. Task 7's docs reference both scripts.

- [ ] **Step 1: `systemd/homelab-admin.service`** (git mv from `systemd/morgoth-admin.service`, then):

```
[Unit]
Description=Homelab admin: start/stop/restart strata over HTTP on 127.0.0.1:2027
After=network.target

[Service]
EnvironmentFile=%h/Projects/homelab/.env
ExecStart=%h/Projects/homelab/target/release/homelab-admin
Restart=on-failure
RestartSec=3

[Install]
WantedBy=default.target
```

(The binary is built by `install-strata.sh`; the unit assumes the repo lives at `~/Projects/homelab`, per the design's migration notes.)

- [ ] **Step 2: Confirm `systemd/strata.service` is untouched** — `git diff systemd/strata.service` must be empty.

- [ ] **Step 3: Rewrite `install.sh`** (core only — no systemd, no strata, no pkill):

```sh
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
  echo "Created .env from .env.example. Fill in every REQUIRED value, then re-run."
  exit 1
fi

missing=$(awk -F= '
  /^(WEB_USER|WEB_PASSWORD|AUTH_SECRET|ADMIN_TOKEN|LITELLM_MASTER_KEY|LITELLM_SALT_KEY|POSTGRES_PASSWORD|HERMES_DASHBOARD_BASIC_AUTH_USERNAME|HERMES_DASHBOARD_BASIC_AUTH_PASSWORD|HOMEPAGE_ALLOWED_HOSTS)=/ {
    v = $0; sub(/^[^=]*=/, "", v); gsub(/^[ \t]+|[ \t]+$/, "", v);
    if (v == "") print $1
  }' .env)
[ -z "$missing" ] || { echo "error: these .env values are empty:" >&2; echo "$missing" >&2; exit 1; }

mkdir -p hermes_wd
docker compose up -d --build

echo
echo "homelab   http://localhost:2023        (or your PUBLISH_PORT; sign in with WEB_USER/WEB_PASSWORD)"
echo "litellm   http://localhost:2023/litellm/ui   (first login: see README 'LiteLLM UI accounts')"
echo "hermes    http://localhost:2023/hermes/      (login: HERMES_DASHBOARD_BASIC_AUTH_* from .env)"
echo
echo "Models and endpoints are added in the LiteLLM UI — nothing is hardcoded here."
echo "Strata is optional: run ./install-strata.sh if you want the control page."
```

- [ ] **Step 4: Create `install-strata.sh`**:

```sh
#!/bin/sh
# OPT-IN: builds the strata control page and installs the strata-related systemd
# user units. Does NOT start or enable strata itself — start it when you want it:
#   systemctl --user start strata.service
# Re-runnable.
set -eu
cd "$(dirname "$0")"

command -v cargo >/dev/null 2>&1 || { echo "error: cargo not found — install Rust first (https://rustup.rs)" >&2; exit 1; }
command -v systemctl >/dev/null 2>&1 || { echo "error: systemctl not found — this script needs Linux with a systemd user session" >&2; exit 1; }

cargo build --release -p homelab-admin

mkdir -p ~/.config/systemd/user
ln -sf "$PWD/systemd/strata.service" "$PWD/systemd/homelab-admin.service" ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable homelab-admin.service
systemctl --user restart homelab-admin.service

echo "control page: http://localhost:2027 (or /admin/ behind the login page; password ADMIN_TOKEN)"
echo "strata was NOT started; when you want it: systemctl --user start strata.service"
echo "note: 'loginctl enable-linger $USER' (needs sudo) keeps the user units running when you log out"
```

- [ ] **Step 5: Verify**

Run: `sh -n install.sh && sh -n install-strata.sh && chmod +x install.sh install-strata.sh` → silent.
Run the refusal check (Review Focus #1): in a scratch copy of the repo (or temporarily), blank one required value in `.env` (e.g. `ADMIN_TOKEN=`), run `./install.sh` → must exit 1 printing `error: these .env values are empty:` and the variable name; restore the value. (The script exits before `docker compose up`, so this is safe to run in place.)
Run: `git status` → `systemd/strata.service` unmodified; `install-strata.sh` executable.

Full execution of install-strata.sh is only possible on the deploy machine (Linux + systemd); Task 8 lists it there.

- [ ] **Step 6: Commit**

```bash
git add systemd/ install.sh install-strata.sh
git commit -m "Replace install.sh with core-only version; add opt-in install-strata.sh and homelab-admin unit"
```

---

### Task 6: Delete the Python services

**Files:**
- Delete: `auth/server.py`, `auth/test_auth.py`, `admin/server.py`, `admin/test_admin.py` (git rm; the whole `auth/` and `admin/` dirs go)

**Interfaces:**
- Consumes: everything above — compose builds the Rust auth (Task 2), the unit runs the Rust admin (Task 5), docs no longer reference python (Task 7 does the docs, but nothing functional points at these files after Task 5).
- Produces: a repo with no Python service code.

- [ ] **Step 1: Remove**

```bash
git rm -r auth admin
```

- [ ] **Step 2: Verify**

Run: `cargo test` → passes. `docker compose config -q` → silent. `docker compose up -d` → still healthy (the auth container is built from `services/`, unaffected).
Run: `grep -rn "auth/server.py\|admin/server.py" . --exclude-dir=target --exclude-dir=.git --exclude-dir=docs` → no hits (hits inside `docs/superpowers/` history are fine).

- [ ] **Step 3: Commit**

```bash
git commit -m "Delete the python auth and admin services"
```

---

### Task 7: Rewrite the docs (README, CLAUDE.md, AI_INSTALL.md)

**Files:**
- Modify: `README.md` (full rewrite)
- Modify: `CLAUDE.md` (full rewrite)
- Modify: `AI_INSTALL.md` (full rewrite)

**Interfaces:**
- Consumes: everything built by Tasks 1–6 (exact script names, env vars, URLs, ports) and the spec.
- Produces: the published face of the project.

The writer works from the spec plus the actual files — every command and value below must match what Tasks 1–6 produced, not the old README.

- [ ] **Step 1: `README.md`** — sections, in order:
  1. Title `homelab` + one-paragraph pitch: single front door for a self-hosted LLM box; any OpenAI-compatible endpoint (local or cloud) added at runtime; portable; published through one port (e.g. Tailscale Funnel).
  2. The architecture diagram from the spec (caddy host-networked, bridge services, optional host-side strata/admin).
  3. "What's in the box" table: piece / runs as / network / port / notes — including that models live in LiteLLM's database, added via its UI.
  4. Requirements: docker + compose plugin (any Docker host; Docker Desktop needs host networking enabled for caddy/homepage, 4.34+). Rust toolchain only for `install-strata.sh`. Linux + systemd only for the optional strata extras.
  5. Quick start: `cp .env.example .env` (fill required values), `./install.sh`.
  6. "Adding models and endpoints": LiteLLM UI at `/litellm/ui`, `STORE_MODEL_IN_DB`, examples (OpenRouter `openrouter/...`, a local server `openai/<model>` with `api_base: http://host.docker.internal:<port>/v1` — with the caveat that host-resident endpoints must bind non-loopback to be reachable from the litellm container), API usage example against `/litellm/v1`.
  7. Hermes: dashboard at `/hermes/`, login = `HERMES_DASHBOARD_BASIC_AUTH_*`, its own auth (deliberately not behind the login page).
  8. Strata (optional): `./install-strata.sh`, control page `/admin/`, start strata when wanted, `systemd/strata.service` assumes `~/Projects/strata` (edit ExecStart to match), `STRATA_API_KEY`, linger note.
  9. Configuration: `.env` table (required vs optional, from Task 2's file), the apply-changes one-liner (`docker compose up -d` + explicit `docker compose restart litellm caddy` for bind-mounted config changes), salt-key warning.
  10. "LiteLLM UI accounts": the one-time toggle flow, exactly as today's README (still required — `disable_env_credential_login: true` ships).
  11. Publishing: `sudo tailscale funnel --bg 2023` (+ `PUBLISH_PORT` note).
  12. "Upgrading from morgoth" (deploy machine): `mv ~/Projects/morgoth ~/Projects/homelab`; copy the postgres volume once (`docker volume create homelab-pgdata && docker run --rm -v morgoth_pgdata:/from -v homelab-pgdata:/to alpine cp -a /from/. /to/`); stop/disable `morgoth-admin.service`, run `./install-strata.sh`; cookie rename logs browsers out once; keep the old volume until verified.
  13. Security notes (login delay, 30-day sessions, loopback-only binding, services with own auth not behind the login page).
  14. Development: `cargo test`, `docker compose config -q`. Link CLAUDE.md for non-obvious decisions. License MIT.
  - Rules: the word "morgoth" appears only in the upgrade section; no strata-in-quick-start anywhere; every command must be one that actually works post-rewrite.

- [ ] **Step 2: `CLAUDE.md`** — keep the existing structure (facts + working rules), updated:
  - Facts: homelab naming; `strata.service` + `homelab-admin.service` are systemd user units (symlinked from `systemd/`), strata is opt-in and never started by default; `.env` read by compose and `homelab-admin.service`, restart commands after changes; salt key; env-credential login stays disabled; control page checks only `ADMIN_TOKEN`, caddy injects it; caddy `127.0.0.1:2023` is the only funnel port, caddy admin API on 2019 stays unused; login = `homelab-auth` container (Rust) via caddy `forward_auth`, the `route { import login; uri strip_prefix ...; }` pattern and `{{rd}}` placeholder rationale still apply; hermes is a compose service (dashboard `:9119`, basic-auth creds, `X-Forwarded-Prefix` rewriting); LiteLLM `SERVER_ROOT_PATH=/litellm`; **network layout: caddy + homepage host-networked, everything else bridge with loopback-only published ports**; **models live in LiteLLM's DB via the UI — no `model_list` in the repo, no endpoint references in core files**.
  - Working rules: `cargo test` after touching `services/` (replaces the python unittest line); `docker compose config -q` before `up`; strata restart warning (50 GB weights, 1–3 min; use the control page API instead); nothing committed automatically.

- [ ] **Step 3: `AI_INSTALL.md`** — rewrite the agent-install guide for the new flow:
  - Step 1 questions: publishing method + hostname; whether strata is wanted at all (new — it's optional now); nothing about restarting a model server by default.
  - Machine checks: docker + compose plugin; port frees (`2023 2024 3000 4000 5432 9119`); no systemd requirement for the core.
  - Clone to `~/Projects/homelab`; `.env` from example (required list, generators, `HOMEPAGE_ALLOWED_HOSTS`); `./install.sh`.
  - Verification block updated: login-flow curls (302/200/303/200), `/litellm/health/readiness`, hermes `9119` → 401 then 200 with creds, `/hermes/` through caddy, `/strata/` + `/admin/` → 502 expected unless the strata extras were installed; `docker compose ps` all Up/healthy.
  - LiteLLM first-login toggle step (kept verbatim in spirit — it is unchanged behavior).
  - Optional strata section: adapt `systemd/strata.service` ExecStart to the machine's strata command, `.env` `STRATA_API_KEY`, `./install-strata.sh`, start strata when the operator wants, non-loopback-bind caveat for serving strata models through litellm.
  - Publish + linger (linger only if strata extras were installed); hand-off report items (URLs, where credentials live, how to add models, what could not be verified).
  - Rules kept: never print secrets; stop and report on failure; no improvising.

- [ ] **Step 4: Verify**

Run: `grep -rni morgoth . --exclude-dir=target --exclude-dir=.git --exclude-dir=docs` → no hits.
Run: `grep -rn "python3 -m unittest\|server\.py" README.md CLAUDE.md AI_INSTALL.md` → no hits (strata's own `serve/server.py` mention inside the strata section is fine).
Run every command quoted in the README once (they must execute cleanly).

- [ ] **Step 5: Commit**

```bash
git add README.md CLAUDE.md AI_INSTALL.md
git commit -m "Rewrite README, CLAUDE.md and AI_INSTALL.md for the homelab architecture"
```

---

### Task 8: End-to-end verification (this machine)

No new files. This task proves the whole stack on Docker Desktop (a portability data point) and lists the manual steps that need a browser.

**Interfaces:**
- Consumes: everything.
- Produces: a verified stack + a report of anything that needs the deploy machine or a browser.

- [ ] **Step 1: Clean rebuild** — `docker compose down && docker compose up -d --build`; `docker compose ps` → caddy, auth, homepage, litellm, litellm-db, hermes all Up; litellm/postgres/hermes healthy (hermes can take ~2 min on first start).

- [ ] **Step 2: Curl battery** (`. ./.env` first; every line must match):

```sh
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:2023/           # 302 (to /auth/login)
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:2023/auth/login # 200
# old-cookie rejection (Review Focus #6):
curl -s -o /dev/null -b "morgoth_session=123.deadbeef" -w '%{http_code}\n' http://127.0.0.1:2023/   # 302
curl -s -o /dev/null -c /tmp/cj -w '%{http_code}\n' -d "username=$WEB_USER&password=$WEB_PASSWORD&rd=/" http://127.0.0.1:2023/auth/login   # 303
curl -s -o /dev/null -b /tmp/cj -w '%{http_code}\n' http://127.0.0.1:2023/          # 200
curl -s http://127.0.0.1:2023/litellm/health/readiness                            # {"status":"healthy","db":"connected"}
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:9119/                    # 401
curl -s -o /dev/null -w '%{http_code}\n' -u "$HERMES_DASHBOARD_BASIC_AUTH_USERNAME:$HERMES_DASHBOARD_BASIC_AUTH_PASSWORD" http://127.0.0.1:9119/   # 200
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:2023/hermes/             # 200 or 302
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:2023/strata/             # 502 (expected: no strata here)
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:2023/admin/              # 302 (login gate; admin not running here)
rm -f /tmp/cj
cargo test && docker compose config -q                                           # pass / silent
```

- [ ] **Step 3: PUBLISH_PORT override** — `PUBLISH_PORT=2025 docker compose up -d caddy`; `curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:2025/auth/login` → 200; then `PUBLISH_PORT=2023 docker compose up -d caddy` to restore. (If the Caddyfile `{$PUBLISH_PORT:2023}` placeholder misbehaves, fallback: hardcode `:2023` in the site line and drop `PUBLISH_PORT` from compose + `.env.example` + docs — record which happened.)

- [ ] **Step 4: Browser/manual steps** (hand to the user or do with browser tooling; each is a pass/fail report):
  1. Sign in at `http://localhost:2023` → homepage renders, title "Homelab", hermes tile green (Task 4's fallback if not), strata tile "down" (expected).
  2. LiteLLM first login: toggle `disable_env_credential_login`, restart litellm, create the admin account at `/litellm/ui`, toggle back, restart (README's flow).
  3. Add a model through the LiteLLM UI (any endpoint the user has — e.g. OpenRouter), then `curl` a chat completion through `http://localhost:2023/litellm/v1/chat/completions` with the master key.
  4. Open `/hermes/`, sign in with the dashboard creds, run `/model` (empty list is expected until step 3's model exists; after it, the LiteLLM-discovered model should appear).

- [ ] **Step 5: Deploy-machine notes** — report to the user: the migration steps (README "Upgrading from morgoth") still need to run on the Linux box, including `./install-strata.sh` there and the volume copy; verify `ss -ltn` shows every host-facing port on `127.0.0.1` only.

- [ ] **Step 6: Commit anything fixed forward** during verification (with the same no-attribution rule); otherwise no commit.