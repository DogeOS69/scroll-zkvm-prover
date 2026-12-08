# AGENTS.md — scroll-zkvm-prover

Read this before making changes, especially around OpenVM upgrades or guest builds.

## Project structure

- `crates/circuits/{chunk,batch}-circuit/` builds the RISC-V ELF guests, then OpenVM
  transpiles them to `.vmexe`.
- `crates/build-guest/` builds chunk before batch and generates guest assets,
  commitments and per-program STARK verification keys.
- `crates/prover/` runs STARK proving. `crates/verifier/` verifies against trusted
  per-program keys.
- `crates/integration/` tests chunk → batch. Proof outputs are cached in `.output/`.

## Proving and assets

The guests accept TsukiV2. `gen_proof_universal(&task)` produces a STARK proof.
For batch, configure deferral with `Prover::enable_deferral` and the trusted
`chunk_stark.vk` from the same release. Keep the STARK-only API and the current
TsukiV2 public-input protocol. See [the migration guide](docs/openvm-v2-migration.md).

Use the exact same OpenVM version for guests and host. The current pins are OpenVM
v2.0.2 and STARK backend v2.0.1. The canonical guest compiler is
`nightly-2026-03-17`. Setting `OPENVM_RUST_TOOLCHAIN` to a different compiler can
change the executable commitment.

After an OpenVM upgrade or guest change, force rebuild all affected assets using
the canonical Docker path:

```sh
make build-guest
```

You can also dispatch **Build Guest** in GitHub Actions and download its artifact.
Its diff check must run on manual dispatches too. For a first build with new
commitments, review the generated diff and import the real outputs from that build.
Never hand-edit a generated commitment. Local development can use
`make build-guest-local`. Select `--mode force` if invoking the build binary
directly for an upgrade.

Check that `*_exe_commit.rs` and `*_vm_commit.rs` match the new `openVmVk.json`.
Use matching `app.vmexe`, `openvm.toml`, and `*_stark.vk` assets from the same
release. Build chunk before batch because the batch executable embeds the chunk
commitments and its VM config contains the chunk deferral circuit commitment.
The old root verifier assembly and global OpenVM 1 aggregation-key caches are
obsolete. Run integration tests with a fresh `OUTPUT_DIR` or clear the old
`.output/{chunk,batch}-tests-*/` proof directories before using rebuilt assets.

| Path | Purpose |
|---|---|
| `releases/dev/{chunk,batch}/{app.elf,app.vmexe,openvm.toml}` | Built guest programs and effective VM configs |
| `releases/dev/verifier/{chunk,batch}_stark.vk` | Trusted verifying keys and full verification baselines |
| `releases/dev/verifier/openVmVk.json` | Program identifiers (executable and VM digests) |
| `crates/circuits/*-circuit/*_commit.rs` | Generated executable and VM commitments |
| `crates/circuits/*-circuit/openvm.toml` | Source VM configs using OpenVM 2 WHIR parameters |

## Test commands

Always use `make` for integration tests. It sets `RUST_MIN_STACK=16777216` for
OpenVM and enables the CUDA features when `GPU=1`.

```sh
make test-execute-chunk
make test-execute-batch
make test-single-chunk
make test-e2e-batch
make test-batch-codec
make test-chunk-witness-checks
make bench-execute-chunk
```
