# homelab

A reverse proxy, login page, dashboard, OpenAI-compatible [LiteLLM](https://docs.litellm.ai)
proxy, and agent gateway for a self-hosted LLM machine. Models and endpoints — local or cloud —
are added at runtime in the LiteLLM UI; no particular model server is assumed. It can be
published through a single port, e.g. with [Tailscale Funnel](https://tailscale.com/kb/1223/funnel).

```
internet ── TLS terminator (e.g. Tailscale Funnel) ──> caddy 127.0.0.1:2023
                                                        ├─ /            homepage      (login page)
                                                        ├─ /litellm/    LiteLLM API + UI (its own keys / accounts)
                                                        ├─ /hermes/     Hermes Agent gateway (its own login)
                                                        ├─ /auth/       login + session cookie service
                                                        ├─ /admin/      strata control page (optional, login page, token injected)
                                                        └─ /strata/     strata's own chat UI (optional)
```

caddy and homepage are host-networked (they need host-loopback reach for `/admin/`, `/strata/`
and status widgets); everything else runs on a bridge network with loopback-only published ports.
Nothing host-facing binds `0.0.0.0`.

## Services

| Piece | Runs as | Port | Notes |
| --- | --- | --- | --- |
| [caddy](caddy/Caddyfile) | docker (host net) | 2023 | path routing, `forward_auth` to the login service |
| [homelab-auth](services/auth) | docker | 2024 (loopback) | Rust login page; stateless HMAC-signed session cookie, no database |
| [homepage](homepage/) | docker (host net) | 3000 | [gethomepage.dev](https://gethomepage.dev) dashboard with live status widgets |
| [litellm](litellm/config.yaml) + postgres | docker | 4000 (loopback) | OpenAI-compatible proxy, virtual keys, logs, spend; **models live in its database** |
| hermes | docker | 9119 (loopback) | Hermes Agent gateway; takes its models from LiteLLM; its own login |
| strata *(optional)* | systemd user unit | 2026 | your inference server; installed and started only if you choose |
| [homelab-admin](services/admin) *(optional)* | systemd user unit | 2027 | control page: start / stop / restart strata, tail its logs |

The two Rust services have unit tests (`cargo test`).

## Run it

Prerequisites: docker with the compose plugin (Linux is the primary target; Docker Desktop needs
its host networking feature, 4.34+, for caddy and homepage). Rust and systemd are needed only
for the optional [strata extras](docs/strata.md).

1. **Get the code**

   ```sh
   git clone https://github.com/shawonashraf/homelab.git && cd homelab
   ```

2. **Configure** — `cp .env.example .env && chmod 600 .env`, then fill in every required value:

   | Variable | What it is | Example value |
   | --- | --- | --- |
   | `WEB_USER` / `WEB_PASSWORD` | login page credentials | your name / `openssl rand -hex 16` |
   | `AUTH_SECRET` | signs session cookies; rotating it logs everyone out | `openssl rand -hex 32` |
   | `ADMIN_TOKEN` | strata control page password (optional feature) | `openssl rand -hex 16` |
   | `LITELLM_MASTER_KEY` | LiteLLM admin key; also what hermes uses | `sk-` + `openssl rand -hex 16` |
   | `LITELLM_SALT_KEY` | encrypts keys stored in LiteLLM's DB — never change after first start | `openssl rand -hex 32` |
   | `POSTGRES_PASSWORD` | LiteLLM's database | `openssl rand -hex 16` |
   | `HERMES_DASHBOARD_BASIC_AUTH_USERNAME` / `_PASSWORD` | hermes dashboard login | any username / `openssl rand -hex 16` |
   | `HOMEPAGE_ALLOWED_HOSTS` | dashboard host check | `*` or your public hostname |

   Optional values (publishing port, session TTL, hermes model pinning, the Claude Code
   classifier, the strata key) are commented in `.env.example`.

3. **Install** — `./install.sh`. It refuses empty required values, runs
   `docker compose up -d --build`, and never touches strata. Re-runnable.

4. **Sign in** — open http://localhost:2023 and sign in with `WEB_USER` / `WEB_PASSWORD`.
   To publish: `sudo tailscale funnel --bg 2023` (`PUBLISH_PORT` in `.env` changes caddy's port;
   anything that terminates TLS and forwards to it works — cloudflared, nginx, caddy with a real
   domain).

5. **Create your LiteLLM account** (one-time) — the proxy UI is locked until a database admin
   exists: briefly allow env login, sign in as `admin` with the master key, create your user,
   lock it again. Steps: [docs/litellm.md](docs/litellm.md#first-ui-login-one-time).

6. **Add your first model** — in the LiteLLM UI (`/litellm/ui`), add your endpoint: a cloud
   provider (e.g. OpenRouter: model `openrouter/<model>` + its key) or an OpenAI-compatible
   server (provider `openai`, `api_base: http://<host>:<port>/v1`, key). Then verify:

   ```sh
   . ./.env
   curl -s http://localhost:4000/litellm/v1/models -H "Authorization: Bearer $LITELLM_MASTER_KEY"
   curl -s http://localhost:4000/litellm/v1/chat/completions \
     -H "Authorization: Bearer $LITELLM_MASTER_KEY" -H 'Content-Type: application/json' \
     -d '{"model":"<model from the UI>","messages":[{"role":"user","content":"hi"}]}'
   ```

7. **Optional add-ons** — [Hermes agent gateway](docs/hermes.md) · [Claude Code with a local
   auto-mode classifier](docs/claude-code.md) · [strata control page](docs/strata.md).

## Day-2 operations

- After editing `.env`: `docker compose up -d`. After editing `litellm/config.yaml` or
  `caddy/Caddyfile` (bind-mounted): `docker compose restart litellm caddy`.
- Logs: `docker compose logs -f <service>`.
- Security posture: [docs/security.md](docs/security.md).

## Docs

| Doc | Contents |
| --- | --- |
| [docs/litellm.md](docs/litellm.md) | first UI login, adding models/endpoints, API and keys |
| [docs/hermes.md](docs/hermes.md) | agent gateway: login, models, operations |
| [docs/strata.md](docs/strata.md) | optional strata install, control page, serving through LiteLLM |
| [docs/claude-code.md](docs/claude-code.md) | Claude Code against LiteLLM + auto-mode classifier |
| [docs/upgrading.md](docs/upgrading.md) | migrating a machine from the old `morgoth` name |
| [docs/security.md](docs/security.md) | security notes |
| [AI_INSTALL.md](AI_INSTALL.md) | agent-driven installation guide |
| [CLAUDE.md](CLAUDE.md) | non-obvious decisions, for coding agents |

## Development

`cargo test` (both Rust services) and `docker compose config -q` (validate compose changes
before `up`). Licensed [MIT](LICENSE).