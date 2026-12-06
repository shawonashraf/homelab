# LiteLLM

The OpenAI-compatible proxy at the heart of the stack. Its API is `/litellm/v1` everywhere:
through caddy at `https://<your host>/litellm/v1`, or locally at
`http://localhost:4000/litellm/v1` (`SERVER_ROOT_PATH=/litellm` applies on :4000 directly too).
Models, endpoints, virtual keys, logs and spend live in its postgres database
(`STORE_MODEL_IN_DB`), managed in the UI at `/litellm/ui`.

## First UI login (one-time)

`litellm/config.yaml` ships with `disable_env_credential_login: true`, which also blocks signing
in with the master key, so nobody can reach the UI yet. Do it once, in a single pass:

1. Comment that line out in `litellm/config.yaml`, `docker compose restart litellm`, wait for
   `http://localhost:4000/litellm/health/readiness`.
2. Sign in to `/litellm/ui` (username `admin`, password = `LITELLM_MASTER_KEY`) and create your
   own admin user: Internal Users → Invite User, role Proxy Admin, set a password.
3. Uncomment the line, `docker compose restart litellm`, and verify the master-key login is now
   refused:

```sh
curl -s -o /dev/null -w '%{http_code}\n' -X POST http://127.0.0.1:4000/litellm/login \
  -d "username=admin&password=$LITELLM_MASTER_KEY"   # must print 401
```

While env login is enabled, anyone holding the master key can sign in as a proxy admin with a
shared static secret — do not leave step 1 open longer than that one session. From then on only
database accounts can sign in. [AI_INSTALL.md](../AI_INSTALL.md) step 7 runs the same flow for
agent-driven installs.

## Adding models and endpoints

After the first login, in the UI:

- **Cloud providers**: OpenRouter (model `openrouter/<model>` + its key), Anthropic, or anything
  LiteLLM supports — the UI walks you through it.
- **Any OpenAI-compatible server**: provider `openai`, `api_base: http://<host>:<port>/v1`, key.
- **Host-resident servers** (e.g. strata on the same machine): they must bind a **non-loopback**
  address for the litellm container to reach it. On Docker Desktop `host.docker.internal` reaches
  the host's loopback; on Linux the endpoint itself must bind accordingly.

Models are stored in the database: no config file to edit, no restart. Don't add a model twice
(e.g. seeded via the `CLASSIFIER_*` env vars AND the UI — see [claude-code.md](claude-code.md)).

## Using the API

```sh
. ./.env
# list what your key can see
curl -s http://localhost:4000/litellm/v1/models -H "Authorization: Bearer $LITELLM_MASTER_KEY"

# chat completion
curl -s http://localhost:4000/litellm/v1/chat/completions \
  -H "Authorization: Bearer $LITELLM_MASTER_KEY" -H 'Content-Type: application/json' \
  -d '{"model":"<model from the UI>","messages":[{"role":"user","content":"hi"}]}'
```

Keys: `LITELLM_MASTER_KEY` (admin; also what hermes uses) or virtual keys created in the UI.
`LITELLM_SALT_KEY` encrypts provider keys stored in the database — never change it after first
start.

## Config file

`litellm/config.yaml` is bootstrap-only (master key, database URL, the two login settings); a
`model_list` stays out of the repo by design. After editing it: `docker compose restart litellm`
(bind mounts aren't noticed by `up -d`).
