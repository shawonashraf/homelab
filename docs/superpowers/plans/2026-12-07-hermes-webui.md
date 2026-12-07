# Hermes WebUI Integration Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Run nesquena/hermes-webui as a compose service that drives the existing hermes container's gateway API, reachable at `/webui/` through caddy, with a homepage tile and no new credentials.

**Architecture:** The WebUI container is a thin client (`HERMES_WEBUI_CHAT_BACKEND=gateway`) calling the hermes container's Gateway API server on `:8642` (opened by `API_SERVER_KEY`, set to the existing `LITELLM_MASTER_KEY`). Caddy proxies `/webui/` with prefix stripped, like `/hermes/`. The WebUI's own login page is protected by `HERMES_DASHBOARD_BASIC_AUTH_PASSWORD` (its login is password-only).

**Tech Stack:** Docker Compose, caddy, gethomepage, bash/curl for verification.

**Spec:** `docs/superpowers/specs/2026-12-07-hermes-webui-design.md`

## Global Constraints

- No new host-facing binds and no new published ports: `hermes-webui` stays on the `backend` network with no `ports:`; caddy is the only door (CLAUDE.md).
- New named volume must be pinned with an explicit `name:` (`homelab-hermeswebui-data`).
- Bind-mounted configs (`caddy/Caddyfile`, `homepage/`) need `docker compose restart <svc>`; `up -d` won't notice.
- No model names, endpoints, or model ports in core files (CLAUDE.md) — the WebUI references none; keep it that way.
- Commit messages: imperative, no conventional-commit prefix, **no co-author/attribution trailers** (user's global rule, overrides harness reminders).
- Never restart `strata.service`; verification touches only compose services.
- All verification runs against the live stack from the repo root; `PUBLISH_PORT` defaults to 2023.
- Verification commands that reference secrets (`$LITELLM_MASTER_KEY`, `$HERMES_DASHBOARD_BASIC_AUTH_PASSWORD`) need them in the shell first: `set -a; source .env; set +a`.

## Review Focus

- The `nousresearch/hermes-agent` image may not support `API_SERVER_KEY`/the `:8642` listener (version-dependent). Pinned by Task 1 Step 4: an HTTP response (not connection-refused) on `127.0.0.1:8642` inside the hermes container, and a 401 without the key.
- Subpath mount breaking login redirects or SSE/API calls (app resolves URLs relative to the page; any absolute-URL leak 404s under `/webui/`). Pinned by Task 3 Steps 4-6: login POST and authenticated GETs both succeed *through the `/webui/` prefix*.
- Password mismatch between the WebUI env and the dashboard basic-auth secret → login fails closed. Pinned by Task 3 Step 5 (login returns 200 with the dashboard password).
- Fresh-volume permission failures at WebUI startup (UID auto-detection). Pinned by Task 2 Step 4: container reaches `healthy` and logs contain no `PermissionError`.
- Gateway-mode feature gaps (409 routes: background tasks, compression, non-streaming chat, git commit message; read-only CLI/messaging sessions) surprising the user. Pinned by Task 4: documented in `docs/hermes-webui.md` after a live check of which apply.

---

### Task 1: Open the gateway API on the hermes service

**Files:**
- Modify: `compose.yaml:151-167` (the `hermes` service `environment:` block)

**Interfaces:**
- Consumes: nothing.
- Produces: a Gateway API listener inside the `hermes` container at `0.0.0.0:8642`, authenticated with `Authorization: Bearer $LITELLM_MASTER_KEY`. Task 2's WebUI points at `http://hermes:8642` with that key.

- [ ] **Step 1: Add the three env vars**

In the `hermes` service `environment:` block (after `EXA_API_KEY`), add:

```yaml
      # Gateway API server for hermes-webui (backend network only; no published
      # port). The listener only binds when API_SERVER_KEY is >= 16 chars.
      API_SERVER_ENABLED: "true"
      API_SERVER_HOST: 0.0.0.0
      API_SERVER_KEY: ${LITELLM_MASTER_KEY}
```

- [ ] **Step 2: Validate the compose file**

Run: `docker compose config -q`
Expected: no output, exit 0.

- [ ] **Step 3: Recreate hermes**

Run: `docker compose up -d hermes`
Expected: container recreated; `docker compose ps hermes` shows it starting (healthcheck may take up to `start_period: 120s`).

- [ ] **Step 4: Verify the listener and its auth**

The WebUI probes gateway health at `/health/detailed`, `/health`, `/v1/health`, `/status` (in that order — see `api/agent_health.py` in nesquena/hermes-webui). Run the same probe inside the hermes container (the image ships `/opt/hermes/.venv/bin/python`):

```bash
docker compose exec -e LITELLM_MASTER_KEY "$LITELLM_MASTER_KEY" hermes /opt/hermes/.venv/bin/python - <<'PY'
import urllib.request, urllib.error, os
key = os.environ["LITELLM_MASTER_KEY"]
def probe(path, headers):
    req = urllib.request.Request(f"http://127.0.0.1:8642{path}", headers=headers)
    try:
        with urllib.request.urlopen(req, timeout=5) as r:
            return r.status
    except urllib.error.HTTPError as e:
        return e.code
    except Exception as e:
        return f"FAIL: {e!r}"
for path in ("/health/detailed", "/health", "/v1/health", "/status"):
    print(path, "no-key:", probe(path, {}), "| with-key:", probe(path, {"Authorization": f"Bearer {key}"}))
PY
```

Expected: at least one path returns a status with the key (200 preferred) and `401` without it. **Connection-refused / `FAIL:` on every path means the image does not support `API_SERVER_KEY` — stop and report; do not proceed to Task 2.** If a path answers 200 *without* the key, note it in the report (health unauthenticated; acceptable on the backend network, but say so) — do not stop.

- [ ] **Step 5: Verify no regression on the existing dashboard**

Run: `curl -s -o /dev/null -w "%{http_code}\n" -u "$HERMES_DASHBOARD_BASIC_AUTH_USERNAME:$HERMES_DASHBOARD_BASIC_AUTH_PASSWORD" http://127.0.0.1:9119/`
Expected: `200` (or `401` only if creds are wrong — same as before this change; the point is the dashboard still answers).

- [ ] **Step 6: Commit**

```bash
git add compose.yaml
git commit -m "Open the hermes gateway API for the webui"
```

---

### Task 2: Add the hermes-webui service

**Files:**
- Modify: `compose.yaml` (new `hermes-webui` service after `hermes`; new volume in the top-level `volumes:` block)

**Interfaces:**
- Consumes: Task 1's gateway listener (`http://hermes:8642`, bearer `$LITELLM_MASTER_KEY`) and `.env` secrets `HERMES_DASHBOARD_BASIC_AUTH_PASSWORD`, `LITELLM_MASTER_KEY`.
- Produces: container `hermes-webui` serving the WebUI on `:8787` inside the `backend` network, gateway mode active, state persisted in volume `homelab-hermeswebui-data`. Task 3's caddy route proxies to `hermes-webui:8787`; Task 4's homepage tile monitors `http://hermes-webui:8787/health`.

- [ ] **Step 1: Add the service and the pinned volume**

Insert after the `hermes` service block:

```yaml
  hermes-webui:
    image: ghcr.io/nesquena/hermes-webui:latest
    container_name: hermes-webui
    networks: [backend]
    # No published ports: caddy proxies /webui/ to hermes-webui:8787.
    environment:
      HERMES_WEBUI_HOST: 0.0.0.0 # image default; kept explicit
      HERMES_WEBUI_PORT: "8787"
      # State lives on the pinned volume (image default path).
      HERMES_WEBUI_STATE_DIR: /home/hermeswebui/.hermes/webui
      # Password-only login; reuses the hermes dashboard secret — no new cred.
      HERMES_WEBUI_PASSWORD: ${HERMES_DASHBOARD_BASIC_AUTH_PASSWORD:?set in .env}
      # Gateway-client mode: turns run in the hermes container, not here.
      HERMES_WEBUI_CHAT_BACKEND: gateway
      HERMES_WEBUI_GATEWAY_BASE_URL: http://hermes:8642
      HERMES_WEBUI_GATEWAY_API_KEY: ${LITELLM_MASTER_KEY}
      HERMES_WEBUI_GATEWAY_USE_RUNS_API: "true" # approval cards in the UI
      HERMES_WEBUI_SKIP_ONBOARDING: "1"
    depends_on:
      hermes:
        condition: service_started
    volumes:
      - homelab-hermeswebui-data:/home/hermeswebui/.hermes
    restart: unless-stopped
```

And in the top-level `volumes:` block, next to the other pins:

```yaml
  homelab-hermeswebui-data:
    name: homelab-hermeswebui-data
```

- [ ] **Step 2: Validate**

Run: `docker compose config -q`
Expected: no output, exit 0.

- [ ] **Step 3: Pull and start**

Run: `docker compose up -d hermes-webui`
Expected: image pulls; container starts.

- [ ] **Step 4: Verify health and gateway mode**

Run:

```bash
docker inspect --format '{{.State.Health.Status}}' hermes-webui   # wait until "healthy" (image healthcheck probes /health)
docker compose logs hermes-webui 2>&1 | grep -i -E "gateway|permission|error" | head -20
docker compose exec hermes-webui curl -s -o /dev/null -w "%{http_code}\n" http://127.0.0.1:8787/health
```

Expected: health `healthy`; `/health` prints `200`; logs show the gateway backend active and **no** `PermissionError`.

- [ ] **Step 5: Commit**

```bash
git add compose.yaml
git commit -m "Add the hermes-webui gateway client service"
```

---

### Task 3: Caddy route `/webui/` + end-to-end login check

**Files:**
- Modify: `caddy/Caddyfile:29-38` (insert a `/webui` block next to the `/hermes` block)

**Interfaces:**
- Consumes: Task 2's `hermes-webui:8787`.
- Produces: `http://127.0.0.1:${PUBLISH_PORT:-2023}/webui/` serving the login page; authenticated JSON APIs under `/webui/api/...`. Task 4's homepage tile links to `/webui/`.

- [ ] **Step 1: Add the route**

After the `/hermes` block, add:

```caddy
	# Hermes WebUI: gateway-client mode, password-only login of its own
	# (reuses the hermes dashboard password). All its URLs resolve relative
	# to the page, so a plain strip_prefix mount works.
	redir /webui /webui/
	handle /webui/* {
		route {
			uri strip_prefix /webui
			reverse_proxy hermes-webui:8787
		}
	}
```

- [ ] **Step 2: Validate and restart caddy**

Run: `docker compose exec caddy caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile`
Expected: `Valid configuration`.
Then: `docker compose restart caddy` (bind-mounted config; `up -d` won't notice).

- [ ] **Step 3: Verify the redirect and login page**

Run:

```bash
curl -s -o /dev/null -w "%{http_code} %{redirect_url}\n" "http://127.0.0.1:${PUBLISH_PORT:-2023}/webui"
curl -s -o /dev/null -w "%{http_code}\n" "http://127.0.0.1:${PUBLISH_PORT:-2023}/webui/"
```

Expected: first line `301`/`302` with redirect to `/webui/`; second line `200` (the WebUI login page, not the homelab-auth page).

- [ ] **Step 4: Verify unauthenticated API is gated**

Run: `curl -s -o /dev/null -w "%{http_code}\n" "http://127.0.0.1:${PUBLISH_PORT:-2023}/webui/api/sessions"`
Expected: `401` (or a redirect to the login page) — the WebUI's own auth, not a 200.

- [ ] **Step 5: Verify login with the dashboard password**

Run:

```bash
curl -s -c /tmp/hwui-cookies -o /dev/null -w "%{http_code}\n" \
  -X POST -H 'Content-Type: application/json' \
  -d "{\"password\":\"$HERMES_DASHBOARD_BASIC_AUTH_PASSWORD\"}" \
  "http://127.0.0.1:${PUBLISH_PORT:-2023}/webui/api/auth/login"
```

Expected: `200`. (If it fails, check `.env` has `HERMES_DASHBOARD_BASIC_AUTH_PASSWORD` set and that Task 2 passed it through — the login is password-only, no username.)

- [ ] **Step 6: Verify authenticated APIs and gateway reachability through the prefix**

Run:

```bash
curl -s -b /tmp/hwui-cookies -o /dev/null -w "%{http_code}\n" "http://127.0.0.1:${PUBLISH_PORT:-2023}/webui/api/sessions"
curl -s -b /tmp/hwui-cookies "http://127.0.0.1:${PUBLISH_PORT:-2023}/webui/api/gateway/status"
rm -f /tmp/hwui-cookies
```

Expected: `/api/sessions` → `200`; `/api/gateway/status` → `200` JSON reporting the gateway reachable (not `gateway_auth_error` / unreachable).

- [ ] **Step 7: Manual chat turn (user or browser)**

Open `http://127.0.0.1:${PUBLISH_PORT:-2023}/webui/`, log in with the dashboard password, send one short chat message, confirm a streamed reply. This exercises gateway mode → hermes → LiteLLM end to end. While there, check the workspace file panel: does it browse the hermes container's filesystem (it should not — the WebUI container has no mount of hermes's data)? Note any gateway-mode limitations seen (read-only old sessions, missing buttons, workspace panel behavior) for Task 4's doc. Per the spec: if workspace browsing does not work, document it — do not mount hermes's data into the WebUI container.

- [ ] **Step 8: Commit**

```bash
git add caddy/Caddyfile
git commit -m "Route /webui/ to the hermes webui at the front door"
```

---

### Task 4: Homepage tile, docs, and env comment

**Files:**
- Modify: `homepage/services.yaml:28-34` (the *Agents* section)
- Modify: `.env.example:17-18` (comment near the hermes dashboard creds)
- Modify: `README.md` (URLs/logins table)
- Modify: `CLAUDE.md` (one bullet under "Facts that are not obvious")
- Create: `docs/hermes-webui.md`

**Interfaces:**
- Consumes: Tasks 1-3 (live `/webui/` route, gateway mode verified).
- Produces: documentation and the homepage tile; nothing downstream.

- [ ] **Step 1: Add the homepage tile**

In `homepage/services.yaml`, under *Agents* (next to the `Hermes` entry), add:

```yaml
    - Hermes WebUI:
        icon: mdi-chat-outline
        href: /webui/
        description: Hermes chat UI · gateway mode · same login as the dashboard
        siteMonitor: http://hermes-webui:8787/health
```

- [ ] **Step 2: Verify the tile renders**

Run: `docker compose restart homepage && sleep 5 && curl -s http://127.0.0.1:3000/ | grep -c "Hermes WebUI"`
Expected: count ≥ 1. Also confirm the site monitor shows green in the UI (homepage polls `hermes-webui:8787/health` by service DNS).

- [ ] **Step 3: Document the WebUI**

Create `docs/hermes-webui.md` (short, matching the tone of the other `docs/` guides): what it is; gateway mode and why (the `hermes` container stays the single agent); the login (dashboard password, password-only form); how to upgrade (pull the image, `docker compose up -d hermes-webui` recreates it; state survives on `homelab-hermeswebui-data`); the gateway-mode limitations list from the spec (409 routes: `/api/btw`, background tasks, compression, non-streaming `/api/chat`, git commit message; CLI/TUI/messaging conversations read-only), updated with whatever Task 3 Step 7 observed; a note that `API_SERVER_KEY` reuses `LITELLM_MASTER_KEY` and is backend-network-only.

- [ ] **Step 4: Update `.env.example`, README, CLAUDE.md**

- `.env.example`: under the hermes dashboard creds, add a comment line: `# hermes-webui (/webui/) reuses this password for its login; no separate secret`.
- `README.md`: add `/webui/` to the URLs table with the login note (dashboard password).
- `CLAUDE.md`: add one bullet: hermes-webui runs gateway-client mode against hermes's `:8642` (key = `LITELLM_MASTER_KEY`, backend-network only), login reuses `HERMES_DASHBOARD_BASIC_AUTH_PASSWORD`, state volume `homelab-hermeswebui-data`; do not give it its own agent or model config.

- [ ] **Step 5: Verify docs consistency**

Run: `grep -n "webui" README.md CLAUDE.md .env.example docs/hermes-webui.md | head` and check every `/webui/` href in `homepage/services.yaml` resolves: `curl -s -o /dev/null -w "%{http_code}\n" "http://127.0.0.1:${PUBLISH_PORT:-2023}/webui/"` → `200`.

- [ ] **Step 6: Commit**

```bash
git add homepage/services.yaml .env.example README.md CLAUDE.md docs/hermes-webui.md
git commit -m "Surface the hermes webui on the homepage and in the docs"
```
