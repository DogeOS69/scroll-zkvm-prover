# Scroll zkVM

**zkVM-based Circuits (Guest Programs) with a complete Scroll Prover implementation**

## Repository

This repository contains the following member crates:

- [scroll-zkvm-types](./crates/types): Primitive and Common types used in project and being exported. It is an aggregation of a series of crates:
  + [scroll-zkvm-types-base](./crates/types/base): Common types which is used project-wide and expected to be recognized beyond project
  + [scroll-zkvm-types-chunk](./crates/types/chunk): Like the base crate, but in the project, these types are only related to chunk circuit
  + [scroll-zkvm-types-batch](./crates/types/batch): Like the base crate, but in the project, these types are only related to batch circuit
- [scroll-zkvm-chunk-circuit](./crates/circuits/chunk-circuit): Circuit for verification of a Scroll [chunk](TODO:doc)
- [scroll-zkvm-batch-circuit](./crates/circuits/batch-circuit): Circuit for verification of a Scroll [batch](TODO:doc)
- [scroll-zkvm-prover](./crates/prover): Implementation for a Scroll Prover
- [scroll-zkvm-verifier](./crates/verifier): Implementation for a Verifier-only mode
- [scroll-zkvm-integration](./crates/integration): Integration tests for the Scroll Prover

## Overview

The chunk and batch guests accept TsukiV2 and use [OpenVM v2.0.2](https://github.com/openvm-org/openvm/tree/v2.0.2) with STARK backend v2.0.1.

The [prover](./crates/prover) crate offers a minimalistic API for setting up, generating and verifying proofs for Scroll's zk-rollup.

For a deeper dive into our implementation, please refer the [interfaces](./docs/interfaces.md) doc.

## Testing

For more commands please refer the [Makefile](./Makefile).

### Build Guest Programs

In case you have made any changes to the guest programs, it is important to build them before running the tests.

```shell
$ make build-guest
```

The build compiles chunk first, writes its commitments, and uses its STARK verification key
to configure batch deferral before compiling batch. It packages each circuit's `app.elf`,
`app.vmexe` and `openvm.toml`, plus `openVmVk.json`, `chunk_stark.vk` and `batch_stark.vk`
under `releases/dev/verifier/`. Use assets from the same build together.

### End-to-end tests for chunk-prover

```shell
$ make test-single-chunk
```

### End-to-end tests for batch-prover

```shell
$ make test-e2e-batch
```

*Note*: Configure `RUST_LOG=debug` for debug logs or `RUST_LOG=none,scroll_zkvm_prover=debug` for logs specifically from the `scroll-zkvm-prover` crate.

## Release of prover circuits

All apps of circuits are uploaded into aws s3 storage, and can be download via following urls:

`<s3 base url>/scroll-zkvm/releases/<fork name>/<chunk|batch>/<vk>`

+ Current the url for s3 storage is `https://circuit-release.s3.us-west-2.amazonaws.com`
+ The fork name can be read via [release-fork](./release-fork) file
+ The circuit app has to be accessed by specifying its proof type (chunk/batch) and the vk of the circuit.
+ The trusted verifier keys are under `scroll-zkvm/releases/<release version>/verifier/`.
  Download the matching version with `bash download-release.sh <release version>`.
  Set `GUEST_VERSION` to the release version to use it in integration tests.

## Usage of Prover API

### Dependency

Add the following dependency in your `Cargo.toml`:

```toml
[dependencies]
scroll-zkvm-prover = { git = "https://github.com/DogeOS69/scroll-zkvm-prover", branch = "dogeos/main" }
```

### Prove and verify a chunk or batch

```rust
use std::path::Path;

use openvm_sdk::fs::read_object_from_file;
use scroll_zkvm_prover::{Prover, ProverConfig};
use scroll_zkvm_types::{task::ProvingTask, zkvm::VmStarkVerifyingKey};
use scroll_zkvm_verifier::verifier::UniversalVerifier;

fn prove(
    release: &Path,
    program: &str, // "chunk" or "batch"
    task: &ProvingTask,
) -> eyre::Result<()> {
    let mut prover = Prover::setup(
        ProverConfig {
            path_app_exe: release.join(program).join("app.vmexe"),
            path_app_config: release.join(program).join("openvm.toml"),
            ..Default::default()
        },
        Some(program),
    )?;
    let verifier_dir = release.join("verifier");
    if program == "batch" {
        let chunk_vk: VmStarkVerifyingKey =
            read_object_from_file(verifier_dir.join("chunk_stark.vk"))?;
        prover.enable_deferral(chunk_vk)?;
    }
    let proof = prover.gen_proof_universal(task)?;
    let verifier = UniversalVerifier::setup(verifier_dir)?;
    verifier.verify_stark_proof(proof.as_stark_proof().unwrap(), &prover.get_app_vk())?;
    Ok(())
}
```

A chunk task carries a bincode witness and an empty `aggregated_proofs` list. A batch task
carries its bincode witness and one verified OpenVM 2 STARK per chunk, in witness order.
See [the OpenVM 2 migration guide](docs/openvm-v2-migration.md) for asset rollout, external
aggregation keys and changes to the proof format.
