# Byterover memory manager: migration into homelab

Date: 2026-12-07
Status: approved design, pending implementation

## Intent

The homelab hermes service has no memory manager. The user ran Hermes + ByteRover
memory in a separate project (`~/Projects/hermes-docker`) from late November to
early December 2026 and accumulated real memory data there. Migrate that setup
and its data into homelab so memory keeps working and nothing is lost.

Two defects to fix along the way (both confirmed during recon):

1. **Model drift.** In the old project, byterover resolved its model
   independently (env pin → first LiteLLM model) and never looked at what hermes
   used. Evidence: old byterover config pinned `omlx/Inkling-2-Mini-oQ4e-mtp` at
   the old LiteLLM URL while hermes ran `omlx/Qwen4-35B-A3B-oQ8e-mtp`. The
   byterover requirement is: **adhere to the model hermes uses at a given time**
   (user's words), resolved against what LiteLLM actually exposes.
2. **Hardcoded values.** The old byterover config carries the old LiteLLM URL
   (`http://litellm:4000/v1`); homelab LiteLLM runs with `SERVER_ROOT_PATH=/litellm`
   (`http://litellm:4000/litellm/v1`). Provider connections must be (re)created
   from homelab values on every start, not inherited.

Related: homelab hermes currently sits on `model.default: anthropic/claude-opus-4.6`
(the image's seed default — `LLM_MODEL_NAME` is unset and no `/model` switch has
happened). It is not a model LiteLLM serves. The old project's hermes startup
resolver kept `model.default` in sync with LiteLLM's model list; homelab's does
not. Porting it is in scope so both services reference the same LiteLLM model
(user decision, 2026-12-07).

## Goals

- Hermes and byterover use the same model from LiteLLM; byterover follows hermes's
  active model at runtime (including `/model` switches in the dashboard).
- Old byterover memory data migrated intact; old project left untouched.
- Fit homelab conventions: pinned volume names, no secrets in repo, loopback-only
  exposure, docs updated.

## Non-goals

- Migrating old hermes core state (sessions, MEMORY.md/USER.md, SOUL.md). The old
  hermes built-in memories are stale environment notes; homelab hermes runs its own
  fresh state. The old project stays on disk for the user to decommission manually.
- Migrating the old LiteLLM database (homelab LiteLLM is already configured).
- Changing BRV_VERSION (stays 3.16.1) or hermes image versions.

## Constraints

- brv's CLI finds its daemon via a 127.0.0.1 port (from `daemon.json`) plus a PID
  liveness check, so the byterover container must share hermes's network **and** PID
  namespaces (`network_mode: service:hermes`, `pid: service:hermes`) — the old
  project's topology, kept as-is.
- `brv providers connect` talks to the running daemon over RPC and applies live;
  `--model` sets the active model. `brv model switch` also exists. Verified by
  inspecting the CLI dist (daemon-aware connector, `withDaemonRetry`).
- Mount paths must match between hermes and byterover containers: tree at
  `/opt/data/byterover`, brv global dirs under `/opt/data/home` (hermes runs brv
  with `HOME=/opt/data/home`), CLI at `/opt/data/.brv-cli`. The migrated
  `registry.json`/`.brv/config.json` reference `/opt/data/byterover` — same paths
  keep them valid.
- Heredoc/python in compose commands must keep using `$$` escaping (compose
  interpolation), as the existing services do.
- Keep the repo dependency-light: the watcher is plain node (already in the image)
  with a line-based parser for one config value — no YAML library.

## Approaches considered

**How byterover learns hermes's active model:**

- (a) **Read-only mount of `homelab-hermes-data` + polling watcher** (chosen).
  Hermes persists `/model` switches into `config.yaml`
  (`model.persist_switch_by_default: true`), so the file is the single source of
  truth and captures runtime switches with no hermes-side changes. Watcher polls
  every 30 s, re-resolves, re-connects on change.
- (b) Hermes pushes the model to a shared file at startup only — rejected: misses
  runtime `/model` switches, which the user explicitly wants covered.
- (c) Query the hermes dashboard API — rejected: unknown surface, basic-auth
  coupling, and the volume read needs no hermes internals at all.

**Data placement:** host bind `./data/byterover/` (gitignored), as in the old
project — proven to work with brv's uid 10000 on Docker Desktop, keeps memory
visible/backupable on the host. A named volume was rejected: nothing about brv
requires one (unlike hermes's home, which refuses bind-mounted homes), and host
binds match the old project's "copy these folders to move" model. The CLI volume
gets a pinned name (`homelab-brv-cli`) per homelab convention.

**Hermes model resolution:** port the old project's startup resolver (chosen) over
a litellm-side default (LiteLLM cannot know hermes's persisted choice) or a
pure-fallback byterover-only fix (rejected by the user's "both should refer to the
same model" decision).

## Design

### Data migration (one-shot, from the old project)

- `data/byterover/tree/` ← old `tree/` (648K, 144 files: context tree, dream log,
  dream state). Drop `.brv/dream.lock` (stale lock file).
- `data/byterover/data/` ← old `data/projects/` (9.6M blob store), `registry.json`,
  `settings.json`.
- Not migrated (regenerated or stale runtime state): `logs/`, `.provider-keys`,
  `provider-credentials` (encrypted against the old daemon's key material),
  `daemon.json` (old pid/port), `heartbeat`, `webui.json`, and `config/`
  (providers.json — recreated by `brv providers connect` with homelab URL/model).
- Add `data/` to `.gitignore`. Old project untouched.

### Compose (`compose.yaml`)

- New volume `homelab-brv-cli` (pinned name).
- New `byterover` service: build `./byterover`, `network_mode: service:hermes`,
  `pid: service:hermes`, `depends_on: hermes` (service_started, restart: true).
  Env: `LLM_BASE_URL=http://litellm:4000/litellm/v1`, `LITELLM_MASTER_KEY`,
  optional `BYTEROVER_MODEL` pin, `HOME=/opt/data/home`, `NO_UPDATE_NOTIFIER=1`.
  Volumes: `homelab-brv-cli:/opt/brv`; the three byterover data dirs at the old
  paths; `homelab-hermes-data` read-only (watcher reads hermes's `config.yaml`);
  tmpfs `/run/brv-ready` healthcheck marker, as before.
- `hermes` service: add the four brv-related mounts (`homelab-brv-cli` ro at
  `/opt/data/.brv-cli`, tree, data, config dirs); add
  `hermes config set memory.provider byterover`; replace the model-default line
  with the ported resolver (below).

### Hermes startup resolver (port of the old project's, adapted to homelab env)

1. `LLM_MODEL_NAME` set → `model.default` = it.
2. Else read persisted `model.default`; fetch `$LLM_BASE_URL/models` with
   `$LITELLM_MASTER_KEY`; if persisted value is exposed (exact or `/<suffix>`
   match) → keep; elif models exist → suffix match else first; else leave unset
   (hermes starts; model chosen after models are added — current documented
   behaviour).

### Byterover entrypoint (ported + watcher)

Same skeleton as the old entrypoint: rebuild `/opt/brv` from the image (CLI for
hermes), disable brv auto-update, start daemon, keepalive, wait for ready. Then:

- Resolve the desired model: `BYTEROVER_MODEL` pin → hermes's `model.default`
  (line-parsed from the ro-mounted `config.yaml`, scoped to the `model:` block) →
  first LiteLLM model; validate against LiteLLM's `/models` (exact or suffix);
  if LiteLLM exposes nothing yet, skip connecting and let the watcher retry.
- `brv providers connect openai-compatible --base-url "$LLM_BASE_URL"
  --api-key "$LITELLM_MASTER_KEY" --model "$MODEL"` — single code path, re-run
  whenever the resolved model changes (connect applies live to the running daemon).
- Watcher loop (every 30 s): re-resolve; on change, re-run connect. Logs each
  transition. Touches `/run/brv-ready/configured` after the first resolution
  attempt (healthy even with zero LiteLLM models, as before; the watcher keeps
  trying).

### Docs and env

- `.env.example`: add optional `BYTEROVER_MODEL` (pin; defaults to following
  hermes); note under `LLM_MODEL_NAME` that byterover follows hermes's model.
- `docs/hermes.md`: Memory section — provider, model-following behaviour, data
  location, ops notes.
- `CLAUDE.md` + `AGENTS.md` (mirrors): add the non-obvious facts (shared
  netns/pidns topology, `data/` bind mounts gitignored, `homelab-brv-cli` pin,
  model-following mechanism).

### Verification

- `docker compose config -q`; data copy integrity (file counts, sizes).
- `docker compose up -d --build`; byterover + hermes healthy.
- `providers.json`: baseUrl ends `/litellm/v1`, activeModel = the LiteLLM model.
- Hermes config: `model.default` = LiteLLM model, `memory.provider = byterover`.
- `docker exec hermes` can run the brv CLI and reach the daemon.
- Runtime follow: simulate a `/model` switch (set `model.default` to a second
  temporary LiteLLM model), confirm byterover reconnects within ~30 s, revert.

## Left to the builder

- Exact watcher polling interval (30 s assumed), log wording, and the config.yaml
  line parser's regex details.
- Whether the resolver's suffix-match branch is kept verbatim from the old project
  (kept in this design; homelab currently has no prefixed model names, but it is
  harmless and future-proofs wildcard routes).