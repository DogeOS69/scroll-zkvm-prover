# Scroll zkVM

**zkVM-based Circuits (Guest Programs) with a complete Scroll Prover implementation**

## Repository

This repository contains the following member crates:

- [scroll-zkvm-types](./crates/circuits/types): Primitive and Common types used in project and being exported. It is an aggregation of a series of crates:
  + [scroll-zkvm-types-base](./crates/circuits/types/base): Common types which is used project-wide and expected to be recognized beyond project
  + [scroll-zkvm-types-base](./crates/circuits/types/chunk): Like the base crate, but in the project, these types are only related to chunk circuit
  + [scroll-zkvm-types-base](./crates/circuits/types/batch): Like the base crate, but in the project, these types are only related to batch circuit
- [scroll-zkvm-chunk-circuit](./crates/circuits/chunk-circuit): Circuit for verification of a Scroll [chunk](TODO:doc)
- [scroll-zkvm-batch-circuit](./crates/circuits/batch-circuit): Circuit for verification of a Scroll [batch](TODO:doc)
- [scroll-zkvm-prover](./crates/prover): Implementation for a Scroll Prover
- [scroll-zkvm-verifier](./crates/verifier): Implementation for a Verifier-only mode
- [scroll-zkvm-integration](./crates/integration): Integration tests for the Scroll Prover

## Overview

The Scroll zkVM Circuits are [openvm](https://book.openvm.dev/) based Guest Programs.

The [prover](./crates/prover) crate offers a minimalistic API for setting up, generating and verifying proofs for Scroll's zk-rollup.

For a deeper dive into our implementation, please refer the [interfaces](./docs/interfaces.md) doc.

## Testing

For more commands please refer the [Makefile](./Makefile).

### Build Guest Programs

In case you have made any changes to the guest programs, it is important to build them before running the tests.

```shell
$ make build-guest
```

Upon building the guest programs, the child commitments in [batch-circuit](./crates/circuits/batch-circuit/src/child_commitments/mod.rs) will be overwritten by `build-guest`.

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

## Usage of Prover API

### Dependency

Add the following dependency in your `Cargo.toml`:

```toml
[dependencies]
scroll-zkvm-prover = { git = "https://github.com/scroll-tech/zkvm-prover", branch = "master" }
```

### To prove a universal task with STARK proofs

Prover capable of generating STARK proofs for a Scroll [universal task](TODO:doc):

```rust
use std::path::Path;

use scroll_zkvm_prover::{
    Prover,
    task::ProvingTask,
};
use scroll_zkvm_types::{
    public_inputs::ForkName,
    chunk::ChunkWitness,
    task::ProvingTask as UniversalProvingTask,
};

// Paths to the application exe and application config.
let path_exe = Path::new("./path/to/app.vmexe");
let path_app_config = Path::new("./path/to/openvm.toml");

let config = scroll_zkvm_prover::ProverConfig {
    path_app_exe: path_exe.into(),
    path_app_config: path_app_config.into(),
    ..Default::default()
};
// Setup prover.
let mut prover = Prover::setup(config, None)?;

let vk = prover.get_app_vk();
let task : UniversalProvingTask = /* a universal task, commonly generated and assigned by coordinator */

// Generate a proof.
let proof = prover.gen_proof_universal(&task)?;

// Verify proof.
let verifier = scroll_zkvm_verifier::verifier::UniversalVerifier::setup(
    "./releases/dev/verifier",
)?;
verifier.verify_stark_proof(proof.as_stark_proof().expect("STARK proof"), &vk)?;
```

### Migrating to the STARK-only API

DogeOS proves and verifies chunk and batch STARK proofs only. Ethereum SNARK/EVM
proving, verification, proof types, and Solidity tooling have been removed.
When updating a downstream dependency to this revision:

- Replace `gen_proof_universal(&task, false)` with `gen_proof_universal(&task)`;
  the `with_snark` argument and the `get_evm_vk`/`gen_proof_snark` methods are gone.
- Drop `ProofEnum::Evm` match branches, `EvmProof`/`OpenVmEvmProof` imports and
  construction, EVM conversions/accessors, and tests that construct those removed
  types. Former EVM JSON (`proof` and `instances`) now fails deserialization;
  rejection tests should deserialize that JSON and assert an error instead.
- `UniversalVerifier` now has only the aggregation verifying key; its EVM field
  and `verify_evm_proof` method are gone. Setup loads `root_verifier_vk`, with the
  existing lazy key-generation fallback if it cannot be read. No `verifier.bin`
  is required.

`ProofEnum::Stark` keeps its untagged JSON, base64 fields, public values, and
optional/defaulted statistics. The `as_stark_proof` and `into_stark_proof`
accessors still return `Option`.

Guest builds continue producing app assets, commitments, `root_verifier.asm`,
`root_verifier_vk`, and `openVmVk.json`. They no longer generate or download
Solidity/bytecode, use `RECOMPUTE_MODE`, or require solc, Foundry, or Halo2 SRS
parameters. `--mode auto` keeps existing root assembly and aggregation VK files;
`--mode force` regenerates them. App assets are always rebuilt.

### Form a universal task for a chunk from block witnesses

A universal task for proving a chunk can be easily generated from block witnesses:

```rust
use std::path::Path;

use scroll_zkvm_prover::{
    Prover,
    task::ProvingTask,
};
use scroll_zkvm_types::{
    public_inputs::ForkName,
    chunk::ChunkWitness,
    task::ProvingTask as UniversalProvingTask,
};

let prover = /* init a prover and load the chunk circuit */
let vk = prover.get_app_vk();

// Proving task of a chunk with 3 blocks.
let block_witnesses = vec![
    sbv::primitives::types::BlockWitness { /* */ },
    sbv::primitives::types::BlockWitness { /* */ },
    sbv::primitives::types::BlockWitness { /* */ },
];
let wit = ChunkWitness::new(
    &block_witnesses,
    template_wit.prev_msg_queue_hash,
    template_wit.fork_name,
);

let task = UniversalProvingTask{
    serialized_witness: vec![wit.rkyv_serialize(None)],
    aggregated_proofs: Vec::new(),
    fork_name: "feynman".to_string(),
    vk: vk.clone(),
    identifier: Default::default(),
};

```


