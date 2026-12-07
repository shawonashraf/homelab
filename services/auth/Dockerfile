# syntax=docker/dockerfile:1
#
# Multi-stage build for the homelab auth service (login page + forward-auth).
# Build context is the repo root so the cargo workspace is available:
#   docker build -f services/auth/Dockerfile .

# ---- build stage ----
FROM rust:1-slim-bookworm AS builder
WORKDIR /build

# Dependency-cache layer: copy the manifests and build with stub sources first, so
# editing service code does not recompile the ~100 dependency crates every time.
COPY Cargo.toml Cargo.lock ./
COPY services/auth/Cargo.toml services/auth/Cargo.toml
COPY services/admin/Cargo.toml services/admin/Cargo.toml
COPY services/snapshot/Cargo.toml services/snapshot/Cargo.toml
RUN mkdir -p services/auth/src services/admin/src services/snapshot/src \
    && echo 'fn main() {}' > services/auth/src/main.rs \
    && echo 'fn main() {}' > services/admin/src/main.rs \
    && echo 'fn main() {}' > services/snapshot/src/main.rs \
    && cargo build --release -p homelab-auth

# Real sources; the touch forces homelab-auth to rebuild against the cached deps.
COPY services/auth/src services/auth/src
RUN touch services/auth/src/main.rs \
    && cargo build --release -p homelab-auth

# ---- runtime stage ----
FROM debian:bookworm-slim
RUN useradd --system --uid 10001 app
USER app
COPY --from=builder /build/target/release/homelab-auth /usr/local/bin/homelab-auth
EXPOSE 2024
ENTRYPOINT ["/usr/local/bin/homelab-auth"]