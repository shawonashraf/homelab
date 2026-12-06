# homelab

A single front door for a self-hosted LLM box: one reverse proxy, one login page, a dashboard, an
OpenAI-compatible [LiteLLM](https://docs.litellm.ai) proxy, and an agent gateway. Any inference
endpoint — local or cloud — wires in at runtime through the LiteLLM UI; nothing here assumes a
particular model server. Publish it through a single port, e.g. with
[Tailscale Funnel](https://tailscale.com/kb/1223/funnel).

```
internet ── TLS terminator (e.g. Tailscale Funnel) ──> caddy 127.0.0.1:2023
                                                        ├─ /            homepage      (login page)
                                                        ├─ /litellm/    LiteLLM API + UI (its own keys / accounts)
                                                        ├─ /hermes/     Hermes Agent gateway (its own login)
                                                        ├─ /auth/       login + session cookie service
                                                        ├─ /admin/      strata control page (optional, login page, token injected)
                                                        └─ /strata/     strata's own chat UI (optional)
```

caddy and homepage are host-networked (they need host-loopback reach for `/admin/`, `/strata/` and
status widgets); everything else runs on a bridge network with loopback-only published ports.
Nothing host-facing binds `0.0.0.0`.

## What's in the box

| Piece | Runs as | Port | Notes |
| --- | --- | --- | --- |
| [caddy](caddy/Caddyfile) | docker (host net) | 2023 | path routing, `forward_auth` to the login service |
| [homelab-auth](services/auth) | docker | 2024 (loopback) | Rust login page; stateless HMAC-signed session cookie, no database |
| [homepage](homepage/) | docker (host net) | 3000 | [gethomepage.dev](https://gethomepage.dev) dashboard with live status widgets |
| [litellm](litellm/config.yaml) + postgres | docker | 4000 (loopback) | OpenAI-compatible proxy, virtual keys, logs, spend; **models live in its database** |
| hermes | docker | 9119 (loopback) | Hermes Agent gateway; takes its models from LiteLLM; its own login |
| strata *(optional)* | systemd user unit | 2026 | your inference server; installed and started only if you choose |
| [homelab-admin](services/admin) *(optional)* | systemd user unit | 2027 | control page: start / stop / restart strata, tail its logs |

The two Rust services have unit tests (`cargo test`) and depend on nothing exotic.

## Requirements

- Docker with the compose plugin. Linux is the primary target; Docker Desktop needs its host
  networking feature (4.34+) for caddy and homepage.
- Rust (`cargo`) and Linux + systemd — only for the optional strata extras (`install-strata.sh`).

## Quick start

Installing with a coding agent? Point it at [AI_INSTALL.md](AI_INSTALL.md).

```sh
cp .env.example .env            # fill in every REQUIRED value; generators are noted inline
./install.sh                    # docker compose up -d --build
```

Then open http://localhost:2023 and sign in with `WEB_USER` / `WEB_PASSWORD`. `install.sh` is
re-runnable, refuses empty required `.env` values, and never touches strata. To publish:
`sudo tailscale funnel --bg 2023` (`PUBLISH_PORT` in `.env` changes caddy's port; anything that
terminates TLS and forwards to it works — cloudflared, nginx, caddy with a real domain).

## Adding models and endpoints

LiteLLM is the API everyone should talk to, and the place endpoints get wired in. Open the UI at
`/litellm/ui` (first login: see [LiteLLM UI accounts](#litellm-ui-accounts)) and add models —
they are stored in the database, so there is no config file to edit and no restart. Cloud
providers work as they are (OpenRouter: `openrouter/<model>` + its key; anything LiteLLM
supports); for an OpenAI-compatible server use provider `openai` with
`api_base: http://<host>:<port>/v1`. A host-resident server (including strata on this machine)
must bind a **non-loopback** address for the litellm container to reach it — strata's own config,
your call per machine; its `/strata/` chat UI works through caddy regardless.

API clients use base URL `https://<your host>/litellm/v1` (locally
`http://localhost:4000/litellm/v1`), model name from the UI, key = `LITELLM_MASTER_KEY` or a
virtual key:

```sh
curl https://<your host>/litellm/v1/chat/completions -H "Authorization: Bearer $LITELLM_MASTER_KEY" \
  -H 'Content-Type: application/json' \
  -d '{"model":"<model>","messages":[{"role":"user","content":"hi"}]}'
```

## Hermes

The agent gateway at `/hermes/` takes its models from the same LiteLLM (live discovery) and has
its own login: `HERMES_DASHBOARD_BASIC_AUTH_USERNAME` / `_PASSWORD` from `.env`. It is
deliberately not behind the main login page so its API clients keep working. Pick the default
model with `/model` inside the dashboard, or pin one with `LLM_MODEL_NAME`.

## Claude Code (optional)

Claude Code can run against this stack with a local model as its auto-mode
classifier (needs Claude Code v2.1.302+). Point it at LiteLLM:

```sh
# shell env or ~/.claude/settings.json "env":
export ANTHROPIC_BASE_URL=http://localhost:4000/litellm
export ANTHROPIC_AUTH_TOKEN="$LITELLM_MASTER_KEY"          # or a virtual key
export ANTHROPIC_DEFAULT_SONNET_MODEL=<a model you added in the UI>
export CLAUDE_CODE_AUTO_MODE_MODEL=<classifier model>      # = CLASSIFIER_MODEL from .env
```

Seed the classifier by setting `CLASSIFIER_MODEL`, `CLASSIFIER_API_BASE` and
`CLASSIFIER_API_KEY` in `.env` (working oMLX values are in `.env.example`), then
`docker compose up -d litellm`. Classifier requests then route through LiteLLM
like any other request. If LiteLLM cannot serve `CLAUDE_CODE_AUTO_MODE_MODEL`,
auto mode denies every checked action — verify with
`claude --permission-mode auto --debug-file cc.log` and a `classifier_request_started`
line naming your model. Don't add the classifier model in the LiteLLM UI as well;
the env seed already serves it. On Linux, a host-resident classifier endpoint must
bind non-loopback (see "Adding models and endpoints").

## Strata (optional)

Strata is a separate, rolling-development inference server. This repo ships a unit file and a
control page for machines that run it; nothing about it is installed or started by default.

```sh
./install-strata.sh                    # builds homelab-admin, installs both user units; does NOT start strata
systemctl --user start strata.service  # when you want the model server (weights load: minutes)
```

- [systemd/strata.service](systemd/strata.service) assumes `~/Projects/strata` with a `.venv` and
  a `strata-<model>.json` config; edit `ExecStart` to match your install.
- Control page: `/admin/` (or `http://localhost:2027` directly, user `admin`, password
  `ADMIN_TOKEN`): Start / Restart / Stop and a log tail; as an API
  `curl -u admin:$ADMIN_TOKEN http://127.0.0.1:2027/status` (also `/start` `/stop` `/restart`,
  `GET /logs`).
- Without `loginctl enable-linger <user>`, the user units stop when you log out. On machines
  without strata the tiles and routes are inert — expected.

## Configuration

All secrets live in `.env` (gitignored); see [.env.example](.env.example). After editing `.env`:
`docker compose up -d`. After editing `litellm/config.yaml` or `caddy/Caddyfile` (bind-mounted,
`up -d` won't notice): `docker compose restart litellm caddy`. `LITELLM_SALT_KEY` must never
change once set; it encrypts credentials stored in postgres.

## LiteLLM UI accounts

`litellm/config.yaml` ships with `disable_env_credential_login: true`, which also blocks signing
in with the master key, so nobody can reach the UI yet. Once, in one sitting: comment that line
out, restart litellm, sign in to `/litellm/ui` as `admin` with the master key, create your own
admin user, put the line back, and restart **immediately** — while env login is on, anyone
holding the master key can sign in as a proxy admin. From then on only database accounts can
sign in. [AI_INSTALL.md](AI_INSTALL.md) step 7 spells this out.

## Upgrading from morgoth

morgoth was this project's former name. On a machine that runs it:

```sh
# 1. stop the old stack, then copy its LiteLLM database into the new pinned volume name
cd ~/Projects/morgoth && docker compose down
docker volume create homelab-pgdata
docker run --rm -v morgoth_pgdata:/from -v homelab-pgdata:/to alpine cp -a /from/. /to/

# 2. free port 9119: hermes used to be a host-started gateway; it is now a compose
#    container publishing 127.0.0.1:9119. Stop whatever served that port before
#    installing (`ss -ltnp | grep 9119` finds it) and disable its autostart.

# 3. rename the checkout (the admin unit's paths assume it)
systemctl --user disable --now morgoth-admin.service
mv ~/Projects/morgoth ~/Projects/homelab

# 4. install here
cd ~/Projects/homelab
#    .env keeps every secret; additionally:
#      - rename STRATA_SERVER_MORGOTH_KEY → STRATA_API_KEY
#      - add HERMES_DASHBOARD_BASIC_AUTH_USERNAME and _PASSWORD (required;
#        install.sh refuses missing values, the dashboard refuses to start without them)
#      - optionally LLM_MODEL_NAME and EXA_API_KEY
./install.sh
./install-strata.sh    # only if you used the strata control page; replaces morgoth-admin.service
```

The session cookie was renamed (`morgoth_session` → `homelab_session`), so every browser signs
in once. Keep `morgoth_pgdata` until the new stack is verified; volumes are pinned by explicit
name now, so future renames cannot orphan them.

## Security notes

- The login page has a one-second delay on failed attempts but no lockout — use a long random
  password. Sessions last 30 days (`AUTH_TTL_SECONDS`); rotating `AUTH_SECRET` logs everyone out.
- Every host-facing port binds loopback only; publish through your TLS terminator, never by
  rebinding services. Services with their own auth (LiteLLM, Hermes) stay outside the login page.

## Development

`cargo test` (both Rust services) and `docker compose config -q` (validate compose changes
before `up`). See [CLAUDE.md](CLAUDE.md) for the non-obvious decisions. Licensed [MIT](LICENSE).