# Stage 1: Build frontend static bundle
FROM node:22-alpine AS frontend-builder
WORKDIR /app/frontend
COPY frontend/package.json frontend/package-lock.json* ./
RUN if [ -f package-lock.json ]; then npm ci; else npm install; fi
COPY frontend/ ./
RUN npm run typecheck && npm run build

# Stage 2: Compile Rust backend binary
FROM rust:bookworm AS backend-builder
WORKDIR /app/backend
COPY backend/Cargo.toml backend/Cargo.lock* ./
COPY backend/migrations ./migrations
COPY backend/src ./src
RUN cargo build --release

# Stage 3: Minimal runtime image
FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=backend-builder /app/backend/target/release/ashlar-pm /usr/local/bin/ashlar-pm
COPY --from=frontend-builder /app/frontend/dist /app/static

ENV APP_HOST=0.0.0.0
ENV APP_PORT=8080
ENV STATIC_DIR=/app/static

EXPOSE 8080

HEALTHCHECK --interval=10s --timeout=3s --start-period=5s --retries=5 \
    CMD curl -fsS http://127.0.0.1:8080/api/v1/health || exit 1

CMD ["/usr/local/bin/ashlar-pm"]
