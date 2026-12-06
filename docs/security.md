# Security notes

- The login page has a one-second delay on failed attempts but no lockout — use a long random
  password. Sessions last 30 days (`AUTH_TTL_SECONDS`); rotating `AUTH_SECRET` logs everyone out.
- Every host-facing port binds loopback only; publish through your TLS terminator, never by
  rebinding services. Services with their own auth (LiteLLM, Hermes) stay outside the login page.