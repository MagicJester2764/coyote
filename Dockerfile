# --- builder ---
FROM rust:1-alpine AS builder

RUN apk add --no-cache musl-dev

WORKDIR /build

# Cache deps in a separate layer.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo "fn main() {}" > src/main.rs && \
    cargo build --release && \
    rm -rf src target/release/coyote target/release/deps/coyote*

COPY migrations ./migrations
COPY src ./src

RUN cargo build --release && \
    strip target/release/coyote

# --- runtime ---
FROM alpine:3

RUN apk add --no-cache ca-certificates tini && \
    addgroup -S coyote && adduser -S -G coyote coyote && \
    mkdir -p /data && chown coyote:coyote /data

COPY --from=builder /build/target/release/coyote /usr/local/bin/coyote

USER coyote
WORKDIR /data

ENV DATABASE_URL=sqlite:///data/coyote.db
ENV RUST_LOG=coyote=info,serenity=warn

ENTRYPOINT ["/sbin/tini", "--", "/usr/local/bin/coyote"]
