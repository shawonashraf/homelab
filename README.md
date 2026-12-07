# homelab

A local homelab LLM/VLM inference setup. It uses LiteLLM for model management, with the option to add api keys from any inference endpoints (local or cloud) and can be exposed to the internet via Tailscale Funnel (optional). This setup includes a reverse proxy via caddy which connects a dashboard with user login, LiteLLM and a Hermes agent gateway under the same base url. The complete setup (except inference endpoints, depending on how you choose to use or set them up) is containerised.  

```text
internet ── TLS terminator (e.g. Tailscale Funnel) ──> caddy 127.0.0.1:2023
                                                        ├─ /            homepage      (login page)
                                                        ├─ /litellm/    LiteLLM API + UI (its own keys / accounts)
                                                        ├─ /hermes/     Hermes Agent gateway (its own login)
                                                        ├─ /webui/      Hermes WebUI (dashboard password)
                                                        ├─ /auth/       login + session cookie service
                                                        ├─ /admin/      strata control page (optional, login page, token injected)
                                                        └─ /strata/     strata's own chat UI (optional)
```

>[!NOTE]
> Every service runs on a bridge network and talks by compose service DNS names; caddy and homepage publish
> loopback-only ports (caddy is the door — tailscale funnel fronts it). The optional `/admin/` and `/strata/`
> routes and the strata widget reach host processes through `host.docker.internal`. `0.0.0.0` is not bound to any service.

## Services

| Service | Runs as | Port | Notes |
| --- | --- | --- | --- |
| [caddy](caddy/Caddyfile) | docker | 2023 | path routing, `forward_auth` to the login service |
| [homelab-auth](services/auth) | docker | 2024 (loopback) | Rust login page; stateless HMAC-signed session cookie, no database |
| [homepage](homepage/) | docker | 3000 | [gethomepage.dev](https://gethomepage.dev) dashboard with live status widgets |
| [litellm](litellm/config.yaml) + postgres | docker | 4000 (loopback) | OpenAI- and Anthropic-compatible proxy, virtual keys, logs, spend; **models live in its database** |
| hermes | docker | 9119 (loopback) | Hermes Agent gateway; memory via ByteRover |
| hermes-webui | docker | — (via caddy `/webui/`) | [Hermes WebUI](docs/hermes-webui.md) browser chat |
| byterover | docker (shares hermes netns) | — | ByteRover memory daemon for hermes; follows hermes's model through LiteLLM |
| strata *(optional)* | systemd user unit | 2026 | [Strata](https://github.com/Niko1221/Strata) based inference server |
| [homelab-admin](services/admin) *(optional)* | systemd user unit | 2027 | control page: start / stop / restart strata, tail its logs |


## Getting Started

Prerequisites: docker with the compose plugin. Rust and systemd are needed only
for the optional [strata extras](docs/strata.md).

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
   | `ADMIN_TOKEN` | strata control page password (optional feature) | `openssl rand -hex 16` |
   | `LITELLM_MASTER_KEY` | LiteLLM admin key; also what hermes uses | `sk-` + `openssl rand -hex 16` |
   | `LITELLM_SALT_KEY` | encrypts keys stored in LiteLLM's DB — never change after first start | `openssl rand -hex 32` |
   | `POSTGRES_PASSWORD` | LiteLLM's database | `openssl rand -hex 16` |
   | `HERMES_DASHBOARD_BASIC_AUTH_USERNAME` / `_PASSWORD` | hermes dashboard login | any username / `openssl rand -hex 16` |
   | `HOMEPAGE_ALLOWED_HOSTS` | dashboard Host-header allowlist (DNS-rebinding guard; exact `host:port` matches) | `localhost:2023,127.0.0.1:2023` for local-only; add your public hostname when publishing |

   Optional values (publishing port, session TTL, hermes model pinning, the Claude Code
   classifier, the strata key) are commented in `.env.example`.

3. **Install** — Afterwards, run `./install.sh` to set up the core services.

>[!NOTE]
> Although the repository provides a configuration for Strata, it's optional and you may choose to use any LLM inference provider via LiteLLM. `install.sh` does not install anything related to Strata by default. 



4. **Sign in** — open `http://localhost:2023` and sign in with `WEB_USER` / `WEB_PASSWORD`. If you would like to publish via tailscale funnels, set the `PUBLISH_PORT` value in your `.env` and then run: `sudo tailscale funnel --bg $PUBLISH_PORT`. Alternatively you can also mention the port number in `sudo tailscale funnel --bg port`.

5. **Create your LiteLLM account** (one-time) — the proxy UI is locked until a database admin
   exists: briefly allow env login, sign in as `admin` with the master key, create your user,
   lock it again. Steps: [docs/litellm.md](docs/litellm.md#first-ui-login-one-time).

6. **Add your first model** — in the LiteLLM UI (`/litellm/ui`), add your endpoint, either cloud or local (lm studio, omlx, strata, llama.cpp etc.). To verify that the endpoint is working, run:

   ```bash
   . ./.env
   curl -s http://localhost:2023/litellm/v1/models -H "Authorization: Bearer $LITELLM_MASTER_KEY"
   ```

## Snapshots and Restoring

You can use the snapshot service to manually create snapshots of container data to a directory of your choice. Check  [docs/snapshot.md](docs/snapshot.md) for further details. 

## Using Agents

The setup includes a Hermes agent gateway, alongside Hermes WebUI by default and also sets up auto mode safeguard classifier for claude code in LiteLLM (required for running claude code in full auto mode). 

## Shutting down the services

- Run `docker compose down` inside the project directory. If you're using docker desktop, you can also stop the containers from there. 

## Security Notes

- Security posture: [docs/security.md](docs/security.md).

## Docs

| Doc | Contents |
| --- | --- |
| [docs/litellm.md](docs/litellm.md) | first UI login, adding models/endpoints, API and keys |
| [docs/hermes.md](docs/hermes.md) | agent gateway: login, models, operations |
| [docs/hermes-webui.md](docs/hermes-webui.md) | browser chat UI: gateway mode, login, upgrade |
| [docs/strata.md](docs/strata.md) | optional strata install, control page, serving through LiteLLM |
| [docs/claude-code.md](docs/claude-code.md) | Claude Code against LiteLLM + auto-mode classifier |
| [docs/upgrading.md](docs/upgrading.md) | migrating a machine from the old `morgoth` name |
| [docs/snapshot.md](docs/snapshot.md) | backing up and restoring the docker volumes |
| [docs/security.md](docs/security.md) | security notes |
| [AI_INSTALL.md](AI_INSTALL.md) | agent-driven installation guide |
| [CLAUDE.md](CLAUDE.md) | non-obvious decisions, for coding agents |
