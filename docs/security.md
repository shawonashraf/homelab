# Security notes

- The login page has a one-second delay on failed attempts but no lockout — use a long random
  password. Sessions last 30 days (`AUTH_TTL_SECONDS`); rotating `AUTH_SECRET` logs everyone out.
- Every host-facing port binds loopback only; publish through your TLS terminator, never by
  rebinding services. Services with their own auth (LiteLLM, oMLX admin at `/admin`, Hermes) stay
  outside the login page; oMLX's `/v1/*` inference API stays loopback-only and off Caddy.
- The dashboard enforces a Host-header allowlist (`HOMEPAGE_ALLOWED_HOSTS`): a request whose
  `Host` is not on the list gets a 400, which blocks DNS-rebinding attempts against your local
  dashboard. `localhost:3000` and `127.0.0.1:3000` are always allowed; other entries are exact
  `host:port` matches. The default (`localhost:2023,127.0.0.1:2023`) covers local access through
  caddy — adjust the port if you changed `PUBLISH_PORT`, and add your public hostname (keeping
  the local entries) when you publish. `*` allows any Host and disables the guard.
