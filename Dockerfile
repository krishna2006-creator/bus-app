FROM rust:1-bookworm AS builder

WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY migrations ./migrations
RUN cargo build --release

FROM debian:bookworm-slim

WORKDIR /app
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /app/uploads

COPY --from=builder /app/target/release/bus-tracking-backend /usr/local/bin/bus-tracking-backend

ENV HOST=0.0.0.0 \
    PORT=8000 \
    UPLOADS_DIR=/app/uploads

EXPOSE 8000
CMD ["bus-tracking-backend"]