# storm-codex-server — production image (front-end + server in a single binary/container).
# Multi-stage: Rust front-end build (Trunk → wasm) → Rust server build (release) → slim runtime.
# No DATABASE_URL at build time (all sqlx queries are runtime); migrations embedded
# (sqlx::migrate!) and run at startup; protocol tables committed (no Python).

# ── 1. Front-end (web-rs/dist: overlay, sources, app) ─────────────────
# Trunk is a prebuilt binary (pinned: the version the bundles are checked with); it downloads its own wasm-bindgen
# and wasm-opt at build time. The three bundles are built into web-rs/dist by their Trunk.toml.
FROM rust:1-slim AS web
RUN rustup target add wasm32-unknown-unknown \
 && apt-get update \
 && apt-get install -y --no-install-recommends curl ca-certificates nodejs \
 && rm -rf /var/lib/apt/lists/* \
 && curl -fsSL https://github.com/trunk-rs/trunk/releases/download/v0.22.2/trunk-x86_64-unknown-linux-gnu.tar.gz -o /tmp/trunk.tar.gz \
 && echo '26fca8a9952e46cd7d8b8b9a2e2c1786c090fc14b8e10b6678ab4d0f9f1a385f  /tmp/trunk.tar.gz' | sha256sum -c - \
 && tar -xzf /tmp/trunk.tar.gz -C /usr/local/bin \
 && rm /tmp/trunk.tar.gz
WORKDIR /src/web-rs
COPY web-rs/ ./
COPY desktop/icons/32x32.png /src/desktop/icons/32x32.png
COPY desktop/ui/activity.css /src/desktop/ui/activity.css
RUN for b in overlay sources app; do (cd "$b" && trunk build --release) || exit 1; done
COPY scripts/precompress-web.mjs /src/precompress-web.mjs
RUN node /src/precompress-web.mjs dist

# ── 2. Serveur Rust (release) ───────────────────────────────────────────────
# cargo-chef: the workspace dependencies (5 crates) are compiled in a separate layer, which
# is only rebuilt when Cargo.toml/Cargo.lock change — a code change no longer recompiles
# the whole dependency tree.
FROM rust:1-slim AS chef
RUN cargo install cargo-chef --locked --version ^0.1
WORKDIR /src

FROM chef AS planner
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS server
COPY --from=planner /src/recipe.json recipe.json
RUN cargo chef cook --release -p storm-codex-server --recipe-path recipe.json
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
COPY web-rs/core/src/overlay_layout/wire.rs web-rs/core/src/overlay_layout/wire.rs
RUN cargo build --release -p storm-codex-server

# ── 3. Runtime ──────────────────────────────────────────────────────────────
FROM debian:bookworm-slim AS runtime
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --home-dir /app --shell /usr/sbin/nologin storm \
 && mkdir -p /data \
 && chown storm:storm /data
WORKDIR /app
COPY --from=server /src/target/release/storm-codex-server /usr/local/bin/storm-codex-server
COPY --from=web /src/web-rs/dist /app/web
# baked in-game minimaps (committed to the repo) — copied into IMAGES_DIR/minimaps at startup
COPY assets/minimaps /app/minimaps
ENV WEB_DIR=/app/web \
    ARCHIVE_DIR=/data/archive \
    RAW_CACHE_DIR=/data/raw-cache \
    IMAGES_DIR=/data/images \
    MINIMAPS_BUNDLE_DIR=/app/minimaps \
    BIND_ADDR=0.0.0.0:8088
EXPOSE 8088
# Non-root user. A /data volume created by an older (root) image is handed to this uid by
# the `storm-codex-init` service of docker-compose.yml before the server starts.
USER 10001:10001
# health: /api/health returns 200 if the DB responds
HEALTHCHECK --interval=15s --timeout=4s --start-period=20s --retries=4 \
  CMD curl -fsS http://localhost:8088/api/health || exit 1
CMD ["storm-codex-server"]
