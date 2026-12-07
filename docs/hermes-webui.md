# Hermes WebUI

Browser chat UI for the Hermes agent ([nesquena/hermes-webui](https://github.com/nesquena/hermes-webui)),
at [`/webui/`](http://localhost:2023/webui/) behind the front door. It runs as the `hermes-webui`
compose service and is linked from the homepage dashboard.

## How it connects

The WebUI runs in **gateway-client mode** (`HERMES_WEBUI_CHAT_BACKEND=gateway`): every chat turn is
submitted to the `hermes` container's Gateway API server (`http://hermes:8642`), which stays the
single agent — it owns sessions, tools, approvals, and the LiteLLM model path. The WebUI container
runs no agent of its own and mounts no hermes data; its only persistent state is its own
`homelab-hermeswebui-data` volume (sessions index, settings).

The gateway API is opened by the `hermes` service's `API_SERVER_ENABLED` / `API_SERVER_KEY`
environment. `API_SERVER_KEY` reuses `LITELLM_MASTER_KEY` — no separate secret, and the key never
reaches the browser (it is only used server-side, WebUI → gateway, on the backend network).

## Login

The WebUI's login page is password-only and reuses `HERMES_DASHBOARD_BASIC_AUTH_PASSWORD` — the
same password as the hermes dashboard at `/hermes/`. It is **not** behind the homelab login page
(same pattern as `/hermes/`: the app keeps its own login). No new credential is needed.

## Default model

The WebUI container has no hermes config, so its startup command resolves the default model the
same way the `hermes` service does: the `LLM_MODEL_NAME` pin if set, otherwise the first model
LiteLLM exposes. Without this, gateway runs would request the literal model name `default` and
LiteLLM would reject them. On a fresh install where LiteLLM had no models yet when the WebUI
container first started, the resolver finds nothing and every turn 400s — recreate the WebUI
container after adding the first model. To change the model, set `LLM_MODEL_NAME` in `.env` and recreate
(`docker compose up -d hermes-webui`); the in-UI model picker lists no models because model
auto-detection needs an agent-source mount we deliberately do not have.

## Upgrade

```sh
docker compose pull hermes-webui && docker compose up -d hermes-webui
```

State survives on the pinned `homelab-hermeswebui-data` volume. After an agent-image upgrade,
re-check that the gateway still accepts the master key (the probe in
`docs/superpowers/plans/2026-12-07-hermes-webui.md`, Task 1 Step 4, or simply send a chat turn).

## Gateway-mode limitations

Upstream gateway mode does not route every WebUI feature through the gateway; these answer
`409 gateway_mode_unsupported`: background tasks (`/api/background`, `/api/btw`), conversation
compression, the non-streaming `/api/chat` fallback, update summaries, and git commit-message
generation. Conversations created in the CLI, TUI, or messaging apps are read-only in the WebUI.

The workspace file panel browses the **WebUI container's** `/workspace` (empty), not the hermes
agent's workspace — the agent's files stay in the hermes container by design. Use the hermes
dashboard or the agent's own tools for file work; the WebUI is the chat surface.

The memory panel (`/api/memory`) has the same split: it reads the **WebUI container's** hermes
home (`~/.hermes/memories`, empty here), not the gateway's — so it shows no MEMORY.md/USER.md
even though the agent loads them from its own data volume and uses them in every run. Checking
memory contents means asking the agent or reading the `hermes-data` volume, not the WebUI panel.

## Ops notes

- Recreating the `hermes` container changes its container ID; `byterover` (which shares hermes's
  network namespace) must then be re-upped: `docker compose up -d byterover`.
- A stale `API_SERVER_KEY` inside the hermes data volume's `.env` overrides the compose-provided
  one (the agent's profile secret store wins over the container environment). If gateway auth
  suddenly 401s with the master key, check `/opt/data/.env` in the hermes container for an
  `API_SERVER_KEY` line and remove it, then recreate hermes and byterover.
