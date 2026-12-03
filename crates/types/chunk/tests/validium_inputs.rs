//! Host-mode regression for the witness fields that select which rules a chunk is held to.
//!
//! The validium transactions and secret key are prover-supplied. A Scroll-domain chunk must not
//! take them, or it could commit to a message queue hash over a different set of L1 messages from
//! the ones it executed. Only TsukiV2 is accepted, so the validium domain itself is refused.
//!
//! `version` and `fork_name` are prover-supplied too, and they have to agree: the fork decides
//! which rules apply and the version decides the layout the result is serialised into.

mod common;

use common::{TSUKI_V2_VERSION_BYTE, base_fee_chunk};
use sbv_primitives::B256;
use scroll_zkvm_types_chunk::scroll::{ChunkWitness, ValidiumInputs, execute};
use types_base::{fork_name::ForkName, version::Version};

fn validium_inputs(lists: usize) -> ValidiumInputs {
    ValidiumInputs {
        validium_txs: vec![Vec::new(); lists],
        secret_key: [1u8; 32].into(),
    }
}

#[test]
fn scroll_domain_chunk_with_validium_inputs_is_rejected() {
    let (parent, blocks) = base_fee_chunk();
    for lists in [0, blocks.len()] {
        let mut witness = ChunkWitness::new_scroll(
            TSUKI_V2_VERSION_BYTE,
            &blocks,
            B256::ZERO,
            ForkName::TsukiV2,
            parent.clone(),
        );
        witness.validium = Some(validium_inputs(lists));

        let err = execute(witness).expect_err("a Scroll chunk must not take validium inputs");
        assert_eq!(err, "validium inputs supplied for a Scroll domain chunk");
    }
}

/// Only TsukiV2 is accepted, so a validium-domain chunk is refused before its inputs are looked at.
#[test]
fn validium_domain_chunk_is_refused() {
    let (parent, blocks) = base_fee_chunk();
    let witness = ChunkWitness::new(
        Version::validium_v1().as_version_byte(),
        &blocks,
        B256::ZERO,
        Version::validium_v1().fork,
        Some(validium_inputs(blocks.len())),
        parent,
    );

    let err = execute(witness).expect_err("a validium chunk is refused");
    assert_eq!(
        err,
        format!(
            "unsupported version byte {}: only TsukiV2 (version byte 12) is accepted",
            Version::validium_v1().as_version_byte()
        )
    );
}

/// A fork that is not the one the version byte names is rejected. The guest asserts the same
/// equality before it commits anything, so a proof cannot pair the legacy state-root path with a
/// TsukiV2 public input; this is the host-side half.
#[test]
fn a_fork_that_is_not_the_versions_own_is_rejected() {
    let (parent, blocks) = base_fee_chunk();
    let witness = ChunkWitness::new_scroll(
        TSUKI_V2_VERSION_BYTE,
        &blocks,
        B256::ZERO,
        ForkName::Feynman,
        parent,
    );

    let err = execute(witness).expect_err("the fork must be the version byte's own");
    assert_eq!(
        err,
        format!(
            "fork {} does not match the fork of version byte {}, which is {}",
            ForkName::Feynman,
            TSUKI_V2_VERSION_BYTE,
            ForkName::TsukiV2
        )
    );
}
