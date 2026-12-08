# Honcho memory migration Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace ByteRover with a self-hosted Honcho memory server for the hermes agent, migrate the 54 canonical ByteRover memories into it, and remove ByteRover from the stack.

**Architecture:** Three new compose services run Honcho from the published `ghcr.io/plastic-labs/honcho:latest` image (API + deriver + pgvector Postgres), all model traffic routed through the existing LiteLLM. Hermes installs the honcho plugin at startup and switches `memory.provider`. A one-shot Node script imports the ByteRover context tree as Honcho conclusions.

**Tech Stack:** Docker Compose, ghcr.io/plastic-labs/honcho (v3.8.0), pgvector/pgvector:pg15, Node.js >= 18 (host, no dependencies), existing LiteLLM/hermes stack.

**Spec:** `docs/superpowers/specs/2026-12-08-honcho-memory-migration-design.md`

## Global Constraints

- Core files (`compose.yaml`, `litellm/config.yaml`, `install.sh`, `.env.example`, `services/`) must not reference a specific endpoint, model name, or port; model names come from `.env` (`HONCHO_MODEL`, `HONCHO_EMBEDDING_MODEL`, `HONCHO_EMBEDDING_DIMENSIONS`). Compose service-DNS references (`http://litellm:4000/litellm/v1`, `http://honcho:8000`) follow the existing hermes pattern and are allowed.
- New published ports are loopback-only (`127.0.0.1:8000`). Never `network_mode: host`. No caddy route for honcho.
- Every compose volume is pinned with an explicit `name:`. The new pin is `homelab-honcho-pgdata`; `homelab-brv-cli` is deleted.
- `docker compose config -q` must pass before any `up`. `cargo test` must pass after touching `services/`.
- `.env` is gitignored: edit it for the live deployment, never commit it. `LITELLM_SALT_KEY` must not change.
- Commits: imperative first line, full sentences in the body, no co-author/attribution trailers. Commit after each tested task. Push + PR only as the final task (user permission granted for this task's PR on branch `migration/brv-honcho`); never touch branches otherwise.
- `./data/byterover/` stays on disk as an archive (gitignored). Never delete it.
- Stopping rule (spec): if the smoke test shows the local model cannot satisfy honcho's tool-calling/structured-output format after adjusting `DERIVER_MODEL_CONFIG__STRUCTURED_OUTPUT_MODE` and dialectic levels, stop implementation and report to the user. No silent degraded mode, no silent model substitution.

## Review Focus

1. **Qwen4 structured output/tool calling vs honcho's deriver format** — if incompatible, memory silently derives nothing. Pinned by Task 2's representation-polling gate and dialectic chat check.
2. **Embedding dimension mismatch** (honcho default 1536 vs Qwen3-Embedding-0.6B's 1024) — writes/searches error out. Pinned by Task 1's `EMBEDDING_VECTOR_DIMENSIONS` env and Task 2's search check.
3. **Plugin-install failure at hermes startup** (offline/catalog outage) — under `set -e` this would crash-loop hermes. Pinned by Task 3's fail-open branch (`hermes memory off` + warning); verified by the restart-idempotence check.
4. **Migration rerun duplicating conclusions** — state file keyed by path + sha256; a rerun must skip everything. Pinned by Task 4's idempotence check.
5. **Peer-name mismatch** between hermes's `honcho.json` and the migration script would file imported memories under a different peer, invisible to hermes. Pinned by both reading `HONCHO_PEER_NAME` from the same `.env`; verified by Task 4's API check that conclusions' observed peer is the hermes peer.

---

### Task 1: Honcho stack in compose

**Files:**
- Modify: `compose.yaml` (add `honcho-db`, `honcho`, `honcho-deriver` services; add `homelab-honcho-pgdata` volume pin; add `x-honcho-env` extension field)
- Create: `honcho/init.sql`
- Modify: `.env` (live deployment, gitignored — add the five `HONCHO_*` values)
- Modify: `.env.example` (document the five `HONCHO_*` values; remove nothing yet)
- Modify: `setup-env.sh` (generate/prefill the `HONCHO_*` values)
- Modify: `install.sh` (add `HONCHO_DB_PASSWORD HONCHO_MODEL HONCHO_EMBEDDING_MODEL HONCHO_PEER_NAME` to the required-values list)

**Interfaces:**
- Consumes: existing `LITELLM_MASTER_KEY` from `.env`; LiteLLM at `http://litellm:4000/litellm/v1`.
- Produces: services `honcho` (API, `http://honcho:8000` internal, `127.0.0.1:8000` published), `honcho-deriver`, `honcho-db`; env names `HONCHO_DB_PASSWORD`, `HONCHO_MODEL`, `HONCHO_EMBEDDING_MODEL`, `HONCHO_EMBEDDING_DIMENSIONS`, `HONCHO_PEER_NAME`; volume `homelab-honcho-pgdata`. Tasks 2–4 use these names verbatim.

- [ ] **Step 1: Commit the spec and plan**

```bash
git add docs/superpowers/specs/2026-12-08-honcho-memory-migration-design.md docs/superpowers/plans/2026-12-08-honcho-memory-migration.md
git commit -m "Add the Honcho memory migration design doc and implementation plan"
```

- [ ] **Step 2: Create `honcho/init.sql`** (exact content; runs only on first database init)

```sql
CREATE EXTENSION IF NOT EXISTS vector;
CREATE EXTENSION IF NOT EXISTS pg_trgm;
CREATE EXTENSION IF NOT EXISTS btree_gin;
```

- [ ] **Step 3: Add the five values to the live `.env`** (gitignored; generate the password, never commit)

```bash
echo "HONCHO_DB_PASSWORD=$(openssl rand -hex 16)" >> .env
cat >> .env <<'EOF'
HONCHO_MODEL=Qwen4-35B-A3B-oQ8e-mtp
HONCHO_EMBEDDING_MODEL=Qwen3-Embedding-0.6B
HONCHO_EMBEDDING_DIMENSIONS=1024
HONCHO_PEER_NAME=shawon
EOF
```

- [ ] **Step 4: Document the values in `.env.example`**

Add a `# --- Honcho memory (self-hosted) ---` block after the classifier block. The five vars are uncommented blanks so `setup-env.sh` can fill them by exact line match; the example names live in the comment above them (the `CLASSIFIER_MODEL` precedent keeps model names out of the active config, and a blank required var is caught by `install.sh`):

```
# Honcho memory (self-hosted). Generation and embedding models are served by
# LiteLLM; both name models you added there. The generation model must support
# tool calling. Example embedding pair: Qwen3-Embedding-0.6B at 1024 dimensions.
HONCHO_DB_PASSWORD=
HONCHO_MODEL=
HONCHO_EMBEDDING_MODEL=
HONCHO_EMBEDDING_DIMENSIONS=
# The user's peer name in Honcho: how hermes files memories about you.
HONCHO_PEER_NAME=
```

- [ ] **Step 5: Prefill in `setup-env.sh`**

Add a generated value next to the existing ones: `honcho_db_password=$(hex 16)`. In the case block add:
`HONCHO_DB_PASSWORD=*) line="HONCHO_DB_PASSWORD=$honcho_db_password" ;;`
`HONCHO_PEER_NAME=*) line="HONCHO_PEER_NAME=$web_user" ;;`
`HONCHO_EMBEDDING_MODEL=*) line="HONCHO_EMBEDDING_MODEL=Qwen3-Embedding-0.6B" ;;`
`HONCHO_EMBEDDING_DIMENSIONS=*) line="HONCHO_EMBEDDING_DIMENSIONS=1024" ;;`
`HONCHO_MODEL` is never generated (machine-specific): leave it blank and extend the final echo with `echo "  honcho: set HONCHO_MODEL in .env (a tool-calling chat model in LiteLLM), then ./install.sh"`.

- [ ] **Step 6: Add `HONCHO_DB_PASSWORD HONCHO_MODEL HONCHO_EMBEDDING_MODEL HONCHO_PEER_NAME` to the `missing` check loop list in `install.sh`** (one-line edit of the `for v in ...` list). `HONCHO_EMBEDDING_DIMENSIONS` is not required: compose defaults it to 1024.

- [ ] **Step 7: Add the services to `compose.yaml`**

Top-level extension field (before `services:`):

```yaml
x-honcho-env: &honcho-env
  DB_CONNECTION_URI: postgresql+psycopg://honcho:${HONCHO_DB_PASSWORD:?set in .env}@honcho-db:5432/honcho
  AUTH_USE_AUTH: "false" # loopback-only publish; nothing outside compose can reach the API
  CACHE_ENABLED: "false" # no redis in the stack; honcho's cache defaults to off
  LLM_OPENAI_API_KEY: ${LITELLM_MASTER_KEY} # the openai transport reads its key from here
  DERIVER_MODEL_CONFIG__MODEL: ${HONCHO_MODEL:?set in .env}
  DERIVER_MODEL_CONFIG__OVERRIDES__BASE_URL: http://litellm:4000/litellm/v1
  SUMMARY_MODEL_CONFIG__MODEL: ${HONCHO_MODEL}
  SUMMARY_MODEL_CONFIG__OVERRIDES__BASE_URL: http://litellm:4000/litellm/v1
  DREAM_DEDUCTION_MODEL_CONFIG__MODEL: ${HONCHO_MODEL}
  DREAM_DEDUCTION_MODEL_CONFIG__OVERRIDES__BASE_URL: http://litellm:4000/litellm/v1
  DREAM_INDUCTION_MODEL_CONFIG__MODEL: ${HONCHO_MODEL}
  DREAM_INDUCTION_MODEL_CONFIG__OVERRIDES__BASE_URL: http://litellm:4000/litellm/v1
  DIALECTIC_LEVELS__minimal__MODEL_CONFIG__MODEL: ${HONCHO_MODEL}
  DIALECTIC_LEVELS__minimal__MODEL_CONFIG__OVERRIDES__BASE_URL: http://litellm:4000/litellm/v1
  DIALECTIC_LEVELS__low__MODEL_CONFIG__MODEL: ${HONCHO_MODEL}
  DIALECTIC_LEVELS__low__MODEL_CONFIG__OVERRIDES__BASE_URL: http://litellm:4000/litellm/v1
  DIALECTIC_LEVELS__medium__MODEL_CONFIG__MODEL: ${HONCHO_MODEL}
  DIALECTIC_LEVELS__medium__MODEL_CONFIG__OVERRIDES__BASE_URL: http://litellm:4000/litellm/v1
  DIALECTIC_LEVELS__high__MODEL_CONFIG__MODEL: ${HONCHO_MODEL}
  DIALECTIC_LEVELS__high__MODEL_CONFIG__OVERRIDES__BASE_URL: http://litellm:4000/litellm/v1
  DIALECTIC_LEVELS__max__MODEL_CONFIG__MODEL: ${HONCHO_MODEL}
  DIALECTIC_LEVELS__max__MODEL_CONFIG__OVERRIDES__BASE_URL: http://litellm:4000/litellm/v1
  EMBEDDING_MODEL_CONFIG__MODEL: ${HONCHO_EMBEDDING_MODEL:?set in .env}
  EMBEDDING_MODEL_CONFIG__OVERRIDES__BASE_URL: http://litellm:4000/litellm/v1
  EMBEDDING_VECTOR_DIMENSIONS: ${HONCHO_EMBEDDING_DIMENSIONS:-1024}
```

Services:

```yaml
  honcho-db:
    image: pgvector/pgvector:pg15
    container_name: honcho-db
    networks: [backend]
    environment:
      POSTGRES_USER: honcho
      POSTGRES_PASSWORD: ${HONCHO_DB_PASSWORD:?set in .env}
      POSTGRES_DB: honcho
      PGDATA: /var/lib/postgresql/data/pgdata
    volumes:
      - homelab-honcho-pgdata:/var/lib/postgresql/data
      - ./honcho/init.sql:/docker-entrypoint-initdb.d/init.sql:ro
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U honcho"]
      interval: 5s
      retries: 10
    restart: unless-stopped

  honcho:
    image: ghcr.io/plastic-labs/honcho:latest
    container_name: honcho
    networks: [backend]
    ports:
      - "127.0.0.1:8000:8000" # loopback only: the migration script and troubleshooting
    entrypoint: ["sh", "docker/entrypoint.sh"] # runs migrations, then the API
    environment: *honcho-env
    depends_on:
      honcho-db:
        condition: service_healthy
    healthcheck:
      test: ["CMD", "/app/.venv/bin/python", "-c", "import urllib.request; urllib.request.urlopen('http://127.0.0.1:8000/health', timeout=2).read()"]
      interval: 10s
      retries: 10
      start_period: 30s
    restart: unless-stopped

  honcho-deriver:
    image: ghcr.io/plastic-labs/honcho:latest
    container_name: honcho-deriver
    networks: [backend]
    entrypoint: ["/app/.venv/bin/python", "-m", "src.deriver"]
    environment: *honcho-env
    depends_on:
      honcho:
        condition: service_healthy
    restart: unless-stopped
```

And in `volumes:` add:

```yaml
  homelab-honcho-pgdata:
    name: homelab-honcho-pgdata
```

- [ ] **Step 8: Validate and start**

```bash
docker compose config -q          # expect: no output, exit 0
lsof -nP -iTCP:8000 -sTCP:LISTEN  # expect: nothing; if taken, pick another loopback port and adjust
docker compose up -d honcho-db honcho honcho-deriver
docker compose ps                 # expect: all three running; honcho healthy within ~60s
```

- [ ] **Step 9: Verify the stack**

```bash
curl -sf http://127.0.0.1:8000/health                      # expect: 200
docker compose logs honcho 2>&1 | grep -i "error\|traceback" # expect: nothing fatal (migration ran)
docker compose logs honcho-deriver 2>&1 | tail -5            # expect: polling, no crash
docker exec honcho-db pg_isready -U honcho                   # expect: accepting connections
docker compose exec honcho-db psql -U honcho -d honcho -c "\dx" # expect: vector, pg_trgm, btree_gin listed
```

- [ ] **Step 10: Commit**

```bash
git add compose.yaml honcho/init.sql .env.example setup-env.sh install.sh
git commit -m "Add the self-hosted Honcho memory stack to compose"
```

(`.env` is gitignored and must not appear in the commit.)

---

### Task 2: Smoke-test the local models through Honcho (gate)

**Files:** none (verification only; no commit).

**Interfaces:**
- Consumes: the running stack from Task 1; the live server's `http://127.0.0.1:8000/openapi.json` is the authoritative route/payload reference for this image version.
- Produces: confirmed endpoint shapes recorded in the task notes below, consumed verbatim by Task 4's migration script.

- [ ] **Step 1: Discover the exact routes**

```bash
curl -s http://127.0.0.1:8000/openapi.json | python3 -c "import json,sys; print('\n'.join(sorted(json.load(sys.stdin)['paths'])))"
```

Record the paths for: workspace create, peer get-or-create, session get-or-create, message create, message search, representation get, peer chat. Known from source (verify against openapi): `POST /workspaces`, `POST /workspaces/{workspace_id}/peers`, `POST /workspaces/{workspace_id}/sessions`, `POST /workspaces/{workspace_id}/conclusions`. `workspace_id` in paths is the workspace **name** (honcho uses names as ids).

- [ ] **Step 2: Create a scratch workspace with two peers and a session**

Use workspace `smoke`, peers `smoke-user` and `smoke-ai`, session `smoke-session`. POSTs must return 2xx (or 409-tolerant get-or-create). Record the returned ids.

- [ ] **Step 3: Post a test message and poll the deriver (tool-calling/structured-output gate)**

Post a short user message (e.g. "I prefer concise answers and work in Eindhoven."). Then poll the representation endpoint (or the deriver's queue/receipts; `docker compose logs honcho-deriver` shows processing) until a non-null representation appears or 5 minutes elapse.

Expected: representation populated, deriver logs free of LLM/tool-call/structured-output errors. **If the deriver errors on Qwen4's tool calling or JSON output even after setting `DERIVER_MODEL_CONFIG__STRUCTURED_OUTPUT_MODE=json_object` (the default) and retrying, STOP and report to the user** (spec stopping rule). Do not proceed to Task 3.

- [ ] **Step 4: Verify embeddings and search**

Search the scratch workspace for a term from the test message. Expected: the message is returned (embeddings through LiteLLM/Qwen3-Embedding work at 1024 dims). A dimension-mismatch error here means `EMBEDDING_VECTOR_DIMENSIONS` is wrong — fix in compose `.env` wiring, recreate `honcho` + `honcho-deriver`, retest.

- [ ] **Step 5: Verify dialectic chat (the plugin's per-turn path)**

POST the peer chat endpoint for `smoke-user` observed by `smoke-ai` with a short query. Expected: a synthesized answer (2xx, non-empty content). This exercises `DIALECTIC_LEVELS__*` config against Qwen4.

- [ ] **Step 6: Record the verified shapes**

Write the confirmed routes and payload field names into the commit message of Task 4 (or a scratch note) so the migration script matches the live server, not the source tree.

---

### Task 3: Hermes switches to Honcho; ByteRover removed

**Files:**
- Modify: `compose.yaml` (hermes service: drop 4 ByteRover volume mounts, add `HONCHO_PEER_NAME` env, add `depends_on honcho: service_healthy`, rewrite the command tail; delete the `byterover` service; delete the `homelab-brv-cli` volume pin)
- Delete: `byterover/` (Dockerfile, entrypoint.sh, keepalive.mjs, model-sync.mjs)
- Modify: `install.sh` (remove the `data/byterover` mkdir/chown block and its comment)
- Modify: `.env.example` (remove the `BYTEROVER_MODEL` block)

**Interfaces:**
- Consumes: `honcho` healthy service, `HONCHO_PEER_NAME` from Task 1.
- Produces: hermes running with `memory.provider: honcho`; `/opt/data/honcho.json` in the hermes-data volume; plugin installed in the volume (persists across restarts).

- [ ] **Step 1: Edit the hermes service in `compose.yaml`**

Remove from `volumes:`: `homelab-brv-cli:/opt/data/.brv-cli:ro`, `./data/byterover/tree:/opt/data/byterover`, `./data/byterover/data:/opt/data/home/.local/share/brv`, `./data/byterover/config:/opt/data/home/.config/brv`.

Add to `environment:`: `HONCHO_PEER_NAME: ${HONCHO_PEER_NAME:?set in .env}`.

Add to `depends_on:`:

```yaml
      honcho:
        condition: service_healthy
```

Replace the final command line `hermes config set memory.provider byterover` (keep `exec hermes gateway run` last) with:

```sh
        # Honcho memory: the plugin persists in the hermes-data volume, so the
        # install check makes this a no-op after the first start. Install failure
        # is non-fatal: fall back to built-in memory and start the gateway anyway.
        if ! hermes plugins list --plain 2>/dev/null | grep -qw honcho; then
          hermes plugins install honcho --yes-deps --enable \
            || echo "hermes: WARNING honcho plugin install failed; using built-in memory" >&2
        fi
        cat > /opt/data/honcho.json <<EOF
        {
          "hosts": {
            "hermes": {
              "baseUrl": "http://honcho:8000",
              "workspace": "hermes",
              "peerName": "$$HONCHO_PEER_NAME",
              "aiPeer": "hermes",
              "enabled": true
            }
          }
        }
        EOF
        if hermes plugins list --plain 2>/dev/null | grep -qw honcho; then
          hermes config set memory.provider honcho
        else
          hermes memory off # a stale provider (e.g. byterover) would break startup
        fi
```

Note: `$$HONCHO_PEER_NAME` is compose interpolation escaping (the shell inside the container sees `$HONCHO_PEER_NAME`). The heredoc body sits at the block's base indent so it strips to column 0, matching the existing litellm heredoc pattern. Verify `hermes plugins list --plain` output actually contains the bare word `honcho` for an installed plugin during Step 4; if the plain format differs, use `hermes plugins list --json` and `grep -q '"honcho"'` instead.

- [ ] **Step 2: Delete the byterover service and volume pin from `compose.yaml`**

Remove the entire `byterover:` service block and the `homelab-brv-cli` entry under `volumes:`.

- [ ] **Step 3: Remove ByteRover from `install.sh` and `.env.example`**

In `install.sh`, delete the `mkdir -p data/byterover/...` + `chown` lines and their comment block. In `.env.example`, delete the `BYTEROVER_MODEL` comment block. (`BYTEROVER_MODEL` is not present in the live `.env`; nothing to remove there.)

- [ ] **Step 4: Delete `byterover/` and recreate the stack**

```bash
git rm -r byterover/
docker compose config -q
docker compose up -d --remove-orphans   # recreates hermes, removes the byterover container
docker volume rm homelab-brv-cli        # regenerable CLI bits only; fails safely if still mounted
```

- [ ] **Step 5: Verify hermes came up on Honcho**

```bash
docker compose ps hermes                              # expect: healthy (start_period 120s)
docker compose logs hermes 2>&1 | grep -i "honcho\|plugin\|memory" # expect: install line, no errors
docker exec hermes hermes plugins list --plain | grep -i honcho    # expect: honcho, enabled
docker exec hermes cat /opt/data/honcho.json          # expect: the JSON from Step 1, peerName=shawon
docker exec hermes hermes honcho status               # expect: connected to http://honcho:8000
docker exec hermes grep -A3 "^memory:" /opt/data/config.yaml # expect: provider honcho
```

- [ ] **Step 6: Verify restart idempotence (no reinstall, no duplicate state)**

```bash
docker compose restart hermes
sleep 90 && docker compose ps hermes        # expect: healthy again
docker compose logs hermes --since 2m 2>&1 | grep -i "warning\|error" # expect: nothing
docker exec hermes hermes honcho status     # expect: still connected
```

- [ ] **Step 7: Commit**

```bash
git add compose.yaml install.sh .env.example byterover
git commit -m "Switch hermes to Honcho memory and remove ByteRover"
```

(The `git rm` in Step 4 stages the deletion; `git add byterover` is unnecessary after it — stage whatever `git status` shows as deleted.)

---

### Task 4: Migration script — import the ByteRover memories

**Files:**
- Create: `honcho/migrate-byterover.mjs`

**Interfaces:**
- Consumes: honcho API at `http://127.0.0.1:8000` (loopback publish from Task 1) with the endpoint shapes verified in Task 2; `HONCHO_PEER_NAME` read from the repo `.env`; tree at `./data/byterover/tree/.brv/context-tree`.
- Produces: workspace `hermes`, peers `<HONCHO_PEER_NAME>` (user) and `hermes` (AI), session `byterover-import`, and 54 conclusions; state file `./data/honcho-migration-state.json` (gitignored via `data/`).

- [ ] **Step 1: Write `honcho/migrate-byterover.mjs`** (Node >= 18, zero dependencies, `fetch` only)

CLI and behavior, exactly:

```
node honcho/migrate-byterover.mjs [--dry-run] [--url URL] [--tree DIR] [--state FILE]
                                  [--workspace NAME] [--peer NAME] [--ai-peer NAME]
```

- Defaults: `--url http://127.0.0.1:8000`, `--tree ./data/byterover/tree/.brv/context-tree`, `--state ./data/honcho-migration-state.json`, `--workspace hermes`, `--ai-peer hermes`; `--peer` defaults to `HONCHO_PEER_NAME` parsed from the repo `.env` (simple `KEY=VALUE` line parser; fail with a clear error if absent), overridable by flag.
- Entry selection: walk the tree recursively; keep `*.md` whose basename is not `_index.md` or `context.md` and which does not end in `.abstract.md` or `.overview.md`. Expected count on the real tree: **54**. Print the count.
- Frontmatter: parse the `---` block line-based (no YAML dep); extract `title:` and `summary:` (strip surrounding quotes); body is everything after the closing `---`.
- Conclusion content per entry:

```
# {title}

{summary}

{body}

---
Imported from the ByteRover memory tree on 2026-12-08: {tree-relative path}
```

Fallbacks: missing title → filename slug; missing summary → omit that paragraph. Skip (with a warning) any entry whose content exceeds 65535 chars — none should; the largest leaf is ~6.8 KB.
- API sequence (shapes verified in Task 2 — use what the live `openapi.json` says, not this list, if they disagree):
  1. `POST /workspaces {"name": workspace}` — tolerate 409 (already exists).
  2. `POST /workspaces/{workspace}/peers {"name": peer}` and same for `ai-peer` — get-or-create; record both peer **ids** from the responses.
  3. `POST /workspaces/{workspace}/sessions {"name": "byterover-import"}` — get-or-create; record the session **id**.
  4. `POST /workspaces/{workspace}/conclusions {"conclusions": [...]}` in batches of 10; each item `{"content": ..., "observer_id": aiPeerId, "observed_id": peerId, "session_id": sessionId}` (observer = the AI peer making the conclusion, observed = the user).
- State file: JSON object mapping tree-relative path → `{"sha256": "<hex>", "conclusion_id": "<id>"}`. On each run: entries whose sha256 is unchanged are skipped; changed or new entries are imported (a changed entry creates a new conclusion; the old one stays — print a note). Update the state file only after a batch succeeds.
- `--dry-run`: walk, parse, and print each entry (path, title, content length) plus the total; make **no** API calls and write no state.
- Exit non-zero on any API failure, printing the failing request and response body. Final line always: `created N, skipped M, failed K`.
- `EMBEDDING` note: conclusions are embedded server-side on create; no embedding calls from the script.

- [ ] **Step 2: Dry-run against the real tree**

```bash
node honcho/migrate-byterover.mjs --dry-run
```

Expected: exactly 54 entries listed, no errors, no API calls made. If the count differs, recheck the exclusion patterns against the tree before continuing.

- [ ] **Step 3: Real run**

```bash
node honcho/migrate-byterover.mjs
```

Expected: `created 54, skipped 0, failed 0`.

- [ ] **Step 4: Verify via the API**

```bash
# conclusion count in the workspace (shape per Task 2's verified list route)
curl -s -X POST http://127.0.0.1:8000/workspaces/hermes/conclusions/list \
  -H 'Content-Type: application/json' -d '{}' \
  | python3 -c "import json,sys; d=json.load(sys.stdin); print('total:', d.get('total', len(d.get('items',[]))))"
# expected: total >= 54
# spot-check: one imported memory is searchable
curl -s -X POST http://127.0.0.1:8000/workspaces/hermes/messages/search -H 'Content-Type: application/json' \
  -d '{"query": "Bengali"}' | head -c 400   # adjust route/payload to Task 2's verified search shape; expected: a hit
# peer consistency: the conclusions' observed peer is the hermes peer from honcho.json
docker exec hermes cat /opt/data/honcho.json | python3 -c "import json,sys; print(json.load(sys.stdin)['hosts']['hermes']['peerName'])"
```

Expected: printed peer name equals the `observed` peer of the imported conclusions (same `HONCHO_PEER_NAME` source).

- [ ] **Step 5: Idempotence check**

```bash
node honcho/migrate-byterover.mjs
```

Expected: `created 0, skipped 54, failed 0`.

- [ ] **Step 6: Commit**

```bash
git add honcho/migrate-byterover.mjs
git commit -m "Add the ByteRover-to-Honcho memory migration script"
```

(The state file lives under `data/`, which is gitignored; never stage it.)

---

### Task 5: Snapshot tool follows the volume swap

**Files:**
- Modify: `services/snapshot/src/main.rs` (`DEFAULT_VOLUMES` at line 28: replace `"homelab-brv-cli"` with `"homelab-honcho-pgdata"`; keep `[&str; 4]`; check the USAGE text near line 40 still reads correctly)
- Modify: `docs/snapshot.md` (volume list in the intro paragraph, lines 5–7)

**Interfaces:**
- Consumes: volume name `homelab-honcho-pgdata` from Task 1; removal of `homelab-brv-cli` from Task 3.
- Produces: `homelab-snapshot snapshot` with no arguments covers the four current pinned volumes.

- [ ] **Step 1: Edit `DEFAULT_VOLUMES`** in `services/snapshot/src/main.rs`: swap `"homelab-brv-cli"` for `"homelab-honcho-pgdata"` (order: keep position, array length stays 4). Grep the file for other `brv` mentions (the usage string says "all four default homelab volumes" — still true).

- [ ] **Step 2: Run the tests**

```bash
cargo test
```

Expected: all pass (workspace members `homelab-auth`, `homelab-snapshot`). If a snapshot test asserts the volume list contents, update the assertion to the new list in the same commit.

- [ ] **Step 3: Update `docs/snapshot.md`** — replace `homelab-brv-cli` with `homelab-honcho-pgdata` in the intro volume list.

- [ ] **Step 4: Commit**

```bash
git add services/snapshot/src/main.rs docs/snapshot.md
git commit -m "Point the snapshot tool at the Honcho database volume"
```

---

### Task 6: Documentation sweep

**Files:**
- Modify: `README.md` (service table row at line 26; grep for any other memory/byterover mentions)
- Modify: `CLAUDE.md` (ByteRover paragraph → Honcho facts; volume-pin list; remove the "after recreating hermes ... byterover" note)
- Modify: `AGENTS.md` (kept as an exact copy of `CLAUDE.md` — re-copy after editing CLAUDE.md)
- Modify: `docs/hermes.md` (Memory section → Honcho summary + pointer to the new doc; drop the byterover data-dir/chown notes)
- Create: `docs/honcho.md` (server overview, services, env knobs, loopback exposure, plugin config, migration runbook, troubleshooting)
- Check: `docs/upgrading.md`, `AI_INSTALL.md`, `docs/claude-code.md`, `docs/security.md` for byterover/volume-list mentions (grep says none today; fix if any appear)

**Interfaces:**
- Consumes: everything from Tasks 1–5 (final state of services, env names, script usage).
- Produces: docs that match the shipped stack.

- [ ] **Step 1: Rewrite the CLAUDE.md ByteRover paragraph as Honcho facts.** Content requirements (full sentences): the honcho stack topology (api loopback `127.0.0.1:8000`, deriver, honcho-db pgvector, pinned volume `homelab-honcho-pgdata`); `AUTH_USE_AUTH=false` is safe because the API is loopback-only and unrouted; every model feature points at LiteLLM via `HONCHO_MODEL` / `HONCHO_EMBEDDING_MODEL` / `HONCHO_EMBEDDING_DIMENSIONS` in `.env` (no external keys); the hermes plugin + `honcho.json` persist in `homelab-hermes-data` and the startup install is fail-open; `honcho/migrate-byterover.mjs` is the one-shot importer and `./data/byterover/` is kept as an archive; do not point honcho at Honcho cloud or add an `apiKey`. Update the volume-pin sentence: drop `homelab-brv-cli`, add `homelab-honcho-pgdata`. Delete the "After *recreating* hermes ... `docker compose up -d byterover`" paragraph. Keep every other fact unchanged.

- [ ] **Step 2: Copy `CLAUDE.md` to `AGENTS.md`** (`cp CLAUDE.md AGENTS.md` — they are maintained as identical copies).

- [ ] **Step 3: Update `README.md`** — replace the byterover table row with:

```
| honcho | docker | 127.0.0.1:8000 | Honcho memory server for hermes (API + deriver + pgvector); models via LiteLLM |
```

Match the table's existing column shape. Grep the README for any other byterover/memory-setup mentions and update them.

- [ ] **Step 4: Rewrite the `docs/hermes.md` Memory section** — three or four sentences: memory runs through the self-hosted Honcho stack; models come from LiteLLM via `.env`; the plugin installs itself at startup (fail-open to built-in memory); details in `docs/honcho.md`. Remove the byterover data-directory, uid-10000 chown, and model-sync paragraphs.

- [ ] **Step 5: Write `docs/honcho.md`** covering: what Honcho is (one paragraph); the three compose services and why redis is absent; the `HONCHO_*` env vars and the per-feature model config (point at compose's `x-honcho-env` rather than repeating 25 lines); loopback-only exposure and `AUTH_USE_AUTH=false` rationale; hermes plugin config (`honcho.json` shape, fail-open install); the migration runbook (`node honcho/migrate-byterover.mjs --dry-run` then real run, state file, idempotence, `data/byterover` archive kept); troubleshooting (plugin install failure → built-in memory + warning; deriver logs location; embedding dimension mismatch symptom; how to check `hermes honcho status`).

- [ ] **Step 6: Final grep sweep**

```bash
grep -rni "byterover\|brv-cli\|BYTEROVER_MODEL" --include='*.md' --include='*.yaml' --include='*.sh' --include='*.rs' . \
  | grep -v "docs/superpowers/\|data/\|\.remember\|target/"
```

Expected: only historical references under `docs/superpowers/` (old plans/specs) remain. Any hit elsewhere is a leftover — fix it.

- [ ] **Step 7: Commit**

```bash
git add README.md CLAUDE.md AGENTS.md docs/hermes.md docs/honcho.md docs/snapshot.md
git commit -m "Document the Honcho memory migration"
```

(Adjust the file list to whatever `git status` shows; `docs/snapshot.md` was committed in Task 5 — only add it here if Step 3 touched it again.)

---

### Task 7: Push and open the PR

**Files:** none (git operations).

**Interfaces:**
- Consumes: all commits from Tasks 1–6 on branch `migration/brv-honcho`.
- Produces: a PR against `main` on the remote.

- [ ] **Step 1: Confirm the branch state**

```bash
git status --short        # expect: clean
git log --oneline main..HEAD   # expect: the six task commits (+ the spec/plan commit)
git log --format='%B' main..HEAD | grep -i "co-authored\|claude" # expect: nothing
```

- [ ] **Step 2: Push** (user permission granted for this task)

```bash
git push -u origin migration/brv-honcho
```

- [ ] **Step 3: Open the PR**

```bash
gh pr create --base main --title "Replace ByteRover memory with self-hosted Honcho" --body-file /tmp/honcho-pr-body.md
```

Write the body to `/tmp/honcho-pr-body.md` first: full sentences; what changed (three honcho services, hermes provider switch, ByteRover removal, 54 memories migrated, snapshot volume swap, docs); the model configuration (generation + embedding through LiteLLM, names in `.env`); the smoke-test gate result; a note that `./data/byterover/` is kept on disk as an archive and `homelab-brv-cli` was removed; manual follow-ups if any. **No attribution trailer of any kind** (user's global rule).

- [ ] **Step 4: Report the PR URL to the user.**

---

## Self-review notes

- Spec coverage: compose stack (Task 1), smoke gate (Task 2), hermes switch + byterover removal (Task 3), migration script + run (Task 4), snapshot fix (Task 5), docs (Task 6), PR (Task 7). The builder-check resolutions (fail-open install, stopping rule, .env.example precedent, dialectic levels, snapshot correction) are each pinned to a task above.
- Type/name consistency: env names, service names, volume name, and the script's CLI flags are defined once in Task 1/Task 4 Interfaces blocks and reused verbatim.
- The plan is intentionally command-heavy: this is infrastructure work where the "test" is a live verification with an expected output.