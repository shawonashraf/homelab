# Homelab rewrite design

Date: 2026-12-06
Status: approved. Approach and the four decisions confirmed by the user; builder check ran,
Q1 (networking) decided by the user — host-network the edge containers (option 1 below);
Q2–Q6 settled as marked inline.

## Intent and why

Replace the current `morgoth` setup with `homelab`: a portable, Docker-first front door for a
self-hosted LLM machine. Today the project assumes a Strata inference server on
`127.0.0.1:2026` with a fixed model name, everything runs with `network_mode: host`, and the two
custom services are Python. The rewrite:

1. **Decouples from Strata.** Any OpenAI-compatible inference endpoint — local or cloud (OpenRouter,
   Anthropic, a vLLM box on another port) — can be added through the LiteLLM UI. No model names,
   endpoints, or ports are hardcoded anywhere in the repo.
2. **Moves the custom services to Rust.** The port is already half-done on branch
   `feat/rewrite-for-homelab` (uncommitted): `services/auth` and `services/admin` are complete axum
   services with unit tests; auth has a Dockerfile. Finish the migration and delete the Python.
3. **Containerizes everything the project owns** — homepage, LiteLLM (+ Postgres), auth, hermes —
   on a bridge network, so the stack runs on any Docker host, not just this Linux box.
4. **Makes Strata opt-in.** Strata is a rolling dev project whose setup differs per machine; it must
   never be started or enabled by default. Its control page and unit file stay in the repo as an
   optional extra.

## Goals

- `docker compose up -d --build` brings up caddy, homepage, auth, litellm + postgres, and hermes on
  a fresh machine with only a filled-in `.env`.
- Models and endpoints are managed at runtime in the LiteLLM UI (`STORE_MODEL_IN_DB: true`), stored
  in Postgres. The repo ships no `model_list`.
- The whole project is renamed `morgoth` → `homelab` (packages, binaries, cookie, unit file,
  container env, docs). The repo directory is already `~/Projects/homelab`.
- `install.sh` installs only the core stack; a separate opt-in script installs the Strata pieces.
- README, CLAUDE.md, and AI_INSTALL.md rewritten to match.

## Non-goals

- No integration of the separate `~/Projects/hermes-docker` stack (ByteRover memory, core-sync,
  db-sync, its own LiteLLM). That project stays independent; homelab runs a single hermes gateway
  service.
- No custom model-management UI — the LiteLLM UI is it.
- No changes to Strata itself (separate project).
- No Kubernetes or Helm; plain docker compose.

## Anti-goals (things that would make this a failure)

- Re-adding `UI_USERNAME`/`UI_PASSWORD` env login to LiteLLM (deliberately disabled; the only UI
  login is the database admin account).
- Core-stack files (`compose.yaml`, `litellm/config.yaml`, `install.sh`, `.env.example`,
  `services/`) referencing port 2026, a model name, or loopback inference endpoints. The Strata
  opt-in files (`systemd/`, `install-strata.sh`, the optional Caddyfile/homepage fragments) are
  exempt — they ship enabled and are inert (dead routes, "down" tiles) on machines without Strata;
  that is documented, not a defect. (Builder-check Q4, my call.)
- Running the strata control service inside a container (it drives `systemctl --user` on the host).
- Making strata.service start or enable by default.

## Constraints

- The admin control service must run on the host (systemd user units, `journalctl`). It is optional
  and built from the Rust workspace with cargo.
- The hermes gateway runs from the public `nousresearch/hermes-agent` image; its exact required env
  and internal gateway port follow that image's requirements (see Open items). The previous setup
  proxied a host-started gateway on `:9119`; in compose it becomes a container on the compose
  network.
- `LITELLM_SALT_KEY` must never change once set (encrypts DB-stored credentials) — keep the warning.
- Existing `.env` secrets carry over where names allow; renames are called out in the migration notes.

## Approaches considered

- **Models: empty bootstrap config + LiteLLM UI (chosen)** vs templating `litellm/config.yaml` from
  `.env`. The template keeps a per-machine file, needs a container restart to change, and re-couples
  the repo to endpoints. The UI stores models in Postgres, needs no restart, and works identically
  on every machine.
- **Hermes: single gateway service in this compose (chosen)** vs folding in hermes-docker's full
  stack. hermes-docker bundles its own LiteLLM + Postgres + sync machinery; integrating it would
  duplicate half of this project. The gateway image alone, pointed at homelab's LiteLLM, satisfies
  "hermes runs inside docker".
- **Networking: host-network the edge containers that need host reach (chosen, user decision)**
  vs pure bridge (caddy a plain container; admin/strata bound to non-loopback) vs pure bridge with
  Strata fragments opt-in. On Linux, bridge containers cannot reach services bound to host
  `127.0.0.1`, and two host-resident services are exactly that (admin `:2027`, strata `:2026`).
  Host-networking caddy + homepage preserves the loopback-only exposure posture and leaves the
  strata/admin units untouched; pure bridge would put the start/stop control page on the LAN;
  opt-in fragments would take Strata off the default dashboard. The rest of the stack (auth,
  litellm, postgres, hermes) moves to a bridge network with loopback-only published ports. A side
  benefit: the Caddyfile's proxy targets stay `127.0.0.1:<port>` either way, so it barely changes.
  Caveat documented for users: a host-resident endpoint added to LiteLLM (e.g. strata on this
  machine) must bind a non-loopback address to be reachable from the bridge-network litellm
  container; its chat UI and control page keep working loopback-only through caddy regardless.
- **Strata: opt-in script (chosen)** vs removing the Strata integration entirely. The control page
  (start/stop/restart/logs) is useful on machines that do run Strata, and the Rust service is
  already written; it just must not be installed or started by default.

## Architecture

```
tailscale funnel (TLS) ──> caddy            [container, host network] binds 127.0.0.1:2023
                            ├─ /            homepage  [container, host network] :3000
                            ├─ /litellm/    litellm   [bridge, publishes 127.0.0.1:4000]
                            │               postgres  [bridge, not published]
                            ├─ /hermes/     hermes gateway [bridge, publishes 127.0.0.1:9119]
                            ├─ /auth/       homelab-auth   [bridge, publishes 127.0.0.1:2024]
                            ├─ /admin/      homelab-admin  [host process, 127.0.0.1:2027, optional]
                            └─ /strata/     strata         [host process, 127.0.0.1:2026, optional]

host, opt-in (install-strata.sh):
  strata.service            the user's inference server, untouched
  homelab-admin.service     control page on 127.0.0.1:2027
```

Caddy and homepage are host-networked because they need host-loopback reach (the `/admin/` and
`/strata/` routes; the homepage status widgets). Everything else is on one bridge network: the
services talk to each other by DNS name (litellm→postgres, hermes→litellm) and publish
loopback-only ports where caddy or the widgets need them. All host-facing addresses stay
`127.0.0.1` — nothing binds `0.0.0.0`.

### Core compose services

| Service | Image / build | Network | Notes |
| --- | --- | --- | --- |
| caddy | `caddy:2-alpine` | host | binds `127.0.0.1:${PUBLISH_PORT:-2023}`; same routing as today (proxy targets stay `127.0.0.1:<port>`); injects `ADMIN_TOKEN` for `/admin/`; `forward_auth` to auth |
| auth | build `services/auth/Dockerfile` | bridge, publishes `127.0.0.1:2024` | replaces the python image; env `WEB_USER`, `WEB_PASSWORD`, `AUTH_SECRET`, `AUTH_TTL_SECONDS`; cookie renamed to `homelab_session` |
| homepage | `ghcr.io/gethomepage/homepage` | host | binds `127.0.0.1:3000`; config renamed; Strata tiles stay (show "down" when absent); Hermes tile points at the gateway |
| postgres | `postgres:17-alpine` | bridge, not published | unchanged role; volume pinned `homelab-pgdata` |
| litellm | `ghcr.io/berriai/litellm-database:main-stable` | bridge, publishes `127.0.0.1:4000` | `config.yaml` holds only `general_settings`; `STORE_MODEL_IN_DB: "True"`; `SERVER_ROOT_PATH: /litellm` |
| hermes | `nousresearch/hermes-agent` | bridge, publishes `127.0.0.1:9119` | configured at start to use LiteLLM as provider (`LLM_BASE_URL=http://litellm:4000/litellm/v1` — the root path applies inside the compose network too — api key = `LITELLM_MASTER_KEY`); gateway proxied at `/hermes/` with prefix strip + `X-Forwarded-Prefix` |

Host-resident endpoints added to LiteLLM (e.g. strata on this machine) must bind a non-loopback
address to be reachable from the bridge-network litellm container — strata's own config, a
per-machine decision. Its chat UI and control page work loopback-only through caddy regardless.

### Hermes service detail

Follows `~/Projects/hermes-docker/docker-compose.yml` as the reference, stripped to the gateway:

- Image `nousresearch/hermes-agent`, home in a named volume (`hermes-data`) — the image's gateway
  refuses a home it does not own, so no bind mount for `/opt/data`.
- Start command: `hermes config set` the LiteLLM provider (name, base_url, api_key from env,
  `discover_models true`), set `model.default` from optional `LLM_MODEL_NAME`, then
  `exec hermes gateway run`. No ByteRover, no core-sync, no db-sync, no restore step.
- Required env beyond the above (e.g. whether `EXA_API_KEY` / `web.backend exa` is needed for the
  gateway alone) is an open item — resolve from the image's docs/entrypoint during implementation.
  If EXA turns out to be hard-required, it goes into `.env.example` (hermes-docker already requires
  it, so the user has one); hermes stays default-on per the approved design. (My call, Q5.)
- Working directory: gitignored `hermes_wd/` bind mount at `/workdirectory` + `terminal.cwd`,
  same as hermes-docker — artifacts stay visible on the host and move with the folder. (My call,
  Q5.)
- Caddy keeps the `/hermes/` block: strip prefix, `X-Forwarded-Prefix: /hermes`, no login page
  (Hermes has its own auth).

### Strata opt-in path

- `systemd/strata.service` stays as-is (user-owned; assumes `~/Projects/strata`).
- `systemd/homelab-admin.service` (renamed from `morgoth-admin.service`): `ExecStart` runs
  `target/release/homelab-admin` built from the workspace; `EnvironmentFile` = repo `.env`.
- `install-strata.sh` (new, opt-in): `cargo build --release -p homelab-admin`, symlink both unit
  files into `~/.config/systemd/user/`, `daemon-reload`, enable + start `homelab-admin.service`.
  It does **not** start or enable `strata.service`; the README says to start it when wanted
  (`systemctl --user start strata.service`). Re-runnable.
- `homelab-admin` env: `ADMIN_TOKEN`, `STRATA_UNIT`, `STRATA_URL` (default
  `http://127.0.0.1:2026/v1` — host loopback, correct because admin runs on the host),
  `STRATA_API_KEY` (renamed from `STRATA_SERVER_MORGOTH_KEY`; only the optional status probe uses
  it).
- Homepage keeps the Strata tile + "Strata control" tile. On machines without Strata they render
  "down"; README documents removing them.

### Install scripts

- `install.sh` (core only): check docker + compose plugin, copy `.env.example` → `.env` if missing
  and abort with a message if values are unfilled, `docker compose up -d --build`, print URLs
  including the LiteLLM first-login reminder. No systemd, no strata, no pkill.
- `install-strata.sh`: as above.
- Platform target (my call, builder-check Q6): the **core stack** runs on any Docker host — Linux
  or Docker Desktop (host networking, if needed by the chosen networking option, requires Docker
  Desktop 4.34+). Only the **optional Strata extras** (systemd units, `install-strata.sh`) require
  Linux + systemd. README requirements and install.sh checks reflect that split; the
  `loginctl enable-linger` advice moves to the Strata docs.

### Rename map

| Old | New |
| --- | --- |
| cargo packages `morgoth-auth` / `morgoth-admin` | `homelab-auth` / `homelab-admin` |
| binaries `morgoth-auth` / `morgoth-admin` | `homelab-auth` / `homelab-admin` |
| cookie `morgoth_session` | `homelab_session` (logs everyone out once) |
| unit `morgoth-admin.service` | `homelab-admin.service` |
| env `STRATA_SERVER_MORGOTH_KEY` | `STRATA_API_KEY` |
| page titles "Morgoth · sign in" | "Homelab · sign in" |
| `WEB_PASSWORD` compared "by auth/server.py" (docs) | by `homelab-auth` |
| README / CLAUDE.md / AI_INSTALL.md content | rewritten for the new architecture |

Container names (`caddy`, `auth`, `homepage`, `litellm`, `litellm-db`) are already generic; keep.
New: `hermes`.

### Deletions

- `auth/server.py`, `auth/test_auth.py`, `admin/server.py`, `admin/test_admin.py` (once the Rust
  services are wired into compose/scripts and `cargo test` passes).
- All strata references from `install.sh`, compose, and `litellm/config.yaml`.

## Migration notes for the deploy machine

Checked 2026-12-06: this Mac has no live compose project and no `morgoth_pgdata` volume — it is
the dev machine. The deploy machine (Linux, has `~/Projects/morgoth` and a `morgoth_pgdata`
volume) needs:

- **Pin volume names in compose** (`name: homelab-pgdata`, `homelab-caddy-data`,
  `homelab-hermes-data`) so a project/directory rename can never orphan them again. (My call,
  builder-check Q2.)
- **One-time postgres volume copy** before the first `up` from the renamed directory:
  `docker volume create homelab-pgdata && docker run --rm -v morgoth_pgdata:/from -v homelab-pgdata:/to alpine cp -a /from/. /to/`
  (models, virtual keys, and the LiteLLM admin account live there). Old volume kept until verified.
- **Repo at `~/Projects/homelab`**: move `~/Projects/morgoth` → `~/Projects/homelab` (git remote
  is already `homelab`); the admin unit's `EnvironmentFile` path changes accordingly.
- `.env`: rename `STRATA_SERVER_MORGOTH_KEY` → `STRATA_API_KEY`; add `LLM_MODEL_NAME` (optional);
  everything else carries over.
- The cookie rename logs all browsers out once.
- `morgoth-admin.service` must be stopped/disabled and replaced by `homelab-admin.service` via
  `install-strata.sh` (Strata keeps running; the control page reloads).

## LiteLLM first admin login (fresh machine)

Unchanged from today: `disable_env_credential_login: true` ships in the bootstrap config, so the
first UI login is the documented one-time toggle (comment the line out, sign in as `admin` +
master key, create your own admin user, put it back, restart). No auto-provisioning, no env
credential login. `install.sh` prints a reminder; AI_INSTALL.md keeps it as an explicit step.
(My call, builder-check Q3 — the flow already exists and is fail-closed.)

## Testing and verification

- `cargo test` for both services (existing unit tests, updated for the rename).
- `docker compose config -q`.
- On this machine: full `docker compose up -d --build`; verify login page → homepage, LiteLLM UI
  login, add an endpoint/model through the UI, chat completion through `/litellm/v1`, hermes
  gateway reachable at `/hermes/`, and `/admin/` control page after `install-strata.sh` with
  strata running.

## Open items (left to the builder, verify during implementation)

1. Hermes image specifics: internal gateway port, whether `EXA_API_KEY`/`web.backend exa` is
   required for `hermes gateway run` alone, and the minimal `hermes config set` sequence. Source:
   the `nousresearch/hermes-agent` image docs and `~/Projects/hermes-docker` (working reference).
2. Exact `litellm/config.yaml` bootstrap contents (general_settings only) — confirm LiteLLM starts
   cleanly with an empty `model_list` and `STORE_MODEL_IN_DB: "True"`.
3. Whether to keep `STRATA_SERVER_MORGOTH_KEY` as a fallback env name for one release; decision:
   no, rename cleanly (project is pre-1.0 and self-hosted).