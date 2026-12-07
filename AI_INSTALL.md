# AI_INSTALL.md — instructions for a coding agent installing homelab

You are installing the homelab stack (see [README.md](README.md)) on the operator's machine. Follow the steps in
order, verify each one with the command given, and report what you found. Do not skip a verification. Ask the operator
only the questions listed in step 1; decide everything else yourself from what you find on the machine.

Rules:

- Never print secret values in your replies. Say which file they are in.
- If a step fails, stop and report the command, its output, and your best guess at the cause. Do not improvise around it.
- Strata is optional. Do not install, start, or touch anything strata-related unless the operator asked for it in step 1.

## 1. Ask the operator

1. Will this be published to the internet, and how? (Tailscale Funnel is what the Caddyfile assumes; anything that
   terminates TLS and forwards to `127.0.0.1:2023` works.) What hostname?
2. Do you want the strata integration (control page + `strata.service` unit)? If yes: where is strata installed, and
   how is it started today?
3. What should the login page user (`WEB_USER`) be?

## 2. Check the machine

```sh
docker compose version                                                          # need the compose plugin (v2+)
docker info >/dev/null && echo daemon-ok                                         # need a running docker daemon
ss -ltn | awk '{print $4}' | grep -E ':(2023|2024|3000|4000|5432|9119)$'        # must print nothing
```

If a port is taken, find the owner with `ss -ltnp` and tell the operator before changing any port. Port changes must
be made in all of: `compose.yaml` (the published mappings) and `PUBLISH_PORT` in `.env`. `caddy/Caddyfile` binds
`:2023` in-container and only changes if that changes.

Only for the optional strata extras: `systemctl --user is-system-running` (needs a systemd user session) and
`cargo --version` (needs Rust to build the control page).

Nothing needs Docker Desktop's host networking feature: caddy and homepage publish loopback-only ports. If the
containers are up but `127.0.0.1:2023` refuses connections from the host, check the published mapping
(`docker compose ps caddy`), check nothing else holds the port (`ss -ltnp | grep 2023`), then verify inside the
container (`docker exec caddy wget -S -qO /dev/null http://127.0.0.1:2023/auth/login`) and flag it in your report.

## 3. Clone

```sh
git clone <this repo> ~/Projects/homelab && cd ~/Projects/homelab
```

The scripts and the admin unit assume this path (`EnvironmentFile` and `ExecStart` in
[systemd/homelab-admin.service](systemd/homelab-admin.service)). If the repo lives elsewhere, edit the
`%h/Projects/homelab` references there.

## 4. Create `.env`

```sh
cp .env.example .env && chmod 600 .env
```

Or run `./setup-env.sh` instead: it generates a filled-in `.env` in one step (random secrets, usernames
default to `admin` — agree the `WEB_USER` with the operator in step 1 before using it) and refuses to
overwrite an existing `.env`. If you already ran `./install.sh` and it created an empty `.env`, delete
that file first.

Fill every REQUIRED variable. Generate secrets with `openssl rand -hex 32` and passwords with `openssl rand -hex 16`.
Keep `HOMEPAGE_ALLOWED_HOSTS` at its local-only default, or set it to the public hostname from step 1 (entries are
exact `host:port` matches; if `PUBLISH_PORT` changed, use that port). The
`HERMES_DASHBOARD_BASIC_AUTH_*` values are the hermes dashboard login — the dashboard refuses to start without them.
`install.sh` refuses to start when any required value is missing or empty: a deleted line, a CRLF-truncated value, and
`VAR=""` all count as empty, so there is nothing to double-check by hand.

## 5. Install

```sh
./install.sh
```

It runs `docker compose up -d --build` and nothing else — no systemd, no strata, no model servers.

## 6. Verify everything

Run all of these; every line must match the expected result.

```sh
. ./.env
docker compose ps --format '{{.Name}} {{.Status}}'   # caddy, auth, homepage, litellm, litellm-db, hermes all Up;
                                                     # litellm-db, litellm, hermes, homepage healthy
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:2023/            # 302 (to /auth/login)
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:2023/auth/login  # 200
curl -s -o /dev/null -c /tmp/cj -w '%{http_code}\n' -d "username=$WEB_USER&password=$WEB_PASSWORD&rd=/" http://127.0.0.1:2023/auth/login   # 303
curl -s -o /dev/null -b /tmp/cj -w '%{http_code}\n' http://127.0.0.1:2023/          # 200
rm -f /tmp/cj
curl -s http://127.0.0.1:2023/litellm/health/readiness     # {"status":"healthy","db":"connected"}
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:9119/    # 302 (hermes dashboard login gate)
curl -s -H 'Content-Type: application/json' \
  -d '{"provider":"basic","username":"'$HERMES_DASHBOARD_BASIC_AUTH_USERNAME'","password":"'$HERMES_DASHBOARD_BASIC_AUTH_PASSWORD'","next":"/"}' \
  http://127.0.0.1:9119/auth/password-login     # {"ok":true,"next":"/"}
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:2023/strata/    # 302 (login gate fires first); behind the login it is 502 unless strata is running
```

## 7. LiteLLM UI account, then lock the env login

Fresh installs have `disable_env_credential_login: true` in `litellm/config.yaml`, which also blocks signing in with
the master key, so nobody can reach the UI yet. Do this once, and finish it in the same sitting: while the env login
is enabled, anyone with the master key can sign in as a proxy admin, so it must be disabled again as soon as the
operator's own account exists. Do not leave step 2 for later.

1. Comment out that line, `docker compose restart litellm`, wait for `/litellm/health/readiness`.
2. Tell the operator to open `http://localhost:2023/litellm/ui`, sign in with username `admin` and the master key as
   password, and create their own admin user (Internal Users → Invite User, role Proxy Admin, set a password).
3. Uncomment the line, `docker compose restart litellm`. Verify the master-key login is now refused:
   `curl -s -o /dev/null -w '%{http_code}\n' -X POST http://127.0.0.1:4000/litellm/login -d "username=admin&password=$LITELLM_MASTER_KEY"`
   must print `401`.

## 8. Models

The database starts empty. The operator adds endpoints and models in the LiteLLM UI (see
[docs/litellm.md](docs/litellm.md)). If they hand you an endpoint to wire up, add it in the UI or through the LiteLLM
API with the master key, then verify:

```sh
curl -s http://127.0.0.1:4000/litellm/v1/models -H "Authorization: Bearer $LITELLM_MASTER_KEY"
```

## 9. Strata extras (only if the operator asked in step 1)

1. Find how strata runs today (`pgrep -af 'serve/server.py'` or the operator's word). Edit `ExecStart` and
   `WorkingDirectory` in [systemd/strata.service](systemd/strata.service) to match, minus any `--open` flag. Put
   strata's `api_key` into `.env` as `STRATA_API_KEY`.
2. `./install-strata.sh` — builds `homelab-admin`, symlinks both units, enables and starts the control page. It does
   **not** start strata.
3. The operator starts the model server when they want it: `systemctl --user start strata.service` (the first start
   loads weights and takes minutes). Verify the control page:
   `curl -u admin:$ADMIN_TOKEN http://127.0.0.1:2027/status`.
4. To serve strata models through LiteLLM, the operator adds it in the UI like any other endpoint; a host-resident
   strata must bind a non-loopback address for the litellm container to reach it. Say so before they try.
5. If `loginctl show-user "$USER" -p Linger` shows `Linger=no`, the operator runs `loginctl enable-linger $USER`
   (may need sudo) so the user units survive logout. Verify: `Linger=yes`.

## 10. Publish

- Tailscale Funnel: the operator runs `sudo tailscale funnel --bg 2023`, then `tailscale funnel status` must show
  `/ proxy http://127.0.0.1:2023`. Verify from outside the machine if possible:
  `curl -s -o /dev/null -w '%{http_code}\n' https://<host>/` → `302`.
- When publishing, set `HOMEPAGE_ALLOWED_HOSTS` to the public hostname (keep the local entries), then
  `docker compose up -d homepage`.

## 11. Hand-off

Report to the operator, without secret values:

- URLs: the public host, and locally `http://localhost:2023`; the LiteLLM API base `/litellm/v1`; hermes at `/hermes/`.
- Where credentials live: `.env` (login page user/password, master key, admin token, hermes dashboard login).
- How to add models: the LiteLLM UI at `/litellm/ui`; they are stored in the database.
- How to restart things: `docker compose up -d`, or `docker compose restart <svc>` after editing a bind-mounted config;
  the strata control page at `/admin/` if the extras were installed.
- Anything you could not verify, named explicitly.
