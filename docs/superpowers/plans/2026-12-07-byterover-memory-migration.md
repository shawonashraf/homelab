# ByteRover Memory Migration Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Migrate the ByteRover memory manager (service + data) from `~/Projects/hermes-docker` into homelab, with hermes and byterover resolving the same LiteLLM model and byterover following hermes's active model at runtime.

**Architecture:** A new `byterover` compose service (ported from the old project) runs the brv daemon, sharing hermes's network and PID namespaces. A `model-sync.mjs` watcher in that container reads hermes's persisted `model.default` (read-only mount of the hermes-data volume), validates it against LiteLLM's `/models`, and re-runs `brv providers connect` when it changes. The hermes startup command gains the old project's model resolver so hermes itself lands on a LiteLLM-served model.

**Tech Stack:** docker compose, node:22-slim (byterover image), POSIX sh, byterover-cli 3.16.1, python3 (hermes image, resolver heredoc).

**Spec:** `docs/superpowers/specs/2026-12-07-byterover-memory-migration-design.md`

## Global Constraints

- `~/Projects/hermes-docker` is a **read-only source**: copy from it, never write to it, never modify it.
- `BRV_VERSION=3.16.1`; base image `node:22-slim`; user `brv` uid/gid 10000; `HOME=/opt/data/home`; `NO_UPDATE_NOTIFIER=1`.
- Mount paths must be identical in hermes and byterover containers: tree `/opt/data/byterover`, brv data `/opt/data/home/.local/share/brv`, brv config `/opt/data/home/.config/brv`, CLI `/opt/data/.brv-cli` (ro in hermes).
- LiteLLM base URL: `http://litellm:4000/litellm/v1`; API key: `LITELLM_MASTER_KEY` from `.env` (no key-file mount — homelab has no `data/litellm/keys`).
- No new dependencies: plain node + sh, no YAML library, no test framework (model-sync self-tests run via `--test` on host node v26 and container node 22 — use no syntax newer than node 22).
- In compose `command:` blocks, shell variables that must reach the shell as `$` are written `$$`.
- Volume names are pinned with explicit `name:` — add `homelab-brv-cli` to the pin list in CLAUDE.md/AGENTS.md (task 6).
- `data/` is gitignored. Never commit `.env` or secrets.
- Commits: no co-author trailer; stage files by name; never push without asking.
- The old byterover config dir (`data/byterover/config/`) is deliberately NOT migrated — it carries the old LiteLLM URL and the drifted model; it is recreated by `brv providers connect` on first start.

## Review Focus

Failure modes the spec implies that no single task's happy path exercises:

1. **byterover cannot read hermes's `config.yaml`** (uid/permission mismatch on the ro volume mount) → the watcher silently falls back to LiteLLM's first model and model-following is broken with no error. Pinned by task 5's in-container read check + log inspection (source must be "hermes", not "fallback").
2. **Stale `providers.json` survives first start** (old baseUrl `http://litellm:4000/v1`, old model) → memory calls hit the wrong endpoint. Pinned by task 5's providers.json assertions; mitigated by not migrating `config/`.
3. **Heredoc indentation breaks hermes's startup command** (the resolver python must land at column 0 after YAML block-scalar stripping; `set -e` then crash-loops hermes). Pinned by task 4's `docker compose config` column check and task 5's hermes healthcheck + resolver result.
4. **Watcher does not follow a `/model` switch** (or `brv providers connect` does not apply to the running daemon) — the core requirement. Pinned by task 5's runtime-follow test with a temporary LiteLLM model.
5. **Data migration loses or corrupts memories** (tree files, blob store). Pinned by task 1's exact file counts and size checks.

---

### Task 1: Migrate ByteRover data and gitignore `data/`

**Files:**
- Create: `data/byterover/tree/`, `data/byterover/data/`, `data/byterover/config/` (gitignored, host bind)
- Modify: `.gitignore` (append `data/`)

**Interfaces:**
- Consumes: old project data at `~/Projects/hermes-docker/data/byterover/`
- Produces: `data/byterover/{tree,data,config}` on the host — mounted by both containers in task 3/4.

- [ ] **Step 1: Copy the data**

```sh
mkdir -p data/byterover/data data/byterover/config
rsync -a ~/Projects/hermes-docker/data/byterover/tree/ data/byterover/tree/
rm data/byterover/tree/.brv/dream.lock
rsync -a ~/Projects/hermes-docker/data/byterover/data/projects/ data/byterover/data/projects/
cp ~/Projects/hermes-docker/data/byterover/data/registry.json \
   ~/Projects/hermes-docker/data/byterover/data/settings.json \
   data/byterover/data/
```

Not migrated (regenerated or stale runtime state): `logs/`, `.provider-keys`, `provider-credentials` (encrypted against the old daemon), `daemon.json`, `heartbeat`, `webui.json`, and the whole old `config/` dir.

- [ ] **Step 2: Add `data/` to `.gitignore`**

Append one line: `data/`

- [ ] **Step 3: Verify integrity**

```sh
find data/byterover/tree -type f | wc -l                      # expect 143 (144 originals minus dream.lock)
find data/byterover/data/projects -name content.bin | wc -l   # expect 118
du -sh data/byterover                                          # expect ~10M
git check-ignore data/byterover/tree/.brv/config.json >/dev/null && echo ignored   # expect "ignored"
git status --porcelain | grep -c '^?? data/'                   # expect 0
```

- [ ] **Step 4: Commit** (only `.gitignore` is tracked)

```sh
git add .gitignore
git commit -m "Gitignore data/: ByteRover memory data lives on the host bind, as in the old project"
```

---

### Task 2: ByteRover image context with the model-sync watcher

**Files:**
- Create: `byterover/Dockerfile`
- Create: `byterover/keepalive.mjs` (verbatim copy of the old project's)
- Create: `byterover/model-sync.mjs`
- Create: `byterover/entrypoint.sh` (copy of the old project's, with the diffs below)

**Interfaces:**
- Consumes: task 1's data dirs (mounted at the paths below by task 3).
- Produces: image `homelab-byterover:latest`; CLI contract used by the entrypoint and task 3:
  - env in: `LLM_BASE_URL`, `LITELLM_MASTER_KEY`, `BYTEROVER_MODEL` (optional pin), `HERMES_CONFIG_PATH` (default `/hermes-data/config.yaml`)
  - modes: `--test` (self-test, exit 0/1), `--once` (single resolve+connect pass; exit 0 on success **or skip**, non-zero on error), default = watch loop (immediate pass, then every 30 s, never exits on errors)
  - logs go to **stderr** with prefix `model-sync:`

- [ ] **Step 1: Write `byterover/model-sync.mjs` — self-tests first**

Write the file with the `--test` harness and the case tables below, with `parseHermesDefault`, `fetchModels`, `resolveModel`, `connect` as stubs that throw `not implemented`. Run it and confirm it fails.

`parseHermesDefault(text: string): string | null` cases (input is YAML text; expected is the returned value or `null`):

| # | input | expected |
|---|-------|----------|
| 1 | `model:\n  default: "foo"\n` | `foo` |
| 2 | `model:\n  # default: "bar"\n  default: "foo"\nskin:\n  default: "baz"\n` | `foo` |
| 3 | `model:\n  default: foo\n` | `foo` |
| 4 | `model:\n  persist_switch_by_default: true\nother:\n  default: "x"\n` | `null` |
| 5 | `` (empty string) | `null` |
| 6 | `model:\n  default: 'foo'\n` | `foo` |

`resolveModel(pin, hermesDefault, models): { model: string | null, reason: string }` cases:

| # | pin | hermesDefault | models | expected model | reason contains |
|---|-----|---------------|--------|----------------|-----------------|
| 1 | `p` | `m1` | `["m1"]` | `p` | `pin` |
| 2 | `` | `m1` | `["m1","m2"]` | `m1` | `exact` |
| 3 | `` | `m2` | `["omlx/m2","m1"]` | `omlx/m2` | `suffix` |
| 4 | `` | `zzz` | `["m1"]` | `m1` | `fallback` |
| 5 | `` | `null` | `["m1"]` | `m1` | `first` |
| 6 | `` | `m1` | `[]` | `null` | `no models` |
| 7 | `p` | `null` | `[]` | `p` | `pin` |

Note the pin semantics this pins down: **a non-empty `BYTEROVER_MODEL` is used as-is, unvalidated** (same semantics as the old project's pin and `LLM_MODEL_NAME`).

- [ ] **Step 2: Run the self-test and watch it fail**

Run: `node byterover/model-sync.mjs --test`
Expected: FAIL (stub throws `not implemented`).

- [ ] **Step 3: Implement `model-sync.mjs`**

Signatures and behavior (the case tables above are the contract):

- `parseHermesDefault(text)`: scan lines; enter the model block on a line matching `/^model:\s*(#.*)?$/`; leave it on the next line matching `/^[^\s#]/` (next top-level key); inside the block, the first line matching `/^\s+default:\s*(.*)$/` that is not a comment wins — trim, then strip one matching layer of single or double quotes. Return `null` when no model block or no `default`. (Line-based on purpose: `hermes config set` writes `  default: "value"` under `model:`; no YAML library allowed.)
- `fetchModels(baseUrl, apiKey)`: `GET ${baseUrl}/models` with `Authorization: Bearer ${apiKey}`, `AbortSignal.timeout(10000)`; return `data[].id` strings; **any error → `[]`**.
- `resolveModel(pin, hermesDefault, models)`: exactly the table above. Suffix rule: `models.find(m => m.endsWith("/" + hermesDefault))`.
- `connect(baseUrl, apiKey, model)`: `spawnSync("brv", ["providers", "connect", "openai-compatible", "--base-url", baseUrl, "--api-key", apiKey, "--model", model], { cwd: "/opt/data/byterover", stdio: "inherit", timeout: 120000 })`; non-zero status or signal → throw with the CLI's stderr.
- `main()`: read env (`HERMES_CONFIG_PATH` defaults to `/hermes-data/config.yaml`; unreadable file → `hermesDefault = null`, log once). One pass: fetch models, read hermes default, resolve, and if `resolved.model !== lastConnected` → `connect(...)`; on success set `lastConnected`; on failure keep the old value so the next tick retries. `resolved.model === null` → log `no models exposed by LiteLLM yet; will retry` **once per state change** (no 30 s spam). Log every transition: `model-sync: desired model changed: "X" -> "Y" (reason); reconnecting`. `--once` runs one pass and exits (0 on success/skip, non-zero on a thrown error). Default mode: immediate pass, then `setInterval` 30 s, wrapped in try/catch so a tick never kills the loop.
- Reading hermes's config: `HERMES_CONFIG_PATH` is the ro-mounted volume path `/hermes-data/config.yaml` (task 3 mounts `homelab-hermes-data` there).

- [ ] **Step 4: Run the self-test and watch it pass**

Run: `node byterover/model-sync.mjs --test`
Expected: all cases PASS, exit 0.

- [ ] **Step 5: Add `byterover/Dockerfile`**

```dockerfile
# ByteRover (brv) daemon + model-sync watcher for Hermes's memory. See compose.yaml.
FROM node:22-slim

ARG BRV_VERSION=3.16.1

# The CLI is installed here and copied into the shared `homelab-brv-cli` volume
# (/opt/brv) on every start, so Hermes always runs the same brv version
# as this daemon.
RUN npm install --global --prefix /usr/local/lib/brv "byterover-cli@${BRV_VERSION}" \
 && npm cache clean --force \
 && groupadd --gid 10000 brv \
 && useradd --uid 10000 --gid 10000 --home-dir /opt/data/home --no-create-home brv \
 && mkdir -p /opt/brv /opt/data/home \
 && chown brv:brv /opt/brv /opt/data/home

COPY entrypoint.sh keepalive.mjs model-sync.mjs /usr/local/lib/brv-service/

ENV PATH=/opt/brv/bin:$PATH

USER brv
ENTRYPOINT ["/usr/local/lib/brv-service/entrypoint.sh"]
```

- [ ] **Step 6: Copy `keepalive.mjs` verbatim**

```sh
cp ~/Projects/hermes-docker/byterover/keepalive.mjs byterover/keepalive.mjs
```

- [ ] **Step 7: Create `byterover/entrypoint.sh` from the old project, with exactly these diffs**

```sh
cp ~/Projects/hermes-docker/byterover/entrypoint.sh byterover/entrypoint.sh
```

Then edit the copy:

1. Header comment: replace "points it at the model behind LiteLLM" with "keeps its model aligned with the model hermes uses (model-sync.mjs)".
2. **Delete** the whole block from `API_KEY="$(cat "$LLM_API_KEY_FILE")"` through the closing `fi` of the `brv providers connect` if/else (the old inline model resolution + connect + "no models" warning). That logic moves into `model-sync.mjs`; the env key comes from `LITELLM_MASTER_KEY` instead of a key file.
3. **Insert** where the deleted block was (after the wait-for-`connected` loop, before `wait "$daemon"`):

```sh
# First model resolution + connect. Never fatal: with no LiteLLM models yet
# the watcher keeps retrying and health still comes up.
node "$SERVICE_DIR/model-sync.mjs" --once || \
  echo "byterover: model-sync first pass failed; the watcher will retry" >&2

touch /run/brv-ready/configured
echo "byterover: ready" >&2

# Watch loop: follow hermes's active model (30 s cadence).
node "$SERVICE_DIR/model-sync.mjs" &
```

Everything else stays byte-identical to the old entrypoint: the `/opt/brv` rebuild + copy, the `rm -f /run/brv-ready/*`, the settings.json auto-update disable, the daemon spawn with `BRV_ENV=production` + `--env-file`, the TERM/INT trap, the keepalive spawn, the 120×0.5 s wait-for-connected loop with `exit 1` on failure, and the final `wait "$daemon"` / `exit 1`.

- [ ] **Step 8: Syntax-check and build**

```sh
node --check byterover/model-sync.mjs && node --check byterover/keepalive.mjs   # expect no output
sh -n byterover/entrypoint.sh                                                   # expect no output
docker build -t homelab-byterover:latest byterover/                             # expect successful build
docker run --rm --entrypoint node homelab-byterover:latest /usr/local/lib/brv-service/model-sync.mjs --test   # expect all PASS (container node 22)
```

- [ ] **Step 9: Commit**

```sh
git add byterover/Dockerfile byterover/entrypoint.sh byterover/keepalive.mjs byterover/model-sync.mjs
git commit -m "Add ByteRover image with a model-sync watcher

The old entrypoint resolved a model independently of hermes and the saved
provider config drifted (wrong LiteLLM URL, stale model). model-sync.mjs
follows hermes's persisted model.default, validated against LiteLLM, and
reconnects the running brv daemon when it changes."
```

---

### Task 3: Compose — byterover service and pinned CLI volume

**Files:**
- Modify: `compose.yaml` — new `byterover` service (after `hermes`, before `volumes:`); new `homelab-brv-cli` volume in the `volumes:` block.

**Interfaces:**
- Consumes: task 2's image (build context `./byterover`), task 1's data dirs, `homelab-hermes-data` (created by the existing hermes service), env `LITELLM_MASTER_KEY`, optional `BYTEROVER_MODEL`.
- Produces: service `byterover` exposing the health marker `/run/brv-ready/configured`; the ro mount `/hermes-data` that `model-sync.mjs` reads (task 2's `HERMES_CONFIG_PATH` default).

- [ ] **Step 1: Add the service**

```yaml
  byterover:
    build:
      context: ./byterover
    image: homelab-byterover:latest
    container_name: byterover
    # The brv CLI finds its daemon on loopback via a PID liveness check, so
    # this service must share hermes's network and PID namespaces.
    network_mode: service:hermes
    pid: service:hermes
    restart: unless-stopped
    depends_on:
      hermes:
        condition: service_started
        restart: true # follow hermes restarts: the netns/pidns change with it
    environment:
      LLM_BASE_URL: http://litellm:4000/litellm/v1
      LITELLM_MASTER_KEY: ${LITELLM_MASTER_KEY}
      BYTEROVER_MODEL: ${BYTEROVER_MODEL:-}
      HOME: /opt/data/home
      NO_UPDATE_NOTIFIER: "1"
    volumes:
      - homelab-brv-cli:/opt/brv
      - ./data/byterover/tree:/opt/data/byterover
      - ./data/byterover/data:/opt/data/home/.local/share/brv
      - ./data/byterover/config:/opt/data/home/.config/brv
      # The watcher reads hermes's persisted model.default (config.yaml).
      - homelab-hermes-data:/hermes-data:ro
      # Emptied on every container start, so the marker only exists once
      # this start's model-sync first pass has finished.
      - type: tmpfs
        target: /run/brv-ready
        tmpfs:
          mode: 01777
    healthcheck:
      test: ["CMD", "test", "-f", "/run/brv-ready/configured"]
      start_period: 120s
      start_interval: 1s
      interval: 30s
```

- [ ] **Step 2: Add the pinned volume**

In the `volumes:` block, next to the existing pins:

```yaml
  homelab-brv-cli:
    name: homelab-brv-cli
```

- [ ] **Step 3: Verify**

```sh
docker compose config -q   # expect silent success
```

- [ ] **Step 4: Commit**

```sh
git add compose.yaml
git commit -m "Add byterover service to compose

Shares hermes's network and PID namespaces (brv's CLI daemon discovery
needs both), mounts the migrated memory data at the same paths hermes
will use, and reads hermes's config read-only so the model-sync watcher
can follow hermes's active model."
```

---

### Task 4: Compose — hermes resolver, memory provider, brv mounts

**Files:**
- Modify: `compose.yaml` — `hermes` service: `volumes` (+4 mounts), `command` (resolver replaces the `LLM_MODEL_NAME` line; `memory.provider byterover` added).

**Interfaces:**
- Consumes: `homelab-brv-cli` (task 3), `./data/byterover/*` (task 1).
- Produces: hermes running with `memory.provider byterover`, `model.default` resolved against LiteLLM; the brv CLI visible at `/opt/data/.brv-cli` (used by hermes's memory provider and by task 5's verification).

- [ ] **Step 1: Add the four brv mounts to the hermes service's `volumes`**

```yaml
      - homelab-brv-cli:/opt/data/.brv-cli:ro
      - ./data/byterover/tree:/opt/data/byterover
      - ./data/byterover/data:/opt/data/home/.local/share/brv
      - ./data/byterover/config:/opt/data/home/.config/brv
```

- [ ] **Step 2: Replace the model-default line in the hermes `command`**

Replace this line:

```sh
        if [ -n "$$LLM_MODEL_NAME" ]; then hermes config set model.default "$$LLM_MODEL_NAME"; fi
```

with the ported resolver. **Indentation is load-bearing:** the heredoc body lines and the closing `PY` sit at the same indent as the command block's base (8 spaces in compose.yaml), so after YAML block-scalar stripping the python lands at column 0 and `PY` terminates the heredoc:

```sh
        MODEL="$$LLM_MODEL_NAME"
        if [ -z "$$MODEL" ]; then
          MODEL="$$(/opt/hermes/.venv/bin/python - "$$LLM_BASE_URL" "$$LITELLM_MASTER_KEY" <<'PY'
        import json, sys, urllib.request
        from hermes_cli.config import load_config

        base_url, api_key = sys.argv[1].rstrip("/"), sys.argv[2]
        cfg = load_config()
        model_cfg = cfg.get("model") if isinstance(cfg.get("model"), dict) else {}
        current = str(model_cfg.get("default") or "").strip()

        models = []
        try:
            req = urllib.request.Request(
                f"{base_url}/models",
                headers={"Authorization": f"Bearer {api_key}"},
            )
            with urllib.request.urlopen(req, timeout=10) as resp:
                data = json.loads(resp.read().decode())
                models = [m["id"] for m in data.get("data", []) if isinstance(m, dict) and m.get("id")]
        except Exception:
            pass

        if current and (not models or current in models):
            print(current)
        elif models:
            match = next((m for m in models if current and m.endswith("/" + current)), None)
            print(match or models[0])
        PY
        )"
        fi
        if [ -n "$$MODEL" ]; then
          hermes config set model.default "$$MODEL"
        fi
```

(Semantics, unchanged from the old project: `LLM_MODEL_NAME` pin wins; else keep the persisted `model.default` when LiteLLM exposes it — exact or `/<suffix>` match; else the first exposed model; else leave unset so hermes starts with no models and the user picks one later. The old project read the key from a file; here it is `$$LITELLM_MASTER_KEY`.)

- [ ] **Step 3: Enable the memory provider**

Add after the `EXA_API_KEY` line, before `exec hermes gateway run`:

```sh
        hermes config set memory.provider byterover
```

- [ ] **Step 4: Verify**

```sh
docker compose config -q    # expect silent success
# The heredoc body must survive YAML block-scalar stripping at column 0 — check
# the parsed command string, not the re-rendered YAML (which re-indents):
docker compose config --format json | python3 -c '
import json, sys
cmd = json.load(sys.stdin)["services"]["hermes"]["command"][2]
ok = "\nimport json, sys, urllib.request" in cmd and "\nPY\n" in cmd
print("heredoc OK" if ok else "HEREDOC INDENTATION BROKEN")
sys.exit(0 if ok else 1)'
# expect: heredoc OK
```

- [ ] **Step 5: Commit**

```sh
git add compose.yaml
git commit -m "Make hermes resolve its model against LiteLLM and use byterover memory

Ported the old project's startup resolver: LLM_MODEL_NAME pins, else keep
the persisted model.default when LiteLLM exposes it, else the first model.
Without this hermes sat on the image's seed default, which LiteLLM does
not serve. Also mounts the brv CLI and memory dirs and sets
memory.provider byterover."
```

---

### Task 5: Integration bring-up and end-to-end verification

**Files:**
- None (verification only; fixes found here get their own scoped commits).

**Interfaces:**
- Consumes: everything above. Live stack: litellm currently exposes exactly one model, `Qwen4-35B-A3B-oQ8e-mtp`.

- [ ] **Step 1: Bring the stack up**

```sh
docker compose config -q
docker compose up -d --build
```

Expected: build of `homelab-byterover` succeeds; all services start.

- [ ] **Step 2: Wait for health**

```sh
for c in hermes byterover; do
  for i in $(seq 1 60); do
    s=$(docker inspect -f '{{.State.Health.Status}}' "$c" 2>/dev/null)
    [ "$s" = healthy ] && break
    sleep 5
  done
  echo "$c: $s"
done
```

Expected: `hermes: healthy`, `byterover: healthy` (byterover's start_period is 120 s; allow up to ~5 min total).

- [ ] **Step 3: Hermes resolver landed on a LiteLLM model**

```sh
docker exec hermes sed -n '/^model:/,/^[a-z_]/p' /opt/data/config.yaml | grep -E '^  default:'
# expect:   default: "Qwen4-35B-A3B-oQ8e-mtp"
docker exec hermes sed -n '/^memory:/,/^[a-z_]/p' /opt/data/config.yaml | grep provider
# expect:   provider: byterover
```

If hermes crash-looped instead, check `docker compose logs hermes` for the resolver heredoc (Review Focus 3).

- [ ] **Step 4: Provider connection is homelab-shaped, not stale**

```sh
python3 -m json.tool data/byterover/config/providers.json
# expect: activeProvider "openai-compatible"
#         activeModel "Qwen4-35B-A3B-oQ8e-mtp"
#         baseUrl "http://litellm:4000/litellm/v1"   (NOT the old .../v1)
```

- [ ] **Step 5: byterover can read hermes's config (Review Focus 1)**

```sh
docker exec byterover sh -c 'grep -c . /hermes-data/config.yaml'   # expect a positive count
docker compose logs byterover 2>&1 | grep 'model-sync' | tail -5
# expect: resolution sourced from hermes's default (no "fallback" while hermes's
# default is exposed); if it says fallback/first-model, the ro mount read failed —
# check uid/permissions of /hermes-data/config.yaml (hermes: 10000:10000 640,
# byterover user brv is uid 10000).
```

- [ ] **Step 6: Hermes can run the brv CLI and reach the daemon**

```sh
docker exec -e HOME=/opt/data/home hermes sh -c 'cd /opt/data/byterover && /opt/data/.brv-cli/bin/brv model'
# expect: the active model (Qwen4-35B-A3B-oQ8e-mtp)
```

- [ ] **Step 7: Fallback test — hermes default not exposed by LiteLLM**

```sh
docker exec hermes hermes config set model.default nonexistent-model-x
# wait ~35 s, then:
docker compose logs byterover --since 1m 2>&1 | grep 'model-sync'
python3 -m json.tool data/byterover/config/providers.json | grep activeModel
# expect: a log line showing hermes's default is not exposed and the fallback
# (LiteLLM's first model) is used; activeModel still "Qwen4-35B-A3B-oQ8e-mtp"
docker exec hermes hermes config set model.default Qwen4-35B-A3B-oQ8e-mtp
```

- [ ] **Step 8: Runtime-follow test — a second temporary LiteLLM model (Review Focus 4)**

```sh
. ./.env
# Qwen4's route, to mirror:
curl -s http://127.0.0.1:4000/litellm/v1/model/info -H "Authorization: Bearer $LITELLM_MASTER_KEY" | python3 -m json.tool
# Add a temp model "follow-test" with the same litellm_params (schema varies by
# litellm version — if POST /model/new 4xx's, read the error and adjust, or add
# the model via /litellm/ui):
curl -s -X POST http://127.0.0.1:4000/litellm/v1/model/new \
  -H "Authorization: Bearer $LITELLM_MASTER_KEY" -H 'Content-Type: application/json' \
  -d '{ "model_info": { ...mirror Qwen4 litellm_params..., "model_name": "follow-test" } }'
curl -s http://127.0.0.1:4000/litellm/v1/models -H "Authorization: Bearer $LITELLM_MASTER_KEY" \
  | python3 -c 'import json,sys; print([m["id"] for m in json.load(sys.stdin)["data"]])'
# expect: follow-test listed
docker exec hermes hermes config set model.default follow-test
# wait ~35 s, then:
docker compose logs byterover --since 1m 2>&1 | grep 'model-sync'
python3 -m json.tool data/byterover/config/providers.json | grep activeModel
# expect: a "desired model changed" log line; activeModel "follow-test"
```

- [ ] **Step 9: Clean up the test and confirm the walk-back**

```sh
docker exec hermes hermes config set model.default Qwen4-35B-A3B-oQ8e-mtp
# delete follow-test (mirror the API shape from step 8; DELETE /litellm/v1/model/delete):
curl -s -X DELETE http://127.0.0.1:4000/litellm/v1/model/delete \
  -H "Authorization: Bearer $LITELLM_MASTER_KEY" -H 'Content-Type: application/json' \
  -d '{ "id": "follow-test" }'
# wait ~35 s, then:
python3 -m json.tool data/byterover/config/providers.json | grep activeModel   # expect Qwen4-35B-A3B-oQ8e-mtp
curl -s http://127.0.0.1:4000/litellm/v1/models -H "Authorization: Bearer $LITELLM_MASTER_KEY" \
  | python3 -c 'import json,sys; print([m["id"] for m in json.load(sys.stdin)["data"]])'   # expect only Qwen4
```

- [ ] **Step 10: Restart resilience + dashboard still healthy**

```sh
docker compose restart byterover
# wait for healthy again (step 2 loop); then:
python3 -m json.tool data/byterover/config/providers.json | grep activeModel   # unchanged
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:9119/   # expect an HTTP status (302 login redirect is fine)
```

- [ ] **Step 11: Commit any fixes** found during verification, scoped per fix. If none, no commit.

---

### Task 6: Docs and env example

**Files:**
- Modify: `.env.example`, `docs/hermes.md`, `README.md`, `CLAUDE.md`, `AGENTS.md` (the two agent files mirror each other — identical edits).

**Interfaces:**
- Consumes: the finished behavior from tasks 1–5.

- [ ] **Step 1: `.env.example`** — after the `LLM_MODEL_NAME` comment block, add:

```
# pins byterover's memory model; by default byterover follows the model hermes
# uses (switch it with /model in the hermes dashboard), validated against LiteLLM
# BYTEROVER_MODEL=
```

- [ ] **Step 2: `docs/hermes.md`** — add a `## Memory` section (after `## Models`):

```md
## Memory

Memory runs through ByteRover: the `byterover` service runs the brv daemon and shares
hermes's network and PID namespaces, because hermes's brv CLI can only reach a daemon
on loopback whose PID it can see. Every start sets `memory.provider byterover`.

The model byterover uses follows hermes: a watcher re-resolves hermes's persisted
`model.default` (what `/model` in the dashboard selects) against LiteLLM's model list
every 30 s and reconnects when it changes; when hermes's model is not exposed by
LiteLLM it falls back to LiteLLM's first model. `BYTEROVER_MODEL` in `.env` pins a
separate model instead.

Data lives in `./data/byterover/` (gitignored host bind): `tree/` the memory context
tree, `data/` the blob store and registry, `config/` the provider connection (created
on first start). The brv CLI hermes runs is published through the pinned
`homelab-brv-cli` volume. Logs: `docker compose logs -f byterover`.
```

- [ ] **Step 3: `README.md`** — in the Services table add a row after the hermes row:

```
| byterover | docker (shares hermes netns) | — | ByteRover memory daemon for hermes; follows hermes's model through LiteLLM |
```

and extend the hermes row's Notes to end with `; memory via ByteRover`.

- [ ] **Step 4: `CLAUDE.md` and `AGENTS.md`** — two edits, identical in both files:

1. In the volume-pinning bullet, add `homelab-brv-cli` to the parenthesized list.
2. Add a new bullet under "Facts that are not obvious from the files":

```md
- ByteRover memory runs as the `byterover` service sharing hermes's network and PID
  namespaces (the brv CLI finds its daemon on loopback via a PID liveness check). Its
  data is the gitignored host bind `./data/byterover/`, mounted at identical paths in
  both containers; the CLI is shared through the pinned `homelab-brv-cli` volume.
  `byterover/model-sync.mjs` keeps byterover's model equal to hermes's persisted
  `model.default` (read from the hermes-data volume, validated against LiteLLM, first
  exposed model as fallback) every 30 s; `BYTEROVER_MODEL` pins it. Hermes's startup
  command resolves `model.default` against LiteLLM the same way. Do not give byterover
  an independent model choice.
```

- [ ] **Step 5: Verify**

```sh
grep -n 'byterover' .env.example docs/hermes.md README.md CLAUDE.md AGENTS.md | head -20   # expect hits in all five
diff <(grep -A6 'Facts that are not obvious' CLAUDE.md) <(grep -A6 'Facts that are not obvious' AGENTS.md) >/dev/null && echo mirrored   # expect "mirrored"
```

- [ ] **Step 6: Commit**

```sh
git add .env.example docs/hermes.md README.md CLAUDE.md AGENTS.md
git commit -m "Document ByteRover memory: env pin, hermes doc, README row, agent facts"
```

---

## Done criteria

- `byterover` and `hermes` healthy; `providers.json` shows homelab's LiteLLM URL and hermes's active model.
- Runtime-follow and fallback tests (task 5 steps 7–9) passed; temp model deleted; hermes back on `Qwen4-35B-A3B-oQ8e-mtp`.
- Old memory data intact at `data/byterover/` (143 tree files, 118 blobs), gitignored.
- `~/Projects/hermes-docker` untouched (`git -C ~/Projects/hermes-docker status` clean).
- Docs updated in all five files; CLAUDE.md and AGENTS.md still mirror.
- Per git rules: ask before pushing `feat/byterover-hermes`.