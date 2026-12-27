# syntax=docker/dockerfile:1.7
#
# Static musl builds for every target architecture, cross-compiled on the
# build host with cargo-zigbuild, then a scratch image per platform:
#
#   docker buildx build --platform linux/arm/v7,linux/arm64,linux/amd64 -t reflex .
#   docker build --target binaries -o out .     # just the binaries
FROM --platform=$BUILDPLATFORM rust:1.94-slim-bookworm AS build
RUN apt-get update && apt-get install -y --no-install-recommends python3-pip xz-utils \
    && pip3 install --break-system-packages --no-cache-dir ziglang==0.13.0 \
    && rm -rf /var/lib/apt/lists/*
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    cargo install --locked cargo-zigbuild@0.19.8 \
    && rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl armv7-unknown-linux-musleabihf
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY packs packs
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    set -e; mkdir -p /out; \
    for t in x86_64-unknown-linux-musl aarch64-unknown-linux-musl armv7-unknown-linux-musleabihf; do \
      cargo zigbuild --locked --release --target "$t"; \
      cp "target/$t/release/reflex" "/out/reflex-$t"; \
    done; \
    t=armv7-unknown-linux-musleabihf; \
    cargo zigbuild --locked --release --target "$t" --features pack-broadcom-wl; \
    cp "target/$t/release/reflex" "/out/reflex-$t-broadcom-wl"; \
    ls -l /out; \
    mkdir -p /image; \
    for t in x86_64-unknown-linux-musl aarch64-unknown-linux-musl armv7-unknown-linux-musleabihf; do \
      cargo zigbuild --locked --release --target "$t" --features pack-broadcom-wl,pack-qualcomm-iw; \
      cp "target/$t/release/reflex" "/image/reflex-$t"; \
    done

FROM scratch AS binaries
COPY --from=build /out/ /

# `reflex receive`, which runs on a server: the agent with the receiver in,
# and with panics that unwind, so one bad report cannot stop it.
FROM build AS build-receiver
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target-receiver \
    set -e; mkdir -p /receiver; export CARGO_PROFILE_RELEASE_PANIC=unwind CARGO_TARGET_DIR=/src/target-receiver; \
    for t in x86_64-unknown-linux-musl aarch64-unknown-linux-musl; do \
      cargo zigbuild --locked --release --target "$t" --features receiver,pack-broadcom-wl,pack-qualcomm-iw; \
      cp "target-receiver/$t/release/reflex" "/receiver/reflex-receiver-$t"; \
    done

FROM scratch AS receiver-binaries
COPY --from=build-receiver /receiver/ /

FROM --platform=$BUILDPLATFORM busybox:1.36 AS pick-receiver
ARG TARGETARCH
COPY --from=build-receiver /receiver/ /out/
RUN case "$TARGETARCH" in \
      amd64) t=x86_64-unknown-linux-musl ;; \
      arm64) t=aarch64-unknown-linux-musl ;; \
      *) echo "unsupported $TARGETARCH" >&2; exit 1 ;; \
    esac; cp "/out/reflex-receiver-$t" /reflex

FROM scratch AS receiver
COPY --from=pick-receiver /reflex /usr/bin/reflex
USER 65534:65534
EXPOSE 8081
ENTRYPOINT ["/usr/bin/reflex", "receive"]

FROM --platform=$BUILDPLATFORM busybox:1.36 AS pick
ARG TARGETARCH
ARG TARGETVARIANT
# The image carries every chipset pack: one image is installed across a
# fleet, and a pack whose radios are not there collects nothing.
COPY --from=build /image/ /out/
RUN case "$TARGETARCH$TARGETVARIANT" in \
      amd64) t=x86_64-unknown-linux-musl ;; \
      arm64) t=aarch64-unknown-linux-musl ;; \
      armv7) t=armv7-unknown-linux-musleabihf ;; \
      *) echo "unsupported $TARGETARCH$TARGETVARIANT" >&2; exit 1 ;; \
    esac; cp "/out/reflex-$t" /reflex

FROM scratch
COPY --from=pick /reflex /usr/bin/reflex
# Asks only the resolver the gateway gives it, until it is told otherwise.
COPY config.image.json /etc/reflex/config.json
ENTRYPOINT ["/usr/bin/reflex"]
