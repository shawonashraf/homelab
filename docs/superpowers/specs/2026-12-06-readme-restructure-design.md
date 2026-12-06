# README restructure design

Date: 2026-12-06
Status: approved in conversation (layout presented in chat, user said "yes"). Docs-only change;
the design below doubles as the plan (single deliverable, no separate plan file).

## Intent

The README should be an easy-to-follow run guide: intro, brief project description, step-by-step
how-to-run with concrete examples, and what to configure. Per-component guidelines move to their
own docs under `docs/`.

## Layout

README.md keeps: intro, diagram, network-layout note, Services table, a numbered "Run it" guide
(clone → configure with a what/each-value table incl. generators → install → sign in → first
LiteLLM login summary → add a model with concrete verify curls → optional add-on links),
publishing one-liner, Day-2 operations (restart rules, logs, salt-key warning), a Docs table,
and Development/license. Target ~120 lines.

Moved to `docs/` (content preserved, lightly retitled; no approved copy rewritten beyond
retitling):

- `docs/litellm.md` — first UI login (toggle flow), adding models/endpoints, API + keys, config-file note
- `docs/hermes.md` — gateway, dashboard login, models via LiteLLM, EXA/LLM_MODEL_NAME, operations incl. the homepage-tile fallback note
- `docs/strata.md` — opt-in install, unit adaptation, control page API, linger, serving through LiteLLM (non-loopback caveat)
- `docs/claude-code.md` — the Claude Code section verbatim (retitled)
- `docs/upgrading.md` — the morgoth migration verbatim
- `docs/security.md` — security notes verbatim

Cross-references updated: `install.sh` echo (README "LiteLLM UI accounts" → docs/litellm.md),
any AI_INSTALL.md / CLAUDE.md references to moved README sections. AI_INSTALL.md and CLAUDE.md
stay at the root.

## Verification

- Every relative markdown link in README + docs resolves to an existing file.
- Load-bearing facts survive somewhere in README+docs: enable-linger, disable_env_credential_login
  toggle, :9119, freeing port 9119 in the upgrade, non-loopback caveat, salt-key warning,
  PUBLISH_PORT/funnel, Docker Desktop host-networking note.
- "morgoth" appears only in migration context (docs/upgrading.md + the README's two upgrade
  mentions).
- `cargo test` and `docker compose config -q` unaffected (no code/compose changes) — run once.

## Out of scope

- AI_INSTALL.md and CLAUDE.md content beyond cross-reference fixes.
- docs/superpowers specs/plans (historical records).