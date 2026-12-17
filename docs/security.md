# Security notes

- The login page has a one-second delay on failed attempts but no lockout — use a long random
  password. Sessions last 30 days (`AUTH_TTL_SECONDS`); rotating `AUTH_SECRET` logs everyone out.
- Caddy is the sole LAN-facing port (`0.0.0.0:${PUBLISH_PORT:-2023}` over plain HTTP); every other
  host-facing port binds loopback only (`127.0.0.1`). Services with their own auth (LiteLLM,
  oMLX admin at `/admin`, Hermes) stay outside the login page; oMLX's `/v1/*` inference API stays
  loopback-only and off Caddy. This setup is intended for a trusted home network — do not
  port-forward `:2023` to the open internet without adding TLS and real rate limiting.
- The dashboard enforces a Host-header allowlist (`HOMEPAGE_ALLOWED_HOSTS`): a request whose
  `Host` is not on the list gets a 400, which blocks DNS-rebinding attempts against your
  dashboard. `localhost:3000` and `127.0.0.1:3000` are always allowed; other entries are exact
  `host:port` matches (lowercase hostnames). The default (`localhost:2023,127.0.0.1:2023`) covers
  access on the host through caddy — adjust the port if you changed `PUBLISH_PORT`, and add your
  machine's LAN IP and/or `<hostname>.local:2023` (keeping the local entries) for other devices on
  your home network. `*` allows any Host and disables the guard.
