# homelab

A local homelab LLM/VLM inference setup for your home network. It uses LiteLLM for model management, with the option to add API keys from any inference endpoints (local or cloud). This setup includes a Caddy reverse proxy that connects a dashboard with user login, LiteLLM, and a Hermes agent gateway under one LAN-accessible address. The complete setup (except inference endpoints, depending on how you choose to use or set them up) is containerised.

```text
home LAN ── http://<lan-host>:2023 ──> caddy 0.0.0.0:2023
                                        ├─ /            homepage      (login page)
                                        ├─ /litellm/    LiteLLM API + UI (its own keys / accounts)
                                        ├─ /admin       oMLX admin dashboard (its own API key)
                                        ├─ /hermes/     Hermes Agent gateway (its own login)
                                        └─ /auth/       login + session cookie service
```

>[!NOTE]
> Every service runs on a bridge network and talks by compose service DNS names. Caddy is the sole
> LAN-facing door (`0.0.0.0:2023`, plain HTTP on your home network); every other published port stays
> loopback-only (`127.0.0.1`).

## Services

| Service | Runs as | Port | Notes |
| --- | --- | --- | --- |
| [caddy](caddy/Caddyfile) | docker | 2023 (LAN) | single LAN-facing door; path routing, `forward_auth` to the login service |
| [homelab-auth](services/auth) | docker | 2024 (loopback) | Rust login page; stateless HMAC-signed session cookie, no database |
| [homepage](homepage/) | docker | 3000 (loopback) | [gethomepage.dev](https://gethomepage.dev) dashboard with live status widgets |
| [litellm](litellm/config.yaml) + postgres | docker | 4000 (loopback) | OpenAI- and Anthropic-compatible proxy, virtual keys, logs, spend; **models live in its database** |
| hermes | docker | 9119 (loopback) | Hermes Agent gateway; memory via Honcho |
| honcho + honcho-deriver + honcho-db | docker | 8000 (loopback) | Self-hosted [Honcho](https://github.com/plastic-labs/honcho) memory server for hermes; all models served through LiteLLM |


## Getting Started

Prerequisites: docker with the compose plugin.

1. **Clone the repository**

   ```sh
   git clone https://github.com/shawonashraf/homelab.git && cd homelab
   ```

2. **Configuration** — You'll need to populate the `.env` file first. In case you would like to begin with a set of auto generarted values, run `setup-env.sh`.


>[!NOTE]
> You can also manually create the `.env` file and then fill in the values below.


   | Variable | What it is | Example value |
   | --- | --- | --- |
   | `WEB_USER` / `WEB_PASSWORD` | login page credentials | your name / `openssl rand -hex 16` |
   | `AUTH_SECRET` | signs session cookies; rotating it logs everyone out | `openssl rand -hex 32` |
   | `LITELLM_MASTER_KEY` | LiteLLM admin key; also what hermes uses | `sk-` + `openssl rand -hex 16` |
   | `LITELLM_SALT_KEY` | encrypts keys stored in LiteLLM's DB — never change after first start | `openssl rand -hex 32` |
   | `POSTGRES_PASSWORD` | LiteLLM's database | `openssl rand -hex 16` |
   | `HERMES_DASHBOARD_BASIC_AUTH_USERNAME` / `_PASSWORD` | hermes dashboard login | any username / `openssl rand -hex 16` |
   | `HOMEPAGE_ALLOWED_HOSTS` | dashboard Host-header allowlist (DNS-rebinding guard; exact `host:port` matches) | `localhost:2023,127.0.0.1:2023`; add your LAN IP / `<hostname>.local:2023` for other home devices |
   | `HONCHO_DB_PASSWORD` | the Honcho memory database | `openssl rand -hex 16` |
   | `HONCHO_MODEL` | Honcho's generation model; a LiteLLM chat model with tool calling | one of your LiteLLM models |
   | `HONCHO_EMBEDDING_MODEL` / `HONCHO_EMBEDDING_DIMENSIONS` | Honcho's embedding model and its vector dimensions | `Qwen3-Embedding-0.6B` / `1024` |
   | `HONCHO_PEER_NAME` | your peer name in Honcho; how hermes files memories about you | your name |

   Optional values (publishing port, session TTL, hermes model pinning, the Claude Code
   classifier) are commented in `.env.example`.

3. **Install** — Afterwards, run `./install.sh` to set up the core services. 



4. **Sign in** — open `http://localhost:2023` on the host, or `http://<lan-ip>:2023` (or `http://<hostname>.local:2023`) from any device on your home network, and sign in with `WEB_USER` / `WEB_PASSWORD`. Make sure each LAN `host:port` you use is listed in `HOMEPAGE_ALLOWED_HOSTS` in `.env` (using lowercase hostnames).

5. **Create your LiteLLM account** (one-time) — the proxy UI is locked until a database admin
   exists: briefly allow env login, sign in as `admin` with the master key, create your user,
   lock it again. Steps: [docs/litellm.md](docs/litellm.md#first-ui-login-one-time).

6. **Add your first model** — in the LiteLLM UI (`/litellm/ui`), add your endpoint, either cloud or local (lm studio, omlx, llama.cpp etc.). To verify that the endpoint is working, run:

   ```bash
   . ./.env
   curl -s http://localhost:2023/litellm/v1/models -H "Authorization: Bearer $LITELLM_MASTER_KEY"
   ```

## Snapshots and Restoring

You can use the snapshot service to manually create snapshots of container data to a directory of your choice. Check  [docs/snapshot.md](docs/snapshot.md) for further details. 

## Using Agents

The setup includes a Hermes agent gateway with self-hosted Honcho memory (all models served through LiteLLM), and also sets up auto mode safeguard classifier for claude code in LiteLLM (required for running claude code in full auto mode). 

## Shutting down the services

- Run `docker compose down` inside the project directory. If you're using docker desktop, you can also stop the containers from there. 

## Security Notes

- Security posture: [docs/security.md](docs/security.md).

## Docs

| Doc | Contents |
| --- | --- |
| [docs/litellm.md](docs/litellm.md) | first UI login, adding models/endpoints, API and keys |
| [docs/hermes.md](docs/hermes.md) | agent gateway: login, models, operations |
| [docs/honcho.md](docs/honcho.md) | self-hosted Honcho memory: services, models, migration, troubleshooting |
| [docs/claude-code.md](docs/claude-code.md) | Claude Code against LiteLLM + auto-mode classifier |
| [docs/upgrading.md](docs/upgrading.md) | migrating a machine from the old `morgoth` name |
| [docs/snapshot.md](docs/snapshot.md) | backing up and restoring the docker volumes |
| [docs/security.md](docs/security.md) | security notes |
| [AI_INSTALL.md](AI_INSTALL.md) | agent-driven installation guide |
| [CLAUDE.md](CLAUDE.md) | non-obvious decisions, for coding agents |
