# AGENTS.md — scroll-zkvm-prover

Critical context for AI agents working on this repo. Read this before making changes, especially around OpenVM upgrades or guest builds.

## Project Structure

- **Guest circuits**: `crates/circuits/{chunk,batch}-circuit/` — RISC-V ELFs compiled to `.vmexe`
- **Build tool**: `crates/build-guest/` — generates guest assets, commitments, and STARK aggregation verifier assets
- **Host prover**: `crates/prover/` — loads guest executables and runs STARK proving
- **Integration tests**: `crates/integration/` — end-to-end tests (chunk → batch)
- **Asset outputs**: `releases/dev/{chunk,batch,verifier}/`
- **Test outputs**: `.output/` — cached proofs and intermediate artifacts

## STARK-only Proving

Ethereum SNARK/EVM proving and verification are removed. The prover API is
`gen_proof_universal(&task)`, and `ProofEnum` contains only `Stark` while keeping
its untagged serialization and Option-returning STARK accessors. Former EVM JSON
is a deserialization error. See README migration notes for downstream changes.

Guest builds generate app assets, root verifier assembly, and aggregation VKs.
They do not need Solidity tooling or Halo2 SRS parameters. Root assembly and
aggregation VK generation preserve existing files in auto mode and regenerate
in force mode; app assets are always rebuilt.

## OpenVM Version Sensitivity

This project uses **OpenVM** as its ZKVM. Guest executables (`.vmexe`) and host code **must be built from the exact same OpenVM version**. Even a minor version bump can change:

- The guest/host data layout (hint streams, public inputs)
- The `root_verifier.asm` format
- Field algebra APIs (`from_canonical_u32` → `from_int`)
- ECC constructor signatures (some became `unsafe`)

### After ANY OpenVM version upgrade, you MUST:

1. **Force-rebuild ALL guest assets** (auto mode keeps existing root assembly and aggregation VK files):
   ```bash
   cargo run --release -p scroll-zkvm-build-guest -- --mode force
   ```
   This regenerates: `app.elf`, `app.vmexe`, `root_verifier.asm`, `root_verifier_vk`, commitment `.rs` files, and `openVmVk.json`.
   The build defaults `OPENVM_RUST_TOOLCHAIN` to `nightly-2026-03-17`. Set that
   environment variable explicitly to select a different guest compiler; doing
   so changes the executable commitment. Use `make build-guest` before committing
   generated commitments so the result matches the Dockerized CI build path.

2. **Verify commitments were updated** — check that `*_exe_commit.rs` and `*_vm_commit.rs` files changed, and that `openVmVk.json` timestamps are fresh.

3. **Clear global OpenVM caches** in `~/.openvm/`:
   ```bash
   rm -f ~/.openvm/agg_stark.pk ~/.openvm/agg_stark.vk ~/.openvm/root.asm
   ```
   These are cached proving keys. They are **not** automatically invalidated on version bumps.

4. **Clear test output cache** before re-running integration tests:
   ```bash
   rm -rf .output/{chunk,batch}-tests-*/
   ```
   Integration tests reuse cached proofs by default. Stale proofs from a previous OpenVM version will cause failures.

## Common Failure Patterns

### `NativeHintSliceSubEx` assertion failure
```
assertion left == right failed (left: 21, right: 1)
```
**Cause**: Stale guest assets (`app.vmexe` or `root_verifier.asm`) from a previous OpenVM version.
**Fix**: Follow all 4 steps above.

### Docker build fails with stale CID
The `build-guest.sh` script may fail if a stale `build-guest.cid` file exists. Use local build (`cargo run -p scroll-zkvm-build-guest`) as fallback.

## Build & Test Commands

```bash
# Force rebuild all guest assets (required after OpenVM upgrade)
cargo run --release -p scroll-zkvm-build-guest -- --mode force

# Run end-to-end tests (ALWAYS use make, never raw cargo test)
GPU=1 make test-e2e-batch
GPU=1 make test-e2e-chunk
```

**⚠️ CRITICAL: Always use `make` for integration tests.**
The Makefile sets `RUST_MIN_STACK=16777216` (16 MB) and `CARGO_CONFIG_FLAG`. Running `cargo test` directly skips both, which causes:
- Stack overflow during prover initialization (default Rust stack is only ~2 MB)
- Missing CUDA features if `GPU=1` is set but `--features scroll-zkvm-integration/cuda` is not passed

## Important File Paths

| File / Dir | Purpose |
|------------|---------|
| `releases/dev/{chunk,batch}/app.vmexe` | Guest executables |
| `releases/dev/verifier/openVmVk.json` | Program commitments loaded by integration tests |
| `crates/circuits/*-circuit/openvm.toml` | Guest VM configs (FRI params, PoW bits) |
| `crates/circuits/*-circuit/commitments.rs` | Hardcoded commitment arrays |
| `releases/dev/verifier/root_verifier_vk` | STARK aggregation verifying key loaded by the verifier |
| `~/.openvm/agg_stark.{pk,vk}` | Cached aggregation proving/verifying keys |
| `.output/` | Integration test outputs (proofs, intermediate files) |

## Guest Config Notes

- `chunk-circuit`: requires `system.config.continuation_enabled = true`
- `batch-circuit`: include `leaf_fri_params` with `num_queries = 193`, `commit_proof_of_work_bits = 20`
- FRI params format changed in OpenVM 1.6.0: `proof_of_work_bits` → `commit_proof_of_work_bits` + `query_proof_of_work_bits`
