# Strata (optional)

Strata is a separate, rolling-development inference server. This repo ships a unit file and a
control page for machines that run it; nothing about it is installed or started by default.

## Install the extras

```sh
./install-strata.sh                    # builds homelab-admin, installs both user units; does NOT start strata
systemctl --user start strata.service  # when you want the model server (weights load: minutes)
```

Requires Rust (`cargo`) and a systemd user session; re-runnable.

- [systemd/strata.service](../systemd/strata.service) assumes `~/Projects/strata` with a `.venv`
  and a `strata-<model>.json` config; edit `ExecStart` to match your install.
- Put strata's `api_key` into `.env` as `STRATA_API_KEY` (used by the control page's status probe).
- Without `loginctl enable-linger <user>`, the user units stop when you log out.

## Control page

`/admin/` behind the main login page, or `http://localhost:2027` directly (user `admin`, password
`ADMIN_TOKEN`). Start / Restart / Stop buttons and a log tail; as an API:

```sh
curl -u admin:$ADMIN_TOKEN http://127.0.0.1:2027/status
# also: POST /start /stop /restart, GET /logs
```

Do not restart the model server just to "check" things — it reloads tens of GB of weights and
takes minutes; `/status` is enough.

## Serving strata models through LiteLLM

Add it in the LiteLLM UI like any other OpenAI-compatible endpoint (see
[litellm.md](litellm.md)). A host-resident strata must bind a non-loopback address for the
litellm container to reach it (strata's own config, set per machine); the `/strata/` chat UI
works through caddy on loopback regardless. On machines without strata the dashboard tiles and
the two routes are inert — expected.
