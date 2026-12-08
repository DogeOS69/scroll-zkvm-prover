FROM rust:1.86

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    && dpkg --compare-versions "$(dpkg-query -W -f='${Version}' ca-certificates)" ge 20250419~deb12u2 \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

ARG OPENVM_RUST_TOOLCHAIN=nightly-2026-03-17
ARG SCROLL_ZKVM_GIT_REVISION
ENV OPENVM_RUST_TOOLCHAIN=${OPENVM_RUST_TOOLCHAIN} \
    SCROLL_ZKVM_GIT_REVISION=${SCROLL_ZKVM_GIT_REVISION} \
    CARGO_NET_GIT_FETCH_WITH_CLI=true \
    OPENVM_BUILD_LOCKED=1

RUN rustup toolchain install "${OPENVM_RUST_TOOLCHAIN}" --profile minimal \
    --component clippy --component llvm-tools \
    --component rustc-dev --component rustfmt --component rust-src

COPY . .
