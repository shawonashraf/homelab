# Honcho memory migration: replace ByteRover in homelab

Date: 2026-12-08
Status: draft, pending builder check and user approval

## Intent

The homelab hermes agent uses ByteRover for memory (the `byterover` compose
service plus its model-sync watcher). ByteRover is considered outdated. Migrate
hermes to [Honcho](https://github.com/plastic-labs/honcho) memory following the
official hermes guide
(`website/docs/user-guide/features/honcho.md` in the hermes-agent repo), migrate
the existing ByteRover memories into Honcho, remove the ByteRover service from
the stack, and update the docs. The user owns the PR: open one when done.

## Decisions already made (user)

- **Self-hosted Honcho**, added as compose services in this repo (not Honcho
  cloud).
- **Fully local models.** Honcho's generation and embedding calls both go
  through the existing LiteLLM (`http://litellm:4000/litellm/v1`, key =
  `LITELLM_MASTER_KEY`). No external API keys.
- **Embedding model: `Qwen3-Embedding-0.6B`**, already added to LiteLLM and
  verified: returns 1024-dimensional vectors through
  `POST /litellm/v1/embeddings`.
- **The local chat model does tool calling** (user confirmation, 2026-12-08).
  Honcho's deriver/dialectic/summary/dream features require tool calling plus
  OpenAI-style JSON structured output; a smoke test during implementation
  verifies this before the memory migration runs.
- **Generation model: `HONCHO_MODEL` pinned to the same model hermes chats
  with** (`Qwen4-35B-A3B-oQ8e-mtp` in this deployment), set in `.env`. No
  watcher follows hermes `/model` switches — the user's reasoning (2026-12-08):
  sharing one chat model saves resources because oMLX never has to load a
  second one. If hermes switches models later, honcho keeps `HONCHO_MODEL`
  until the user changes it.

## Goals

- Hermes runs with `memory.provider: honcho` against a self-hosted Honcho
  server in the same compose project.
- All Honcho model traffic (generation, dialectic, summaries, dreams,
  embeddings) is served by the local stack through LiteLLM.
- The 54 canonical ByteRover memory entries are imported into Honcho as
  conclusions, verified present, and the import is rerunnable.
- The ByteRover service, its image build context, its volume pin, and its
  model-sync watcher are removed from the repo.
- README, CLAUDE.md, AGENTS.md, docs/, `.env.example`, `install.sh`, and
  `setup-env.sh` reflect the new state.
- A PR is opened on the current branch (`migration/brv-honcho`) with the user's
  standing permission.

## Non-goals

- Deleting `./data/byterover/` from disk. It stays as the archive (it is
  gitignored); the user decommissions it manually if desired.
- Importing ByteRover's derived summaries (`_index.md`, `context.md`) or the
  `.abstract.md` / `.overview.md` condensation variants. They are duplicates of
  the canonical entries by construction; importing them would pollute Honcho's
  semantic search with near-identical conclusions.
- Honcho's MCP server, web dashboard, or a caddy route to Honcho. The hermes
  plugin talks to the Honcho API directly; nothing else needs to reach it.
- Multi-tenant mode, Honcho cloud keys, OAuth, or JWT auth (see Constraints).
- Changing hermes's model-resolution startup logic or the LiteLLM setup.

## Constraints (verified during recon, 2026-12-08)

- **Published image**: `ghcr.io/plastic-labs/honcho` exists on ghcr, multi-arch
  (amd64 + arm64), current upstream version 3.8.0. The hermes honcho plugin
  requires server >= 3.1.0, so `:latest` qualifies; the repo pins nothing else
  by digest, and the house style (`homepage:latest`, `litellm main-stable`)
  accepts floating tags. The image's `docker/entrypoint.sh` runs DB migrations
  (`scripts/provision_db.py`) before starting the API, and the same image runs
  the deriver via `/app/.venv/bin/python -m src.deriver`. No source build or
  submodule is needed.
- **Official topology**: API + deriver + pgvector Postgres. Redis is optional
  (cache is off by default: `CACHE_ENABLED` defaults to false in
  `.env.template`); this design skips Redis and adds it only if the deriver
  turns out to require it. Vector store stays `pgvector` (the default), so no
  LanceDB volume.
- **Auth**: `AUTH_USE_AUTH=false`. With auth off, `require_auth` grants admin
  access to unauthenticated callers (`src/security.py`: `if not
  settings.AUTH.USE_AUTH: return JWTParams(t="", ad=True)`). The Honcho API is
  therefore published on **loopback only** (`127.0.0.1:8000`) and never
  attached to caddy, matching the repo's loopback-only rule. The hermes
  plugin's `apiKey` stays blank for an unauthenticated self-hosted server.
  JWT auth would add secret generation and rotation for no boundary gain,
  because nothing outside the compose network can reach the API anyway.
- **Per-feature model config**: Honcho has no single global model setting. Each
  feature section carries its own `MODEL_CONFIG` with an env prefix:
  `DERIVER_MODEL_CONFIG__*`, `SUMMARY_MODEL_CONFIG__*`,
  `DREAM_DEDUCTION_MODEL_CONFIG__*`, `DREAM_INDUCTION_MODEL_CONFIG__*`,
  `DIALECTIC_LEVELS__<level>__MODEL_CONFIG__*` (levels: minimal, low, medium,
  high, max), and `EMBEDDING_MODEL_CONFIG__*`. All of them need
  `MODEL` + `OVERRIDES__BASE_URL` pointed at LiteLLM, or they default to
  OpenAI's `gpt-5.4-mini` and fail. That is roughly 18 environment variables,
  all interpolating two `.env` values.
- **LLM key**: the openai transport reads its key from `LLM_OPENAI_API_KEY`;
  set it to the LiteLLM master key.
- **Embedding dimensions**: `EMBEDDING_VECTOR_DIMENSIONS=1024` for
  Qwen3-Embedding-0.6B (verified). Honcho's default is 1536 and would reject
  or misalign the vectors otherwise.
- **Hermes plugin install**: `hermes plugins install honcho --yes-deps --enable`
  is non-interactive (flags verified in the running container). Plugins and
  `$HERMES_HOME/honcho.json` live under `/opt/data`, which is the persistent
  `homelab-hermes-data` volume, so install-once semantics work: the startup
  command installs only when the plugin is absent.
- **Honcho config for the plugin**: `$HERMES_HOME/honcho.json` with a
  `hosts.hermes` block: `baseUrl`, `workspace`, `peerName`, `aiPeer`,
  `enabled`. Setup wizard fields; all can be written directly.
- **Migration API**: `POST /workspaces` creates a workspace (409 if it
  exists); `POST /workspaces/{id}/peers` is get-or-create;
  `POST /workspaces/{id}/conclusions` accepts a batch of
  `ConclusionCreate {content (<= 65535 chars), observer_id, observed_id,
  session_id?}`. Peer and workspace names are resolved to ids by these
  endpoints. With auth off, no token is needed.
- **ByteRover memory inventory**: 243 markdown files under
  `data/byterover/tree/.brv/context-tree/`; 54 are canonical leaf entries
  (plain `.md` with a `title:`/`summary:` frontmatter block), the rest are
  `_index.md`/`context.md` summaries or `.abstract.md`/`.overview.md`
  variants. Largest leaf is ~6.8 KB, far under the 64 KB conclusion limit.
- **Repo rules that bind this change**: core files must not reference a
  specific model name, endpoint, or port (model names come from `.env` via
  `HONCHO_MODEL` / `HONCHO_EMBEDDING_MODEL` / `HONCHO_EMBEDDING_DIMENSIONS`);
  volumes stay pinned with explicit `name:` (`homelab-honcho-pgdata` joins the
  existing pins); caddy/homepage stay off `network_mode: host`; no co-author
  trailers in commits; `docker compose config -q` before `up`; commit after
  each tested task; ask before pushing (the user's PR permission covers this
  task's push and PR).

## Approaches considered

1. **Compose services from the published image (chosen).** Add `honcho` (API),
   `honcho-deriver`, and `honcho-db` (pgvector/pgvector:pg15) to the existing
   compose project. Matches how every other component runs here, keeps the
   data on a pinned named volume, and needs no upstream checkout. Trade-off:
   floating `:latest` tag, accepted per house style.
2. **Git submodule + build from source.** Tracks upstream exactly and allows
   patches, but adds a submodule to every clone, a multi-minute build on
   arm64, and upstream churn management for a component the user considers
   replaceable. Rejected.
3. **Honcho cloud.** Rejected by the user: data must stay on the box.

Migration mechanism:

1. **Conclusions import (chosen).** A one-shot Node script (no dependencies,
   matching `byterover/model-sync.mjs`'s existing style) walks the context
   tree, selects the 54 canonical leaf entries, strips frontmatter into a
   `title`/`summary` header, and batch-creates them as conclusions in a
   dedicated `byterover-import` session (observer = the hermes AI peer,
   observed = the user peer). Idempotent via a state file under `data/`
   (gitignored) keyed by path + content hash; reruns skip or update. Trade-off:
   the import bypasses Honcho's deriver, so imported entries are searchable
   conclusions but not yet "reasoned over"; Honcho's own dialectic/dream cycles
   build on top of them over time. That is the faithful mapping — these entries
   are curated certainties, not conversation.
2. **Message import.** Post the memories as user messages in a session and let
   the deriver distill them into representations. Rejected: hours of local-LLM
   derivation for 243 files, lossy re-interpretation of curated content, and
   the ingest API that fits this is experimental.
3. **Keep ByteRover running alongside.** Rejected: the user's stated reason for
   migrating is that ByteRover is outdated; two memory systems would fragment
   recall.

## Design

### Compose: three new services

```yaml
honcho-db:            # pgvector/pgvector:pg15, pinned volume homelab-honcho-pgdata,
                      # POSTGRES_USER/PASSWORD honcho/${HONCHO_DB_PASSWORD},
                      # mounts honcho/init.sql (vector, pg_trgm, btree_gin extensions),
                      # pg_isready healthcheck, no published port
honcho:               # ghcr.io/plastic-labs/honcho:latest,
                      # entrypoint sh docker/entrypoint.sh (runs migrations, then API),
                      # 127.0.0.1:8000:8000 published (loopback only),
                      # DB_CONNECTION_URI, AUTH_USE_AUTH=false, CACHE_ENABLED=false,
                      # LLM_OPENAI_API_KEY=${LITELLM_MASTER_KEY},
                      # ~18 per-feature MODEL_CONFIG vars -> LiteLLM,
                      # EMBEDDING_VECTOR_DIMENSIONS, /health healthcheck,
                      # depends_on honcho-db healthy
honcho-deriver:       # same image, command /app/.venv/bin/python -m src.deriver,
                      # same env, no port, depends_on honcho healthy
```

New `.env` values: `HONCHO_DB_PASSWORD` (openssl rand -hex 16),
`HONCHO_MODEL` (generation model name, e.g. the hermes default),
`HONCHO_EMBEDDING_MODEL=Qwen3-Embedding-0.6B`,
`HONCHO_EMBEDDING_DIMENSIONS=1024`, `HONCHO_PEER_NAME` (the user's peer name in
Honcho, e.g. `shawon`). `setup-env.sh` generates the password and prefills the
rest; `.env.example` documents all of them.

New repo files: `honcho/init.sql` (the three `CREATE EXTENSION` lines, copied
from upstream `database/init.sql`) and `honcho/migrate-byterover.mjs`.

### Compose: hermes changes

- Drop the three ByteRover bind mounts and the `homelab-brv-cli` volume mount;
  delete the `homelab-brv-cli` volume pin.
- Delete the `byterover` service entirely; delete the `byterover/` directory
  (Dockerfile, entrypoint.sh, keepalive.mjs, model-sync.mjs).
- Startup command: after the existing model resolution, install the honcho
  plugin if absent (`hermes plugins list` check, then
  `hermes plugins install honcho --yes-deps --enable`), write
  `/opt/data/honcho.json` from env (baseUrl `http://honcho:8000`, workspace
  `hermes`, peerName `${HONCHO_PEER_NAME}`, aiPeer `hermes`, enabled true), and
  set `memory.provider honcho` (replacing `byterover`).
- `depends_on` gains `honcho: condition: service_healthy` so hermes does not
  start against a dead memory server (hermes fails open on slow Honcho, but a
  clean order avoids the warning noise).

### Migration script (`honcho/migrate-byterover.mjs`)

- Inputs (env or flags, with defaults): `HONCHO_URL` (default
  `http://127.0.0.1:8000`), tree root (default
  `./data/byterover/tree/.brv/context-tree`), workspace `hermes`, user peer
  `${HONCHO_PEER_NAME}`, AI peer `hermes`, state file
  `./data/honcho-migration-state.json`.
- Walk the tree; select `*.md` excluding `_index.md`, `context.md`,
  `*.abstract.md`, `*.overview.md`; parse the YAML-ish frontmatter (`title`,
  `summary`) without a YAML dependency; body follows.
- Ensure workspace, both peers, and the `byterover-import` session exist via
  the API (get-or-create semantics; tolerate 409).
- Build one conclusion per entry: content = `# {title}\n{summary line}\n\n{body}`
  with a trailing provenance line naming the original byterover path; observer =
  AI peer id, observed = user peer id, session = import session id.
- POST in batches (e.g. 10), record path + sha256 in the state file; on rerun,
  skip unchanged paths, re-import changed ones (the API dedupes identical
  conclusions; changed content creates a new conclusion — documented behavior).
- `--dry-run` lists what would import without writing.

### Removals and doc updates

- `install.sh`: stop creating/chowning `data/byterover/*`.
- `README.md`: service table row for byterover becomes honcho (+ db/deriver or
  one row); setup steps gain the `.env` honcho values and the one-time plugin
  install note (automatic on first hermes start).
- `CLAUDE.md` / `AGENTS.md`: replace the ByteRover paragraph with the Honcho
  facts (service topology, per-feature model config pointing at LiteLLM,
  loopback-only API, plugin persistence in the hermes-data volume, migration
  script, `data/byterover` kept as archive). Keep the volume-pin list current
  (drop `homelab-brv-cli`, add `homelab-honcho-pgdata`).
- `docs/hermes.md`: rewrite the Memory section for Honcho; add a `docs/honcho.md`
  (or a Honcho section in `docs/hermes.md` — decided in the plan) covering the
  server, its env knobs, the migration runbook, and troubleshooting.
- `.env.example`, `setup-env.sh`: honcho vars in, `BYTEROVER_MODEL` out.
- `docs/upgrading.md`, `docs/snapshot.md`: check for byterover/volume mentions
  and update (snapshot picks up the new pinned volume automatically since it
  operates on `homelab-*` volumes).

## Implementation order (for the plan)

1. Compose: honcho-db + honcho + honcho-deriver + init.sql + `.env`/example
   additions; `docker compose config -q`; up the three; `/health` green.
2. Smoke test the local model through Honcho: create a workspace/peer/session,
   post a test message, watch the deriver produce a representation (this is the
   tool-calling/structured-output verification gate). If the local model fails
   structured output, adjust `DERIVER_MODEL_CONFIG__STRUCTURED_OUTPUT_MODE` /
   dialectic levels before going further.
3. Hermes: startup command changes, plugin install, honcho.json, provider
   switch, byterover mounts/volume/service removal; recreate hermes; verify
   `hermes honcho status` (or plugin logs) and a dashboard chat round-trip.
4. Migration script: dry-run against the real tree, then real run; verify
   conclusion count (54) and a semantic search hit via the API.
5. Docs sweep + removal leftovers (`byterover/` dir, install.sh,
   `.env.example`, setup-env.sh); `cargo test` (untouched, but cheap); commit
   per task; push + PR with user permission.

## Builder-check resolutions (settled by the author, 2026-12-08)

The builder check raised four questions; three are settled here, one (the
generation model choice) goes to the user.

- **`.env.example` and model names (builder Q2).** Settled by existing
  precedent: `.env.example` already carries `# CLASSIFIER_MODEL=Qwen4-35B-A3B-oQ8e-mtp`
  as a commented example, and the CLAUDE.md rule's intent is that no core file
  *depends* on a specific model. Honcho vars follow the same shape: required
  values come from `.env`, `.env.example` shows them as comments/examples, and
  `setup-env.sh` prefills `HONCHO_EMBEDDING_MODEL=Qwen3-Embedding-0.6B` and
  `HONCHO_EMBEDDING_DIMENSIONS=1024` (the user's explicit choice) while leaving
  `HONCHO_MODEL` for the user to fill (see the open question).
- **Plugin-install failure (builder Q3).** Settled: non-fatal, fail open. The
  startup command attempts the install; if it fails (network, catalog outage),
  it logs a warning, leaves `memory.provider` at hermes's built-in default, and
  lets the gateway start — matching honcho's own fail-open startup posture and
  the repo's "hermes still starts" precedent for missing models. The provider
  switch to `honcho` only happens after a successful install. Consequence: a
  box without egress on first start runs without remote memory until the next
  start where the install succeeds; documented in troubleshooting.
- **Smoke-test fallback (builder Q4).** Settled stopping rule: if the local
  model fails tool calling/structured output even after adjusting
  `STRUCTURED_OUTPUT_MODE` and dialectic levels, implementation stops and the
  situation is reported to the user with options (different `HONCHO_MODEL`,
  degraded search-only mode, or external provider). No silent degraded mode,
  no silent model substitution.
- **Dialectic levels.** All five levels (minimal..max) point at the same
  `HONCHO_MODEL`; the plugin defaults to `medium` and the levels exist as
  server-side config, so splitting them adds knobs without benefit.
- **Snapshot correction (builder's fix, verified).** `services/snapshot/src/main.rs`
  hardcodes `DEFAULT_VOLUMES` (pgdata, caddy-data, hermes-data, brv-cli); it is
  not automatic. The implementation order gains a task: drop `homelab-brv-cli`,
  add `homelab-honcho-pgdata`, run `cargo test`, and update the volume list in
  `docs/snapshot.md`.

## Resolved open question (user, 2026-12-08)

- **Generation model for Honcho**: pinned in `.env` to the same model hermes
  chats with — `Qwen4-35B-A3B-oQ8e-mtp` — so oMLX loads one chat model, not
  two. No follower/watcher; see "Decisions already made" above.

Nothing in this design is left open.

## Left to the builder

- Exact env-var list and YAML anchor layout for the ~18 model-config vars.
- Whether the deriver needs Redis in practice (add it only if step 2 fails).
- Frontmatter parsing detail (simple line-based parse; no dependency).
- Exact honcho.json writing mechanism in the shell startup command (heredoc vs
  python one-liner — the container has python at /opt/hermes/.venv/bin/python).
- Batching size and retry behavior in the migration script.