# Claude Code

Claude Code can run against this stack: LiteLLM serves the Anthropic Messages API at
`/litellm/v1/messages` (streaming and tool use included — see [litellm.md](litellm.md)), so any
model you add in the LiteLLM UI can be Claude Code's main model, and a local model can also be
its auto-mode classifier (needs Claude Code v2.1.302+). Point it at LiteLLM:

```sh
# shell env or ~/.claude/settings.json "env":
export ANTHROPIC_BASE_URL=http://localhost:4000/litellm
export ANTHROPIC_AUTH_TOKEN="$LITELLM_MASTER_KEY"          # or a virtual key
export ANTHROPIC_DEFAULT_SONNET_MODEL=<a model you added in the UI>
export CLAUDE_CODE_AUTO_MODE_MODEL=<classifier model>      # = CLASSIFIER_MODEL from .env
```

Seed the classifier by setting `CLASSIFIER_MODEL`, `CLASSIFIER_API_BASE` and
`CLASSIFIER_API_KEY` in `.env` (example values are in `.env.example` — supply your own
key), then `docker compose up -d litellm`. The entrypoint serves that model through
LiteLLM (bare model name + `custom_llm_provider: openai` — routes identically to the
`openai/<name>` prefix) and injects it as `general_settings.safeguards_classifier_model`,
so LiteLLM classifies auto-mode `dangerous_tool_use` safeguard requests server-side
with that model (LiteLLM ≥ 1.110.4); the inference endpoint itself needs no classifier
protocol. If LiteLLM cannot serve the model, auto mode denies every checked action —
verify with `claude --permission-mode auto --debug-file cc.log` and a
`classifier_request_started` line naming your model. Don't add the classifier model in
the LiteLLM UI as well; the env seed already serves it, and a second deployment under
the same name makes the router flip between them. On Linux, a host-resident classifier
endpoint must bind non-loopback (see [litellm.md](litellm.md)).
