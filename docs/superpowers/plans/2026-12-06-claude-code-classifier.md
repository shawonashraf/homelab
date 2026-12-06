# Claude Code Classifier Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let an operator point Claude Code at homelab's LiteLLM with a local model as the auto-mode classifier, seeded from three optional `.env` values, documented as optional, with the README tightened in the same change.

**Architecture:** A startup wrapper on the litellm container copies the bind-mounted `config.yaml` and appends one `model_list` entry only when `CLASSIFIER_MODEL` is non-empty (empty `CLASSIFIER_API_BASE` with a model set = exit with an error; empty model = today's behavior byte-for-byte). The Claude Code side is pure documentation: `CLAUDE_CODE_AUTO_MODE_MODEL` routes classifier requests through the same `ANTHROPIC_BASE_URL`.

**Tech Stack:** Docker Compose (sh wrapper, the proven hermes-service pattern), LiteLLM 1.110.4 (`/litellm/v1/messages` Anthropic route verified live), oMLX at `host.docker.internal:2026` on Docker Desktop.

**Spec:** `docs/superpowers/specs/2026-12-06-claude-code-classifier-design.md`

## Global Constraints

- Commit messages: NO `Co-Authored-By` / "Generated with Claude Code" trailer (standing user rule).
- `compose.yaml` and `litellm/config.yaml` hardcode no model name, endpoint, or port — all classifier values come from env at runtime. The single exception, user-approved: the commented example block in `.env.example`.
- `CLASSIFIER_API_KEY` never appears in a tracked file, in the generated container config (it stays an `os.environ/` reference), in `docker logs`, or in terminal output during verification. Extract it without printing.
- With `CLASSIFIER_MODEL` empty, litellm's behavior is identical to today (same config content, healthy, same served models).
- `cargo test` stays green (no Rust changes; run once as a sanity gate).
- `docker compose config -q` silent after every compose-touching step.

## Review Focus

Failure modes most likely to bite, and the task that pins each:

1. **`CLASSIFIER_MODEL` set but `CLASSIFIER_API_BASE` empty** — must refuse to start, never silently fall back to OpenAI cloud. → Task 1 half-configured test (container exits with the error message).
2. **Feature disabled (default)** — litellm must behave exactly as before: healthy, config unchanged, no extra model. → Task 1 disabled-state test.
3. **Wrapper corrupts the bootstrap config** — appended YAML must keep `general_settings` working (master key, DB). → Task 1: readiness + login-protected endpoints still work after the wrapper lands.
4. **Classifier key leaks** — into tracked files, the generated config, or logs. → Task 1 grep/exec checks.
5. **README conciseness drops a load-bearing fact** (upgrade steps, first-login toggle, security notes, Linux bind caveat). → Task 2 checklist greps.
6. **Linux deploy: oMLX-style endpoint on loopback is unreachable from the litellm container** — the model registers but completions fail; the doc must say so. → Task 2 section content check.

---

### Task 1: LiteLLM classifier seeding (compose wrapper + env knobs)

**Files:**
- Modify: `compose.yaml` (litellm service: three env entries + the `command` block)
- Modify: `.env.example` (new optional block at the end)
- Modify (untracked, local only): `.env` — the three `CLASSIFIER_*` lines for this machine's test; never committed

**Interfaces:**
- Consumes: nothing from prior tasks.
- Produces: env contract `CLASSIFIER_MODEL` / `CLASSIFIER_API_BASE` / `CLASSIFIER_API_KEY` (all optional, read by the litellm container); the served model name equals `CLASSIFIER_MODEL` — this is the exact string the README tells users to put in `CLAUDE_CODE_AUTO_MODE_MODEL`.

- [ ] **Step 1: Commit the spec and this plan**

```bash
git add docs/superpowers
git commit -m "Add the Claude Code classifier design spec and plan"
```

- [ ] **Step 2: Add the env entries to the litellm service** in `compose.yaml`, after `SERVER_ROOT_PATH: /litellm`:

```yaml
      CLASSIFIER_MODEL: ${CLASSIFIER_MODEL:-}
      CLASSIFIER_API_BASE: ${CLASSIFIER_API_BASE:-}
      CLASSIFIER_API_KEY: ${CLASSIFIER_API_KEY:-}
```

- [ ] **Step 3: Replace the litellm `command`** with the wrapper (exact; `$$` is compose interpolation escaping, keep it):

```yaml
    command:
      - sh
      - -c
      - |
        set -e
        cp /app/config.yaml /tmp/litellm-config.yaml
        if [ -n "$$CLASSIFIER_MODEL" ]; then
          if [ -z "$$CLASSIFIER_API_BASE" ]; then
            echo "litellm: CLASSIFIER_MODEL is set but CLASSIFIER_API_BASE is empty" >&2
            exit 1
          fi
          cat >> /tmp/litellm-config.yaml <<EOF

        model_list:
          - model_name: $$CLASSIFIER_MODEL
            litellm_params:
              model: openai/$$CLASSIFIER_MODEL
              api_base: $$CLASSIFIER_API_BASE
              api_key: os.environ/CLASSIFIER_API_KEY
        EOF
        fi
        exec litellm --config /tmp/litellm-config.yaml --host 0.0.0.0 --port 4000
```

- [ ] **Step 4: Validate and recreate**

Run: `docker compose config -q` → silent.
Run: `docker compose up -d litellm`, then wait for healthy (up to ~2 min):
`for i in $(seq 1 40); do [ "$(docker inspect -f {{.State.Health.Status}} litellm)" = healthy ] && break; sleep 5; done`
Expected: healthy. This is the **disabled-state test** (Review Focus #2/#3): with no `CLASSIFIER_*` in `.env`, `docker exec litellm md5sum /app/config.yaml /tmp/litellm-config.yaml` → both hashes identical, and `curl -s http://127.0.0.1:4000/litellm/health/readiness` → `{"status":"healthy","db":"connected"}`.

- [ ] **Step 5: Half-configured test** (Review Focus #1)

Run: `CLASSIFIER_MODEL=test-model CLASSIFIER_API_BASE= docker compose up -d litellm`
Expected: the container exits. `docker logs litellm 2>&1 | tail -2` contains `CLASSIFIER_MODEL is set but CLASSIFIER_API_BASE is empty`; `docker compose ps litellm` shows exited.
Restore: `docker compose up -d litellm` → healthy again (env back to empty from `.env`).

- [ ] **Step 6: Add the optional block to `.env.example`** (end of file, exact):

```
# --- Claude Code auto-mode classifier (optional) ---
# Serves one model through LiteLLM for Claude Code's auto-mode classifier
# (CLAUDE_CODE_AUTO_MODE_MODEL in the Claude Code settings). Uncomment all three
# together; an empty CLASSIFIER_MODEL leaves LiteLLM untouched. host.docker.internal
# reaches the host's loopback on Docker Desktop; on Linux the endpoint must bind a
# non-loopback address to be reachable from the litellm container.
# CLASSIFIER_MODEL=Qwen4-35B-A3B-oQ8e-mtp
# CLASSIFIER_API_BASE=http://host.docker.internal:2026/v1
# CLASSIFIER_API_KEY=
```

- [ ] **Step 7: Enable on this machine and verify end-to-end**

Find the oMLX API key WITHOUT printing it: first list the JSON key names only
(`python3 -c "import json; print(list(json.load(open('$HOME/.omlx/settings.json')).keys()))"`),
then in one shell pipeline extract the key value and append the three lines to
`.env` (`printf` into `>> .env`, key passed through a variable — it must never
appear in output):

```
CLASSIFIER_MODEL=Qwen4-35B-A3B-oQ8e-mtp
CLASSIFIER_API_BASE=http://host.docker.internal:2026/v1
CLASSIFIER_API_KEY=<extracted>
```

Run: `docker compose up -d litellm`; wait healthy; then:

```sh
. ./.env
curl -s -m 10 -H "Authorization: Bearer $LITELLM_MASTER_KEY" http://127.0.0.1:4000/litellm/v1/models | grep -c Qwen4-35B-A3B-oQ8e-mtp   # 1
curl -s -m 90 -X POST http://127.0.0.1:4000/litellm/v1/messages -H "x-api-key: $LITELLM_MASTER_KEY" -H "anthropic-version: 2023-06-01" \
  -H 'Content-Type: application/json' \
  -d '{"model":"Qwen4-35B-A3B-oQ8e-mtp","max_tokens":64,"messages":[{"role":"user","content":"Reply with exactly: ok"}]}'   # JSON response, not an error object
```

Notes: the model is a reasoning model — `content` may be empty at small `max_tokens`; a 200 JSON response with a `stop_reason` counts as pass (the README already warns about this). oMLX is under load from the live session; if the completion times out once, retry once, then report.

- [ ] **Step 8: Key-leak checks** (Review Focus #4)

```sh
docker exec litellm grep "api_key" /tmp/litellm-config.yaml   # must print os.environ/CLASSIFIER_API_KEY, never the key value
git grep -n "CLASSIFIER_API_KEY" -- . ':!docs'                # expect ONLY: .env.example's valueless comment line and compose.yaml's ${CLASSIFIER_API_KEY:-} reference — inspect the output, no value anywhere
key=$(grep '^CLASSIFIER_API_KEY=' .env | cut -d= -f2); [ -n "$key" ] && { docker logs litellm 2>&1 | grep -qF "$key" && echo "LEAK" || echo "no leak in logs"; }
```

(The last line greps for the key without printing it; it must say `no leak in logs`.)

- [ ] **Step 9: Sanity + commit**

Run: `cargo test` → green (no Rust changed).
Leave the local `.env` enabled (that is this machine's test state, per the spec).

```bash
git add compose.yaml .env.example
git commit -m "Seed an optional LiteLLM classifier model for Claude Code auto mode"
```

---

### Task 2: README — Claude Code section + conciseness pass

**Files:**
- Modify: `README.md` (add the section below; tighten prose throughout)

**Interfaces:**
- Consumes: Task 1's env contract — the README names `CLASSIFIER_MODEL` / `CLASSIFIER_API_BASE` / `CLASSIFIER_API_KEY` and states that the served model name (equal to `CLASSIFIER_MODEL`) is what goes into `CLAUDE_CODE_AUTO_MODE_MODEL`.
- Produces: nothing downstream.

- [ ] **Step 1: Add the "Claude Code (optional)" section** after the Hermes section, exact content (this is the copy the spec pins):

```markdown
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
```

- [ ] **Step 2: Conciseness pass over the rest of the README.** Rules:
  - Target ≤ 150 lines total (`wc -l`); today it is ~175.
  - Keep every section and every load-bearing fact: the diagram, the box table, requirements (incl. Docker Desktop host-networking note), quick start, adding models (incl. the non-loopback caveat), Hermes, Strata opt-in, publishing + `PUBLISH_PORT`, configuration + restart rules + salt-key warning, LiteLLM UI accounts toggle flow, upgrading-from-morgoth (all five steps incl. freeing :9119 and the new env values), security notes, development commands, license.
  - Merge "Publishing" into "Quick start" or "Configuration" (it is two commands + one note).
  - Cut connective prose and repeated caveats (each stated once, at its first occurrence); keep every code block and table cell value verbatim.
  - The word "morgoth" stays confined to the upgrade section.

- [ ] **Step 3: Verify**

```sh
wc -l README.md                                                        # ≤ 150
grep -c "Claude Code" README.md                                        # ≥ 1
grep -n "CLASSIFIER_MODEL" README.md                                   # the section names it
grep -n "enable-linger\|Upgrading from morgoth\|disable_env_credential_login\|:9119" README.md   # load-bearing facts survived
grep -rni morgoth README.md | grep -vc -i "upgrad"                    # morgoth only in the upgrade section (count of non-upgrade lines = 0)
```

- [ ] **Step 4: Commit**

```bash
git add README.md
git commit -m "Document the Claude Code classifier option; tighten the README"
```