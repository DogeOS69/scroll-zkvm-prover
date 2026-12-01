// The guest prints its panic message through the host's stdout; the tests read it back.
// Kept on nightly: a guest panic surfaces from execution only as a generic VM failure without
// its message, so asserting *which* check refused needs the captured stdout.
#![feature(internal_output_capture)]

mod common;

use alloy_primitives::b256;
use scroll_zkvm_integration::{
    ProverTester,
    testers::{
        batch::{BatchProverTester, BatchTaskGenerator},
        chunk::{
            ChunkProverTester, ChunkTaskGenerator, create_canonical_tasks, preset_chunk_multiple,
            tsuki_golden_chunk_tasks,
        },
        load_local_task,
    },
    testing_version,
    utils::{build_batch_witnesses, metadata_from_batch_witnesses},
};
use scroll_zkvm_prover::task::ProvingTask;
use scroll_zkvm_types::public_inputs::{MultiVersionPublicInputs, Version};

#[ignore = "need local stuff"]
#[test]
fn test_execute() -> eyre::Result<()> {
    BatchProverTester::setup(true)?;
    let u_task = load_local_task("batch-task.json")?;
    let stdin = u_task.build_guest_input();

    let prover = BatchProverTester::load_prover(false)?;

    let _ = prover.execute_and_check(&stdin)?;
    Ok(())
}

#[ignore = "need local stuff"]
#[test]
fn setup_prove_verify_single() -> eyre::Result<()> {
    BatchProverTester::setup(true)?;
    let u_task = load_local_task("batch-task.json")?;

    let mut prover = BatchProverTester::load_prover(false)?;

    let _ = prover.gen_proof_universal(&u_task, false)?;

    Ok(())
}

#[test]
fn test_e2e_execute() -> eyre::Result<()> {
    BatchProverTester::setup(true)?;

    let prover = BatchProverTester::load_prover(false)?;
    let mut chunk_prover = ChunkProverTester::load_prover(false)?;

    let mut task = BatchTaskGenerator::from_chunk_tasks(&preset_chunk_multiple(), None);

    let wit = task.get_or_build_witness()?;
    let agg_proofs = task.get_or_build_child_proofs(&mut chunk_prover)?;

    let stdin = BatchProverTester::build_guest_input(
        &wit,
        agg_proofs.iter().map(|p| p.as_stark_proof().unwrap()),
    )?;
    let _ = prover.execute_and_check_with_full_result(&stdin)?;

    Ok(())
}

#[test]
fn e2e() -> eyre::Result<()> {
    BatchProverTester::setup(true)?;

    let mut prover = BatchProverTester::load_prover(false)?;
    let mut chunk_prover = ChunkProverTester::load_prover(false)?;
    let mut batch = BatchTaskGenerator::from_chunk_tasks(&preset_chunk_multiple(), None);
    let _ = batch.get_or_build_proof(&mut prover, &mut chunk_prover)?;

    Ok(())
}

/// The blob encoding must be independent of how the batch is partitioned into chunks.
#[test]
fn verify_batch_hash_invariant() -> eyre::Result<()> {
    use scroll_zkvm_types::public_inputs::ForkName;

    let outcome_1 = if testing_version().fork == ForkName::TsukiV2 {
        tsuki_golden_chunk_tasks()?
    } else {
        preset_chunk_multiple()
    };
    let (version, block_range) = match testing_version().fork {
        ForkName::EuclidV1 => (
            Version::euclid_v1(),
            vec![
                12508460u64..=12508461u64,
                12508462u64..=12508462u64,
                12508463u64..=12508463u64,
            ],
        ),
        ForkName::EuclidV2 => (
            Version::euclid_v2(),
            vec![1u64..=2u64, 3u64..=3u64, 4u64..=4u64],
        ),
        ForkName::Feynman => (
            Version::feynman(),
            vec![
                16525000u64..=16525001u64,
                16525002u64..=16525002u64,
                16525003u64..=16525003u64,
            ],
        ),
        ForkName::Galileo => (
            Version::galileo(),
            vec![
                20239156..=20239162,
                20239163..=20239175,
                20239176..=20239192,
            ],
        ),
        ForkName::GalileoV2 => (
            Version::galileo_v2(),
            // TODO(rohit): update after adding testdata.
            vec![
                20239240..=20239241,
                20239242..=20239243,
                20239244..=20239245,
            ],
        ),
        // A different partition of the same `tsuki-base-fee` blocks as `tsuki_golden_chunk_tasks`,
        // which is the point: the blob encoding must not depend on where the chunk boundaries fall.
        ForkName::TsukiV2 => (Version::tsuki_v2(), vec![1..=2, 3..=5, 6..=7]),
    };
    let outcome_2 = create_canonical_tasks(version, block_range.into_iter())?;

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

/// The batch guest refuses a version before TsukiV2, whose fork matches its version byte, before
/// any chunk proof is verified: no chunk proof is supplied, so a guest that reached proof
/// verification would fail there instead, as the TsukiV2 control below does.
#[test]
fn batch_guest_refuses_legacy_version() -> eyre::Result<()> {
    BatchProverTester::setup(true)?;
    let prover = BatchProverTester::load_prover(false)?;
    let witness = BatchTaskGenerator::from_chunk_tasks(&preset_chunk_multiple(), None)
        .get_or_build_witness()?;

    for version in [Version::euclid_v2(), Version::feynman()] {
        let mut legacy = witness.clone();
        legacy.version = version.as_version_byte();
        legacy.fork_name = version.fork;
        let stdin = BatchProverTester::build_guest_input(&legacy, std::iter::empty())?;

        let (result, output) = common::execute_capturing_output(&prover, &stdin);
        assert!(result.is_err(), "{:?} must be refused", version.fork);
        assert!(
            output.contains(&common::before_tsuki_v2_message(version.as_version_byte())),
            "{:?} must be refused by the version check: {output}",
            version.fork
        );
    }

    let stdin = BatchProverTester::build_guest_input(&witness, std::iter::empty())?;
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
