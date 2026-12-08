# Honcho memory (self-hosted)

[Honcho](https://github.com/plastic-labs/honcho) is the memory backend for the
hermes agent. It stores every conversation message server-side, derives a running
model of the user in the background (the "deriver"), and injects that model into
each turn so the agent remembers across sessions. The hermes side is the official
honcho plugin; the server side runs self-hosted in this compose project, and every
model call it makes is served by the local LiteLLM — no external API keys.

## Services

| Service | Image | Role |
| --- | --- | --- |
| `honcho` | `ghcr.io/plastic-labs/honcho:latest` | The API. Its entrypoint runs the database migrations, aligns the pgvector column dimensions with `EMBEDDING_VECTOR_DIMENSIONS` (`scripts/configure_embeddings.py`), then starts the server. Published loopback-only on `127.0.0.1:8000` for the migration script and troubleshooting. |
| `honcho-deriver` | same image | The background worker that turns messages into observations, representations, summaries, and dreams. No published port. |
| `honcho-db` | `pgvector/pgvector:pg15` | The database, on the pinned `homelab-honcho-pgdata` volume. Not published; only compose services reach it. |

Redis is deliberately absent: honcho's cache is off by default (`CACHE_ENABLED=false`
in the shared env block) and the deriver queues through Postgres, so the stack needs
no extra broker.

The API runs with `AUTH_USE_AUTH=false`. That is safe here because the only published
port is loopback and there is no caddy route to honcho; nothing outside the compose
network can reach it. Do not publish the API beyond loopback or add it to caddy
without turning authentication on first.

## Models

Honcho has no single model setting: every feature carries its own `MODEL_CONFIG`
(deriver, summaries, dream deduction/induction, five dialectic reasoning levels,
embeddings). The shared `x-honcho-env` block in `compose.yaml` points all of them at
LiteLLM (`http://litellm:4000/litellm/v1`, key = `LITELLM_MASTER_KEY`), so the
settings that matter live in `.env`:

| Variable | What it is |
| --- | --- |
| `HONCHO_MODEL` | the generation model for every honcho feature; a LiteLLM chat model with tool calling. Pinned to the model hermes chats with, so oMLX loads one chat model, not two. There is no watcher following hermes `/model` switches — change it here and recreate the honcho services if hermes's model changes. |
| `HONCHO_EMBEDDING_MODEL` | the embedding model for semantic search (e.g. `Qwen3-Embedding-0.6B`). |
| `HONCHO_EMBEDDING_DIMENSIONS` | that model's vector dimensions (1024 for Qwen3-Embedding-0.6B; honcho's default is 1536). |
| `HONCHO_DB_PASSWORD` | the `honcho-db` database password. |
| `HONCHO_PEER_NAME` | your peer name in honcho — how hermes files memories about you. |

After changing any of them: `docker compose up -d` (the env block is interpolated at
container creation).

## Hermes plugin

The hermes startup command installs the honcho plugin from the catalog once
(`hermes plugins install honcho --yes-deps --enable`); the plugin and its config live
in the `homelab-hermes-data` volume, so later starts skip the install. It then writes
`/opt/data/honcho.json`:

```json
{
  "hosts": {
    "hermes": {
      "baseUrl": "http://honcho:8000",
      "workspace": "hermes",
      "peerName": "<HONCHO_PEER_NAME from .env>",
      "aiPeer": "hermes",
      "enabled": true
    }
  }
}
```

and sets `memory.provider honcho`. There is no `apiKey`: the server runs unauthenticated
on the internal network. If the plugin install fails (for example, no egress on first
start), the startup command logs a warning, runs `hermes memory off`, and hermes starts
on its built-in file-based memory instead of crash-looping. The provider switches to
honcho on the next start once the install succeeds.

Verify the wiring:

```bash
docker exec hermes hermes honcho status     # connection, workspace, peers
docker exec hermes hermes memory status     # Provider: honcho, Plugin: installed
```

## Migrating memories from ByteRover

The stack previously used ByteRover; `honcho/migrate-byterover.mjs` is the one-shot
importer that moved its memories into honcho. It walks the canonical ByteRover memory
entries (the plain `.md` leaves under `data/byterover/tree/.brv/context-tree/`; the
`_index.md`, `context.md`, `.abstract.md`, and `.overview.md` derivatives are skipped
as duplicates), and creates each one as a honcho conclusion in a dedicated
`byterover-import` session, observed by your peer and made by the `hermes` peer.

The script is rerunnable: a state file (`data/honcho-migration-state.json`, gitignored)
records each entry's path and content hash, so unchanged entries are skipped and
changed ones are imported again as new conclusions. If you restore
`homelab-honcho-pgdata` from a snapshot older than your last import, delete
`data/honcho-migration-state.json` before rerunning the script, or the importer will
skip entries the restored database no longer contains. To run it (the honcho API must
be up, and `HONCHO_PEER_NAME` must be set in `.env`):

```bash
node honcho/migrate-byterover.mjs --dry-run   # list what would import; writes nothing
node honcho/migrate-byterover.mjs             # import
```

The old `./data/byterover/` tree stays on disk as an archive; nothing in the running
stack reads it anymore.

## Troubleshooting

- **Hermes has no memory after a start.** Check `docker compose logs hermes` for the
  plugin-install warning. The usual cause is no egress from the container on first
  start; hermes keeps running on built-in memory, and the plugin installs on a later
  start once the network is available.
- **The deriver seems idle.** `docker compose logs -f honcho-deriver` shows queue
  processing. Message-derived work batches until a work unit reaches ~512 tokens (or
  ~30 minutes of age); directly created conclusions are indexed immediately.
- **Embedding errors or a startup validation failure about dimensions.** The
  `documents.embedding` column must match `EMBEDDING_VECTOR_DIMENSIONS`. The honcho
  entrypoint realigns it on every start via `configure_embeddings.py`; if you changed
  the embedding model, set the new model's dimensions in `.env` and
  `docker compose up -d honcho honcho-deriver`.
- **Semantic search returns nothing.** Conclusion search needs the peer pair:
  `POST /v3/workspaces/hermes/conclusions/query` with
  `{"query": "...", "filters": {"observer": "hermes", "observed": "<your peer name>"}}`.
  The message-search endpoint only covers conversation messages.
- **Database snapshots.** `homelab-snapshot` covers `homelab-honcho-pgdata` by
  default; see [snapshot.md](snapshot.md).