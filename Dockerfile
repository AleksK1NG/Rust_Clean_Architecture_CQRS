# syntax=docker/dockerfile:1

# Build Orders and embed the SQL migrations.
FROM rust:1.99-slim-bookworm AS builder
WORKDIR /src

# rdkafka-sys builds librdkafka from source with configure and make.
RUN apt-get update \
    && apt-get install -y --no-install-recommends make g++ perl \
    && rm -rf /var/lib/apt/lists/*

COPY . .

# Copy the binary out of the build cache for the runtime stage.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --bin orders_service \
    && cp target/release/orders_service /orders_service

# Run as a non-root user.
FROM gcr.io/distroless/cc-debian12:nonroot
WORKDIR /app

COPY --from=builder /orders_service /app/orders_service
COPY config/config.yaml /app/config/config.yaml

EXPOSE 8080
USER nonroot:nonroot
ENTRYPOINT ["/app/orders_service"]
