# Multi-stage Containerfile for Master Patient Index.
# Build with `podman build --format docker`: the OCI format drops HEALTHCHECK.
# Stage 1: Build stage with full Rust toolchain
FROM docker.io/library/rust:1.101-slim-bookworm AS builder

# Install build dependencies
RUN apt-get update && apt-get install -y \
    pkg-config \
    libssl-dev \
    libpq-dev \
    curl \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

# Create app directory
WORKDIR /app

# Copy dependency manifests
COPY Cargo.toml Cargo.lock ./

# Copy source code
COPY src ./src
COPY benches ./benches
COPY migrations ./migrations

# Build the application in release mode
RUN cargo build --release

# Stage 2: Runtime stage with minimal dependencies
FROM docker.io/library/debian:bookworm-slim

# Install runtime dependencies
RUN apt-get update && apt-get install -y \
    libpq5 \
    libssl3 \
    ca-certificates \
    curl \
    && rm -rf /var/lib/apt/lists/*

# Create app user for security (don't run as root)
RUN useradd -m -u 1000 -s /bin/bash mpi

# Create necessary directories
RUN mkdir -p /app/data/search_index && \
    chown -R mpi:mpi /app

# Switch to app user
USER mpi
WORKDIR /app

# Copy binary from builder stage
COPY --from=builder /app/target/release/master-patient-index /app/master_patient_index-server

# Templates and static files read at run time
COPY --chown=mpi:mpi assets ./assets

# Copy migrations for runtime schema management
COPY --chown=mpi:mpi migrations ./migrations

# Expose API port
EXPOSE 8080

# Health check
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD curl -f http://localhost:8080/api/v1/health || exit 1

# Set environment defaults (can be overridden)
ENV RUST_LOG=info
# Production settings: `DATABASE_URL` is required, and must demand TLS unless
# `DB_ALLOW_INSECURE=true`.
ENV APP_ENV=production
ENV SERVER_HOST=0.0.0.0
ENV SERVER_PORT=8080
ENV SEARCH_INDEX_PATH=/app/data/search_index

# Run the application
CMD ["/app/master_patient_index-server", "start"]
