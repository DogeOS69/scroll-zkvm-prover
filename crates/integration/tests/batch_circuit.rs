// The guest prints its panic message through the host's stdout; the tests read it back.
#![feature(internal_output_capture)]

mod common;

use alloy_primitives::b256;
use scroll_zkvm_integration::{
    ProverTester, load_stark_vk,
    testers::{
        batch::{BatchProverTester, BatchTaskGenerator},
        chunk::{
            ChunkProverTester, ChunkTaskGenerator, create_canonical_tasks, preset_chunk_multiple,
            tsuki_golden_chunk_tasks,
        },
        load_local_task,
    },
    utils::{build_batch_witnesses, metadata_from_batch_witnesses},
};
use scroll_zkvm_prover::Error;
use scroll_zkvm_types::public_inputs::{MultiVersionPublicInputs, Version};
use scroll_zkvm_types::{utils::serialize_vk, zkvm::program_commitment};
use scroll_zkvm_verifier::verifier::UniversalVerifier;

#[ignore = "need local stuff"]
#[test]
fn test_execute() -> eyre::Result<()> {
    BatchProverTester::setup(true)?;
    let u_task = load_local_task("batch-task.json")?;
    let prover = BatchProverTester::load_prover()?;
    let (stdin, _) = prover.prepare_task_input(&u_task)?;

    let _ = prover.execute_and_check(&stdin)?;
    Ok(())
}

#[ignore = "need local stuff"]
#[test]
fn setup_prove_verify_single() -> eyre::Result<()> {
    BatchProverTester::setup(true)?;
    let u_task = load_local_task("batch-task.json")?;

    let mut prover = BatchProverTester::load_prover()?;

    let _ = prover.gen_proof_universal(&u_task)?;

    Ok(())
}

#[test]
fn test_e2e_execute() -> eyre::Result<()> {
    BatchProverTester::setup(true)?;

    let prover = BatchProverTester::load_prover()?;
    let mut chunk_prover = ChunkProverTester::load_prover()?;

    let mut task = BatchTaskGenerator::from_chunk_tasks(&preset_chunk_multiple(), None);

    let wit = task.get_or_build_witness()?;
    let agg_proofs = task.get_or_build_child_proofs(&mut chunk_prover)?;

    let task = BatchProverTester::build_universal_task(
        &wit,
        agg_proofs.iter().map(|p| p.as_stark_proof().unwrap()),
    )?;
    let (stdin, _) = prover.prepare_task_input(&task)?;
    let _ = prover.execute_and_check_with_full_result(&stdin)?;

    Ok(())
}

#[test]
fn e2e() -> eyre::Result<()> {
    BatchProverTester::setup(true)?;

    let mut prover = BatchProverTester::load_prover()?;
    let mut chunk_prover = ChunkProverTester::load_prover()?;
    let mut batch = BatchTaskGenerator::from_chunk_tasks(&preset_chunk_multiple(), None);
    let witness = batch.get_or_build_witness()?;
    let child_proofs = batch.get_or_build_child_proofs(&mut chunk_prover)?;
    let task = BatchProverTester::build_universal_task(
        &witness,
        child_proofs.iter().map(|p| p.as_stark_proof().unwrap()),
    )?;

    let child_key = load_stark_vk("chunk")?;
    let program = program_commitment(&child_key.baseline);
    let proof = &task.aggregated_proofs[0];
    UniversalVerifier::verify_stark_proof_with_vk(
        &child_key,
        proof,
        &serialize_vk::serialize(&program),
    )?;

    // Matching just one of the two digests is insufficient.
    for field in [0, 32] {
        let mut wrong_vk = serialize_vk::serialize(&program);
        wrong_vk[field] ^= 1;
        let error = UniversalVerifier::verify_stark_proof_with_vk(&child_key, proof, &wrong_vk)
            .expect_err("a substituted program commitment must be refused");
        assert!(
            error
                .to_string()
                .contains("STARK executable or VM commitment")
        );
    }

    let mut tampered = task.clone();
    let first_value = &mut tampered.aggregated_proofs[0].public_values[0];
    *first_value = openvm_sdk::F::new(u32::from(*first_value == openvm_sdk::F::new(0)));
    assert!(matches!(
        prover.prepare_task_input(&tampered),
        Err(Error::VerifyProof(ref message)) if message.contains("public values mismatch")
    ));

    let mut missing = task.clone();
    missing.aggregated_proofs.clear();
    assert!(matches!(
        prover.gen_proof_universal(&missing),
        Err(Error::GenProof(ref message)) if message.contains("at least one chunk proof")
    ));

    prover.trusted_stark_vk()?;
    prover.reset();
    let result = metadata_from_batch_witnesses(&witness)?;
    let batch_key = load_stark_vk("batch")?;
    // Prove twice with the same Prover and no reset or proof-cache shortcut.
    // The second proof must open the initial deferral tree, not the first final state.
    for attempt in 1..=2 {
        tracing::info!(attempt, "proving batch with the same Prover");
        let batch_proof = prover.gen_proof_universal(&task)?;
        assert_eq!(
            batch_proof.public_values(),
            result
                .pi_hash_by_version(Version::tsuki_v2())
                .as_slice()
                .iter()
                .copied()
                .map(u32::from)
                .collect::<Vec<_>>(),
        );
        UniversalVerifier::verify_stark_proof_with_vk(
            &batch_key,
            batch_proof.as_stark_proof().unwrap(),
            &prover.get_app_vk(),
        )?;
    }
    Ok(())
}

/// The blob encoding must be independent of how the batch is partitioned into chunks.
#[test]
fn verify_batch_hash_invariant() -> eyre::Result<()> {
    let outcome_1 = tsuki_golden_chunk_tasks()?;
    // A different partition of the same `tsuki-base-fee` blocks as `tsuki_golden_chunk_tasks`,
    // which is the point: the blob encoding must not depend on where the chunk boundaries fall.
    let outcome_2 = create_canonical_tasks(Version::tsuki_v2(), [1..=2, 3..=5, 6..=7].into_iter())?;

    let build_witness = |tasks: Vec<ChunkTaskGenerator>| -> eyre::Result<_> {
        let chunks = tasks
            .into_iter()
            .map(|mut task| task.get_or_build_witness())
            .collect::<eyre::Result<Vec<_>>>()?;
        build_batch_witnesses(&chunks, &[0u8; 64], Default::default())
    };
    let witness_1 = build_witness(outcome_1)?;
    let witness_2 = build_witness(outcome_2)?;

    // verify the two task has the same blob bytes
    assert_eq!(witness_1.blob_bytes, witness_2.blob_bytes);

    Ok(())
}

/// Regenerate the batch public inputs for the two-chunk native corpus and block-hash endpoints.
#[ignore = "golden metadata predates the tsuki-base-fee corpus and block-hash endpoints"]
#[test]
fn test_tsuki_golden_batch_metadata() -> eyre::Result<()> {
    let chunks = tsuki_golden_chunk_tasks()?
        .into_iter()
        .map(|mut task| task.get_or_build_witness())
        .collect::<eyre::Result<Vec<_>>>()?;
    assert_eq!(
        chunks.len(),
        4,
        "the batch must aggregate four child chunks"
    );

    let witness = build_batch_witnesses(&chunks, &[0u8; 64], Default::default())?;
    assert_eq!(witness.chunk_infos.len(), 4);

    let info = metadata_from_batch_witnesses(&witness)?;
    assert_eq!(info.chain_id, 6_281_971);
    assert_eq!(info.next_message_index, 1);
    assert_eq!(
        info.parent_state_root,
        b256!("8938aed386448da2e825974f29a8f14a862bfa9f94973a8cea261542ff8792a1")
    );
    assert_eq!(
        info.state_root,
        b256!("54097ced498c20c61c9817f44dae4a4cb197c818810aa5a9717c67814f3925f6")
    );
    assert_eq!(
        info.pi_hash_by_version(Version::tsuki_v2()),
        b256!("f2e2bce630d2991ae1dc8dd95101f718d35b72b569e1596551b0c2079a1e5c39")
    );

    Ok(())
}

/// The batch guest accepts only TsukiV2. A legacy witness, whose fork matches its version byte, is
/// refused before any chunk proof is verified: no chunk proof is supplied, so a guest that reached
/// proof verification would fail there instead, as the TsukiV2 control below does.
#[test]
fn batch_guest_refuses_legacy_version() -> eyre::Result<()> {
    BatchProverTester::setup(true)?;
    let prover = BatchProverTester::load_prover()?;
    let witness = BatchTaskGenerator::from_chunk_tasks(&preset_chunk_multiple(), None)
        .get_or_build_witness()?;

    for version in [Version::euclid_v2(), Version::feynman()] {
        let mut legacy = witness.clone();
        legacy.version = version.as_version_byte();
        legacy.fork_name = version.fork;
        let stdin = BatchProverTester::build_guest_input(&legacy)?;

        let (result, output) = common::execute_capturing_output(&prover, &stdin);
        assert!(result.is_err(), "{:?} must be refused", version.fork);
        assert!(
            output.contains(&common::only_tsuki_v2_message(version.as_version_byte())),
            "{:?} must be refused by the version check: {output}",
            version.fork
        );
    }

    let mut stdin = BatchProverTester::build_guest_input(&witness)?;
    stdin.write(&Vec::<[u8; 32]>::new());
    let (result, output) = common::execute_capturing_output(&prover, &stdin);
    assert!(
        result.is_err(),
        "a batch without its chunk proofs must fail"
    );
    assert!(
        !output.contains("unsupported version byte"),
        "TsukiV2 passes the version check: {output}"
    );

    Ok(())
}
