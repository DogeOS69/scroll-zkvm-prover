#!/bin/bash

set -e

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"

# Alas, the openvm CLI does not offer `clippy` as a subcommand,
# so we have to use `cargo` directly.  The options are copy-and-pasted from
# `openvm`'s `build` command.
export CARGO_ENCODED_RUSTFLAGS=$'-C\x1fpasses=lower-atomic\x1f-C\x1flink-arg=-Ttext=0x00200800\x1f-C\x1flink-arg=--fatal-warnings\x1f-C\x1fpanic=abort\x1f--cfg\x1fgetrandom_backend="custom"'
OPENVM_RUST_TOOLCHAIN=${OPENVM_RUST_TOOLCHAIN:-nightly-2026-03-17}
cargo "+${OPENVM_RUST_TOOLCHAIN}" clippy \
  --manifest-path "${repo_root}/Cargo.toml" --locked \
  --target riscv32im-risc0-zkvm-elf \
  -Z build-std=alloc,core,proc_macro,panic_abort,std \
  -Z build-std-features=compiler-builtins-mem \
  -p scroll-zkvm-chunk-circuit -p scroll-zkvm-batch-circuit \
  --all-features -- -D warnings
