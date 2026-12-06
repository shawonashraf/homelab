# homelab

A single front door for a self-hosted LLM box. One reverse proxy, one login page, a dashboard, an
OpenAI-compatible [LiteLLM](https://docs.litellm.ai) proxy, and an agent gateway — with any
inference endpoint, local or cloud, wired in at runtime. Nothing in this repo assumes a particular
model server. Built to be published through a single port, for example with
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

caddy and homepage run with host networking so they can reach host-resident services (strata, the
control page, status widgets); everything else runs on a bridge network with loopback-only
published ports. Nothing host-facing binds `0.0.0.0`.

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
- Rust toolchain (`cargo`) — only for the optional strata control page (`install-strata.sh`).
- Linux + systemd — only for the optional strata extras.

## Quick start

Installing with a coding agent? Point it at [AI_INSTALL.md](AI_INSTALL.md); it contains the checks,
the adaptations and the verification commands.

```sh
cp .env.example .env            # fill in every REQUIRED value; generators are noted inline
./install.sh                    # docker compose up -d --build
```

Then open http://localhost:2023 and sign in with `WEB_USER` / `WEB_PASSWORD`.

`install.sh` is re-runnable, refuses to start with empty required `.env` values, and never touches
strata.

## Adding models and endpoints

LiteLLM is the API everyone should talk to, and the place endpoints get wired in. Open the UI at
`/litellm/ui` (first login: see [LiteLLM UI accounts](#litellm-ui-accounts)) and add models — they
are stored in the database, so there is no config file to edit and no restart involved. Examples:

- **Cloud providers**: OpenRouter (`openrouter/<model>` + its API key), Anthropic, anything
  LiteLLM supports — the UI walks you through it.
- **Any OpenAI-compatible server**: provider `openai`, `api_base` `http://<host>:<port>/v1`, key.
- **Strata on this machine**: add it like any other endpoint — but a host-resident server must bind
  a **non-loopback** address for the litellm container to reach it (strata's own config, your call
  per machine). Its chat UI at `/strata/` works through caddy regardless.

API clients use base URL `https://<your host>/litellm/v1` (locally `http://localhost:4000/litellm/v1`),
model name from the UI, key = `LITELLM_MASTER_KEY` or a virtual key made in the UI.

```sh
curl https://<your host>/litellm/v1/chat/completions -H "Authorization: Bearer $LITELLM_MASTER_KEY" \
  -H 'Content-Type: application/json' \
  -d '{"model":"<model>","messages":[{"role":"user","content":"hi"}]}'
```

## Hermes

The agent gateway at `/hermes/` takes its models from the same LiteLLM (live discovery) and has its
own login: `HERMES_DASHBOARD_BASIC_AUTH_USERNAME` / `_PASSWORD` from `.env`. It is deliberately not
behind the main login page so its API clients keep working. Pick the default model with `/model`
inside the dashboard, or pin one with `LLM_MODEL_NAME`.

## Strata (optional)

Strata is a separate, rolling-development inference server. This repo ships a unit file and a
control page for machines that run it, but nothing about it is installed or started by default.

```sh
./install-strata.sh                    # builds homelab-admin, installs both user units; does NOT start strata
systemctl --user start strata.service  # when you want the model server (weights load: minutes)
```

- [systemd/strata.service](systemd/strata.service) assumes `~/Projects/strata` with a `.venv` and a
  `strata-<model>.json` config; edit `ExecStart` to match your install.
- The control page lives at `/admin/` (or directly on `http://localhost:2027`, user `admin`,
  password `ADMIN_TOKEN`): Start / Restart / Stop buttons and a log tail. As an API:
  `curl -u admin:$ADMIN_TOKEN http://127.0.0.1:2027/status` (also `/start` `/stop` `/restart`, `GET /logs`).
- Without `loginctl enable-linger <user>`, the systemd user units stop when you log out.
- On machines without strata the dashboard tiles and the two routes are inert — that is expected.

## Publishing

```sh
sudo tailscale funnel --bg 2023
```

`PUBLISH_PORT` in `.env` changes caddy's port (default 2023). Anything that terminates TLS and
forwards to it works (cloudflared, nginx, caddy with a real domain).

## Configuration

All secrets live in `.env` (gitignored); see [.env.example](.env.example) for the list. After
editing `.env`:

```sh
docker compose up -d
```

After editing `litellm/config.yaml` or `caddy/Caddyfile` (bind-mounted, `up -d` won't notice):

```sh
docker compose restart litellm caddy
```

`LITELLM_SALT_KEY` must never change once set; it encrypts credentials stored in postgres.

## LiteLLM UI accounts

`litellm/config.yaml` ships with `disable_env_credential_login: true`, which also blocks signing in
with the master key. For the very first login, comment that line out, restart litellm, sign in to
`/litellm/ui` as `admin` with the master key, create your own admin user, then put the line back and
restart again **immediately**. While the env login is enabled, anyone holding the master key can
sign in as a proxy admin with a shared static secret, so do not leave it on longer than that one
session. From then on only database accounts can sign in. [AI_INSTALL.md](AI_INSTALL.md) step 7
spells this out.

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

The session cookie was renamed (`morgoth_session` → `homelab_session`), so every browser signs in
once. Keep `morgoth_pgdata` until the new stack is verified; volumes are pinned by explicit name
now, so future renames cannot orphan them.

## Security notes

- The login page has a one-second delay on failed attempts but no lockout. Use a long random password.
- Sessions last 30 days (`AUTH_TTL_SECONDS`). Rotating `AUTH_SECRET` logs every browser out.
- Every host-facing port binds loopback only; publish through your TLS terminator, never by rebinding services.
- Services with their own authentication (LiteLLM, Hermes) are deliberately not behind the login page so their API clients keep working.

## Development

```sh
cargo test                  # both Rust services
docker compose config -q    # validate compose changes before up
```

See [CLAUDE.md](CLAUDE.md) for the non-obvious decisions.

## License

[MIT](LICENSE)