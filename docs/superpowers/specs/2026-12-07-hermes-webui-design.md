# Hermes WebUI integration — design

Date: 2026-12-07
Status: approved pending sign-off

## Intent

Give the existing Hermes agent a full-featured browser chat UI
([nesquena/hermes-webui](https://github.com/nesquena/hermes-webui)), running as its
own container, reachable through the caddy front door and linked from the homepage.
No new user-facing credentials.

## Goals / non-goals

- Goals: containerized WebUI; chat turns executed by the existing `hermes`
  container's gateway; `/webui/` route behind caddy; homepage tile; login reuses
  the hermes dashboard password.
- Non-goals: replacing the `/hermes/` dashboard (both stay); touching LiteLLM
  config, strata/admin routes, or the Rust services.
- Anti-goal: a second live agent process against hermes's state directory.

## Approaches considered

1. **Gateway-client mode (chosen).** The WebUI runs with
   `HERMES_WEBUI_CHAT_BACKEND=gateway` and drives the existing hermes container's
   Gateway API server (`:8642`, opened by `API_SERVER_KEY`). The WebUI container is
   a thin client; hermes stays the single agent. Upstream-documented, matches
   "connect to the gateway we have". Trade-off: a few WebUI routes answer 409 in
   gateway mode (background tasks, compression, non-streaming chat, git commit
   message) and conversations created in CLI/messaging show read-only.
2. **Two-container shared-state (upstream compose topology).** WebUI runs the
   agent in-process against a shared home volume. Rejected: assumes
   `HERMES_HOME=/home/hermes/.hermes` and a separate agent-source volume that this
   repo's hermes service does not use, spawns a second agent against the same
   state, and tools then execute in the WebUI container (upstream #681).

## Design (my calls, correctable)

- **Image:** `ghcr.io/nesquena/hermes-webui:latest` (consistent with the other
  unpinned upstream images here).
- **New compose service `hermes-webui`:** on `backend`, no published ports (caddy
  is the only door), `depends_on: hermes (service_started)`, restart
  `unless-stopped`. Env: image defaults (`HERMES_WEBUI_HOST=0.0.0.0`,
  `HERMES_WEBUI_PORT=8787`),
  `HERMES_WEBUI_STATE_DIR=/home/hermeswebui/.hermes/webui`,
  `HERMES_WEBUI_PASSWORD=${HERMES_DASHBOARD_BASIC_AUTH_PASSWORD}`,
  `HERMES_WEBUI_CHAT_BACKEND=gateway`,
  `HERMES_WEBUI_GATEWAY_BASE_URL=http://hermes:8642`,
  `HERMES_WEBUI_GATEWAY_USE_RUNS_API=true` (approval cards),
  `HERMES_WEBUI_SKIP_ONBOARDING=1`.
  New pinned volume `homelab-hermeswebui-data` at `/home/hermeswebui/.hermes`.
- **Gateway API key:** reuse `LITELLM_MASTER_KEY` as `API_SERVER_KEY` on the
  `hermes service — no new secret, and the container already holds it. The key
  never reaches the browser (server-side WebUI→gateway calls only). Alternative if
  separation is ever wanted: a dedicated `API_SERVER_KEY` in `.env`. Also adds
  `API_SERVER_ENABLED=true` and `API_SERVER_HOST=0.0.0.0` (listener must answer
  across the backend network; still no published port).
- **Auth:** the WebUI login page is password-only (no username field), so
  "same creds as the hermes gateway" means the same password:
  `HERMES_DASHBOARD_BASIC_AUTH_PASSWORD`. The route is *not* behind `import
  login` — same pattern as `/hermes/` ("keeps its own login"). One less wall, one
  less cred; the password is already required in `.env`.
- **Caddy:** `redir /webui /webui/` +
  `handle /webui/* { route { uri strip_prefix /webui; reverse_proxy hermes-webui:8787 } }`.
  The WebUI resolves assets and API routes relative to the page (upstream docs
  explicitly support subpath mounts like `/hermes/`), so no
  `X-Forwarded-Prefix` needed.
- **Homepage:** new tile under *Agents*: `Hermes WebUI`, `href: /webui/`,
  `siteMonitor: http://hermes-webui:8787/health`. No widget credentials.
- **`.env`:** no changes — no new secrets. `.env.example` gets a comment line
  noting the WebUI reuses the dashboard password and the master key.
- **Docs:** README URL/login table row; a short `docs/hermes-webui.md` covering
  gateway mode, the 409 route list, and the upgrade caveat (recreate the WebUI
  container after pulling a newer image).

## Verification (build-time)

1. `docker compose config -q`.
2. Recreate `hermes`; confirm the `:8642` listener answers with the key (this
   also proves the agent image supports `API_SERVER_KEY`).
3. `hermes-webui` healthy; `/health` OK; log in through caddy `/webui/` with the
   dashboard password; send one chat turn end-to-end (proves gateway mode +
   LiteLLM path).
4. Homepage tile shows the service online.
5. Note in docs which WebUI features are gateway-mode-limited, verified live.

## Risks

- Agent image version may not support `API_SERVER_KEY`/runs API — step 2 of
  verification catches it before any WebUI work matters.
- Subpath mount edge cases (login redirect, SSE streaming) — verified live in
  step 3; fallback would be a loopback-only publish, which we avoid by default.
- Workspace file browsing in gateway mode is unverified; if it does not work
  against the gateway's filesystem, document it rather than mount hermes's data
  into the WebUI container.
