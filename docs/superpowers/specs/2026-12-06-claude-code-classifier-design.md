# Claude Code auto-mode classifier design

Date: 2026-12-06
Status: approved in conversation (short design, user said "yes").

## Intent

Let Claude Code run against this stack with a local model as its auto-mode
(safeguards) classifier, configured through `.env`, documented as optional, and
the README tightened up at the same time.

## Verified facts (2026-12-06)

- **There is no LiteLLM classifier flag.** The running LiteLLM 1.110.4 package
  contains zero matches for classifier/safeguard/Claude-Code config keys; the
  claimed ">= 1.107.0 flag" could not be verified. LiteLLM's only role is to
  *serve* the model.
- **The classifier is chosen client-side**: `CLAUDE_CODE_AUTO_MODE_MODEL`
  (Claude Code v2.1.302+) holds a full model ID; classifier requests follow
  `ANTHROPIC_BASE_URL`. If the proxy cannot serve the model, auto mode denies
  every checked action (fail closed). Source: code.claude.com/docs/en/permission-modes.
- LiteLLM serves the Anthropic API: `POST /litellm/v1/messages` answered with an
  `anthropic_messages` handler error (route exists), so Claude Code can use
  `ANTHROPIC_BASE_URL=http://localhost:4000/litellm`.
- Local oMLX: live on this Mac at `127.0.0.1:2026`; model ID exactly
  `Qwen4-35B-A3B-oQ8e-mtp`; the template's API key `omlx` is rejected — the real
  key is in `~/.omlx/settings.json`. From the litellm container, oMLX is
  reachable as `host.docker.internal:2026` on Docker Desktop; on Linux the
  existing non-loopback-bind caveat applies.

## Decisions (user-approved)

1. **Env knobs** (optional): `CLASSIFIER_MODEL`, `CLASSIFIER_API_BASE`,
   `CLASSIFIER_API_KEY`.
2. **`.env.example` ships the block commented**, with the exact test defaults
   (`Qwen4-35B-A3B-oQ8e-mtp`, `http://host.docker.internal:2026/v1`); the local
   `.env` on this machine gets it uncommented for testing. "Optional" means a
   fresh install is unaffected until the user uncomments. This relaxes the old
   anti-goal (".env.example references no model names/ports") for this one
   commented example block — user decision.
3. **Seeding mechanism**: wrap the litellm container command (the proven hermes
   pattern). At startup it copies the bind-mounted `config.yaml` to a writable
   path and appends one `model_list` entry (`model_name: $CLASSIFIER_MODEL`,
   `model: openai/$CLASSIFIER_MODEL`, `api_base: $CLASSIFIER_API_BASE`,
   `api_key: os.environ/CLASSIFIER_API_KEY`) only when `CLASSIFIER_MODEL` is
   non-empty; `CLASSIFIER_MODEL` set with an empty `CLASSIFIER_API_BASE` exits
   with an error (no half-configured start). Empty `CLASSIFIER_MODEL` = today's
   behavior exactly. No repo file hardcodes a model or endpoint.
4. **README**: new short optional "Claude Code" section (base URL, auth token,
   `CLAUDE_CODE_AUTO_MODE_MODEL`, fail-closed + version notes, debug-log
   verification) **plus a conciseness pass over the whole file** — same facts,
   tighter prose.
5. Naming: `model_name` equals the upstream model ID (one name for both the
   classifier setting and API clients). Adding the same model twice (UI + env)
   is the user's problem; noted in the README line.

## Out of scope

- Changing how this machine's Claude Code session connects (it currently points
  at oMLX directly; that keeps working — the litellm path is an option).
- Claude Code settings changes in the user's `~/.claude` (README documents them).
- Classifier quality/prompting; server-side review (`CLAUDE_CODE_AUTO_MODE_SERVER`).

## Testing

- `docker compose config -q` silent.
- Uncommented local `.env` (key read from `~/.omlx/settings.json` without
  printing): `docker compose up -d litellm`, wait healthy,
  `GET /litellm/v1/models` shows `Qwen4-35B-A3B-oQ8e-mtp`; a tiny
  `POST /litellm/v1/messages` completion returns.
- Disabled state: `CLASSIFIER_MODEL` empty → litellm healthy, model absent
  (already the current running state; re-verify after the wrapper lands).
- Half-configured state: `CLASSIFIER_MODEL` set, `CLASSIFIER_API_BASE` empty →
  container exits with the error message, litellm does not start broken.
- `cargo test` unaffected (no Rust changes).